[中文](<MCP>) · [English](<MCP-en>)

# MCP 接入外部客户端

## 是什么

MCP 服务把应用内的同一套 20 个工具以 **JSON-RPC 2.0 over stdio**（仅 stdio，不监听任何 HTTP 端口）开放给外部 AI 客户端——Claude Code、Cursor、Cline、Cherry Studio 等。接入后，你在 Cursor 里说"调一下用户列表接口"，它操作的正是本地 ApiStudio 里的同一个项目、同一套环境变量与同一份数据。

## 两种入口（任选其一）

1. 主程序加 `--mcp` 参数：`qingqiuhu-apistudio.exe --mcp`
2. 独立二进制：`apistudio-mcp.exe`

两者与桌面端**共用同一数据目录**：工作区文件是唯一事实源，`qingqiuhu-apistudio.db` 只是可重建的本地索引（默认位于可执行文件同级的 `Data` 目录，程序目录不可写时回退到用户数据目录下的 `Data` 子目录，也可用环境变量 `APISTUDIO_DB` 指向其它索引库）。应用内「设置 → MCP 服务」会按当前可执行文件路径生成可直接复制的配置 JSON。

## 客户端配置

以 Claude Code / Cursor / Cline / Cherry Studio 通用的 `mcpServers` 字段为例：

```json
{
  "mcpServers": {
    "qingqiuhu-apistudio": {
      "command": "C:\\path\\to\\qingqiuhu-apistudio.exe",
      "args": ["--mcp"]
    }
  }
}
```

或使用独立程序：

```json
{
  "mcpServers": {
    "qingqiuhu-apistudio": {
      "command": "C:\\path\\to\\apistudio-mcp.exe"
    }
  }
}
```

## 20 个可用工具

`list_projects`、`create_project`、`list_tree`、`get_api`、`create_api`、`update_api`、`delete_api`、`send_request`、`list_environments`、`upsert_environment`、`run_test_suite`、`run_flow`、`list_history`、`search_apis`、`generate_code`、`import_openapi`、`parse_curl`、`mock_status`、`mock_start`、`mock_stop`

覆盖项目与接口树的增删改查、请求发送、环境变量、测试与流程运行、历史搜索、代码生成、OpenAPI 导入、cURL 解析与 Mock 启停。

## 凭据保护

- **默认脱敏**：工具返回值统一过一层脱敏——认证五字段、`secret=true` 的环境变量、键名命中敏感词（authorization / token / password / secret / api_key / cookie 等）的值以及 URL 查询串中的敏感参数一律输出 `******`；`generate_code` 默认输出 `{{变量}}` 占位而不展开实际凭据。
- **明文白名单**：只有你在「设置 → 凭据保护」显式开启「允许 MCP 读取明文凭据」（默认关闭）后，读取类工具（`get_api`、`list_environments`、`parse_curl`、`generate_code` 传 `resolve_secrets=true`）才返回明文；**执行类与写入类工具在任何情况下都不回显凭据**。

## CI 场景

同一个二进制还支持 `--run <工作区> --suite <名称>` 无界面跑测试集，详见 [自动化测试与流程测试](<Testing>)。
