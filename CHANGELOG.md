# 更新日志

本项目遵循语义化版本（SemVer），版本号以 `package.json` 为唯一来源，通过 `pnpm version:sync` 同步到 Rust 与 Tauri 配置。

## [未发布]

### 新增

- 左侧主导航栏支持收起 / 展开：折叠按钮固定在导航栏底部（展开显示 `«`、收起显示 `»`），收起后导航栏缩为 56px 仅保留图标、悬停显示名称提示，导航项区域独立滚动不挤压折叠按钮，主区自动让出宽度，状态写入 `localStorage`（`apistudio.railCollapsed`）持久化；中英文文案与无障碍属性同步补齐。
- 接口文档（文档管理）：「文档」视图按项目生成 Markdown、OpenAPI 3.0 JSON 与自包含静态 HTML 三种格式并实时预览（HTML 以 data URL 装入沙箱 iframe 预览）；新增 `src-tauri/src/docs.rs` 与命令 `generate_docs`、`export_docs_file`，导出写入数据目录 `exports/` 并返回路径、目录与文件名，界面支持复制全文、在文件夹中显示、打开导出目录；文档包含目录、参数表、请求体、认证、断言与脚本，敏感请求头与字面密钥自动脱敏，模板变量保留；OpenAPI 可被现有导入器往返解析。
- 团队协作（本地文件级）：「协作」视图集中提供分享包导出、导入合并与变更记录三块能力；新增 `src-tauri/src/collab.rs` 与命令 `export_share`、`export_share_file`、`preview_merge`、`apply_merge`、`list_changelog`、`clear_changelog`；分享包为带 `format=qingqiuhu-apistudio-share`、导出人、时间、应用版本与 FNV-1a 校验和的 JSON，包含项目、目录、接口、Mock 规则、测试用例 / 用例集、流程、激活或用例引用的环境与最近 50 条变更记录；合并前预览每项为新增 / 冲突 / 相同并校验校验和（不一致直接拒绝），冲突策略支持跳过保留本地、覆盖本地、两者都保留（来源项加「(导入)」后缀），合并过程包在 `BEGIN IMMEDIATE` 事务内，自动重映射接口 / 环境 / 用例引用并写入一条合并记录。
- 变更记录：数据库 schema 升至 v3 新增 `changelog` 表（按项目与全局记录），命令层在保存 / 删除接口、目录、环境、Mock 规则、测试用例 / 用例集、流程时自动记录操作人（`APISTUDIO_ACTOR` / 系统用户名）、动作、对象与详情。
- 首次建库时默认带一组示例接口：在「默认项目 → 示例接口」下写入 6 个示例接口（用户列表、用户详情、创建用户、更新用户、删除用户、当前登录用户）与 6 条配套 Mock 规则，覆盖 GET / POST / PUT / DELETE、环境变量 `{{baseUrl}}` / `{{token}}`、Bearer 认证、JSONPath 断言与后置脚本保存变量；默认环境自动带上 `baseUrl=http://127.0.0.1:3658`（内置 Mock 服务默认地址）与 `token=demo-token`，启动 Mock 服务后即可全部跑通，不依赖外网。示例仅在新建项目时写入，已有项目的老库不会被动增加，用户删除示例后重启也不会重新写入；`init_memory` 与旧版数据迁移路径不带示例。
- Mock 端口联动：修改设置里的 Mock 端口（设置页保存或启动 Mock 指定端口）时，所有环境变量与全局变量中指向 `http://127.0.0.1:<旧端口>` / `https://...` / `http://localhost:<旧端口>` 的地址自动改到新端口并保留后续路径与查询串，精确匹配端口边界不误伤 `36580` 这类前缀或外部域名；联动在 `Core::update_settings` 内完成，环境变量更新包在事务里。

### 变更

- 接口树头部的新建按钮合并为单个「+ 新建 ▾」下拉菜单：点击展开「新建接口 / 新建目录」两项，点击菜单外任意位置或选中后自动收起，无项目时按钮禁用；原「+ 接口」「+ 目录」两个按钮与对应词条保留（`side.btnApi` / `side.btnFolder` 仍供其它入口使用），新增 `side.newBtn`、`side.newMenuTitle` 中英文词条。
- 移除主区域顶部的标签栏（含右上角「+ 新建请求」按钮）：请求编辑区直接铺满主区域，打开请求仍可通过侧栏点击接口或欢迎页「新建请求」完成，`store` 中按接口复用的标签状态保留，点击侧栏同一接口仍会回到原请求并保留未保存编辑。
- 顶栏左侧移除「青丘湖 ApiStudio」品牌标题区域（Logo 与名称文字）与版本号胶囊，版本号并入窗口标题栏，启动时由 Rust 侧将窗口标题设为「青丘湖 ApiStudio vX.Y.Z」（版本取 `Cargo.toml`，由 `version:sync` 同步），页面 `document.title` 同步为同一字符串；关于页、托盘提示中的软件名称保持不变。
- 左侧主导航栏与接口树侧栏改为全高布局：两栏从窗口最顶部开始延伸到底部，顶栏（项目 / 环境 / 导入导出 / 主题 / 语言）只位于主区域上方，不再横跨全宽，接口树底部统计栏与主区底部状态栏仍保持同高对齐。
- 主区域底部新增状态栏（高 36px，与左侧接口树底部统计栏同高）：左侧显示当前视图名称与当前项目名，右侧放置「设置（齿轮图标）/ 关于 / 许可」三个入口并高亮当前项；「设置」「关于」「许可」从左侧主导航栏移入状态栏，主导航栏保留接口调试、文档、协作、自动化测试、流程测试、Mock 服务、历史记录、环境变量 8 项。
- 软件显示名称统一由「青丘湖 API Studio」改为「青丘湖 ApiStudio」（英文界面为「Qingqiuhu ApiStudio」）：顶栏品牌名、窗口标题、托盘提示、关于页、系统提示词、MCP 工具说明、文档生成页脚与中英文 README 同步更新；可执行文件名、`productName`、identifier、数据库文件名与分享包 `format` 标识保持不变。
- 左侧导航新增「文档」「协作」两项，共 11 项，rail 间距与项高微调以适配最小窗口高度；开发期 Mock 后端补齐文档、协作与变更记录命令。
- 数据目录改为优先落在软件（可执行文件）同目录：SQLite 主库、`update.json`、`window.json` 同目录存放，便携文件夹整体拷走即可带走全部数据；程序目录不可写时自动回退到用户数据目录，并在首次以软件目录模式启动时把旧用户数据目录中的数据库与偏好文件复制过来（原目录保留不删）；关于页新增「模式」行与迁移提示，`about_info` 返回 `data_mode`、`data_migrated`、`data_migrated_from`；GUI 与 MCP 进程统一走 `runtime::default_db_path()`。
- 持久化可靠性优化：删除项目 / 目录、删除接口 / 环境 / 测试用例、写入历史并裁剪、环境变量保存与合并、旧版数据迁移与建库初始化等跨语句写操作统一包进 `BEGIN IMMEDIATE` 事务，任一步失败整体回滚；锁竞争按 25ms 起步指数退避重试最多 6 次，`busy_timeout` 由 5 秒提升到 15 秒，避免 GUI 与 MCP 跨进程并发时升级写锁死锁或直接报错。

## [0.5.0] - 2026-12-30

### 新增

- AI Agent 迁移到右侧常驻面板并默认收起：左侧导航移除「AI Agent」入口，右侧以 46px 竖条展示展开按钮与竖排标题，展开后显示会话头部、模型信息、提示横幅、对话区与输入区；面板宽度默认 420px，可拖动左侧分隔条在 320–680px 之间调整（双击复位，宽度写入 `localStorage` 持久化），收起与展开之间保留当前对话、流式工具调用与输入草稿。
- 左侧导航新增「关于」与「许可」页面：关于页展示 Logo、产品名、版本、平台与许可徽标，作者与联系方式（作者、邮箱、QQ、QQ 群、官网、社区、代码仓库，桌面端调用系统默认程序打开、浏览器预览模式复制链接），数据目录（数据根目录与数据库路径，支持一键打开文件夹），版权声明与许可说明；许可页展示编译期嵌入的 MIT 许可全文并支持一键复制。
- 在线更新：接入官方 `tauri-plugin-updater`，新增 `src-tauri/src/updater.rs` 状态机（`idle` / `checking` / `up_to_date` / `available` / `downloading` / `ready` / `installing` / `error`），启动后延迟 8 秒执行首轮检查、此后每 6 小时复查，发现新版本默认后台下载并完成 minisign 验签，下载完成停在待安装由用户确认后安装重启；新增 `update_status`、`update_config_get`、`update_config_set`、`update_check`、`update_download`、`update_install` 六个命令，偏好写入数据目录 `update.json`（默认开启自动检查与自动下载），支持 `APISTUDIO_UPDATE_ENDPOINT` 覆盖清单地址。
- 关于页新增「在线更新」卡片：展示当前阶段徽标、当前版本与最新版本、检查中 / 已是最新 / 发现新版本 / 下载进度 / 待安装 / 安装中 / 错误提示、更新说明与发布时间，提供检查更新、下载更新 / 重试下载、立即安装并重启按钮，以及自动检查更新与自动下载新版本开关；顶栏在发现新版本、下载中、待安装与安装中阶段显示提示胶囊，点击跳转「关于」页。
- 发布支撑：新增 `scripts/make-update-manifest.ps1`（按安装包与 `.sig` 生成 `latest.json`，非 ASCII 文件名自动规范化为英文资产名），`src-tauri/tauri.conf.json` 开启 `bundle.createUpdaterArtifacts` 并写入 `plugins.updater` 公钥、清单地址、`requireSignedVersion` 与 Windows `passive` 安装模式，新增根目录 `LICENSE`（MIT）与 `.keys/` 忽略规则。
- 新增中英文词条：AI 右栏、关于、许可与在线更新相关文案，中英键集保持一一对应。
- 窗口关闭行为与系统托盘：点击窗口右上角关闭按钮时按偏好处理，偏好持久化在数据目录 `window.json`，支持三种取值——`ask`（每次询问，默认）、`tray`（最小化到系统托盘）、`exit`（直接退出）。
- 选择「每次询问」时由 Rust 侧拦截关闭请求并向界面推送 `app:close-requested` 事件，前端弹出选择对话框，提供「最小化到系统托盘」「直接退出」「取消」三个按钮与「记住我的选择，下次不再询问」勾选项（默认勾选）；勾选并选择最小化后，后续每次点击关闭按钮都直接隐藏到托盘，不再询问。
- 系统托盘常驻：左键点击托盘图标恢复并置前主窗口，右键菜单提供「显示主窗口」与「退出」；最小化到托盘后程序在后台继续运行，请求引擎、Mock 服务与定时检查更新不受影响。
- 设置页新增「窗口与托盘」卡片，可随时在「每次询问 / 最小化到系统托盘 / 直接退出」之间切换关闭行为；新增命令 `close_action_get`、`close_action_set`、`close_decision`，`tauri` 依赖开启 `tray-icon` 特性。

### 变更

- 左侧导航调整为「接口调试 / 自动化测试 / 流程测试 / Mock 服务 / 历史记录 / 环境变量 / 设置 / 关于 / 许可」9 项，`ViewKey` 移除 `agent`、新增 `about` 与 `license`。
- 关于页后端新增 `about_info` 与 `license_text` 两个命令，`about_info` 返回产品名、版本、平台、作者信息、版权声明、数据目录与数据库路径。
- 开发期 Mock 后端补齐关于、许可与在线更新命令，并按事件名精确退订 `plugin:event|unlisten`，避免多个事件监听互相清空。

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
