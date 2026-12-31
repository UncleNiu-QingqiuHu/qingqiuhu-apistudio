// 后端命令的统一封装。所有命令参数均为 snake_case（Rust 侧标注 rename_all = "snake_case"）。

import { invoke } from "@tauri-apps/api/core";
import type {
  AboutInfo,
  AgentConfig,
  ChangeLogEntry,
  AgentMessage,
  AgentReply,
  ApiDoc,
  CloseAction,
  AppInfo,
  AppSettings,
  DownloadSaved,
  Environment,
  ExamplesInfo,
  ExecuteOutcome,
  ExportFile,
  Flow,
  FlowReport,
  Folder,
  HistoryItem,
  ImportSummary,
  MergePlan,
  MergeResult,
  MockRule,
  MockStatus,
  Project,
  RequestSpec,
  SharedParams,
  SuiteReport,
  TestCase,
  TestCaseResult,
  TestSuite,
  TrashItem,
  UpdateConfig,
  UpdateStatus,
  KV,
} from "./types";

export const api = {
  // 信息与设置
  getAppInfo: () => invoke<AppInfo>("get_app_info"),
  getSettings: () => invoke<AppSettings>("get_settings"),
  saveSettings: (settings: AppSettings) => invoke<AppSettings>("save_settings", { settings }),
  testAgentConnection: (cfg: AgentConfig) => invoke<string>("test_agent_connection", { cfg }),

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
  generateDocs: (project_id: number, format: string) => invoke<string>("generate_docs", { project_id, format }),
  exportDocsFile: (project_id: number, format: string) =>
    invoke<ExportFile>("export_docs_file", { project_id, format }),

  // 协作（本地文件级）
  exportShare: (project_id: number) => invoke<string>("export_share", { project_id }),
  exportShareFile: (project_id: number) => invoke<ExportFile>("export_share_file", { project_id }),
  previewMerge: (project_id: number, content: string) =>
    invoke<MergePlan>("preview_merge", { project_id, content }),
  applyMerge: (project_id: number, content: string, strategy: string) =>
    invoke<MergeResult>("apply_merge", { project_id, content, strategy }),
  listChangelog: (project_id: number, limit?: number) =>
    invoke<ChangeLogEntry[]>("list_changelog", { project_id, limit }),
  clearChangelog: (project_id: number) => invoke<void>("clear_changelog", { project_id }),
  generateCode: (spec: RequestSpec, vars: KV[], language: string) =>
    invoke<string>("generate_code", { spec, vars, language }),
  parseCurl: (command: string) => invoke<RequestSpec>("parse_curl", { command }),

  // API Agent
  agentChat: (messages: AgentMessage[]) => invoke<AgentReply>("agent_chat", { messages }),
  listAgentModels: (cfg: AgentConfig) => invoke<string[]>("list_agent_models", { cfg }),

  // 关于 / 许可
  aboutInfo: () => invoke<AboutInfo>("about_info"),
  licenseText: () => invoke<string>("license_text"),
  // 打开应用自己的受控目录（data = 数据目录根，exports = 数据目录下的导出子目录）
  openAppFolder: (kind: "data" | "exports") => invoke<void>("open_app_folder", { kind }),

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
  closeActionGet: () => invoke<CloseAction>("close_action_get"),
  closeActionSet: (action: CloseAction) => invoke<CloseAction>("close_action_set", { action }),
  closeDecision: (action: CloseAction, remember: boolean) => invoke<void>("close_decision", { action, remember }),
};
