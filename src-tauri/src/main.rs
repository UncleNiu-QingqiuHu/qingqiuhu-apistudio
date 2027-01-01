// Prevents additional console window on Windows in release, DO NOT REMOVE!!
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

fn main() {
    // `--mcp` 启动 stdio MCP 服务（不创建窗口、不监听端口），供其它 Agent 直接拉起本程序接入。
    if std::env::args().any(|a| a == "--mcp" || a == "--mcp-stdio") {
        qingqiuhu_apistudio_lib::mcp::run_stdio_from_env();
        return;
    }
    // `--eval-script` 作为脚本沙箱子进程入口：主进程经 stdin 传入脚本与输入、经 stdout 取回结果。
    if std::env::args().any(|a| a == qingqiuhu_apistudio_lib::script::SCRIPT_WORKER_ARG) {
        qingqiuhu_apistudio_lib::script::run_script_worker();
        return;
    }
    qingqiuhu_apistudio_lib::run()
}
