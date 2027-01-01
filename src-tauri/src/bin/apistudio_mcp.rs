//! 独立的 MCP stdio 服务二进制：`apistudio-mcp`。
//! 其它 Agent 可通过 stdio 直接拉起，不监听任何网络端口。
//! 另提供只读的 `--check-workspace <目录>` 校验入口与 `--run` / `--list` 无界面执行器入口，
//! 供 CI 对工作区做引用一致性校验、目标发现与接口回归（退出码契约见 docs/headless-runner.md）。

use qingqiuhu_apistudio_lib::{db, headless, index, script, store, workspace};

fn check_workspace(dir: &str) -> i32 {
    let conn = match db::init_memory() {
        Ok(c) => c,
        Err(e) => {
            eprintln!("初始化校验环境失败: {e}");
            return 2;
        }
    };
    let path = std::path::Path::new(dir);
    if !path.is_dir() {
        eprintln!("工作区目录不存在: {dir}");
        return 2;
    }
    let uid = workspace::new_uid();
    if let Err(e) = conn.execute(
        "INSERT INTO workspaces (uid, name, path, remote_url, branch, active_env_uid, last_index_at, created_at) VALUES (?1, 'check', ?2, '', '', '', '', ?3)",
        rusqlite::params![uid, dir, db::now()],
    ) {
        eprintln!("登记校验工作区失败: {e}");
        return 2;
    }
    let ws_id = conn.last_insert_rowid();
    let _ = store::default_workspace_id(&conn);
    match index::verify_workspace(&conn, ws_id) {
        Ok(report) => {
            let mut failed = false;
            let mut exit = 1;
            if !report.format_ok {
                // 按三态给出准确方向：缺失 → 与 --list 一致的「不是工作区」并退出 2；
                // 过高 / 损坏 → 各自的原因说明并退出 1，不再一律指向「版本不兼容」。
                println!("{}", report.format_state.describe());
                failed = true;
                if report.format_state == index::MetaFormatState::Missing {
                    exit = 2;
                }
            }
            for f in &report.invalid_files {
                println!("非法文件：{f}");
                failed = true;
            }
            for d in &report.dangling {
                println!("悬空引用：{} {} {}", d.file, d.kind, d.detail);
                failed = true;
            }
            if !failed {
                println!("校验通过：没有悬空引用或非法文件");
                0
            } else {
                exit
            }
        }
        Err(e) => {
            eprintln!("校验失败: {e}");
            2
        }
    }
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    // 脚本沙箱子进程入口：预/后脚本以 current_exe --eval-script 拉起本二进制，
    // 必须在进入其它模式之前分流，否则 MCP 与无界面执行器下的脚本无法执行。
    if args.iter().any(|a| a == script::SCRIPT_WORKER_ARG) {
        script::run_script_worker();
        return;
    }
    if let Some(pos) = args.iter().position(|a| a == "--check-workspace") {
        let Some(dir) = args.get(pos + 1) else {
            eprintln!("用法: apistudio-mcp --check-workspace <工作区目录>");
            std::process::exit(2);
        };
        std::process::exit(check_workspace(dir));
    }
    match headless::parse_args(&args) {
        Ok(headless::Command::McpService) => qingqiuhu_apistudio_lib::mcp::run_stdio_from_env(),
        Ok(headless::Command::List { workspace, json }) => {
            std::process::exit(headless::run_list(workspace.to_string_lossy().as_ref(), json));
        }
        Ok(headless::Command::Run(opts)) => std::process::exit(headless::run_cli(*opts)),
        Err(e) => {
            eprintln!("参数错误: {e}");
            std::process::exit(3);
        }
    }
}
