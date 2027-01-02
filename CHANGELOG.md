# 更新日志

本项目遵循语义化版本（SemVer），版本号以 `package.json` 为唯一来源，通过 `pnpm version:sync` 同步到 Rust 与 Tauri 配置。

## [0.6.9] - 2027-01-02

### 新增

- 小青助理支持多段对话：标题栏新增「＋」新建对话与时钟图标历史对话，历史列表按最近更新时间排序，可点选切换或删除单段会话，会话写入本机 `localStorage`（`apistudio.agentChats.v1`，最多 30 段、每段最近 200 轮，仅保存已完成轮次），模型设置收进齿轮按钮避免标题栏拥挤，发送过程中禁用会话切换。
- 小青助理回复与流式文本改为安全 Markdown 渲染：支持标题、列表、表格、引用、代码块与链接，原始 HTML 全部转义、链接限制为 http(s)/mailto/页内锚点，Markdown 动态加载且代码块内的 ```json 按 token 着色。
- 接口文档新增英文版：`generate_docs` 与 `export_docs_file` 增加 `lang` 参数（zh/en，非法值报错），文档页标题栏新增「中文 / English」切换并默认跟随界面语言，英文文档的标题、表头、认证与断言描述全部本地化，静态 HTML 带 `lang="en"`，导出文件名自动追加 `-en`。
- 全应用 JSON 高亮统一：新增 `JsonView` 只读高亮组件与 `highlight.ts` 工具，接入测试结果与流程结果的响应体预览、设置页 MCP 配置示例、接口文档 OpenAPI 预览、分享包预览与导入编辑、Mock 响应体、响应面板「原始」视图、小青助理工具参数/结果/审批卡片，Markdown（快速了解、文档 Markdown 预览、助手回复）里的 ```json 代码块同样着色。
- 全局搜索与侧栏交互改为组合式函数与独立组件承载：`useTreeSearch` 统一接口树过滤与跨项目搜索，`GlobalSearchBox` 负责顶栏搜索框与结果浮层，`AppSidebar` 负责项目切换、新建菜单、cURL 导入、示例分组与接口树渲染，`usePaneLayout` 管理三栏拖拽宽度与折叠状态的持久化，`useWorkspaceSync` 管理状态栏协作状态轮询。

### 变更

- 文档模型重构：先构建结构化 `DocModel`（章节 / 端点 / 参数 / cURL）再分别渲染 Markdown 与 HTML，修复目录项重复拼接接口名的问题，新增项目级接口总览表（方法 / 名称 / 路径 / 说明），参数表补充 Cookie 位置与请求头脱敏，每个接口附带 cURL 示例（`{{baseUrl}}` 自动解析为基础地址，认证与敏感头沿用脱敏规则），静态 HTML 改为侧栏目录加接口卡片布局并增加打印样式，OpenAPI 的 `x-generated-by` 与其他文案随语言切换。
- 前端拆分与减负：`src/App.vue` 由约 2600 行降到约 970 行，`src/stores/app.ts` 由约 956 行降到约 416 行，拆分出 `stores/helpers.ts`、`stores/catalogSlice.ts`、`stores/tabSlice.ts`、`components/AppSidebar.vue`、`components/GlobalSearchBox.vue` 及四个 composable；全部业务视图与小青助理改为 `defineAsyncComponent` 异步加载，生产构建主包由约 533 KB 降至约 405 KB（gzip 123 KB），Vite 体积告警消除。
- Rust 命令入口模块化：`commands.rs` 拆为 `commands/mod.rs`、`commands/docs.rs`、`commands/share.rs`、`commands/agent.rs` 四个子模块并由 `pub use` 保持 `lib.rs` 注册不变，文档导出、分享包与助手相关命令从入口文件剥离。
- 中英文 README 精简为门面文档：英文版由 39.8 KB 压到 9.2 KB、中文版由 19.9 KB 压到 5.7 KB，删除按右键菜单与对话框逐项罗列的说明书式段落，改为一句话定位、核心能力、快速开始、界面预览、MCP 配置、数据与凭据、技术栈、开发与文档索引，详细用法统一链接到 GitHub Wiki 与 `docs/`；「界面预览」由正文第二节下移到快速开始之后，改为浅色 / 深色双列对照表，并按 0.6.8 当前界面重拍 12 张 1600×1000 截图（小青助理对话、接口调试与响应、自动化测试、接口文档、Mock 服务、协作与 Git 工作区各含明暗两套），旧版六张截图移除。
- GitHub Actions 构建提速：`src-tauri/Cargo.toml` 的 release profile 由 `lto = true`、`codegen-units = 1` 改为 `lto = "thin"`、`codegen-units = 16`，`crate-type` 由 `["staticlib", "cdylib", "rlib"]` 收敛为 `["rlib"]`（桌面端 `tauri build` 以 `--bins` 只链接 rlib），本机实测主程序由 20.84 MiB 增至 24.16 MiB、`apistudio-mcp` 由 15.32 MiB 增至 17.93 MiB（合计 +16.4%，LZMA 整包压缩后约 +0.25 MB），同机全量构建由 507 秒降到 280 秒；新增 `.github/workflows/warm-release-cache.yml`，在 `main` 上按 `Cargo.lock` / `Cargo.toml` 变化触发四平台预热，复用与 `release.yml` 相同的 `shared-key: release-<platform>` 并以 `pnpm tauri build --no-bundle`（Windows 追加 `qqhu-codesign` 签名 CLI）保证 Cargo 指纹一致；`release.yml` 的 rust-cache 改为 `save-if: false` 只读不写，`ci.yml` 的 rust 任务只在 `main` 保存缓存、移除 Node / pnpm 与前端构建步骤（`cargo test` 走 dev 档不读取 `frontendDist`）并设置 `CARGO_PROFILE_DEV_DEBUG=0` 关闭测试档调试信息。
- `qqhu-codesign` 单测共享密钥夹具：新增 `src/fixtures.rs`（仅 `cfg(test)` 编译），用 `OnceLock` 在每个测试进程内只生成一套 CA、叶证书与第三方叶证书，签名、验签、PKCS#7 与证书解析用例复用夹具材料，`store` 的 CA 创建与身份签发流程用例保留独立生成，RSA-2048 密钥生成次数由约 18 次降到 5 次（33 项单测执行时间本机 11.24 秒），断言未删未改；CI 的 Dogfood 步骤改为先 `cargo build` 再直接执行二进制，并把 `--bogus` 的两次执行合并为一次同时取出退出码与输出检查。

### 测试与验证

- 新增文档回归测试：目录项不重复接口名、接口总览与 cURL 示例生成、英文 Markdown/HTML/OpenAPI 文案与 `lang="en"`、`DocLang` 非法语言拒绝；Rust 工作区全量 256 项测试通过、`cargo clippy --workspace --all-targets -- -D warnings` 无告警。
- 前端 33 项 vitest 用例通过，`pnpm build` 主包 405.53 kB（gzip 123.52 kB）且不再触发 500 kB 体积警告；在浏览器 mock 模式下实测侧栏、顶栏搜索、工作台新建请求、文档页语言切换与小青助理历史对话下拉均可正常渲染与交互。
- README 中英文全部相对链接、页内锚点与 12 张截图路径校验通过，Wiki 外部链接对应的 `docs/wiki/*.md` 页面均存在，`node scripts/check-wiki.mjs` 通过；截图由无头 Chromium 驱动 `pnpm dev:mock` 逐视图交互后按 1600×1000 截取，浅色与深色各一套且页面无脚本报错。
- 写锁心跳释放用例的时序阈值由 150 毫秒放宽到 400 毫秒（仍小于 500 毫秒心跳周期，退回 `sleep` 的实现仍会失败），避免 Windows 文件 I/O 或调度抖动在 CI 上偶发误报。
- 构建提速验证：`cargo test --workspace --locked` 全部通过（qqhu-codesign 33 项、主库 179 项等合计 256 项，夹具改写后断言无删改），`cargo clippy --workspace --all-targets --locked -- -D warnings` 无告警；在隐藏 `dist` 目录的情况下 `cargo test --workspace --locked` 仍通过，确认 Rust 任务移除前端构建步骤可行；三份工作流 YAML 通过语法解析；`src-tauri/Cargo.toml` 的 release profile 以 `cargo build --release --bins --features tauri/custom-protocol --locked` 实编成功并产出双可执行文件。

## [0.6.8] - 2027-01-02

### 新增

- 数据目录统一收敛到 `Data`：可执行文件同目录优先创建 `Data` 子目录，数据库、默认工作区、`local-secrets/` 凭据密文、`keystore/` 主密钥、`exports/` 导出、`locks/`、`empty-hooks/`、偏好文件与新增的 `logs/` 运行日志全部收纳其中，程序目录不可写时回退到用户数据目录下的 `Data` 子目录；首次以新布局启动时若 `Data` 尚无数据库而旧版可执行文件同目录或旧用户数据目录已有数据，则把数据库、工作区、凭据、主密钥与偏好文件复制到 `Data` 并保留原目录，同时把索引中默认工作区的旧路径改指 `Data/workspace`，外部 Git 工作区路径保持不变。
- 运行日志：新增 `logging` 模块把启动环境信息、数据迁移、panic 位置与消息、在线更新失败、前端未捕获异常与 Promise 拒绝以及全部 Tauri 命令的失败错误按天追加写入 `Data/logs/apistudio-YYYY-MM-DD.log`，自动清理超过 14 天的旧日志；`设置 → 关于` 区域新增日志目录路径、「打开日志目录」与复制按钮。
- 目录背景色：目录右键菜单新增 8 色色板与「默认无颜色」，颜色以 `#rrggbb` 写入 `folder.json` 与 SQLite `folders.color` 列（schema 版本保持 9，旧库启动时通过 `PRAGMA table_info` 检测并原地 `ALTER TABLE` 补列，不触发整库重建），重命名、移动、复制目录、分享包导出导入与索引重建都会保留颜色，左侧接口树按颜色显示低透明度背景与左侧强调条。
- 侧栏接口树底部在同一行新增「项目 K 个」统计，与原有的「接口 N 个 · 目录 M 个」并列显示（超出宽度时各段自行省略）；「快速了解」页头部新增可点击的 GitHub Wiki 地址（`https://github.com/UncleNiu-QingqiuHu/qingqiuhu-apistudio/wiki`），关于页同步展示 Wiki 链接，内置快速了解文档同步补充地址与 Data/日志说明。
- 左侧导航中的「环境变量」与「历史记录」位置互换，「环境变量」调整到「历史记录」上方（接口调试 / 文档 / 分享 / 协作 / 自动化测试 / 流程测试 / Mock 服务 / 环境变量 / 历史记录）。

### 变更

- AI Agent 全部用户可见名称改为「小青助理」（英文界面为 Xiaoqing Assistant）：右侧面板标题与收起竖条、设置页标题与提示、写操作确认说明、快速了解与 Wiki 文档文案同步更新，内部命令名、配置字段与 MCP 工具名保持兼容不变。

### 修复

- Windows 开启协作后控制台黑框反复闪出：`git` 调用、脚本沙箱子进程与 headless 的 git 元信息查询统一附加 `CREATE_NO_WINDOW` 创建标志，后台拉起的控制台程序不再弹出窗口。
- 协作开启后工作台卡顿：写锁心跳线程由固定 `sleep(500ms)` 改为 `park_timeout` 并在释放锁时 `unpark` 立即唤醒，消除每次保存/写入白等最多 500ms 的开销；`commands.rs` 与 `ws_commands.rs` 中 78 个同步 Tauri 命令改为 `async` 执行上下文移出主线程，避免 git 与文件 IO 阻塞界面；工作区状态查询改为先在锁内取出路径后立即释放数据库锁再执行 `git status`，状态栏轮询不再长时间占住全局数据库互斥锁。
- Windows 卸载器未签名：发布脚本在 `tauri bundle` 阶段通过 `--config` 注入 `bundle.windows.signCommand` 指向 `qqhu-codesign` 快捷模式，使 Tauri NSIS 模板的 `!uninstfinalize` 在 makensis 编译期对生成的 `uninstall.exe` 一并签名（安装包与 NSIS 插件同时由同一命令签名），并新增 `-VerifyUninstaller` 开关与 release 流水线调用：把安装包静默安装到临时目录后用 `qqhu-codesign verify` 校验 `uninstall.exe`，再静默卸载清理。
- 目录颜色输入校验：后端只接受 `#rgb` / `#rrggbb` 十六进制颜色并规范为小写，其它内容一律规整为空串，避免非法样式进入 `folder.json` 或界面。

### 测试与验证

- 新增后端回归测试：Data 子目录落点与旧布局迁移（含 `workspace`、`local-secrets`、`keystore` 复制与不覆盖已有数据库）、旧默认工作区路径改写、目录颜色经由 `folder.json` 与索引往返及非法颜色清空、写锁释放耗时小于 150ms。

## [0.6.7] - 2027-01-01

### 新增

- AI Agent 模型配置默认指向 DeepSeek：`base_url` 默认值改为 `https://api.deepseek.com`、模型默认 `deepseek-flash`（未保存过设置的老用户不受影响），设置页占位符与提示文案同步更新；设置页「刷新模型」后的模型选择由 datalist 改为原生 `<select>` 下拉（WebView2 下 datalist 点选不可靠），刷新成功即出现「从已刷新的模型中选择」下拉并可在选中后自动填入模型名。
- 在线更新主动提醒：自动检查发现新版本（phase 转为 available）与自动下载完成（phase 转为 ready）时，界面在顶栏提示之外追加 toast 通知，用户未停留在「关于」页也能收到提醒。
- 写锁抢占前的持有者 pid 活性二次确认：等待方先解析锁内 pid，Windows 用 OpenProcess + GetExitCodeProcess + QueryFullProcessImageNameW 判定退出状态与可执行文件名是否为当前程序，Unix 用 kill(pid, 0)；确认持有者已退出立即抢占（崩溃残留恢复更快），确认存活则不抢占继续等待（杜绝笔记本休眠、杀软全盘扫描、慢网络盘导致心跳停续后的双写），pid 无法判断（异机锁文件、pid 复用异程序）才回退原「心跳超龄 12 秒」判定；`APISTUDIO_DATA_ROOT` 环境变量支持显式指定数据根目录（优先级仅次于 `APISTUDIO_DB`），并新增 `runtime::set_data_root_for_tests` 供测试进程注入独立数据根。
- CI 门禁接入自家能力：前端 job 新增 `pnpm test`（vitest 33 个用例进流水线），Rust job 新增 `apistudio-mcp --run` dogfood 步骤（`fixtures/ci-workspace` 冒烟工作区 + `scripts/ci-smoke-server.mjs` 本地服务，断言退出码 0，并额外断言未识别 flag 退出 3），仓库第一次用自己卖的能力给自己做门禁。
- 写锁键防竞争加固：工作区无 uid 时锁键回退顺序改为「工作区路径哈希 → 数据库文件路径哈希 → 数字 id」，不再把所有无 uid 库挤到 `ws-{id}` 同一把锁上；db 层测试统一把数据根注入进程专属临时目录。

### 修复

- 模型客户端（测试连接 / 刷新模型 / Agent 对话）在未安装 rustls 加密提供器的进程内首次请求必然失败：reqwest 以 `rustls-no-provider` 特性编译但此前只有 HTTP 引擎自装 provider，`apistudio-mcp`、headless 等不经 Tauri 启动的进程直接踩坑；现在 provider 安装下沉为 `runtime::ensure_crypto_provider`，模型客户端与 HTTP 引擎统一调用。同时模型接口的连接失败信息改为携带 reqwest 完整错误源链（TLS / 代理 / DNS / 超时根因直达），不再只剩一句 "error sending request" 无法定位。
- 设置页模型名称不再保留文本输入框，只留一个原生下拉：刷新前显示当前模型值，刷新后列出服务商返回的真实模型，当前值不在列表中时也保留为兜底选项，提示文案同步去掉「手动填写模型名」。
- `apistudio-mcp` 未识别参数静默退出 0（假绿）：此前 `--bogus`、`--runn` 这类拼写错误会无条件回落到 MCP stdio 模式并因 stdin EOF 安静退出 0，CI 里显示「通过」；现在非 `--run` / `--list` 场景下出现任何程序名之外的参数直接报用法并退出 3。
- `--check-workspace` 对非工作区目录报错误导方向：此前把「元信息文件缺失」与「格式版本过高」压成一个 bool，空目录会得到「格式版本高于当前程序支持的版本」并把人往版本兼容方向引；现在 `meta_format_state` 返回三态（缺失 / 过高 / 损坏），缺失时输出与 `--list` 一致的「不是 ApiStudio 工作区（缺少 apistudio.workspace.json）」并退出 2，过高与损坏各报各的原因。
- 压测上限放开：并发数上限 200 → 1000、总请求数上限 10000 → 100000（此前为纯防呆护栏值），前端校验、输入框 max 与后端 `perf_run` 校验、提示文案同步调整。
- 许可页「复制全文」按钮从页面头部移入 MIT License 卡片头部右侧，与许可文本框右缘对齐。
- 分享页布局改为单列：导出分享包与导入为新项目上下堆叠，宽窗口下不再并排挤压文本域。

### 文档

- 「快速了解青丘湖 ApiStudio」（中英）同步：AI Agent 默认 DeepSeek 与刷新模型下拉用法、压测并发与总量上限、`apistudio-mcp --run` 退出码契约与 CI 门禁用法、最佳实践新增「把测试集挂进 CI 门禁」。

## [0.6.6] - 2027-01-01

### 安全

- Mock 服务 CORS 收紧：带 `Origin` 的请求此前一律回显任意来源并允许携带凭据，现改为仅当来源主机为 localhost / 回环地址（含 `[::1]`）时才回显并放行凭据，本机前端联调行为不变，用户浏览器里任意外部网页不再能跨源读取 Mock 响应或污染命中日志；外部来源与非法 Origin 不返回任何跨源放行头，新增 `is_loopback_origin` 边界单测与跨源集成断言。
- Agent/MCP 通道本地文件读取白名单：`send_request` 的 form_data `@路径` 与二进制体文件路径此前可指向任意本地文件并随请求外发（提示注入场景下可把本机文件 POST 到任意外网地址），现要求路径必须位于应用数据目录内（`canonicalize` 后比对前缀，防 `..` 与符号链接绕过），越界路径直接报错；工具返回值新增 `files_read_local` 审计字段，列明本次请求实际读取的本地文件供调用方与用户审查，图形界面通道不受影响。

### 修复

- Mock 端口越界静默截断：`mock_start` 端口参数此前先 `as u16` 截断再过滤，传入 70000 会被截为 4464、传入 -1 会被截为 65535 后照常启动，现改为在 i64 域先校验 `1024–65535` 再转换，越界直接返回错误并提示范围。
- `update_api`/`create_api`/`send_request` 参数解析静默吞错：`auth`、`assertions`、`spec` 三个结构化字段解析失败时此前既不报错也不写入，模型基于「已修改」的错误前提继续对话，现改为解析失败字段以 `warnings` 数组随返回值告警，模型可自我纠正。
- Basic 认证空凭据：用户名与密码均为空时此前仍发送 `Authorization: Basic Og==` 头（与 bearer 空值跳过行为不一致，部分网关会拒绝请求），现改为两字段全空时跳过该头。
- 前端确认框并发覆盖：`askConfirm`/`askText` 此前整体覆盖对话框状态导致前一个 Promise 永久挂起、调用方后续流程静默失联，现改为覆盖前以「取消」回调旧 resolver，前一个调用以取消语义正常落地，并补前端回归测试固化该行为。
- Agent「本地服务免 Key」误判：本地判断此前用子串匹配，`https://evil.com/?host=127.0.0.1` 之类拼接会被误判为本地服务，现改为 URL 解析后按 `host_str` 与回环地址判断，新增 9 组边界单测。

### 性能

- Mock 规则缓存：Mock 服务此前每个请求都加锁查库取全量规则，压测 Mock 时全部请求串行化在同一把锁上，现改为 `Arc` 快照缓存、请求路径零查库，规则增删即时刷新、启动前刷新、状态轮询兜底刷新（覆盖协作导入旁路写入）三路保证一致性。
- 上传流式化：form_data 的 `@文件` 与二进制体此前整文件读入内存再构造请求（上传 1GB 文件占用 1GB 堆内存），现改为 `ReaderStream` 64KB 分块流入请求，预览仍按 16KB 采样，新增 `tokio-util` 依赖。
- 测试集并发执行：测试集此前逐用例串行 await，现改为用例级 `buffered(6)` 并发（取数保持串行、报告按原用例顺序槽位重排，语义与产物顺序不变）。
- 变量替换复用映射：`{{变量}}` 替换此前每次调用都从变量表重建 HashMap，一次请求要重建几十次，现改为请求入口构建一次映射后全链路复用（HTTP 执行链 22 处替换全部切换），原接口保留为兼容包装。

### 变更

- 跨进程写锁改造：全局 `<数据目录>/write.lock` 改为按工作区粒度的 `<数据目录>/locks/<工作区 uid>.lock`（键取工作区跨机器 uid，同一工作区在所有机器上是同一把锁），互不相干的工作区写入不再竞争同一把锁；锁持有者由后台心跳线程每 3 秒续期锁内时间戳，等待方以「心跳超龄（≥12 秒无续期）」判定崩溃残留后才抢占，不再单看 mtime，修复大项目重建索引、网络盘工作区等合法长写入超过旧版 4 秒重试预算即报错、以及旧版 30 秒 mtime 抢占在慢写入时抢锁导致交错写的问题；总等待预算放宽到约 15 秒，Drop 释放与抢占均校验锁内 pid 归属，避免换手后误删对方锁文件；同步更新 `docs/collab-git-workspace.md` 与 `docs/headless-runner.md` 的锁描述。
- db.rs 按领域拆分：2247 行的单文件拆为 `db/` 子模块目录（util/schema/init/settings/projects/folders/apis/trash/envs/history/testing/flows/mock_rules/changelog/tests 共 16 个文件），`mod.rs` 全量重导出，`db::` 公开 API 与调用路径完全不变，后续 schema 迁移与领域改动回归面更清晰。
- 代码生成器骨架化：16 种语言的生成函数收敛为共用「请求头循环骨架」（`render_headers`），fetch 与 axios 共用同一 headers 块输出，删除与 `rust_quote` 重复的 `go_quote`，语言分发由 16 臂 match 改为查表（新增语言只需登记生成器）；重构前后 16 种语言共 289 行生成代码经金样对比逐字节一致。
- 数值断言容差语义明确化：等值断言此前用 `f64::EPSILON` 当绝对容差（大数值上等效严格相等、语义含混），现改为文档化常量 `NUMERIC_EQ_TOLERANCE = 1e-9`，可吸收 0.1+0.2 类浮点抖动而不误判大数值。
- 字节格式化统一：`formatBytes` 此前在 `utils.ts` 与 `updater.ts` 双份实现且行为不一（前者无 GB 档不处理非有限数），现统一为 utils.ts 单份健壮实现。
- 版本同步脚本纳入 README 徽章：`sync-version.mjs` 此前只同步 package.json/Cargo.toml/tauri.conf.json/Cargo.lock，README 徽章靠发版手动改，现一并纳入（中英文两份），避免徽章与实际版本漂移。
- 代码评审记录移至 `docs/CODE_REVIEW.md`。

### 新增

- 无界面执行器（Headless Runner）：复用 `apistudio-mcp` 二进制新增 `--run <工作区>` 与 `--list <工作区>` 模式（无参数仍进入 MCP stdio 服务），支持 `--suite/--flow/--case` 三类目标（互斥）、`--env`、`--var k=v`、`--secrets <路径|->`（标准输入注入）、`--reporter console,json,junit,html`、`--out`、`--fail-fast`、`--timeout`、`--concurrency` 与 `--quiet`；执行对工作区只读（内存索引 `build_in_memory`，不落盘、不建写锁、不写凭据），凭据按 `--secrets > 环境变量 APISTUDIO_SECRET_<环境名>_<键名> > 本机加密覆盖` 三层优先级解析并只进内存；退出码契约 0-5（通过 / 断言失败 / 工作区损坏 / 参数错误 / 凭据缺失 / 执行期错误）固定不变；四种报告器出口一律经既有脱敏逻辑加值级兜底掩码，凭据键名清单只列键名；运行前后 `git status` 一致作为纯净性硬指标。执行语义与图形界面共用 `runner` 同一份实现。新增 `headless.rs`、`report.rs` 与索引器内存构建路径；`apistudio-mcp` 补上 `--eval-script` 脚本沙箱子进程入口（此前脚本子进程只会拉到 MCP 主流程）。新增集成测试 `headless_cli.rs`（退出码 0-5 全矩阵、fail-fast、并发保序、凭据注入与脱敏、纯净性与 `--list`）共 13 项。
- 前端自动化测试基建：引入 Vitest 5 并新增 `pnpm test` / `pnpm test:watch` 脚本，首版 33 个用例覆盖 `formatBytes` 边界与单位档位、JSON 词法分词（含引号转义）、Markdown 渲染五组 XSS 注入回归，以及对话框并发覆盖的行为固化。

### 测试与验证

- 全量验证通过：`cargo test` 197 个 Rust 用例（167 库 + 8 集成 + 13 headless + 5 进程池 + 4 沙箱）、`vue-tsc --noEmit` 零报错、`pnpm test` 33 例全过、`pnpm version:sync --check` 六处版本一致；代码生成器重构前后经金样对比逐字节一致（16 种语言 289 行）。

## [0.6.5] - 2027-01-01

### 安全

- 脚本沙箱子进程隔离：Boa 0.22 不支持中断执行回调，此前预/后脚本在主进程内跑死循环会直接卡死应用，现改为预/后脚本一律派发到子进程执行（`--eval-script` 复用主程序二进制，不新增可执行文件），stdin/stdout JSON 管道通信，整体 5 秒超时到点 `kill` + 回收，循环层面另设 5,000,000 次迭代限额兜底；脚本报错统一翻译为可读文案（含超时提示），新增 `script_sandbox.rs` 集成测试覆盖正常脚本、死循环与超时终止。
- Tauri CSP 收紧：`tauri.conf.json` 配置生产与开发 CSP（`style-src 'unsafe-inline'`、`img-src` 放行 http/https/data/blob、`connect-src` 仅放行 IPC 通道与 dev 的 HMR WebSocket），WebView 内前端脚本不再能向任意远端发请求。
- Agent 写操作确认：`AgentConfig.confirm_writes` 默认开启，8 个写类工具（新建/更新/删除接口与目录、保存环境、导入等）执行前经 `tool_approval` 事件向前端推送审批卡片，等待用户批准或拒绝（最长 300 秒，超时与拒绝一律按拒绝处理）；设置页可关闭该开关。
- MCP/Agent 出口与凭据解耦：`search_apis` 改为复用全局搜索的轻量 SQL 查询（多词项 AND 匹配名称/URL/描述/方法/项目名，空关键字走新增 `api_summaries` 枚举接口摘要），不再为一次搜索回填全部密封凭据；`global_search` 增加可选 `project_id` 限定单项目。

### 新增

- Cookie 罐：新增 `cookies.rs`，按项目内存隔离保存会话 Cookie，解析 `Path/Domain/Max-Age/Expires/Secure/HttpOnly` 属性，请求未显式携带 Cookie 时按目标 URL 自动注入、响应 Set-Cookie 自动回写，下载与压测共用同一作用域；调试页新增 Cookie 卡片与 `cookie_list` / `cookie_clear` 命令。
- Mock 服务 CORS 支持：普通响应按 `Origin` 回显来源并附加 `Allow-Credentials` 与 `Vary`，OPTIONS 预检直接短路 204 且不写命中日志，浏览器跨域调用 Mock 不再被拦。
- Rust 侧压测引擎：新增 `perf.rs`，压测从浏览器 worker 池迁移到 Rust 侧 `Semaphore` 控制并发直发，压测不写请求历史、不持久化环境变量，支持随时取消，前端 `PerfPanel.vue` 改用新命令并保留实时进度事件。
- 全局搜索：新增 `search.rs` 轻量 SQL 全局搜索（只读名称/描述/URL/方法等轻字段，不 hydrate 凭据），支持空格分词的多关键字 AND 模糊匹配、LIKE 转义与相关性排序（名称全等 > 前缀 > 包含 > 其它字段），分组返回项目/目录/接口并给出总数与截断提示；搜索框位于顶栏，结果面板以固定弹层挂在输入框正下方（位置随焦点、输入、窗口缩放与滚动实时重算），支持 ↑↓ 选择、Enter 打开、Esc 清空、关键字分段高亮与状态筛选；新增 9 项搜索单测（含项目范围限定）。
- 项目树按项目懒加载：应用启动只拉取当前项目的目录与接口树，切换/打开跨项目标签时按需补拉（`ensureTree`），上百上千项目时启动不再全量 hydrate；3 万接口（1000 项目 × 30 接口）规模下全局搜索 debug 实测 58–147ms。

### 变更

- 界面布局调整：项目下拉、「新建项目」「编辑」与「+」新建按钮移入接口树侧栏顶部一行，顶栏仅保留全局搜索框；设置页改为自适应单列堆叠；协作视图改为单列布局，「启用协作」按钮移至默认工作区卡片标题栏。
- i18n 按领域拆分：`src/i18n.ts` 拆为 common/request/agent/settings/testing/mock/docs/collab/io/menus 十个模块，中英文 key 集合一致（各 1128 个）。
- README 重构：英文版 `README.md` 设为默认，中文版更名 `README.zh-CN.md`，同步补齐项目结构、测试、发布 SOP、代码签名与功能说明（Cookie 罐、Mock CORS、Agent 写确认、Rust 侧压测、clippy 门禁）。
- CI 增加 Rust 门禁：Ubuntu 矩阵新增 `cargo clippy --workspace --all-targets --locked -- -D warnings`，全部 clippy 告警（67 项）已清零。
- 新增代码评审记录 `CODE_REVIEW.md` 与文档 `docs/headless-runner.md`、`docs/share-package-guide.md`。

### 测试与验证

- `cargo test --workspace --locked` 全量通过（主程序 lib 143 项、`agent_http` 6 项、`check_workspace_cli` 2 项、`script_sandbox` 4 项、`qqhu-codesign` 33 项、`qqhu-secret` 9 项）；`cargo clippy --workspace --all-targets --locked -- -D warnings` 0 告警；`pnpm build`（`vue-tsc --noEmit` + vite）通过。

## [0.6.4] - 2027-01-01

### 安全

- 敏感凭据加密存储（单一密文副本）：接口、目录统一参数与项目统一参数的 `AuthConfig` 五字段（`bearer_token`、`basic_username`、`basic_password`、`api_key_value`、`oauth2_token`）以及环境变量中 `secret=true` 的值，改为仅以 XChaCha20-Poly1305 密文保存在 `<数据目录>/local-secrets/<工作区 id>/<实体 uid>.secret`（`enc:v1:<base64url(nonce||ct||tag)>`，AAD 绑定工作区 uid、实体 uid 与字段名），SQLite 索引列（`apis.spec`、`environments.vars`、`projects.shared`、`folders.shared`）与工作区文件只保存剥离后的定义，读取时由新增 `vault.rs` 解密水合并回内存，`index.rs` 不再把覆盖凭据反向写入索引；schema 升至 v8 并开启 `secure_delete`，旧库按既有策略弃用重建清掉历史明文页；启动时把旧版明文 `local-secrets/*.json` 逐文件迁移为 `.secret` 密文（回读校验一致后删除原文件），重建索引时把旧版 `project.json`、`folder.json` 里残留的明文统一参数认证迁移进加密覆盖并把文件改写为剥离形态。
- 主密钥与平台载体：扩展 `crates/qqhu-secret` 为 `Keystore` + `MasterKey`，每个数据目录一把 32 字节随机主密钥（并发安全原子创建、已存在不覆盖），Windows 用 DPAPI（CurrentUser + 固定 entropy，`keystore/master.key.dpapi`）、macOS 用钥匙串（条目账号按数据目录路径 FNV-1a 哈希隔离）、Linux 用 0600 文件（界面明示降级）；主密钥缺失或损坏时拒绝自动生成新密钥并明确报错要求重新录入，密文被篡改或跨实体复制时解密失败报错不回落空值；设置页新增「凭据保护」卡片（主密钥载体与就绪状态、允许 MCP 读取明文凭据开关、清除本工作区凭据、重建主密钥），新增 `secret_status`、`clear_workspace_secrets`、`reset_keystore` 三个命令；保留 `SecretStore` 条目式接口供 `qqhu-codesign` 继续保存 PFX 口令。
- MCP 与 Agent 出口脱敏：新增 `redact.rs`，`tools::dispatch` 统一对返回值做脱敏，认证五字段、`secret=true` 环境变量、键名命中 `authorization`/`token`/`password`/`secret`/`api_key`/`apikey`/`cookie` 的键值行以及 URL 查询串敏感参数一律输出 `******`；默认全部工具脱敏，仅当设置页开启 `mcp_expose_secrets` 后读取类工具（`get_api`、`list_environments`、`parse_curl`、`generate_code`）返回明文，执行类与写入类工具任何情况下都不回显凭据；`generate_code` 默认输出 `{{变量}}` 占位、仅在开关开启且显式传 `resolve_secrets=true` 时展开实际值；`upsert_environment` 的键值项支持 `secret`/`description` 标记；请求历史写入前对 URL 敏感查询参数掩码，`list_history` 出口再脱敏兜底；MCP `instructions` 同步说明默认脱敏口径。
- 模型 API Key 纳入加密与旧库自动迁移：schema 升至 v9，`db::save_settings` 在写 `meta.settings` 前清空 `agent.api_key` 并写入全局设置作用域的加密覆盖 `local-secrets/_global/<作用域 uid>.secret`（作用域 uid 持久化于 `meta.vault_scope_uid`，AAD 为 `enc:v1|global|<作用域 uid>|agent.api_key`，不同数据库互不干扰），`db::get_settings` 读取后解密水合；旧库（schema 7 正式库与 schema 8 开发库）弃用重建前先取出旧 `meta.settings` 里的明文 API Key，重建后自动写入加密覆盖，用户无需重填且旧库文件里的明文随删除消失；主密钥缺失或密文被篡改时应用仍可启动，`get_settings` 返回空 Key 并把可读告警放进运行期字段 `settings_warning`（不持久化），设置页「凭据保护」卡片红色提示，此时保存其它设置不会覆盖或删除原有密文；「清除本工作区凭据」同时清除 `_global` 密文作为修复后的统一重新录入入口；设置页凭据说明文案同步改为「模型 API Key 已加密、未标记密钥的环境变量与请求头/请求体仍为明文」。
- 工作区统一参数凭据剥离补漏：`workspace.rs::project_to_file` 与 `folder_to_file` 此前直接复制 `shared`，导致项目与目录统一参数里的认证凭据明文写入 `project.json`、`folder.json`，现与接口同口径剥离并纳入加密覆盖；提交前凭据扫描改为解密覆盖后在内存比对，不产生明文落盘。

### 测试与验证

- `cargo test --workspace` 全量通过（主程序 lib 109 项、`agent_http` 6 项、`check_workspace_cli` 2 项、`qqhu-codesign` 33 项、`qqhu-secret` 9 项，共 159 项）；新增 `vault` 模块 8 项测试（密文往返与篡改/跨实体调包拒绝、旧明文 `.json` 迁移、项目与目录 shared 认证剥离与水合、旧明文 shared 索引迁移、清空覆盖与重置主密钥拒绝、环境 secret 与接口 auth 经 SQLite 往返、模型 API Key 写入 `_global` 密文覆盖且篡改后告警并保留原密文、旧库明文模型 API Key 重建时自动迁入加密覆盖）、`redact` 2 项测试与 MCP 端到端哨兵测试（断言 SQLite、工作区文件与 `.secret` 覆盖中检索不到 `SENTINEL_*` 明文，默认工具输出脱敏、开关只放开读取类工具、写工具不回显、`generate_code` 默认占位、历史 URL 掩码）；`pnpm build` 通过。

## [0.6.3] - 2027-01-01

### 变更

- 协作重构为 Git 工作区：新增「协作」视图与「分享」视图，项目数据改为工作区目录下的镜像目录树文本 JSON（每个项目 `projects/<目录>/project.json` 与 `apis/`、`mock/`、`tests/cases/`、`tests/suites/`、`flows/`，环境位于 `environments/`）作为唯一事实源、SQLite 降级为可整库重建的本地索引；schema 升至 v7，新增 `workspaces`、`entity_uids`、`trash_items` 表，`environments` 按工作区唯一，移除 `apis.deleted_at`、`changelog` 表与旧版迁移路径（结构版本不同的旧库直接弃用重建），首次启动在数据目录自动脚手架默认工作区并把默认项目、示例接口、Mock 规则与示例环境写成文件；新增 `workspace.rs`（UUIDv7 uid、Windows 保留名与大小写折叠的文件名清洗、文件 DTO、原子写盘与本地凭据覆盖）、`store.rs`（统一写入口、`write.lock` 跨进程锁、改名与移动重命名落盘、写入前 mtime 校验拒绝覆盖外部改动、非协作工作区回收站快照与恢复）、`index.rs`（全量重建按 uid upsert、文件签名轮询 `poll`、合并中跳过删除判定、损坏文件保护、`verify` 悬空引用与非法文件报告）、`git.rs`（系统 git CLI 封装，不保存凭据、写入仓库级 `core.hooksPath` 与 `longpaths`）、`ws_commands.rs`（工作区增删与克隆、启用协作、状态、差异、仅快进拉取与分叉时显式合并、推送、冲突解决、历史与从历史恢复、索引重建、提交前引用一致性与暂存区凭据扫描）。
- 凭据与导出安全：接口认证字段与环境变量中新增 `secret` 标记的值写入仓库文件时恒为空、真实值存应用数据目录 `local-secrets/<工作区 id>/<uid>.json`，环境编辑界面新增「密钥」勾选与未配置提示，发送请求、测试与流程前缺凭据直接报错列出缺失键名；分享包、自有格式与 Postman 导出统一剥离认证字段与敏感请求头，接口文档沿用脱敏规则，仅 `generate_code` 保留按环境解析的代码示例并提示勿外传。
- 工作区级激活环境与状态栏同步指示：新增 `active_env_id`、`set_active_env` 命令按项目所属工作区解析并记录 `workspaces.active_env_uid`，后端 `runner`、`docs`、`agent` 统一按工作区解析，克隆或首次打开工作区无激活记录时自动选中该工作区首个环境、无环境时提示；状态栏新增同步徽标（合并中、有未提交改动、领先落后、已同步），新增 `project_workspace_map` 让「复制到其他项目 / 移动至」只列同工作区项目，接口与目录跨工作区移动在数据层直接拒绝。
- 排序与写入一致性：目录与接口保存后对同级按 `sort_order` 与 id 归一化为连续序号并回写受影响文件；写入前比对外部修改的 mtime 避免覆盖同事刚拉下的改动。
- 复用 `apistudio-mcp` 二进制新增 `--check-workspace <目录>` 只读校验入口，输出悬空引用与非法文件清单并以非零退出码供 CI 使用；更新中英文 README 与快速了解文档，新增设计文档 `docs/collab-git-workspace.md`。

### 移除

- 分享线移除合并能力：删除 `preview_merge`、`apply_merge` 命令与跳过 / 覆盖 / 另存三种冲突策略、`MergePlan` / `MergeItem` / `MergeResult` 模型与界面，导入分享包改为「导入为新项目」，为实体生成新 uid 并重映射用例、用例集与流程引用，不改动已有项目也不产生提交；`export_share` / `export_share_file` 保留校验和仅作完整性校验。
- 变更记录整体下线：删除 `changelog` 表、`add_changelog` 埋点、`list_changelog` / `clear_changelog` 命令、`ChangeLogEntry` 模型与视图卡片，操作历史以 Git 提交为准。
- 回收站由软删除改为本地快照表：非协作工作区删除接口先提交快照再删文件与索引行，恢复沿用原 uid 并支持原目录消失回落根目录与同名加后缀，协作工作区删除直接删文件不进回收站、未提交文件在确认框提示不可恢复。

### 修复

- 提交前凭据扫描误把 `api_key_in`、`api_key_name` 等字段名判为明文导致普通接口文件被拦截，改为键名边界判定，并补充识别以 `{"key": "Authorization"}` 分行保存的敏感请求头；启用协作后新仓库首次推送没有 upstream 时自动回退 `git push -u origin HEAD`；改名与改名冲突下 `git checkout --ours/--theirs` 取不到干净版本且索引 stage 版本带冲突标记，改为从 `HEAD:<路径>` 与 `MERGE_HEAD:<路径>` 取选定一侧原始版本落盘、该侧树中不存在路径时删除并暂存，全部解决后自动重建索引。

### 测试与验证

- `cargo test` 全量通过（lib 98 项、`agent_http` 6 项、`check_workspace_cli` 2 项、workspace crates 6 项），新增工作区文件往返与改名不残留、凭据覆盖与脱敏、非协作与协作删除差异、合并中只增不删、悬空引用与损坏文件识别、按工作区环境隔离、mtime 过期拒绝保存、跨工作区移动拒绝与 `sort_order` 归一化等单元测试，`git.rs` 自带 7 项真实 Git 场景测试；`pnpm build` 通过（`vue-tsc --noEmit` 与 vite 构建）。

## [0.6.2] - 2026-12-31

### 新增

- 接口参数数据类型选择：Query、Header、Cookie 与 Body 的 form-data / urlencoded 字段行在参数名输入框后新增数据类型选择器（`KvEditor.vue` 新增 `show-type` 开关并接入调试页 `RequestTab.vue`、设计页 `DesignPanel.vue` 与统一参数编辑器 `SharedParamsEditor.vue`，新增 `KvTypeSelect.vue` 以彩色文字显示当前类型并弹出挂到 body 的固定定位菜单，支持 string / number / integer / boolean / object / array / null / any 八种类型与浅深主题各自的八色着色、方向键及 Home/End 移动焦点、Esc 或点击外部收起并把焦点还给触发按钮，菜单下方空间不足时自动向上翻转），`KV` 与 Rust `KeyValue` 新增 `type` 字段且默认值为 `string` 并在序列化时省略默认值以保持旧数据与 MCP 输出不变，统一参数继承覆盖时同步携带并更新该类型（Rust `inherit.rs` 与 mock `mergeSharedLayers` 同步处理），类型仅作为接口文档标注、不改变实际发送的值，`i18n.ts` 补充 `kv.type` 与 `kv.typeTitle` 中英文文案，并新增 `key_value_type_defaults_to_string_and_default_is_not_serialized` 与 `apply_layer_carries_and_overrides_value_type` 两项单元测试。
- 请求体 JSON 语法高亮：新增 `JsonCodeEditor.vue`，采用透明文字的 textarea 叠在着色镜像层上方的实现保留原生输入、撤销、选区与光标，按行调用 `tokenizeJsonLine` 为键、字符串、数字、布尔、null 与结构符号着色并复用主题 `--json-*` 变量（原 `ResponsePane.vue` 内的 `.tk-*` 样式上移至 `styles.css` 供响应美化与请求体共用），调试与设计两种模式下 Body 类型为 `json` 或 `graphql` 时启用该编辑器、其余类型仍用原 `.code-area` 文本框，镜像层与输入层保持相同字体、行高、内边距并同步滚动位置，聚焦态、占位符与超过 2000 行退化为纯文本的保护一并处理。
- 接口标签页选择所属目录：`RequestTab.vue` 在功能区接口状态与接口名之间新增目录选择胶囊按钮（所属目录显示完整路径、在根目录时显示短标签「根目录」并在悬停提示给出完整路径，过长自动省略，按钮固定横向排列并收紧内边距避免被全局 `.empty` 样式误伤或挤压变形，下拉菜单按目录树深度缩进列出「项目根目录」与当前项目全部目录并高亮带对勾的当前项，支持点击外部、按 Esc、切换标签或在打开状态下拉时收起），对已保存且无未保存改动的接口切换目录时立即调用 `store.saveTab` 落库并刷新侧栏接口树（与右键「移动至」效果一致），新建标签或存在其它未保存改动时只更新 `tab.folder_id` 并标记未保存、随「保存」或多标签「保存所有标签」一并提交，菜单底部「新建目录…」以当前所选目录为父目录通过 `store.askText` 输入名称并经 `store.createFolder` 创建后自动归属到新目录，`i18n.ts` 补充 `req.folder.*` 中英文文案。

### 修复

- 设置页测试连接与刷新模型兼容性：`agent.rs` 的 `test_connection` 不再发送 `max_tokens`（gpt-5 / o 系列等新模型会直接以 400 拒绝该参数，而部分厂商又不识别 `max_completion_tokens`，省略 token 上限是兼容面最广的写法），并将客户端统一为连接超时 20 秒、测试连接整体 120 秒、模型列表 60 秒（与对话的 240 秒同源，抽为 `model_client`），同时补上模型名称为空校验、401/403 提示检查 API Key、404 提示检查 Base URL 版本路径，报错信息附带实际请求的方法与完整端点；`list_models` 支持 `data[].name`、`models[]`、顶层数组、字符串数组与 UTF-8 BOM 等非标准响应，404/405/501 时明确提示服务商未提供模型列表接口并引导手动填写模型名；新增 `agent_http.rs` 集成测试用本地 mock 服务覆盖端点拼接、鉴权头、不发送 `max_tokens`、非标准模型列表与错误提示，并补充端点变体与模型列表解析的单元测试。

- 关于页打开数据目录报 ACL 拒绝：原先 `AboutView.vue`、`DocsView.vue` 与 `CollabView.vue` 直接调用前端 `plugin:opener|open_path`，而 `opener:default` 仅放行 `open_url`、`reveal_item_in_dir` 与默认外链，`open_path` 又需要静态路径作用域、覆盖不了便携模式（程序同目录）、用户目录回退与 `APISTUDIO_DB` 自定义路径三种数据目录落点；现改为新增 Rust 命令 `open_app_folder`（`kind` 仅接受白名单 `data` 与 `exports`，与 `about_info` 的 `data_root` 及导出文件共用 `data_base_dir()` 解析数据目录，目录不存在时自动创建，由 Rust 侧直接调用 `tauri_plugin_opener::open_path` 不受 ACL 作用域约束），前端改经 `api.openAppFolder` 调用，并把 `opener:default` 权限保持为最小集合、不再放开任意路径；补充 `app_folder_path_whitelists_data_and_exports` 与 `app_folder_path_rejects_unknown_kind` 两项单元测试。

### 变更

- 接口 URL 输入框浅色背景：`styles.css` 在浅色与深色主题下分别新增 `--url-input-bg` 变量（浅色 `#f3f7fc`、深色 `#1c2430`），`RequestTab.vue` 的 `.url-input` 引用该变量作为底色，让长 URL 输入区在白色面板与深色功能区中都能与周围表面区分开，输入框尺寸、边框、聚焦高亮与等宽字体均保持不变。
- 应用图标与品牌标识更换：新增 `scripts/gen-icons.py`（仅依赖 Pillow，不进入运行时依赖），以 Iconify `thesvg:new-api`（theSVG 集合，MIT 许可）的白色双旋涡与四角星标识叠加 qingqiuhu-linkforge 同款青绿对角渐变（`#2DA4A8→#00565A`）与左上高光的圆角方形底板（铺满画布、按尺寸向下采样），一次生成 favicon 与关于页共用的 `public/logo.svg`、`src-tauri/icons/` 下的 `icon.png`、`128x128.png`、`128x128@2x.png`、`64x64.png`、`32x32.png`、`Square*Logo.png`、`StoreLogo.png`、七档 32 位 BMP 内嵌的 `icon.ico`、十一档 PNG 载荷的 `icon.icns` 与 NSIS / WiX 向导配图 `installer-header.bmp`、`installer-sidebar.bmp`、`wix-banner.bmp`、`wix-dialog.bmp`（配图沿用白底右侧图标与青绿竖向渐变居中图标的原版式和图标位置），并在中英文 README 的「许可」与「开发与构建」章节补充图标图形来源（thesvg:new-api，MIT）与生成方式说明。

## [0.6.1] - 2026-12-31

### 新增

- 接口标签页右键菜单：`RequestTabs.vue` 为每个标签绑定 `contextmenu` 弹出固定定位菜单（按 Esc、点击外部、失焦或缩放关闭并按视口边界自动调整位置），包含「克隆当前标签」（复制请求定义、描述、状态与当前模式并以未保存新标签打开）、「关闭当前标签」（有未保存更改时二次确认）、「关闭所有标签」与「关闭其他标签」（存在未保存标签时汇总条数二次确认）、「强制关闭所有标签」与「强制关闭其他所有标签」（忽略未保存直接关闭）、「保存所有标签」（store 新增 `cloneTab` / `closeAllTabs` / `closeOtherTabs` / `saveAllTabs`，逐个保存未保存标签后统一刷新接口树并提示保存数量，无未保存标签时提示无需保存）。
- 响应文件下载与 HTTP 协议版本切换：响应区状态码左侧新增绿色下载按钮（`resp-dl`，`#16a34a` / 深色主题 `--ok`），桌面端调用新增命令 `download_response` 按当前请求定义重新执行请求（沿用预脚本、变量替换、认证、Cookie、Body 与 HTTP 版本选择），在 Rust 侧以原始字节流写入系统「下载」目录（不受 2MB 响应内存上限截断，重名自动编号为 `name (1).ext`，文件名优先取 `Content-Disposition` 的 `filename*` / `filename`，其次取 URL 末段并按 `Content-Type` 补扩展名，过滤非法字符与路径分隔符），完成后提示保存路径，浏览器预览与 mock 环境则用当前响应体触发 Blob 下载；请求 URL 输入框后新增「HTTP/1.1 / HTTP/2」下拉切换并写入 `RequestSpec.http_version`（默认 `http1.1`，旧数据缺少该字段按默认值处理，Rust 侧通过 `RequestBuilder::version` 显式指定协议版本），响应元信息新增实际协商的协议版本显示（`HttpResponsePayload.http_version`，如 `HTTP/1.1`、`HTTP/2`）。
- 文档界面 Markdown 渲染：`DocsView.vue` 对 Markdown 格式不再直接显示源码，改为引入 `marked`（按需动态加载为独立分包，默认 GFM、关闭 `breaks`）渲染为带样式的文档视图（`styles.css` 新增 `.docs-md` 标题、表格、代码块、引用、列表、链接与分隔线样式），渲染时转义内联 HTML 并把链接协议限制为 `http(s)://`、`mailto:`、相对路径或锚点，OpenAPI 3 与静态 HTML 预览保持不变。
- Windows 安装包品牌化：新增 `src-tauri/tauri.windows.conf.json` 平台配置（仅 Windows 生效，不影响 Linux deb 包名与 macOS），将 `productName` 设为「青丘湖ApiStudio」使桌面快捷方式、开始菜单项、卸载项与安装包文件名显示中文品牌名，同时用 `mainBinaryName: "qingqiuhu-apistudio"` 保持可执行文件与发布脚本、签名验签、更新清单使用的 `qingqiuhu-apistudio.exe` 路径不变；NSIS 安装 / 卸载程序配置 `installerIcon` / `uninstallerIcon` 为 `icons/icon.ico`，并配置由软件 logo 生成的向导图片（`icons/installer-header.bmp` 150×57、`icons/installer-sidebar.bmp` 164×314）与 WiX 的 `wix-banner.bmp`、`wix-dialog.bmp`。
- Agent 对话框与思考强度：`AiPanel.vue` 的输入区改为圆角边框整体容器，顶部增加可上下拖拽的拉伸条（默认高度 112px，范围 72–420px，双击复位，高度写入 localStorage `apistudio.composerHeight` 持久化），发送按钮移入容器右下角并改为圆形按钮配朝上的纸飞机图标（空输入或生成中为禁用态、生成中显示白色转圈），容器底部工具条新增模型下拉（只列用户刷新得到的真实模型，打开且无缓存时自动向服务商拉取，菜单内含「刷新模型」与「自定义模型…」，不再预置模型名）与思考强度下拉（低 / 中 / 高 / 极致，默认中），选中即写入设置并持久化；`AgentConfig` 新增 `reasoning_effort`（默认 `medium`）与 `context_tokens`（300000 / 600000 / 900000，默认 600000）并移除采样温度字段与请求体中的 `temperature`，`agent.rs` 在非默认档位时映射为 Chat Completions 的 `reasoning_effort`（low / high / xhigh，medium 不附带），每次调用模型前按上下文窗口估算 token 并保留 system 与最新消息裁剪历史；新增 Rust 命令 `list_agent_models`（GET {base}/models，Bearer 鉴权，返回去重排序的模型 id），设置页 AI Agent 卡片新增「刷新模型」按钮、模型候选下拉（datalist）与「上下文窗口」三档分段选择；新增 `effort_normalization_falls_back_to_medium`、`effort_maps_to_chat_completions_param`、`agent_config_defaults_to_medium_effort`、`context_window_only_accepts_three_tiers`、`estimate_tokens_counts_cjk_and_ascii`、`trim_keeps_system_and_newest_within_budget`、`trim_truncates_oversized_last_message`、`parse_model_ids_sorts_and_dedups` 八项单元测试。

- 项目与目录统一参数：`Project` 与 `Folder` 新增 `shared` 字段（包含 Header / Query / Cookie 三组 KV 与统一认证 AuthConfig），SQLite schema 升级到 v6，`projects.shared` 与 `folders.shared` 列以 JSON 保存并为旧库自动补列；新增命令 `set_project_shared` 与 `set_folder_shared`，顶部项目栏原「改名」「统一参数」「删除」三个按钮收敛为「编辑」按钮（新增 `ProjectEditDialog.vue`，重命名、统一参数编辑与删除项目集中在一处，删除时先关闭编辑弹窗再走二次确认），目录右键菜单保留「统一参数…」入口（`SharedParamsDialog.vue`），两处共用新增的 `SharedParamsEditor.vue` 按 Header / 查询参数 / Cookie / 认证四页签编辑；新增 `inherit.rs` 负责继承解析，KV 优先级为接口自身 > 直接目录 > … > 顶层目录 > 项目，按 Key 逐项合并（Header 与 Cookie 忽略大小写、Query 区分大小写），高优先级启用行覆盖同名低优先级项并保留原位置与字段原始大小写，高优先级同名禁用行屏蔽继承，空 Key 行忽略；认证为整体配置（`AuthConfig::is_configured` 判定 `auth_type` 非空且非 `none`），接口自身已选择认证方式时用接口的，否则就近取链上第一层已配置的统一认证，全部未配置时保持 `none`；`send_request`、`download_response`、测试用例与流程执行以及 Agent 的 `send_request` 工具在发出前统一使用合并后的生效定义（临时请求与无 `api_id` 的调用只继承项目级），接口调试面板的 Header / Query / Cookie 页签新增虚线只读提示列出继承项与来源项目或目录，认证页签在接口未自配认证时同样提示将继承的统一认证及来源；新增 `apply_layer_overrides_dedupes_and_blocks`、`query_merge_is_case_sensitive`、`effective_spec_prefers_api_then_nearest_folder_then_project`、`api_with_own_same_key_overrides_all_and_empty_chain_is_noop`、`shared_params_persist_and_survive_rename`、`auth_inherits_nearest_configured_layer_and_api_wins` 六项单元测试，mock 后端同步支持统一参数读写、认证继承并在「实际请求」中展开认证头。

### 修复

- 切换卡顿优化：`App.vue` 将接口工作台改为 `v-show` 常驻，从其它页面切回接口调试时不再销毁重建整个工作区；`RequestTab.vue` 去掉标签级的 `key` 让多标签复用同一组件实例（仅切标签时收起状态下拉、改名输入与生成代码抽屉，`PerfPanel.vue` 通过批次序号在切换标签时中止旧压测并清空结果，避免串数据）；`ResponsePane.vue` 将美化与 JSON 分词结果按响应对象用 `WeakMap` 缓存且「原始」视图不再执行格式化与分词，避免大响应在标签与页面间来回切换时反复计算。

### 变更

- 设置页面布局优化：设置页原先采用自适应等宽网格，各卡片高度差异大导致右列「关于与数据位置」下方出现大片空白且 MCP 长配置撑破排布，现改为左侧纵列（外观、请求引擎、窗口与托盘）与右侧纵列（AI Agent 模型、关于与数据位置）各自独立堆叠，MCP 服务卡片横跨双列置于底部、两套客户端配置示例左右并排且代码块等高并改为自动换行（不再出现横向滚动条），请求引擎与 AI Agent 的数值字段统一为三列栅格并为标签预留两行高度使输入框齐平，「关于与数据位置」的数据库路径与数据目录改为标题行加独立路径块展示，列数不再写死而按内容区实际宽度自适应（主区域宽度不足 774px 时双列自动回落单列，卡片宽度不足 360px 时三列栅格降为两列、不足 240px 降为单列，MCP 卡片宽不足 660px 时两套示例改为上下排列）。

## [0.6.0] - 2026-12-31

### 新增

- GitHub Actions 自动发版流水线：新增 `.github/workflows/ci.yml`，在拉取请求、推送 `main` 与手工触发时执行版本号四处一致校验、前端类型检查与构建，以及 Windows / Ubuntu / macOS Intel 三平台的 Rust 工作区全量测试；新增 `.github/workflows/release.yml`，在推送 `v*` 标签时由 `verify` 任务先校验标签、四处版本号与 `CHANGELOG` 条目一致，再由四个平台并行构建（Windows 在 `qqhu-codesign` 签名 CLI 与自签代码签名身份下完成载荷与 NSIS 安装包 Authenticode 签名并做验签，macOS 以 ad-hoc 签名产出双架构产物，Linux 产出 AppImage 与 deb），四平台全部成功后由 `publish` 任务合并清单生成 `latest.json`、创建或更新带 `latest` 标记的 GitHub Release，并在线上校验 `latest.json` 版本、四平台签名与资产可达；新增 `scripts/ci/release.mjs` 提供 `check` / `notes` / `stage` / `manifest` / `verify` 五个零依赖子命令，替代原单平台手工脚本 `make-update-manifest.ps1`，发布不再依赖本机手工生成清单。
- 「最近」改为左侧抽屉并更换图标：新增 `RecentDrawer.vue` 由 `Teleport` 挂载到 `body`，从左侧滑入宽 460px（右边框与向右投影）、遮罩层铺满视口，支持点击遮罩、右上角关闭按钮或 Esc 关闭，头部为标题与关闭按钮，主体列出最近 20 条历史（每条显示方法徽标、接口名、URL、状态码、耗时与时间并随抽屉独立滚动），底部展示记录条数并提供「查看全部历史」按钮，点击条目沿用 `openHistoryItem` 打开对应接口或按临时请求重放；导航栏「最近」图标由 `↺` 字符替换为内联 SVG 时钟图标（圆形表盘加指针，随当前文字颜色着色），移除原 `.recent-pop` 浮层及其样式与点击外部关闭的全局判断，`i18n` 新增 `recent.count`。
- 接口树底部新增「新建接口」按钮：位于左侧接口树内容末尾（`App.vue` 的 `.side-scroll` 内、树列表之后），宽度铺满侧边栏内容区、高 38px，采用虚线边框与圆角，边框与文字使用与搜索框后「+」按钮一致的橙色（`#ff8a00`），悬停时边框与文字加深为 `#ea7a00` 并带淡橙色底（`rgba(255, 138, 0, 0.1)`）；按钮在文档流中跟随树内容排布，树条目增多时自动向下推移并在侧边栏滚动区内随内容滚动，无项目时隐藏，点击直接新建接口标签。
- 生成代码改为右侧抽屉：`CodeGenDialog.vue` 由居中弹窗改为从右侧滑入的抽屉（宽 620px、遮罩点击或 Esc 关闭、头部标题与关闭按钮、工具条语言下拉与重新生成、代码区占满剩余高度并独立滚动、底部显示行数与复制 / 关闭按钮），旧弹窗样式与 `.code-box` 移除。
- 生成代码语言扩展至 16 种：Rust 侧 `convert::generate_code` 在原有 curl / fetch / axios / python / rust / go 之外新增 `http`（HTTP 原始报文，含请求行、Host、Content-Length）、`win_shell`（PowerShell Invoke-RestMethod）、`java_http`（Java HttpClient）、`java_okhttp`（Java OkHttp）、`kotlin`（Kotlin OkHttp）、`csharp`（C# HttpClient）、`php`（PHP cURL）、`ruby`（Ruby Net::HTTP）、`swift`（Swift URLSession）、`dart`（Dart http），前端下拉按 Shell / HTTP / JavaScript / Python / Java / Kotlin / C# / PHP / Ruby / Go / Rust / Swift / Dart 分组并记住上次选择（localStorage `apistudio.codegenLang`）；mockBackend 同步补齐 16 种语言示例；新增 Rust 单元测试 `generate_code_supports_all_languages` 逐一校验方法、URL、请求头与请求体。
- 接口树搜索与「+」新建面板：侧边栏顶部新增搜索条（放大镜图标 + 关键字输入框 + 内嵌接口状态筛选下拉 + 橙色 `+` 按钮，原 `+ 新建 ▾` 菜单移除），输入关键字匹配当前项目与置顶示例接口的名称、URL、描述与方法（不区分大小写，按 Esc 或 `×` 清空关键字与状态筛选）；筛选下拉为自绘弹层（非原生 select），按接口状态区分全部 / 开发中 / 已完成 / 需修改 / 已废弃并显示对应颜色圆点（开发中蓝、已完成绿、需修改黄、已废弃红）；搜索或筛选生效时目录树只保留命中接口所在的目录链并强制展开（`FolderNode.vue` 新增 `forceExpand`），示例接口同步过滤，无命中时显示「没有匹配的接口」。
- 「+」新建面板：点击橙色 `+` 弹出固定定位卡片面板，分「新建」与「导入」两组，新建组提供 HTTP（新建接口标签）、GraphQL（POST + GraphQL 请求体）与目录（新建根目录）三项，导入组提供「cURL 导入」（弹窗粘贴 cURL 命令或 http(s) 地址，解析后保存到项目根目录并自动打开）与「其他文件导入」（打开导入集合弹窗，支持 Postman Collection、OpenAPI 3 / Swagger 2 与 ApiStudio 分享包）；示例图中的 SSE、WebSocket、Socket.IO、gRPC、TCP 客户端、Markdown、AI 智能提取 API 文档与 IDEA 上传当前版本不支持，未放置空按钮。
- 接口树目录右键菜单：新增 `FolderContextMenu.vue` 与 store 的 `folderMenu / openFolderMenu / closeFolderMenu`，在 `FolderNode.vue` 的目录行绑定右键事件（与接口右键菜单互斥展示，按 Esc、点击外部、失焦或缩放关闭并按视口边界自动调整位置），菜单包含「新建」子菜单（HTTP、GraphQL 以 POST + GraphQL 请求体新建标签、目录新建子目录）、「粘贴接口/文本」（粘贴 cURL 命令或 http(s) 地址，cURL 走 `parse_curl`，保存到该目录后自动打开）、「全部运行」（顺序调用 `send_request` 且 `save_history=false`，结束后汇总成功与失败数量）、「分享」（合并目录及子目录下全部接口为一份 OpenAPI 3.0 文档复制到剪贴板）、「复制到其他项目」（递归复制目录、子目录与接口）、「移动至」（弹窗选择目标项目与目录，同项目移动时过滤自身与子孙目录）、「复制」（同级生成「{name} 副本」并递归复制）、「编辑」与「删除」；示例图中的 SSE、WebSocket、Socket.IO、gRPC、TCP 客户端与 Markdown 均为当前不支持的类型，未放置空按钮，「复制到其他分支」按项目 / 目录能力对应为「复制到其他项目」。
- 目录跨项目移动：Rust 侧新增 `db::folder_subtree_ids`、`db::move_folder` 与 `commands::move_folder`，移动目录时子目录与未删除接口的项目归属一并迁移（回收站中的接口留在原项目），命令层校验目标目录不属于当前目录子树与目标项目；前端 `api.moveFolder` 与 mockBackend 同步支持，并更新已打开标签的归属项目；新增 Rust 单元测试 `move_folder_moves_subtree_and_apis_across_projects`。
- 接口树右键菜单：新增 `ApiContextMenu.vue` 与 store 的 `apiMenu / openApiMenu / closeApiMenu`，接口树目录内接口（`FolderNode.vue`）、置顶示例接口与项目根接口（`App.vue`）右击均可弹出菜单，支持按 Esc、点击菜单外部、窗口失焦或缩放时关闭并按视口边界自动调整位置；菜单项包括「分享」（把单个接口转成 OpenAPI 3.0 片段复制到剪贴板，含当前环境解析出的 `servers`、Query 与 Header 参数、请求体示例与 200 响应）、「复制为 cURL」「复制为 Fetch 代码」（走现有 `generate_code`）、「复制到其他项目」（弹窗选择目标项目与目录后新建副本）、「移动至」（弹窗选择目标项目与目录，同步更新已打开标签的归属项目与目录，支持同项目换目录）、「复制」（复制按当前环境变量替换后的接口 URL）、「克隆」（同目录生成「{name} 副本」并自动打开，重名自动递增）与「删除」（沿用二次确认并进入回收站）；分支等本应用不存在的概念按项目 / 目录能力对应实现。
- JSON 高亮美化：`src/utils.ts` 新增 `tokenizeJsonLine` 与 `isJsonText`，按行把格式化后的 JSON 切分为键、字符串、数字、布尔、null 与结构符号；响应区「美化」视图（合法 JSON 且 `content_kind=json`、行数不超过 3000）与「实际请求」的请求体预览按类型着色，新增主题变量 `--json-key / --json-string / --json-number / --json-boolean / --json-null / --json-punct`（浅色与深色各自适配），并为 `.code-line` 增加最小行高避免空行塌陷；「原始」视图保持纯文本不着色，非法 JSON 或超大响应自动回退纯文本。
- 接口工作区布局重排：工作台顶部新增已打开接口标签栏 `RequestTabs.vue`（方法徽标、名称、未保存圆点、关闭按钮与新建按钮，支持中键关闭、滚轮横向滚动与激活标签自动滚入视野，切换他项目标签时同步切换项目），其下依次为功能区、请求方法 / URL 与发送保存行、参数页签、字段值编辑区与响应区；功能区提供「设计 / 调试 / 接口用例 / 一键压测 / Mock」五种真实模式，以及接口状态下拉与行内修改接口名（点击名称进入编辑，回车确认、Esc 取消），请求编辑区原有的名称与环境下拉框收敛到功能区与顶栏。
- 接口状态持久化：`ApiDoc` 新增 `status` 字段（developing / done / deprecated，对应开发中 / 已完成 / 已废弃），`apis` 表新增 `status` 列并将 schema 升至 v5，旧库启动时自动补列并回填开发中，保存接口时规范化空值；协作分享包缺少该字段时按开发中归一化后再比较，避免旧分享包被误判为冲突；新增 Rust 单元测试 `api_status_persists_and_defaults` 覆盖默认值、修改与清空回退。
- 接口页「设计」模式：`DesignPanel.vue` 集中维护接口名称、状态、描述与请求定义，请求定义以 Header / Query / Body / 断言四个并排页签切换（页签带启用数量或非空圆点标记），各页签复用现有 `KvEditor` 与 `AssertEditor`，修改后由同一保存按钮写回接口树。
- 接口页「接口用例」模式：`CasesPanel.vue` 按当前接口筛选项目测试用例，支持用当前断言一键新建用例、逐条运行并展示状态码、耗时与每条断言结果，可删除用例或跳转到自动化测试视图，未保存的请求先引导保存为接口。
- 接口页「一键压测」模式：`PerfPanel.vue` 使用现有 `send_request` 通道按当前请求定义并发发送（并发 1–200、总请求数 1–10000），实时展示完成进度，结束后汇总成功率、QPS、总耗时、平均 / P50 / P95 / P99 / 最大耗时、状态码分布、耗时区间分布与错误样本，支持随时停止并按已完成样本出结果；压测请求 `save_history=false` 且不回写环境变量，离开页面时自动停止。
- 接口页「Mock」模式：`MockPanel.vue` 从当前请求 URL 解析路径（去掉 `{{变量}}` 前缀、协议主机与查询串），按与后端一致的精确 / 前缀规则筛选本项目 Mock 规则，支持按当前接口新建规则（命中响应优先作为响应体）、编辑规则、启停服务与复制 Mock 地址，并可跳转 Mock 服务视图。
- 响应面板重排：响应页签常驻显示，状态码、耗时、大小、测试统计与截断标记移到页签行右侧；美化视图按行号展示并限制在 3000 行以内，超出时回退到单个 `pre` 节点避免生成过量 DOM，原始文本与 HTML 预览保持不变；实际请求信息与复制按钮收拢到底部工具条。
- 快捷了解文档同步：`quickstart.zh.md` / `quickstart.en.md` 的「一键压测」章节由「当前版本尚未内置」更新为内置面板的并发设置、统计指标、不写历史与可停止等实际行为说明。
- 回收站：主区域底部状态栏「设置」左侧新增回收站入口（垃圾桶图标，与设置 / 关于 / 许可并排）；删除接口改为软删除进入回收站（`apis` 表新增 `deleted_at` 列，schema 升至 v4，旧库自动补列），回收站默认保留 90 天，启动与打开回收站时自动清理超过 90 天的接口并清空测试用例引用；删除目录时目录内接口一并进回收站，恢复时原目录已删除则挂回项目根目录；新增 `list_trash`、`restore_api`、`purge_api`、`empty_trash` 四个命令与「回收站」视图（展示方法、名称、URL、原目录、删除时间与剩余天数，支持恢复、彻底删除、清空回收站，后两者二次确认），恢复后接口树自动刷新并记录变更日志；删除接口不再立即清空测试用例引用，彻底删除或超期清理时才清空。
- 左侧导航栏顶部新增「最近」菜单（位于「接口调试」上方）：点击展开浮层，列出最近 12 条请求历史（方法徽标、名称与 URL），点击条目直接打开对应接口（无关联接口时按临时请求打开），头部提供「查看全部历史」跳转历史记录视图，点击菜单外任意位置收起；折叠导航栏时仅保留图标，新增 `recent.*` 中英文词条；开发期 Mock 种子补充两条演示历史记录。
- 左侧主导航栏支持收起 / 展开：折叠按钮固定在导航栏底部（展开显示 `«`、收起显示 `»`），收起后导航栏缩为 56px 仅保留图标、悬停显示名称提示，导航项区域独立滚动不挤压折叠按钮，主区自动让出宽度，状态写入 `localStorage`（`apistudio.railCollapsed`）持久化；中英文文案与无障碍属性同步补齐。
- 接口文档（文档管理）：「文档」视图按项目生成 Markdown、OpenAPI 3.0 JSON 与自包含静态 HTML 三种格式并实时预览（HTML 以 data URL 装入沙箱 iframe 预览）；新增 `src-tauri/src/docs.rs` 与命令 `generate_docs`、`export_docs_file`，导出写入数据目录 `exports/` 并返回路径、目录与文件名，界面支持复制全文、在文件夹中显示、打开导出目录；文档包含目录、参数表、请求体、认证、断言与脚本，敏感请求头与字面密钥自动脱敏，模板变量保留；OpenAPI 可被现有导入器往返解析。
- 团队协作（本地文件级）：「协作」视图集中提供分享包导出、导入合并与变更记录三块能力；新增 `src-tauri/src/collab.rs` 与命令 `export_share`、`export_share_file`、`preview_merge`、`apply_merge`、`list_changelog`、`clear_changelog`；分享包为带 `format=qingqiuhu-apistudio-share`、导出人、时间、应用版本与 FNV-1a 校验和的 JSON，包含项目、目录、接口、Mock 规则、测试用例 / 用例集、流程、激活或用例引用的环境与最近 50 条变更记录；合并前预览每项为新增 / 冲突 / 相同并校验校验和（不一致直接拒绝），冲突策略支持跳过保留本地、覆盖本地、两者都保留（来源项加「(导入)」后缀），合并过程包在 `BEGIN IMMEDIATE` 事务内，自动重映射接口 / 环境 / 用例引用并写入一条合并记录。
- 变更记录：数据库 schema 升至 v3 新增 `changelog` 表（按项目与全局记录），命令层在保存 / 删除接口、目录、环境、Mock 规则、测试用例 / 用例集、流程时自动记录操作人（`APISTUDIO_ACTOR` / 系统用户名）、动作、对象与详情。
- 示例接口置顶与可删除：新建数据库或从旧版本升级（尚无示例标记）时，在接口树顶部置顶「示例接口」分组，写入 6 个示例接口（用户列表、用户详情、创建用户、更新用户、删除用户、当前登录用户）与 6 条配套 Mock 规则，覆盖 GET / POST / PUT / DELETE、环境变量 `{{baseUrl}}` / `{{token}}`、Bearer 认证、JSONPath 断言与后置脚本保存变量；旧库补种时同步补齐默认环境的 `baseUrl` 与 `token` 变量；新增 `examples_info` 命令与 `meta` 标记（`examples_folder_id` / `examples_seeded`），用户可逐个删除示例接口（软删除进回收站），全部删除后保留空态提示且重启不会重新生成；`init_memory` 保持不写入示例。
- Mock 端口联动：修改设置里的 Mock 端口（设置页保存或启动 Mock 指定端口）时，所有环境变量与全局变量中指向 `http://127.0.0.1:<旧端口>` / `https://...` / `http://localhost:<旧端口>` 的地址自动改到新端口并保留后续路径与查询串，精确匹配端口边界不误伤 `36580` 这类前缀或外部域名；联动在 `Core::update_settings` 内完成，环境变量更新包在事务里。
- 接口树只展示当前项目：项目仍由顶栏下拉框切换，左侧接口树显示当前项目的目录与接口；`store` 新增全部项目的 `trees` 快照与 `reloadTreeFor`，供置顶示例分组在切换到其它项目时仍能列出示例接口，点击示例接口会自动切回其所属项目再打开；侧栏头部恢复显示当前项目名，底部统计恢复为当前项目的接口与目录数。
- 接口树侧栏宽度可自由拖拉：侧栏右侧新增分隔条，按住拖动可在 220–560px 之间调整宽度，双击复位到 304px，宽度写入 `localStorage`（`apistudio.sidebarWidth`）持久化，AI 面板宽度上限联动侧栏实际宽度计算。
- 侧栏与顶栏细节调整：「快速了解 青丘湖 ApiStudio」入口去掉蓝色背景与蓝色边框，改为与接口树一致的普通行样式（悬停与当前激活均为中性浅底色、保留蓝色文字与图标）；示例接口分组移除「内置」标签（同时删除 `side.examplesBadge` 中英文词条与 `.side-tag` 样式）；顶栏「新建项目」按钮去掉前面的 `+` 号（同时删除仅该按钮使用的 `top.newProjectBtn` 词条），与旁边的「改名」「删除」按钮风格一致。
- 接口树激活态高亮：当前打开的请求对应的接口行（置顶示例接口、目录内接口、项目根接口）以淡蓝背景（`--primary-soft`）加蓝色加粗名称高亮，悬停时保持高亮不被普通悬停底色覆盖；切换到其它项目时只保留当前项目中匹配的激活行，点击置顶示例接口自动切回所属项目后对应行高亮。
- 删除类操作提示改为红色警示：全局 toast 新增 `warn` 类型，删除接口 / 目录 / 项目、环境、流程、Mock 规则、测试用例 / 用例集、彻底删除与清空回收站、清空历史记录、清空协作变更记录成功后不再显示绿色成功提示，统一改为红色警示提示（与删除确认按钮的 danger 语义一致）；保存、复制、测试通过等普通成功提示保持绿色；普通信息提示（`info`）的背景由深灰改为蓝色（浅色主题 `#2563eb`、深色主题 `#2f66d0`，变量 `--toast-info`），提示条四种语义色固定为蓝（信息）/ 绿（成功）/ 红（警示与错误）。
- 快速了解文档置顶：接口树顶部置顶「快速了解 青丘湖 ApiStudio」入口，点击进入内置 Markdown 文档视图（`QuickStartView`），包含什么是青丘湖 ApiStudio、快速发送一个请求、设计 & Mock、调试、一键压测、自动化测试、接口文档、如何邀请协作、最佳实践九个章节，左侧目录由二级标题自动生成并支持点击滚动定位；新增 `quickstart.zh.md` / `quickstart.en.md` 与轻量 Markdown 渲染器 `utils/markdown.ts`（渲染前统一转义、链接仅放行页内锚点与 http(s)），随界面语言切换中英文；「一键压测」章节如实说明当前版本尚未内置该面板及替代做法。

### 修复

- 修复旧库启动 panic：schema v3 旧库的 `apis` 表没有 `deleted_at` 列，而建表脚本在补列之前直接执行 `CREATE INDEX idx_apis_deleted ON apis(deleted_at)`，`CREATE TABLE IF NOT EXISTS` 又不会给已存在的表补列，导致初始化事务失败并触发 setup hook panic（`Failed to setup app: 初始化数据库失败: no such column: deleted_at`）；现将该索引移出建表批处理，在 `create_schema` 末尾先检测并 `ALTER TABLE` 补齐 `deleted_at` 列再幂等建索引，`init` 中重复的补列分支收敛到 `create_schema`，并新增回归测试 `upgrade_v3_database_without_deleted_at_column`。

### 变更

- 更新签名密钥轮换为带口令的 `.keys/updater-v2.key`，`src-tauri/tauri.conf.json` 的 `plugins.updater.pubkey` 同步替换为新公钥，旧的无口令联调密钥 `updater.key` 停止使用；签名私钥与口令仅保存在本机 `.keys`（已 gitignore）与 GitHub Secrets，不入库。
- 签名工具链落地仓库内：移植 `qqhu-codesign` 与 `qqhu-secret` 为 `src-tauri/crates` 下的工作区成员（`qqhu-codesign` 提供 `ca` / `cert` / `sign` / `verify` 子命令与纯 Rust Authenticode / RFC 3161 实现），仓库内附带自签根证书 `assets/QingqiuhuCodeSignRootCA.cer` 随 Release 分发，域内机器经 GPO 部署该根证书后签名即显示为受信任发布者；`scripts/sign-release.ps1` 按「构建 `--no-bundle` → 写 NSIS bundle 标记 → 签载荷 → 打包 `--no-binary-patching` → 签安装包 → 重算更新 `.sig`」顺序执行，并为备用 TSA Sectigo 的 SHA-384 摘要 token 补齐校验支持、为时间戳请求启用 `system-proxy`，避免 DigiCert 不可达时回退失败。
- `pnpm version:sync` 新增 `--check` 模式（仅校验 `package.json`、`Cargo.toml`、`tauri.conf.json`、`Cargo.lock` 四处版本一致，不写文件），CI 前端任务在构建前调用它以在合并前拦截版本漂移；同步更新 README「发布与在线更新」章节并新增 `docs/cicd-release.md` 说明流水线、Secrets、发版 SOP 与回滚。
- 修复 macOS 打包阶段 ad-hoc 代码签名失败：Tauri 会把同一包内的 `[[bin]]` 一并复制进 `.app/Contents/MacOS` 并按 `Cargo.toml` 声明顺序逐个签名，原先主程序排在 `apistudio-mcp` 之前，导致签主程序时因尚未签名的 sidecar 报 `code object is not signed at all / In subcomponent: apistudio-mcp`，现把 `apistudio-mcp` 的 `[[bin]]` 移到主程序之前并加注释说明顺序约束，同时在 release 的 macOS 步骤加入运行器架构校验（`darwin-aarch64` 必须 `arm64`、`darwin-x86_64` 必须 `x86_64`）并在 Cargo.toml 补充说明。
- 提升 macOS 发布构建稳定性：DMG 打包脚本在 GitHub 托管运行器上偶发 `hdiutil: couldn't eject ... Resource busy`，release 的 macOS 步骤改为最多 3 次重试并在重试前强制卸载 `bundle/dmg` 下残留的挂载卷（已编译产物直接复用，重试只需重新打包）。
- 接口状态扩展为四种：新增「需修改」（`modify`，英文 Needs changes），工作台状态下拉、设计模式状态下拉与搜索状态筛选统一为 开发中 / 已完成 / 需修改 / 已废弃，状态圆点依次为主题蓝、绿色、黄色与红色；旧数据默认值仍为开发中，无需迁移。
- 修复接口工作台状态下拉菜单显示异常：`RequestTab.vue` 的 `.mode-bar` 此前设置 `overflow: hidden` 把绝对定位的 `.status-menu` 裁剪在 44px 高度的模式栏内，导致点击后只露出半截；现移除该裁剪，四项状态菜单可完整弹出并可正常点击。
- 「+」新建面板移除 GraphQL 的 Beta 标记；同步删除无用的 `side.beta` 词条与 `.new-tag` 样式。
- 修复目录行「…」按钮带原生边框的问题：`.row-more` 样式此前写在 `App.vue` 的 `scoped` 样式块里，只能作用于 App 自身模板，`FolderNode.vue` 目录节点里的同名按钮拿不到样式而退回浏览器默认按钮外观；现将 `.row-more` 移到全局 `src/styles.css` 供两处共用，按钮在目录行与接口行均为无边框透明底、悬停浅灰底、聚焦显示主题色环。
- 接口树目录行与接口行的行内操作收拢为「…」按钮：`FolderNode.vue` 目录行移除「接口 / 目录 / 改 / 删」四个小按钮，改为悬停行尾显示 `…` 图标按钮（`node.moreActions`），`FolderNode.vue` 目录内接口行与 `App.vue` 示例接口、项目根接口行同样在行尾悬停显示 `…`，点击后以按钮位置为锚点弹出对应右键菜单（目录菜单或接口菜单），与右键功能完全一致；两个菜单组件无需改动，原有右键入口保留。
- 接口树接口行移除行尾「删」按钮：目录内接口（`FolderNode.vue`）、置顶示例接口与项目根接口（`App.vue`）不再在行尾显示删除按钮，删除统一改由右键菜单的「删除」入口执行（二次确认后进入回收站）；目录行的「删」按钮保持不变。
- 表格列竖线与测试结果行末状态：全局 `.tbl` 增加列间竖线（`.tbl th + th, .tbl td + td { border-left: 1px solid var(--border) }`，首列不加线），响应头、Cookie、实际请求、历史记录、Mock 日志、回收站等所有表格统一生效；响应区「测试结果」卡片改为名称居左、结果说明（通过或失败原因）右对齐置于行末，失败时的期望 / 实际值仍显示在名称下方。
- KV 编辑器去掉与表头重复的行内占位符：`KvEditor.vue` 中参数名、参数值、描述三个输入框不再设置 `placeholder`（表头已标明列名，避免空行里重复出现「Header 名称 / Header 值 / 说明」），改为 `aria-label` 保留无障碍名称；影响调试模式与设计模式下 Header、Query、Cookie、form-data、urlencoded 以及 Mock 响应头等所有复用位置。
- 修复「认证」页签文本框左对齐问题：`AuthEditor.vue` 中 Bearer Token、Basic 用户名 / 密码、API Key 名称 / 值、OAuth2 Access Token 等文本框此前只有全局 `.input { width: 100% }`，在 flex 行内被撑满导致与固定 120px 标签重叠错位；现统一加 `.auth-input`（`flex: 0 0 280px; width: 280px`），并为行内标签设置 `flex: none`，所有认证方式的输入框与下拉框左边缘对齐到同一位置、宽度一致为 280px。
- KV 编辑器（Header / Query / Cookie / form-data / urlencoded、Mock 响应头等所有复用 `KvEditor` 的表格）交互调整：移除底部「+ 添加一行」按钮，改为在表头「描述」列右侧放置 + 号图标按钮，点击后追加空行并自动聚焦新行的第一个输入框；行内文本框由透明边框改为默认淡蓝色边框（新增主题变量 `--input-border-soft` / `--input-border-soft-hover`，浅色 `#b9d2f6` / `#93b7ee`，深色为半透明蓝色），悬停加深、聚焦转为主题蓝并带聚焦环，输入框使用 `--input-bg` 底色，不再出现整片空白无边界的情况。
- 接口树头部的新建按钮合并为单个「+ 新建 ▾」下拉菜单：点击展开「新建接口 / 新建目录」两项，点击菜单外任意位置或选中后自动收起，无项目时按钮禁用；原「+ 接口」「+ 目录」两个按钮与对应词条保留（`side.btnApi` / `side.btnFolder` 仍供其它入口使用），新增 `side.newBtn`、`side.newMenuTitle` 中英文词条。
- 移除主区域顶部的标签栏（含右上角「+ 新建请求」按钮）：请求编辑区直接铺满主区域，打开请求仍可通过侧栏点击接口或欢迎页「新建请求」完成，`store` 中按接口复用的标签状态保留，点击侧栏同一接口仍会回到原请求并保留未保存编辑。
- 顶栏左侧移除「青丘湖 ApiStudio」品牌标题区域（Logo 与名称文字）与版本号胶囊，版本号并入窗口标题栏，启动时由 Rust 侧将窗口标题设为「青丘湖 ApiStudio vX.Y.Z」（版本取 `Cargo.toml`，由 `version:sync` 同步），页面 `document.title` 同步为同一字符串；关于页、托盘提示中的软件名称保持不变。
- 左侧主导航栏与接口树侧栏改为全高布局：两栏从窗口最顶部开始延伸到底部，顶栏（项目 / 环境 / 导入导出 / 主题 / 语言）只位于主区域上方，不再横跨全宽，接口树底部统计栏与主区底部状态栏仍保持同高对齐。
- 主区域底部新增状态栏（高 36px，与左侧接口树底部统计栏同高）：左侧显示当前视图名称与当前项目名，右侧放置「设置（齿轮图标）/ 关于 / 许可」三个入口并高亮当前项；「设置」「关于」「许可」从左侧主导航栏移入状态栏，主导航栏保留接口调试、文档、协作、自动化测试、流程测试、Mock 服务、历史记录、环境变量 8 项。
- 软件显示名称统一由「青丘湖 API Studio」改为「青丘湖 ApiStudio」（英文界面为「Qingqiuhu ApiStudio」）：顶栏品牌名、窗口标题、托盘提示、关于页、系统提示词、MCP 工具说明、文档生成页脚与中英文 README 同步更新；可执行文件名、`productName`、identifier、数据库文件名与分享包 `format` 标识保持不变。
- 左侧导航新增「文档」「协作」两项，共 11 项，rail 间距与项高微调以适配最小窗口高度；开发期 Mock 后端补齐文档、协作与变更记录命令。
- 数据目录改为优先落在软件（可执行文件）同目录：SQLite 主库、`update.json`、`window.json` 同目录存放，便携文件夹整体拷走即可带走全部数据；程序目录不可写时自动回退到用户数据目录，并在首次以软件目录模式启动时把旧用户数据目录中的数据库与偏好文件复制过来（原目录保留不删）；关于页新增「模式」行与迁移提示，`about_info` 返回 `data_mode`、`data_migrated`、`data_migrated_from`；GUI 与 MCP 进程统一走 `runtime::default_db_path()`。
- 持久化可靠性优化：删除项目 / 目录、删除接口 / 环境 / 测试用例、写入历史并裁剪、环境变量保存与合并、旧版数据迁移与建库初始化等跨语句写操作统一包进 `BEGIN IMMEDIATE` 事务，任一步失败整体回滚；锁竞争按 25ms 起步指数退避重试最多 6 次，`busy_timeout` 由 5 秒提升到 15 秒，避免 GUI 与 MCP 跨进程并发时升级写锁死锁或直接报错。
- 重写中英文 README：首段把内置 AI Agent 与 MCP 服务作为核心卖点前置（Agent 基于同一套 20 个工具在对话中完成建改接口、发请求、跑测试与流程、生成代码），并把「特性」分组顺序调整为 AI Agent 与自动化首发；删去全部第三方商业软件名称的对比与兼容表述，改用「传统 Electron 壳客户端」「主流 API 调试工具」等中性说法；新增「界面预览」表格嵌入 `docs/screenshots/` 下六张 1600×1000 实际界面截图（AI Agent、接口调试与响应、自动化测试、接口文档、Mock 服务、协作与变更记录），同时补齐徽标、目录、快速开始（下载安装、源码运行、启用 AI Agent、首次启动与内置示例）与贡献反馈小节，修正项目结构中的视图清单与数据表版本等过时描述，并将发布与在线更新、数据存储、MCP 服务整理为独立章节，`README.en.md` 同步重写以保持中英文结构一致；接口树改版后按新界面重拍全部六张截图，并同步补充接口树、快速了解文档与示例接口的说明。
- 默认窗口尺寸由 1600×1000 调小为 1440×900（`src-tauri/tauri.conf.json` 的 `app.windows[0].width` / `height`），最小尺寸保持 1360×760、启动仍居中，窗口关闭行为偏好 `window.json` 不保存尺寸，因此新默认尺寸直接生效。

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

- 按主流 API 调试工具的工作流全面重写：多项目、无限级目录、多标签请求编辑、集合树与全局确认 / 输入弹窗。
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
