# 敏感数据加密存储与 MCP 出口脱敏方案设计

> 状态：已实现落地（2027-01-01），P1–P4 全部完成，验收记录见第 14 节
> 关联文件：`src-tauri/crates/qqhu-secret/`、`src-tauri/src/workspace.rs`、`src-tauri/src/db.rs`、`src-tauri/src/store.rs`、`src-tauri/src/index.rs`、`src-tauri/src/mcp.rs`、`src-tauri/src/tools.rs`、`src-tauri/src/convert.rs`、`src-tauri/src/agent.rs`、`src-tauri/src/ws_commands.rs`、`src/views/EnvironmentsView.vue`、`src/components/KvEditor.vue`、`docs/collab-git-workspace.md`、`docs/share-package-guide.md`

## 1. 结论与四项决策

第一，落盘加密与 MCP 出口脱敏拆成两条独立防线并同期实施，因为落盘加密只保护静态数据、无法阻止以当前用户身份运行的 MCP 客户端在运行时拿到明文，所以加密解决的是数据目录被拷走、备份与网盘同步、机器丢失时的凭据泄漏，出口策略解决的是外部 Agent 调用工具时能看到什么，两者缺一不可，只做加密等于把明文从磁盘挪进 JSON-RPC 响应里。

第二，四项已拍板：三端同权，即 Windows、macOS、Linux 使用同一密文格式、同一行为语义与同一失败行为，主密钥保护载体各取平台最强可用方案并在界面显式标注；加密范围限定为环境变量中 `secret=true` 的值、`AuthConfig` 的五个字段（`bearer_token`、`basic_username`、`basic_password`、`api_key_value`、`oauth2_token`）以及评审后追加扩围的 AI Agent 模型配置 `settings.agent.api_key`，其余键值不做启发式兜底加密；MCP 默认彻底不返回明文，只保留一个本地设置页人工开启的开关且该开关仅影响读取类工具；主密钥不可用时明确报错要求重新录入凭据，绝不静默回退明文、绝不静默生成新主密钥覆盖旧密文。

第三，存储架构采用“单一密文副本”模型：凭据的密文只保存在本地加密覆盖文件中，SQLite 索引与工作区仓库文件均只保存剥离后的定义，读取时由水合层从覆盖文件解密注入内存，这样无论拷贝走数据库文件、工作区目录还是数据目录中的任何单份文件都拿不到凭据，同时修正当前 `index.rs` 在 `upsert_api`、`upsert_env` 中把覆盖凭据合并回 `apis.spec`、`environments.vars` 再写入 SQLite 造成的明文复制。

第四，本期顺带补上工作区文件层的既有漏网点：`workspace.rs::project_to_file` 与 `folder_to_file` 当前直接 clone `shared`，项目与目录统一参数里的认证凭据会以明文写入 `project.json` 与 `folder.json`，改为与接口同口径剥离并纳入本地加密覆盖。

## 2. 威胁模型与能力边界

落盘加密能够挡住的是数据目录被整体拷走、备份与云盘同步带出、设备丢失或转手、同一台机器上其他系统账号读取数据文件这几类风险，因为密文只对当前用户上下文内的主密钥可解，离开该上下文就是不可读的随机串。

落盘加密挡不住的是以当前用户身份运行的进程：MCP 服务端与桌面端都能解密，因此任何能调用 MCP 工具、能读取进程内存、能加载同用户密钥的本地代码或提示注入，都能拿到凭据，这一层由第 7 节的出口脱敏与能力开关负责，同时明确不承诺防御同用户内存读取与调试器附加，内存中的明文只在请求构造期间短暂存在并用 `zeroize` 清理临时缓冲。

范围外仍会以明文落盘的字段见第 4.2 节与第 13 节，本方案不把它们纳入加密承诺，并在设置页与 README 中明示，避免用户误以为全量加密；评审后已把模型 API Key 从范围外移入加密范围，见 4.1 节表格与第 14 节。

## 3. 现状与明文落点

| 落点 | 明文内容 | 代码依据 |
|---|---|---|
| SQLite `apis.spec` | 接口 `AuthConfig` 五字段 | `db.rs::save_api` 先写带凭据的 spec，`store::sync_api` 才剥离写文件；`index.rs::upsert_api` 把 `local-secrets` 合并回 `spec` 再写库 |
| SQLite `environments.vars` | `secret=true` 环境变量的真实值 | `index.rs::upsert_env` 调 `workspace::file_to_env` 水合后写库；`db.rs::save_environment` 直接写带值 JSON |
| SQLite `projects.shared`、`folders.shared` | 统一参数里的 `AuthConfig` 五字段与敏感请求头 | `db.rs::save_project`、`save_folder` 直接写 `shared`；文件侧同样未剥离 |
| SQLite `meta.settings` | `global_vars` 与 `agent.api_key` | `db.rs::save_settings` 原样序列化 `AppSettings`（`agent.api_key` 已由第 14.1 节扩围改为密文覆盖，此行为设计前的现状） |
| SQLite WAL/SHM 与空闲页 | 上述明文的副本与残页 | SQLite 默认 `secure_delete=OFF`，未做回收 |
| `local-secrets/<工作区 id>/<uid>.json` | 接口凭据与环境 `secret` 值 | `workspace.rs::save_secret` 明文 JSON 落盘，Windows 无权限收敛 |
| `projects/<目录>/project.json`、各目录 `folder.json` | `shared.auth` 与敏感请求头 | `project_to_file`、`folder_to_file` 未剥离 `shared` |
| MCP 工具返回值 | 上述全部明文的运行期水合结果 | `tools::dispatch` 直接返回 `db` 水合对象，无脱敏层 |

`crates/qqhu-secret` 已实现基于 `keyring` 的凭据保管骨架，但未进入 `src-tauri/Cargo.toml` 的依赖列表，也未被任何代码调用，是尚未闭环的孤儿 crate。

## 4. 加密范围与 `secret=true` 盘点

### 4.1 范围内

| 类别 | 字段 | 适用位置 |
|---|---|---|
| 环境变量密钥 | `KeyValue` 中 `secret=true` 且 `value` 非空的行，按 `key` 定位 | `environments.vars` |
| 认证凭据 | `AuthConfig` 的 `bearer_token`、`basic_username`、`basic_password`、`api_key_value`、`oauth2_token` | 接口 `spec.auth`、目录 `shared.auth`、项目 `shared.auth` |
| 模型 API Key | `AppSettings.agent.api_key` | `meta.settings` 中的 `agent` 节点；`meta.settings` 里该字段恒为空，密文存 `local-secrets/_global/<作用域 uid>.secret`，作用域 uid 为该库 `meta.vault_scope_uid`，AAD 为 `enc:v1|global|<作用域 uid>|agent.api_key`；读取失败时返回空 Key 并附 `settings_warning` 明确告警，不阻断启动、不静默生成新密钥 |

认证字段口径与现有 `strip_auth` 完全一致，`api_key_name`、`api_key_in`、`oauth2_header_prefix`、`oauth2_add_to`、`oauth2_query_name` 属于配置项、明文保留，`basic_username` 按现有剥离口径一并加密。

### 4.2 范围外（明确记录、不加密）

范围外仍明文的内容包括：Header、Query、Cookie、form-data、urlencoded 与 Body 的键值对，包括键名命中 `authorization`、`token`、`password`、`apikey` 等词的行；`secret=false` 的环境变量，即便它保存的是令牌；全局变量 `settings.global_vars`（其界面无 `secret` 勾选入口，恒为 `false`）；Mock 规则请求头与响应体；接口描述、脚本、断言与请求体文本里的字面量；请求历史 URL（敏感 query 参数在 MCP 出口做掩码，见 7.3，但落库仍为替换后的完整 URL）；响应体内容；OpenAPI、Postman、curl 导入文本本身。

### 4.3 `secret=true` 目前从哪来

唯一的人工入口是环境页 `src/views/EnvironmentsView.vue` 的环境变量表格，它向 `KvEditor` 传入 `show-secret`，用户逐行勾选「密钥」后由 `KvEditor.vue` 的 `onSecret` 把 `secret` 写为 `true`，随后经 `save_environment` 落库并写入 `environments.vars[].secret`。

除这一处外没有任何其他界面能把 `secret` 置真：全局变量编辑器（`EnvironmentsView.vue` 第二处 `KvEditor`）与统一参数编辑器（`SharedParamsEditor.vue`）均未开启 `show-secret`，接口、目录、项目的 Header/Query/Cookie/Body 编辑器也均未开启，这些位置 `KeyValue.secret` 恒为 `false`；导入逻辑（OpenAPI、Postman、curl 解析）与首次建库的示例种子同样不设置 `secret`，示例环境里的 `token` 变量是 `secret=false`；后端只有 `env_to_file`、`file_to_env` 读取 `KeyValue.secret`，Header 或 Cookie 上即便手工把字段改成 `true` 也不会被剥离、更不会进入加密范围。

所以存量数据中 `secret=true` 的行只可能是用户手工勾选过的环境变量，新装用户为空集合；由于本期不做键名启发式兜底，大量看起来像凭据但未被勾选的环境变量与请求头会继续明文落盘，建议在环境页与设置页加一条只读提示（不自动改数据），提示用户对未勾选的凭据行勾选「密钥」或改用 `{{变量}}` 引用。

## 5. 密钥体系

主密钥为 32 字节 CSPRNG 生成的随机值（`getrandom`），在数据目录首次需要写入凭据时创建，一个数据目录一把、覆盖其下全部工作区，生成与读取统一由 `qqhu-secret` 提供 `Keystore::load_or_create(root)`，界面通过 `backend()` 展示当前保护载体。

各平台载体：Windows 用 DPAPI 的 `CryptProtectData`（作用域 CurrentUser、附加固定 entropy、禁用 UI）包裹主密钥后写入 `<数据目录>/keystore/master.key.dpapi`；macOS 用 Keychain 通用密码条目保存主密钥（`keyring` 默认 `v1` feature 已含 `apple-native`，条目服务名 `qingqiuhu-apistudio`、账号 `keystore:master-key:<数据目录规范路径的 FNV-1a 64 位哈希>`，按数据目录隔离，避免多个数据目录或临时目录共用同一把密钥）；Linux 使用 `<数据目录>/keystore/master.key` 文件，权限 0600、目录 0700，并在界面标注「文件保护，仅隔离其他系统账号」，不引入 secret-service 依赖，因为桌面会话之外无法保证可用且强度与现有 0600 覆盖文件同级。三端同一密文格式、同一失败语义，唯一差异是主密钥载体，该差异必须由 `backend()` 原样暴露给用户，不允许把 Linux 文件保护显示成系统凭据管理器。

密文格式统一为 `enc:v1:<base64url(nonce || ciphertext || tag)>`，算法为 XChaCha20-Poly1305（24 字节随机 nonce，192 位随机余量避免随机加密的 nonce 误用），AAD 为 `enc:v1|<workspace_uid>|<entity_uid>|<字段名或环境变量键名>`，把密文与工作区、实体、字段三元绑定，任何跨行搬移、跨字段调包或跨工作区复制都会在解密时失败。主密钥轮换本轮不做，格式版本位为后续轮换预留。

## 6. 存储架构改造（单一密文副本）

加密覆盖文件：本地覆盖改为 `<数据目录>/local-secrets/<工作区 id>/<uid>.secret`，内容为 `{"v":1,"items":{"bearer_token":"enc:v1:...","<env_key>":"enc:v1:..."}}`，每个值以实体 uid 与字段名作为 AAD 单独封装，写入沿用 `atomic_write` 并处于跨进程写锁 `WriteLock` 之下，文件权限在 Unix 上为 0600。后缀从 `.json` 换成 `.secret` 是有意为之：旧版本二进制按 `.json` 找覆盖会找不到，从而触发既有的“缺凭据直接报错”校验，不会把密文串当成令牌发出去。

覆盖范围扩展到项目与目录：`SharedParams` 中的认证五字段随项目、目录各自 uid 写入同一覆盖目录，`project_to_file` 与 `folder_to_file` 与接口同口径剥离 `shared.auth`，项目与目录文件里从此不出现认证明文。

数据库只存剥离值：`db.rs` 的写函数（`save_api`、`save_environment`、`save_project`、`save_folder`）入库前剥离凭据与 `secret` 值，读函数（`get_api`、`list_apis`、`get_environment`、`list_environments`、`get_project`、`list_folders`）返回前经 `vault` 解密水合，调用方拿到的对象与今天完全一致；`store::sync_*` 继续写剥离文件，`index.rs` 里反向水合的两处逻辑删除，改为直接写文件中的剥离值，SQLite 从此不持有任何凭据副本。

删除与清理语义：删除接口或环境时连同覆盖文件一并删除（复用 `remove_secret` 路径）；移除工作区时既有逻辑递归删除整个 `secrets_dir`，保持不动；`save_secret` 在覆盖为空时删除文件的行为保留。

SQLite 明文残页处理：连接初始化时设置 `PRAGMA secure_delete = ON`，防止后续删除的明文留在空闲页；由于本项目的本地索引在结构版本不一致时整库弃用重建，把 `SCHEMA_VERSION` 升到 8 即可让旧库在首启被整体重建，重建后库中只有剥离值，再补一次 `VACUUM` 与 `wal_checkpoint(TRUNCATE)` 清掉 WAL/SHM 残留即可，无需写逐列数据迁移。

内存边界：解密后的明文只存在于进程内模型对象与请求构造过程，主密钥与临时解密缓冲用 `zeroize` 清理，不把解密结果写入日志、错误信息与 `eprintln` 诊断行。

备选方案（不推荐）：列级加密，即在 `db.rs` 边界把 `spec`/`vars` 中的敏感字段就地加密为 `enc:v1:...` 后写库、读取时解密。改动较小，但同一凭据会同时存在数据库与覆盖两份密文、索引也不再是“纯派生可重建”的结构，且要处理 JSON 内部字段的逐层加解密，只适合作为 P2 延期时的过渡。

## 7. MCP 出口脱敏与能力开关

统一出口脱敏：在 `tools::dispatch` 返回值上套一层 `redact::scrub`，按字段名屏蔽 `bearer_token`、`basic_username`、`basic_password`、`api_key_value`、`oauth2_token`，按结构屏蔽 `KeyValue.secret == true` 的行以及键名命中 `authorization`、`token`、`password`、`secret`、`api_key`、`apikey`、`cookie` 的键值行（把 `value` 替换为 `******` 并保留 `key`、`enabled`、`description`，因此请求头、Cookie 与 curl 解析回显里的敏感键名常量同样不会泄给 MCP，但落盘仍按 4.2 节保持明文、不加密），按字符串屏蔽 URL query 中敏感键名对应的值，屏蔽后覆盖 `get_api`、`list_environments`、`list_tree`、`search_apis`、`parse_curl`、`generate_code` 与所有写工具的回显，而不是逐个工具打补丁。

引用式执行：`send_request`、`run_test_suite`、`run_flow` 继续在服务端解析环境变量与凭据，外部 Agent 只需传 `api_id`、`env_id` 与参数补丁，明文凭据不进入任何工具返回体；`send_request` 返回体中的 `request.url` 按敏感 query 键名掩码，响应体属于 Agent 本次请求的业务数据、不做内容级脱敏并在文档中写明这一边界。

`generate_code` 默认不展开凭据：MCP 调用默认以 `{{变量}}` 占位输出、保留 `Authorization: Bearer {{token}}` 一类引用，只有调用方显式传 `resolve_secrets: true` 且本地开关已开启时才按环境展开实际值；桌面端界面上人工生成调用代码的现有行为保持不变，界面继续标注“生成结果可能包含凭据、不要外传”。

请求历史脱敏：写入 `history` 前，把来自 `AuthConfig` 查询参数注入与键名命中敏感词（`authorization`、`token`、`password`、`secret`、`api_key`、`apikey`、`cookie`）的 query 值替换为 `******`，`list_history` 工具出口再过一遍 `scrub` 兜底，避免 `apikey_in=query` 的配置把密钥经历史记录泄给外部 Agent。

能力开关：`AppSettings` 新增 `mcp.expose_secrets`，默认 `false`，开启后仅解除读取类工具（`get_api`、`list_environments`、`parse_curl` 回显、`generate_code` 展开）的字段屏蔽，执行类工具（`send_request`、`run_test_suite`、`run_flow`、`mock_*`）与写入类工具（`create_*`、`update_*`、`upsert_environment`、`import_openapi`）在任何开关状态下都不回显明文凭证；开关放在设置页的凭据保护卡片内，附风险说明，并写入 MCP `instructions` 让客户端了解当前会话看不到凭据值属于预期行为。

写工具收口：`upsert_environment` 与 `update_api` 支持 Agent 写入凭据，服务端加密落覆盖后同样经过 `scrub` 返回，不把刚写入的值回显给调用方；工作区文件与 SQLite 的剥离由存储层保证，不依赖调用方自觉。

内置 Agent：`agent.rs` 构造 `AgentToolTrace.result` 与回传前端消息前调用同一 `scrub`，防止内置 Agent 对话与工具轨迹成为旁路泄漏点。

## 8. 密钥不可用与错误语义

主密钥缺失且磁盘上存在密文时，拒绝自动生成新主密钥，返回 `KeystoreMissing` 并在读取路径与发送前校验中列出受影响的工作区、实体与键名；密文被截断、篡改或跨实体调包时，AEAD 校验失败返回 `DecryptFailed`，不回落为空值、不回落为明文、不把 `enc:v1:` 串当作凭据使用；仅当数据目录中不存在任何密文时才允许自动生成新主密钥。

界面提供两个明确动作：清除本工作区本机凭据（需二次确认，删除 `local-secrets/<工作区 id>/` 下全部 `.secret` 文件，之后按正常路径重新录入即可），以及仅在没有现存密文时才可用的重建主密钥；`keystore` 文件损坏时给出可读错误并指向这两个动作，不静默删除旧密钥。

Data Protection API 在主密钥层面随用户密码变更仍可解，但换机器、换用户配置文件或把便携模式数据目录整体搬到另一台机器时不可解，此类场景一律按主密钥不可用处理、要求重新录入凭据；发送请求、运行测试、执行流程与生成代码前的既有缺凭据统一校验继续生效，并把解密失败并入该报错口径。

## 9. 迁移与兼容

数据库侧不做逐行迁移：`SCHEMA_VERSION` 从 7 升到 8，旧库按现有策略弃用重建，重建后的索引只含剥离值，迁移完成后执行 `VACUUM` 与 `wal_checkpoint(TRUNCATE)` 清掉磁盘残页。

本地覆盖侧做一次首启迁移：扫描 `local-secrets/<工作区 id>/*.json`，按新格式加密写入同目录 `<uid>.secret`，随后覆写并删除原明文 `.json`，不保留明文备份目录；迁移成功的判定以重新读回解密结果与原文一致为准，任一文件失败则保留原文件、整体报错并暂停迁移，不半途删除。

前向兼容：新版本写入 `.secret` 后，旧版本二进制找不到覆盖会触发既有的缺凭据报错，不会误用密文；旧版本写入的 `.json` 明文可被新版本迁移接管，双格式共存时以 `.secret` 优先；分享包、OpenAPI、Postman 导出本身不含凭据，导出逻辑不变；`generate_code` 桌面端行为不变、MCP 侧改为默认占位。

## 10. 代码模块与接口面

`crates/qqhu-secret` 升级为统一密码学模块并接入 `src-tauri/Cargo.toml` 依赖（原按条目键直接存取的 `SecretStore` 保留给 `qqhu-codesign` 保存 PFX 口令，避免影响签名链路）：新增 `Keystore`（`load_or_create(root)`、`backend()`、`exists(root)`，平台实现按 `cfg` 分支，Windows 走 DPAPI、macOS 走 Keychain、其余走 0600 文件）与 `SecretBox`（`seal(aad, plaintext)`、`open(aad, blob)`，密文前缀 `enc:v1:`），错误枚举新增 `KeystoreMissing`、`KeystoreCorrupt`、`DecryptFailed`；新增依赖 `chacha20poly1305`、`getrandom`、`zeroize`、`windows-sys`（Crypt32 DPAPI），`keyring` 显式开启对应平台的 native feature 并在编译期禁止静默落到 mock store，复用已有的 `base64` 与 `thiserror`。

`src-tauri` 新增 `vault.rs` 负责按 `(工作区 id, 实体 uid)` 读写加密覆盖与组装 AAD，维护字段白名单（认证五字段与环境 `secret` 键名集合）；`db.rs` 写函数剥离、读函数水合；`workspace.rs` 的项目与目录文件剥离 `shared.auth`，覆盖文件后缀与迁移逻辑更新；`index.rs` 去掉反向水合两处；`store.rs` 与 `ws_commands.rs` 的提交前凭据扫描改为解密覆盖后在内存比对明文，不落盘；`tools.rs` 与 `mcp.rs` 增加 `redact::scrub`、`mcp.expose_secrets` 开关、`generate_code` 的 `resolve_secrets` 参数与 history 掩码；`agent.rs` 对工具轨迹结果做同一套 `scrub`；`commands.rs` 增加密钥后端查询、清除本工作区凭据与重建主密钥命令。

前端改动集中在设置页与关于页：设置页新增凭据保护卡片（当前主密钥载体、`mcp.expose_secrets` 开关与风险说明、清除本工作区凭据入口），环境页沿用现有 `secret` 勾选并补充未勾选凭据行的只读提示，其余界面因后端透明水合保持零改动。

## 11. 测试与验收

单元测试覆盖：`SecretBox` 加解密往返、错 AAD（跨实体、跨字段、跨工作区）解密失败、密文任意字节篡改解密失败、`Keystore` 缺失但存在密文时拒绝生成新密钥并报错、Linux 文件权限位 0600 与目录 0700、平台后端名称不被伪造、旧 `.json` 覆盖迁移到 `.secret` 后原文一致且原文件已删、`project.json`/`folder.json` 写盘后不含 `shared.auth` 明文。

集成与端到端测试：用本机 mock HTTP 服务走通带 bearer 鉴权与环境 `secret` 变量的请求，断言发送前后 SQLite 主库、WAL、工作区目录、`local-secrets` 目录内检索不到预置哨兵明文，断言 `.secret` 文件中不含哨兵明文；按 MCP JSON-RPC 路径调用 `get_api`、`list_environments`、`parse_curl`、`generate_code`，断言凭据字段为 `******`、生成的代码保留 `{{变量}}` 占位、开启 `mcp.expose_secrets` 后仅读取类工具返回明文而执行类与写入类不回显、`list_history` 对敏感 query 参数掩码；内置 Agent 工具轨迹结果不含哨兵明文。

三平台 CI：沿用 `docs/cicd-release.md` 中的 windows、ubuntu、macos 矩阵执行 `cargo test --workspace --locked`，Linux 额外断言主密钥文件权限位与降级后端名称，macOS 在测试中校验 Keychain 条目可创建与删除。

验收硬证据口径：预置哨兵令牌 `SENTINEL_TOKEN_9f3` 分别写入接口 bearer 认证、项目与目录统一参数认证、环境 `secret=true` 变量后发起一次完整请求，随后在数据目录、工作区目录与测试临时目录内对全部文件（含 SQLite 二进制）做全文检索零命中，MCP 全量工具响应 JSON 中对该哨兵零命中，该结果为通过标准。

## 12. 实施分期

P1 扩展 `qqhu-secret` 的主密钥载体与 `SecretBox`，接入主程序依赖并补齐三平台单元测试，此阶段不改变任何现有行为。

P2 引入 `vault.rs` 与加密覆盖、迁移旧明文覆盖、数据库剥离与水合改造、去掉 `index.rs` 反向水合、补上项目与目录 `shared.auth` 剥离，完成后凭据不再以明文出现在任何持久化文件中。

P3 落地 MCP 出口 `redact::scrub`、`mcp.expose_secrets` 开关、`generate_code` 默认占位、history 掩码与内置 Agent 轨迹脱敏，并补端到端测试与哨兵检索验收。

P4 更新 `README.md` 与 `README.en.md` 的数据存储说明、`docs/collab-git-workspace.md` 第 7 节凭据口径、`docs/share-package-guide.md`、`CHANGELOG.md`，版本号按 SemVer 由牛叔确定。

每个阶段独立提交、独立可回滚，代码由牛叔自行提交；P2 与 P3 需同版本发布，不得只发其中一阶段。

## 13. 范围外残留风险清单

仍以明文存在且不在本期加密范围的内容包括：未勾选 `secret` 的环境变量与全部 Header、Query、Cookie、form-data、urlencoded、Body 键值，`settings.global_vars`，Mock 规则，接口描述、脚本、断言、请求体文本中的字面量，请求历史 URL 中未被掩码的普通查询参数，响应体内容；同用户本地进程读取进程内存与调试器附加不被防御；成员在终端直接执行 `git commit` 仍可绕过提交前凭据扫描。上述内容需在设置页凭据保护卡片与 README 数据存储章节逐项明示，后续若要把 `global_vars` 或敏感 Header、请求体密码纳入加密范围，按同一 `vault` 与 `SecretBox` 机制扩展字段白名单即可，无需更换架构（`agent.api_key` 已按此方式扩围）。

## 14. 实现落地与验收记录

代码落点：`src-tauri/crates/qqhu-secret/src/lib.rs`（`Keystore`、`MasterKey`、`SecretError`、`SecretStore`）、`src-tauri/src/vault.rs`（加密覆盖读写、旧 `.json` 迁移、模型剥离与水合、清空与重置守卫）、`src-tauri/src/redact.rs`（出口脱敏与 URL 掩码）、`src-tauri/src/db.rs`（schema v8、`secure_delete`、写剥离读水合、历史 URL 掩码）、`src-tauri/src/store.rs`、`src-tauri/src/index.rs`（去反向水合、旧文件明文统一参数迁移）、`src-tauri/src/workspace.rs`、`src-tauri/src/ws_commands.rs`、`src-tauri/src/tools.rs`、`src-tauri/src/mcp.rs`、`src-tauri/src/commands.rs`、`src-tauri/src/model.rs`、`src/views/SettingsView.vue`、`src/i18n.ts`、`src/types.ts`、`src/api.ts`、`src/stores/app.ts`、`src/dev/mockBackend.ts`、README 与 CHANGELOG。

与评审稿的差异：其一，MCP 出口脱敏在键值行上比评审稿更严格，除 `secret=true` 外，键名命中敏感词的键值行（含未标记的请求头与 Cookie）同样掩码为 `******`，但落盘加密范围不变；其二，`crates/qqhu-codesign` 仍在使用旧 `SecretStore` 接口，故在 `qqhu-secret` 中保留该条目式接口而不改动签名链路；其三，旧版 `project.json` / `folder.json` 中残留的明文统一参数认证在重建索引时自动迁移进加密覆盖并回写剥离文件，属于对历史数据的顺带修复。

验收结果：`cargo test --workspace` 共 157 项全部通过（主程序 lib 107、`agent_http` 6、`check_workspace_cli` 2、`qqhu-codesign` 33、`qqhu-secret` 9），其中 `vault` 6 项覆盖密文往返、篡改与跨实体调包拒绝、旧明文 `.json` 迁移、项目与目录 shared 认证剥离与水合、旧明文 shared 重建索引迁移、清空覆盖与重置主密钥拒绝；`redact` 2 项覆盖 URL 掩码与结构化脱敏；`mcp::tests::credentials_are_masked_unless_switch_enabled_and_never_persisted_in_plaintext` 以哨兵令牌 `SENTINEL_API_9f3`、`SENTINEL_ENV_9f3`、`SENTINEL_WRITE_9f3`、`SENTINEL_HIST_9f3` 验证 SQLite 文件、工作区文件与 `.secret` 覆盖均不出现明文，默认工具返回 `******`，开关开启后仅读取类工具返回明文、写工具不回显、`generate_code` 默认占位且需显式 `resolve_secrets` 才展开、历史 URL 敏感 query 落库即掩码；`pnpm build`（`vue-tsc --noEmit` 与 vite 构建）通过。

### 14.1 追加扩围：模型 API Key 纳入加密（2026-01-01 评审追加，同日实现）

`AppSettings.agent.api_key` 从范围外移入加密范围：`db::save_settings` 在写 `meta.settings` 前将 `agent.api_key` 清空并写入全局设置作用域的加密覆盖 `local-secrets/_global/<作用域 uid>.secret`（作用域 uid 取该库 `meta.vault_scope_uid`，首次保存时随机生成并持久化，用于隔离不同数据库与测试临时库；AAD 为 `enc:v1|global|<作用域 uid>|agent.api_key`），`db::get_settings` 读取后解密水合并回 `agent.api_key`；内存库（`PRAGMA database_list` 返回空路径）不落盘、不启用覆盖。schema 升至 v9：旧库（含此前 v7 正式库与 v8 开发库）弃用重建前，会先从旧 `meta.settings` 中取出 `agent.api_key`，重建后自动写入新加密覆盖，用户无需重填；旧明文随即随库文件删除。主密钥缺失或密文被篡改时，`get_settings` 不阻断启动，返回空 Key 并把可读告警放进运行期字段 `settings_warning`（不持久化），设置页「凭据保护」卡片用红色提示展示，且此时保存其它设置不会覆盖或删除原有密文；设置页「清除本工作区凭据」命令连全局 `_global` 密文一并清除，作为修复后的统一重新录入入口。测试新增 `vault::tests::model_api_key_is_encrypted_in_global_overlay_and_tamper_is_reported`（断言 `meta.settings` 与数据库文件均无明文、全局覆盖为 `enc:v1`、篡改后告警且原密文保留、清除后可重新录入）与 `vault::tests::legacy_settings_api_key_is_migrated_into_encrypted_overlay_on_schema_rebuild`（构造 v7 旧库验证明文 Key 自动迁移且库文件无残留）。
