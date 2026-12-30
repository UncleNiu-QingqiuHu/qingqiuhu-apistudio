# 更新日志

本项目遵循语义化版本（SemVer），版本号以 `package.json` 为唯一来源，通过 `pnpm version:sync` 同步到 Rust 与 Tauri 配置。

## [0.4.0] - 2026-12-30

### 新增

- 界面布局与字号整体放大：根字号提升到 14px，按钮 / 输入框 / 下拉框统一到 34px 高、13.5px 字，主次按钮与标签字号同步上调；左侧导航 rail 加宽到 92px、侧栏加宽到 304px、顶栏加高到 54px、标签栏加高到 42px；各视图栅格改用 `minmax()` 弹性列并补齐窄宽度换行，环境变量视图改为「左侧环境列表 + 右侧环境编辑 / 全局变量上下两栏」，弹窗加宽到 600px / 820px，主窗口默认尺寸调整为 1600×1000、最小 1360×760 并居中。
- 左侧导航栏与侧栏跟随明暗主题：新增 `--rail-*` 与 `--sidebar-*` 语义变量，浅色主题下 rail 为 `#f4f6fa`、侧栏为白色，深色主题下分别为 `#0b0f15` 与 `#131820`，图标色、悬停底色与选中态同步适配。
- 开发期 Mock 后端（仅 dev 生效，不进生产构建）：新增 `mock.html`、`src/dev/mockBackend.ts`、`src/dev/mockBoot.ts` 与 `pnpm dev:mock` 脚本，在普通浏览器中注入 `window.__TAURI_INTERNALS__` 并实现全部 43 个 Tauri 命令与事件插件，便于无 Rust 环境时逐页验证交互；生产构建入口仍只有 `index.html`，`dist` 不含 mock 代码。

### 修复

- 修复 Mock 视图「复制地址」复制的 URL 与界面展示不一致的问题：展示与复制统一为 `http://127.0.0.1:{port}{当前规则路径}`。
- 修复在无项目状态下点击「新建请求」（侧栏按钮与欢迎页按钮）无响应的问题：新增项目守卫，提示「请先在顶栏新建或选择一个项目」。
- 修复请求 / 响应页签为 `<span>` 导致键盘无法聚焦、辅助技术不可见的问题，全部改为 `<button type="button">`。
- 修复全局变量新增或删除一行后「保存全局变量」按钮仍为禁用、无法落库的问题：全局变量面板的点击事件同样标记为已修改。
- 优化列表项点击区域：测试用例、测试集、流程、环境卡片的操作按钮区不再拦截整块区域的点击，点击卡片任意空白处均可选中。
- 修复断言编辑器在窄宽度下列宽挤压的问题，改为可换行的弹性行布局。

### 变更

- 视图公共样式（`.view` / `.view-head` / `.pane` / `.pane-head` / `.pane-body` / `.item` / `.form-grid` / `.result-panel` / `.test-row` / `.err-line` / `.check-row`）上移到 `src/styles.css`，移除各视图 scoped 样式中的重复定义；`.pane-head` 支持在窄宽度下自动换行且标题不折行。
- 新增中英文词条 `store.needProject`。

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
