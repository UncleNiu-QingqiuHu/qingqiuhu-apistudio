# 青丘湖 ApiStudio

**简体中文** | [English](README.md)

[![License](https://img.shields.io/badge/license-MIT-blue.svg)](LICENSE)
[![Version](https://img.shields.io/badge/version-0.6.8-blue.svg)](CHANGELOG.md)
[![Platform](https://img.shields.io/badge/platform-Windows%20%7C%20macOS%20%7C%20Linux-lightgrey.svg)](#快速开始)
[![Tauri](https://img.shields.io/badge/Tauri-2.x-24C8DB.svg)](https://tauri.app)
[![Vue](https://img.shields.io/badge/Vue-3.5-42b883.svg)](https://vuejs.org)

青丘湖 ApiStudio 是一款以内置小青助理为核心驱动力的本地 API 调试与协作工作台：小青助理兼容 OpenAI Chat Completions 协议，通过同一套 20 个工具在对话中直接创建与修改接口、发送请求、管理环境与 Mock、运行测试集与流程、生成调用代码并解析 cURL，同时以仅走 stdio 的 MCP 服务把同一套能力开放给 Claude Code、Cursor 等外部 AI 客户端；在此基础上，它完整覆盖项目 / 目录 / 接口树、请求编辑、环境变量、脚本与断言、自动化测试、流程测试、本地 Mock、接口文档、本地文件级协作、历史记录与导入导出，请求链路、脚本沙箱、测试执行与 SQLite 存储全部位于 Rust 侧、界面只由系统 WebView 渲染，数据完全保存在本机。

## 目录

- [界面预览](#界面预览)
- [为什么自研](#为什么自研)
- [特性](#特性)
- [快速开始](#快速开始)
- [MCP 服务](#mcp-服务)
- [数据存储](#数据存储)
- [技术栈](#技术栈)
- [项目结构](#项目结构)
- [开发与构建](#开发与构建)
- [测试](#测试)
- [发布与在线更新](#发布与在线更新)
- [贡献与反馈](#贡献与反馈)
- [许可](#许可)

## 界面预览

| 小青助理右侧面板 | 接口调试与响应查看 |
|---|---|
| ![AI Agent 右侧面板](docs/screenshots/ai-agent.png) | ![接口调试与响应查看](docs/screenshots/debug.png) |
| **自动化测试与用例运行结果** | **接口文档（Markdown / OpenAPI 3.0 / 静态 HTML）** |
| ![自动化测试](docs/screenshots/tests.png) | ![接口文档](docs/screenshots/docs.png) |
| **本地 Mock 服务** | **协作与变更记录** |
| ![Mock 服务](docs/screenshots/mock.png) | ![协作与变更记录](docs/screenshots/collab.png) |

## 为什么自研

传统 Electron 壳客户端内置 Chromium + Node.js，长时间运行后渲染进程内存只涨不跌；本项目把请求链路、脚本沙箱、测试执行与存储全部移到 Rust 侧，WebView 只负责界面：

- HTTP 请求由 `reqwest`（rustls + ring，不依赖 OpenSSL / cmake）与 Tokio 发出，不经过 JS 堆；
- 响应体流式读取，超过 2 MB 只计数并截断，前端拿到的始终是安全副本；
- 脚本沙箱使用纯 Rust 的 `boa_engine`，不嵌入 V8 / Node，Agent 的工具调用与测试执行同样在 Rust 侧完成；
- 全部业务数据以工作区文本文件为唯一事实源（默认工作区位于数据目录的 `workspace/` 下），SQLite（WAL 模式）只作为本地可重建的索引，GUI 与 MCP 进程共用同一索引库，不依赖任何云端服务。

## 特性

### 小青助理与自动化

- **API Agent**：兼容 OpenAI Chat Completions 协议（OpenAI、DeepSeek、通义千问兼容模式、Ollama、vLLM 等），在应用内以工具调用循环驱动真实操作，并通过实时事件流回显工具调用、工具结果与回合级助手文本（非 token 级流式，不展示模型内部推理内容）；工具集覆盖项目与接口树的查询和增删改、请求发送、环境变量、测试集与流程的运行、历史搜索、代码生成、OpenAPI 导入、cURL 解析以及 Mock 启停，Agent 只能看到本地数据库里的内容，发出的请求同样经过当前环境与变量；面板常驻右侧且默认收起，可拖动分隔条调宽并在收起与展开之间保留对话、实时事件记录与输入草稿。
- **MCP 服务**：JSON-RPC 2.0 over stdio（仅 stdio，不监听任何 HTTP 端口），与 API Agent 共用同一套 20 个工具，实现 `initialize`、`ping`、`tools/list`、`tools/call`、`resources/list` 与 `prompts/list`，可直接接入 Claude Code、Cursor、Cline、Cherry Studio 等客户端，接入方式见 [MCP 服务](#mcp-服务)。

### 接口调试

- **快速了解文档**：接口树顶部置顶内置的「快速了解 青丘湖 ApiStudio」Markdown 文档，包含什么是青丘湖 ApiStudio、快速发送一个请求、设计 & Mock、调试、一键压测、自动化测试、接口文档、如何邀请协作与最佳实践九个章节，左侧目录由二级标题自动生成、点击即可跳转到对应章节，并随界面语言切换中英文。
- **项目与接口树**：项目通过顶栏的项目下拉框切换，左侧接口树只展示当前项目的目录与接口并支持无限级目录；侧栏宽度可按住右侧分隔条自由拖动（220–560px，双击复位）并持久化；接口与目录的增删改有二次确认，当前打开的请求在树中以淡蓝背景高亮，树头部以单个「+ 新建 ▾」下拉菜单统一提供「新建接口 / 新建目录」。
- **示例接口**：首次启动（新建数据库）或从旧版本升级时，在接口树顶部（快速了解文档下方）置顶「示例接口」分组，内置 6 个指向内置 Mock 服务的示例接口（用户列表、用户详情、创建用户、更新用户、删除用户、当前登录用户）与 6 条配套 Mock 规则，启动 Mock 即可直接发送并验证断言；每个示例接口都可以删除（进入回收站，可在回收站恢复），全部删除后分组保留空态提示且重启不会重新生成。
- **接口右键菜单**：在接口树（含置顶示例接口分组与项目根接口）右键接口弹出菜单，提供分享（复制该接口的 OpenAPI 3.0 片段，含当前环境解析出的 `servers`）、复制为 cURL、复制为 Fetch 代码、复制到其他项目（选择目标项目与目录后新建副本）、移动至（选择目标项目与目录，已打开的标签同步更新归属）、复制（复制解析变量后的接口 URL）、克隆（同目录生成「副本」并打开）与删除（二次确认后进入回收站）；支持 Esc 与点击外部关闭，并按视口边界自动调整位置。
- **目录右键菜单**：右键接口树中的目录弹出菜单，提供「新建」子菜单（HTTP 新建接口、GraphQL 以 POST + GraphQL 请求体新建、目录新建子目录）、「粘贴接口/文本」（粘贴 cURL 命令或 http(s) 地址，解析后保存到该目录并自动打开）、「全部运行」（按当前环境顺序运行目录及子目录下全部接口，结束后汇总成功与失败数量，不写入请求历史）、「分享」（把目录下全部接口合并为一份 OpenAPI 3.0 文档复制到剪贴板）、「复制到其他项目」（递归复制目录、子目录与接口）、「移动至」（同项目换父目录或跨项目移动，子目录与接口归属一并跟随并同步已打开标签，Mock 规则、测试用例与历史仍留在原项目）、「复制」（同级生成「{name} 副本」并递归复制子目录与接口）、「编辑」（重命名）与「删除」（二次确认后连同子目录与接口进入回收站）。
- **请求编辑**：支持 7 种 HTTP 方法，URL（后接 HTTP/1.1 与 HTTP/2 协议版本切换并随接口保存，响应区显示实际协商版本）、Params、Headers、Cookies（逐行启停与描述）、Auth（none / Bearer / Basic / API Key / OAuth2）与 9 种 Body（none / JSON / XML / text / HTML / form-data / urlencoded / GraphQL / binary），可挂载预执行脚本、后执行脚本与断言。
- **项目 / 目录统一参数**：项目与目录可分别配置统一的 Header、Query、Cookie 与认证（项目由顶部「编辑」弹窗统一完成重命名、统一参数设置与删除，目录经右键「统一参数…」进入，共用 Header / 查询参数 / Cookie / 认证四页签编辑器），其下接口未配置同名 Key 或认证时自动继承，Header / Query / Cookie 优先级为接口自身 > 子目录 > 上级目录 > 项目，同名 Key 按大小写规则覆盖、在接口中以同名禁用行可屏蔽继承；认证为整体配置，接口自身选择认证方式即覆盖，否则就近继承最近一层已配置的统一认证；调试面板的 Header / Query / Cookie 页签列出将继承的条目及来源、认证页签提示将继承的统一认证，发送请求、下载、测试、流程与 Agent 调用均使用合并后的生效定义。
- **接口工作区布局**：顶部为已打开接口的标签栏（方法徽标、名称、未保存圆点、关闭按钮与新建按钮，支持中键关闭、滚轮横向滚动、激活标签自动滚入视野，右键菜单提供克隆当前标签、关闭当前 / 所有 / 其他标签、强制关闭与保存所有标签），其下依次排列功能区（设计 / 调试 / 接口用例 / 一键压测 / Mock 五种模式、接口状态下拉与行内修改接口名）、请求方法与 URL 及发送 / 保存行、参数页签（Header / Query / Body / 认证 / Cookie / 预执行脚本 / 后执行脚本 / 断言）、字段值编辑区与响应区；响应区页签行右侧直接显示状态码、耗时、大小与测试统计，美化视图按行号展示并在超大响应时回退为纯文本；接口状态（开发中 / 已完成 / 已废弃）持久化在 `apis.status` 列（schema v5，旧库自动补列并回填开发中），「设计」模式集中维护接口描述、参数、请求体与断言。
- **响应查看**：展示状态码、耗时、实际协商的 HTTP 协议版本、大小、截断标记与实际发出的请求，状态码左侧提供绿色下载按钮把响应文件按原始字节流保存到系统下载目录（支持二进制文件、自动推断文件名且不覆盖同名文件），并支持 Pretty、原始文本、沙箱 iframe 中的 HTML 预览、响应头表格、Set-Cookie 解析、测试结果与控制台日志。
- **变量系统**：优先级为全局变量 < 环境变量 < 运行时变量，`{{key}}` 可用于 URL、Params、Headers、Cookies、Auth、Body 与脚本，内置 `{{$timestamp}}`、`{{$isoTimestamp}}`、`{{$randomInt}}`、`{{$uuid}}`、`{{$randomString}}` 动态变量。
- **Cookie 罐**：响应里的 `Set-Cookie` 按项目隔离自动保存，未显式填写 Cookie 头或 Cookie 页签时自动回传到同域同路径的后续请求，可在设置页查看条数并一键清除，仅保存在本次会话内存中不落盘。
- **脚本与断言**：兼容 Postman 风格的 `pm.*`（`pm.variables / environment / globals`、`pm.request.*`、`pm.response.*`、`pm.test`、`pm.expect` 链式断言与 `console.log`），声明式断言覆盖状态码、耗时、响应体、JSONPath 与响应头。
- **历史与最近**：每次请求都会记录方法、URL、状态、耗时与大小，历史视图支持过滤、重放、清空并按设置条数自动裁剪；导航栏顶部「最近」以左侧抽屉列出最近 20 条历史（含方法、名称、URL、状态码、耗时与时间），点击即可打开对应接口或按临时请求重放。
- **回收站**：删除接口会软删除并进入回收站，默认保留 90 天，启动与打开回收站时自动清理超期记录并清空测试用例引用；删除目录时目录内接口一并进入回收站；回收站支持恢复（原目录已删除时挂回项目根目录）、彻底删除与清空，后两者需要二次确认。

### 测试、流程与 Mock

- **自动化测试**：测试用例绑定接口、环境与覆盖断言并支持单条运行，测试集批量运行多个用例并输出逐用例报告。
- **接口用例**：接口页的「接口用例」模式按当前接口筛选测试用例，可用当前断言一键新建用例并逐条运行，展示状态码、耗时与每条断言的通过情况，未保存的请求会先引导保存为接口。
- **一键压测**：接口页的「一键压测」模式按当前请求定义在 Rust 侧直接并发发送请求（并发 1–200、总请求数 1–10000，不经过界面 IPC，仍包含脚本、断言与客户端开销），实时展示完成进度，结束后汇总成功率、QPS、总耗时、平均 / P50 / P95 / P99 / 最大耗时、状态码分布、耗时区间分布与错误样本；压测请求不写入请求历史也不回写环境变量，可随时停止并按已完成样本出结果。
- **流程测试**：多个步骤串联接口，步骤级断言可覆盖，并可从响应中按 JSONPath、响应头、状态码或响应体全文提取变量供后续步骤引用。
- **Mock 服务**：本地 axum HTTP 服务（端口 ≥ 1024），按方法与路径精确匹配或 `/prefix/*` 前缀匹配，可配置状态码、响应头、响应体与延迟，保留最近 200 条命中日志；在设置中修改 Mock 端口时，环境变量与全局变量里指向 `http://127.0.0.1:<旧端口>` 或 `http://localhost:<旧端口>` 的地址会自动改到新端口并保留后续路径与查询串。；接口页的「Mock」模式按当前请求路径筛选与新建规则，并可直接启停服务与复制 Mock 地址；所有响应自动附带 CORS 头：请求不带 `Origin` 时为 `*`，带回环来源（localhost / 127.0.0.1 / [::1]）时回显该来源并允许凭据，带外部网页来源时刻意不给 `ACAO`、由浏览器拦截跨源读取；浏览器跨源预检以 204 短路返回且不写入命中日志。

### 文档与协作

- **接口文档**：按项目生成 Markdown、OpenAPI 3.0 JSON 与自包含静态 HTML 三种格式，并支持实时预览；Markdown 在界面内以渲染后的文档视图展示（标题、列表、表格、代码块等），OpenAPI 含 `paths` / `parameters` / `requestBody` / `securitySchemes` / `responses` 与 `x-assertions` 等扩展，HTML 为单文件内联样式可直接分发；支持复制全文与导出到数据目录下的 `exports/`，认证头等敏感值自动脱敏而模板变量原样保留。
- **分享与 Git 工作区协作**：项目数据以工作区目录下的文本 JSON 文件为唯一事实源、SQLite 作为可重建的本地索引；「分享」视图保留带 FNV-1a 校验和的分享包导出与导入为新项目（分享包中凭据字段恒为空、导入总是生成新项目并重映射用例与流程引用），合并能力已整体移除；「协作」视图以 Git 仓库为通道，支持工作区的创建、附加与克隆，启用协作后提供状态与差异、提交、默认只快进拉取与分叉时显式拉取并合并、推送、逐文件冲突解决、历史查看与从历史恢复文件以及校验工作区，凭据剥离到应用数据目录的本地加密覆盖文件（`.secret` 密文）并不写入仓库文件，提交前扫描暂存区凭据并校验悬空引用；未启用 Git 的工作区删除接口时进入回收站，协作工作区删除直接删文件并由 Git 历史回滚；变更记录已下线，操作历史以 Git 提交为准。
- **导入导出**：导入自动识别 apistudio、Postman v2.1、OpenAPI 3 与 Swagger 2（含 `$ref`、`allOf` 与示例 Body 生成）并新建项目、给出警告汇总；导出支持自有 `apistudio` JSON 与 Postman Collection v2.1。
- **cURL 与代码生成**：可把 `curl` 命令解析为请求，也可把当前请求以右侧抽屉形式生成 16 种语言与格式的示例代码（cURL、HTTP、PowerShell、JavaScript fetch / axios、Python requests、Java HttpClient / OkHttp、Kotlin OkHttp、C# HttpClient、PHP cURL、Ruby Net::HTTP、Go net/http、Rust reqwest、Swift URLSession、Dart http），语言按生态分组、记住上次选择并按当前环境变量替换占位符。

### 桌面体验

- **外观与语言**：浅色 / 深色两套主题由 CSS 变量驱动并覆盖全部界面，首次启动跟随系统 `prefers-color-scheme`；中英文界面覆盖所有视图、组件、对话框与提示，可在顶栏或设置页切换并同步 `<html lang>`。
- **系统托盘与关闭行为**：关闭窗口时按偏好处理，默认每次询问（最小化到托盘 / 直接退出 / 取消，可勾选记住选择），选择最小化后每次关闭直接隐藏到托盘；托盘左键恢复并置前主窗口，右键菜单提供「显示主窗口」与「退出」，偏好保存在数据目录 `window.json` 并可在「设置 → 窗口与托盘」中切换。
- **在线更新**：基于官方 `tauri-plugin-updater`，启动后延迟 8 秒进行首轮检查、此后每 6 小时复查，发现新版本默认后台下载并完成 minisign 验签，停在「待安装」由用户确认后安装重启，支持自动检查 / 自动下载开关、手动检查、重试下载以及下载进度与更新说明展示。
- **关于与许可**：状态栏右侧提供「关于」与「许可」入口，关于页展示 Logo、版本、平台、作者联系方式、数据目录、版权声明与在线更新卡片，许可页展示编译期嵌入的 MIT 许可全文并支持一键复制。

## 快速开始

### 下载安装

前往 [GitHub Releases](https://github.com/UncleNiu-QingqiuHu/qingqiuhu-apistudio/releases) 下载与系统对应的安装包（Windows 为 NSIS 安装器）后直接安装运行；数据优先落在可执行文件同级的 `Data` 目录，只使用默认工作区时把整个 `Data` 目录拷走即可迁移或备份全部数据。

### 从源码运行

需要 Rust 1.85+（edition 2024，开发环境为 1.95）、Node 22 与 pnpm 10，Windows 还需系统自带或已安装的 WebView2 Runtime：

```bash
pnpm install
pnpm tauri dev          # 开发模式（真实 Tauri 运行时）
pnpm dev:mock           # 浏览器内开发验证：打开 http://localhost:1420/mock.html
pnpm build              # 仅校验并构建前端（vue-tsc --noEmit && vite build）
pnpm tauri build        # 打包安装包
```

Rust 侧检查与单元测试：`cd src-tauri && cargo check && cargo test`。更多说明见 [开发与构建](#开发与构建)。

### 启用小青助理

在「设置 → 小青助理模型」中填入兼容 OpenAI Chat Completions 协议的 Base URL、API Key 与模型名（OpenAI、DeepSeek、通义千问兼容模式、Ollama、vLLM 等均可），点击「测试连接」确认可用后，展开右侧小青助理面板即可在对话中创建与修改接口、发送请求、运行测试与流程，对话框底部的模型下拉只列在设置里点击「刷新模型」后从服务商获取的真实模型（服务商 `/models` 接口），思考强度（低 / 中 / 高 / 极致，默认中）可直接切换并保存到设置，设置页还可选择 300K / 600K / 900K 的上下文窗口（默认 600K），发送为圆形纸飞机按钮，输入框顶部可拖拽拉伸高度；如果只想让外部 AI 客户端调用，按 [MCP 服务](#mcp-服务) 配置 stdio 入口即可。

### 首次启动与内置示例

首次启动（新建数据库）会创建「默认项目」，并在接口树顶部置顶「示例接口」分组，写入 6 个示例接口（用户列表、用户详情、创建用户、更新用户、删除用户、当前登录用户）与 6 条同名 Mock 规则，默认环境附带 `baseUrl=http://127.0.0.1:3658` 与 `token=demo-token` 两个变量；从旧版本升级且尚无示例标记的数据库会补种一次示例并补齐这两个环境变量，示例只在首次写入，用户删除后重启不会重新生成，已有项目也不会被追加更多业务数据。启动内置 Mock 服务后即可无需外网直接发送示例请求并验证断言。

## MCP 服务

MCP 提供两种等价入口，任选其一：

1. 主程序加 `--mcp` 参数：`qingqiuhu-apistudio.exe --mcp`
2. 独立二进制：`apistudio-mcp.exe`

两者与桌面端共用同一数据目录：工作区文件是唯一事实源，`qingqiuhu-apistudio.db` 是可重建的本地索引（默认位于软件同级的 `Data` 目录，程序目录不可写时回退到用户数据目录下的 `Data` 子目录），也可用环境变量 `APISTUDIO_DB` 指向其它索引库。协议版本协商支持 `2025-11-25`、`2025-06-18`、`2025-03-26` 与 `2024-11-05`，诊断日志只写 stderr，stdout 只输出 JSON-RPC 帧。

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

**凭据出口默认脱敏**：MCP 工具返回值统一过一层脱敏，认证五字段（`bearer_token`、`basic_username`、`basic_password`、`api_key_value`、`oauth2_token`）、`secret=true` 的环境变量、键名命中敏感词（`authorization`、`token`、`password`、`secret`、`api_key`、`apikey`、`cookie`）的键值行以及 URL 查询串中的敏感参数值一律输出 `******`；`generate_code` 默认输出 `{{变量}}` 占位而不展开实际凭据。只有用户在「设置 → 凭据保护」显式开启「允许 MCP 读取明文凭据」（默认关闭）后，读取类工具（`get_api`、`list_environments`、`parse_curl`、`generate_code` 传 `resolve_secrets=true`）才返回明文，执行类与写入类工具在任何情况下都不回显凭据。

可用工具共 20 个：`list_projects`、`create_project`、`list_tree`、`get_api`、`create_api`、`update_api`、`delete_api`、`send_request`、`list_environments`、`upsert_environment`、`run_test_suite`、`run_flow`、`list_history`、`search_apis`、`generate_code`、`import_openapi`、`parse_curl`、`mock_status`、`mock_start`、`mock_stop`。

## 数据存储

- 数据模型：工作区文本文件为唯一事实源（默认工作区位于数据目录的 `workspace/` 下），索引库 `qingqiuhu-apistudio.db`（SQLite，WAL 模式）与 `update.json`（在线更新偏好）、`window.json`（关闭行为偏好）一起放在可执行文件同级的 `Data` 目录，运行日志按天写入 `Data/logs/`（保留 14 天），只使用默认工作区时把整个 `Data` 目录拷走即可迁移或备份，附加或克隆到其他路径的 Git 工作区需单独备份；
- 程序目录不可写（如安装到 Program Files、macOS `.app` 包内或只读挂载）时自动回退到系统用户数据目录下的 `Data` 子目录，关于页「数据目录」会显示当前模式；
- 首次以 `Data` 新布局启动时，若 `Data` 目录尚无数据库而旧版可执行文件同目录或旧用户数据目录已有，会把数据库、`workspace/`、`local-secrets/`、`keystore/` 与两个偏好文件复制过来，原目录保留不删，并在关于页提示；
- 环境变量 `APISTUDIO_DB` 可将数据库指向其它路径（测试与多实例使用），GUI 与 MCP 进程遵循同一规则；
- 跨语句写操作（删除项目 / 目录 / 接口 / 环境 / 用例、历史写入与裁剪、环境变量合并等）统一包在 `BEGIN IMMEDIATE` 事务中，任一步失败整体回滚；GUI 与 MCP 跨进程并发遇到锁竞争时按 25 ms 起步指数退避重试最多 6 次，`busy_timeout` 为 15 秒。

### 凭据保护（加密存储口径）

- **加密范围**：接口、目录与项目统一参数里 `AuthConfig` 的五个字段（`bearer_token`、`basic_username`、`basic_password`、`api_key_value`、`oauth2_token`），环境变量中勾选了「密钥」（`secret=true`）的值，以及小青助理模型配置的 API Key（`settings.agent.api_key`，`meta.settings` 里恒为空，密文存 `local-secrets/_global/<作用域 uid>.secret`）；其余内容不在加密范围，按明文保存，包括未勾选密钥的环境变量、Header / Query / Cookie / Body 中的键值（即使键名像令牌）、全局变量、Mock 规则、请求历史 URL 中未被掩码的普通参数、脚本与描述文本。
- **单一密文副本**：凭据密文只保存在数据目录下 `local-secrets/<工作区 id>/<实体 uid>.secret` 与全局设置作用域 `local-secrets/_global/<作用域 uid>.secret`（模型 API Key）；SQLite 索引列（`apis.spec`、`environments.vars`、`projects.shared`、`folders.shared`）与工作区仓库文件只保存剥离后的定义，读取时在 Rust 侧解密水合回内存模型，历史明文索引随 schema v8 重建一并清除，旧版遗留的明文 `local-secrets/*.json` 与旧项目 / 目录文件里的明文统一参数认证会在启动或重建索引时自动迁移为 `.secret` 密文并改写为剥离形态。
- **密文格式**：`enc:v1:<base64url(nonce||ciphertext||tag)>`，算法 XChaCha20-Poly1305，每次写入随机 24 字节 nonce，AAD 绑定「工作区 uid + 实体 uid + 字段名」，密文被复制到其它实体或行会解密失败而不会串用；解密失败直接报错列出实体与字段，静默不回退为空值或明文。
- **主密钥**：每个数据目录一把 32 字节随机密钥，保存在 `<数据目录>/keystore/`，Windows 用 DPAPI（当前用户，`master.key.dpapi`）、macOS 用钥匙串（条目名按数据目录路径哈希隔离）、Linux 用 0600 文件（仅隔离其他系统账号，界面明示降级）；主密钥缺失或损坏时拒绝自动生成新主密钥并提示「清除本工作区凭据」后重新录入；换设备、换用户或把数据目录拷到另一台机器时无法解密，需重新录入凭据；模型 API Key 无法解密时应用仍可启动，设置页给出红色告警且保留原密文，不静默回退明文；旧库（schema 7/8）重建时旧明文模型 API Key 自动迁入加密覆盖，无需重填。
- **设置 → 凭据保护**：显示当前主密钥保护载体与是否就绪，提供「允许 MCP 读取明文凭据」开关（默认关闭）、「清除本工作区凭据」（同时清除模型 API Key 的全局加密覆盖）与「重建主密钥」（仅当数据目录没有已加密凭据时允许）。

## 技术栈

- **前端**：Vue 3.5（`<script setup lang="ts">`）、Pinia 4、Vite 8、TypeScript 6、vue-tsc 3、`@tauri-apps/api` 2
- **后端**：Tauri 2、tokio 1、reqwest 0.13（`rustls-no-provider` + `rustls 0.23 ring`）、rusqlite 0.44（bundled）、boa_engine 0.22、axum 0.8、serde / serde_json、chrono、uuid、base64、urlencoding、regex
- **工具链**：Rust 1.85+（edition 2024）、Node 22、pnpm 10
- 版本号以 `package.json` 为唯一来源，修改后执行 `pnpm version:sync` 同步到 `Cargo.toml`、`tauri.conf.json` 与 `Cargo.lock`

## 项目结构

```
docs/screenshots/           README 界面预览使用的 1600×1000 截图
docs/cicd-release.md        CI/CD 自动发版说明（流水线、Secrets、发版 SOP 与回滚）
.github/workflows/          ci.yml（三平台测试与版本校验）与 release.yml（v* 标签四平台自动发版）
assets/                     随 Release 分发的代码签名根证书 QingqiuhuCodeSignRootCA.cer
scripts/                    版本同步 sync-version.mjs、发布辅助 scripts/ci/release.mjs、Windows 签名构建 sign-release.ps1、图标生成 gen-icons.py
src/                        Vue 3 前端
  App.vue                   应用外壳：顶栏、导航、接口树与全局弹窗
  api.ts / types.ts         Tauri 命令的类型化封装与模型类型
  i18n/                     按领域拆分的中英文词条字典（common / request / agent / settings 等）与语言切换
  theme.ts / styles.css     明暗主题状态与全局样式
  updater.ts                在线更新状态、事件订阅与进度
  utils/markdown.ts         轻量 Markdown 渲染（快速了解文档用）
  quickstart/               内置快速了解文档（quickstart.zh.md / quickstart.en.md）
  stores/app.ts             Pinia 状态（项目与全部接口树快照、环境、设置等）
  components/               通用组件（KvEditor / MethodSelect / AuthEditor / AssertEditor /
                            ResponsePane / RequestTab / FolderNode / AiPanel / UpdaterCard）
  dialogs/                  对话框（CodeGenDialog / ImportDialog / ExportDialog）
  views/                    视图（快速了解、文档、分享、协作、测试、流程、Mock、历史、环境变量、
                            回收站、设置、关于、许可）
  dev/                      仅 mock.html 加载的浏览器内 Mock 后端
mock.html                   配合 pnpm dev:mock 的浏览器内预览入口
src-tauri/src/              Rust 后端
  model.rs                  领域模型与默认值
  db.rs                     SQLite schema、CRUD、回收站与旧版迁移
  vault.rs                  凭据保险库：加密覆盖读写、旧明文覆盖迁移、模型剥离与水合
  redact.rs                 MCP / Agent 出口凭据脱敏与历史 URL 敏感参数掩码
  variables.rs / script.rs / assert.rs   变量替换、脚本沙箱与断言
  http.rs / runner.rs       请求执行与测试 / 流程运行器
  mock.rs / docs.rs / collab.rs / cookies.rs / perf.rs
                            本地 Mock（含 CORS）、接口文档生成、文件级协作、按项目 Cookie 罐与 Rust 侧压测
  convert.rs / tools.rs / agent.rs / mcp.rs
                            cURL 解析与代码生成、Agent / MCP 工具、模型调用循环与 stdio 服务
  runtime.rs / commands.rs / tray.rs / updater.rs / about.rs
                            运行时与数据目录、Tauri 命令、系统托盘、在线更新与关于信息
  bin/apistudio_mcp.rs      独立 MCP 二进制
  lib.rs / main.rs          库入口与主程序入口
  crates/qqhu-codesign/     纯 Rust Authenticode / RFC 3161 数字签名库与 qqhu-codesign 命令行
  crates/qqhu-secret/       主密钥保管（DPAPI / 钥匙串 / 0600 文件）与 XChaCha20-Poly1305 加解密，兼条目式凭据存取
```

## 开发与构建

```bash
pnpm install                                # 安装前端依赖
pnpm tauri dev                              # 开发模式（真实 Tauri 运行时）
pnpm dev:mock                               # 浏览器内开发验证：打开 http://localhost:1420/mock.html
pnpm build                                  # 前端类型检查与构建（vue-tsc --noEmit && vite build）
pnpm tauri build                            # 打包安装包
cd src-tauri && cargo check && cargo test   # Rust 侧检查与单元测试
```

- `pnpm dev:mock` 使用 `src/dev/` 中的 dev-only Mock 后端，可在普通浏览器中验证全部界面而不启动 Tauri，`pnpm build` 的产物不含 mock 代码。
- 前端视图通过 `src/api.ts` 调用 Tauri 命令，Rust 侧命令集中在 `src-tauri/src/commands.rs`，GUI 与 MCP 共用 `src-tauri/src/runtime.rs` 中的 `Core`。
- 应用图标与安装器配图：`public/logo.svg` 与 `src-tauri/icons/` 下各档 PNG、ICO、ICNS、`Square*Logo.png`、`StoreLogo.png` 及 NSIS / WiX 配图统一由 `python scripts/gen-icons.py` 生成（依赖 Pillow，不进入运行时依赖）；更换图标后打包前需执行 `touch src-tauri/build.rs`（或 `cargo clean -p qingqiuhu-apistudio`）触发 Windows 资源重编，否则 Cargo 不会因 `icon.ico` 变化重链主程序，exe 仍保留旧图标（NSIS 安装包直接读取 `icon.ico`，不受影响）。

## 测试

- **前端自动化走查**：基于 `pnpm dev:mock` 提供的 dev Mock 后端，用 Playwright（Chromium）逐页验证各视图的按钮、页签、对话框、错误分支与主题 / 语言切换，并检测 1360×760 与 1600×1000 下的横向溢出。
- **Rust 单元测试**：覆盖变量替换与动态变量、断言与 JSONPath、脚本沙箱（`pm.*` 行为、死循环循环限额与子进程隔离）、HTTP 执行（本地一次性 TCP 服务验证变量 / Auth / Cookie / Query / 断言、表单 + Basic、2 MB 截断、非法 URL、Cookie 罐往返与作用域隔离）、Mock 匹配与 CORS 预检、Rust 侧压测统计、Agent 写操作审批、cURL 解析、导入导出往返、MCP 协议方法、SQLite 迁移与回收站、在线更新偏好与状态序列化、关闭行为枚举等；CI 在 Ubuntu 任务上额外执行 `cargo clippy --workspace --all-targets -- -D warnings`。

## 发布与在线更新

- 自动发版：推送到 `main` 的提交与拉取请求触发 `.github/workflows/ci.yml`（版本号四处一致校验、前端类型检查与构建、Windows / Ubuntu / macOS Intel 三平台 Rust 工作区全量测试），推送 `v*` 标签触发 `.github/workflows/release.yml`（`verify` 校验标签、四处版本号与 CHANGELOG 条目一致，`build` 四平台并行构建并在 Windows 完成 Authenticode 与更新签名，`publish` 合并 `latest.json` 并创建或更新带 `latest` 标记的 GitHub Release，最后在线校验四平台签名与资产可达），完整流程、Secrets 清单、发版 SOP 与回滚步骤见 [docs/cicd-release.md](docs/cicd-release.md)；
- 更新清单地址：`https://github.com/UncleNiu-QingqiuHu/qingqiuhu-apistudio/releases/latest/download/latest.json`，可用环境变量 `APISTUDIO_UPDATE_ENDPOINT` 覆盖为内网镜像或灰度地址；
- 签名校验：`src-tauri/tauri.conf.json` 的 `plugins.updater.pubkey` 内置 minisign 公钥，`requireSignedVersion` 要求清单版本与安装包签名中的受信任版本一致，签名不匹配或下载不完整不会进入可安装状态；
- 签名私钥与代码签名：更新签名私钥为带口令的 `.keys/updater-v2.key`（口令 `.keys/updater-v2.key.pass`），Windows 代码签名 PFX 为 `.keys/codesign-ci.pfx`（口令 `.keys/codesign-ci.pfx.pass`），两者均已由 `.gitignore` 排除且不得入库，CI 通过 `TAURI_SIGNING_PRIVATE_KEY`、`TAURI_SIGNING_PRIVATE_KEY_PASSWORD`、`QQHU_CODESIGN_PFX_BASE64`、`QQHU_CODESIGN_PFX_PASSWORD` 四个 Repository Secrets 注入；私钥或口令丢失后已安装用户将无法再收到在线更新，须与密码管理器同步备份；
- 代码签名：Windows 主程序、NSIS 安装包与 NSIS 卸载器（`uninstall.exe`，打包时通过 Tauri 的 `!uninstfinalize` 钩子在编译期签名）使用仓库内 `qqhu-codesign` 与自签根 CA `Qingqiuhu Digital Signature Root CA` 签名，根证书 `assets/QingqiuhuCodeSignRootCA.cer` 随每个 Release 资产分发，域内机器经 GPO 把该根证书部署到「受信任的根证书颁发机构」后 UAC 与资源管理器才显示受信任发布者，未部署前会提示未知发布者；
- 安装方式：Windows 由 NSIS 安装器以 `passive` 模式覆盖安装并在进程退出后接管，macOS / Linux 安装后由应用自动重启；
- 发版步骤：修改代码后只改 `package.json` 的版本号并执行 `pnpm version:sync`（同步 `src-tauri/Cargo.toml`、`src-tauri/tauri.conf.json` 与 `src-tauri/Cargo.lock`），在 `CHANGELOG.md` 顶部新增 `## [<版本>] - <日期>` 段落，提交并推送 `main` 等 CI 全绿后再执行 `git tag -a v<版本> -m "v<版本>" && git push origin v<版本>`，Release 工作流自动完成四平台构建、签名、清单合并与发布，不再需要本机手工打包或上传；
- 本地预验证：`node scripts/ci/release.mjs check --tag v<版本>` 可在打标签前核对版本一致性，`scripts/sign-release.ps1` 可在本机按「构建 `--no-bundle` → 写 NSIS bundle 标记 → 签载荷 → 打包 `--no-binary-patching` → 签安装包 → 重算更新 `.sig`」顺序演练完整（追加 `-VerifyUninstaller` 会把安装包静默安装到临时目录并用 `qqhu-codesign verify` 校验生成的 `uninstall.exe` 再静默卸载）的 Windows 签名构建。

## 贡献与反馈

- 问题反馈与功能建议请提交到 [GitHub Issues](https://github.com/UncleNiu-QingqiuHu/qingqiuhu-apistudio/issues)，并尽量附上复现步骤、系统版本与日志；
- 参与开发请先 fork 并基于一个独立分支提交改动，提交前确保 `pnpm build`、`cargo clippy --workspace --all-targets -- -D warnings` 与 `cargo test --workspace` 通过，提交信息沿用仓库的 `feat:` / `fix:` / `chore:` 风格。

## 许可

本项目基于 MIT License 发布，完整条款见根目录 [LICENSE](LICENSE)，也可在应用内「许可」页查看与复制。
应用图标使用 Iconify `thesvg:new-api` 图形（[theSVG](https://github.com/glincker/thesvg) 集合，MIT License），配合与 qingqiuhu-linkforge 一致的青绿渐变圆角底板，由仓库内 `scripts/gen-icons.py` 生成。
