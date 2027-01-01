//! Git 工作区协作：系统 `git` 命令行的薄封装。
//!
//! 所有操作都通过 `std::process::Command` 参数数组调用系统 git，不引入 libgit2，
//! 以便复用用户已有的 credential helper、SSH 密钥、代理与证书配置；应用本身不保存任何 git 凭据。
//! 统一附加 `-c core.longpaths=true`（Windows 长路径）与 `-c core.quotepath=false`（中文路径不做八进制转义），
//! 关闭交互式提示（`GIT_TERMINAL_PROMPT=0`），凭据缺失时快速失败而不是挂起等待输入。

use std::path::Path;
use std::process::{Command, Output, Stdio};

/// 工作区里的一处变更文件。
#[derive(Debug, Clone, Default, serde::Serialize, serde::Deserialize, PartialEq, Eq)]
pub struct GitFile {
    pub path: String,
    /// 单个字母：M/A/D/R/C/U/? 等（冲突文件记为 "U"）
    pub status: String,
    pub conflicted: bool,
}

/// 工作区同步状态快照。
#[derive(Debug, Clone, Default, serde::Serialize, serde::Deserialize, PartialEq, Eq)]
pub struct GitStatus {
    pub branch: String,
    pub ahead: usize,
    pub behind: usize,
    pub merging: bool,
    pub files: Vec<GitFile>,
}

/// 一条提交记录。
#[derive(Debug, Clone, Default, serde::Serialize, serde::Deserialize, PartialEq, Eq)]
pub struct GitCommit {
    pub hash: String,
    pub author: String,
    pub date: String,
    pub message: String,
}

/// 快进拉取的结果。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PullOutcome {
    UpToDate,
    FastForward,
    NotFastForward(String),
}

/// `pull_merge` 的结果：冲突不算错误，按 `merged=false` + 冲突清单返回。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MergeOutcome {
    pub merged: bool,
    pub conflicts: Vec<String>,
    pub message: String,
}

/// 所有 git 调用统一携带的全局选项。
const GIT_OPTS: [&str; 4] = ["-c", "core.longpaths=true", "-c", "core.quotepath=false"];

/// 构造 git 子进程：Windows 上附加 CREATE_NO_WINDOW，避免每次调用都在桌面闪出黑色控制台窗口。
pub fn git_command() -> Command {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        let mut cmd = Command::new("git");
        cmd.creation_flags(CREATE_NO_WINDOW);
        cmd
    }
    #[cfg(not(windows))]
    {
        Command::new("git")
    }
}

fn trim_end_newlines(text: &str) -> String {
    text.trim_end_matches(['\r', '\n']).to_string()
}

/// 执行一次 git 并拿到完整输出（不判断退出码）。stdin 置空，禁止交互式提示。
fn output_of(dir: &Path, args: &[&str]) -> Result<Output, String> {
    let mut cmd = git_command();
    cmd.arg("-C").arg(dir);
    cmd.args(GIT_OPTS);
    cmd.args(args);
    cmd.env("GIT_TERMINAL_PROMPT", "0");
    cmd.stdin(Stdio::null());
    cmd.stdout(Stdio::piped());
    cmd.stderr(Stdio::piped());
    cmd.output()
        .map_err(|e| format!("无法执行 git（请确认已安装 Git 并加入 PATH）: {e}"))
}

/// 失败信息：优先原样保留 stderr；git 把部分失败说明（如 nothing to commit）打到 stdout，此时附上 stdout。
fn failure_message(args: &[&str], out: &Output) -> String {
    let stderr = String::from_utf8_lossy(&out.stderr);
    let stderr = stderr.trim_end_matches(['\r', '\n']);
    if !stderr.trim().is_empty() {
        return stderr.to_string();
    }
    let stdout = String::from_utf8_lossy(&out.stdout);
    let stdout = stdout.trim_end_matches(['\r', '\n']);
    let code = out
        .status
        .code()
        .map(|c| c.to_string())
        .unwrap_or_else(|| "未知".to_string());
    if !stdout.trim().is_empty() {
        return format!("{stdout}\n（git {} 退出码 {code}）", args.join(" "));
    }
    format!("git {} 失败（退出码 {code}，无错误输出）", args.join(" "))
}

/// 把仓库相对路径统一成 `/` 分隔并去掉开头的 `./`。
fn normalize_rel(path: &str) -> String {
    let replaced = path.replace('\\', "/");
    let trimmed = replaced.strip_prefix("./").unwrap_or(&replaced);
    trimmed.to_string()
}

/// 跳过行首 `n` 个以单个空格分隔的字段，返回其余部分（即可能含空格的路径原文）。
fn after_fields(s: &str, n: usize) -> Option<&str> {
    let mut rest = s;
    for _ in 0..n {
        let trimmed = rest.strip_prefix(' ').unwrap_or(rest);
        let pos = trimmed.find(' ')?;
        rest = &trimmed[pos + 1..];
    }
    Some(rest)
}

fn xy_of(rest: &str) -> (char, char) {
    let mut chars = rest.chars();
    (chars.next().unwrap_or('.'), chars.next().unwrap_or('.'))
}

/// 把 porcelain v2 的 XY 两列归并成单个字母：优先取暂存区状态，其次工作区状态。
fn status_letter(x: char, y: char) -> String {
    let pick = if x != '.' && x != ' ' {
        x
    } else if y != '.' && y != ' ' {
        y
    } else {
        '?'
    };
    pick.to_string()
}

/// 探测系统 git，返回 `git --version` 输出；缺失时 Err。
pub fn probe() -> Result<String, String> {
    let out = git_command()
        .arg("--version")
        .env("GIT_TERMINAL_PROMPT", "0")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .output()
        .map_err(|e| format!("未找到可用的系统 git: {e}"))?;
    if !out.status.success() {
        let stderr = String::from_utf8_lossy(&out.stderr);
        return Err(format!(
            "git --version 失败: {}",
            stderr.trim_end_matches(['\r', '\n'])
        ));
    }
    let text = trim_end_newlines(&String::from_utf8_lossy(&out.stdout));
    if text.is_empty() {
        return Err("git --version 没有输出".to_string());
    }
    Ok(text)
}

/// 在 dir 执行 git 子命令（自动加 `-C dir`、长路径与不转义路径选项），
/// 设置 `GIT_TERMINAL_PROMPT=0`。成功返回 stdout（去掉末尾换行）；失败返回 Err 且包含 stderr 原文。
pub fn run(dir: &Path, args: &[&str]) -> Result<String, String> {
    let out = output_of(dir, args)?;
    if !out.status.success() {
        return Err(failure_message(args, &out));
    }
    Ok(trim_end_newlines(&String::from_utf8_lossy(&out.stdout)))
}

/// 与 `run` 相同，但成功时同时返回 stdout 与 stderr（push 等进度信息走 stderr 的命令用）。
fn run_full(dir: &Path, args: &[&str]) -> Result<(String, String), String> {
    let out = output_of(dir, args)?;
    if !out.status.success() {
        return Err(failure_message(args, &out));
    }
    let stdout = trim_end_newlines(&String::from_utf8_lossy(&out.stdout));
    let stderr = trim_end_newlines(&String::from_utf8_lossy(&out.stderr));
    Ok((stdout, stderr))
}

/// 拼接 stdout 与 stderr 中非空的部分。
fn join_outputs(stdout: &str, stderr: &str) -> String {
    let mut msg = String::new();
    if !stdout.is_empty() {
        msg.push_str(stdout);
    }
    if !stderr.is_empty() {
        if !msg.is_empty() {
            msg.push('\n');
        }
        msg.push_str(stderr);
    }
    msg
}

/// 目录是否存在 `.git`（协作工作区判定）。
pub fn is_repo(dir: &Path) -> bool {
    dir.join(".git").exists()
}

/// 初始化仓库并写入仓库级配置，返回初始化后的真实当前分支名（master / main 等由 git 决定，不假定）。
pub fn init(dir: &Path, hooks_dir: &Path) -> Result<String, String> {
    std::fs::create_dir_all(dir).map_err(|e| format!("创建工作区目录失败 {}: {e}", dir.display()))?;
    run(dir, &["init"])?;
    set_repo_config(dir, hooks_dir)?;
    current_branch(dir)
}

/// 克隆仓库到 dir（目标目录由 git 创建），随后写入仓库级配置。
pub fn clone(url: &str, dir: &Path, hooks_dir: &Path) -> Result<(), String> {
    let name = dir
        .file_name()
        .ok_or_else(|| format!("无效的克隆目标目录: {}", dir.display()))?;
    let parent = match dir.parent() {
        Some(p) if !p.as_os_str().is_empty() => p,
        _ => Path::new("."),
    };
    std::fs::create_dir_all(parent)
        .map_err(|e| format!("创建克隆目标父目录失败 {}: {e}", parent.display()))?;
    let name_str = name.to_string_lossy().to_string();
    run(parent, &["clone", "--", url, &name_str])?;
    set_repo_config(dir, hooks_dir)?;
    Ok(())
}

/// 仓库级配置：`core.hooksPath` 指向外部创建好的空目录（屏蔽用户本机全局钩子），`core.longpaths` 打开。
/// 附加已有仓库、`init`、`clone` 三条路径都调用。
pub fn set_repo_config(dir: &Path, hooks_dir: &Path) -> Result<(), String> {
    std::fs::create_dir_all(hooks_dir)
        .map_err(|e| format!("创建 hooks 目录失败 {}: {e}", hooks_dir.display()))?;
    let abs = if hooks_dir.is_absolute() {
        hooks_dir.to_path_buf()
    } else {
        std::env::current_dir()
            .map_err(|e| format!("解析 hooks 目录绝对路径失败: {e}"))?
            .join(hooks_dir)
    };
    // 统一写成 `/` 分隔：Git 在 Windows 上会把配置里的反斜杠路径规整成混合分隔符，
    // 这里直接写入正斜杠形式，读回值与写入值一致，且各平台都能识别。
    let hooks_str = abs.to_string_lossy().replace('\\', "/");
    run(dir, &["config", "--local", "core.hooksPath", &hooks_str])?;
    run(dir, &["config", "--local", "core.longpaths", "true"])?;
    Ok(())
}

/// 当前分支名（`git symbolic-ref --short HEAD`）。
pub fn current_branch(dir: &Path) -> Result<String, String> {
    run(dir, &["symbolic-ref", "--short", "HEAD"])
}

/// 解析 `git status --porcelain=v2 --branch --untracked-files=all -z`，得到分支、领先落后、合并态与变更清单。
pub fn status(dir: &Path) -> Result<GitStatus, String> {
    let raw = run(
        dir,
        &["status", "--porcelain=v2", "--branch", "--untracked-files=all", "-z"],
    )?;
    let mut st = GitStatus {
        merging: dir.join(".git").join("MERGE_HEAD").exists(),
        ..GitStatus::default()
    };
    let mut tokens = raw.split('\0');
    while let Some(token) = tokens.next() {
        let tok = token.trim_end_matches('\r');
        if tok.is_empty() {
            continue;
        }
        if let Some(rest) = tok.strip_prefix("# ") {
            if let Some(head) = rest.strip_prefix("branch.head ") {
                let head = head.trim();
                st.branch = if head == "(detached)" {
                    "HEAD".to_string()
                } else {
                    head.to_string()
                };
            } else if let Some(ab) = rest.strip_prefix("branch.ab ") {
                for part in ab.split_whitespace() {
                    if let Some(v) = part.strip_prefix('+') {
                        st.ahead = v.parse().unwrap_or(0);
                    } else if let Some(v) = part.strip_prefix('-') {
                        st.behind = v.parse().unwrap_or(0);
                    }
                }
            }
            continue;
        }
        match tok.as_bytes()[0] {
            b'1' if tok.starts_with("1 ") => {
                let rest = &tok[2..];
                let (x, y) = xy_of(rest);
                if let Some(path) = after_fields(rest, 7) {
                    st.files.push(GitFile {
                        path: normalize_rel(path),
                        status: status_letter(x, y),
                        conflicted: false,
                    });
                }
            }
            b'2' if tok.starts_with("2 ") => {
                let rest = &tok[2..];
                let (x, y) = xy_of(rest);
                if let Some(path) = after_fields(rest, 8) {
                    st.files.push(GitFile {
                        path: normalize_rel(path),
                        status: status_letter(x, y),
                        conflicted: false,
                    });
                }
                // -z 模式下重命名记录的新旧路径是两个 NUL 结尾字段，跳过表示旧路径的下一段
                let _ = tokens.next();
            }
            b'u' if tok.starts_with("u ") => {
                let rest = &tok[2..];
                if let Some(path) = after_fields(rest, 9) {
                    st.files.push(GitFile {
                        path: normalize_rel(path),
                        status: "U".to_string(),
                        conflicted: true,
                    });
                }
            }
            b'?' if tok.starts_with("? ") => {
                let path = &tok[2..];
                if !path.is_empty() {
                    st.files.push(GitFile {
                        path: normalize_rel(path),
                        status: "?".to_string(),
                        conflicted: false,
                    });
                }
            }
            _ => {}
        }
    }
    if st.branch.is_empty() {
        st.branch = current_branch(dir).unwrap_or_default();
    }
    Ok(st)
}

/// 最近 `limit` 条提交（按时间倒序）；尚无提交时返回空列表而不是错误。
pub fn log(dir: &Path, limit: usize) -> Result<Vec<GitCommit>, String> {
    if !commit_exists(dir) {
        return Ok(Vec::new());
    }
    let n = if limit == 0 { 50 } else { limit };
    let n_str = n.to_string();
    let text = run(
        dir,
        &["log", "-n", &n_str, "--pretty=format:%H%x1f%an%x1f%aI%x1f%s"],
    )?;
    let mut list = Vec::new();
    for line in text.lines() {
        if line.trim().is_empty() {
            continue;
        }
        let mut parts = line.splitn(4, '\x1f');
        let hash = parts.next().unwrap_or("").to_string();
        let author = parts.next().unwrap_or("").to_string();
        let date = parts.next().unwrap_or("").to_string();
        let message = parts.next().unwrap_or("").to_string();
        if hash.is_empty() {
            continue;
        }
        list.push(GitCommit {
            hash,
            author,
            date,
            message,
        });
    }
    Ok(list)
}

/// 单文件差异：受管文件用 `git diff --no-textconv -- <path>`；未跟踪文件直接返回文件内容（截断到 200KB）。
/// 已 `git add` 但尚未提交的新文件工作树无差异时回退展示暂存区差异，避免界面空白。
pub fn diff_file(dir: &Path, path: &str) -> Result<String, String> {
    let rel = normalize_rel(path);
    let untracked = run(dir, &["status", "--porcelain", "-z", "--", &rel])
        .map(|s| s.starts_with("??"))
        .unwrap_or(false);
    if untracked {
        let full = dir.join(&rel);
        let bytes =
            std::fs::read(&full).map_err(|e| format!("读取文件失败 {}: {e}", full.display()))?;
        const MAX: usize = 200 * 1024;
        let mut text = if bytes.len() > MAX {
            let mut s = String::from_utf8_lossy(&bytes[..MAX]).to_string();
            if let Some(pos) = s.rfind('\n') {
                s.truncate(pos + 1);
            }
            s.push_str("…（内容过长，已截断）\n");
            s
        } else {
            String::from_utf8_lossy(&bytes).to_string()
        };
        if text.is_empty() {
            text.push_str("（空文件）\n");
        }
        return Ok(format!("（未跟踪的新文件）\n{text}"));
    }
    let unstaged = run(dir, &["diff", "--no-textconv", "--", &rel])?;
    if !unstaged.trim().is_empty() {
        return Ok(unstaged);
    }
    run(dir, &["diff", "--cached", "--no-textconv", "--", &rel])
}

/// 暂存区差异（提交前扫描凭据与界面预览用）：`git diff --cached --no-textconv -- <paths...>`。
/// `paths` 为空表示查看全部暂存内容。
pub fn diff_cached(dir: &Path, paths: &[String]) -> Result<String, String> {
    let norm: Vec<String> = paths
        .iter()
        .map(|p| normalize_rel(p))
        .filter(|p| !p.is_empty())
        .collect();
    let mut args: Vec<&str> = vec!["diff", "--cached", "--no-textconv"];
    if !norm.is_empty() {
        args.push("--");
        for p in &norm {
            args.push(p.as_str());
        }
    }
    run(dir, &args)
}

/// 只暂存受管路径下的全部增删改：`git add -A -- <paths...>`，工作区里用户自放的未跟踪文件不受影响。
pub fn add_managed(dir: &Path, paths: &[String]) -> Result<(), String> {
    let norm: Vec<String> = paths
        .iter()
        .map(|p| normalize_rel(p))
        .filter(|p| !p.is_empty())
        .collect();
    if norm.is_empty() {
        return Ok(());
    }
    let mut args: Vec<&str> = vec!["add", "-A", "--"];
    for p in &norm {
        args.push(p.as_str());
    }
    run(dir, &args)?;
    Ok(())
}

/// 提交已暂存内容，返回提交摘要（短 hash、分支与变更统计）；失败（如 nothing to commit）返回带 git 输出的 Err。
pub fn commit(dir: &Path, message: &str) -> Result<String, String> {
    let args = ["commit", "-m", message];
    let out = output_of(dir, &args)?;
    if !out.status.success() {
        return Err(failure_message(&args, &out));
    }
    let stdout = trim_end_newlines(&String::from_utf8_lossy(&out.stdout));
    if !stdout.is_empty() {
        return Ok(stdout);
    }
    run(dir, &["rev-parse", "--short", "HEAD"])
}

/// 只快进拉取：`git pull --ff-only`。前后 HEAD 相同为 UpToDate，不同为 FastForward；
/// 本地与远端分叉导致无法快进时返回 NotFastForward(stderr)；无 upstream 或其它错误返回 Err。
pub fn pull_ff_only(dir: &Path) -> Result<PullOutcome, String> {
    let before = run(dir, &["rev-parse", "HEAD"]).ok();
    let args = ["pull", "--ff-only"];
    let out = output_of(dir, &args)?;
    if out.status.success() {
        let after = run(dir, &["rev-parse", "HEAD"]).ok();
        let outcome = match (before, after) {
            (Some(b), Some(a)) if b == a => PullOutcome::UpToDate,
            (None, None) => PullOutcome::UpToDate,
            _ => PullOutcome::FastForward,
        };
        return Ok(outcome);
    }
    let stderr = trim_end_newlines(&String::from_utf8_lossy(&out.stderr));
    let lower = stderr.to_lowercase();
    let not_ff = lower.contains("not possible to fast-forward")
        || lower.contains("diverging branches")
        || lower.contains("cannot fast-forward")
        || lower.contains("not fast-forward")
        || lower.contains("need to specify how to reconcile divergent branches")
        || stderr.contains("无法快进");
    if not_ff && !stderr.trim().is_empty() {
        return Ok(PullOutcome::NotFastForward(stderr));
    }
    Err(failure_message(&args, &out))
}

/// 拉取并合并：`git pull --no-rebase`。产生冲突不算 Err，返回 `merged=false` 与冲突文件清单；
/// 无冲突成功返回 `merged=true`；其它错误（含 stderr）返回 Err。
pub fn pull_merge(dir: &Path) -> Result<MergeOutcome, String> {
    let args = ["pull", "--no-rebase"];
    let out = output_of(dir, &args)?;
    let stdout = trim_end_newlines(&String::from_utf8_lossy(&out.stdout));
    let stderr = trim_end_newlines(&String::from_utf8_lossy(&out.stderr));
    let pending = conflicts(dir).unwrap_or_default();
    let merging = dir.join(".git").join("MERGE_HEAD").exists();
    if !pending.is_empty() || merging {
        let mut message = join_outputs(&stdout, &stderr);
        if message.is_empty() {
            message = "合并存在未解决的冲突".to_string();
        }
        return Ok(MergeOutcome {
            merged: false,
            conflicts: pending,
            message,
        });
    }
    if out.status.success() {
        return Ok(MergeOutcome {
            merged: true,
            conflicts: Vec::new(),
            message: join_outputs(&stdout, &stderr),
        });
    }
    Err(failure_message(&args, &out))
}

/// 推送当前分支；失败时 Err 原样包含 git 的 stderr，供界面直接展示。
pub fn push(dir: &Path) -> Result<String, String> {
    match run_full(dir, &["push"]) {
        Ok((stdout, stderr)) => Ok(join_outputs(&stdout, &stderr)),
        Err(err) => {
            // 新初始化的仓库首次推送没有 upstream，自动补 -u origin HEAD，其余失败原样返回 stderr
            let no_upstream = err.contains("no upstream branch")
                || err.contains("has no upstream branch")
                || err.contains("--set-upstream")
                || err.contains("no upstream");
            if no_upstream {
                let (stdout, stderr) = run_full(dir, &["push", "-u", "origin", "HEAD"])?;
                return Ok(join_outputs(&stdout, &stderr));
            }
            Err(err)
        }
    }
}

/// 未解决的冲突文件清单：`git diff --name-only --diff-filter=U -z`。
pub fn conflicts(dir: &Path) -> Result<Vec<String>, String> {
    let raw = run(dir, &["diff", "--name-only", "--diff-filter=U", "-z"])?;
    let mut list: Vec<String> = raw
        .split('\0')
        .map(|s| s.trim_end_matches('\r'))
        .filter(|s| !s.trim().is_empty())
        .map(normalize_rel)
        .collect();
    list.sort();
    list.dedup();
    Ok(list)
}

/// 冲突文件采用我方版本：`git checkout --ours -- <path>` 后 `git add -- <path>`。
pub fn checkout_ours(dir: &Path, path: &str) -> Result<(), String> {
    let rel = normalize_rel(path);
    run(dir, &["checkout", "--ours", "--", &rel])?;
    run(dir, &["add", "--", &rel])?;
    Ok(())
}

/// 冲突文件采用对方版本：`git checkout --theirs -- <path>` 后 `git add -- <path>`。
pub fn checkout_theirs(dir: &Path, path: &str) -> Result<(), String> {
    let rel = normalize_rel(path);
    run(dir, &["checkout", "--theirs", "--", &rel])?;
    run(dir, &["add", "--", &rel])?;
    Ok(())
}

/// 暂存单个路径（外部编辑器解决冲突后重新校验并暂存用）：`git add -- <path>`。
pub fn add_path(dir: &Path, path: &str) -> Result<(), String> {
    let rel = normalize_rel(path);
    run(dir, &["add", "--", &rel])?;
    Ok(())
}

/// 中止合并：`git merge --abort`；当前并不处于合并中时直接视为成功。
pub fn merge_abort(dir: &Path) -> Result<(), String> {
    if !dir.join(".git").join("MERGE_HEAD").exists() {
        return Ok(());
    }
    run(dir, &["merge", "--abort"])?;
    Ok(())
}

/// 从当前提交（HEAD）恢复文件内容：`git checkout HEAD -- <path>`。
pub fn restore_file(dir: &Path, path: &str) -> Result<(), String> {
    let rel = normalize_rel(path);
    run(dir, &["checkout", "HEAD", "--", &rel])?;
    Ok(())
}

/// origin 远程地址；未配置 origin 或目录不是仓库时返回 None。
pub fn remote_url(dir: &Path) -> Option<String> {
    let url = run(dir, &["remote", "get-url", "origin"]).ok()?;
    let url = url.trim().to_string();
    if url.is_empty() {
        None
    } else {
        Some(url)
    }
}

/// 仓库是否已有至少一次提交（HEAD 可解析为提交）；空仓库或无仓库返回 false。
pub fn commit_exists(dir: &Path) -> bool {
    output_of(dir, &["rev-parse", "--verify", "--quiet", "HEAD^{commit}"])
        .map(|o| o.status.success())
        .unwrap_or(false)
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;

    fn git_available() -> bool {
        probe().is_ok()
    }

    /// 为测试仓库写入提交身份与确定性配置（不依赖用户全局 git 配置）。
    fn configure_identity(dir: &Path) {
        run(dir, &["config", "--local", "user.name", "测试用户"]).unwrap();
        run(dir, &["config", "--local", "user.email", "tester@example.com"]).unwrap();
        run(dir, &["config", "--local", "commit.gpgsign", "false"]).unwrap();
        run(dir, &["config", "--local", "core.autocrlf", "false"]).unwrap();
    }

    /// 建裸仓库并克隆出 a、b 两侧；a 已推送首次提交（含 `projects/p/api.json`），b 已同步到该提交。
    fn clone_pair(tmp: &Path) -> (std::path::PathBuf, std::path::PathBuf, String) {
        let bare = tmp.join("bare.git");
        std::fs::create_dir_all(&bare).unwrap();
        run(&bare, &["init", "--bare"]).unwrap();

        let hooks = tmp.join("hooks");
        let a = tmp.join("a");
        let b = tmp.join("b");

        clone(bare.to_str().unwrap(), &a, &hooks).unwrap();
        configure_identity(&a);
        let rel = "projects/p/api.json".to_string();
        std::fs::create_dir_all(a.join("projects/p")).unwrap();
        std::fs::write(
            a.join(&rel),
            "{\n  \"name\": \"用户登录\",\n  \"url\": \"https://base\"\n}\n",
        )
        .unwrap();
        add_managed(&a, std::slice::from_ref(&rel)).unwrap();
        commit(&a, "初始提交").unwrap();
        run(&a, &["push", "-u", "origin", "HEAD"]).unwrap();

        clone(bare.to_str().unwrap(), &b, &hooks).unwrap();
        configure_identity(&b);
        // 克隆时可能受系统 core.autocrlf 影响，重写工作树使换行与索引一致
        run(&b, &["reset", "--hard", "HEAD"]).unwrap();

        (a, b, rel)
    }

    #[test]
    fn init_sets_branch_and_initial_state() {
        if !git_available() {
            return;
        }
        let tmp = tempdir().unwrap();
        let repo = tmp.path().join("repo");
        let hooks = tmp.path().join("empty-hooks");

        let branch = init(&repo, &hooks).unwrap();
        assert!(!branch.is_empty(), "init 应返回真实分支名");
        assert!(is_repo(&repo));
        assert_eq!(current_branch(&repo).unwrap(), branch);
        assert!(!repo.join(".git").join("MERGE_HEAD").exists());
        assert!(!commit_exists(&repo));
        assert!(log(&repo, 10).unwrap().is_empty());

        let st = status(&repo).unwrap();
        assert_eq!(st.branch, branch);
        assert_eq!(st.ahead, 0);
        assert_eq!(st.behind, 0);
        assert!(!st.merging);
        assert!(st.files.is_empty(), "空仓库不应有变更文件: {:?}", st.files);

        // 非仓库目录
        let plain = tmp.path().join("plain");
        std::fs::create_dir_all(&plain).unwrap();
        assert!(!is_repo(&plain));
        assert!(!commit_exists(&plain));
        assert!(remote_url(&plain).is_none());
    }

    #[test]
    fn add_commit_sets_status_and_log() {
        if !git_available() {
            return;
        }
        let tmp = tempdir().unwrap();
        let repo = tmp.path().join("repo");
        let hooks = tmp.path().join("empty-hooks");
        let branch = init(&repo, &hooks).unwrap();
        configure_identity(&repo);

        let rel = "projects/p/api.json";
        std::fs::create_dir_all(repo.join("projects/p")).unwrap();
        std::fs::write(
            repo.join(rel),
            "{\n  \"name\": \"用户登录\",\n  \"method\": \"GET\"\n}\n",
        )
        .unwrap();
        add_managed(&repo, &[rel.to_string()]).unwrap();
        let summary = commit(&repo, "初始化接口").unwrap();
        assert!(!summary.is_empty(), "commit 应返回提交摘要");

        let st = status(&repo).unwrap();
        assert_eq!(st.branch, branch);
        assert!(st.files.is_empty(), "提交后应为干净工作区: {:?}", st.files);
        assert!(!st.merging);

        let commits = log(&repo, 10).unwrap();
        assert_eq!(commits.len(), 1);
        assert_eq!(commits[0].message, "初始化接口");
        assert_eq!(commits[0].author, "测试用户");
        assert!(!commits[0].author.is_empty());
        assert!(!commits[0].hash.is_empty());
        assert!(!commits[0].date.is_empty());
        assert!(commit_exists(&repo));

        // 无改动再次提交应失败并带回 git 输出（nothing to commit）
        let err = commit(&repo, "空提交").unwrap_err();
        assert!(!err.is_empty());
    }

    #[test]
    fn managed_add_excludes_untracked_and_reports_modified() {
        if !git_available() {
            return;
        }
        let tmp = tempdir().unwrap();
        let repo = tmp.path().join("repo");
        let hooks = tmp.path().join("empty-hooks");
        init(&repo, &hooks).unwrap();
        configure_identity(&repo);

        let rel = "projects/p/api.json";
        std::fs::create_dir_all(repo.join("projects/p")).unwrap();
        std::fs::write(repo.join(rel), "{\n  \"name\": \"用户登录\"\n}\n").unwrap();
        std::fs::write(repo.join("note.txt"), "临时笔记\n").unwrap();

        // 两个未跟踪文件都应出现在状态里
        let st = status(&repo).unwrap();
        assert!(st.files.iter().any(|f| f.path == rel && f.status == "?"));
        assert!(st.files.iter().any(|f| f.path == "note.txt" && f.status == "?"));

        // 未跟踪文件的 diff 直接给内容
        let untracked_diff = diff_file(&repo, "note.txt").unwrap();
        assert!(untracked_diff.contains("未跟踪的新文件"));
        assert!(untracked_diff.contains("临时笔记"));

        // 只暂存受管路径
        add_managed(&repo, &[rel.to_string()]).unwrap();
        commit(&repo, "首次提交").unwrap();

        let commits = log(&repo, 10).unwrap();
        assert_eq!(commits.len(), 1, "只应有一次提交");
        let tracked = run(&repo, &["ls-files", "-z"]).unwrap();
        let tracked: Vec<&str> = tracked.split('\0').filter(|s| !s.is_empty()).collect();
        assert!(tracked.contains(&rel), "受管文件应被提交: {tracked:?}");
        assert!(
            !tracked.iter().any(|p| p.contains("note.txt")),
            "note.txt 不应被提交: {tracked:?}"
        );

        // 提交后未跟踪的 note.txt 仍在，受管文件不在变更清单里
        let st = status(&repo).unwrap();
        assert!(!st.files.iter().any(|f| f.path == rel));
        assert!(st.files.iter().any(|f| f.path == "note.txt" && f.status == "?"));

        // 修改受管文件后状态为 M
        std::fs::write(
            repo.join(rel),
            "{\n  \"name\": \"用户登录\",\n  \"method\": \"POST\"\n}\n",
        )
        .unwrap();
        let st = status(&repo).unwrap();
        let changed = st
            .files
            .iter()
            .find(|f| f.path == rel)
            .expect("修改后的受管文件应出现在状态里");
        assert_eq!(changed.status, "M");
        assert!(!changed.conflicted);

        let diff = diff_file(&repo, rel).unwrap();
        assert!(
            diff.contains("\"method\": \"POST\""),
            "应能拿到工作树差异: {diff}"
        );
    }

    #[test]
    fn pull_ff_only_and_merge_conflict_flow() {
        if !git_available() {
            return;
        }
        let tmp = tempdir().unwrap();
        let (a, b, rel) = clone_pair(tmp.path());

        // 已是最新
        assert_eq!(pull_ff_only(&b).unwrap(), PullOutcome::UpToDate);

        // a 修改 url 字段并推送
        std::fs::write(
            a.join(&rel),
            "{\n  \"name\": \"用户登录\",\n  \"url\": \"https://from-a\"\n}\n",
        )
        .unwrap();
        add_managed(&a, std::slice::from_ref(&rel)).unwrap();
        commit(&a, "a 修改 url").unwrap();
        let pushed = push(&a).unwrap();
        assert!(pushed.contains("master") || pushed.contains("->") || !pushed.is_empty());

        // b 修改同一字段并提交（未拉取）
        std::fs::write(
            b.join(&rel),
            "{\n  \"name\": \"用户登录\",\n  \"url\": \"https://from-b\"\n}\n",
        )
        .unwrap();
        add_managed(&b, std::slice::from_ref(&rel)).unwrap();
        commit(&b, "b 修改 url").unwrap();

        // b 直接推送被拒绝：Err 原样保留 stderr
        let push_err = push(&b).unwrap_err();
        assert!(
            push_err.contains("rejected")
                || push_err.contains("non-fast-forward")
                || push_err.contains("fetch first")
                || push_err.contains("failed to push"),
            "推送错误应保留 git stderr 原文: {push_err}"
        );

        // 快进拉取失败：返回 NotFastForward，带 git 原文
        match pull_ff_only(&b).unwrap() {
            PullOutcome::NotFastForward(msg) => {
                let lower = msg.to_lowercase();
                assert!(
                    lower.contains("fast-forward") || msg.contains("快进"),
                    "NotFastForward 应携带 git 原始 stderr: {msg}"
                );
            }
            other => panic!("应返回 NotFastForward，实际: {other:?}"),
        }
        let st = status(&b).unwrap();
        assert_eq!(st.ahead, 1);
        assert_eq!(st.behind, 1);

        // 显式拉取并合并：冲突不报 Err，返回 conflicts
        let outcome = pull_merge(&b).unwrap();
        assert!(!outcome.merged);
        assert!(
            outcome.conflicts.contains(&rel),
            "冲突清单应包含 {rel}: {:?}",
            outcome.conflicts
        );
        assert!(!outcome.message.is_empty());
        assert_eq!(conflicts(&b).unwrap(), vec![rel.clone()]);

        let st_merge = status(&b).unwrap();
        assert!(st_merge.merging, "冲突后应处于合并中状态");
        let conflicted = st_merge
            .files
            .iter()
            .find(|f| f.path == rel)
            .expect("冲突文件应出现在状态里");
        assert_eq!(conflicted.status, "U");
        assert!(conflicted.conflicted);

        // 采用我方版本，冲突清空后可提交完成合并
        checkout_ours(&b, &rel).unwrap();
        assert!(conflicts(&b).unwrap().is_empty());
        assert!(std::fs::read_to_string(b.join(&rel))
            .unwrap()
            .contains("https://from-b"));
        let merge_summary = commit(&b, "合并 a 的修改").unwrap();
        assert!(!merge_summary.is_empty());
        let st_done = status(&b).unwrap();
        assert!(!st_done.merging);
        assert!(st_done.files.is_empty(), "合并提交后应干净: {:?}", st_done.files);

        // 合并结果可以推送
        push(&b).unwrap();
        let st_final = status(&b).unwrap();
        assert_eq!(st_final.ahead, 0);
        assert_eq!(st_final.behind, 0);
    }

    #[test]
    fn clone_sets_repo_config() {
        if !git_available() {
            return;
        }
        let tmp = tempdir().unwrap();
        let src = tmp.path().join("src");
        let src_hooks = tmp.path().join("src-hooks");
        let branch = init(&src, &src_hooks).unwrap();
        configure_identity(&src);
        std::fs::write(src.join("README.md"), "# 说明\n").unwrap();
        add_managed(&src, &["README.md".to_string()]).unwrap();
        commit(&src, "初始提交").unwrap();

        let dest = tmp.path().join("dest");
        let dest_hooks = tmp.path().join("dest-empty-hooks");
        let url = src.to_string_lossy().to_string();
        clone(&url, &dest, &dest_hooks).unwrap();

        assert!(is_repo(&dest));
        assert!(dest_hooks.is_dir(), "hooks 目录应由 set_repo_config 创建");
        assert_eq!(current_branch(&dest).unwrap(), branch);

        let got = run(&dest, &["config", "--get", "core.hooksPath"]).unwrap();
        let want = dest_hooks.to_string_lossy().replace('\\', "/");
        assert_eq!(
            got.replace('\\', "/"),
            want,
            "core.hooksPath 应等于传入的绝对路径"
        );
        assert!(Path::new(&want).is_absolute());
        assert_eq!(run(&dest, &["config", "--get", "core.longpaths"]).unwrap(), "true");

        assert_eq!(remote_url(&dest).as_deref(), Some(url.as_str()));

        // 对已有仓库再次调用也应生效
        let other_hooks = tmp.path().join("other-hooks");
        set_repo_config(&dest, &other_hooks).unwrap();
        let got2 = run(&dest, &["config", "--get", "core.hooksPath"]).unwrap();
        assert_eq!(
            got2.replace('\\', "/"),
            other_hooks.to_string_lossy().replace('\\', "/")
        );
    }

    #[test]
    fn diff_cached_keeps_chinese_paths_unquoted() {
        if !git_available() {
            return;
        }
        let tmp = tempdir().unwrap();
        let repo = tmp.path().join("repo");
        let hooks = tmp.path().join("empty-hooks");
        init(&repo, &hooks).unwrap();
        configure_identity(&repo);

        let rel = "projects/订单/接口/用户 登录.json";
        std::fs::create_dir_all(repo.join("projects/订单/接口")).unwrap();
        std::fs::write(
            repo.join(rel),
            "{\n  \"name\": \"用户登录\",\n  \"method\": \"GET\"\n}\n",
        )
        .unwrap();
        add_path(&repo, rel).unwrap();

        let text = diff_cached(&repo, &[rel.to_string()]).unwrap();
        assert!(
            text.contains("projects/订单/接口/用户 登录.json"),
            "diff 应含中文文件名原文: {text}"
        );
        assert!(text.contains("+  \"name\": \"用户登录\""), "diff 应含新增行: {text}");
        assert!(
            !text.contains("\\347") && !text.contains("\\344") && !text.contains("\\351"),
            "中文路径不应被八进制转义: {text}"
        );

        // 已暂存的新文件：diff_file 回退到暂存区差异，避免返回空文本
        let single = diff_file(&repo, rel).unwrap();
        assert!(single.contains("用户登录"), "diff_file 应展示暂存的新文件差异: {single}");

        // 提交后再修改，diff_cached 只统计传入的路径
        commit(&repo, "新增接口").unwrap();
        std::fs::write(
            repo.join(rel),
            "{\n  \"name\": \"用户登录\",\n  \"method\": \"POST\"\n}\n",
        )
        .unwrap();
        std::fs::write(repo.join("other.txt"), "other\n").unwrap();
        add_managed(&repo, &[rel.to_string()]).unwrap();
        let text2 = diff_cached(&repo, &[rel.to_string()]).unwrap();
        assert!(text2.contains("\"method\": \"POST\""));
        assert!(!text2.contains("other.txt"));
    }

    #[test]
    fn merge_abort_checkout_theirs_and_restore_file() {
        if !git_available() {
            return;
        }
        let tmp = tempdir().unwrap();
        let (a, b, rel) = clone_pair(tmp.path());

        std::fs::write(
            a.join(&rel),
            "{\n  \"name\": \"用户登录\",\n  \"url\": \"https://from-a\"\n}\n",
        )
        .unwrap();
        add_managed(&a, std::slice::from_ref(&rel)).unwrap();
        commit(&a, "a 修改 url").unwrap();
        push(&a).unwrap();

        std::fs::write(
            b.join(&rel),
            "{\n  \"name\": \"用户登录\",\n  \"url\": \"https://from-b\"\n}\n",
        )
        .unwrap();
        add_managed(&b, std::slice::from_ref(&rel)).unwrap();
        commit(&b, "b 修改 url").unwrap();

        let outcome = pull_merge(&b).unwrap();
        assert!(!outcome.merged);
        assert!(outcome.conflicts.contains(&rel));

        // 采用对方版本
        checkout_theirs(&b, &rel).unwrap();
        assert!(conflicts(&b).unwrap().is_empty());
        assert!(std::fs::read_to_string(b.join(&rel))
            .unwrap()
            .contains("https://from-a"));

        // 中止合并：回到本地提交内容并清除合并状态
        merge_abort(&b).unwrap();
        let st = status(&b).unwrap();
        assert!(!st.merging);
        assert!(conflicts(&b).unwrap().is_empty());
        assert!(
            st.files.is_empty(),
            "中止合并后应回到干净工作区: {:?}",
            st.files
        );
        assert!(std::fs::read_to_string(b.join(&rel))
            .unwrap()
            .contains("https://from-b"));

        // 无合并进行时再次 abort 视为成功
        merge_abort(&b).unwrap();

        // 从历史恢复被改坏的文件
        std::fs::write(b.join(&rel), "破坏内容\n").unwrap();
        assert!(status(&b).unwrap().files.iter().any(|f| f.path == rel));
        restore_file(&b, &rel).unwrap();
        assert!(std::fs::read_to_string(b.join(&rel))
            .unwrap()
            .contains("https://from-b"));
        assert!(status(&b).unwrap().files.is_empty());
    }
}
