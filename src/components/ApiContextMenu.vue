<script setup lang="ts">
import { computed, onMounted, onUnmounted, ref } from "vue";
import { api } from "../api";
import { t } from "../i18n";
import { errText, pickSpec, useAppStore } from "../stores/app";
import type { ApiDoc, Folder } from "../types";
import { copyText, deepClone } from "../utils";

const store = useAppStore();
const menu = computed(() => store.apiMenu);
const menuRef = ref<HTMLElement | null>(null);

type TargetMode = "move" | "copy";
const target = ref<TargetMode | null>(null);
const pendingApi = ref<ApiDoc | null>(null);
const targetProjects = ref<{ id: number; name: string }[]>([]);
const targetProjectId = ref(0);
const targetFolderId = ref(0);
const targetFolders = ref<Folder[]>([]);
const busy = ref(false);

const ICONS: Record<string, string[]> = {
  share: ["M4 12v7a2 2 0 0 0 2 2h12a2 2 0 0 0 2-2v-7", "M16 6l-4-4-4 4", "M12 2v13"],
  curl: ["m8 6-6 6 6 6", "m16 6 6 6-6 6"],
  fetch: ["M4 7V5a2 2 0 0 1 2-2h12a2 2 0 0 1 2 2v2", "M4 17v2a2 2 0 0 0 2 2h12a2 2 0 0 0 2-2v-2", "M8 12h8", "m11 9 3 3-3 3"],
  project: ["M6 3v12", "M18 9a3 3 0 1 0 0-6 3 3 0 0 0 0 6Z", "M6 21a3 3 0 1 0 0-6 3 3 0 0 0 0 6Z", "M18 9a9 9 0 0 1-9 9"],
  move: ["M3 7a2 2 0 0 1 2-2h5l2 2h7a2 2 0 0 1 2 2v8a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2Z", "M10 13h5", "m13 10 3 3-3 3"],
  copy: ["M9 9h10a2 2 0 0 1 2 2v10a2 2 0 0 1-2 2H9a2 2 0 0 1-2-2V11a2 2 0 0 1 2-2Z", "M5 15H4a2 2 0 0 1-2-2V3a2 2 0 0 1 2-2h10a2 2 0 0 1 2 2v1"],
  clone: [
    "M9 9h10a2 2 0 0 1 2 2v10a2 2 0 0 1-2 2H9a2 2 0 0 1-2-2V11a2 2 0 0 1 2-2Z",
    "M5 15H4a2 2 0 0 1-2-2V3a2 2 0 0 1 2-2h10a2 2 0 0 1 2 2v1",
    "M14 13v4",
    "M12 15h4",
  ],
  trash: ["M3 6h18", "M8 6V4a1 1 0 0 1 1-1h6a1 1 0 0 1 1 1v2", "M19 6l-1 14a2 2 0 0 1-2 2H8a2 2 0 0 1-2-2L5 6", "M10 11v6", "M14 11v6"],
};

const menuStyle = computed(() => {
  const m = menu.value;
  if (!m) return {};
  const w = 204;
  const h = 356;
  const x = Math.max(8, Math.min(m.x, window.innerWidth - w - 8));
  const y = Math.max(8, Math.min(m.y, window.innerHeight - h - 8));
  return { left: `${x}px`, top: `${y}px` };
});

function closeMenu() {
  store.closeApiMenu();
}

function onDocPointerDown(e: PointerEvent) {
  if (!menu.value || target.value) return;
  const el = menuRef.value;
  if (el && !el.contains(e.target as Node)) closeMenu();
}

function onKeydown(e: KeyboardEvent) {
  if (e.key !== "Escape") return;
  if (target.value) {
    target.value = null;
    pendingApi.value = null;
  } else if (menu.value) {
    closeMenu();
  }
}

function onWindowResize() {
  if (menu.value && !target.value) closeMenu();
}

onMounted(() => {
  document.addEventListener("pointerdown", onDocPointerDown, true);
  document.addEventListener("keydown", onKeydown, true);
  window.addEventListener("resize", onWindowResize);
  window.addEventListener("blur", onWindowResize);
});
onUnmounted(() => {
  document.removeEventListener("pointerdown", onDocPointerDown, true);
  document.removeEventListener("keydown", onKeydown, true);
  window.removeEventListener("resize", onWindowResize);
  window.removeEventListener("blur", onWindowResize);
});

// ---------------- 文本生成 ----------------

function varsMap(): Record<string, string> {
  const map: Record<string, string> = {};
  for (const kv of store.mergedVars) map[kv.key] = kv.value;
  return map;
}

function resolveVars(text: string): string {
  const map = varsMap();
  return text.replace(/\{\{\s*([\w.$-]+)\s*\}\}/g, (m, key: string) => map[key] ?? m);
}

/** 从请求 URL 提取路径：去掉 {{变量}} 前缀、协议与主机、查询串与锚点。 */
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

/** 把单个接口转成 OpenAPI 3.0 片段（paths + 参数 / 请求体 / 响应，servers 取当前环境解析出的主机）。 */
function buildOpenApi(apiDoc: ApiDoc): Record<string, unknown> {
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

  const root: Record<string, unknown> = {
    openapi: "3.0.3",
    info: { title: apiDoc.name || "API", version: "1.0.0" },
    paths: { [path]: { [method]: op } },
  };
  const server = serverOf(apiDoc.url);
  if (server) root.servers = [{ url: server }];
  return root;
}

async function copyWithToast(text: string, okKey: "apictx.copiedOpenApi" | "apictx.copiedCurl" | "apictx.copiedFetch" | "apictx.copiedUrl") {
  const ok = await copyText(text);
  store.notify(ok ? t(okKey) : t("common.copyFailed"), ok ? "ok" : "err");
}

async function copyCode(language: "curl" | "fetch") {
  const apiDoc = menu.value?.api;
  if (!apiDoc) return;
  closeMenu();
  try {
    const code = await api.generateCode(pickSpec(apiDoc), store.mergedVars, language);
    await copyWithToast(code, language === "curl" ? "apictx.copiedCurl" : "apictx.copiedFetch");
  } catch (e) {
    store.notify(t("apictx.genCodeFailed", { err: errText(e) }), "err");
  }
}

async function share() {
  const apiDoc = menu.value?.api;
  if (!apiDoc) return;
  closeMenu();
  await copyWithToast(JSON.stringify(buildOpenApi(apiDoc), null, 2), "apictx.copiedOpenApi");
}

async function copyUrl() {
  const apiDoc = menu.value?.api;
  if (!apiDoc) return;
  closeMenu();
  await copyWithToast(resolveVars(apiDoc.url), "apictx.copiedUrl");
}

// ---------------- 克隆 / 删除 ----------------

function freshApi(apiDoc: ApiDoc): ApiDoc {
  const fromTree = store.trees[apiDoc.project_id]?.apis.find((a) => a.id === apiDoc.id);
  if (fromTree) return deepClone(fromTree);
  return deepClone(store.apis.find((a) => a.id === apiDoc.id) ?? apiDoc);
}

async function cloneApi() {
  const apiDoc = menu.value?.api;
  if (!apiDoc || busy.value) return;
  closeMenu();
  busy.value = true;
  try {
    const src = freshApi(apiDoc);
    const tree = store.trees[src.project_id];
    const names = new Set((tree?.apis ?? []).filter((x) => x.folder_id === src.folder_id && x.id !== src.id).map((x) => x.name));
    const base = t("apictx.cloneSuffix", { name: src.name });
    let name = base;
    let i = 2;
    while (names.has(name)) name = `${base} ${i++}`;
    const saved = await api.saveApi({ ...src, id: 0, name, created_at: "", updated_at: "" });
    await store.reloadTreeFor(saved.project_id || src.project_id);
    await store.openApi(saved);
    store.notify(t("apictx.cloned", { name: saved.name }), "ok");
  } catch (e) {
    store.notify(t("apictx.saveFailed", { err: errText(e) }), "err");
  } finally {
    busy.value = false;
  }
}

function removeApi() {
  const apiDoc = menu.value?.api;
  if (!apiDoc) return;
  closeMenu();
  void store.deleteApi(deepClone(apiDoc));
}

// ---------------- 复制到其他项目 / 移动至 ----------------

function folderLabel(f: Folder): string {
  const parts = [f.name];
  let cur = f;
  while (cur.parent_id) {
    const parent = targetFolders.value.find((x) => x.id === cur.parent_id);
    if (!parent) break;
    parts.unshift(parent.name);
    cur = parent;
  }
  return parts.join(" / ");
}

async function loadTargetFolders(apiDoc: ApiDoc, mode: TargetMode) {
  targetFolders.value = [];
  targetFolderId.value = 0;
  const pid = targetProjectId.value;
  if (!pid) return;
  try {
    const folders = await api.listFolders(pid);
    targetFolders.value = folders;
    // 同项目移动时默认避开原目录
    if (mode === "move" && pid === apiDoc.project_id) {
      targetFolderId.value = apiDoc.folder_id === 0 ? (folders[0]?.id ?? 0) : 0;
    }
  } catch (e) {
    store.notify(t("apictx.loadFoldersFailed", { err: errText(e) }), "err");
  }
}

async function openTarget(mode: TargetMode) {
  const apiDoc = menu.value?.api;
  if (!apiDoc) return;
  let list = mode === "copy" ? store.projects.filter((p) => p.id !== apiDoc.project_id) : store.projects.slice();
  if (mode === "copy" && !list.length) {
    store.notify(t("apictx.noOtherProject"), "err");
    closeMenu();
    return;
  }
  try {
    const rows = await api.projectWorkspaceMap();
    const map: Record<number, number> = {};
    for (const row of rows) map[row.project_id] = row.workspace_id;
    const myWs = map[apiDoc.project_id] ?? 0;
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
  pendingApi.value = freshApi(apiDoc);
  targetProjects.value = list.map((p) => ({ id: p.id, name: p.name }));
  target.value = mode;
  targetProjectId.value = (mode === "move" ? list.find((p) => p.id === apiDoc.project_id)?.id : list[0]?.id) ?? list[0]?.id ?? 0;
  closeMenu();
  await loadTargetFolders(pendingApi.value, mode);
}

function onTargetProjectChange() {
  const apiDoc = pendingApi.value;
  if (apiDoc && target.value) void loadTargetFolders(apiDoc, target.value);
  else targetFolderId.value = 0;
}

function cancelTarget() {
  target.value = null;
  pendingApi.value = null;
}

async function confirmTarget() {
  const apiDoc = pendingApi.value;
  const mode = target.value;
  if (!apiDoc || !mode || busy.value) return;
  const pid = targetProjectId.value;
  const fid = targetFolderId.value;
  const proj = targetProjects.value.find((p) => p.id === pid);
  if (!proj) {
    store.notify(t("apictx.needTarget"), "err");
    return;
  }
  if (mode === "move" && pid === apiDoc.project_id && fid === apiDoc.folder_id) {
    store.notify(t("apictx.sameTarget"), "err");
    return;
  }
  busy.value = true;
  try {
    if (mode === "copy") {
      await api.saveApi({ ...apiDoc, id: 0, project_id: pid, folder_id: fid, created_at: "", updated_at: "" });
      await store.reloadTreeFor(apiDoc.project_id);
      if (pid !== apiDoc.project_id) await store.reloadTreeFor(pid);
      store.notify(t("apictx.copiedTo", { project: proj.name }), "ok");
    } else {
      const saved = await api.saveApi({ ...apiDoc, project_id: pid, folder_id: fid });
      for (const tab of store.tabs) {
        if (tab.api_id === apiDoc.id) {
          tab.project_id = saved.project_id;
          tab.folder_id = saved.folder_id;
        }
      }
      await store.reloadTreeFor(apiDoc.project_id);
      if (pid !== apiDoc.project_id) await store.reloadTreeFor(pid);
      store.notify(t("apictx.moved", { name: saved.name, project: proj.name }), "ok");
    }
    target.value = null;
    pendingApi.value = null;
  } catch (e) {
    store.notify(t("apictx.saveFailed", { err: errText(e) }), "err");
  } finally {
    busy.value = false;
  }
}
</script>

<template>
  <Teleport to="body">
    <!-- 右键菜单 -->
    <div v-if="menu && !target" ref="menuRef" class="ctx-menu" :style="menuStyle" role="menu" @contextmenu.prevent>
      <button type="button" class="ctx-item" role="menuitem" @click="share">
        <span class="ctx-ico" aria-hidden="true">
          <svg viewBox="0 0 24 24" width="16" height="16" fill="none" stroke="currentColor" stroke-width="1.7" stroke-linecap="round" stroke-linejoin="round">
            <path v-for="d in ICONS.share" :key="d" :d="d" />
          </svg>
        </span>
        <span class="ctx-text">{{ t("apictx.share") }}</span>
      </button>
      <button type="button" class="ctx-item" role="menuitem" @click="copyCode('curl')">
        <span class="ctx-ico" aria-hidden="true">
          <svg viewBox="0 0 24 24" width="16" height="16" fill="none" stroke="currentColor" stroke-width="1.7" stroke-linecap="round" stroke-linejoin="round">
            <path v-for="d in ICONS.curl" :key="d" :d="d" />
          </svg>
        </span>
        <span class="ctx-text">{{ t("apictx.copyCurl") }}</span>
      </button>
      <button type="button" class="ctx-item" role="menuitem" @click="copyCode('fetch')">
        <span class="ctx-ico" aria-hidden="true">
          <svg viewBox="0 0 24 24" width="16" height="16" fill="none" stroke="currentColor" stroke-width="1.7" stroke-linecap="round" stroke-linejoin="round">
            <path v-for="d in ICONS.fetch" :key="d" :d="d" />
          </svg>
        </span>
        <span class="ctx-text">{{ t("apictx.copyFetch") }}</span>
      </button>

      <div class="ctx-sep" role="separator"></div>

      <button type="button" class="ctx-item" role="menuitem" @click="openTarget('copy')">
        <span class="ctx-ico" aria-hidden="true">
          <svg viewBox="0 0 24 24" width="16" height="16" fill="none" stroke="currentColor" stroke-width="1.7" stroke-linecap="round" stroke-linejoin="round">
            <path v-for="d in ICONS.project" :key="d" :d="d" />
          </svg>
        </span>
        <span class="ctx-text">{{ t("apictx.copyToProject") }}</span>
      </button>
      <button type="button" class="ctx-item" role="menuitem" @click="openTarget('move')">
        <span class="ctx-ico" aria-hidden="true">
          <svg viewBox="0 0 24 24" width="16" height="16" fill="none" stroke="currentColor" stroke-width="1.7" stroke-linecap="round" stroke-linejoin="round">
            <path v-for="d in ICONS.move" :key="d" :d="d" />
          </svg>
        </span>
        <span class="ctx-text">{{ t("apictx.moveTo") }}</span>
      </button>
      <button type="button" class="ctx-item" role="menuitem" @click="copyUrl">
        <span class="ctx-ico" aria-hidden="true">
          <svg viewBox="0 0 24 24" width="16" height="16" fill="none" stroke="currentColor" stroke-width="1.7" stroke-linecap="round" stroke-linejoin="round">
            <path v-for="d in ICONS.copy" :key="d" :d="d" />
          </svg>
        </span>
        <span class="ctx-text">{{ t("apictx.copyUrl") }}</span>
      </button>
      <button type="button" class="ctx-item" role="menuitem" @click="cloneApi">
        <span class="ctx-ico" aria-hidden="true">
          <svg viewBox="0 0 24 24" width="16" height="16" fill="none" stroke="currentColor" stroke-width="1.7" stroke-linecap="round" stroke-linejoin="round">
            <path v-for="d in ICONS.clone" :key="d" :d="d" />
          </svg>
        </span>
        <span class="ctx-text">{{ t("apictx.clone") }}</span>
      </button>

      <div class="ctx-sep" role="separator"></div>

      <button type="button" class="ctx-item danger" role="menuitem" @click="removeApi">
        <span class="ctx-ico" aria-hidden="true">
          <svg viewBox="0 0 24 24" width="16" height="16" fill="none" stroke="currentColor" stroke-width="1.7" stroke-linecap="round" stroke-linejoin="round">
            <path v-for="d in ICONS.trash" :key="d" :d="d" />
          </svg>
        </span>
        <span class="ctx-text">{{ t("apictx.delete") }}</span>
      </button>
    </div>

    <!-- 复制到其他项目 / 移动至 的目标选择弹窗 -->
    <div v-if="target" class="ctx-modal-mask" @pointerdown.self="cancelTarget">
      <div class="ctx-modal" role="dialog" aria-modal="true">
        <div class="ctx-modal-head">
          <span>{{ target === "move" ? t("apictx.targetTitleMove") : t("apictx.targetTitleCopy") }}</span>
          <span class="spacer"></span>
          <button type="button" class="ctx-x" :aria-label="t('common.close')" @click="cancelTarget">×</button>
        </div>
        <div class="ctx-modal-body">
          <p class="ctx-modal-tip muted small">{{ t("apictx.targetPrompt") }}</p>
          <div class="ctx-modal-api">
            <span class="method" :class="`m-${pendingApi?.method || 'GET'}`">{{ pendingApi?.method }}</span>
            <span class="ellipsis">{{ pendingApi?.name }}</span>
          </div>
          <div class="field">
            <label>{{ t("apictx.targetProject") }}</label>
            <select v-model.number="targetProjectId" class="select" @change="onTargetProjectChange">
              <option v-for="p in targetProjects" :key="p.id" :value="p.id">{{ p.name }}</option>
            </select>
          </div>
          <div class="field">
            <label>{{ t("apictx.targetFolder") }}</label>
            <select v-model.number="targetFolderId" class="select">
              <option :value="0">{{ t("apictx.rootFolder") }}</option>
              <option v-for="f in targetFolders" :key="f.id" :value="f.id">{{ folderLabel(f) }}</option>
            </select>
          </div>
        </div>
        <div class="ctx-modal-foot">
          <button type="button" class="btn" @click="cancelTarget">{{ t("common.cancel") }}</button>
          <button type="button" class="btn primary" :disabled="busy" @click="confirmTarget">
            {{ target === "move" ? t("apictx.confirmMove") : t("apictx.confirmCopy") }}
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
  width: 204px;
  padding: 5px;
  display: flex;
  flex-direction: column;
  gap: 1px;
  background: var(--panel);
  border: 1px solid var(--border-strong);
  border-radius: 9px;
  box-shadow: 0 10px 30px var(--modal-shadow);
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
  width: 420px;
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
.ctx-modal-api .method {
  width: 46px;
  flex: none;
  font-size: 12px;
}
.ctx-modal-foot {
  display: flex;
  justify-content: flex-end;
  gap: 8px;
  padding: 10px 18px 14px;
  border-top: 1px solid var(--border);
}
</style>
