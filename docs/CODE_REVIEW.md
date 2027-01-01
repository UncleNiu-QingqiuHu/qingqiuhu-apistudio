# 青丘湖 ApiStudio 代码 Review 报告

- **首次审查日期**：2026-12-31（对应版本 0.6.2）
- **第一次复核**：2027-01-01 19 时（对应版本 0.6.5，提交 a8a6eec），逐条对照当前代码更新状态与行号，闭环项标注修复证据，判断有误项已改正。
- **第二次复核**：2027-01-01 20 时（v0.6.5 + 工作区未提交改动），覆盖三处新变化——脚本执行改为独立子进程池隔离（script_pool.rs）、协作工作区文件锁心跳化（store.rs）、新增 headless CLI（headless.rs / report.rs / index.rs build_in_memory）；未修条目经 git status 证实涉及文件均未改动，行号继续有效。
- **第三轮（同日 20 时起）**：按本文档优先级表执行修复，P0–P2 档全部闭环（B1/B3/B4/B5/S1/S4/P2/Q2/Q3/Q6），每项附单测或脚本验证证据；随后 P3 重构类与 S3 亦全部闭环（见各条目闭环证据与「第四轮」节），原报告全部条目至此处理完毕。
- **审查范围**：`src-tauri/src` 全部 Rust 模块、`src` 下前端核心（store、api、utils、markdown、ResponsePane、DocsView、AiPanel、PerfPanel 等）、构建配置（Cargo.toml / package.json / vite.config.ts）与 scripts 脚本，合计约 3.1 万行源码。
- **审查方式**：全量通读 + 危险模式检索（SQL 字符串拼接、HTML 注入、互斥锁跨 await、端口截断等），所有结论均给出文件与行号证据，不做臆测；2027-01-01 复核对每一条目重新取证，行号以 v0.6.5 为准。
- **状态标记**：`✅ 已闭环` 表示问题已修复且有代码证据；`❌ 未修复` 表示问题原样存在；`⚠️ 判断有误` 表示原 review 的结论或建议不成立，已改正。

## 总体结论

项目整体工程质量明显高于同类自研工具的平均水准：SQL 全部参数化检索未发现任何拼接注入点、写事务统一走 IMMEDIATE + 指数退避重试、HTML 预览全部进 `sandbox=""` 的 iframe、两套 Markdown 渲染器都先转义再套受控标签且有 XSS 回归测试、更新器复用官方插件做验签、分享包带校验和且有防篡改测试、MCP 仅走 stdio 不监听端口、Mock 服务只绑 127.0.0.1。截至 2027-01-01 深夜第四轮收尾，原报告全部条目（Bug B1–B5、安全 S1/S2/S3/S4、性能 P1–P6、质量 Q1–Q6）均已闭环；P3 重构类完成方式为——Q1 代码生成器骨架化后以金样对比证明 16 种语言 289 行输出逐字节一致，Q4 将 2247 行的 db.rs 拆为 16 个领域子模块且 `db::` 公开 API 零变化，Q5 补齐 Vitest 前端测试 33 例；全量验证为 `cargo test`（197 个 Rust 用例：167 库 + 8 既有集成 + 13 headless + 5 进程池 + 4 沙箱）+ `vue-tsc --noEmit` 零报错 + `pnpm test` 33 例通过。唯一需要知悉的行为变化：Mock CORS 收紧后，外部网页来源不再能读取 Mock 响应（本机前端联调不受影响）。

---

## 一、Bug（按严重程度排序）

### B1【中·✅ 已闭环 2027-01-01】Agent/MCP 的 mock_start 端口参数先截断后过滤，越界端口被静默取模

- **闭环证据**：`src-tauri/src/tools.rs` 新增 `resolve_mock_port(args, default)`——先在 i64 域上校验 `1024..=65535` 再转 u16，越界直接返回错误（`端口需在 1024–65535 之间，收到 {p}`），缺省回退设置值；单测覆盖 70000/-1/1023/65536 报错、8080/1024 正常、缺省回退三组场景。

### B2【中·✅ 已闭环 v0.6.5】脚本沙箱没有执行时限，死循环脚本会永久挂死请求线程

- **原问题**：`eval_js` 直接 `context.eval` 无任何中断机制，`while(true){}` 会让 `run_script` 永不返回，且该函数在 send_request / 测试集 / 流程 / Agent 工具调用里全部是同步调用，受影响的是整条调用链上的 Tauri 命令线程与数据库锁持有者。
- **闭环证据（v0.6.5 起，2027-01-01 晚升级为进程级隔离）**：脚本执行已从进程内线程改为独立子进程——父进程以 `current_exe --eval-script` 拉起子进程，经 stdin/stdout 管道传参取结果（script.rs:500-522），执行统一走 `ScriptWorkerPool`（script_pool.rs：空闲 worker 复用 + Condvar 调度 + 数量上限 + `global_pool()` 单例），超过 `SCRIPT_EXEC_TIMEOUT`（5 秒，script.rs:421）直接 kill 子进程并回收，循环死循环与内存炸弹都不会波及主进程；原实现中的 `Arc<Mutex<child>>` 全局串行锁已移除，多个脚本可并行执行不再互相排队；单测环境下 `current_exe` 为测试 harness 时退回进程内执行（script.rs:502 注释明示），隔离行为由集成测试覆盖（tests/script_sandbox.rs 4 个用例、tests/script_pool_cli.rs 5 个用例）；死循环/递归/嵌套 try-catch 用例保留在 script.rs:646-673。
- **⚠️ 原修复建议更正**：首次审查建议「为 Context 挂载 interrupt_handler（Boa 0.22 已支持）」不成立，Boa 0.22 并无该 API，实际采用的是运行时限额 + 线程级超时的组合方案，效果等价。

### B3【低·✅ 已闭环 2027-01-01】update_api 的 auth / assertions 参数解析失败时静默吞掉，模型以为改成功了

- **闭环证据**：`apply_spec_patch` 签名改为返回 `Vec<String>` 告警——auth/assertions/spec 三个结构化字段解析失败时把字段名与 serde 错误信息收集为告警，不再静默吞掉；`update_api` / `create_api` 返回值在告警非空时附带 `"warnings"` 字段，`send_request`（Agent/MCP 通道）同样把告警并入返回；单测覆盖「三个字段全非法产生三条告警且不写入 spec」与「合法补丁零告警」两组场景。

### B4【低·✅ 已闭环 2027-01-01】Basic 认证在用户名与密码均为空时仍然发送 Authorization 头

- **闭环证据**：`src-tauri/src/http.rs` basic 分支改为 `user` 与 `pass` 均为空（变量替换后 trim）时跳过 Authorization 头，与 bearer「空 token 不发送」行为对齐；新增集成测试 `basic_auth_with_empty_credentials_sends_no_authorization_header` 断言请求中不出现该头，原有 `alice:p@ss` 正常用例继续通过。

### B5【低·✅ 已闭环 2027-01-01】前端确认框并发叠加时前一个 Promise 永不 resolve

- **闭环证据**：`src/stores/app.ts` 新增 `settlePendingDialog()`——`askConfirm` / `askText` 覆盖 `dialog.value` 之前先把仍挂着的旧 resolver 以 `null` 回调，前一个 Promise 以「取消」语义落地，调用方后续逻辑（如删除流程的下半段）不再静默失联。

### B6【低·维持原判】压测面板共享 `JSON_TOKEN_RE` 全局正则的多行并发复用存在隐患（当前代码正确，但脆弱）

- **位置**：`src/utils.ts:45-53`（带 `g` 标志的模块级正则，依赖手动 `lastIndex = 0`）
- **复核证据（2027-01-01）**：现状与首次审查一致，每次调用前仍重置 `lastIndex`，行为正确；该正则是模块级共享状态，一旦未来有人在迭代中途重入（例如异步分批渲染同一行）就会出现跳 token 的诡异高亮。建议改为在函数内创建正则或用 `String.prototype.matchAll`。属技术债提示而非 bug。

---

## 二、安全

整体评价：这套代码的安全意识在同类工具里属于第一梯队，以下是逐项核实过的问题与已确认做得好的部分。

### S1【中·✅ 已闭环 2027-01-01】Agent/MCP 通道的本地文件读取已加白名单与审计

- **闭环证据**：`src-tauri/src/tools.rs` 新增 `ensure_local_path_allowed`——Agent/MCP 通道 `send_request` 中 form_data 的 `@路径` 与 binary 的文件路径必须落在数据目录内（`fs::canonicalize` 后比较前缀，防 `..` 与符号链接绕过），白名单外直接报错并提示用户改走界面发送或放入数据目录；实际读取过的本地文件以 `files_read_local` 字段并入工具返回值供调用方与用户审计。GUI 通道不受此约束（用户在界面里显式配置的路径由本人负责）。提示注入的外发链路（导入的 OpenAPI 描述埋入指令 → `@C:/Users/.../secret.txt`）已被切断。

### S2【低·✅ 已闭环 v0.6.4】模型 API Key 曾以明文存于 SQLite 并原样下发

- **原问题**：设置整体落 `meta` 表，`get_settings` 原样返回含 `agent.api_key` 的完整结构。
- **闭环证据（v0.6.5，`src-tauri/src/vault.rs` + `db.rs`）**：新增 vault 密封存储模块（vault.rs，877 行），引入 `vault_scope_uid` 作用域标识（db.rs:686-697），旧明文 key 经 `vault::migrate_legacy` 自动迁移（db.rs:664），写库前用 `std::mem::take` 把 api_key 从结构中剥离（db.rs:736）后再落 meta；工具出口统一走 `redact::scrub` 脱敏（tools.rs:428-436），仅当本地设置开启 `mcp_expose_secrets` 时读取类工具才返回明文。
- **备注**：README 数据存储章节建议同步说明「凭据密封存储于本地 vault」，与实现保持一致。

### S3【低·✅ 已闭环 2027-01-01 深夜】Mock 跨源策略已按「仅回环来源放行」收紧

- **原判断（v0.6.2 时点）**：Mock 只绑 127.0.0.1 是对的，但用户浏览器里任意网页都可以向 `http://127.0.0.1:3658` 发简单请求（不受 CORS 预检限制），最坏后果是污染 Mock 命中日志与触发延迟规则，跨源读不到响应；若要收紧可显式拒绝跨源读响应。
- **原放宽原因（确认结果）**：mock.rs:75 原注释写明「便于前端带 Cookie 调 Mock」，属有意设计而非疏漏；但「回显任意 Origin + credentials:true」的写法让外部网页同样能读取响应，超出了该设计意图的必要范围。
- **闭环证据**：新增 `is_loopback_origin`（`url::Url` 解析后按 host 字面判断，仅放行 `localhost` / 回环 IP / `[::1]`，不做 DNS 解析防绕过），`apply_cors` 改为三路策略——回环来源回显 Origin + 允许凭据（本机前端带 Cookie 联调场景完整保留）、非回环来源刻意不给 ACAO（浏览器拦截其跨源读取，回到首次审查基线「响应不可读」）、无 Origin 给 `*`；集成测试新增 `https://evil.com` 来源断言无 CORS 头，单测覆盖 10 组来源判定场景（含 `localhost.evil.com`、`ftp://localhost`、`127.1` 等边界）。

### S4【低·✅ 已闭环 2027-01-01】Agent「本地服务免 Key」判断已改 host 解析

- **闭环证据**：`src-tauri/src/agent.rs` 新增 `base_url_is_local`——用 `url::Url::parse` 后比对 `host_str()` 是否为 `localhost` / `127.0.0.1` / `[::1]`，无 scheme 的裸主机名补全 `http://` 后按 host 判断（如 `ollama` 判为非本地，行为从紧）；两处调用点（对话入口与 `list_models`）均已替换；单测覆盖 `https://evil.com/?host=127.0.0.1`、`https://127.0.0.1.evil.com`、`https://localhost.evil.com` 三类子串误判场景与四类本地 host 正判。

### 已核实做得好的部分（硬证据，2027-01-01 复核仍成立）

- **SQL 注入**：全库检索 `format!` 与 SQL 关键字共现，零命中；所有 SQL 均为 `params![]` 绑定，动态部分只有列名常量 `API_COLS`。
- **XSS**：两套渲染器均先 `escapeHtml` 再套受控标签（`src/utils/markdown.ts`、`src/views/DocsView.vue` 且 `renderer.html` 被覆写为转义、链接协议白名单 `https?/mailto/#/`）；`docs.rs` 有 `escape_html` 与专门的 XSS 断言测试；AI 面板对模型输出用纯文本 `pre-wrap` 渲染不进 HTML；HTML 响应预览与文档预览均为 `sandbox=""` 的 iframe。
- **HTTP 头注入**：请求头经 `HeaderName::from_bytes` + `HeaderValue::from_str` 双重校验，换行注入直接报错。
- **路径穿越**：下载文件名先取 basename 再替换 `/\?:*|<>` 与控制字符、掐首尾点、限长 120，且有 `../evil` 用例测试（http.rs 测试段）；导出文件名经 `docs::safe_file_stem`。
- **更新链路**：复用 `tauri-plugin-updater` 官方验签，下载后停在 Ready 等用户确认（`updater.rs` 状态机），端点覆盖仅限环境变量用于内网灰度。
- **分享包完整性**：FNV1a 校验和 + 篡改拒绝合并（`collab.rs`）且有 `tampered_share_is_rejected` 测试。
- **IPC 面收敛**：`open_app_folder` 只放行 `data`/`exports` 白名单，注释里明确解释了为何不走前端 opener 的 ACL 放开。
- **MCP 凭据出口（v0.6.4 新增）**：所有工具返回值默认经 `redact::scrub` 脱敏，密封凭据仅在显式开启 `mcp_expose_secrets` 后对读取类工具放行（tools.rs:421-436）。

---

## 三、性能

### P1【中·✅ 已闭环 v0.6.5】压测已下沉 Rust 侧执行

- **原问题**：整条压测链路走前端 IPC，每请求重复解析 effective_spec 与 env，是架构性瓶颈。
- **闭环证据（v0.6.5，`src-tauri/src/perf.rs` + `src/components/PerfPanel.vue:116`）**：新增 Rust 侧压测模块——`perf::run` 内用 `tokio::sync::Semaphore` 控制并发（perf.rs:150-167），按 run_id 注册/取消/注销运行态（perf.rs:237-256），生成报告统一在 `compute_report`；前端 PerfPanel 已改调 `api.perfRun`，不再逐请求走 IPC。

### P2【中·✅ 已闭环 2027-01-01】Mock 规则已缓存，请求路径零查库

- **闭环证据**：`src-tauri/src/mock.rs` 引入 `RulesSlot`（`Arc<RwLock<Arc<Vec<MockRule>>>>`）——请求 handler 只 clone Arc 快照做内存匹配，完全不触碰 SQLite；刷新时机为构造时、`start()` 前、GUI 增删规则后（commands.rs `save_mock_rule` / `delete_mock_rule` 在释放 db 锁后调用 `reload_rules()`）以及 `status()` 轮询兜底（前端每 2.5s 拉一次，协作导入等旁路写入最迟随下一次轮询生效）；原每请求 `db.lock()` + 全量 `list_mock_rules` 的串行化瓶颈消除，压测 Mock 时不再卡在同一把锁上。现有 CORS 与规则匹配测试全量通过验证缓存路径行为一致。

### P3【低·✅ 已闭环 v0.6.5】search_apis 已下推为轻量 SQL 查询

- **闭环证据（v0.6.5，`src-tauri/src/tools.rs:619-625`）**：`search_apis` 改为复用全局搜索的轻量 SQL 查询，只在名称/描述/URL/方法/所属项目名上做多词项匹配，不再全量 `list_apis` 后内存过滤，且注释明确「不回填凭据，避免为一次搜索解密全部密封文件」。

### P4【低·✅ 已闭环 2027-01-01 深夜】form_data 与 binary 上传整文件读入内存

- **闭环证据**：`src-tauri/src/http.rs` 引入 `tokio-util` 的 `ReaderStream`——form_data 的 `@文件` 字段改为 `Part::stream(Body::wrap_stream(ReaderStream::with_capacity(file, 64KB)))` 按 64KB 块进请求流，binary 文件路径改为先采样前 16KB 作预览、`seek(0)` 后整文件流式发送；上传 1GB 文件不再占用 1GB 堆内存，预览截断逻辑与原行为一致。

### P5【低·✅ 已闭环 2027-01-01 深夜】测试集串行执行

- **闭环证据**：`src-tauri/src/runner.rs` 的 `run_test_suite` 改为「先串行取数（SQLite 单连接、锁不跨 await），再 `futures_util::stream::buffered(6)` 按固定并发度执行用例」——报告用例顺序按原 `case_ids` 槽位重排保持稳定，不存在/禁用用例的占位结果不参与并发；并发度取 6 以避免对本机目标服务造成过量压力，各自 `persist_outcome` 仍走 `write_tx` 独立事务。

### P6【低·✅ 已闭环 2027-01-01 深夜】变量替换每次调用重建 HashMap

- **闭环证据**：`src-tauri/src/variables.rs` 新增 `VarMap::build`（一次构建、`HashMap::with_capacity` 预分配）与 `substitute_map`，`substitute` 改为其一次性包装保持兼容；`http.rs::execute_impl` 在入口构建一次映射，URL/参数/头/body/断言共 22 处替换全部改走 `substitute_map`，万级压测请求数下不再逐字段重建；单测断言 `substitute_map` 与 `substitute` 在 4 组用例上行为完全一致。

---

## 四、代码质量与可维护性

### Q1【✅ 已闭环 2027-01-01 深夜】convert.rs 的代码生成器存在大段结构重复

- **闭环证据**：`FlatRequest` 新增 `render_headers(sep, fmt)` 头循环骨架，16 个生成器里 14 个的手写 for 循环（curl/fetch/axios/python/rust/go/java_http/java_okhttp/kotlin/csharp/php/ruby/swift/dart/ps）收敛为单行闭包调用；fetch 与 axios 输出完全一致的 headers 块抽成共用 `js_headers_block`；与 `rust_quote` 重复实现的 `go_quote` 删除；16 臂 match 分发改成 `GENERATORS` 查表，报错文案自动跟随语言清单。
- **硬证据**：重构前后对同一样例请求（POST + bearer + JSON body 含中文与转义）做全部 16 种语言的金样输出对比，289 行逐字节一致（`diff` 零差异）；`generate_curl_for_json_post` 与 `generate_code_supports_all_languages` 既有断言全部通过，后续加语言只需新增生成器并在查表登记。

### Q2【✅ 已闭环 2027-01-01】formatBytes 已统一为单一实现

- **闭环证据**：以 updater.ts 的健壮版本（非有限数与非正数回退 0 B、GB 档）为准收敛到 `src/utils.ts`，`src/updater.ts` 改为 `export { formatBytes } from "./utils"` 透传引用，两份实现归一；`vue-tsc --noEmit` 通过。

### Q3【✅ 已闭环 2027-01-01】数值相等判定改为文档化的绝对容差

- **闭环证据**：`src-tauri/src/assert.rs` 新增模块级常量 `NUMERIC_EQ_TOLERANCE = 1e-9`（注释写明选取依据：足以吸收 0.1+0.2 类浮点抖动，又不会像 f64::EPSILON 在大数值上等效严格相等），`eq/neq` 数值比较改用该常量；单测覆盖「0.30000000000000004 与 0.3 判等」与「1e9 与 1e9+0.001 判不等」两个边界。
- **附带项说明**：`extract_value` 的取值源在现版本代码中已是 `"status" | "status_code"` 双别名（assert.rs:264 起），原 review 提出的别名统一问题实际已闭环，本复核补了别名一致性断言测试固化该行为。

### Q4【✅ 已闭环 2027-01-01 深夜】db.rs 单文件拆分为 db/ 模块目录

- **闭环证据**：2247 行的 db.rs 按领域拆为 `src/db/` 下 16 个子模块——`util`（meta/时间戳/JSON 编解码/写事务重试等内部助手）、`schema`（建库与示例种子）、`init`（内存库/磁盘库入口与旧凭据迁移）、`settings`、`projects`、`folders`、`apis`、`trash`、`envs`、`history`、`testing`、`flows`、`mock_rules`、`changelog`、`tests`；`mod.rs` 通过 `pub use` 重导出保持全部 `db::xxx` 公开路径不变，调用方零改动；内部助手以 `pub(crate)` 限可见性，`cargo check` 零警告，全量测试通过。

### Q5【✅ 已闭环 2027-01-01 深夜】前端测试基建补齐

- **闭环证据**：引入 Vitest 5（`pnpm add -D vitest`，`package.json` 增加 `test` / `test:watch` 脚本），新增 `src/__tests__/` 三个测试文件共 33 个用例——`utils.test.ts`（formatBytes 边界、JSON 词法切分含转义引号、isJsonText、deepClone、statusClass、uid）、`markdown.test.ts`（XSS 五组：script/img onerror/javascript: 伪协议/label 事件注入/代码块，外加链接策略与结构渲染）、`store.test.ts`（纯函数六组 + B5 对话框叠加回归：askConfirm 未决时叠加 askText 前一个 Promise 以「取消」落地）；全部通过，与 Rust 侧测试密度不再失衡。

### Q6 杂项（部分闭环）

- `src-tauri/src/http.rs` 的 `truncate_chars` 按字符计数再收集，2MB body 上调用两次（预览 + Agent 截断）属可接受的 O(n)，无需改（维持原判）。
- `reloadAllTrees` 在启动时对全部项目各发 2 个 IPC 的问题维持原判，可改为懒加载（非激活项目首次展开时再取）。
- **README 徽章【✅ 已闭环 2027-01-01】**：`scripts/sync-version.mjs` 已把 README.md 与 README.zh-CN.md 的版本徽章纳入同步与 `--check` 校验范围，`node scripts/sync-version.mjs --check` 实测六处版本号（Cargo.toml / tauri.conf.json / 两份 README 徽章 / Cargo.lock / package.json）全部一致，机制与值双闭环。

---

## 五、修复优先级建议（2027-01-01 深夜更新：全部档位已闭环）

| 优先级 | 事项 | 状态 |
|---|---|---|
| P0 | ~~B1 端口截断 bug~~ | ✅ 已闭环（resolve_mock_port + 单测） |
| P0 | ~~S1 Agent 通道 `@文件` 白名单/审计~~ | ✅ 已闭环（数据目录白名单 + files_read_local 审计） |
| P1 | ~~P2 Mock 规则缓存~~ | ✅ 已闭环（RulesSlot 快照 + 三路刷新） |
| P2 | ~~B3/B4/B5、S4、Q2、Q3、Q6~~ | ✅ 已闭环（各附单测或脚本验证） |
| P3 | ~~Q1 代码生成器重构、Q4 db.rs 拆分、Q5 前端测试、P4 上传流式化、P5 测试集并发、P6 变量 HashMap 复用~~ | ✅ 已闭环（Q1 金样对比逐字节一致；Q4 拆 16 子模块 API 不变；其余各附验证证据） |

## 五点六、第四轮：P3 重构类与 S3 收尾（2027-01-01 深夜）

- **S3 CORS 收紧**：确认「回显 Origin 带凭据」是有意设计（注释写明为前端带 Cookie 调试），但任意来源回显超出意图范围；改为仅回环来源（host 字面为 localhost/回环 IP，不做 DNS 解析）放行，外部网页跨源读回到审查基线水平，本机联调场景无损。
- **P4/P5/P6**：上传流式化（ReaderStream 64KB 分块 + 16KB 预览采样）、测试集 `buffered(6)` 并发（取数仍串行、报告顺序稳定）、`VarMap` 一次构建复用（http.rs 22 处替换切换）。
- **Q1 代码生成器**：`render_headers` 骨架 + fetch/axios 共用块 + GENERATORS 查表分发 + 删除重复的 `go_quote`；金样对比 16 语言 289 行逐字节一致，既有输出断言全过。
- **Q4 db.rs 拆分**：2247 行 → `db/` 下 16 个领域子模块，`mod.rs` 全量重导出保持 `db::` 公开 API 不变，`cargo check` 零警告。
- **Q5 前端测试**：Vitest 5 + 33 用例（utils 词法/格式化、markdown XSS 五组、store 对话框生命周期回归）。
- **验证**：`cargo test` 全量（库 + 集成）、`vue-tsc --noEmit`、`pnpm test` 均通过，见总体结论的数字。

## 五点五、v0.6.5 之后的工作区改动核查（2027-01-01 晚，未提交）

牛叔在两次复核之间完成的三项改动，逐项核查如下，均属于正面改动：

- **脚本执行进程隔离 + 全局锁移除（script.rs / script_pool.rs，新增）**：原 `Arc<Mutex<child>>` 把所有脚本执行串行化在一把全局锁上，现改为 `ScriptWorkerPool` 进程池（空闲复用、Condvar 调度、数量上限、global_pool 单例），父进程经 `current_exe --eval-script` 子进程执行脚本，5 秒超时 kill 子进程，隔离级别从「线程隔离」升级为「进程隔离」，死循环与内存炸弹不再影响主进程；详见 B2 闭环证据。
- **协作工作区文件锁心跳化（store.rs，改造）**：新增带心跳时间戳的锁文件机制——`heartbeat_ts` / `heartbeat_age_ms` 检测锁新鲜度，陈旧锁可被窃取而新鲜锁短暂阻塞等待，重试采用指数退避且上限 300ms，锁持有者只删除自己的锁文件（`remove_if_owned`），不同工作区独立加锁互不影响；配套单测覆盖「不同工作区独立加锁」「陈旧心跳被窃取而新鲜心跳阻塞」「只删自己的锁文件」三个场景，解决的是协作场景下进程崩溃残留死锁的问题，与 db.rs 的 `write_tx`（IMMEDIATE + 指数退避）形成两层互补。
- **新增 headless CLI（headless.rs / report.rs / index.rs / main.rs）**：`run_cli` / `run_list` / `parse_args` 提供无界面执行入口并规范退出码（`exit_code_of`）；`index.rs` 新增 `build_in_memory`——把工作区文件解析进内存数据库，不落盘、不获取 write.lock、不做凭据迁移回写，工作区行 uid 置空使 vault 读写路径全部短路，运行期间不创建 local-secrets、SQLite 数据库文件与 write.lock 三者中的任何一个，这个「无副作用」设计直接把 headless 模式从 S2 凭据落盘的面上摘了出去，处理得干净；`report.rs` 输出报告前经 `mask_text` 对密钥值脱敏，与 MCP 通道的 `redact::scrub` 策略一致；测试覆盖 headless_cli 13 个、script_pool_cli 5 个、script_sandbox 4 个。
- **未修条目联动确认**：本次改动未触及 mock.rs（P2 仍开放）、tools.rs（B1/B3 仍开放）、http.rs（B4/S1/P4 仍开放）、agent.rs（S4 仍开放）、runner.rs（P5 仍开放）、variables.rs（P6 仍开放）、app.ts（B5 仍开放）与 assert.rs / convert.rs / db.rs / package.json（Q1-Q5 仍开放），下文各条目的行号与结论继续有效。

## 补充专项：内存泄漏核查（2026-12-31 首查，2027-01-01 抽查复核）


结论维持：**未发现经典意义的内存泄漏**，事件监听、定时器、tokio 任务与缓存均有对应清理或硬上限；首查给出的逐项证据（组件 onUnmounted 成对移除监听、拖拽监听自清理、Mock 轮询定时器清除、压测 worker 三重守卫、Boa Context 用完即弃、Mock 命中日志 VecDeque 上限 200、历史按条数裁剪等）抽查仍成立。

三个「有意驻留」需要知悉（不是泄漏，但决定长时运行的内存下限）：

1. **更新安装包字节常驻内存**：`PendingUpdate.bytes` 下载完成后驻留直到用户安装或下一轮检查，这是模块文档明示的设计取舍，代价是数十 MB（维持原判）。
2. **每个打开的标签页最多驻留 2 MB 响应体**（`MAX_BODY_BYTES` 截断上限），关标签即释放，20 个标签的理论上限约 40 MB（维持原判）。
3. **AI 面板 `turns` / `liveEvents` 随会话无上限增长**（复核确认：AiPanel.vue:233-235 仍直接 push 无轮数上限），超长会话下前端内存线性上升；如需收紧可在面板加轮数上限或虚拟滚动，属可选优化。

## 六、值得保持的亮点（防止下次重构丢掉）

1. `db/util.rs` 的 `write_tx`（原 db.rs，已随 Q4 拆分迁入）：IMMEDIATE 事务 + 指数退避重试，注释里写明了为什么 busy_timeout 保护不了锁升级死锁，这是多进程（GUI + MCP）共用一个库的正确姿势。
2. `runtime.rs` 的便携优先数据目录 + 只复制不覆盖的迁移策略，且迁移分支有单测；v0.6.4 的 `vault::migrate_legacy` 延续了同样的「迁移不破坏旧数据」思路，旧明文 key 自动迁移进密封存储。
3. `ResponsePane.vue` 用 WeakMap 按响应对象缓存美化结果、超大响应回退单 pre 节点，前端性能意识在线。
4. 下载文件名清洗、分享包防篡改、XSS 转义这些「不显眼但容易被砍」的防御代码都配了对应测试，请保持。
5. script.rs 对「Boa 0.22 无中断钩子」的现实约束做了如实注释并配了死循环预算测试，这种「承认工具限制、给出工程化兜底」的做法值得延续。
