# 青丘湖 ApiStudio 代码 Review 报告

- **审查日期**：2026-12-31（对应版本 0.6.2）
- **审查范围**：`src-tauri/src` 全部 24 个 Rust 模块（约 1.5 万行）、`src` 下前端核心（store、api、utils、markdown、ResponsePane、DocsView、AiPanel、PerfPanel 等）、构建配置（Cargo.toml / package.json / vite.config.ts）与 scripts 脚本，合计约 3.1 万行源码。
- **审查方式**：全量通读 + 危险模式检索（SQL 字符串拼接、HTML 注入、互斥锁跨 await、端口截断等），所有结论均给出文件与行号证据，不做臆测。

## 总体结论

项目整体工程质量明显高于同类自研工具的平均水准：SQL 全部参数化检索未发现任何拼接注入点、写事务统一走 IMMEDIATE + 指数退避重试、HTML 预览全部进 `sandbox=""` 的 iframe、两套 Markdown 渲染器都先转义再套受控标签且有 XSS 回归测试、更新器复用官方插件做验签、分享包带校验和且有防篡改测试、MCP 仅走 stdio 不监听端口、Mock 服务只绑 127.0.0.1。以下问题按严重程度分级，没有发现会导致数据损坏的高危 bug，但有 2 个中危逻辑 bug、1 个脚本沙箱无超时的可用性隐患，以及若干可以明显优化的性能点。

---

## 一、Bug（按严重程度排序）

### B1【中】Agent/MCP 的 mock_start 端口参数先截断后过滤，越界端口被静默取模

- **位置**：`src-tauri/src/tools.rs:651`
- **证据**：`arg_i64(args, "port").map(|p| p as u16).filter(|p| *p >= 1024)` —— 过滤发生在 `as u16` 截断之后。模型或 MCP 客户端传入 `70000` 会截断为 `4464`（通过过滤并启动在该端口），传入 `-1` 会截断为 `65535`（同样通过过滤），端口行为与调用者意图完全不符且无任何报错。
- **修复建议**：先在 i64 域上校验 `1024..=65535` 再转 u16，越界直接返回错误，例如 `match arg_i64(args,"port") { Some(p) if (1024..=65535).contains(&p) => p as u16, Some(_) => return Err("端口需在 1024–65535 之间"), None => 默认端口 }`。

### B2【中】脚本沙箱没有执行时限，死循环脚本会永久挂死请求线程

- **位置**：`src-tauri/src/script.rs:328-333`（`eval_js` 直接 `context.eval`，未设置 interrupt handler）；HTTP 超时在 `src-tauri/src/http.rs:329` 只覆盖网络阶段，不覆盖脚本执行。
- **证据**：Boa 引擎默认没有中断机制，用户脚本里一句 `while(true){}` 会让 `run_script` 永不返回；该函数在 `send_request` / 测试集 / 流程 / Agent 工具调用里全部是同步调用，受影响的不只是一个请求，而是整个调用链路上的 Tauri 命令线程与数据库锁持有者（`persist_outcome` 在其后面永远走不到）。
- **修复建议**：为 `Context` 挂载 `interrupt_handler`（Boa 0.22 已支持），按墙钟时间设一个脚本级预算（例如 5 秒），超时返回 `ScriptOutcome { error: Some("脚本执行超时") }`，同时给单次脚本可分配的指令数设上限。

### B3【低】update_api 的 auth / assertions 参数解析失败时静默吞掉，模型以为改成功了

- **位置**：`src-tauri/src/tools.rs:397-406`（`apply_spec_patch` 中 `if let Ok(auth) = serde_json::from_value ...`、`if let Ok(list) = ...`）
- **证据**：LLM 传来的 `auth` 或 `assertions` 结构不合法时既不报错也不写入，工具返回成功，模型下一次会基于「已修改」的错误前提继续对话。
- **修复建议**：解析失败时把字段名与 serde 错误信息并入返回值（如 `json!({"api": saved, "warnings": ["auth 字段解析失败已忽略: ..."]})`），让模型有机会自我纠正。

### B4【低】Basic 认证在用户名与密码均为空时仍然发送 Authorization 头

- **位置**：`src-tauri/src/http.rs:264-269`（对比 bearer 分支 258-263 行有空值判断）
- **证据**：`auth_type = "basic"` 且两个字段全空时会发送 `Authorization: Basic Og==`（即 `":"` 的 base64），与 bearer「空 token 不发送」的行为不一致，部分网关会因此拒绝请求。
- **修复建议**：与 bearer 对齐，`user` 与 `pass` 均为空时跳过该头。

### B5【低】前端确认框并发叠加时前一个 Promise 永不 resolve

- **位置**：`src/stores/app.ts:270-287`（`askConfirm` / `askText` 直接整体覆盖 `dialog.value`）
- **证据**：第一个确认框尚未点击时若第二个 `askConfirm` 被触发，第一个的 `resolver` 被覆盖丢弃，其 Promise 永远挂起，调用方后续逻辑（如删除流程的下半段）静默失联。当前 UI 串行触发所以难以复现，但属于埋雷。
- **修复建议**：覆盖 `dialog.value` 之前先以 `null` 回调旧 resolver，或干脆队列化。

### B6【低】压测面板共享 `JSON_TOKEN_RE` 全局正则的多行并发复用存在隐患（当前代码正确，但脆弱）

- **位置**：`src/utils.ts:45-53`（带 `g` 标志的模块级正则，依赖手动 `lastIndex = 0`）
- **证据**：当前每次调用前重置了 `lastIndex`，行为正确；但该正则是模块级共享状态，一旦未来有人在迭代中途重入（例如异步分批渲染同一行）就会出现跳 token 的诡异高亮。建议改为在函数内创建正则或用 `String.prototype.matchAll`。

---

## 二、安全

整体评价：这套代码的安全意识在同类工具里属于第一梯队，以下是逐项核实过的问题与已确认做得好的部分。

### S1【中·需知悉】Agent 与 MCP 的 send_request 工具链可读任意本地文件并外发

- **位置**：`src-tauri/src/http.rs:400-410`（`form_data` 值以 `@` 开头即读取任意路径文件上传）+ `src-tauri/src/tools.rs:496-563`（Agent/MCP 的 `send_request` 可指定任意 URL 与 body）
- **风险链**：接入的 LLM 或外部 MCP 客户端若被提示注入（例如导入的 OpenAPI 描述、接口文档里埋入指令），可以构造一次 `send_request`，用 `{"key":"f","value":"@C:/Users/.../secret.txt"}` 把本地文件内容 POST 到任意外网地址。这是 Agent 化工具的固有风险面，不是实现 bug。
- **缓解建议**：至少做一层软约束——在 Agent/MCP 通道调用 `send_request` 时对 `form_data` 的 `@` 路径做白名单（仅允许数据目录与最近一次用户显式选择的文件），或在工具返回里把「读取了哪个本地文件」显式暴露给用户 UI 审计。

### S2【低】模型 API Key 以明文存于 SQLite 并原样下发给前端

- **位置**：设置整体落 `meta` 表（`src-tauri/src/db.rs:688-703`），`get_settings` 原样返回含 `agent.api_key` 的完整结构。
- **评价**：对本地单机调试工具这是行业通行做法（Postman/Insomnia 早期亦如此），且数据目录在便携模式下跟随软件目录；但值得在 README 的数据存储章节明示「API Key 明文存储于本地数据库」，并评估后续接入系统钥匙串（Windows DPAPI / macOS Keychain）的必要性。仓库里已有 `crates/qqhu-secret`，说明团队有此意识，建议闭环。

### S3【低】Mock 服务对本机任意来源开放且无 CORS 限制

- **位置**：`src-tauri/src/mock.rs:163`（fallback 接受所有来源，未配置 CORS 层，监听 127.0.0.1）
- **评价**：只绑 127.0.0.1 是对的；但用户浏览器里任意网页都可以向 `http://127.0.0.1:3658` 发请求（简单请求不受 CORS 预检限制），最坏后果是污染 Mock 命中日志与触发延迟规则，风险很低。若要收紧，可在响应里默认加 `Access-Control-Allow-Origin` 显式拒绝跨源读响应即可，属于锦上添花。

### S4【低】Agent「本地服务免 Key」判断用子串匹配

- **位置**：`src-tauri/src/agent.rs:208、363`（`base.contains("localhost") || base.contains("127.0.0.1")`）
- **证据**：`https://evil.com/?host=127.0.0.1` 会被误判为本地服务从而跳过「必须填 API Key」的校验；由于空 Key 时请求照发，实际后果只是错误提示时机不同，影响极小。
- **修复建议**：用 `Url::parse` 后判断 `host_str()` 是否为 `localhost` / 回环地址，而不是对整个字符串做子串匹配。

### 已核实做得好的部分（硬证据）

- **SQL 注入**：全库检索 `format!` 与 SQL 关键字共现，零命中；所有 SQL 均为 `params![]` 绑定（`db.rs` 全文核实），动态部分只有列名常量 `API_COLS`。
- **XSS**：两套渲染器均先 `escapeHtml` 再套受控标签（`src/utils/markdown.ts:18-54`、`src/views/DocsView.vue:31-60` 且 `renderer.html` 被覆写为转义、链接协议白名单 `https?/mailto/#/`）；`docs.rs` 有 `escape_html` 与专门的 XSS 断言测试（`docs.rs:1126-1128`）；AI 面板对模型输出用纯文本 `pre-wrap` 渲染不进 HTML（`AiPanel.vue:665、760`）；HTML 响应预览与文档预览均为 `sandbox=""` 的 iframe（`ResponsePane.vue:236-241`、`DocsView.vue:180`）。
- **HTTP 头注入**：请求头经 `HeaderName::from_bytes` + `HeaderValue::from_str` 双重校验（`http.rs:438-442`），换行注入直接报错。
- **路径穿越**：下载文件名先取 basename 再替换 `/\?:*|<>` 与控制字符、掐首尾点、限长 120（`http.rs:646-658`）且有 `../evil` 用例测试（`http.rs:903-905`）；导出文件名经 `docs::safe_file_stem`。
- **更新链路**：复用 `tauri-plugin-updater` 官方验签，下载后停在 Ready 等用户确认（`updater.rs` 状态机），端点覆盖仅限环境变量用于内网灰度。
- **分享包完整性**：FNV1a 校验和 + 篡改拒绝合并（`collab.rs:388-408`）且有 `tampered_share_is_rejected` 测试。
- **IPC 面收敛**：`open_app_folder` 只放行 `data`/`exports` 白名单（`commands.rs:604-622`），注释里明确解释了为何不走前端 opener 的 ACL 放开。

---

## 三、性能

### P1【中】一键压测整条链路走前端 IPC + 每请求重复解析，是架构性瓶颈

- **位置**：`src/components/PerfPanel.vue:168、178`（worker 循环内逐条 `await api.sendRequest`）+ `src-tauri/src/commands.rs:273-320`
- **证据**：并发 200、总量 10000 的压测，每一个请求都要经历：前端 IPC 往返 → Rust 侧重新加锁查库解析 `effective_spec`（项目/目录链逐级查库，`inherit.rs:55-81` 每层一次 `get_folder`）→ `resolve_env` 查库 → 执行 → 历史裁剪事务判断。压测目标机的真实吞吐被 IPC 序列化与每请求 DB 解析摊薄，且 `settings`/`spec`/`env` 在整个压测期间根本不变，属于纯重复劳动。
- **优化建议**：在 Rust 侧增加专用 `perf_run` 命令：进入时解析一次 effective spec 与 env，之后用 tokio 信号量控制并发直接打请求，按批次回报进度事件。预计同样并发下 QPS 可提升一个量级，且前端进度刷新改走事件流。

### P2【中】Mock 服务每个请求都查库取全部规则，且在 async handler 里持 std Mutex

- **位置**：`src-tauri/src/mock.rs:68-74`（`ctx.db.lock()` + `db::list_mock_rules(&c, 0)` 全量查询）与 `mock.rs:199`（`status()` 同样全量）
- **证据**：规则集只在用户编辑时变化，却在每个 Mock 请求上重复执行 `SELECT * FROM mock_rules`；std::sync::Mutex 在 tokio worker 线程上短暂阻塞虽不致命，但压测 Mock 时所有请求串行化在同一把锁上。
- **优化建议**：规则表用 `ArcSwap<Vec<MockRule>>` 或 `RwLock` 缓存，`save_mock_rule` / `delete_mock_rule` 时刷新缓存；命中判断与日志追加均不再触碰 SQLite。

### P3【低】search_apis / list_tree 全表捞出后应用层过滤

- **位置**：`src-tauri/src/tools.rs:598-618`（search 把所有项目的所有接口 `list_apis` 后在内存里 `contains` 过滤）
- **证据**：这正是「过滤应下推到 SQL」的典型场景；本地 SQLite 单机量级下不致命，但接口数上千后每次 Agent 搜索都是全量 JSON 反序列化（spec 列是大 JSON），耗时线性膨胀。
- **优化建议**：把过滤下推为 `WHERE project_id = ? AND (name LIKE ? OR spec LIKE ?)`，或对 name/url 建独立列 + 索引。

### P4【低】form_data 与 binary 上传整文件读入内存

- **位置**：`src-tauri/src/http.rs:402`（`tokio::fs::read` 整读）与 `http.rs:427`
- **证据**：上传 1GB 文件会先占用 1GB 堆内存再构造 multipart；reqwest 的 `Part` 支持从流构造（`Part::stream`），下载侧已经做了流式落盘，上传侧应对称处理。
- **优化建议**：`Part::stream(Body::wrap_stream(tokio::fs::File...))` 并显式设置 `mime` 与长度，预览字节仍按现有 16KB 截断逻辑采样。

### P5【低】测试集与流程串行执行

- **位置**：`src-tauri/src/runner.rs:148-160`（测试集逐用例 await）与 `runner.rs:192`（流程步骤串行——流程串行是语义正确的，测试集则纯属慢）
- **优化建议**：测试集按 `buffer_unordered(4~8)` 并发跑用例（各自 `persist_outcome` 已是独立事务，并发安全由 `write_tx` 重试兜底），报告字段补一个并发度说明即可。

### P6【低】变量替换每次调用重建 HashMap

- **位置**：`src-tauri/src/variables.rs:65-87`（`substitute` 每次从 `&[KeyValue]` 重建 map）
- **证据**：一次请求要对 URL、每个 query、每个 header、cookie、body、断言各调一次 `substitute`，变量表通常几十条，单次开销微小但乘以万级压测请求数就可见。配合 P1 的 Rust 侧压测改造，把 `HashMap` 在 `execute_impl` 入口构建一次传入即可。

---

## 四、代码质量与可维护性

### Q1 convert.rs 的代码生成器存在大段结构重复

- **位置**：`src-tauri/src/convert.rs:170-604`（16 个语言的 `code_*` 函数全是「拼 header 循环 + body 分支 + 尾巴」的手工字符串拼接）
- **建议**：抽象出 `render(headers: &[String], body: Option<String>, footer: &str)` 一类的小骨架，把每种语言收敛成纯数据模板；当前 16 个函数里已有两处近似复制的 Java/Kotlin/C# 变体，后续加语言只会更难对齐。

### Q2 formatBytes 等工具函数前后端双份实现

- **位置**：`src/utils.ts:22-26` 与 `src/updater.ts:40-48`（两份字节格式化，行为略不同：前者无 GB 档且不处理 NaN）
- **建议**：统一到 `utils.ts` 一份并补齐非有限数处理，`updater.ts` 改为引用。

### Q3 断言数值比较用 `f64::EPSILON` 当绝对容差

- **位置**：`src-tauri/src/assert.rs:210-215`（`(x - y).abs() < f64::EPSILON`）
- **证据**：`f64::EPSILON` 是相对机器精度，对大数值（如 1e9 附近的两个相近数）等效于要求严格相等，对小数值（0.30000000000000004 vs 0.3）又足够；实际语义是「解析后严格相等或浮点抖动容忍」。既然两侧都来自 JSON 解析后的字面量，直接 `x == y` 语义更诚实，或者明确定义一个绝对容差常量并写进文档。
- **附带**：流程变量提取的 `extract_value("status")` 与断言的 `"status_code"` 同义不同名（`assert.rs:264` vs `assert.rs:125`），建议统一别名表。

### Q4 db.rs 单文件 2162 行，建议按域拆分

- **位置**：`src-tauri/src/db.rs`（settings/项目/目录/接口/回收站/环境/历史/测试/流程/Mock/changelog 全在一个文件）
- **建议**：拆成 `db/` 模块目录（`schema.rs`、`projects.rs`、`apis.rs`、`envs.rs`、`testing.rs`、`mock.rs`、`misc.rs`），迁移逻辑（`create_schema`/`migrate_legacy`）单独成文件，后续加 schema v7 时的回归面更清晰。

### Q5 前端缺自动化测试，与 Rust 侧的测试密度不匹配

- **位置**：`package.json` 无 test script；Rust 侧各模块 `#[cfg(test)]` 覆盖了继承合并、cURL 解析、断言、合并幂等等核心路径（这部分值得肯定）。
- **建议**：至少给 `utils/markdown.ts`（渲染安全性）、`utils.ts`（JSON 分词）、`stores/app.ts`（标签生命周期）补 Vitest 最小用例；`mockBackend.ts` 1443 行的开发态双后端也建议标注与 types.ts 的同步责任，避免字段漂移。

### Q6 杂项

- `src-tauri/src/http.rs:66-73` 的 `truncate_chars` 按字符计数再收集，2MB body 上调用两次（预览 + Agent 截断）属可接受的 O(n)，无需改。
- `src/stores/app.ts:344-349` `reloadAllTrees` 在启动时对全部项目各发 2 个 IPC，项目多时首屏变慢，可改为懒加载（非激活项目首次展开时再取）。
- README.md 第 6 行版本徽章仍写 0.5.0，与 package.json/Cargo.toml 的 0.6.2 不同步，`scripts/sync-version.mjs` 建议把 README 徽章一并纳入。

---

## 五、修复优先级建议

| 优先级 | 事项 | 工作量预估 |
|---|---|---|
| P0 | B1 端口截断 bug（一行修复 + 测试用例） | 极小 |
| P0 | B2 脚本沙箱超时（interrupt_handler + 测试） | 小 |
| P1 | P1 压测下沉 Rust 侧（影响产品卖点「一键压测」的可信度） | 中 |
| P1 | P2 Mock 规则缓存（配合压测 Mock 场景） | 小 |
| P2 | S1 Agent 通道的 `@文件` 约束、S4 本地判断改 host 解析 | 小 |
| P2 | B3/B4/B5、Q2、Q3、Q6 徽章同步 | 小 |
| P3 | Q1 代码生成器重构、Q4 db.rs 拆分、Q5 前端测试、P3/P4/P5 | 中 |

## 补充专项：内存泄漏核查（2026-12-31 追加）

结论：**未发现经典意义的内存泄漏**，事件监听、定时器、tokio 任务与缓存均有对应清理或硬上限，逐项证据如下：

- **前端事件监听**：全部组件的 `addEventListener` 均在 `onUnmounted` / `onBeforeUnmount` 成对移除（`App.vue:308-311`、`AiPanel.vue:191-195`、`ApiContextMenu.vue:78`、`FolderContextMenu.vue:131`、`RequestTabs.vue:103`、`RequestTab.vue:319-320`、`RecentDrawer.vue:33-34`、`SharedParamsDialog.vue:64-65`、`ProjectEditDialog.vue:67-68`、`CodeGenDialog.vue:125-126`）；三处拖拽分隔条的 pointermove/up/cancel 监听走「onUp 自清理」模式（`App.vue:151-165、469-483`、`AiPanel.vue:87-93`），松手即摘。
- **前端定时器与 Tauri 事件**：Mock 状态轮询 `setInterval(2500)` 在 `onUnmounted` 清除（`MockPanel.vue:69-73`、`MockView.vue:61-63`）；`agent:event` 监听在 `AiPanel.vue:194` unlisten；`update-status` 监听是模块级单例且 `initUpdater` 有 `started` 守卫只注册一次（`updater.ts:21-37`），随应用生命周期存在，不属泄漏。
- **压测 worker**：循环带 `!stopFlag && !disposed && seq === runSeq` 三重守卫（`PerfPanel.vue:163`），卸载与切标签都能可靠退出，采样数组是函数局部变量随 GC 回收。
- **Rust 侧**：Boa `Context` 每次 `run_script` 新建即弃；`reqwest` Client 仅引擎内两个常驻实例，`agent::model_client` 每次对话新建随请求结束释放（连接池随 Client drop）；Mock 命中日志 `VecDeque` 硬上限 200（`mock.rs:17、127`）；Mock 服务任务在停止/重启时经 oneshot graceful shutdown（`mock.rs:152-171`）；历史记录按设置条数裁剪（`db.rs:1337-1340`）。

三个「有意驻留」需要知悉（不是泄漏，但决定长时运行的内存下限）：

1. **更新安装包字节常驻内存**：`PendingUpdate.bytes` 下载完成后驻留直到用户安装或下一轮检查（最长 6 小时），这是模块文档明示的设计取舍（`updater.rs:1-9`「下载字节留在内存，应用重启后丢弃」），代价是数十 MB。
2. **每个打开的标签页最多驻留 2 MB 响应体**（`MAX_BODY_BYTES` 截断上限），关标签即释放，20 个标签的理论上限约 40 MB。
3. **AI 面板 `turns` / `liveEvents` 随会话无上限增长**（`AiPanel.vue:42、206-209`），超长会话下前端内存线性上升；如需收紧可在面板加轮数上限或虚拟滚动，属可选优化。

## 六、值得保持的亮点（防止下次重构丢掉）

1. `db.rs:59-77` 的 `write_tx`：IMMEDIATE 事务 + 指数退避重试，注释里写明了为什么 busy_timeout 保护不了锁升级死锁，这是多进程（GUI + MCP）共用一个库的正确姿势。
2. `runtime.rs` 的便携优先数据目录 + 只复制不覆盖的迁移策略，且三个迁移分支都有单测。
3. `ResponsePane.vue:28` 用 WeakMap 按响应对象缓存美化结果、超大响应回退单 pre 节点，前端性能意识在线。
4. 下载文件名清洗、分享包防篡改、XSS 转义这些「不显眼但容易被砍」的防御代码都配了对应测试，请保持。
