// 请求标签页状态切片：新建 / 打开 / 切换 / 关闭 / 克隆标签，保存与发送请求，
// 通过上下文注入 store 状态与项目切换、提示等回调，把标签页相关逻辑从 app.ts 剥离。

import { type Ref } from "vue";
import { api } from "../api";
import { t } from "../i18n";
import { deepClone } from "../utils";
import { emptySpec, errText, pickSpec } from "./helpers";
import type { ApiDoc, ExecuteOutcome, HistoryItem, Project, RequestSpec, RequestTabState, ViewKey } from "../types";

export interface TabSliceCtx {
  tabs: Ref<RequestTabState[]>;
  activeTabKey: Ref<string>;
  currentView: Ref<ViewKey>;
  activeProjectId: Ref<number>;
  activeEnvId: Ref<number>;
  projects: Ref<Project[]>;
  selectProject: (id: number) => Promise<void>;
  reloadTreeFor: (id: number) => Promise<void>;
  refreshAfterRun: () => Promise<void>;
  loadHistory: () => Promise<void>;
  askConfirm: (message: string, title?: string) => Promise<boolean>;
  notify: (text: string, kind?: "info" | "ok" | "warn" | "err") => void;
}

export function createTabSlice(ctx: TabSliceCtx) {
  const { tabs, activeTabKey, currentView, activeProjectId, activeEnvId, projects, selectProject, reloadTreeFor, refreshAfterRun, loadHistory, askConfirm, notify } = ctx;
  let tabSeq = 0;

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

  return {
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
    touch,
    saveTab,
    sendTab,
  };
}
