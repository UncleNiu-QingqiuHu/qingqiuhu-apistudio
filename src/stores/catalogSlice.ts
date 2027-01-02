// 项目 / 目录 / 接口树的状态切片：封装接口树缓存、按需加载、项目与目录的增删改查，
// 通过注入上下文访问 store 的状态与提示函数，避免全部逻辑集中在 app.ts 的单一闭包里。

import { type Ref } from "vue";
import { api } from "../api";
import { t } from "../i18n";
import type { ProjectTree } from "./helpers";
import type { ApiDoc, AppSettings, ExamplesInfo, Folder, Project, RequestTabState, SharedParams } from "../types";

export interface CatalogCtx {
  projects: Ref<Project[]>;
  folders: Ref<Folder[]>;
  apis: Ref<ApiDoc[]>;
  trees: Ref<Record<number, ProjectTree>>;
  examples: Ref<ExamplesInfo | null>;
  activeProjectId: Ref<number>;
  tabs: Ref<RequestTabState[]>;
  activeTabKey: Ref<string>;
  settings: Ref<AppSettings>;
  askConfirm: (message: string, title?: string) => Promise<boolean>;
  notify: (text: string, kind?: "info" | "ok" | "warn" | "err") => void;
  saveSettings: (next: AppSettings) => Promise<AppSettings>;
  syncActiveEnv: () => Promise<void>;
}

export function createCatalogSlice(ctx: CatalogCtx) {
  const { projects, folders, apis, trees, examples, activeProjectId, tabs, activeTabKey, settings, askConfirm, notify, saveSettings, syncActiveEnv } = ctx;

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
      tabs.value = tabs.value.filter((tab) => tab.project_id !== id);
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

  function collectFolderIds(rootId: number, list: Folder[]): number[] {
    const ids = [rootId];
    for (let i = 0; i < ids.length; i++) {
      for (const f of list) if (f.parent_id === ids[i]) ids.push(f.id);
    }
    return ids;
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
    for (const tab of tabs.value) {
      if (tab.api_id && doomedApis.has(tab.api_id)) tab.api_id = null;
    }
    await reloadTreeFor(projectId);
    notify(t("store.folderDeleted"), "warn");
  }

  async function deleteApi(apiDoc: ApiDoc) {
    const ok = await askConfirm(t("store.deleteApiConfirm", { name: apiDoc.name }), t("store.deleteApiTitle"));
    if (!ok) return;
    await api.deleteApi(apiDoc.id);
    for (const tab of tabs.value) if (tab.api_id === apiDoc.id) tab.api_id = null;
    await reloadTreeFor(apiDoc.project_id || activeProjectId.value);
    notify(t("store.apiDeleted"), "warn");
  }

  return {
    fetchTree,
    ensureTree,
    ensureExampleTree,
    reloadTreeFor,
    refreshExamples,
    selectProject,
    reloadProjects,
    reloadTree,
    createProject,
    renameProject,
    saveProjectEdit,
    deleteProject,
    createFolder,
    renameFolder,
    setFolderColor,
    deleteFolder,
    deleteApi,
  };
}
