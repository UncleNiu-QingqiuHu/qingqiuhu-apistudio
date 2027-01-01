import { defineStore } from "pinia";
import { computed, ref } from "vue";
import { api } from "../api";
import { t } from "../i18n";
import { deepClone } from "../utils";
import type {
  ApiDoc,
  AppInfo,
  AppSettings,
  Environment,
  ExamplesInfo,
  ExecuteOutcome,
  Folder,
  HistoryItem,
  KV,
  MockStatus,
  Project,
  RequestSpec,
  RequestTabState,
  RespTabKey,
  SharedParams,
  TestResult,
  ViewKey,
} from "../types";

let tabSeq = 0;
let toastId = 0;

const AGENT_MODELS_KEY = "apistudio.agentModels";

export function normalizeAgentBase(url: string): string {
  return url.trim().replace(/\/+$/, "");
}

interface AgentModelCache {
  base: string;
  models: string[];
}

// 模型列表按 Base URL 缓存：用户在某端点刷新过模型后，对话框的模型下拉只列这些真实模型
function loadAgentModelCache(): AgentModelCache {
  try {
    const raw = JSON.parse(localStorage.getItem(AGENT_MODELS_KEY) || "null") as Partial<AgentModelCache> | null;
    if (raw && typeof raw.base === "string" && Array.isArray(raw.models)) {
      return { base: normalizeAgentBase(raw.base), models: raw.models.filter((m): m is string => typeof m === "string" && !!m.trim()) };
    }
  } catch {
    /* 本地缓存损坏时按空列表处理 */
  }
  return { base: "", models: [] };
}

export function emptyShared(): SharedParams {
  return { headers: [], query: [], cookies: [], auth: emptyAuth() };
}

export function emptyAuth() {
  return {
    auth_type: "none",
    bearer_token: "",
    basic_username: "",
    basic_password: "",
    api_key_name: "",
    api_key_value: "",
    api_key_in: "header",
    oauth2_token: "",
    oauth2_header_prefix: "Bearer",
    oauth2_add_to: "header",
    oauth2_query_name: "",
  };
}

/** 深拷贝统一参数并把缺失的认证补成默认 No Auth，避免编辑草稿直接改到 store 中的原对象。 */
export function cloneShared(shared?: SharedParams): SharedParams {
  const s = shared ?? emptyShared();
  return {
    headers: deepClone(s.headers ?? []),
    query: deepClone(s.query ?? []),
    cookies: deepClone(s.cookies ?? []),
    auth: deepClone(s.auth ?? emptyAuth()),
  };
}

export function emptySpec(): RequestSpec {
  return {
    method: "GET",
    url: "",
    http_version: "http1.1",
    query: [],
    headers: [],
    cookies: [],
    auth: emptyAuth(),
    body_type: "none",
    body: "",
    form_data: [],
    urlencoded: [],
    pre_script: "",
    post_script: "",
    assertions: [],
  };
}

export function pickSpec(apiDoc: ApiDoc): RequestSpec {
  return {
    method: apiDoc.method || "GET",
    url: apiDoc.url || "",
    http_version: apiDoc.http_version || "http1.1",
    query: deepClone(apiDoc.query ?? []),
    headers: deepClone(apiDoc.headers ?? []),
    cookies: deepClone(apiDoc.cookies ?? []),
    auth: { ...emptyAuth(), ...(apiDoc.auth ?? {}) },
    body_type: apiDoc.body_type || "none",
    body: apiDoc.body ?? "",
    form_data: deepClone(apiDoc.form_data ?? []),
    urlencoded: deepClone(apiDoc.urlencoded ?? []),
    pre_script: apiDoc.pre_script ?? "",
    post_script: apiDoc.post_script ?? "",
    assertions: deepClone(apiDoc.assertions ?? []),
  };
}

function defaultSettings(): AppSettings {
  return {
    verify_tls: true,
    follow_redirects: true,
    timeout_ms: 60000,
    history_limit: 500,
    active_env_id: 0,
    last_project_id: 0,
    global_vars: [],
    agent: {
      base_url: "https://api.deepseek.com",
      api_key: "",
      model: "deepseek-flash",
      max_steps: 8,
      reasoning_effort: "medium",
      context_tokens: 600000,
      confirm_writes: true,
    },
    mock_port: 3658,
    mcp_expose_secrets: false,
    settings_warning: "",
  };
}

export function errText(e: unknown): string {
  if (typeof e === "string") return e;
  if (e instanceof Error) return e.message;
  try {
    return JSON.stringify(e);
  } catch {
    return String(e);
  }
}

/** 单个项目的接口树快照：置顶示例分组跨项目取数时使用。 */
export interface ProjectTree {
  folders: Folder[];
  apis: ApiDoc[];
}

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
      if (pid) await selectProject(pid);
      await ensureExampleTree();
      await loadHistory();
    } catch (e) {
      notify(t("store.initFailed", { err: errText(e) }), "err");
    }
  }

  async function fetchTree(projectId: number): Promise<ProjectTree> {
    const [f, a] = await Promise.all([api.listFolders(projectId), api.listApis(projectId)]);
    return { folders: f, apis: a };
  }

  /** 按需加载某个项目的接口树：已有缓存直接复用，未缓存才请求后端。 */
  async function ensureTree(projectId: number) {
    if (!projectId || trees.value[projectId]) return;
    await reloadTreeFor(projectId);
  }

  /** 置顶示例接口挂在所属项目的树快照下：当前项目不是示例项目时补拉该树，保证示例分组可见。 */
  async function ensureExampleTree() {
    const pid = examples.value?.project_id;
    if (pid && pid !== activeProjectId.value) await ensureTree(pid);
  }

  /** 重新拉取单个项目的接口树；若该项目正是当前激活项目，同步刷新 folders / apis。 */
  async function reloadTreeFor(projectId: number) {
    if (!projectId) return;
    const tree = await fetchTree(projectId);
    trees.value = { ...trees.value, [projectId]: tree };
    if (projectId === activeProjectId.value) {
      folders.value = tree.folders;
      apis.value = tree.apis;
    }
  }

  async function refreshExamples() {
    try {
      examples.value = await api.examplesInfo();
    } catch {
      /* 示例元数据读取失败不阻塞主流程 */
    }
    await ensureExampleTree();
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

  async function selectProject(id: number) {
    activeProjectId.value = id;
    await reloadTreeFor(id);
    if (settings.value.last_project_id !== id) {
      try {
        await saveSettings({ ...settings.value, last_project_id: id });
      } catch {
        /* 忽略持久化失败，不阻塞界面 */
      }
    }
    await syncActiveEnv();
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

  async function reloadProjects(preferId?: number) {
    projects.value = await api.listProjects();
    // 项目列表刷新可能来自协作同步或示例重置，已有树缓存可能过期，全部丢弃后只重拉目标项目
    trees.value = {};
    const target = preferId ?? (projects.value.some((p) => p.id === activeProjectId.value) ? activeProjectId.value : projects.value[0]?.id);
    if (target) {
      await selectProject(target);
    } else {
      activeProjectId.value = 0;
      folders.value = [];
      apis.value = [];
    }
    await refreshExamples();
    // 已打开的跨项目标签页仍要各自项目的目录树做参数继承与目录选择，按需要补拉（数量受已打开标签页限制）
    const tabProjects = new Set<number>();
    for (const tab of tabs.value) {
      if (tab.project_id && tab.project_id !== activeProjectId.value) tabProjects.add(tab.project_id);
    }
    await Promise.all([...tabProjects].map((pid) => ensureTree(pid)));
  }

  async function reloadTree() {
    if (!activeProjectId.value) {
      folders.value = [];
      apis.value = [];
      return;
    }
    await reloadTreeFor(activeProjectId.value);
  }

  async function createProject(name: string) {
    const p = await api.saveProject({ id: 0, name, description: "", created_at: "", updated_at: "" });
    await reloadProjects(p.id);
    notify(t("store.created", { name: p.name }), "ok");
  }

  async function renameProject(id: number, name: string) {
    const p = projects.value.find((x) => x.id === id);
    if (!p) return;
    await api.saveProject({ ...p, name });
    await reloadProjects(id);
  }

  // 编辑弹窗保存：同一次提交里改名并写入统一参数，成功后用服务端返回的项目替换本地快照
  async function saveProjectEdit(id: number, name: string, shared: SharedParams) {
    const p = projects.value.find((x) => x.id === id);
    if (!p) throw new Error(t("store.needProject"));
    const trimmed = name.trim();
    if (!trimmed) throw new Error(t("projectEdit.needName"));
    if (trimmed !== p.name) await api.saveProject({ ...p, name: trimmed });
    const updated = await api.setProjectShared(id, shared);
    projects.value = projects.value.map((x) => (x.id === id ? updated : x));
  }

  async function deleteProject(id: number) {
    const p = projects.value.find((x) => x.id === id);
    const ok = await askConfirm(t("store.deleteProjectConfirm", { name: p?.name ?? id }), t("store.deleteProjectTitle"));
    if (!ok) return;
    await api.deleteProject(id);
    if (activeProjectId.value === id) {
      activeProjectId.value = 0;
      tabs.value = tabs.value.filter((t) => t.project_id !== id);
      activeTabKey.value = tabs.value[0]?.key ?? "";
    }
    const nextTrees = { ...trees.value };
    delete nextTrees[id];
    trees.value = nextTrees;
    await reloadProjects();
    notify(t("store.projectDeleted"), "warn");
  }

  async function createFolder(projectId: number, parentId: number, name: string) {
    const saved = await api.saveFolder({
      id: 0,
      project_id: projectId || activeProjectId.value,
      parent_id: parentId,
      name,
      sort_order: 0,
      created_at: "",
      updated_at: "",
    });
    await reloadTreeFor(saved.project_id || projectId || activeProjectId.value);
    return saved;
  }

  async function renameFolder(folder: Folder, name: string) {
    await api.saveFolder({ ...folder, name });
    await reloadTreeFor(folder.project_id);
  }

  async function setFolderColor(folder: Folder, color: string) {
    await api.saveFolder({ ...folder, color });
    await reloadTreeFor(folder.project_id);
  }

  async function deleteFolder(folder: Folder) {
    const ok = await askConfirm(t("store.deleteFolderConfirm"), t("store.deleteFolderTitle"));
    if (!ok) return;
    const projectId = folder.project_id || activeProjectId.value;
    // 记录即将被删除的接口 id，清理对应标签页的关联
    const tree = trees.value[projectId];
    const list = tree?.folders ?? (projectId === activeProjectId.value ? folders.value : []);
    const doomed = collectFolderIds(folder.id, list);
    const allApis = tree?.apis ?? (projectId === activeProjectId.value ? apis.value : []);
    const doomedApis = new Set(allApis.filter((a) => doomed.includes(a.folder_id)).map((a) => a.id));
    await api.deleteFolder(folder.id);
    for (const t of tabs.value) {
      if (t.api_id && doomedApis.has(t.api_id)) t.api_id = null;
    }
    await reloadTreeFor(projectId);
    notify(t("store.folderDeleted"), "warn");
  }

  function collectFolderIds(rootId: number, list: Folder[]): number[] {
    const ids = [rootId];
    for (let i = 0; i < ids.length; i++) {
      for (const f of list) if (f.parent_id === ids[i]) ids.push(f.id);
    }
    return ids;
  }

  async function deleteApi(apiDoc: ApiDoc) {
    const ok = await askConfirm(t("store.deleteApiConfirm", { name: apiDoc.name }), t("store.deleteApiTitle"));
    if (!ok) return;
    await api.deleteApi(apiDoc.id);
    for (const t of tabs.value) if (t.api_id === apiDoc.id) t.api_id = null;
    await reloadTreeFor(apiDoc.project_id || activeProjectId.value);
    notify(t("store.apiDeleted"), "warn");
  }

  function createTab(init?: {
    apiDoc?: ApiDoc;
    folderId?: number;
    prefill?: Partial<RequestSpec>;
    name?: string;
    projectId?: number;
  }): RequestTabState {
    const spec = init?.apiDoc ? pickSpec(init.apiDoc) : emptySpec();
    if (init?.prefill) Object.assign(spec, init.prefill);
    const tab: RequestTabState = {
      key: `t${++tabSeq}`,
      api_id: init?.apiDoc?.id ?? null,
      project_id: init?.apiDoc?.project_id ?? init?.projectId ?? activeProjectId.value,
      folder_id: init?.apiDoc?.folder_id ?? init?.folderId ?? 0,
      name: init?.apiDoc?.name ?? init?.name ?? t("common.unnamedApi"),
      description: init?.apiDoc?.description ?? "",
      status: init?.apiDoc?.status || "developing",
      mode: "debug",
      spec,
      dirty: !init?.apiDoc,
      sending: false,
      outcome: null,
      sendError: "",
      reqTab: "params",
      respTab: "body",
      respView: "pretty",
    };
    tabs.value.push(tab);
    activeTabKey.value = tab.key;
    currentView.value = "workbench";
    return tabs.value[tabs.value.length - 1];
  }

  async function openApi(apiDoc: ApiDoc) {
    // 打开其它项目的接口时先切换为当前项目，保证环境、测试与 Mock 等上下文一致
    if (apiDoc.project_id && apiDoc.project_id !== activeProjectId.value && projects.value.some((p) => p.id === apiDoc.project_id)) {
      await selectProject(apiDoc.project_id);
    }
    const existing = tabs.value.find((t) => t.api_id === apiDoc.id);
    if (existing) {
      activeTabKey.value = existing.key;
      currentView.value = "workbench";
      if (!existing.dirty) {
        existing.spec = pickSpec(apiDoc);
        existing.name = apiDoc.name;
        existing.description = apiDoc.description;
        existing.status = apiDoc.status || "developing";
        existing.folder_id = apiDoc.folder_id;
      }
      return;
    }
    createTab({ apiDoc });
  }

  async function openHistoryItem(item: HistoryItem) {
    if (item.api_id) {
      try {
        const doc = await api.getApi(item.api_id);
        if (doc) {
          await openApi(doc);
          return;
        }
      } catch {
        /* 接口已删除则按临时请求打开 */
      }
    }
    createTab({ name: item.name || t("history.historyRequest"), prefill: { method: item.method, url: item.url } });
  }

  /** 切换到指定标签页；标签属于其它项目时同步切换项目，保证环境与接口树上下文一致。 */
  async function activateTab(key: string) {
    const tab = tabs.value.find((x) => x.key === key);
    if (!tab) return;
    activeTabKey.value = key;
    currentView.value = "workbench";
    if (tab.project_id && tab.project_id !== activeProjectId.value && projects.value.some((p) => p.id === tab.project_id)) {
      await selectProject(tab.project_id);
    }
  }

  function closeTab(key: string) {
    const idx = tabs.value.findIndex((t) => t.key === key);
    if (idx < 0) return;
    tabs.value.splice(idx, 1);
    if (activeTabKey.value === key) {
      activeTabKey.value = tabs.value[idx]?.key ?? tabs.value[idx - 1]?.key ?? "";
    }
  }

  async function closeTabGuarded(key: string) {
    const tab = tabs.value.find((t) => t.key === key);
    if (!tab) return;
    if (tab.dirty) {
      const ok = await askConfirm(t("store.closeTabConfirm", { name: tab.name }), t("store.closeTabTitle"));
      if (!ok) return;
    }
    closeTab(key);
  }

  /** 克隆标签：复制请求定义、描述、状态与当前模式，作为未保存的新标签打开。 */
  function cloneTab(key: string): RequestTabState | null {
    const src = tabs.value.find((t) => t.key === key);
    if (!src) return null;
    const copy = createTab({
      name: t("tabctx.cloneName", { name: src.name }),
      folderId: src.folder_id,
      projectId: src.project_id,
      prefill: deepClone(src.spec),
    });
    copy.description = src.description;
    copy.status = src.status;
    copy.mode = src.mode;
    return copy;
  }

  /** 关闭所有标签；force=false 时若存在未保存标签先二次确认。 */
  async function closeAllTabs(force = false) {
    if (!tabs.value.length) return;
    const dirtyCount = tabs.value.filter((t) => t.dirty).length;
    if (!force && dirtyCount > 0) {
      const ok = await askConfirm(t("tabctx.closeAllConfirm", { n: dirtyCount }), t("store.closeTabTitle"));
      if (!ok) return;
    }
    tabs.value = [];
    activeTabKey.value = "";
  }

  /** 关闭除指定标签外的其他标签；force=false 时若其他标签存在未保存更改先二次确认。 */
  async function closeOtherTabs(key: string, force = false) {
    const keep = tabs.value.find((t) => t.key === key);
    if (!keep) return;
    const others = tabs.value.filter((t) => t.key !== key);
    if (!others.length) return;
    const dirtyCount = others.filter((t) => t.dirty).length;
    if (!force && dirtyCount > 0) {
      const ok = await askConfirm(t("tabctx.closeOthersConfirm", { n: dirtyCount }), t("store.closeTabTitle"));
      if (!ok) return;
    }
    tabs.value = tabs.value.filter((t) => t.key === key);
    activeTabKey.value = keep.key;
    currentView.value = "workbench";
    if (keep.project_id && keep.project_id !== activeProjectId.value && projects.value.some((p) => p.id === keep.project_id)) {
      await selectProject(keep.project_id);
    }
  }

  /** 保存所有存在未保存更改的标签，保存完成后统一刷新所属项目的接口树。 */
  async function saveAllTabs() {
    const dirty = tabs.value.filter((t) => t.dirty);
    if (!dirty.length) {
      notify(t("tabctx.nothingToSave"), "info");
      return;
    }
    let savedCount = 0;
    const touchedProjects = new Set<number>();
    for (const tab of dirty) {
      try {
        const doc: ApiDoc = {
          ...deepClone(tab.spec),
          id: tab.api_id ?? 0,
          project_id: tab.project_id || activeProjectId.value,
          folder_id: tab.folder_id,
          name: tab.name.trim() || t("common.unnamedApi"),
          description: tab.description,
          status: tab.status || "developing",
          sort_order: 0,
          created_at: "",
          updated_at: "",
        };
        const saved = await api.saveApi(doc);
        tab.api_id = saved.id;
        tab.name = saved.name;
        tab.status = saved.status || "developing";
        tab.folder_id = saved.folder_id;
        tab.project_id = saved.project_id;
        tab.dirty = false;
        touchedProjects.add(saved.project_id);
        savedCount++;
      } catch (e) {
        notify(t("store.saveFailed", { err: errText(e) }), "err");
      }
    }
    for (const pid of touchedProjects) await reloadTreeFor(pid);
    if (savedCount > 0) notify(t("tabctx.savedAll", { n: savedCount }), "ok");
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

  function touch(tab: RequestTabState) {
    tab.dirty = true;
  }

  async function saveTab(tab: RequestTabState): Promise<boolean> {
    try {
      const doc: ApiDoc = {
        ...deepClone(tab.spec),
        id: tab.api_id ?? 0,
        project_id: tab.project_id || activeProjectId.value,
        folder_id: tab.folder_id,
        name: tab.name.trim() || t("common.unnamedApi"),
        description: tab.description,
        status: tab.status || "developing",
        sort_order: 0,
        created_at: "",
        updated_at: "",
      };
      const saved = await api.saveApi(doc);
      tab.api_id = saved.id;
      tab.name = saved.name;
      tab.status = saved.status || "developing";
      tab.folder_id = saved.folder_id;
      tab.project_id = saved.project_id;
      tab.dirty = false;
      await reloadTreeFor(tab.project_id || activeProjectId.value);
      notify(t("store.saved"), "ok");
      return true;
    } catch (e) {
      notify(t("store.saveFailed", { err: errText(e) }), "err");
      return false;
    }
  }

  async function sendTab(tab: RequestTabState) {
    if (tab.sending) return;
    tab.sending = true;
    tab.sendError = "";
    try {
      const outcome: ExecuteOutcome = await api.sendRequest({
        api_id: tab.api_id,
        project_id: tab.project_id || activeProjectId.value,
        spec: deepClone(tab.spec),
        env_id: activeEnvId.value,
        save_history: true,
      });
      tab.outcome = outcome;
      tab.respTab = "body";
      const hasUpdates =
        outcome.env_updates.length > 0 ||
        outcome.env_removals.length > 0 ||
        outcome.global_updates.length > 0 ||
        outcome.global_removals.length > 0;
      if (hasUpdates) await refreshAfterRun();
      else void loadHistory();
    } catch (e) {
      tab.sendError = errText(e);
      tab.outcome = null;
      notify(tab.sendError, "err");
    } finally {
      tab.sending = false;
    }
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

  function goto(view: ViewKey) {
    currentView.value = view;
  }

  function setResponseTab(tab: RequestTabState, t: RespTabKey) {
    tab.respTab = t;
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
    // actions
    notify,
    openProjectEdit,
    closeProjectEdit,
    saveProjectEdit,
    openFolderShared,
    closeSharedDialog,
    applyProjectShared,
    applyFolderShared,
    askConfirm,
    askText,
    resolveDialog,
    bootstrap,
    refreshEnvironments,
    refreshAfterRun,
    saveSettings,
    setAgentModels,
    selectProject,
    selectEnv,
    setActiveEnv,
    syncActiveEnv,
    reloadProjects,
    reloadTree,
    reloadTreeFor,
    ensureTree,
    refreshExamples,
    createProject,
    renameProject,
    deleteProject,
    createFolder,
    renameFolder,
    setFolderColor,
    deleteFolder,
    deleteApi,
    createTab,
    openApi,
    openHistoryItem,
    activateTab,
    closeTab,
    closeTabGuarded,
    cloneTab,
    closeAllTabs,
    closeOtherTabs,
    saveAllTabs,
    openApiMenu,
    closeApiMenu,
    openFolderMenu,
    closeFolderMenu,
    touch,
    saveTab,
    sendTab,
    loadHistory,
    clearHistory,
    goto,
    setResponseTab,
    countTests,
  };
});
