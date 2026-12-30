# 更新日志

本项目遵循语义化版本（SemVer），版本号以 `package.json` 为唯一来源，通过 `pnpm version:sync` 同步到 Rust 与 Tauri 配置。

## [0.3.0] - 2026-12-30

### 新增

- 品牌图标重设计：参照 `qingqiuhu-linkforge` 的图标语言（512×512 圆角 112 渐变底板 + 左上高光 + 右下辉光 + 主体投影），保留双弧合围与中心四角星标识，深蓝渐变底板配青蓝与粉紫双色弧线，由 `public/logo.svg` 统一派生 Tauri 桌面全套图标（Windows / macOS / 各尺寸 PNG），同时作为页面 favicon 与顶栏 Logo。
- 明暗主题切换：全量样式改为 CSS 变量驱动，定义浅色与深色两套语义色板；顶栏提供一键切换按钮，设置页新增「外观」卡片可选择浅色 / 深色，选择写入 `localStorage` 持久化，首次启动跟随系统 `prefers-color-scheme`。
- 中英文界面切换：新增 `src/i18n.ts` 字典（约 550 条词条，中英键集一一对应并通过构建期类型校验），覆盖全部视图、组件、对话框与 store 提示；顶栏提供 EN / 中 切换按钮，设置页「外观」卡片可切换语言，同步更新 `<html lang>` 并持久化到 `localStorage`。

### 修复

- 修复设置页等模块对 Vue 响应式 Proxy 直接调用 `structuredClone` 抛出 `DataCloneError` 导致页面空白的问题：新增 `utils.deepClone`（JSON 往返深拷贝），并替换 store 与各视图中的全部 `structuredClone` 调用。
- 优化顶栏在窄窗口下的布局：控件区支持横向滚动、状态 pill 不换行，宽度不足 1260px 时隐藏品牌文字仅保留图标，避免主题与语言按钮被裁切。

### 变更

- `tsconfig.json` 的 `target` 与 `lib` 提升到 `ES2022` 以支持 `String.prototype.replaceAll`（i18n 占位符替换使用）；`src-tauri/Cargo.toml` 增加 `default-run = "qingqiuhu-apistudio"`，避免包内存在主程序与 `apistudio-mcp` 两个 bin 时 `cargo run` 目标不明确。

## [0.2.0] - 2026-12-30

### 新增

- 按 ApiPost 工作流全面重写：多项目、无限级目录、多标签请求编辑、集合树与全局确认 / 输入弹窗。
- 请求构造补齐：7 种方法、Params / Headers / Cookies 键值表、Auth（Bearer / Basic / API Key / OAuth2）、9 种 Body 类型、预执行与后执行脚本、声明式断言。
- 变量系统：全局变量 / 环境变量 / 运行时变量三级合并，支持 `{{key}}` 与动态变量（时间戳、随机数、UUID、随机字符串）。
- 脚本沙箱：内嵌 `pm.*` / 兼容 chai 风格断言，`pm.environment.set` 等写操作回写环境与全局变量。
- 响应面板：Pretty / 原始 / 沙箱预览、响应头表格、Set-Cookie 解析、实际请求、测试结果与控制台日志。
- 自动化测试：测试用例与测试集，单用例运行与套件报告。
- 流程测试：多步骤串联、步骤级断言覆盖、变量提取与逐步报告。
- 本地 Mock 服务：axum 实现，规则精确匹配与 `/prefix/*` 前缀匹配、延迟、命中日志、端口启停。
- 历史记录、环境变量管理（含 JSON 导入导出）、设置页（TLS 校验、重定向、超时、历史上限、Mock 端口）。
- 导入导出：自有 `apistudio` JSON、Postman Collection v2.1、OpenAPI 3 / Swagger 2；cURL 解析与 6 种语言代码生成。
- API Agent：OpenAI 兼容工具调用循环，前端实时事件流与工具调用轨迹展示。
- MCP 服务：JSON-RPC 2.0 over stdio，支持 `initialize` / `ping` / `tools/list` / `tools/call`，提供主程序 `--mcp` 与独立 `apistudio-mcp` 两种入口，不监听任何 HTTP 端口。
- 提供 20 个 Agent 与 MCP 共用工具，覆盖项目、接口、请求发送、环境、测试集、流程、历史、检索、代码生成、OpenAPI 导入、cURL 解析与 Mock 控制。

### 变更

- 技术栈升级：`reqwest 0.13`（rustls ring）、`rusqlite 0.44`、`boa_engine 0.22`、`axum 0.8`、Vue 3.5 + Pinia 4 + Vite 8 + TypeScript 6。
- 数据库 schema 升级到 v2，并在初始化时自动迁移旧版 `apis` / `envs` 表数据。
- 应用名改为 `qingqiuhu-apistudio`，identifier 改为 `com.qingqiuhu.apistudio`。

## [0.1.0] - 2026-12-30

### 新增

- 初始化仓库：Tauri 2 + Vue 3 + TypeScript 的最小可用接口调试器，支持接口增删改查、请求发送、响应查看、`{{key}}` 变量与 SQLite 持久化。
