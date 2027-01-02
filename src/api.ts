// 后端命令的统一封装。所有命令参数均为 snake_case（Rust 侧标注 rename_all = "snake_case"）。

import { invoke as invokeRaw } from "@tauri-apps/api/core";
import type {
  AboutInfo,
  AgentConfig,
  AgentMessage,
  AgentReply,
  ApiDoc,
  CloseAction,
  AppInfo,
  AppSettings,
  CommitEntry,
  DownloadSaved,
  Environment,
  ExamplesInfo,
  ExecuteOutcome,
  ExportFile,
  Flow,
  FlowReport,
  Folder,
  GlobalSearchResult,
  HistoryItem,
  ImportSummary,
  IndexSummary,
  MockRule,
  MockStatus,
  PerfReport,
  PerfRunPayload,
  Project,
  RequestSpec,
  SecretStatus,
  StoredCookie,
  SharedParams,
  SuiteReport,
  SyncOutcome,
  TestCase,
  TestCaseResult,
  TestSuite,
  TrashItem,
  UpdateConfig,
  UpdateStatus,
  VerifyReport,
  ProjectWorkspace,
  Workspace,
  WorkspaceStatus,
  KV,
} from "./types";

function describeError(e: unknown): string {
  if (typeof e === "string") return e;
  if (e instanceof Error) return e.message || String(e);
  try {
    return JSON.stringify(e);
  } catch {
    return String(e);
  }
}

/** 上报运行日志到 `<数据目录>/logs`；自身失败静默忽略，避免递归上报。 */
export function logEvent(level: "info" | "warn" | "error", target: string, message: string): void {
  void invokeRaw("log_event", { level, target, message: message.slice(0, 2000) }).catch(() => {});
}

/** 统一命令封装：任何命令失败都写一条前端日志（包含命令名与错误文本）后再把错误抛给调用方。 */
function invoke<T>(cmd: string, args?: Record<string, unknown>): Promise<T> {
  return invokeRaw<T>(cmd, args).catch((e) => {
    logEvent("error", "command", `${cmd}: ${describeError(e)}`);
    throw e;
  });
}

export const api = {
  // 信息与设置
  getAppInfo: () => invoke<AppInfo>("get_app_info"),
  getSettings: () => invoke<AppSettings>("get_settings"),
  saveSettings: (settings: AppSettings) => invoke<AppSettings>("save_settings", { settings }),
  testAgentConnection: (cfg: AgentConfig) => invoke<string>("test_agent_connection", { cfg }),
  secretStatus: () => invoke<SecretStatus>("secret_status"),
  clearWorkspaceSecrets: (workspace_id?: number) => invoke<number>("clear_workspace_secrets", { workspace_id }),
  resetKeystore: () => invoke<void>("reset_keystore"),

  // 项目 / 目录 / 接口
  examplesInfo: () => invoke<ExamplesInfo | null>("examples_info"),
  listProjects: () => invoke<Project[]>("list_projects"),
  saveProject: (project: Project) => invoke<Project>("save_project", { project }),
  setProjectShared: (id: number, shared: SharedParams) => invoke<Project>("set_project_shared", { id, shared }),
  setFolderShared: (id: number, shared: SharedParams) => invoke<Folder>("set_folder_shared", { id, shared }),
  deleteProject: (id: number) => invoke<void>("delete_project", { id }),
  listFolders: (project_id: number) => invoke<Folder[]>("list_folders", { project_id }),
  saveFolder: (folder: Folder) => invoke<Folder>("save_folder", { folder }),
  deleteFolder: (id: number) => invoke<void>("delete_folder", { id }),
  moveFolder: (id: number, project_id: number, parent_id: number) =>
    invoke<void>("move_folder", { id, project_id, parent_id }),
  listApis: (project_id: number) => invoke<ApiDoc[]>("list_apis", { project_id }),
  globalSearch: (keyword: string, status: string) =>
    invoke<GlobalSearchResult>("global_search", { keyword, status: status || null }),
  getApi: (id: number) => invoke<ApiDoc | null>("get_api", { id }),
  saveApi: (api: ApiDoc) => invoke<ApiDoc>("save_api", { api }),
  deleteApi: (id: number) => invoke<void>("delete_api", { id }),

  // 环境
  listEnvironments: () => invoke<Environment[]>("list_environments"),
  saveEnvironment: (env: Environment) => invoke<Environment>("save_environment", { env }),
  deleteEnvironment: (id: number) => invoke<void>("delete_environment", { id }),

  // 请求与历史
  sendRequest: (payload: {
    api_id: number | null;
    project_id: number;
    spec: RequestSpec;
    env_id: number;
    save_history: boolean;
  }) => invoke<ExecuteOutcome>("send_request", { payload }),
  downloadResponse: (payload: {
    api_id: number | null;
    project_id: number;
    spec: RequestSpec;
    env_id: number;
  }) => invoke<DownloadSaved>("download_response", { payload }),
  listHistory: (limit?: number) => invoke<HistoryItem[]>("list_history", { limit: limit ?? null }),
  clearHistory: () => invoke<void>("clear_history"),

  // 自动化测试
  listTestCases: (project_id: number) => invoke<TestCase[]>("list_test_cases", { project_id }),
  saveTestCase: (case_: TestCase) => invoke<TestCase>("save_test_case", { case: case_ }),
  deleteTestCase: (id: number) => invoke<void>("delete_test_case", { id }),
  listTestSuites: (project_id: number) => invoke<TestSuite[]>("list_test_suites", { project_id }),
  saveTestSuite: (suite: TestSuite) => invoke<TestSuite>("save_test_suite", { suite }),
  deleteTestSuite: (id: number) => invoke<void>("delete_test_suite", { id }),
  runTestCase: (case_id: number) => invoke<TestCaseResult>("run_test_case", { case_id }),
  runTestSuite: (suite_id: number) => invoke<SuiteReport>("run_test_suite", { suite_id }),

  // 流程测试
  listFlows: (project_id: number) => invoke<Flow[]>("list_flows", { project_id }),
  saveFlow: (flow: Flow) => invoke<Flow>("save_flow", { flow }),
  deleteFlow: (id: number) => invoke<void>("delete_flow", { id }),
  runFlow: (flow_id: number) => invoke<FlowReport>("run_flow", { flow_id }),

  // Mock
  listMockRules: (project_id: number) => invoke<MockRule[]>("list_mock_rules", { project_id }),
  saveMockRule: (rule: MockRule) => invoke<MockRule>("save_mock_rule", { rule }),
  deleteMockRule: (id: number) => invoke<void>("delete_mock_rule", { id }),
  mockStatus: () => invoke<MockStatus>("mock_status"),
  mockStart: (port?: number) => invoke<MockStatus>("mock_start", { port: port ?? null }),
  mockStop: () => invoke<MockStatus>("mock_stop"),

  // 导入导出 / 代码生成
  importCollection: (project_id: number, format: string, content: string) =>
    invoke<ImportSummary>("import_collection", { project_id, format, content }),
  exportProject: (project_id: number, format: string) => invoke<string>("export_project", { project_id, format }),

  // 接口文档
  generateDocs: (project_id: number, format: string, lang = "zh") => invoke<string>("generate_docs", { project_id, format, lang }),
  exportDocsFile: (project_id: number, format: string, lang = "zh") =>
    invoke<ExportFile>("export_docs_file", { project_id, format, lang }),

  // 分享（导出分享包 / 导入为新项目）
  exportShare: (project_id: number) => invoke<string>("export_share", { project_id }),
  exportShareFile: (project_id: number) => invoke<ExportFile>("export_share_file", { project_id }),
  importShareProject: (content: string, workspace_id: number) =>
    invoke<Project>("import_share_project", { content, workspace_id }),

  // 协作（Git 工作区）
  workspaceList: () => invoke<Workspace[]>("workspace_list"),
  workspaceInit: (path: string, name: string) => invoke<Workspace>("workspace_init", { path, name }),
  workspaceAdd: (path: string) => invoke<Workspace>("workspace_add", { path }),
  workspaceClone: (url: string, path: string) => invoke<Workspace>("workspace_clone", { url, path }),
  workspaceRemove: (id: number) => invoke<void>("workspace_remove", { id }),
  workspaceEnableCollab: (id: number) => invoke<Workspace>("workspace_enable_collab", { id }),
  workspaceStatus: (id: number) => invoke<WorkspaceStatus>("workspace_status", { id }),
  workspaceDiff: (id: number, path: string) => invoke<string>("workspace_diff", { id, path }),
  workspaceCommit: (id: number, message: string) => invoke<string>("workspace_commit", { id, message }),
  workspacePull: (id: number) => invoke<SyncOutcome>("workspace_pull", { id }),
  workspaceMerge: (id: number) => invoke<SyncOutcome>("workspace_merge", { id }),
  workspaceAbortMerge: (id: number) => invoke<void>("workspace_abort_merge", { id }),
  workspacePush: (id: number) => invoke<string>("workspace_push", { id }),
  workspaceResolve: (id: number, path: string, side: string) =>
    invoke<void>("workspace_resolve", { id, path, side }),
  workspaceConflicts: (id: number) => invoke<string[]>("workspace_conflicts", { id }),
  workspaceLog: (id: number, limit?: number) => invoke<CommitEntry[]>("workspace_log", { id, limit: limit ?? null }),
  workspaceRestoreFile: (id: number, path: string) => invoke<void>("workspace_restore_file", { id, path }),
  workspaceReindex: (id: number) => invoke<IndexSummary>("workspace_reindex", { id }),
  workspacePoll: (id: number) => invoke<boolean>("workspace_poll", { id }),
  workspaceVerify: (id: number) => invoke<VerifyReport>("workspace_verify", { id }),
  projectWorkspaceStatus: (project_id: number) => invoke<WorkspaceStatus | null>("project_workspace_status", { project_id }),
  projectWorkspaceMap: () => invoke<ProjectWorkspace[]>("project_workspace_map"),
  activeEnvId: (project_id?: number) => invoke<number>("active_env_id", { project_id: project_id ?? null }),
  setActiveEnv: (project_id: number, env_id: number) => invoke<number>("set_active_env", { project_id, env_id }),

  generateCode: (spec: RequestSpec, vars: KV[], language: string) =>
    invoke<string>("generate_code", { spec, vars, language }),
  parseCurl: (command: string) => invoke<RequestSpec>("parse_curl", { command }),

  // API Agent
  agentChat: (messages: AgentMessage[]) => invoke<AgentReply>("agent_chat", { messages }),
  listAgentModels: (cfg: AgentConfig) => invoke<string[]>("list_agent_models", { cfg }),
  agentApproveTool: (id: string, approved: boolean) => invoke<boolean>("agent_approve_tool", { id, approved }),

  // Cookie 罐（按项目隔离，仅会话内存）
  cookieList: (project_id: number) => invoke<StoredCookie[]>("cookie_list", { project_id }),
  cookieClear: (project_id: number) => invoke<void>("cookie_clear", { project_id }),

  // 压测（Rust 侧并发直发）
  perfRun: (payload: PerfRunPayload) => invoke<PerfReport>("perf_run", { payload }),
  perfStop: (run_id: number) => invoke<boolean>("perf_stop", { run_id }),

  // 关于 / 许可
  aboutInfo: () => invoke<AboutInfo>("about_info"),
  licenseText: () => invoke<string>("license_text"),
  // 打开应用自己的受控目录（data = 数据目录根，exports = 数据目录下的导出子目录）
  openAppFolder: (kind: "data" | "exports" | "logs") => invoke<void>("open_app_folder", { kind }),

  // 在线更新
  updateStatus: () => invoke<UpdateStatus>("update_status"),
  updateConfigGet: () => invoke<UpdateConfig>("update_config_get"),
  updateConfigSet: (config: UpdateConfig) => invoke<UpdateConfig>("update_config_set", { config }),
  updateCheck: () => invoke<UpdateStatus>("update_check"),
  updateDownload: () => invoke<UpdateStatus>("update_download"),
  updateInstall: () => invoke<void>("update_install"),

  // 回收站
  listTrash: (project_id: number) => invoke<TrashItem[]>("list_trash", { project_id }),
  restoreApi: (id: number) => invoke<void>("restore_api", { id }),
  purgeApi: (id: number) => invoke<void>("purge_api", { id }),
  emptyTrash: (project_id: number) => invoke<number>("empty_trash", { project_id }),

  // 窗口关闭行为与系统托盘
  logEvent: (level: "info" | "warn" | "error", target: string, message: string) => logEvent(level, target, message),
  closeActionGet: () => invoke<CloseAction>("close_action_get"),
  closeActionSet: (action: CloseAction) => invoke<CloseAction>("close_action_set", { action }),
  closeDecision: (action: CloseAction, remember: boolean) => invoke<void>("close_decision", { action, remember }),
};
