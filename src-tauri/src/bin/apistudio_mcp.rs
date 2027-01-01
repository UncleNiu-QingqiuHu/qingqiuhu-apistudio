//! 独立的 MCP stdio 服务二进制：`apistudio-mcp`。
//! 其它 Agent 可通过 stdio 直接拉起，不监听任何网络端口。
//! 另提供只读的 `--check-workspace <目录>` 入口，供 CI 对工作区做引用一致性与文件格式校验。

use qingqiuhu_apistudio_lib::{db, index, store, workspace};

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
            if !report.format_ok {
                println!("格式版本：工作区格式版本高于当前程序支持的版本");
                failed = true;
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
                1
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
    if let Some(pos) = args.iter().position(|a| a == "--check-workspace") {
        let Some(dir) = args.get(pos + 1) else {
            eprintln!("用法: apistudio-mcp --check-workspace <工作区目录>");
            std::process::exit(2);
        };
        std::process::exit(check_workspace(dir));
    }
    qingqiuhu_apistudio_lib::mcp::run_stdio_from_env();
}
