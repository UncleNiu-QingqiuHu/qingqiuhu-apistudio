//! 独立的 MCP stdio 服务二进制：`apistudio-mcp`。
//! 其它 Agent 可通过 stdio 直接拉起，不监听任何网络端口。

fn main() {
    qingqiuhu_apistudio_lib::mcp::run_stdio_from_env();
}
