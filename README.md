# 青丘湖 API Studio（qingqiuhu-apistudio）

基于 Rust + Tauri 2 + Vue 3 的本地 API 调试与协作工作台，按 ApiPost 的核心工作流 1:1 复刻（项目 / 目录 / 接口树、多标签请求编辑、环境变量、脚本与断言、自动化测试、流程测试、Mock、历史、导入导出与代码生成），并额外内置 **API Agent** 与 **MCP 服务（仅 stdio，不监听任何 HTTP 端口）**。

## 为什么自己写

ApiPost 是 Electron 壳：内置 Chromium + Node.js，长时间运行后渲染进程内存只涨不跌。本项目把请求链路、脚本沙箱、存储全部放在 Rust 侧，WebView 只负责界面：

- HTTP 请求由 `reqwest 0.13`（rustls + ring，不依赖 OpenSSL / cmake）+ Tokio 发出，不经过 JS 堆；
- 响应体流式读取，超过 2 MB 只计数并截断，前端拿到的始终是安全副本；
- 脚本沙箱用纯 Rust 的 `boa_engine 0.22`，不嵌入 V8 / Node；
- 全部业务数据落在一个 SQLite 文件（WAL），GUI 与 MCP 共用同一个库。

## 功能总览

| 模块 | 能力 |
|---|---|
| 项目与接口树 | 多项目、无限级目录、接口树拖不动的稳定排序；新建 / 重命名 / 删除，删除有二次确认 |
| 请求编辑 | 多标签页；7 种方法；URL、Params、Headers、Cookies（逐行启停 + 描述）、Auth（none / Bearer / Basic / API Key / OAuth2）、9 种 Body（none / json / xml / text / html / form-data / urlencoded / GraphQL / binary）、预执行脚本、后执行脚本、断言 |
| 变量系统 | 优先级：全局变量 < 环境变量 < 运行时变量；`{{key}}` 支持 URL、Params、Headers、Cookies、Auth、Body、脚本；内置 `{{$timestamp}}`、`{{$isoTimestamp}}`、`{{$randomInt}}`、`{{$uuid}}`、`{{$randomString}}` |
| 脚本与断言 | 兼容 Postman / ApiPost 风格的 `pm.*`（`pm.variables / environment / globals`、`pm.request.*`、`pm.response.*`、`pm.test`、`pm.expect` 链式断言、`console.log`）；声明式断言支持状态码、耗时、响应体、JSONPath、响应头 |
| 响应查看 | 状态码 / 耗时 / 大小 / 截断标记 / 实际发出的请求；Pretty、原始文本、HTML 预览（沙箱 iframe）、响应头表格、Set-Cookie 解析、测试结果、控制台日志 |
| 自动化测试 | 测试用例（绑定接口 + 环境 + 覆盖断言，可单跑）与测试集（多用例批量跑，输出逐用例报告） |
| 流程测试 | 多步骤串联接口，步骤级断言覆盖，从响应中提取变量（JSONPath / 响应头 / 状态码 / 响应体全文）供后续步骤 `{{变量}}` 引用 |
| Mock 服务 | 本地 axum HTTP 服务（端口 ≥ 1024），按方法 + 路径精确匹配或 `/prefix/*` 前缀匹配，支持状态码、响应头、响应体与延迟，记录最近 200 条命中日志 |
| 历史记录 | 自动记录每次请求（方法、URL、状态、耗时、大小），支持过滤、重放、清空，按设置条数自动裁剪 |
| 导入导出 | 导出为自有 `apistudio` JSON 或 Postman Collection v2.1；导入自动识别 apistudio / Postman v2.1 / OpenAPI 3 / Swagger 2（含 `$ref`、`allOf`、示例 Body 生成），导入会新建项目并给出警告汇总 |
| cURL 解析与代码生成 | 解析 `curl` 命令为请求；把当前请求生成 curl / fetch / axios / Python requests / Rust reqwest / Go 代码（按当前环境变量替换） |
| API Agent | 兼容 OpenAI Chat Completions 协议（OpenAI、DeepSeek、通义千问兼容模式、Ollama、vLLM 等），工具调用循环 + 实时事件流（`assistant_text` / `tool_call` / `tool_result` / `assistant`） |
| MCP 服务 | JSON-RPC 2.0 over stdio（换行分隔，支持批量请求与通知），实现 `initialize`、`ping`、`tools/list`、`tools/call`、`resources/list`、`prompts/list`；与 Agent 共用同一套 20 个工具 |
| 外观与语言 | 浅色 / 深色两套主题由 CSS 变量全量驱动，顶部工作区、标签栏、左侧导航 rail 与侧栏均随主题切换（浅色下 rail 为 `#f4f6fa`、侧栏为白色，深色下为 `#0b0f15` 与 `#131820`），支持顶栏一键切换与设置页「外观」卡片选择，初次启动跟随系统 `prefers-color-scheme`，选择写入 `localStorage` 持久化；中英文界面由 `src/i18n.ts` 约 550 条词条覆盖全部视图、组件、对话框与 store 提示，顶栏 EN / 中 按钮与设置页卡片均可切换，并同步 `<html lang>` 且持久化 |
| 界面布局 | 根字号 14px，按钮 / 输入控件统一 34px 高、13.5px 字，页签 14px；左侧导航 rail 92px、侧栏 304px、顶栏 54px、标签栏 42px，各视图栅格使用 `minmax()` 弹性列并支持窄宽度换行；环境变量视图为左侧环境列表 + 右侧环境编辑 / 全局变量上下两栏；主窗口默认 1600×1000、最小 1360×760、启动居中 |
| 品牌图标 | `public/logo.svg` 采用 512×512 圆角 112 渐变底板、左上高光、右下辉光与主体投影的统一图标语言，保留双弧合围与中心四角星标识，深蓝渐变底板配青蓝 / 粉紫双色弧线，既作为页面 favicon 与顶栏 Logo，也经由 `pnpm tauri icon` 派生 `src-tauri/icons` 下的 Windows / macOS 全套图标 |

## MCP 服务（stdio，不监听 HTTP）

MCP 提供两种等价入口，任选其一：

1. 主程序加 `--mcp` 参数：`qingqiuhu-apistudio.exe --mcp`
2. 独立二进制：`apistudio-mcp.exe`

两者与桌面端读写同一个 SQLite 文件（Windows 默认 `%APPDATA%\com.qingqiuhu.apistudio\qingqiuhu-apistudio.db`），也可用环境变量 `APISTUDIO_DB` 指向其它库文件。协议版本协商支持 `2025-11-25`、`2025-06-18`、`2025-03-26`、`2024-11-05`。诊断日志只写 stderr，stdout 只输出 JSON-RPC 帧。

客户端配置示例（Claude Code / Cursor / Cline / Cherry Studio 等的 `mcpServers` 字段）：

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

应用内「设置 → MCP 服务」会按当前可执行文件路径生成可直接复制的配置 JSON。

MCP 工具清单：`list_projects`、`create_project`、`list_tree`、`get_api`、`create_api`、`update_api`、`delete_api`、`send_request`、`list_environments`、`upsert_environment`、`run_test_suite`、`run_flow`、`list_history`、`search_apis`、`generate_code`、`import_openapi`、`parse_curl`、`mock_status`、`mock_start`、`mock_stop`。

## 技术栈与版本

- 工具链：Rust 1.95（edition 2024，MSRV 1.85）、Node 22、pnpm 10
- 后端：`tauri 2`、`reqwest 0.13`（`rustls-no-provider` + `rustls 0.23 ring`）、`rusqlite 0.44`（bundled）、`tokio 1`、`boa_engine 0.22`、`axum 0.8`、`serde` / `serde_json`、`chrono 0.4`、`uuid 1`、`base64 0.23`、`urlencoding 2`、`regex 1`
- 前端：`vue 3.5.48`（`<script setup lang="ts">`）、`pinia 4.1.1`、`vite 8.4.6`、`@vitejs/plugin-vue 6.1.2`、`typescript 6.0.3`、`vue-tsc 3.4.5`、`@tauri-apps/api 2.13.0`、`@tauri-apps/cli 2.13.1`
- 版本号以 `package.json` 为唯一来源，改完执行 `pnpm version:sync` 同步到 `Cargo.toml`、`tauri.conf.json` 与 `Cargo.lock`

## 目录结构

```
src/                     Vue 3 前端
  App.vue                顶栏、导航、集合树、标签栏与全局弹窗
  api.ts                 所有 Tauri 命令的类型化封装
  types.ts               与 Rust 模型一一对应的类型
  i18n.ts                中英文词条字典与 t() / locale 切换
  theme.ts               明暗主题状态、应用与持久化
  styles.css             全局样式与浅色 / 深色 CSS 变量色板
  stores/app.ts          Pinia 状态（项目、环境、标签页、设置）
  components/            KvEditor / MethodSelect / AuthEditor / AssertEditor / ResponsePane / RequestTab / FolderNode
  dialogs/               CodeGenDialog / ImportDialog / ExportDialog
  views/                 TestsView / FlowsView / MockView / HistoryView / AgentView / EnvironmentsView / SettingsView
  dev/                   dev-only Mock 后端（mockBackend.ts / mockBoot.ts），仅 mock.html 入口加载
mock.html                配合 pnpm dev:mock 在普通浏览器中运行前端的 dev 入口
src-tauri/src/           Rust 后端
  model.rs               领域模型与默认值
  db.rs                  SQLite schema v2、CRUD 与旧版数据迁移
  variables.rs           变量合并、占位符替换与动态变量
  script.rs              boa_engine 沙箱与 pm.* 前导脚本
  assert.rs              声明式断言、JSONPath 与提取
  http.rs                请求构建与执行、流式读取与 2MB 截断
  runner.rs              测试用例 / 测试集 / 流程执行器
  mock.rs                axum 本地 Mock 服务
  convert.rs             cURL 解析、代码生成、导入导出
  tools.rs               Agent 与 MCP 共用的 20 个工具
  agent.rs               OpenAI 兼容工具调用循环
  mcp.rs                 MCP stdio JSON-RPC 服务
  runtime.rs             Core 运行时、数据目录与设置
  commands.rs            Tauri 命令
  lib.rs / main.rs / bin/apistudio_mcp.rs
```

## 开发与构建

```bash
pnpm install
pnpm tauri dev          # 开发模式（真实 Tauri 运行时）
pnpm dev:mock           # 浏览器内开发验证：打开 http://localhost:1420/mock.html，使用 dev-only Mock 后端
pnpm build              # 仅校验并构建前端（vue-tsc --noEmit && vite build），产物不含 mock 代码
cd src-tauri && cargo check && cargo test
pnpm tauri build        # 打包安装包
```

## 测试

- 前端自动化走查：基于 `pnpm dev:mock` 提供的 dev Mock 后端，用 Playwright（Chromium）逐页验证 8 个视图的全部按钮、页签、对话框、错误分支与主题 / 语言切换，并检测 1360×760 与 1600×1000 下的横向溢出。
- Rust 单元测试覆盖：变量替换与动态变量、断言与 JSONPath、脚本沙箱（pm.* 行为）、HTTP 执行（本地一次性 TCP 服务验证变量 / auth / cookie / query / 断言、表单 + Basic、2MB 截断、非法 URL）、Mock 匹配、cURL 解析、导入导出往返、MCP `initialize` / `tools/list` / `tools/call` / 未知方法。

## 许可

内部项目，未声明开源许可。
