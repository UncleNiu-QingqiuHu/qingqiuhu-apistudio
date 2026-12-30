# 青丘湖 ApiStudio（qingqiuhu-apistudio）

**简体中文** | [English](README.en.md)

基于 Rust + Tauri 2 + Vue 3 的本地 API 调试与协作工作台，按 ApiPost 的核心工作流 1:1 复刻（项目 / 目录 / 接口树、请求编辑、环境变量、脚本与断言、自动化测试、流程测试、Mock、历史、导入导出与代码生成），并额外内置 **API Agent** 与 **MCP 服务（仅 stdio，不监听任何 HTTP 端口）**。

## 为什么自己写

ApiPost 是 Electron 壳：内置 Chromium + Node.js，长时间运行后渲染进程内存只涨不跌。本项目把请求链路、脚本沙箱、存储全部放在 Rust 侧，WebView 只负责界面：

- HTTP 请求由 `reqwest 0.13`（rustls + ring，不依赖 OpenSSL / cmake）+ Tokio 发出，不经过 JS 堆；
- 响应体流式读取，超过 2 MB 只计数并截断，前端拿到的始终是安全副本；
- 脚本沙箱用纯 Rust 的 `boa_engine 0.22`，不嵌入 V8 / Node；
- 全部业务数据落在一个 SQLite 文件（WAL），GUI 与 MCP 共用同一个库。

## 功能总览

| 模块 | 能力 |
|---|---|
| 项目与接口树 | 多项目、无限级目录、接口树拖不动的稳定排序；新建 / 重命名 / 删除，删除有二次确认；接口树头部以单个「+ 新建 ▾」下拉菜单提供「新建接口 / 新建目录」 |
| 内置示例接口 | 首次启动（新建数据库）时在「默认项目 → 示例接口」下自动写入 6 个示例接口（用户列表、用户详情、创建用户、更新用户、删除用户、当前登录用户）与 6 条同名 Mock 规则，默认环境附带 `baseUrl=http://127.0.0.1:3658` 与 `token=demo-token` 两个变量；示例全部指向内置 Mock 服务，启动 Mock 后无需外网即可直接发送并验证断言，用户删除后重启不会再次写入；在设置里修改 Mock 端口时，环境变量与全局变量中指向 `http://127.0.0.1:<旧端口>` 或 `http://localhost:<旧端口>` 的地址会自动改到新端口 |
| 接口文档 | 「文档」视图按项目生成 Markdown、OpenAPI 3.0 JSON 与自包含静态 HTML 三种格式：Markdown 含目录、接口分组、参数表、请求体、认证、断言与脚本；OpenAPI 3 含 `paths` / `parameters` / `requestBody` / `securitySchemes` / `responses` 与 `x-assertions` 等扩展；HTML 为单文件内联样式，可直接发给同事打开；支持复制全文与导出文件（写入数据目录 `exports/`，可在文件夹中显示或打开导出目录）；认证头等敏感值自动脱敏，模板变量（如 `{{token}}`）原样保留 |
| 团队协作（本地文件级） | 「协作」视图不依赖服务端：导出带元信息（导出人、时间、应用版本、FNV-1a 校验和）的分享包（含项目、目录、接口、Mock 规则、测试用例 / 用例集、流程与激活或用例引用的环境），可复制或保存为文件；导入合并先预览新增 / 冲突 / 相同项与校验和，校验和不匹配直接拒绝，冲突策略可选跳过保留本地、用分享包覆盖本地、两者都保留（分享包项加「(导入)」后缀），合并自动重映射接口 / 环境 / 用例引用并记录一条合并日志；变更记录自动记录本机对接口、目录、环境、Mock 规则、测试用例 / 用例集、流程的增删改与合并，操作人取系统用户名（可用 `APISTUDIO_ACTOR` 指定） |
| 导航栏与布局 | 最左侧主导航栏（接口调试 / 文档 / 协作 / 自动化测试 / 流程测试 / Mock 服务 / 历史记录 / 环境变量）支持收起 / 展开：折叠按钮固定在导航栏底部，收起后缩为 56px 仅保留图标、悬停有名称提示，状态写入 `localStorage` 持久化；主区域底部新增 36px 状态栏，与左侧接口树底部「接口 N 个 · 目录 M 个」同高，左侧显示当前视图与项目名，右侧为「回收站 / 设置 / 关于 / 许可」四个入口并高亮当前项；右侧 AI 面板默认收起并可拖动调宽 |
| 请求编辑 | 7 种方法；URL、Params、Headers、Cookies（逐行启停 + 描述）、Auth（none / Bearer / Basic / API Key / OAuth2）、9 种 Body（none / json / xml / text / html / form-data / urlencoded / GraphQL / binary）、预执行脚本、后执行脚本、断言 |
| 最近菜单 | 左侧导航栏顶部「最近」按钮（位于「接口调试」上方）点击展开浮层，列出最近 12 条请求历史（方法徽标、名称与 URL），点击条目直接打开对应接口或按临时请求打开，头部提供「查看全部历史」跳转历史记录视图，点击菜单外任意位置收起 |
| 回收站 | 主区域底部状态栏「设置」左侧提供回收站入口（垃圾桶图标），删除的接口不再立即物理删除，而是软删除进回收站并默认保留 90 天，启动与打开回收站时自动清理超过 90 天的记录并清空测试用例引用；删除目录时目录内接口一并进入回收站；回收站视图列出方法、名称、URL、原目录、删除时间与剩余天数，支持恢复（原目录已删则挂回项目根目录，恢复后接口树自动刷新）、彻底删除与清空回收站（均二次确认） |
| 变量系统 | 优先级：全局变量 < 环境变量 < 运行时变量；`{{key}}` 支持 URL、Params、Headers、Cookies、Auth、Body、脚本；内置 `{{$timestamp}}`、`{{$isoTimestamp}}`、`{{$randomInt}}`、`{{$uuid}}`、`{{$randomString}}` |
| 脚本与断言 | 兼容 Postman / ApiPost 风格的 `pm.*`（`pm.variables / environment / globals`、`pm.request.*`、`pm.response.*`、`pm.test`、`pm.expect` 链式断言、`console.log`）；声明式断言支持状态码、耗时、响应体、JSONPath、响应头 |
| 响应查看 | 状态码 / 耗时 / 大小 / 截断标记 / 实际发出的请求；Pretty、原始文本、HTML 预览（沙箱 iframe）、响应头表格、Set-Cookie 解析、测试结果、控制台日志 |
| 自动化测试 | 测试用例（绑定接口 + 环境 + 覆盖断言，可单跑）与测试集（多用例批量跑，输出逐用例报告） |
| 流程测试 | 多步骤串联接口，步骤级断言覆盖，从响应中提取变量（JSONPath / 响应头 / 状态码 / 响应体全文）供后续步骤 `{{变量}}` 引用 |
| Mock 服务 | 本地 axum HTTP 服务（端口 ≥ 1024），按方法 + 路径精确匹配或 `/prefix/*` 前缀匹配，支持状态码、响应头、响应体与延迟，记录最近 200 条命中日志 |
| 历史记录 | 自动记录每次请求（方法、URL、状态、耗时、大小），支持过滤、重放、清空，按设置条数自动裁剪 |
| 导入导出 | 导出为自有 `apistudio` JSON 或 Postman Collection v2.1；导入自动识别 apistudio / Postman v2.1 / OpenAPI 3 / Swagger 2（含 `$ref`、`allOf`、示例 Body 生成），导入会新建项目并给出警告汇总 |
| cURL 解析与代码生成 | 解析 `curl` 命令为请求；把当前请求生成 curl / fetch / axios / Python requests / Rust reqwest / Go 代码（按当前环境变量替换） |
| API Agent | 兼容 OpenAI Chat Completions 协议（OpenAI、DeepSeek、通义千问兼容模式、Ollama、vLLM 等），工具调用循环 + 实时事件流（`assistant_text` / `tool_call` / `tool_result` / `assistant`）；常驻右侧面板且默认收起，展开后可拖动分隔条调宽（320–680px，宽度持久化到 `localStorage`），对话状态在收起 / 展开之间保留 |
| MCP 服务 | JSON-RPC 2.0 over stdio（换行分隔，支持批量请求与通知），实现 `initialize`、`ping`、`tools/list`、`tools/call`、`resources/list`、`prompts/list`；与 Agent 共用同一套 20 个工具 |
| 外观与语言 | 浅色 / 深色两套主题由 CSS 变量全量驱动，顶部工作区、左侧导航 rail 与侧栏均随主题切换（浅色下 rail 为 `#f4f6fa`、侧栏为白色，深色下为 `#0b0f15` 与 `#131820`），支持顶栏一键切换与设置页「外观」卡片选择，初次启动跟随系统 `prefers-color-scheme`，选择写入 `localStorage` 持久化；中英文界面由 `src/i18n.ts` 约 550 条词条覆盖全部视图、组件、对话框与 store 提示，顶栏 EN / 中 按钮与设置页卡片均可切换，并同步 `<html lang>` 且持久化 |
| 界面布局 | 根字号 14px，按钮 / 输入控件统一 34px 高、13.5px 字，页签 14px；左侧导航 rail 92px（折叠 56px）、侧栏 304px 均为窗口全高，顶栏 54px 仅覆盖主区域上方，版本号显示在窗口标题栏（「青丘湖 ApiStudio vX.Y.Z」），主区域顶部不再有标签栏，各视图栅格使用 `minmax()` 弹性列并支持窄宽度换行；环境变量视图为左侧环境列表 + 右侧环境编辑 / 全局变量上下两栏；主窗口默认 1600×1000、最小 1360×760、启动居中 |
| 品牌图标 | `public/logo.svg` 采用 512×512 圆角 112 渐变底板、左上高光、右下辉光与主体投影的统一图标语言，保留双弧合围与中心四角星标识，深蓝渐变底板配青蓝 / 粉紫双色弧线，既作为页面 favicon 与顶栏 Logo，也经由 `pnpm tauri icon` 派生 `src-tauri/icons` 下的 Windows / macOS 全套图标 |
| 关于与许可 | 底部状态栏右侧提供「关于」与「许可」入口：关于页展示 Logo、版本、平台、作者联系方式（可点击打开邮箱 / 官网 / 社区 / 仓库）、数据目录（可一键打开文件夹）、版权声明与在线更新卡片；许可页展示编译期嵌入的 MIT 许可全文并支持一键复制 |
| 关闭行为与系统托盘 | 点击窗口关闭按钮时按偏好处理：默认「每次询问」弹出选择对话框（最小化到系统托盘 / 直接退出 / 取消，可勾选记住选择），选择最小化后每次关闭直接隐藏到托盘；托盘左键恢复并置前主窗口，右键菜单提供「显示主窗口」与「退出」；关闭行为保存在数据目录 `window.json`，可在「设置 → 窗口与托盘」中随时切换 |
| 在线更新 | 复用官方 `tauri-plugin-updater`：启动后延迟 8 秒首轮检查、此后每 6 小时复查，发现新版本默认后台自动下载并完成 minisign 验签，下载完成停在「待安装」由用户确认后安装重启；支持自动检查 / 自动下载开关（写入数据目录 `update.json`）、手动检查、重试下载、下载进度与更新说明展示，顶栏在发现新版本 / 下载中 / 待安装时显示提示胶囊并跳转「关于」页 |

## MCP 服务（stdio，不监听 HTTP）

MCP 提供两种等价入口，任选其一：

1. 主程序加 `--mcp` 参数：`qingqiuhu-apistudio.exe --mcp`
2. 独立二进制：`apistudio-mcp.exe`

两者与桌面端读写同一个 SQLite 文件（默认位于软件同目录的 `qingqiuhu-apistudio.db`，程序目录不可写时回退到用户数据目录），也可用环境变量 `APISTUDIO_DB` 指向其它库文件。协议版本协商支持 `2025-11-25`、`2025-06-18`、`2025-03-26`、`2024-11-05`。诊断日志只写 stderr，stdout 只输出 JSON-RPC 帧。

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

## 数据存储

- 数据目录优先落在软件（可执行文件）同目录：主库 `qingqiuhu-apistudio.db`（SQLite，WAL 模式）与 `update.json`（在线更新偏好）、`window.json`（关闭行为偏好）放在一起，整个文件夹拷走即可迁移或备份；
- 程序目录不可写（如安装到 Program Files、macOS `.app` 包内或只读挂载）时自动回退到系统用户数据目录，关于页「数据目录」会显示当前模式；
- 首次以软件同目录模式启动时，如果软件目录还没有数据库而旧用户数据目录里有，会把数据库与两个偏好文件复制过来，原目录保留不删，并在关于页给出提示；
- 可用环境变量 `APISTUDIO_DB` 指向其它数据库文件（测试与多实例使用），GUI 与 MCP 进程都遵循同一规则；
- 删除项目 / 目录、删除接口 / 环境 / 用例、写入历史与裁剪、环境变量合并等跨语句写操作统一包在 `BEGIN IMMEDIATE` 事务里，任一步失败整体回滚；GUI 与 MCP 跨进程并发时遇到锁竞争按 25ms 起步指数退避重试最多 6 次，`busy_timeout` 为 15 秒。

## 在线更新

在线更新由 Rust 侧 `src-tauri/src/updater.rs` 统一调度，前端只在「关于」页展示状态并提供确认入口：

- 更新清单地址：`https://github.com/UncleNiu-QingqiuHu/qingqiuhu-apistudio/releases/latest/download/latest.json`（可用环境变量 `APISTUDIO_UPDATE_ENDPOINT` 覆盖为内网镜像或灰度地址）；
- 签名校验：`src-tauri/tauri.conf.json` 的 `plugins.updater.pubkey` 内置 minisign 公钥，`requireSignedVersion` 要求清单版本号与安装包签名中的受信任版本一致，签名不匹配或下载不完整不会进入可安装状态；
- 签名私钥：存放于本机 `.keys/updater.key`（已加入 `.gitignore`，禁止入库），发布时通过 `TAURI_SIGNING_PRIVATE_KEY`（与可选口令 `TAURI_SIGNING_PRIVATE_KEY_PASSWORD`）注入构建环境，私钥丢失后已安装用户将无法再收到在线更新，须与密码管理器 / CI Secret 同步备份；
- 安装方式：Windows 使用 NSIS 安装器以 `passive` 模式覆盖安装，安装完成后进程退出由安装器接管；macOS / Linux 安装后由应用自动重启；
- 发布流程：同步提升 `package.json` 版本号并执行 `pnpm version:sync`，设置 `TAURI_SIGNING_PRIVATE_KEY` 后执行 `pnpm tauri build` 产出安装包与 `.sig`，再执行 `pwsh scripts/make-update-manifest.ps1 -Notes "<更新说明>"` 生成 `latest.json`，将安装包（含非 ASCII 文件名时按脚本提示的英文资产名改名）、`.sig` 与 `latest.json` 一并上传到 `v<版本>` 的 GitHub Release（不要勾选 prerelease，否则 `releases/latest` 不会指向该版本）。

## 技术栈与版本

- 工具链：Rust 1.95（edition 2024，MSRV 1.85）、Node 22、pnpm 10
- 后端：`tauri 2`、`reqwest 0.13`（`rustls-no-provider` + `rustls 0.23 ring`）、`rusqlite 0.44`（bundled）、`tokio 1`、`boa_engine 0.22`、`axum 0.8`、`serde` / `serde_json`、`chrono 0.4`、`uuid 1`、`base64 0.23`、`urlencoding 2`、`regex 1`
- 前端：`vue 3.5.48`（`<script setup lang="ts">`）、`pinia 4.1.1`、`vite 8.4.6`、`@vitejs/plugin-vue 6.1.2`、`typescript 6.0.3`、`vue-tsc 3.4.5`、`@tauri-apps/api 2.13.0`、`@tauri-apps/cli 2.13.1`
- 版本号以 `package.json` 为唯一来源，改完执行 `pnpm version:sync` 同步到 `Cargo.toml`、`tauri.conf.json` 与 `Cargo.lock`

## 目录结构

```
src/                     Vue 3 前端
  App.vue                顶栏、导航、集合树与全局弹窗
  api.ts                 所有 Tauri 命令的类型化封装
  types.ts               与 Rust 模型一一对应的类型
  i18n.ts                中英文词条字典与 t() / locale 切换
  theme.ts               明暗主题状态、应用与持久化
  styles.css             全局样式与浅色 / 深色 CSS 变量色板
  stores/app.ts          Pinia 状态（项目、环境、标签页、设置）
  updater.ts             在线更新状态单例、事件订阅、下载进度与字节格式化
  components/            KvEditor / MethodSelect / AuthEditor / AssertEditor / ResponsePane / RequestTab / FolderNode / AiPanel / UpdaterCard
  dialogs/               CodeGenDialog / ImportDialog / ExportDialog
  views/                 TestsView / FlowsView / MockView / HistoryView / EnvironmentsView / SettingsView / AboutView / LicenseView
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
  about.rs               关于信息与编译期嵌入的许可全文
  tray.rs                关闭行为偏好（询问 / 托盘 / 退出）、系统托盘图标与窗口关闭拦截
  updater.rs             在线更新状态机、后台调度、检查 / 下载 / 安装与事件广播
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

- 前端自动化走查：基于 `pnpm dev:mock` 提供的 dev Mock 后端，用 Playwright（Chromium）逐页验证各视图（含新增的「关于」「许可」与右侧 AI 面板展开 / 收起）的按钮、页签、对话框、错误分支与主题 / 语言切换，并检测 1360×760 与 1600×1000 下的横向溢出。
- Rust 单元测试覆盖：变量替换与动态变量、断言与 JSONPath、脚本沙箱（pm.* 行为）、HTTP 执行（本地一次性 TCP 服务验证变量 / auth / cookie / query / 断言、表单 + Basic、2MB 截断、非法 URL）、Mock 匹配、cURL 解析、导入导出往返、MCP `initialize` / `tools/list` / `tools/call` / 未知方法，以及关于 / 许可元数据、在线更新偏好、阶段和状态序列化与关闭行为枚举的解析 / 序列化。

## 许可

本项目基于 MIT License 发布，完整条款见仓库根目录 `LICENSE`，也可在应用内「许可」页查看与复制。
