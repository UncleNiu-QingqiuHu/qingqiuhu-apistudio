import { defineStore } from "pinia";
import { computed, ref } from "vue";
import { api } from "../api";
import { t } from "../i18n";
import {
  AGENT_MODELS_KEY,
  cloneShared,
  defaultSettings,
  emptyAuth,
  emptyShared,
  emptySpec,
  errText,
  loadAgentModelCache,
  normalizeAgentBase,
  pickSpec,
  type AgentModelCache,
  type ProjectTree,
} from "./helpers";
import { createCatalogSlice } from "./catalogSlice";
import { createTabSlice } from "./tabSlice";
import type {
  ApiDoc,
  AppInfo,
  AppSettings,
  Environment,
  ExamplesInfo,
  Folder,
  HistoryItem,
  KV,
  MockStatus,
  Project,
  RequestTabState,
  RespTabKey,
  SharedParams,
  TestResult,
  ViewKey,
} from "../types";

export { emptyShared, emptyAuth, cloneShared, emptySpec, pickSpec, errText, normalizeAgentBase, defaultSettings };
export type { ProjectTree };

let toastId = 0;

export const useAppStore = defineStore("app", () => {
  const projects = ref<Project[]>([]);
  const folders = ref<Folder[]>([]);
  const apis = ref<ApiDoc[]>([]);
  // 全部项目的目录 / 接口快照，置顶示例接口在切换项目后仍能取到示例清单；当前项目的清单以 folders / apis 为准
  const trees = ref<Record<number, ProjectTree>>({});
  // 置顶示例接口目录（{ project_id, folder_id }），不存在时为 null
  const examples = ref<ExamplesInfo | null>(null);
  const environments = ref<Environment[]>([]);
  const activeProjectId = ref(0);
  const activeEnvId = ref(0);
  const globalVars = ref<KV[]>([]);
  const settings = ref<AppSettings>(defaultSettings());
  const agentModelCache = ref<AgentModelCache>(loadAgentModelCache());
  const appInfo = ref<AppInfo | null>(null);
  const history = ref<HistoryItem[]>([]);
  const tabs = ref<RequestTabState[]>([]);
  const activeTabKey = ref("");
  // 接口树接口行的右键菜单：记录目标接口与鼠标位置，菜单组件全局挂载在 App
  const apiMenu = ref<{ api: ApiDoc; x: number; y: number } | null>(null);
  // 接口树目录行的右键菜单：与接口右键菜单互斥展示
  const folderMenu = ref<{ folder: Folder; x: number; y: number } | null>(null);
  const currentView = ref<ViewKey>("workbench");
  const mockStatus = ref<MockStatus>({ running: false, port: 3658, url: "", rule_count: 0, logs: [] });
  const toast = ref<{ text: string; kind: "info" | "ok" | "warn" | "err"; id: number } | null>(null);
  const dialog = ref<{
    open: boolean;
    kind: "confirm" | "prompt";
    title: string;
    message: string;
    value: string;
    resolver: ((v: string | null) => void) | null;
  }>({ open: false, kind: "confirm", title: "", message: "", value: "", resolver: null });
  // 项目 / 目录统一参数编辑弹窗的目标与当前配置
  const sharedDialog = ref<{ kind: "project" | "folder"; id: number; name: string; shared: SharedParams } | null>(null);
  // 项目编辑弹窗：重命名、统一参数与删除集中在一处
  const projectEdit = ref<{ id: number; name: string; shared: SharedParams } | null>(null);

  let toastTimer: number | undefined;

  const activeEnv = computed<Environment | null>(
    () => environments.value.find((e) => e.id === activeEnvId.value) ?? environments.value[0] ?? null,
  );
  const activeTab = computed<RequestTabState | null>(
    () => tabs.value.find((t) => t.key === activeTabKey.value) ?? null,
  );
  const activeProject = computed<Project | null>(
    () => projects.value.find((p) => p.id === activeProjectId.value) ?? null,
  );
  // 仅当缓存的模型列表与当前配置的 Base URL 一致时才生效，避免换端点后展示旧端点的模型
  const agentModels = computed<string[]>(() => {
    const base = normalizeAgentBase(settings.value.agent.base_url || "");
    return base && base === agentModelCache.value.base ? agentModelCache.value.models : [];
  });
  const mergedVars = computed<KV[]>(() => {
    const map = new Map<string, string>();
    const push = (list: KV[] | undefined) => {
      for (const kv of list ?? []) {
        if (kv.enabled && kv.key.trim()) map.set(kv.key.trim(), kv.value);
      }
    };
    push(globalVars.value);
    push(activeEnv.value?.vars);
    return [...map.entries()].map(([key, value]) => ({ key, value, enabled: true }));
  });

  function openProjectEdit(project: Project) {
    projectEdit.value = { id: project.id, name: project.name, shared: cloneShared(project.shared) };
  }

  function closeProjectEdit() {
    projectEdit.value = null;
  }

  function openFolderShared(folder: Folder) {
    sharedDialog.value = {
      kind: "folder",
      id: folder.id,
      name: folder.name,
      shared: cloneShared(folder.shared),
    };
  }

  function closeSharedDialog() {
    sharedDialog.value = null;
  }

  // 统一参数保存后同步本地快照，避免重新拉取整棵树
  function applyProjectShared(updated: Project) {
    projects.value = projects.value.map((p) => (p.id === updated.id ? updated : p));
  }

  function applyFolderShared(updated: Folder) {
    folders.value = folders.value.map((f) => (f.id === updated.id ? updated : f));
    const tree = trees.value[updated.project_id];
    if (tree) {
      trees.value = {
        ...trees.value,
        [updated.project_id]: { ...tree, folders: tree.folders.map((f) => (f.id === updated.id ? updated : f)) },
      };
    }
  }

  function notify(text: string, kind: "info" | "ok" | "warn" | "err" = "info") {
    toast.value = { text, kind, id: ++toastId };
    if (toastTimer) window.clearTimeout(toastTimer);
    toastTimer = window.setTimeout(() => {
      toast.value = null;
    }, kind === "err" ? 6000 : 3000);
  }

  /** 覆盖前把仍挂着的旧对话框 resolver 以 null 回调：并发叠加时前一个 Promise 以「取消」落地，不再永久挂起。 */
  function settlePendingDialog() {
    dialog.value.resolver?.(null);
  }

  function askConfirm(message: string, title = t("store.confirmTitle")): Promise<boolean> {
    return new Promise((resolve) => {
      settlePendingDialog();
      dialog.value = {
        open: true,
        kind: "confirm",
        title,
        message,
        value: "",
        resolver: (v) => resolve(v === "yes"),
      };
    });
  }

  function askText(title: string, message: string, defaultValue = ""): Promise<string | null> {
    return new Promise((resolve) => {
      settlePendingDialog();
      dialog.value = { open: true, kind: "prompt", title, message, value: defaultValue, resolver: resolve };
    });
  }

  function resolveDialog(v: string | null) {
    const r = dialog.value.resolver;
    dialog.value = { ...dialog.value, open: false, resolver: null };
    r?.(v);
  }

  function setAgentModels(baseUrl: string, models: string[]) {
    agentModelCache.value = { base: normalizeAgentBase(baseUrl), models: models.filter((m) => !!m.trim()) };
    try {
      localStorage.setItem(AGENT_MODELS_KEY, JSON.stringify(agentModelCache.value));
    } catch {
      /* 本地缓存写入失败只影响下次启动时的回显，不影响当前会话 */
    }
  }

  async function saveSettings(next: AppSettings) {
    settings.value = await api.saveSettings(next);
    globalVars.value = settings.value.global_vars;
    activeEnvId.value = settings.value.active_env_id || activeEnvId.value;
    return settings.value;
  }

  async function selectEnv(id: number) {
    activeEnvId.value = id;
    try {
      await api.setActiveEnv(activeProjectId.value, id);
      await saveSettings({ ...settings.value, active_env_id: id });
    } catch {
      /* 忽略持久化失败 */
    }
  }

  async function refreshEnvironments() {
    environments.value = await api.listEnvironments();
    if (!environments.value.some((e) => e.id === activeEnvId.value)) {
      activeEnvId.value = environments.value[0]?.id ?? 0;
    }
  }

  async function refreshAfterRun() {
    const [envs, st] = await Promise.all([api.listEnvironments(), api.getSettings()]);
    environments.value = envs;
    settings.value = st;
    globalVars.value = st.global_vars;
    void loadHistory();
  }

  async function loadHistory() {
    try {
      history.value = await api.listHistory(200);
    } catch {
      /* 历史加载失败不阻塞主流程 */
    }
  }

  async function clearHistory() {
    const ok = await askConfirm(t("store.clearHistoryConfirm"), t("store.clearHistoryTitle"));
    if (!ok) return;
    await api.clearHistory();
    history.value = [];
    notify(t("store.historyCleared"), "warn");
  }

  function setActiveEnv(id: number) {
    void selectEnv(id);
  }

  /** 同步项目所属工作区的激活环境：克隆或首次打开工作区时由后端补选第一个环境并持久化。 */
  async function syncActiveEnv() {
    if (!activeProjectId.value) return;
    try {
      const id = await api.activeEnvId(activeProjectId.value);
      if (id && id !== activeEnvId.value) activeEnvId.value = id;
    } catch {
      /* 后端解析失败时保持当前激活环境 */
    }
  }

  const catalog = createCatalogSlice({
    projects,
    folders,
    apis,
    trees,
    examples,
    activeProjectId,
    tabs,
    activeTabKey,
    settings,
    askConfirm,
    notify,
    saveSettings,
    syncActiveEnv,
  });

  const tabOps = createTabSlice({
    tabs,
    activeTabKey,
    currentView,
    activeProjectId,
    activeEnvId,
    projects,
    selectProject: catalog.selectProject,
    reloadTreeFor: catalog.reloadTreeFor,
    refreshAfterRun,
    loadHistory,
    askConfirm,
    notify,
  });

  async function bootstrap() {
    try {
      const [info, st, list, envs, mock, ex] = await Promise.all([
        api.getAppInfo(),
        api.getSettings(),
        api.listProjects(),
        api.listEnvironments(),
        api.mockStatus(),
        api.examplesInfo(),
      ]);
      appInfo.value = info;
      settings.value = st;
      globalVars.value = st.global_vars;
      projects.value = list;
      environments.value = envs;
      mockStatus.value = mock;
      examples.value = ex;
      activeEnvId.value = envs.some((e) => e.id === st.active_env_id) ? st.active_env_id : (envs[0]?.id ?? 0);
      // 只加载当前项目的接口树，其它项目在切换、打开标签页或搜索命中时按需拉取
      const pid = list.some((p) => p.id === st.last_project_id) ? st.last_project_id : (list[0]?.id ?? 0);
      if (pid) await catalog.selectProject(pid);
      await catalog.ensureExampleTree();
      await loadHistory();
    } catch (e) {
      notify(t("store.initFailed", { err: errText(e) }), "err");
    }
  }

  function openApiMenu(apiDoc: ApiDoc, x: number, y: number) {
    folderMenu.value = null;
    apiMenu.value = { api: apiDoc, x, y };
  }

  function closeApiMenu() {
    apiMenu.value = null;
  }

  function openFolderMenu(folder: Folder, x: number, y: number) {
    apiMenu.value = null;
    folderMenu.value = { folder, x, y };
  }

  function closeFolderMenu() {
    folderMenu.value = null;
  }

  function goto(view: ViewKey) {
    currentView.value = view;
  }

  function setResponseTab(tab: RequestTabState, rt: RespTabKey) {
    tab.respTab = rt;
  }

  function countTests(tests: TestResult[]): { passed: number; failed: number } {
    let passed = 0;
    let failed = 0;
    for (const t of tests) t.passed ? passed++ : failed++;
    return { passed, failed };
  }

  return {
    // state
    projects,
    folders,
    apis,
    trees,
    examples,
    environments,
    activeProjectId,
    activeEnvId,
    globalVars,
    settings,
    appInfo,
    history,
    tabs,
    activeTabKey,
    apiMenu,
    folderMenu,
    currentView,
    mockStatus,
    toast,
    dialog,
    sharedDialog,
    projectEdit,
    // getters
    activeEnv,
    activeTab,
    activeProject,
    mergedVars,
    agentModels,
    agentModelCache,
    // 提示与弹窗
    notify,
    openProjectEdit,
    closeProjectEdit,
    openFolderShared,
    closeSharedDialog,
    applyProjectShared,
    applyFolderShared,
    askConfirm,
    askText,
    resolveDialog,
    // 设置、环境、历史
    bootstrap,
    refreshEnvironments,
    refreshAfterRun,
    saveSettings,
    setAgentModels,
    selectEnv,
    setActiveEnv,
    syncActiveEnv,
    loadHistory,
    clearHistory,
    openApiMenu,
    closeApiMenu,
    openFolderMenu,
    closeFolderMenu,
    goto,
    setResponseTab,
    countTests,
    // 接口树与项目切片
    ...catalog,
    // 标签页切片
    ...tabOps,
  };
});
