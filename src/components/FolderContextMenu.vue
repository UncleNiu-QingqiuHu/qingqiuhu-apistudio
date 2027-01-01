<script setup lang="ts">
import { computed, onMounted, onUnmounted, ref, watch } from "vue";
import { api } from "../api";
import { t } from "../i18n";
import { emptySpec, errText, pickSpec, useAppStore } from "../stores/app";
import type { ApiDoc, Folder, RequestSpec } from "../types";
import { copyText } from "../utils";

const store = useAppStore();
const menu = computed(() => store.folderMenu);
const menuRef = ref<HTMLElement | null>(null);
const subRef = ref<HTMLElement | null>(null);

type TargetMode = "move" | "copy";
const target = ref<TargetMode | null>(null);
const pendingFolder = ref<Folder | null>(null);
const sourceFolders = ref<Folder[]>([]);
const targetProjects = ref<{ id: number; name: string }[]>([]);
const targetProjectId = ref(0);
const targetFolderId = ref(0);
const targetFolders = ref<Folder[]>([]);
const busy = ref(false);
const runningAll = ref(false);

// 粘贴接口弹窗
const pasteOpen = ref(false);
const pasteText = ref("");
const pasteError = ref("");
const pasteBusy = ref(false);

// 新建子菜单
const subOpen = ref(false);
let subTimer: number | undefined;

// 目录背景色色板：值写入目录 color 字段，空串恢复默认
const FOLDER_COLORS = [
  { value: "#ef4444", key: "folderctx.colorRed" },
  { value: "#f97316", key: "folderctx.colorOrange" },
  { value: "#eab308", key: "folderctx.colorYellow" },
  { value: "#22c55e", key: "folderctx.colorGreen" },
  { value: "#14b8a6", key: "folderctx.colorTeal" },
  { value: "#3b82f6", key: "folderctx.colorBlue" },
  { value: "#8b5cf6", key: "folderctx.colorPurple" },
  { value: "#ec4899", key: "folderctx.colorPink" },
] as const;

function sameColor(a: string | undefined, b: string): boolean {
  return (a || "").trim().toLowerCase() === b;
}

const ICONS: Record<string, string[]> = {
  plus: ["M4 4h16v16H4z", "M12 8v8", "M8 12h8"],
  paste: ["M9 3h6a1 1 0 0 1 1 1v1H8V4a1 1 0 0 1 1-1Z", "M8 5H6a2 2 0 0 0-2 2v12a2 2 0 0 0 2 2h12a2 2 0 0 0 2-2V7a2 2 0 0 0-2-2h-2"],
  run: ["M7 4l12 8-12 8V4Z"],
  share: ["M4 12v7a2 2 0 0 0 2 2h12a2 2 0 0 0 2-2v-7", "M16 6l-4-4-4 4", "M12 2v13"],
  params: ["M21 4h-7", "M10 4H3", "M21 12h-9", "M8 12H3", "M21 20h-5", "M12 20H3", "M14 2v4", "M8 10v4", "M16 18v4"],
  project: ["M6 3v12", "M18 9a3 3 0 1 0 0-6 3 3 0 0 0 0 6Z", "M6 21a3 3 0 1 0 0-6 3 3 0 0 0 0 6Z", "M18 9a9 9 0 0 1-9 9"],
  move: ["M3 7a2 2 0 0 1 2-2h5l2 2h7a2 2 0 0 1 2 2v8a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2Z", "M10 13h5", "m13 10 3 3-3 3"],
  copy: ["M9 9h10a2 2 0 0 1 2 2v10a2 2 0 0 1-2 2H9a2 2 0 0 1-2-2V11a2 2 0 0 1 2-2Z", "M5 15H4a2 2 0 0 1-2-2V3a2 2 0 0 1 2-2h10a2 2 0 0 1 2 2v1"],
  edit: ["M12 20h9", "M16.5 3.5a2.12 2.12 0 0 1 3 3L7 19l-4 1 1-4Z"],
  trash: ["M3 6h18", "M8 6V4a1 1 0 0 1 1-1h6a1 1 0 0 1 1 1v2", "M19 6l-1 14a2 2 0 0 1-2 2H8a2 2 0 0 1-2-2L5 6", "M10 11v6", "M14 11v6"],
};

const menuRect = computed(() => {
  const m = menu.value;
  if (!m) return { x: 8, y: 8 };
  const w = 212;
  const h = 476;
  return {
    x: Math.max(8, Math.min(m.x, window.innerWidth - w - 8)),
    y: Math.max(8, Math.min(m.y, window.innerHeight - h - 8)),
  };
});
const menuStyle = computed(() => ({ left: `${menuRect.value.x}px`, top: `${menuRect.value.y}px` }));
const subStyle = computed(() => {
  const w = 192;
  const right = menuRect.value.x + 212 - 2;
  const left = right + w > window.innerWidth - 8 ? menuRect.value.x - w + 2 : right;
  const top = Math.max(8, Math.min(menuRect.value.y + 5, window.innerHeight - 136));
  return { left: `${left}px`, top: `${top}px` };
});

function closeMenu() {
  store.closeFolderMenu();
}

function openSharedParams() {
  const folder = menu.value?.folder;
  if (!folder) return;
  closeMenu();
  store.openFolderShared(folder);
}

function clearSubTimer() {
  if (subTimer !== undefined) {
    window.clearTimeout(subTimer);
    subTimer = undefined;
  }
}
function openSub() {
  clearSubTimer();
  subOpen.value = true;
}
function scheduleCloseSub() {
  clearSubTimer();
  subTimer = window.setTimeout(() => {
    subOpen.value = false;
  }, 160);
}

function onDocPointerDown(e: PointerEvent) {
  if (!menu.value || target.value || pasteOpen.value) return;
  const node = e.target as Node;
  if (menuRef.value?.contains(node) || subRef.value?.contains(node)) return;
  closeMenu();
}

function onKeydown(e: KeyboardEvent) {
  if (e.key !== "Escape") return;
  if (pasteOpen.value) {
    pasteOpen.value = false;
  } else if (target.value) {
    cancelTarget();
  } else if (menu.value) {
    closeMenu();
  }
}

function onWindowResize() {
  if (menu.value && !target.value && !pasteOpen.value) closeMenu();
}

watch(
  () => store.folderMenu,
  () => {
    clearSubTimer();
    subOpen.value = false;
  },
);

onMounted(() => {
  document.addEventListener("pointerdown", onDocPointerDown, true);
  document.addEventListener("keydown", onKeydown, true);
  window.addEventListener("resize", onWindowResize);
  window.addEventListener("blur", onWindowResize);
});
onUnmounted(() => {
  clearSubTimer();
  document.removeEventListener("pointerdown", onDocPointerDown, true);
  document.removeEventListener("keydown", onKeydown, true);
  window.removeEventListener("resize", onWindowResize);
  window.removeEventListener("blur", onWindowResize);
});

// ---------------- 工具 ----------------

function folderIds(rootId: number, folders: Folder[]): number[] {
  const ids = [rootId];
  for (let i = 0; i < ids.length; i++) {
    for (const f of folders) if (f.parent_id === ids[i]) ids.push(f.id);
  }
  return ids;
}

async function ensureActiveProject(pid: number) {
  if (pid && pid !== store.activeProjectId && store.projects.some((p) => p.id === pid)) {
    await store.selectProject(pid);
  }
}

// ---------------- 新建 ----------------

async function newHttp() {
  const f = menu.value?.folder;
  if (!f) return;
  closeMenu();
  try {
    await ensureActiveProject(f.project_id);
    store.createTab({ folderId: f.id, projectId: f.project_id });
  } catch (e) {
    store.notify(t("folderctx.saveFailed", { err: errText(e) }), "err");
  }
}

async function newGraphql() {
  const f = menu.value?.folder;
  if (!f) return;
  closeMenu();
  try {
    await ensureActiveProject(f.project_id);
    store.createTab({
      folderId: f.id,
      projectId: f.project_id,
      name: t("folderctx.graphqlName"),
      prefill: {
        method: "POST",
        body_type: "graphql",
        body: '{\n  "query": "",\n  "variables": {}\n}',
      },
    });
  } catch (e) {
    store.notify(t("folderctx.saveFailed", { err: errText(e) }), "err");
  }
}

async function newSubFolder() {
  const f = menu.value?.folder;
  if (!f) return;
  closeMenu();
  const name = await store.askText(t("folder.newTitle"), t("folder.newPrompt"), t("folder.newDefault"));
  if (!name || !name.trim()) return;
  try {
    await store.createFolder(f.project_id, f.id, name.trim());
  } catch (e) {
    store.notify(errText(e), "err");
  }
}

// ---------------- 粘贴接口 / 文本 ----------------

function openPaste() {
  const f = menu.value?.folder;
  if (!f) return;
  pendingFolder.value = f;
  pasteText.value = "";
  pasteError.value = "";
  pasteOpen.value = true;
  closeMenu();
}

function suggestName(url: string): string {
  const clean = url.replace(/^(\{\{[^}]+\}\})+/, "").split("#")[0].split("?")[0];
  const m = clean.match(/^https?:\/\/[^/]+(\/.*)?$/i);
  const path = m ? (m[1] ?? "") : clean;
  const seg = path.split("/").filter(Boolean).pop() ?? "";
  if (!seg) return t("folderctx.pasteDefaultName");
  try {
    return decodeURIComponent(seg);
  } catch {
    return seg;
  }
}

async function confirmPaste() {
  const f = pendingFolder.value;
  if (!f || pasteBusy.value) return;
  const text = pasteText.value.trim();
  pasteError.value = "";
  if (!/^curl\b/i.test(text) && !/^https?:\/\//i.test(text)) {
    pasteError.value = t("folderctx.pasteNeed");
    return;
  }
  pasteBusy.value = true;
  try {
    let spec: RequestSpec;
    if (/^https?:\/\//i.test(text)) {
      spec = { ...emptySpec(), url: text };
    } else {
      spec = await api.parseCurl(text);
    }
    const name = suggestName(spec.url);
    const saved = await api.saveApi({
      id: 0,
      project_id: f.project_id,
      folder_id: f.id,
      name,
      description: "",
      status: "developing",
      sort_order: 0,
      created_at: "",
      updated_at: "",
      ...spec,
    });
    await store.reloadTreeFor(saved.project_id || f.project_id);
    pasteOpen.value = false;
    store.notify(t("folderctx.pasted", { name: saved.name }), "ok");
    await store.openApi(saved);
  } catch (e) {
    pasteError.value = t("folderctx.pasteInvalid", { err: errText(e) });
  } finally {
    pasteBusy.value = false;
  }
}

// ---------------- 全部运行 ----------------

async function runAll() {
  const f = menu.value?.folder;
  if (!f) return;
  closeMenu();
  if (runningAll.value) {
    store.notify(t("folderctx.runAllRunning"), "warn");
    return;
  }
  const pid = f.project_id || store.activeProjectId;
  try {
    const [folders, apis] = await Promise.all([api.listFolders(pid), api.listApis(pid)]);
    const ids = folderIds(f.id, folders);
    const targets = apis.filter((a) => ids.includes(a.folder_id));
    if (!targets.length) {
      store.notify(t("folderctx.runAllEmpty"), "info");
      return;
    }
    runningAll.value = true;
    let ok = 0;
    let fail = 0;
    for (const a of targets) {
      try {
        const outcome = await api.sendRequest({
          api_id: a.id,
          project_id: pid,
          spec: pickSpec(a),
          env_id: store.activeEnvId,
          save_history: false,
        });
        const status = outcome.response?.status ?? 0;
        if (status > 0 && status < 400) ok++;
        else fail++;
      } catch {
        fail++;
      }
    }
    store.notify(t("folderctx.runAllDone", { total: targets.length, ok, fail }), fail ? "warn" : "ok");
  } catch (e) {
    store.notify(t("folderctx.saveFailed", { err: errText(e) }), "err");
  } finally {
    runningAll.value = false;
  }
}

// ---------------- 分享（OpenAPI 片段） ----------------

function resolveVars(text: string): string {
  const map: Record<string, string> = {};
  for (const kv of store.mergedVars) map[kv.key] = kv.value;
  return text.replace(/\{\{\s*([\w.$-]+)\s*\}\}/g, (m, key: string) => map[key] ?? m);
}

function apiPath(url: string): string {
  let s = (url || "").trim();
  s = s.replace(/^(\{\{[^}]+\}\})+/, "");
  s = s.replace(/^https?:\/\/[^/]+/i, "");
  s = s.split("#")[0].split("?")[0];
  if (!s.startsWith("/")) s = `/${s}`;
  return s || "/";
}

function serverOf(url: string): string {
  const m = resolveVars(url).match(/^(https?:\/\/[^/]+)/i);
  return m ? m[1] : "";
}

function mediaTypeOf(bodyType: string): string {
  switch (bodyType) {
    case "json":
    case "graphql":
      return "application/json";
    case "xml":
      return "application/xml";
    case "text":
      return "text/plain";
    case "html":
      return "text/html";
    case "form_data":
      return "multipart/form-data";
    case "urlencoded":
      return "application/x-www-form-urlencoded";
    case "binary":
      return "application/octet-stream";
    default:
      return "application/json";
  }
}

function buildOperation(apiDoc: ApiDoc): { path: string; method: string; op: Record<string, unknown>; server: string } {
  const path = apiPath(apiDoc.url);
  const method = (apiDoc.method || "GET").toLowerCase();
  const params: Record<string, unknown>[] = [];
  const addParam = (inLoc: "query" | "header", name: string, example: string, description?: string) => {
    if (params.some((p) => p.in === inLoc && p.name === name)) return;
    const p: Record<string, unknown> = { name, in: inLoc, required: false, schema: { type: "string" }, example };
    if (description?.trim()) p.description = description.trim();
    params.push(p);
  };
  for (const q of apiDoc.query ?? []) if (q.enabled && q.key.trim()) addParam("query", q.key.trim(), q.value, q.description);
  const queryStr = (apiDoc.url.split("?")[1] ?? "").split("#")[0];
  for (const pair of queryStr.split("&")) {
    if (!pair) continue;
    const [k, v = ""] = pair.split("=");
    if (k) addParam("query", k, v);
  }
  for (const h of apiDoc.headers ?? []) if (h.enabled && h.key.trim()) addParam("header", h.key.trim(), h.value, h.description);

  const op: Record<string, unknown> = { summary: apiDoc.name || "API" };
  if (apiDoc.description.trim()) op.description = apiDoc.description.trim();
  if (params.length) op.parameters = params;
  if (apiDoc.body_type && apiDoc.body_type !== "none") {
    const isJson = apiDoc.body_type === "json" || apiDoc.body_type === "graphql";
    let example: unknown = apiDoc.body;
    if (isJson) {
      try {
        example = JSON.parse(apiDoc.body);
      } catch {
        example = apiDoc.body;
      }
    }
    op.requestBody = {
      required: true,
      content: { [mediaTypeOf(apiDoc.body_type)]: { schema: { type: isJson ? "object" : "string" }, example } },
    };
  }
  op.responses = { "200": { description: "OK" } };
  return { path, method, op, server: serverOf(apiDoc.url) };
}

async function share() {
  const f = menu.value?.folder;
  if (!f) return;
  closeMenu();
  try {
    const pid = f.project_id || store.activeProjectId;
    const [folders, apis] = await Promise.all([api.listFolders(pid), api.listApis(pid)]);
    const ids = folderIds(f.id, folders);
    const targets = apis.filter((a) => ids.includes(a.folder_id));
    const paths: Record<string, Record<string, unknown>> = {};
    let server = "";
    for (const a of targets) {
      const item = buildOperation(a);
      const existing = paths[item.path] ?? {};
      existing[item.method] = item.op;
      paths[item.path] = existing;
      if (!server && item.server) server = item.server;
    }
    const root: Record<string, unknown> = {
      openapi: "3.0.3",
      info: { title: f.name, version: "1.0.0" },
      paths,
    };
    if (server) root.servers = [{ url: server }];
    const ok = await copyText(JSON.stringify(root, null, 2));
    store.notify(ok ? t("folderctx.copiedOpenApi") : t("common.copyFailed"), ok ? "ok" : "err");
  } catch (e) {
    store.notify(t("folderctx.saveFailed", { err: errText(e) }), "err");
  }
}

// ---------------- 复制（递归拷贝目录树） ----------------

async function copyFolderTree(
  srcPid: number,
  srcRootId: number,
  targetPid: number,
  targetParentId: number,
  nameOverride?: string,
): Promise<{ root: Folder; folderCount: number; apiCount: number }> {
  const [srcFolders, srcApis, tgtFolders] = await Promise.all([
    api.listFolders(srcPid),
    api.listApis(srcPid),
    api.listFolders(targetPid),
  ]);
  const srcRoot = srcFolders.find((x) => x.id === srcRootId);
  if (!srcRoot) throw new Error(t("folderctx.saveFailed", { err: "404" }));
  const siblingNames = new Set(tgtFolders.filter((x) => x.parent_id === targetParentId).map((x) => x.name));
  const base = nameOverride ?? srcRoot.name;
  let finalName = base;
  let i = 2;
  while (siblingNames.has(finalName)) finalName = `${base} ${i++}`;
  const createdRoot = await api.saveFolder({
    id: 0,
    project_id: targetPid,
    parent_id: targetParentId,
    name: finalName,
    sort_order: 0,
    color: srcRoot.color || "",
    created_at: "",
    updated_at: "",
  });
  const map = new Map<number, number>([[srcRoot.id, createdRoot.id]]);
  const queue = [srcRoot.id];
  let folderCount = 1;
  let apiCount = 0;
  while (queue.length) {
    const cur = queue.shift() as number;
    const newParent = map.get(cur) as number;
    for (const child of srcFolders.filter((x) => x.parent_id === cur)) {
      const created = await api.saveFolder({
        ...child,
        id: 0,
        project_id: targetPid,
        parent_id: newParent,
        created_at: "",
        updated_at: "",
      });
      map.set(child.id, created.id);
      queue.push(child.id);
      folderCount++;
    }
    for (const a of srcApis.filter((x) => x.folder_id === cur)) {
      await api.saveApi({ ...a, id: 0, project_id: targetPid, folder_id: newParent, created_at: "", updated_at: "" });
      apiCount++;
    }
  }
  return { root: createdRoot, folderCount, apiCount };
}

async function cloneFolder() {
  const f = menu.value?.folder;
  if (!f) return;
  closeMenu();
  if (busy.value) return;
  busy.value = true;
  try {
    const pid = f.project_id || store.activeProjectId;
    const res = await copyFolderTree(
      pid,
      f.id,
      pid,
      f.parent_id,
      t("folderctx.cloneSuffix", { name: f.name }),
    );
    await store.reloadTreeFor(pid);
    store.notify(t("folderctx.cloned", { name: res.root.name, folders: res.folderCount, apis: res.apiCount }), "ok");
  } catch (e) {
    store.notify(t("folderctx.saveFailed", { err: errText(e) }), "err");
  } finally {
    busy.value = false;
  }
}

// ---------------- 编辑 / 删除 ----------------

async function editFolder() {
  const f = menu.value?.folder;
  if (!f) return;
  closeMenu();
  const name = await store.askText(t("folder.renameTitle"), t("folder.renamePrompt"), f.name);
  if (!name || !name.trim()) return;
  try {
    await store.renameFolder(f, name.trim());
  } catch (e) {
    store.notify(t("folderctx.saveFailed", { err: errText(e) }), "err");
  }
}

async function setFolderColor(color: string) {
  const f = menu.value?.folder;
  if (!f) return;
  try {
    await store.setFolderColor(f, color);
    store.notify(t("folderctx.colorSet"), "ok");
  } catch (e) {
    store.notify(t("folderctx.saveFailed", { err: errText(e) }), "err");
  }
  closeMenu();
}

async function removeFolder() {
  const f = menu.value?.folder;
  if (!f) return;
  closeMenu();
  try {
    await store.deleteFolder(f);
  } catch (e) {
    store.notify(t("folderctx.saveFailed", { err: errText(e) }), "err");
  }
}

// ---------------- 复制到其他项目 / 移动至 ----------------

function folderLabel(f: Folder, folders: Folder[]): string {
  const parts = [f.name];
  let cur = f;
  while (cur.parent_id) {
    const parent = folders.find((x) => x.id === cur.parent_id);
    if (!parent) break;
    parts.unshift(parent.name);
    cur = parent;
  }
  return parts.join(" / ");
}

async function loadTargetFolders(mode: TargetMode) {
  targetFolders.value = [];
  targetFolderId.value = 0;
  const pid = targetProjectId.value;
  if (!pid) return;
  try {
    let folders = await api.listFolders(pid);
    const f = pendingFolder.value;
    if (mode === "move" && f && pid === f.project_id) {
      // 不能移动到自身或子孙目录
      const blocked = new Set(folderIds(f.id, sourceFolders.value));
      folders = folders.filter((x) => !blocked.has(x.id));
    }
    targetFolders.value = folders;
  } catch (e) {
    store.notify(t("folderctx.loadFoldersFailed", { err: errText(e) }), "err");
  }
}

async function openTarget(mode: TargetMode) {
  const f = menu.value?.folder;
  if (!f) return;
  const pid = f.project_id || store.activeProjectId;
  let list = mode === "copy" ? store.projects.filter((p) => p.id !== pid) : store.projects.slice();
  if (mode === "copy" && !list.length) {
    store.notify(t("folderctx.noOtherProject"), "err");
    closeMenu();
    return;
  }
  try {
    const rows = await api.projectWorkspaceMap();
    const map: Record<number, number> = {};
    for (const row of rows) map[row.project_id] = row.workspace_id;
    const myWs = map[pid] ?? 0;
    if (myWs) {
      const before = list.length;
      list = list.filter((p) => (map[p.id] ?? 0) === myWs);
      if (!list.length && before > 0) {
        store.notify(t("crossWorkspace"), "err");
        closeMenu();
        return;
      }
    }
  } catch {
    /* 映射读取失败时保留原列表 */
  }
  pendingFolder.value = { ...f, project_id: pid };
  sourceFolders.value = await api.listFolders(pid).catch(() => [] as Folder[]);
  targetProjects.value = list.map((p) => ({ id: p.id, name: p.name }));
  target.value = mode;
  targetProjectId.value =
    (mode === "move" ? list.find((p) => p.id === pid)?.id : list[0]?.id) ?? list[0]?.id ?? 0;
  closeMenu();
  await loadTargetFolders(mode);
}

function onTargetProjectChange() {
  if (pendingFolder.value && target.value) void loadTargetFolders(target.value);
  else targetFolderId.value = 0;
}

function cancelTarget() {
  target.value = null;
  pendingFolder.value = null;
}

async function confirmTarget() {
  const f = pendingFolder.value;
  const mode = target.value;
  if (!f || !mode || busy.value) return;
  const pid = targetProjectId.value;
  const fid = targetFolderId.value;
  const proj = targetProjects.value.find((p) => p.id === pid);
  if (!proj) {
    store.notify(t("folderctx.needTarget"), "err");
    return;
  }
  if (mode === "move" && pid === f.project_id && fid === f.parent_id) {
    store.notify(t("folderctx.sameTarget"), "err");
    return;
  }
  busy.value = true;
  try {
    if (mode === "copy") {
      const res = await copyFolderTree(f.project_id, f.id, pid, fid);
      await store.reloadTreeFor(f.project_id);
      if (pid !== f.project_id) await store.reloadTreeFor(pid);
      store.notify(
        t("folderctx.copiedTo", { project: proj.name, folders: res.folderCount, apis: res.apiCount }),
        "ok",
      );
    } else {
      const [folders, apis] = await Promise.all([api.listFolders(f.project_id), api.listApis(f.project_id)]);
      const ids = folderIds(f.id, folders);
      const movedApiIds = new Set(apis.filter((a) => ids.includes(a.folder_id)).map((a) => a.id));
      await api.moveFolder(f.id, pid, fid);
      for (const tab of store.tabs) {
        if (tab.api_id && movedApiIds.has(tab.api_id)) tab.project_id = pid;
      }
      await store.reloadTreeFor(f.project_id);
      if (pid !== f.project_id) await store.reloadTreeFor(pid);
      store.notify(t("folderctx.moved", { name: f.name, project: proj.name }), "ok");
    }
    target.value = null;
    pendingFolder.value = null;
  } catch (e) {
    store.notify(t("folderctx.saveFailed", { err: errText(e) }), "err");
  } finally {
    busy.value = false;
  }
}
</script>

<template>
  <Teleport to="body">
    <!-- 目录右键菜单 -->
    <div v-if="menu && !target && !pasteOpen" ref="menuRef" class="ctx-menu" :style="menuStyle" role="menu" @contextmenu.prevent>
      <button
        type="button"
        class="ctx-item"
        role="menuitem"
        aria-haspopup="menu"
        :aria-expanded="subOpen"
        @mouseenter="openSub"
        @mouseleave="scheduleCloseSub"
        @click="openSub"
      >
        <span class="ctx-ico" aria-hidden="true">
          <svg viewBox="0 0 24 24" width="16" height="16" fill="none" stroke="currentColor" stroke-width="1.7" stroke-linecap="round" stroke-linejoin="round">
            <path v-for="d in ICONS.plus" :key="d" :d="d" />
          </svg>
        </span>
        <span class="ctx-text">{{ t("folderctx.new") }}</span>
        <span class="ctx-arrow" aria-hidden="true">›</span>
      </button>
      <button type="button" class="ctx-item" role="menuitem" @click="openPaste">
        <span class="ctx-ico" aria-hidden="true">
          <svg viewBox="0 0 24 24" width="16" height="16" fill="none" stroke="currentColor" stroke-width="1.7" stroke-linecap="round" stroke-linejoin="round">
            <path v-for="d in ICONS.paste" :key="d" :d="d" />
          </svg>
        </span>
        <span class="ctx-text">{{ t("folderctx.paste") }}</span>
      </button>

      <div class="ctx-sep" role="separator"></div>

      <div class="ctx-color" role="group" :aria-label="t('folderctx.colorTitle')">
        <div class="ctx-color-head">
          <span class="ctx-color-label">{{ t("folderctx.colorTitle") }}</span>
          <button
            type="button"
            class="ctx-swatch ctx-swatch-none"
            :class="{ active: !menu.folder.color }"
            :title="t('folderctx.colorDefault')"
            :aria-label="t('folderctx.colorDefault')"
            :aria-pressed="!menu.folder.color"
            @click="setFolderColor('')"
          ></button>
        </div>
        <div class="ctx-swatches">
          <button
            v-for="c in FOLDER_COLORS"
            :key="c.value"
            type="button"
            class="ctx-swatch"
            :class="{ active: sameColor(menu.folder.color, c.value) }"
            :style="{ background: c.value }"
            :title="t(c.key)"
            :aria-label="t(c.key)"
            :aria-pressed="sameColor(menu.folder.color, c.value)"
            @click="setFolderColor(c.value)"
          ></button>
        </div>
      </div>

      <div class="ctx-sep" role="separator"></div>

      <button type="button" class="ctx-item" role="menuitem" @click="runAll">
        <span class="ctx-ico" aria-hidden="true">
          <svg viewBox="0 0 24 24" width="16" height="16" fill="none" stroke="currentColor" stroke-width="1.7" stroke-linecap="round" stroke-linejoin="round">
            <path v-for="d in ICONS.run" :key="d" :d="d" />
          </svg>
        </span>
        <span class="ctx-text">{{ t("folderctx.runAll") }}</span>
      </button>
      <button type="button" class="ctx-item" role="menuitem" @click="share">
        <span class="ctx-ico" aria-hidden="true">
          <svg viewBox="0 0 24 24" width="16" height="16" fill="none" stroke="currentColor" stroke-width="1.7" stroke-linecap="round" stroke-linejoin="round">
            <path v-for="d in ICONS.share" :key="d" :d="d" />
          </svg>
        </span>
        <span class="ctx-text">{{ t("folderctx.share") }}</span>
      </button>
      <button type="button" class="ctx-item" role="menuitem" @click="openSharedParams">
        <span class="ctx-ico" aria-hidden="true">
          <svg viewBox="0 0 24 24" width="16" height="16" fill="none" stroke="currentColor" stroke-width="1.7" stroke-linecap="round" stroke-linejoin="round">
            <path v-for="d in ICONS.params" :key="d" :d="d" />
          </svg>
        </span>
        <span class="ctx-text">{{ t("folderctx.sharedParams") }}</span>
      </button>

      <div class="ctx-sep" role="separator"></div>

      <button type="button" class="ctx-item" role="menuitem" @click="openTarget('copy')">
        <span class="ctx-ico" aria-hidden="true">
          <svg viewBox="0 0 24 24" width="16" height="16" fill="none" stroke="currentColor" stroke-width="1.7" stroke-linecap="round" stroke-linejoin="round">
            <path v-for="d in ICONS.project" :key="d" :d="d" />
          </svg>
        </span>
        <span class="ctx-text">{{ t("folderctx.copyToProject") }}</span>
      </button>
      <button type="button" class="ctx-item" role="menuitem" @click="openTarget('move')">
        <span class="ctx-ico" aria-hidden="true">
          <svg viewBox="0 0 24 24" width="16" height="16" fill="none" stroke="currentColor" stroke-width="1.7" stroke-linecap="round" stroke-linejoin="round">
            <path v-for="d in ICONS.move" :key="d" :d="d" />
          </svg>
        </span>
        <span class="ctx-text">{{ t("folderctx.moveTo") }}</span>
      </button>
      <button type="button" class="ctx-item" role="menuitem" @click="cloneFolder">
        <span class="ctx-ico" aria-hidden="true">
          <svg viewBox="0 0 24 24" width="16" height="16" fill="none" stroke="currentColor" stroke-width="1.7" stroke-linecap="round" stroke-linejoin="round">
            <path v-for="d in ICONS.copy" :key="d" :d="d" />
          </svg>
        </span>
        <span class="ctx-text">{{ t("folderctx.clone") }}</span>
      </button>
      <button type="button" class="ctx-item" role="menuitem" @click="editFolder">
        <span class="ctx-ico" aria-hidden="true">
          <svg viewBox="0 0 24 24" width="16" height="16" fill="none" stroke="currentColor" stroke-width="1.7" stroke-linecap="round" stroke-linejoin="round">
            <path v-for="d in ICONS.edit" :key="d" :d="d" />
          </svg>
        </span>
        <span class="ctx-text">{{ t("folderctx.edit") }}</span>
      </button>

      <div class="ctx-sep" role="separator"></div>

      <button type="button" class="ctx-item danger" role="menuitem" @click="removeFolder">
        <span class="ctx-ico" aria-hidden="true">
          <svg viewBox="0 0 24 24" width="16" height="16" fill="none" stroke="currentColor" stroke-width="1.7" stroke-linecap="round" stroke-linejoin="round">
            <path v-for="d in ICONS.trash" :key="d" :d="d" />
          </svg>
        </span>
        <span class="ctx-text">{{ t("folderctx.delete") }}</span>
      </button>
    </div>

    <!-- 新建子菜单 -->
    <div
      v-if="menu && subOpen && !target && !pasteOpen"
      ref="subRef"
      class="ctx-menu ctx-sub"
      :style="subStyle"
      role="menu"
      @mouseenter="openSub"
      @mouseleave="scheduleCloseSub"
      @contextmenu.prevent
    >
      <button type="button" class="ctx-item" role="menuitem" @click="newHttp">
        <span class="ctx-badge badge-http" aria-hidden="true">H</span>
        <span class="ctx-text">{{ t("folderctx.newHttp") }}</span>
      </button>
      <button type="button" class="ctx-item" role="menuitem" @click="newGraphql">
        <span class="ctx-badge badge-gql" aria-hidden="true">G</span>
        <span class="ctx-text">{{ t("folderctx.newGraphql") }}</span>
      </button>
      <button type="button" class="ctx-item" role="menuitem" @click="newSubFolder">
        <span class="ctx-badge badge-dir" aria-hidden="true">
          <svg viewBox="0 0 24 24" width="13" height="13" fill="none" stroke="currentColor" stroke-width="1.9" stroke-linecap="round" stroke-linejoin="round">
            <path d="M3 7a2 2 0 0 1 2-2h5l2 2h7a2 2 0 0 1 2 2v8a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2Z" />
          </svg>
        </span>
        <span class="ctx-text">{{ t("folderctx.newFolder") }}</span>
      </button>
    </div>

    <!-- 粘贴接口 / 文本 -->
    <div v-if="pasteOpen" class="ctx-modal-mask" @pointerdown.self="pasteOpen = false">
      <div class="ctx-modal" role="dialog" aria-modal="true">
        <div class="ctx-modal-head">
          <span>{{ t("folderctx.pasteTitle") }}</span>
          <span class="spacer"></span>
          <button type="button" class="ctx-x" :aria-label="t('common.close')" @click="pasteOpen = false">×</button>
        </div>
        <div class="ctx-modal-body">
          <p class="ctx-modal-tip muted small">{{ t("folderctx.pasteTip", { folder: pendingFolder?.name ?? "" }) }}</p>
          <textarea
            v-model="pasteText"
            class="textarea code-area"
            rows="7"
            :placeholder="t('folderctx.pastePh')"
            autofocus
            @input="pasteError = ''"
          ></textarea>
          <p v-if="pasteError" class="ctx-error small">{{ pasteError }}</p>
        </div>
        <div class="ctx-modal-foot">
          <button type="button" class="btn" @click="pasteOpen = false">{{ t("common.cancel") }}</button>
          <button type="button" class="btn primary" :disabled="pasteBusy" @click="confirmPaste">{{ t("common.save") }}</button>
        </div>
      </div>
    </div>

    <!-- 复制到其他项目 / 移动至 的目标选择弹窗 -->
    <div v-if="target" class="ctx-modal-mask" @pointerdown.self="cancelTarget">
      <div class="ctx-modal" role="dialog" aria-modal="true">
        <div class="ctx-modal-head">
          <span>{{ target === "move" ? t("folderctx.targetTitleMove") : t("folderctx.targetTitleCopy") }}</span>
          <span class="spacer"></span>
          <button type="button" class="ctx-x" :aria-label="t('common.close')" @click="cancelTarget">×</button>
        </div>
        <div class="ctx-modal-body">
          <p class="ctx-modal-tip muted small">{{ t("folderctx.targetPrompt") }}</p>
          <div class="ctx-modal-api">
            <span class="ctx-badge badge-dir" aria-hidden="true">
              <svg viewBox="0 0 24 24" width="13" height="13" fill="none" stroke="currentColor" stroke-width="1.9" stroke-linecap="round" stroke-linejoin="round">
                <path d="M3 7a2 2 0 0 1 2-2h5l2 2h7a2 2 0 0 1 2 2v8a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2Z" />
              </svg>
            </span>
            <span class="ellipsis">{{ pendingFolder?.name }}</span>
          </div>
          <div class="field">
            <label>{{ t("folderctx.targetProject") }}</label>
            <select v-model.number="targetProjectId" class="select" @change="onTargetProjectChange">
              <option v-for="p in targetProjects" :key="p.id" :value="p.id">{{ p.name }}</option>
            </select>
          </div>
          <div class="field">
            <label>{{ t("folderctx.targetFolder") }}</label>
            <select v-model.number="targetFolderId" class="select">
              <option :value="0">{{ t("folderctx.rootFolder") }}</option>
              <option v-for="f in targetFolders" :key="f.id" :value="f.id">{{ folderLabel(f, targetFolders) }}</option>
            </select>
          </div>
        </div>
        <div class="ctx-modal-foot">
          <button type="button" class="btn" @click="cancelTarget">{{ t("common.cancel") }}</button>
          <button type="button" class="btn primary" :disabled="busy" @click="confirmTarget">
            {{ target === "move" ? t("folderctx.confirmMove") : t("folderctx.confirmCopy") }}
          </button>
        </div>
      </div>
    </div>
  </Teleport>
</template>

<style scoped>
.ctx-menu {
  position: fixed;
  z-index: 220;
  width: 212px;
  padding: 5px;
  display: flex;
  flex-direction: column;
  gap: 1px;
  background: var(--panel);
  border: 1px solid var(--border-strong);
  border-radius: 9px;
  box-shadow: 0 10px 30px var(--modal-shadow);
}
.ctx-sub {
  width: 192px;
  z-index: 221;
}
.ctx-item {
  display: flex;
  align-items: center;
  gap: 10px;
  width: 100%;
  padding: 8px 10px;
  border: none;
  border-radius: 6px;
  background: transparent;
  color: var(--text);
  font-family: inherit;
  font-size: 13.5px;
  text-align: left;
  cursor: pointer;
  white-space: nowrap;
}
.ctx-item:hover {
  background: var(--row-hover);
}
.ctx-item.danger {
  color: var(--danger-text-2);
}
.ctx-item.danger:hover {
  background: var(--danger-soft);
}
.ctx-ico {
  flex: none;
  width: 18px;
  height: 18px;
  display: inline-flex;
  align-items: center;
  justify-content: center;
  color: var(--muted);
}
.ctx-item:hover .ctx-ico {
  color: var(--text-2);
}
.ctx-item.danger .ctx-ico,
.ctx-item.danger:hover .ctx-ico {
  color: var(--danger);
}
.ctx-arrow {
  flex: none;
  color: var(--muted);
  font-size: 15px;
  line-height: 1;
}
.ctx-text {
  flex: 1;
  min-width: 0;
  overflow: hidden;
  text-overflow: ellipsis;
}
.ctx-sep {
  height: 1px;
  margin: 4px 6px;
  background: var(--border);
}
.ctx-color {
  padding: 4px 8px 6px;
  display: flex;
  flex-direction: column;
  gap: 6px;
}
.ctx-color-head {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 8px;
}
.ctx-color-label {
  font-size: 12px;
  color: var(--muted);
}
.ctx-swatches {
  display: flex;
  flex-wrap: wrap;
  gap: 6px;
}
.ctx-swatch {
  width: 18px;
  height: 18px;
  padding: 0;
  border: 1px solid var(--border-strong);
  border-radius: 50%;
  cursor: pointer;
  background: transparent;
}
.ctx-swatch:hover {
  transform: scale(1.12);
}
.ctx-swatch.active {
  outline: 2px solid var(--text);
  outline-offset: 1px;
}
.ctx-swatch-none {
  position: relative;
  width: 16px;
  height: 16px;
  background: var(--panel);
}
.ctx-swatch-none::after {
  content: "";
  position: absolute;
  left: 50%;
  top: 50%;
  width: 14px;
  height: 1.5px;
  background: var(--danger);
  transform: translate(-50%, -50%) rotate(-45deg);
}
.ctx-badge {
  flex: none;
  width: 20px;
  height: 20px;
  display: inline-flex;
  align-items: center;
  justify-content: center;
  border-radius: 5px;
  color: #fff;
  font-size: 11px;
  font-weight: 700;
  line-height: 1;
}
.badge-http {
  background: #e5484d;
}
.badge-gql {
  background: #e535ab;
}
.badge-dir {
  background: #8b5cf6;
}
.ctx-modal-mask {
  position: fixed;
  inset: 0;
  z-index: 230;
  display: flex;
  align-items: center;
  justify-content: center;
  background: var(--modal-mask);
}
.ctx-modal {
  width: 480px;
  max-width: calc(100vw - 48px);
  background: var(--panel);
  border-radius: 12px;
  box-shadow: 0 18px 48px var(--modal-shadow);
  display: flex;
  flex-direction: column;
}
.ctx-modal-head {
  display: flex;
  align-items: center;
  gap: 8px;
  padding: 14px 18px 12px;
  border-bottom: 1px solid var(--border);
  font-size: 15px;
  font-weight: 600;
}
.ctx-x {
  flex: none;
  width: 26px;
  height: 26px;
  border: none;
  border-radius: 6px;
  background: transparent;
  color: var(--muted);
  font-size: 18px;
  line-height: 1;
  cursor: pointer;
}
.ctx-x:hover {
  background: var(--ghost-hover);
  color: var(--text);
}
.ctx-modal-body {
  padding: 14px 18px;
  display: flex;
  flex-direction: column;
  gap: 12px;
}
.ctx-modal-tip {
  margin: 0;
  line-height: 1.6;
}
.ctx-modal-api {
  display: flex;
  align-items: center;
  gap: 8px;
  padding: 7px 10px;
  border: 1px solid var(--border);
  border-radius: 7px;
  background: var(--panel-2);
  font-size: 13px;
  min-width: 0;
}
.ctx-modal-foot {
  display: flex;
  justify-content: flex-end;
  gap: 8px;
  padding: 10px 18px 14px;
  border-top: 1px solid var(--border);
}
.ctx-error {
  margin: 0;
  color: var(--danger-text-2);
}
</style>
