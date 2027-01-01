// 与 Rust 后端 serde 结构一一对应的类型定义（字段统一 snake_case）。

/** 接口参数可标注的数据类型（仅用于接口文档说明，不改变实际发送的值） */
export const KV_TYPES = ["string", "number", "integer", "boolean", "object", "array", "null", "any"] as const;
export type KvType = (typeof KV_TYPES)[number];
/** 未显式指定类型时统一按 string 处理 */
export const DEFAULT_KV_TYPE: KvType = "string";

export interface KV {
  key: string;
  value: string;
  enabled: boolean;
  description?: string;
  /** 参数数据类型；旧数据缺省时按 string 展示与保存 */
  type?: KvType;
  /** 环境变量是否标记为密钥：值为空时仅在本地覆盖文件保存，不写入仓库文件 */
  secret?: boolean;
}

/** 项目 / 目录级统一参数：接口未覆盖的同名 Key 按 接口 > 目录（就近优先）> 项目 继承。 */
export interface SharedParams {
  headers: KV[];
  query: KV[];
  cookies: KV[];
  /** 统一认证；auth_type 为 none 视为未配置，继续向上层继承 */
  auth?: AuthConfig;
}

export interface Project {
  id: number;
  /** 跨机器稳定身份（UUIDv7），由后端在创建时生成 */
  uid?: string;
  name: string;
  description: string;
  shared?: SharedParams;
  created_at: string;
  updated_at: string;
}

export interface Folder {
  id: number;
  uid?: string;
  project_id: number;
  parent_id: number;
  name: string;
  sort_order: number;
  /** 目录背景色（#rrggbb），空串或未设置表示默认 */
  color?: string;
  shared?: SharedParams;
  created_at: string;
  updated_at: string;
}

export interface AuthConfig {
  auth_type: string;
  bearer_token: string;
  basic_username: string;
  basic_password: string;
  api_key_name: string;
  api_key_value: string;
  api_key_in: string;
  oauth2_token: string;
  oauth2_header_prefix: string;
  oauth2_add_to: string;
  oauth2_query_name: string;
}

export interface Assertion {
  name: string;
  source: string;
  target: string;
  operator: string;
  value: string;
  enabled: boolean;
}

export interface RequestSpec {
  method: string;
  url: string;
  /** HTTP 协议版本：http1.1（默认）| http2 */
  http_version: string;
  query: KV[];
  headers: KV[];
  cookies: KV[];
  auth: AuthConfig;
  body_type: string;
  body: string;
  form_data: KV[];
  urlencoded: KV[];
  pre_script: string;
  post_script: string;
  assertions: Assertion[];
}

export interface ApiDoc extends RequestSpec {
  id: number;
  uid?: string;
  project_id: number;
  folder_id: number;
  name: string;
  description: string;
  /** 接口状态：developing / done / modify / deprecated */
  status: string;
  sort_order: number;
  created_at: string;
  updated_at: string;
}

export interface Environment {
  id: number;
  uid?: string;
  name: string;
  vars: KV[];
  created_at: string;
  updated_at: string;
}

export interface HistoryItem {
  id: number;
  project_id: number;
  api_id: number | null;
  name: string;
  method: string;
  url: string;
  status: number;
  duration_ms: number;
  size_bytes: number;
  created_at: string;
}

export interface TestResult {
  name: string;
  passed: boolean;
  message: string;
  expected?: string;
  actual?: string;
}

export interface TestCase {
  id: number;
  uid?: string;
  project_id: number;
  name: string;
  api_id: number;
  env_id: number;
  assertions: Assertion[];
  enabled: boolean;
  created_at: string;
  updated_at: string;
}

export interface TestSuite {
  id: number;
  uid?: string;
  project_id: number;
  name: string;
  case_ids: number[];
  created_at: string;
  updated_at: string;
}

export interface TestCaseResult {
  case_id: number;
  name: string;
  api_id: number;
  api_name: string;
  method: string;
  url: string;
  passed: boolean;
  status: number;
  duration_ms: number;
  size_bytes: number;
  results: TestResult[];
  error?: string;
  body_preview: string;
}

export interface SuiteReport {
  suite_id: number;
  suite_name: string;
  project_id: number;
  env_name: string;
  total: number;
  passed: number;
  failed: number;
  duration_ms: number;
  started_at: string;
  cases: TestCaseResult[];
}

export interface ExtractRule {
  var_name: string;
  source: string;
  expression: string;
}

export interface FlowStep {
  id: string;
  name: string;
  api_id: number;
  enabled: boolean;
  extract: ExtractRule[];
  assertions: Assertion[];
}

export interface Flow {
  id: number;
  uid?: string;
  project_id: number;
  name: string;
  description: string;
  steps: FlowStep[];
  created_at: string;
  updated_at: string;
}

export interface FlowStepResult {
  step_id: string;
  name: string;
  api_id: number;
  api_name: string;
  method: string;
  url: string;
  passed: boolean;
  status: number;
  duration_ms: number;
  results: TestResult[];
  error?: string;
  extracted: KV[];
  body_preview: string;
}

export interface FlowReport {
  flow_id: number;
  flow_name: string;
  project_id: number;
  env_name: string;
  total: number;
  passed: number;
  failed: number;
  duration_ms: number;
  started_at: string;
  steps: FlowStepResult[];
}

export interface MockRule {
  id: number;
  uid?: string;
  project_id: number;
  name: string;
  method: string;
  path: string;
  status_code: number;
  headers: KV[];
  body: string;
  delay_ms: number;
  enabled: boolean;
  created_at: string;
  updated_at: string;
}

export interface MockHit {
  time: string;
  method: string;
  path: string;
  matched: boolean;
  rule_name: string;
  status: number;
}

export interface MockStatus {
  running: boolean;
  port: number;
  url: string;
  rule_count: number;
  logs: MockHit[];
}

export interface HttpResponsePayload {
  status: number;
  status_text: string;
  headers: KV[];
  body: string;
  duration_ms: number;
  size_bytes: number;
  truncated: boolean;
  content_kind: string;
  /** 实际协商使用的 HTTP 协议版本，如 HTTP/1.1、HTTP/2 */
  http_version?: string;
}

export interface DownloadSaved {
  path: string;
  file_name: string;
  size_bytes: number;
  status: number;
  url: string;
  http_version: string;
}

export interface ExecutedRequest {
  method: string;
  url: string;
  headers: KV[];
  body_preview: string;
}

export interface ExecuteOutcome {
  request: ExecutedRequest;
  response: HttpResponsePayload;
  tests: TestResult[];
  logs: string[];
  script_error?: string;
  env_updates: KV[];
  env_removals: string[];
  variable_updates: KV[];
  global_updates: KV[];
  global_removals: string[];
}

export interface AgentConfig {
  base_url: string;
  api_key: string;
  model: string;
  max_steps: number;
  /** 思考强度：low | medium | high | max，默认 medium */
  reasoning_effort: string;
  /** 上下文窗口（token）：300000 | 600000 | 900000，默认 600000 */
  context_tokens: number;
  /** 写类工具执行前是否需用户确认，默认开启 */
  confirm_writes: boolean;
}

export interface AppSettings {
  verify_tls: boolean;
  follow_redirects: boolean;
  timeout_ms: number;
  history_limit: number;
  active_env_id: number;
  last_project_id: number;
  global_vars: KV[];
  agent: AgentConfig;
  mock_port: number;
  /** MCP 读取类工具是否允许返回明文凭据；默认关闭，仅由用户在设置页显式开启 */
  mcp_expose_secrets: boolean;
  /** 运行期告警（不持久化）：模型 API Key 无法解密时由后端返回并在设置页展示 */
  settings_warning?: string;
}

/** 当前主密钥保护载体与主密钥是否就绪（设置页「凭据保护」卡片展示用） */
export interface SecretStatus {
  backend: string;
  key_ready: boolean;
}

export interface AgentMessage {
  role: string;
  content: string;
  tool_call_id?: string;
}

export interface AgentToolTrace {
  name: string;
  arguments: unknown;
  result: string;
  ok: boolean;
}

export interface AgentReply {
  content: string;
  steps: AgentToolTrace[];
  model: string;
}

export interface ImportSummary {
  format: string;
  project_id: number;
  api_count: number;
  folder_count: number;
  env_count: number;
  warnings: string[];
}

export interface AppInfo {
  version: string;
  db_path: string;
  data_dir: string;
  log_dir: string;
  transport: string;
  mcp_example: Record<string, unknown>;
  mcp_example_standalone: Record<string, unknown>;
  mock_port: number;
}

export interface SendRequestPayload {
  api_id: number | null;
  project_id: number;
  spec: RequestSpec;
  env_id: number;
  save_history: boolean;
}

// ------------------------- 前端本地类型 -------------------------

export type ReqTabKey = "params" | "headers" | "cookies" | "auth" | "body" | "pre" | "post" | "assertions";
/** 接口页功能模式：设计 / 调试 / 接口用例 / 一键压测 / Mock */
export type ReqMode = "design" | "debug" | "cases" | "perf" | "mock";
export type RespTabKey = "body" | "headers" | "cookies" | "request" | "tests" | "console";
export type RespView = "pretty" | "raw" | "preview";

export interface RequestTabState {
  key: string;
  api_id: number | null;
  project_id: number;
  folder_id: number;
  name: string;
  description: string;
  status: string;
  mode: ReqMode;
  spec: RequestSpec;
  dirty: boolean;
  sending: boolean;
  outcome: ExecuteOutcome | null;
  sendError: string;
  reqTab: ReqTabKey;
  respTab: RespTabKey;
  respView: RespView;
}

export type ViewKey =
  | "workbench"
  | "docs"
  | "share"
  | "workspace"
  | "tests"
  | "flows"
  | "mock"
  | "history"
  | "environments"
  | "settings"
  | "about"
  | "license"
  | "trash"
  | "quickstart";

/** 置顶示例接口目录所属的项目与目录（`examples_info` 命令返回，目录不存在时为 null）。 */
export interface ExamplesInfo {
  project_id: number;
  folder_id: number;
}

// ------------------------- 分享 / Git 工作区协作 -------------------------

/** 单文件导出的落盘结果 */
export interface ExportFile {
  path: string;
  dir: string;
  file_name: string;
}

/** 工作区登记信息（一个 Git 仓库或普通目录对应一个工作区） */
export interface Workspace {
  id: number;
  uid: string;
  name: string;
  path: string;
  remote_url: string;
  branch: string;
  active_env_uid: string;
  collab: boolean;
  last_index_at: string;
  created_at: string;
}

/** 工作区内的单个变更文件 */
export interface ChangedFile {
  path: string;
  /** Git 状态短标识，如 M / A / D / ?? / UU */
  status: string;
  conflicted: boolean;
}

/** 工作区实时状态（分支、领先落后、合并中、变更文件清单） */
export interface WorkspaceStatus {
  workspace_id: number;
  collab: boolean;
  branch: string;
  ahead: number;
  behind: number;
  merging: boolean;
  files: ChangedFile[];
}

/** 拉取 / 合并的结果；outcome: up_to_date | fast_forward | merge_required | merged | conflict */
export interface SyncOutcome {
  outcome: string;
  message: string;
  conflicts: string[];
}

/** Git 提交历史条目 */
export interface CommitEntry {
  hash: string;
  author: string;
  date: string;
  message: string;
}

/** 工作区校验发现的悬空引用 */
export interface DanglingRef {
  file: string;
  kind: string;
  detail: string;
}

/** 工作区校验报告 */
export interface VerifyReport {
  dangling: DanglingRef[];
  invalid_files: string[];
  format_ok: boolean;
  /** 元信息格式状态：ok / missing（缺少 apistudio.workspace.json）/ too_new / corrupt */
  format_state: "ok" | "missing" | "too_new" | "corrupt";
}

/** 索引重建统计 */
export interface IndexSummary {
  projects: number;
  folders: number;
  apis: number;
  environments: number;
  mock_rules: number;
  test_cases: number;
  test_suites: number;
  flows: number;
  skipped_files: string[];
}

// ------------------------- 关于 / 许可 / 在线更新 -------------------------

export interface AboutInfo {
  name: string;
  name_en: string;
  version: string;
  platform_display: string;
  author: string;
  email: string;
  qq: string;
  qq_group: string;
  website: string;
  repository: string;
  wiki: string;
  community: string;
  copyright: string;
  license: string;
  data_root: string;
  db_path: string;
  data_mode: string;
  data_migrated: string[];
  data_migrated_from: string;
}

export type UpdatePhase =
  | "idle"
  | "checking"
  | "up_to_date"
  | "available"
  | "downloading"
  | "ready"
  | "installing"
  | "error";

export interface UpdateStatus {
  phase: UpdatePhase;
  current_version: string;
  version: string | null;
  notes: string | null;
  published_at: string | null;
  downloaded: number;
  total: number | null;
  last_check: string | null;
  next_check: string | null;
  error: string | null;
}

export interface UpdateConfig {
  auto_check: boolean;
  auto_download: boolean;
}

export type CloseAction = "ask" | "tray" | "exit";

export interface TrashItem {
  id: number;
  project_id: number;
  folder_id: number;
  folder_name: string;
  name: string;
  method: string;
  url: string;
  deleted_at: string;
  remaining_days: number;
}

export interface ProjectWorkspace {
  project_id: number;
  workspace_id: number;
}


/** Cookie 罐条目（按项目隔离，仅存于本次会话内存） */
export interface StoredCookie {
  name: string;
  value: string;
  domain: string;
  path: string;
  secure: boolean;
  http_only: boolean;
  expires_at: number | null;
}

export interface PerfRunPayload {
  run_id: number;
  api_id: number | null;
  project_id: number;
  env_id: number;
  spec: RequestSpec;
  concurrency: number;
  total: number;
}

export interface PerfStatusCount {
  status: number;
  count: number;
}

export interface PerfErrorCount {
  message: string;
  count: number;
}

export interface PerfReport {
  total: number;
  success: number;
  failed: number;
  elapsed_ms: number;
  qps: number;
  avg_ms: number;
  p50_ms: number;
  p95_ms: number;
  p99_ms: number;
  max_ms: number;
  statuses: PerfStatusCount[];
  buckets: number[];
  errors: PerfErrorCount[];
}

// ------------------------- 全局搜索 -------------------------

/** 全局搜索命中的项目 */
export interface SearchProjectHit {
  id: number;
  name: string;
  description: string;
  updated_at: string;
}

/** 全局搜索命中的目录；path 为根到自身的路径，ancestor_ids 为根到父目录的 id 链 */
export interface SearchFolderHit {
  id: number;
  project_id: number;
  project_name: string;
  parent_id: number;
  name: string;
  path: string;
  ancestor_ids: number[];
}

/** 全局搜索命中的接口 */
export interface SearchApiHit {
  id: number;
  project_id: number;
  project_name: string;
  folder_id: number;
  folder_path: string;
  name: string;
  method: string;
  url: string;
  description: string;
  status: string;
}

export interface SearchTotals {
  projects: number;
  folders: number;
  apis: number;
}

export interface GlobalSearchResult {
  projects: SearchProjectHit[];
  folders: SearchFolderHit[];
  apis: SearchApiHit[];
  totals: SearchTotals;
}
