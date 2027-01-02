<script setup lang="ts">
import { computed, inject, onMounted, onUnmounted, ref } from "vue";
import { api } from "../api";
import FolderNode from "./FolderNode.vue";
import { t } from "../i18n";
import { emptySpec, errText, useAppStore } from "../stores/app";
import { paneLayoutKey } from "../composables/usePaneLayout";
import { treeSearchKey } from "../composables/useTreeSearch";
import type { ApiDoc, RequestSpec } from "../types";

const emit = defineEmits<{ (e: "open-import"): void }>();
const store = useAppStore();
const layout = inject(paneLayoutKey);
const search = inject(treeSearchKey);
if (!layout || !search) throw new Error("AppSidebar 必须挂载在 App 内部（缺少布局或搜索状态注入）");
const { sidebarWidth, sideDragging, startSideResize, resetSidebarWidth } = layout;
const {
  searching,
  visibleExamples,
  visibleFolders,
  visibleRootFolders,
  visibleRootApis,
  searchEmpty,
  examplesFolder,
  rootFolders,
  rootApis,
  revealFolderIds,
  globalSearching,
  matchedApis,
} = search;

// 置顶示例接口分组默认展开
const examplesOpen = ref(true);
// 接口树头部「+」新建面板（新建接口 / GraphQL / 目录 与 cURL、文件导入）
const newMenuOpen = ref(false);
const sideNewRef = ref<HTMLElement | null>(null);
const newAddRef = ref<HTMLElement | null>(null);
const newPanelPos = ref({ x: 0, y: 0 });
const newPanelStyle = computed(() => {
  const w = 392;
  const x = Math.max(8, Math.min(newPanelPos.value.x - 40, window.innerWidth - w - 8));
  const y = Math.max(8, Math.min(newPanelPos.value.y, window.innerHeight - 344));
  return { left: `${x}px`, top: `${y}px` };
});
// 根目录 cURL 导入弹窗
const curlOpen = ref(false);
const curlText = ref("");
const curlError = ref("");
const curlBusy = ref(false);

function toggleNewMenu() {
  if (!store.activeProject) return;
  if (!newMenuOpen.value) {
    const r = newAddRef.value?.getBoundingClientRect();
    if (r) newPanelPos.value = { x: r.left, y: r.bottom + 8 };
  }
  newMenuOpen.value = !newMenuOpen.value;
}

/** 新建面板打开时，点击面板区域外任意位置关闭（捕获阶段判断，避免与冒泡顺序耦合）。 */
function onSideDocPointerDown(e: PointerEvent) {
  if (newMenuOpen.value) {
    const el = sideNewRef.value;
    if (el && !el.contains(e.target as Node)) newMenuOpen.value = false;
  }
}

onMounted(() => document.addEventListener("pointerdown", onSideDocPointerDown, true));
onUnmounted(() => document.removeEventListener("pointerdown", onSideDocPointerDown, true));

function openExamplesMenu(e: MouseEvent) {
  if (examplesFolder.value) store.openFolderMenu(examplesFolder.value, e.clientX, e.clientY);
}

function openQuickstart() {
  store.goto("quickstart");
}

async function onProjectChange(e: Event) {
  const id = Number((e.target as HTMLSelectElement).value);
  if (id) await store.selectProject(id);
}

async function newProject() {
  const name = await store.askText(t("app.newProjectTitle"), t("app.newProjectPrompt"), t("app.newProjectDefault"));
  if (!name || !name.trim()) return;
  try {
    await store.createProject(name.trim());
  } catch (err) {
    store.notify(errText(err), "err");
  }
}

function openProjectEdit() {
  if (store.activeProject) store.openProjectEdit(store.activeProject);
}

function pickNew(kind: "api" | "folder") {
  newMenuOpen.value = false;
  if (kind === "api") newRootApi();
  else void newRootFolder();
}

function newGraphqlRoot() {
  newMenuOpen.value = false;
  if (!store.activeProject) {
    store.notify(t("store.needProject"), "err");
    return;
  }
  store.createTab({
    folderId: 0,
    name: t("side.graphqlName"),
    prefill: {
      method: "POST",
      body_type: "graphql",
      body: '{\n  "query": "",\n  "variables": {}\n}',
    },
  });
}

function openCurlImport() {
  newMenuOpen.value = false;
  curlText.value = "";
  curlError.value = "";
  curlOpen.value = true;
}

function openImportDialog() {
  newMenuOpen.value = false;
  emit("open-import");
}

function curlSuggestName(url: string): string {
  const clean = url.replace(/^(\{\{[^}]+\}\})+/, "").split("#")[0].split("?")[0];
  const m = clean.match(/^https?:\/\/[^/]+(\/.*)?$/i);
  const path = m ? (m[1] ?? "") : clean;
  const seg = path.split("/").filter(Boolean).pop() ?? "";
  if (!seg) return t("side.curlDefaultName");
  try {
    return decodeURIComponent(seg);
  } catch {
    return seg;
  }
}

async function confirmCurlImport() {
  if (curlBusy.value) return;
  const pid = store.activeProjectId;
  if (!pid) {
    store.notify(t("store.needProject"), "err");
    return;
  }
  const text = curlText.value.trim();
  curlError.value = "";
  if (!/^curl\b/i.test(text) && !/^https?:\/\//i.test(text)) {
    curlError.value = t("side.curlNeed");
    return;
  }
  curlBusy.value = true;
  try {
    let spec: RequestSpec;
    if (/^https?:\/\//i.test(text)) {
      spec = { ...emptySpec(), url: text };
    } else {
      spec = await api.parseCurl(text);
    }
    const saved = await api.saveApi({
      id: 0,
      project_id: pid,
      folder_id: 0,
      name: curlSuggestName(spec.url),
      description: "",
      status: "developing",
      sort_order: 0,
      created_at: "",
      updated_at: "",
      ...spec,
    });
    await store.reloadTreeFor(saved.project_id || pid);
    curlOpen.value = false;
    store.notify(t("side.curlSaved", { name: saved.name }), "ok");
    await store.openApi(saved);
  } catch (err) {
    curlError.value = t("side.curlInvalid", { err: errText(err) });
  } finally {
    curlBusy.value = false;
  }
}

async function newRootFolder() {
  if (!store.activeProject) {
    store.notify(t("store.needProject"), "err");
    return;
  }
  const name = await store.askText(t("app.newFolderTitle"), t("app.newFolderPrompt"), t("app.newFolderDefault"));
  if (!name || !name.trim()) return;
  try {
    await store.createFolder(store.activeProjectId, 0, name.trim());
  } catch (err) {
    store.notify(errText(err), "err");
  }
}

function newRootApi() {
  store.createTab({ folderId: 0 });
}

function openApiRow(apiDoc: ApiDoc) {
  void store.openApi(apiDoc);
}

function openApiMenu(apiDoc: ApiDoc, e: MouseEvent) {
  store.openApiMenu(apiDoc, e.clientX, e.clientY);
}

function openApiMenuAt(apiDoc: ApiDoc, e: MouseEvent) {
  const r = (e.currentTarget as HTMLElement).getBoundingClientRect();
  store.openApiMenu(apiDoc, Math.round(r.left), Math.round(r.bottom + 4));
}

/** 当前打开的请求对应的接口行高亮为激活态。 */
function isActiveApi(apiDoc: ApiDoc): boolean {
  return store.activeTab?.api_id === apiDoc.id;
}
</script>

<template>
    <aside class="sidebar" :style="{ width: `${sidebarWidth}px` }">
      <div class="side-head">
        <select class="select side-proj-select" :value="store.activeProjectId" :title="t('top.projectPrefix', { name: store.activeProject?.name ?? '' })" @change="onProjectChange">
          <option v-if="!store.projects.length" :value="0">{{ t("top.noProject") }}</option>
          <option v-for="p in store.projects" :key="p.id" :value="p.id">{{ p.name }}</option>
        </select>
        <button class="btn sm side-head-btn" :title="t('top.newProject')" @click="newProject">{{ t("top.newProject") }}</button>
        <button class="btn sm side-head-btn" :title="t('top.editProject')" :disabled="!store.activeProject" @click="openProjectEdit">{{ t("top.edit") }}</button>
        <div ref="sideNewRef" class="side-new">
          <button
            ref="newAddRef"
            class="search-add"
            type="button"
            :title="t('side.newMenuTitle')"
            :aria-label="t('side.newMenuTitle')"
            :aria-expanded="newMenuOpen"
            :disabled="!store.activeProject"
            @click="toggleNewMenu"
          >
            <svg viewBox="0 0 24 24" width="17" height="17" fill="none" stroke="currentColor" stroke-width="2.4" stroke-linecap="round" aria-hidden="true">
              <path d="M12 5v14M5 12h14" />
            </svg>
          </button>
          <div v-if="newMenuOpen" class="new-panel" :style="newPanelStyle" role="menu">
            <div class="new-panel-title">{{ t("side.addPanelTitle") }}</div>
            <div class="new-grid">
              <button type="button" class="new-card" role="menuitem" @click="pickNew('api')">
                <span class="new-badge badge-http" aria-hidden="true">H</span>
                <span class="ellipsis">{{ t("side.newHttp") }}</span>
              </button>
              <button type="button" class="new-card" role="menuitem" @click="newGraphqlRoot">
                <span class="new-badge badge-gql" aria-hidden="true">G</span>
                <span class="ellipsis">{{ t("side.newGraphql") }}</span>
              </button>
              <button type="button" class="new-card span2" role="menuitem" @click="pickNew('folder')">
                <span class="new-badge badge-dir" aria-hidden="true">
                  <svg viewBox="0 0 24 24" width="13" height="13" fill="none" stroke="currentColor" stroke-width="1.9" stroke-linecap="round" stroke-linejoin="round">
                    <path d="M3 7a2 2 0 0 1 2-2h5l2 2h7a2 2 0 0 1 2 2v8a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2Z" />
                  </svg>
                </span>
                <span class="ellipsis">{{ t("side.newFolderTitle") }}</span>
              </button>
            </div>
            <div class="new-panel-title">{{ t("side.importTitle") }}</div>
            <div class="new-grid">
              <button type="button" class="new-card" role="menuitem" @click="openCurlImport">
                <span class="new-badge badge-curl" aria-hidden="true">
                  <svg viewBox="0 0 24 24" width="13" height="13" fill="none" stroke="currentColor" stroke-width="1.9" stroke-linecap="round" stroke-linejoin="round">
                    <path d="M12 3v12" />
                    <path d="m7 10 5 5 5-5" />
                    <path d="M4 17v2a2 2 0 0 0 2 2h12a2 2 0 0 0 2-2v-2" />
                  </svg>
                </span>
                <span class="ellipsis">{{ t("side.importCurl") }}</span>
              </button>
              <button type="button" class="new-card" role="menuitem" :title="t('side.importOtherHint')" @click="openImportDialog">
                <span class="new-badge badge-file" aria-hidden="true">
                  <svg viewBox="0 0 24 24" width="13" height="13" fill="none" stroke="currentColor" stroke-width="1.9" stroke-linecap="round" stroke-linejoin="round">
                    <path d="M14 3v5h5" />
                    <path d="M6 3h8l5 5v11a2 2 0 0 1-2 2H6a2 2 0 0 1-2-2V5a2 2 0 0 1 2-2Z" />
                  </svg>
                </span>
                <span class="ellipsis">{{ t("side.importOther") }}</span>
              </button>
            </div>
          </div>
        </div>
      </div>
      <div class="side-scroll">
        <button
          type="button"
          class="qs-entry"
          :class="{ active: store.currentView === 'quickstart' }"
          :title="t('quick.entry')"
          @click="openQuickstart"
        >
          <span class="qs-ico" aria-hidden="true">?</span>
          <span class="ellipsis qs-entry-text">{{ t("quick.entry") }}</span>
        </button>

        <template v-if="!globalSearching">

          <div v-if="examplesFolder && (!searching || visibleExamples.length)" class="examples-block">
            <div class="tree-row examples-head" @click="examplesOpen = !examplesOpen" @contextmenu.prevent.stop="openExamplesMenu">
              <span class="caret">{{ examplesOpen ? "▾" : "▸" }}</span>
              <span class="tree-name ellipsis" :title="t('side.examplesTitle')">{{ t("side.examplesTitle") }}</span>
            </div>
            <template v-if="examplesOpen">
              <div
                v-for="api in visibleExamples"
                :key="api.id"
                class="tree-row api-row examples-api"
                :class="{ active: isActiveApi(api) }"
                @click="openApiRow(api)"
                @contextmenu.prevent.stop="openApiMenu(api, $event)"
              >
                <span class="method" :class="`m-${api.method}`">{{ api.method }}</span>
                <span class="tree-name ellipsis" :title="api.url">{{ api.name }}</span>
                <span class="tree-actions" @click.stop>
                  <button
                    type="button"
                    class="row-more"
                    :title="t('node.moreActions')"
                    :aria-label="t('node.moreActions')"
                    @click="openApiMenuAt(api, $event)"
                  >
                    <svg viewBox="0 0 24 24" width="15" height="15" fill="currentColor" aria-hidden="true">
                      <circle cx="5" cy="12" r="1.6" />
                      <circle cx="12" cy="12" r="1.6" />
                      <circle cx="19" cy="12" r="1.6" />
                    </svg>
                  </button>
                </span>
              </div>
              <div v-if="!visibleExamples.length" class="tree-empty">{{ t("side.examplesEmpty") }}</div>
            </template>
          </div>

          <div v-if="!searching || !searchEmpty" class="tree-sep" aria-hidden="true"></div>

          <template v-if="store.activeProject">
            <FolderNode
              v-for="f in visibleRootFolders"
              :key="f.id"
              :folder="f"
              :depth="0"
              :project-id="store.activeProjectId"
              :folders="visibleFolders"
              :apis="matchedApis"
              :force-expand="searching"
              :reveal-ids="revealFolderIds"
            />
            <div
              v-for="api in visibleRootApis"
              :key="api.id"
              class="tree-row api-row root-api"
              :class="{ active: isActiveApi(api) }"
              @click="openApiRow(api)"
              @contextmenu.prevent.stop="openApiMenu(api, $event)"
            >
              <span class="method" :class="`m-${api.method}`">{{ api.method }}</span>
              <span class="tree-name ellipsis" :title="api.url">{{ api.name }}</span>
              <span class="tree-actions" @click.stop>
                <button
                  type="button"
                  class="row-more"
                  :title="t('node.moreActions')"
                  :aria-label="t('node.moreActions')"
                  @click="openApiMenuAt(api, $event)"
                >
                  <svg viewBox="0 0 24 24" width="15" height="15" fill="currentColor" aria-hidden="true">
                    <circle cx="5" cy="12" r="1.6" />
                    <circle cx="12" cy="12" r="1.6" />
                    <circle cx="19" cy="12" r="1.6" />
                  </svg>
                </button>
              </span>
            </div>
            <div v-if="searchEmpty" class="side-search-empty">{{ t("side.searchEmpty") }}</div>
            <div v-else-if="!searching && !rootFolders.length && !rootApis.length" class="empty side-empty">
              <span>{{ t("side.projectEmpty") }}</span>
              <button class="btn sm" @click="newRootApi">{{ t("side.firstApi") }}</button>
            </div>
          </template>
          <div v-else class="empty side-empty">
            <span>{{ t("side.noProjects") }}</span>
            <button class="btn sm primary" @click="newProject">{{ t("top.newProject") }}</button>
          </div>
        </template>
        <button v-if="store.activeProject" type="button" class="side-new-api" @click="newRootApi">
          <svg viewBox="0 0 24 24" width="15" height="15" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" aria-hidden="true">
            <path d="M12 5v14M5 12h14" />
          </svg>
          <span>{{ t("side.newApiBtn") }}</span>
        </button>
      </div>
      <div class="side-foot">
        <span class="muted small">{{ t("side.foot", { apis: store.apis.length, folders: store.folders.length }) }}</span>
        <span class="muted small side-foot-projects">{{ t("side.footProjects", { projects: store.projects.length }) }}</span>
      </div>
    </aside>

    <div
      class="side-resizer"
      :class="{ dragging: sideDragging }"
      role="separator"
      aria-orientation="vertical"
      :aria-label="t('side.resizeTitle')"
      :title="t('side.resizeTitle')"
      @pointerdown="startSideResize"
      @dblclick="resetSidebarWidth"
    ></div>

    <div v-if="curlOpen" class="modal-mask" @click.self="curlOpen = false">
      <div class="modal wide">
        <div class="modal-head">{{ t("side.curlTitle") }}</div>
        <div class="modal-body">
          <p class="muted small" style="margin: 0 0 8px; line-height: 1.6">{{ t("side.curlTip") }}</p>
          <textarea
            v-model="curlText"
            class="textarea code-area"
            rows="7"
            :placeholder="t('side.curlPh')"
            @input="curlError = ''"
          ></textarea>
          <div v-if="curlError" class="pill err" style="margin-top: 8px">{{ curlError }}</div>
        </div>
        <div class="modal-foot">
          <button class="btn" @click="curlOpen = false">{{ t("common.cancel") }}</button>
          <button class="btn primary" :disabled="curlBusy" @click="confirmCurlImport">{{ t("common.save") }}</button>
        </div>
      </div>
    </div>
</template>

<style scoped>

.sidebar {
  width: 304px;
  flex: none;
  background: var(--sidebar-bg);
  border-right: 1px solid var(--sidebar-border);
  display: flex;
  flex-direction: column;
  min-height: 0;
  overflow: hidden;
  transition: background 0.15s, border-color 0.15s;
}

.sidebar > * {
  min-width: 0;
}

.side-resizer {
  position: relative;
  flex: none;
  width: 8px;
  margin: 0 -4px;
  z-index: 40;
  cursor: col-resize;
  touch-action: none;
}

.side-resizer::after {
  content: "";
  position: absolute;
  top: 0;
  bottom: 0;
  left: 3px;
  width: 2px;
  background: transparent;
  transition: background 0.15s;
}

.side-resizer:hover::after,
.side-resizer.dragging::after {
  background: var(--primary);
}

.side-head {
  display: flex;
  align-items: center;
  flex-wrap: nowrap;
  gap: 6px;
  height: 52px;
  padding: 0 10px 0 14px;
  border-bottom: 1px solid var(--sidebar-border);
  flex: none;
}

/* 接口树顶部的项目下拉与「新建项目 / 编辑 / +」行 */
.side-proj-select {
  flex: 1;
  min-width: 0;
  height: 30px;
  font-size: 12.5px;
  padding-left: 8px;
  padding-right: 20px;
}

.side-head-btn {
  flex: none;
  height: 30px;
  padding: 0 8px;
  font-size: 12px;
}

.search-add {
  flex: none;
  width: 32px;
  height: 32px;
  display: inline-flex;
  align-items: center;
  justify-content: center;
  padding: 0;
  border: none;
  border-radius: 7px;
  background: #ff8a00;
  color: #fff;
  cursor: pointer;
  transition: background 0.12s;
}

.search-add:hover {
  background: #ea7a00;
}

.search-add:disabled {
  opacity: 0.5;
  cursor: not-allowed;
}

.search-add:focus-visible {
  outline: none;
  box-shadow: 0 0 0 2px var(--focus-ring);
}

.side-search-empty {
  padding: 18px 10px;
  color: var(--muted);
  font-size: 12.5px;
  text-align: center;
}

.side-new {
  position: relative;
  flex: none;
}

.new-panel {
  position: fixed;
  z-index: 220;
  width: 392px;
  max-width: calc(100vw - 16px);
  padding: 12px;
  display: flex;
  flex-direction: column;
  gap: 8px;
  background: var(--panel);
  border: 1px solid var(--border-strong);
  border-radius: 12px;
  box-shadow: 0 14px 36px var(--modal-shadow);
  cursor: default;
}

.new-panel-title {
  font-size: 12.5px;
  color: var(--muted);
  padding: 2px 2px 0;
}

.new-grid {
  display: grid;
  grid-template-columns: 1fr 1fr;
  gap: 8px;
}

.new-card {
  display: flex;
  align-items: center;
  gap: 9px;
  min-width: 0;
  height: 42px;
  padding: 0 10px;
  border: 1px solid var(--border);
  border-radius: 8px;
  background: var(--panel);
  color: var(--text);
  font-family: inherit;
  font-size: 13.5px;
  text-align: left;
  cursor: pointer;
  transition: border-color 0.12s, background 0.12s;
}

.new-card:hover {
  border-color: var(--primary);
  background: var(--row-hover);
}

.new-card:focus-visible {
  outline: none;
  border-color: var(--primary);
  box-shadow: 0 0 0 2px var(--focus-ring);
}

.new-card.span2 {
  grid-column: 1 / -1;
}

.new-badge {
  flex: none;
  width: 22px;
  height: 22px;
  display: inline-flex;
  align-items: center;
  justify-content: center;
  border-radius: 6px;
  color: #fff;
  font-size: 11.5px;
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

.badge-curl {
  background: #f97316;
}

.badge-file {
  background: #3b82f6;
}

.side-new-menu {
  position: absolute;
  top: calc(100% + 4px);
  right: 0;
  z-index: 50;
  min-width: 120px;
  padding: 4px;
  display: flex;
  flex-direction: column;
  gap: 2px;
  background: var(--panel);
  border: 1px solid var(--border-strong);
  border-radius: 8px;
  box-shadow: 0 8px 24px var(--modal-shadow);
}

.side-new-menu button {
  display: flex;
  align-items: center;
  gap: 8px;
  padding: 7px 10px;
  border: none;
  border-radius: 6px;
  background: transparent;
  color: var(--text);
  font-size: 13px;
  text-align: left;
  white-space: nowrap;
  cursor: pointer;
}

.side-new-menu button:hover {
  background: var(--row-hover);
}

.side-scroll {
  flex: 1;
  overflow-y: auto;
  overflow-x: hidden;
  padding: 8px 6px;
  min-height: 0;
  min-width: 0;
}

/* 接口树末尾的虚线「新建接口」按钮：跟随树内容排布，随内容增长自动下移并在滚动区内滚动 */
.side-new-api {
  display: flex;
  align-items: center;
  justify-content: center;
  gap: 6px;
  width: 100%;
  height: 38px;
  margin: 12px 0 6px;
  padding: 0 10px;
  border: 1px dashed #ff8a00;
  border-radius: 8px;
  background: transparent;
  color: #ff8a00;
  font-family: inherit;
  font-size: 13px;
  cursor: pointer;
  transition: border-color 0.12s, color 0.12s, background 0.12s;
}

.side-new-api:hover {
  border-color: #ea7a00;
  color: #ea7a00;
  background: rgba(255, 138, 0, 0.1);
}

.side-new-api:focus-visible {
  outline: none;
  border-color: #ff8a00;
  box-shadow: 0 0 0 2px var(--focus-ring);
}

.side-foot {
  height: 36px;
  display: flex;
  flex-direction: row;
  align-items: center;
  justify-content: flex-start;
  gap: 8px;
  padding: 0 14px;
  border-top: 1px solid var(--sidebar-border);
  flex: none;
  white-space: nowrap;
  overflow: hidden;
}

.side-foot > span {
  min-width: 0;
  overflow: hidden;
  text-overflow: ellipsis;
}

.side-empty {
  padding: 30px 12px;
}

.qs-entry {
  display: flex;
  align-items: center;
  gap: 8px;
  width: 100%;
  height: 34px;
  padding: 0 8px 0 6px;
  margin-bottom: 6px;
  border: none;
  border-radius: 6px;
  background: transparent;
  color: var(--primary);
  font-size: 14px;
  font-weight: 600;
  text-align: left;
  cursor: pointer;
}

.qs-entry:hover {
  background: var(--row-hover);
}

.qs-entry.active {
  background: var(--row-hover);
  color: var(--primary);
}

.qs-ico {
  flex: none;
  display: inline-flex;
  align-items: center;
  justify-content: center;
  width: 18px;
  height: 18px;
  border-radius: 50%;
  background: var(--primary);
  color: #fff;
  font-size: 11.5px;
  font-weight: 700;
}

.qs-entry-text {
  flex: 1;
  min-width: 0;
}

.examples-block {
  margin-top: 6px;
}

.tree-sep {
  height: 1px;
  margin: 8px 6px;
  background: var(--sidebar-border);
}

.tree-row {
  display: flex;
  align-items: center;
  gap: 7px;
  height: 34px;
  padding: 0 6px;
  border-radius: 6px;
  cursor: pointer;
  user-select: none;
  min-width: 0;
}

.tree-row:hover {
  background: var(--row-hover);
}

.caret {
  width: 14px;
  flex: none;
  color: var(--muted);
  font-size: 12px;
}

.tree-name {
  flex: 1;
  font-size: 14px;
}

.tree-actions {
  display: none;
  gap: 4px;
  flex: none;
}

.tree-row:hover .tree-actions {
  display: flex;
}

.mini {
  border: none;
  background: var(--btn-bg);
  border-radius: 4px;
  font-size: 11.5px;
  padding: 2px 6px;
  cursor: pointer;
  color: var(--text-2);
  box-shadow: 0 0 0 1px var(--border);
}

.mini:hover {
  color: var(--primary);
}

.mini.danger:hover {
  color: var(--danger);
}

.tree-empty {
  color: var(--muted);
  font-size: 12.5px;
  padding: 4px 0 4px 22px;
}

.examples-head .tree-name {
  font-weight: 600;
}

.api-row {
  padding-left: 10px;
}

.api-row.active,
.api-row.active:hover {
  background: var(--primary-soft);
}

.api-row.active .tree-name {
  color: var(--primary);
  font-weight: 600;
}

.examples-api {
  padding-left: 22px;
}

.api-row .method {
  flex: none;
  width: 46px;
  font-size: 12px;
}
</style>
