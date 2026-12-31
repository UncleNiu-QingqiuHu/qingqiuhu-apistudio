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
  name: string;
  description: string;
  shared?: SharedParams;
  created_at: string;
  updated_at: string;
}

export interface Folder {
  id: number;
  project_id: number;
  parent_id: number;
  name: string;
  sort_order: number;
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
  | "collab"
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

// ------------------------- 文档导出 / 协作 -------------------------

export interface ExportFile {
  path: string;
  dir: string;
  file_name: string;
}

export interface ChangeLogEntry {
  id: number;
  project_id: number;
  actor: string;
  action: string;
  target_type: string;
  target_name: string;
  detail: string;
  created_at: string;
}

export interface MergeItem {
  kind: string;
  name: string;
  detail: string;
  status: string;
}

export interface MergePlan {
  format: string;
  project_name: string;
  exported_at: string;
  exported_by: string;
  checksum_ok: boolean;
  items: MergeItem[];
  new_count: number;
  conflict_count: number;
  same_count: number;
}

export interface MergeResult {
  added: number;
  updated: number;
  skipped: number;
  renamed: number;
  items: MergeItem[];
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
