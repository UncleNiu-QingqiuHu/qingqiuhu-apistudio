<script setup lang="ts">
import { computed, nextTick, onMounted, onUnmounted, ref, watch } from "vue";
import { t, type MessageKey } from "../i18n";
import { errText, useAppStore } from "../stores/app";
import type { Folder, KV, ReqMode, RequestTabState, SharedParams } from "../types";
import CodeGenDialog from "../dialogs/CodeGenDialog.vue";
import AssertEditor from "./AssertEditor.vue";
import AuthEditor from "./AuthEditor.vue";
import CasesPanel from "./CasesPanel.vue";
import DesignPanel from "./DesignPanel.vue";
import JsonCodeEditor from "./JsonCodeEditor.vue";
import KvEditor from "./KvEditor.vue";
import MethodSelect from "./MethodSelect.vue";
import MockPanel from "./MockPanel.vue";
import PerfPanel from "./PerfPanel.vue";
import ResponsePane from "./ResponsePane.vue";

const props = defineProps<{ tab: RequestTabState }>();
const store = useAppStore();
const codegenOpen = ref(false);

const MODES: { key: ReqMode; labelKey: MessageKey }[] = [
  { key: "design", labelKey: "req.mode.design" },
  { key: "debug", labelKey: "req.mode.debug" },
  { key: "cases", labelKey: "req.mode.cases" },
  { key: "perf", labelKey: "req.mode.perf" },
  { key: "mock", labelKey: "req.mode.mock" },
];
const STATUSES = ["developing", "done", "modify", "deprecated"] as const;

const statusOpen = ref(false);
const statusRef = ref<HTMLElement | null>(null);
const folderOpen = ref(false);
const folderRef = ref<HTMLElement | null>(null);
const folderBusy = ref(false);
const editingName = ref(false);
const nameDraft = ref("");
const nameInput = ref<HTMLInputElement | null>(null);

const paramCount = computed(() => countEnabled(props.tab.spec.query));
const headerCount = computed(() => countEnabled(props.tab.spec.headers));
const cookieCount = computed(() => countEnabled(props.tab.spec.cookies));
const assertionCount = computed(() => props.tab.spec.assertions.filter((a) => a.enabled).length);

// 统一参数继承链：项目 → 顶层目录 → … → 直接所属目录（低优先级在前），与后端 inherit::effective_spec 规则一致
interface InheritedRow {
  key: string;
  value: string;
  from: string;
}
const inheritChain = computed<{ label: string; shared: SharedParams }[]>(() => {
  const pid = props.tab.project_id;
  const chain: { label: string; shared: SharedParams }[] = [];
  const project = store.projects.find((p) => p.id === pid);
  if (project?.shared) chain.push({ label: t("shared.projectSource", { name: project.name }), shared: project.shared });
  const folders: Folder[] = store.trees[pid]?.folders ?? (pid === store.activeProjectId ? store.folders : []);
  const path: Folder[] = [];
  let fid = props.tab.folder_id;
  for (let depth = 0; depth < 32 && fid > 0; depth++) {
    const folder = folders.find((f) => f.id === fid);
    if (!folder) break;
    path.unshift(folder);
    fid = folder.parent_id;
  }
  for (const folder of path) {
    if (folder.shared) chain.push({ label: t("shared.folderSource", { name: folder.name }), shared: folder.shared });
  }
  return chain;
});

function sameParamKey(a: string, b: string, caseInsensitive: boolean): boolean {
  return caseInsensitive ? a.toLowerCase() === b.toLowerCase() : a === b;
}

function inheritedRows(kind: "headers" | "query" | "cookies"): InheritedRow[] {
  const ci = kind !== "query";
  const merged: InheritedRow[] = [];
  for (const layer of inheritChain.value) {
    for (const item of layer.shared[kind]) {
      const key = item.key.trim();
      if (!key) continue;
      const pos = merged.findIndex((r) => sameParamKey(r.key, key, ci));
      if (item.enabled) {
        if (pos >= 0) merged[pos] = { key: merged[pos].key, value: item.value, from: layer.label };
        else merged.push({ key, value: item.value, from: layer.label });
      } else if (pos >= 0) {
        merged.splice(pos, 1);
      }
    }
  }
  const own = kind === "headers" ? props.tab.spec.headers : kind === "query" ? props.tab.spec.query : props.tab.spec.cookies;
  return merged.filter((row) => !own.some((o) => o.key.trim() && sameParamKey(o.key.trim(), row.key, ci)));
}

const inheritedHeaders = computed(() => inheritedRows("headers"));
const inheritedQuery = computed(() => inheritedRows("query"));
const inheritedCookies = computed(() => inheritedRows("cookies"));
const currentInherited = computed(() => {
  if (props.tab.reqTab === "headers") return inheritedHeaders.value;
  if (props.tab.reqTab === "params") return inheritedQuery.value;
  if (props.tab.reqTab === "cookies") return inheritedCookies.value;
  return [];
});

// 认证为整体配置：接口自身已选择认证方式（非 none）时不显示继承；否则取继承链中最近一层已配置的统一认证
const inheritedAuth = computed<{ kind: string; detail: string; from: string } | null>(() => {
  const own = props.tab.spec.auth;
  if (own && own.auth_type && own.auth_type !== "none") return null;
  for (let i = inheritChain.value.length - 1; i >= 0; i--) {
    const layer = inheritChain.value[i];
    const auth = layer.shared.auth;
    if (!auth || !auth.auth_type || auth.auth_type === "none") continue;
    let kind = "";
    let detail = "";
    if (auth.auth_type === "bearer") {
      kind = t("shared.authBearer");
      detail = auth.bearer_token;
    } else if (auth.auth_type === "basic") {
      kind = t("shared.authBasic");
      detail = `${auth.basic_username}${auth.basic_password ? " / ••••••" : ""}`;
    } else if (auth.auth_type === "apikey") {
      kind = t("shared.authApikey");
      const where = auth.api_key_in === "query" ? "query" : "header";
      detail = `${auth.api_key_name || "Key"} (${where}): ${auth.api_key_value}`;
    } else if (auth.auth_type === "oauth2") {
      kind = t("shared.authOAuth2");
      detail = auth.oauth2_add_to === "query" ? `${auth.oauth2_query_name || "access_token"}: ${auth.oauth2_token}` : `${auth.oauth2_header_prefix || "Bearer"} ${auth.oauth2_token}`;
    } else {
      continue;
    }
    return { kind, detail, from: layer.label };
  }
  return null;
});

// 标签切换时复用同一个 RequestTab 实例（避免整块重建），仅收起只属于旧标签的临时浮层与编辑态
watch(
  () => props.tab.key,
  () => {
    statusOpen.value = false;
    folderOpen.value = false;
    editingName.value = false;
    codegenOpen.value = false;
  },
);

// 接口所属目录：从当前标签所属项目的目录树快照里取数，按层级深度优先展开供下拉选择
interface FolderOption {
  id: number;
  depth: number;
  name: string;
  path: string;
}
const folderOptions = computed<FolderOption[]>(() => {
  const pid = props.tab.project_id || store.activeProjectId;
  const list: Folder[] = store.trees[pid]?.folders ?? (pid === store.activeProjectId ? store.folders : []);
  const out: FolderOption[] = [];
  const walk = (parentId: number, depth: number, prefix: string) => {
    if (depth > 32) return;
    for (const f of list.filter((x) => x.parent_id === parentId)) {
      const path = prefix ? `${prefix} / ${f.name}` : f.name;
      out.push({ id: f.id, depth, name: f.name, path });
      walk(f.id, depth + 1, path);
    }
  };
  walk(0, 0, "");
  return out;
});
const currentFolder = computed<FolderOption | null>(() => folderOptions.value.find((f) => f.id === props.tab.folder_id) ?? null);
const activeFolderId = computed(() => (currentFolder.value ? props.tab.folder_id : 0));
const folderPath = computed(() => currentFolder.value?.path ?? t("apictx.rootFolder"));
// 胶囊上根目录用短文案，避免在功能区被挤压成省略号；完整称呼留在 title 与下拉里
const folderText = computed(() => currentFolder.value?.path ?? t("req.folder.rootLabel"));

function toggleStatusMenu() {
  if (!statusOpen.value) folderOpen.value = false;
  statusOpen.value = !statusOpen.value;
}

function toggleFolderMenu() {
  if (!folderOpen.value) statusOpen.value = false;
  folderOpen.value = !folderOpen.value;
}

/**
 * 选择接口归属目录：已保存且无未保存改动的接口直接落库并刷新目录树（与侧栏「移动至」一致），
 * 新建标签或存在其它未保存改动时只更新标签上的目录并标记未保存，随「保存」一并提交。
 */
async function pickFolder(id: number) {
  folderOpen.value = false;
  if (folderBusy.value || props.tab.folder_id === id) return;
  props.tab.folder_id = id;
  if (props.tab.api_id && !props.tab.dirty) {
    folderBusy.value = true;
    try {
      const ok = await store.saveTab(props.tab);
      if (!ok) mark();
    } finally {
      folderBusy.value = false;
    }
    return;
  }
  mark();
}

/** 在当前所选目录下新建子目录，并在创建成功后直接把接口归属到该目录。 */
async function newFolder() {
  if (folderBusy.value) return;
  folderOpen.value = false;
  const parent = currentFolder.value;
  const name = await store.askText(
    t("req.folder.newTitle"),
    parent ? t("req.folder.newPromptIn", { folder: parent.path }) : t("req.folder.newPrompt"),
    t("req.folder.newDefault"),
  );
  if (!name || !name.trim()) return;
  try {
    const saved = await store.createFolder(props.tab.project_id || store.activeProjectId, parent?.id ?? 0, name.trim());
    await pickFolder(saved.id);
  } catch (e) {
    store.notify(errText(e), "err");
  }
}

function countEnabled(rows: KV[]): number {
  return rows.filter((r) => r.enabled && r.key.trim()).length;
}

function statusLabel(value: string): string {
  return t(`req.status.${value}` as MessageKey);
}

const bodyPlaceholder = computed(() => {
  switch (props.tab.spec.body_type) {
    case "json":
      return '{\n  "name": "{{name}}"\n}';
    case "graphql":
      return '{\n  "query": "query { me { id name } }",\n  "variables": {}\n}';
    case "xml":
      return "<root><name>{{name}}</name></root>";
    case "binary":
      return t("req.bodyPh.binary");
    default:
      return t("req.bodyPh.default");
  }
});

function mark() {
  store.touch(props.tab);
}

function onProtoChange(e: Event) {
  const value = (e.target as HTMLSelectElement).value === "http2" ? "http2" : "http1.1";
  pickHttpVersion(value);
}

function pickHttpVersion(value: "http1.1" | "http2") {
  if ((props.tab.spec.http_version || "http1.1") === value) return;
  props.tab.spec.http_version = value;
  mark();
}

function send() {
  void store.sendTab(props.tab);
}

function save() {
  void store.saveTab(props.tab);
}

function onUrlEnter() {
  if (props.tab.mode === "debug") send();
}

function onKeydown(e: KeyboardEvent) {
  if (props.tab.mode !== "debug") return;
  if ((e.ctrlKey || e.metaKey) && e.key === "Enter") {
    e.preventDefault();
    e.stopPropagation();
    send();
  }
}

function pickStatus(s: string) {
  statusOpen.value = false;
  if (props.tab.status === s) return;
  props.tab.status = s;
  mark();
}

async function startNameEdit() {
  nameDraft.value = props.tab.name;
  editingName.value = true;
  await nextTick();
  nameInput.value?.focus();
  nameInput.value?.select();
}

function commitName() {
  if (!editingName.value) return;
  const next = nameDraft.value.trim();
  if (next && next !== props.tab.name) {
    props.tab.name = next;
    mark();
  }
  editingName.value = false;
}

function cancelName() {
  editingName.value = false;
}

function onDocPointerDown(e: PointerEvent) {
  const target = e.target as Node;
  if (statusOpen.value && statusRef.value && !statusRef.value.contains(target)) statusOpen.value = false;
  if (folderOpen.value && folderRef.value && !folderRef.value.contains(target)) folderOpen.value = false;
}

onMounted(() => document.addEventListener("pointerdown", onDocPointerDown, true));
onUnmounted(() => document.removeEventListener("pointerdown", onDocPointerDown, true));
</script>

<template>
  <div class="rt" @keydown="onKeydown">
    <!-- 功能区：设计 / 调试 / 接口用例 / 一键压测 / Mock + 接口状态 + 修改接口名 -->
    <div class="mode-bar">
      <div class="mode-tabs" role="tablist">
        <button
          v-for="m in MODES"
          :key="m.key"
          type="button"
          class="mode-tab"
          :class="{ active: tab.mode === m.key }"
          role="tab"
          :aria-selected="tab.mode === m.key"
          @click="tab.mode = m.key"
        >
          {{ t(m.labelKey) }}
        </button>
      </div>
      <span class="mode-sep" aria-hidden="true"></span>
      <div ref="statusRef" class="status-dd">
        <button
          type="button"
          class="status-btn"
          :class="`st-${tab.status}`"
          :title="t('req.status.title')"
          :aria-expanded="statusOpen"
          @click="toggleStatusMenu"
        >
          <span class="status-dot"></span>
          <span>{{ statusLabel(tab.status) }}</span>
          <span class="status-caret" aria-hidden="true">▾</span>
        </button>
        <div v-if="statusOpen" class="status-menu" role="menu">
          <button
            v-for="s in STATUSES"
            :key="s"
            type="button"
            role="menuitem"
            class="status-opt"
            :class="{ active: tab.status === s }"
            @click="pickStatus(s)"
          >
            <span class="status-dot" :class="`st-${s}`"></span>{{ statusLabel(s) }}
          </button>
        </div>
      </div>
      <!-- 接口所属目录：标签页内直接切换，已保存接口切换后立即落库，未保存标签随保存一并提交 -->
      <div ref="folderRef" class="folder-dd" @keydown.esc.stop="folderOpen = false">
        <button
          type="button"
          class="folder-btn"
          :class="{ 'is-root': !currentFolder }"
          :title="`${t('req.folder.title')}：${folderPath}`"
          :aria-label="t('req.folder.title')"
          aria-haspopup="menu"
          :aria-expanded="folderOpen"
          :disabled="folderBusy"
          @click="toggleFolderMenu"
        >
          <svg
            class="folder-ico"
            viewBox="0 0 24 24"
            width="13"
            height="13"
            fill="none"
            stroke="currentColor"
            stroke-width="1.8"
            stroke-linecap="round"
            stroke-linejoin="round"
            aria-hidden="true"
          >
            <path d="M3 7a2 2 0 0 1 2-2h5l2 2h7a2 2 0 0 1 2 2v8a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2Z" />
          </svg>
          <span class="folder-cur">{{ folderText }}</span>
          <span class="status-caret" aria-hidden="true">▾</span>
        </button>
        <div v-if="folderOpen" class="folder-menu" role="menu">
          <div class="folder-menu-head">{{ t("req.folder.menuTitle") }}</div>
          <div class="folder-list">
            <button
              type="button"
              role="menuitemradio"
              :aria-checked="activeFolderId === 0"
              class="folder-opt"
              :class="{ active: activeFolderId === 0 }"
              :title="t('req.folder.rootHint')"
              @click="pickFolder(0)"
            >
              <svg
                class="folder-ico"
                viewBox="0 0 24 24"
                width="13"
                height="13"
                fill="none"
                stroke="currentColor"
                stroke-width="1.8"
                stroke-linecap="round"
                stroke-linejoin="round"
                aria-hidden="true"
              >
                <path d="M3 7a2 2 0 0 1 2-2h5l2 2h7a2 2 0 0 1 2 2v8a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2Z" />
              </svg>
              <span class="folder-name">{{ t("apictx.rootFolder") }}</span>
              <span v-if="activeFolderId === 0" class="folder-check" aria-hidden="true">✓</span>
            </button>
            <button
              v-for="f in folderOptions"
              :key="f.id"
              type="button"
              role="menuitemradio"
              :aria-checked="activeFolderId === f.id"
              class="folder-opt"
              :class="{ active: activeFolderId === f.id }"
              :style="{ paddingLeft: `${8 + f.depth * 14}px` }"
              :title="f.path"
              @click="pickFolder(f.id)"
            >
              <svg
                class="folder-ico"
                viewBox="0 0 24 24"
                width="13"
                height="13"
                fill="none"
                stroke="currentColor"
                stroke-width="1.8"
                stroke-linecap="round"
                stroke-linejoin="round"
                aria-hidden="true"
              >
                <path d="M3 7a2 2 0 0 1 2-2h5l2 2h7a2 2 0 0 1 2 2v8a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2Z" />
              </svg>
              <span class="folder-name">{{ f.name }}</span>
              <span v-if="activeFolderId === f.id" class="folder-check" aria-hidden="true">✓</span>
            </button>
            <div v-if="!folderOptions.length" class="folder-empty">{{ t("req.folder.empty") }}</div>
          </div>
          <div class="folder-sep" role="separator"></div>
          <button type="button" role="menuitem" class="folder-opt folder-new" @click="newFolder">
            <svg
              class="folder-ico"
              viewBox="0 0 24 24"
              width="13"
              height="13"
              fill="none"
              stroke="currentColor"
              stroke-width="2"
              stroke-linecap="round"
              aria-hidden="true"
            >
              <path d="M12 5v14M5 12h14" />
            </svg>
            <span class="folder-name">{{ t("req.folder.new") }}</span>
          </button>
        </div>
      </div>
      <div class="name-edit">
        <template v-if="editingName">
          <input
            ref="nameInput"
            v-model="nameDraft"
            class="name-input"
            :title="t('req.renameHint')"
            @keydown.enter.prevent="commitName"
            @keydown.esc.prevent="cancelName"
            @blur="commitName"
          />
        </template>
        <button
          v-else
          type="button"
          class="api-name"
          :title="`${t('req.renameTitle')}：${t('req.renameHint')}`"
          :aria-label="t('req.renameTitle')"
          @click="startNameEdit"
        >
          <span class="ellipsis">{{ tab.name }}</span>
          <svg
            class="name-pen"
            viewBox="0 0 24 24"
            width="12"
            height="12"
            fill="none"
            stroke="currentColor"
            stroke-width="2"
            stroke-linecap="round"
            stroke-linejoin="round"
            aria-hidden="true"
          >
            <path d="M12 20h9" />
            <path d="M16.5 3.5a2.12 2.12 0 0 1 3 3L7 19l-4 1 1-4Z" />
          </svg>
        </button>
        <span v-if="tab.dirty" class="pill warn">{{ t("req.unsaved") }}</span>
        <span v-if="tab.api_id" class="muted small mono">#{{ tab.api_id }}</span>
      </div>
      <span class="spacer"></span>
      <button type="button" class="btn sm" :title="t('req.codegenTitle')" @click="codegenOpen = true">{{ t("req.codegen") }}</button>
    </div>

    <!-- 接口类型 + URL + 发送 / 保存 -->
    <div class="url-row" @input="mark" @change="mark">
      <MethodSelect v-model="tab.spec.method" />
      <input
        v-model="tab.spec.url"
        class="input url-input mono"
        :placeholder="t('req.urlPh')"
        @keydown.enter.prevent="onUrlEnter"
      />
      <select
        class="select proto-select mono"
        :value="tab.spec.http_version === 'http2' ? 'http2' : 'http1.1'"
        :title="t('req.httpVersion')"
        :aria-label="t('req.httpVersion')"
        @change="onProtoChange"
      >
        <option value="http1.1">HTTP/1.1</option>
        <option value="http2">HTTP/2</option>
      </select>
      <button v-if="tab.mode === 'debug'" type="button" class="btn primary send-btn" :disabled="tab.sending" @click="send">
        {{ tab.sending ? t("req.sending") : t("req.send") }}
      </button>
      <button v-if="tab.mode === 'debug' || tab.mode === 'design'" type="button" class="btn save-btn" @click="save">
        {{ t("req.save") }}
      </button>
    </div>

    <!-- 调试：字段页签 → 字段值设置区 → 响应区 -->
    <template v-if="tab.mode === 'debug'">
      <div class="tabs param-tabs" role="tablist">
        <button type="button" class="tab" :class="{ active: tab.reqTab === 'headers' }" @click="tab.reqTab = 'headers'">
          {{ t("req.tab.headers") }} <em v-if="headerCount">{{ headerCount }}</em>
        </button>
        <button type="button" class="tab" :class="{ active: tab.reqTab === 'params' }" @click="tab.reqTab = 'params'">
          {{ t("req.tab.params") }} <em v-if="paramCount">{{ paramCount }}</em>
        </button>
        <button type="button" class="tab" :class="{ active: tab.reqTab === 'body' }" @click="tab.reqTab = 'body'">
          {{ t("req.tab.body") }} <em v-if="tab.spec.body_type !== 'none'">●</em>
        </button>
        <button type="button" class="tab" :class="{ active: tab.reqTab === 'auth' }" @click="tab.reqTab = 'auth'">
          {{ t("req.tab.auth") }} <em v-if="tab.spec.auth.auth_type !== 'none'">●</em>
        </button>
        <button type="button" class="tab" :class="{ active: tab.reqTab === 'cookies' }" @click="tab.reqTab = 'cookies'">
          {{ t("req.tab.cookies") }} <em v-if="cookieCount">{{ cookieCount }}</em>
        </button>
        <button type="button" class="tab" :class="{ active: tab.reqTab === 'pre' }" @click="tab.reqTab = 'pre'">
          {{ t("req.tab.pre") }} <em v-if="tab.spec.pre_script.trim()">●</em>
        </button>
        <button type="button" class="tab" :class="{ active: tab.reqTab === 'post' }" @click="tab.reqTab = 'post'">
          {{ t("req.tab.post") }} <em v-if="tab.spec.post_script.trim()">●</em>
        </button>
        <button type="button" class="tab" :class="{ active: tab.reqTab === 'assertions' }" @click="tab.reqTab = 'assertions'">
          {{ t("req.tab.assertions") }} <em v-if="assertionCount">{{ assertionCount }}</em>
        </button>
      </div>

      <div class="param-body" @input="mark" @change="mark">
        <div v-if="currentInherited.length" class="inherit-box">
          <div class="inherit-title">{{ t("req.inheritTitle", { n: currentInherited.length }) }}</div>
          <div v-for="(r, i) in currentInherited" :key="`${r.key}-${i}`" class="inherit-row">
            <span class="inherit-key mono" :title="r.key">{{ r.key }}</span>
            <span class="inherit-val mono ellipsis" :title="r.value">{{ r.value }}</span>
            <span class="inherit-from ellipsis" :title="r.from">{{ r.from }}</span>
          </div>
        </div>
        <div v-if="tab.reqTab === 'headers'">
          <p class="hint">{{ t("req.headersHint") }}</p>
          <KvEditor v-model:rows="tab.spec.headers" :key-placeholder="t('kv.headerName')" :value-placeholder="t('kv.headerValue')" show-description show-type />
        </div>

        <div v-else-if="tab.reqTab === 'params'">
          <p class="hint">{{ t("req.paramsHint") }}</p>
          <KvEditor v-model:rows="tab.spec.query" :key-placeholder="t('kv.paramName')" :value-placeholder="t('kv.paramValue')" show-description show-type />
        </div>

        <div v-else-if="tab.reqTab === 'body'">
          <div class="row body-type-row">
            <label class="muted small">{{ t("req.bodyType") }}</label>
            <select v-model="tab.spec.body_type" class="select body-type-select">
              <option value="none">{{ t("req.body.none") }}</option>
              <option value="json">application/json</option>
              <option value="xml">application/xml</option>
              <option value="text">text/plain</option>
              <option value="html">text/html</option>
              <option value="form_data">multipart/form-data</option>
              <option value="urlencoded">application/x-www-form-urlencoded</option>
              <option value="graphql">{{ t("req.body.graphql") }}</option>
              <option value="binary">{{ t("req.body.binary") }}</option>
            </select>
          </div>
          <p v-if="tab.spec.body_type === 'none'" class="hint">{{ t("req.bodyNoneHint") }}</p>
          <template v-else-if="tab.spec.body_type === 'form_data'">
            <p class="hint">{{ t("req.formHint") }}</p>
            <KvEditor v-model:rows="tab.spec.form_data" :key-placeholder="t('kv.fieldName')" :value-placeholder="t('kv.formValuePh')" show-description show-type />
          </template>
          <template v-else-if="tab.spec.body_type === 'urlencoded'">
            <p class="hint">{{ t("req.urlencodedHint") }}</p>
            <KvEditor v-model:rows="tab.spec.urlencoded" :key-placeholder="t('kv.fieldName')" :value-placeholder="t('kv.fieldValue')" show-description show-type />
          </template>
          <template v-else-if="tab.spec.body_type === 'json' || tab.spec.body_type === 'graphql'">
            <JsonCodeEditor v-model="tab.spec.body" :placeholder="bodyPlaceholder" :rows="9" />
          </template>
          <template v-else>
            <textarea v-model="tab.spec.body" class="code-area" rows="9" :placeholder="bodyPlaceholder"></textarea>
            <p v-if="tab.spec.body_type === 'binary'" class="hint">{{ t("req.binaryHint") }}</p>
          </template>
        </div>

        <div v-else-if="tab.reqTab === 'auth'">
          <div v-if="inheritedAuth" class="inherit-box">
            <div class="inherit-title">{{ t("req.inheritAuthTitle") }}</div>
            <div class="inherit-row">
              <span class="inherit-key mono">{{ inheritedAuth.kind }}</span>
              <span class="inherit-val mono ellipsis" :title="inheritedAuth.detail">{{ inheritedAuth.detail }}</span>
              <span class="inherit-from ellipsis" :title="inheritedAuth.from">{{ inheritedAuth.from }}</span>
            </div>
          </div>
          <AuthEditor v-model="tab.spec.auth" />
        </div>

        <div v-else-if="tab.reqTab === 'cookies'">
          <p class="hint">{{ t("req.cookiesHint") }}</p>
          <KvEditor v-model:rows="tab.spec.cookies" :key-placeholder="t('kv.cookieName')" :value-placeholder="t('kv.cookieValue')" show-description show-type />
        </div>

        <div v-else-if="tab.reqTab === 'pre'">
          <p class="hint">{{ t("req.preHint") }}</p>
          <textarea v-model="tab.spec.pre_script" class="code-area" rows="10" :placeholder="t('req.prePh')"></textarea>
        </div>

        <div v-else-if="tab.reqTab === 'post'">
          <p class="hint">{{ t("req.postHint") }}</p>
          <textarea v-model="tab.spec.post_script" class="code-area" rows="10" :placeholder="t('req.postPh')"></textarea>
        </div>

        <div v-else>
          <p class="hint">{{ t("req.assertHint") }}</p>
          <AssertEditor v-model="tab.spec.assertions" />
        </div>
      </div>

      <div class="resp-wrap">
        <ResponsePane :tab="tab" />
      </div>
    </template>

    <DesignPanel v-else-if="tab.mode === 'design'" :tab="tab" />
    <CasesPanel v-else-if="tab.mode === 'cases'" :tab="tab" />
    <PerfPanel v-else-if="tab.mode === 'perf'" :tab="tab" />
    <MockPanel v-else :tab="tab" />

    <CodeGenDialog v-model:open="codegenOpen" :spec="tab.spec" />
  </div>
</template>

<style scoped>
.rt {
  display: flex;
  flex-direction: column;
  height: 100%;
  min-height: 0;
  background: var(--panel);
}
.mode-bar {
  flex: none;
  display: flex;
  align-items: center;
  gap: 10px;
  min-height: 44px;
  padding: 0 14px;
  border-bottom: 1px solid var(--border);
  white-space: nowrap;
}
.mode-tabs {
  flex: none;
  display: flex;
  align-items: stretch;
  height: 44px;
}
.mode-tab {
  border: none;
  border-bottom: 2px solid transparent;
  background: transparent;
  color: var(--text-2);
  padding: 0 12px;
  font-family: inherit;
  font-size: 14px;
  cursor: pointer;
  white-space: nowrap;
  transition: color 0.12s, border-color 0.12s;
}
.mode-tab:hover {
  color: var(--text);
}
.mode-tab.active {
  color: var(--primary);
  font-weight: 600;
  border-bottom-color: var(--primary);
}
.mode-sep {
  flex: none;
  width: 1px;
  height: 20px;
  background: var(--border);
}
.status-dd {
  position: relative;
  flex: none;
}
.folder-dd {
  position: relative;
  /* 目录胶囊可随工具栏收窄而省略，避免长目录名把右侧名称与操作挤出功能区 */
  flex: 0 1 auto;
  min-width: 92px;
  max-width: 190px;
}
.status-btn,
.folder-btn {
  display: inline-flex;
  align-items: center;
  gap: 6px;
  height: 28px;
  padding: 0 10px;
  border: 1px solid var(--border);
  border-radius: 99px;
  background: var(--panel);
  color: var(--text-2);
  font-family: inherit;
  font-size: 12.5px;
  cursor: pointer;
}
.status-btn:hover,
.folder-btn:hover {
  border-color: var(--border-strong);
  color: var(--text);
}
.status-btn:disabled,
.folder-btn:disabled {
  opacity: 0.6;
  cursor: default;
}
.folder-btn {
  flex-direction: row;
  gap: 5px;
  padding: 0 9px;
  max-width: 100%;
  min-width: 0;
}
.folder-btn.is-root {
  color: var(--muted);
}
.folder-ico {
  flex: none;
  color: var(--muted);
}
.folder-cur {
  min-width: 0;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}
.folder-menu {
  position: absolute;
  top: calc(100% + 4px);
  left: 0;
  z-index: 60;
  min-width: 210px;
  max-width: 320px;
  padding: 4px;
  display: flex;
  flex-direction: column;
  gap: 2px;
  background: var(--panel);
  border: 1px solid var(--border-strong);
  border-radius: 8px;
  box-shadow: 0 8px 24px var(--modal-shadow);
}
.folder-menu-head {
  padding: 4px 8px 2px;
  font-size: 11.5px;
  color: var(--muted);
}
.folder-list {
  max-height: 280px;
  overflow: auto;
  display: flex;
  flex-direction: column;
  gap: 1px;
}
.folder-opt {
  display: flex;
  align-items: center;
  gap: 7px;
  width: 100%;
  padding: 6px 8px;
  border: none;
  border-radius: 6px;
  background: transparent;
  color: var(--text);
  font-family: inherit;
  font-size: 13px;
  text-align: left;
  cursor: pointer;
  white-space: nowrap;
}
.folder-opt:hover {
  background: var(--row-hover);
}
.folder-opt.active {
  color: var(--primary);
  font-weight: 600;
}
.folder-opt.active .folder-ico {
  color: var(--primary);
}
.folder-name {
  flex: 1;
  min-width: 0;
  overflow: hidden;
  text-overflow: ellipsis;
}
.folder-check {
  flex: none;
  font-size: 12px;
}
.folder-empty {
  padding: 6px 8px;
  font-size: 12px;
  color: var(--muted);
}
.folder-sep {
  height: 1px;
  margin: 4px 6px;
  background: var(--border);
}
.folder-new {
  color: var(--text-2);
}
.folder-new:hover {
  color: var(--primary);
}
.status-dot {
  flex: none;
  width: 7px;
  height: 7px;
  border-radius: 50%;
  background: var(--muted);
}
.st-developing > .status-dot,
.status-dot.st-developing {
  background: var(--primary);
}
.st-done > .status-dot,
.status-dot.st-done {
  background: var(--ok);
}
.st-modify > .status-dot,
.status-dot.st-modify {
  background: #f59e0b;
}
.st-deprecated > .status-dot,
.status-dot.st-deprecated {
  background: #ef4444;
}
.status-caret {
  font-size: 10px;
  color: var(--muted);
}
.status-menu {
  position: absolute;
  top: calc(100% + 4px);
  left: 0;
  z-index: 60;
  min-width: 124px;
  padding: 4px;
  display: flex;
  flex-direction: column;
  gap: 2px;
  background: var(--panel);
  border: 1px solid var(--border-strong);
  border-radius: 8px;
  box-shadow: 0 8px 24px var(--modal-shadow);
}
.status-opt {
  display: flex;
  align-items: center;
  gap: 7px;
  padding: 6px 9px;
  border: none;
  border-radius: 6px;
  background: transparent;
  color: var(--text);
  font-family: inherit;
  font-size: 13px;
  text-align: left;
  cursor: pointer;
  white-space: nowrap;
}
.status-opt:hover {
  background: var(--row-hover);
}
.status-opt.active {
  color: var(--primary);
  font-weight: 600;
}
.name-edit {
  display: flex;
  align-items: center;
  gap: 6px;
  min-width: 0;
  flex: 0 1 auto;
}
.api-name {
  display: inline-flex;
  align-items: center;
  gap: 5px;
  max-width: 280px;
  min-width: 0;
  padding: 3px 6px;
  border: none;
  border-radius: 5px;
  background: transparent;
  color: var(--text);
  font-family: inherit;
  font-size: 14px;
  font-weight: 600;
  cursor: pointer;
}
.api-name:hover {
  background: var(--row-hover);
  color: var(--primary);
}
.name-pen {
  flex: none;
  opacity: 0.55;
}
.api-name:hover .name-pen {
  opacity: 1;
}
.name-input {
  width: 240px;
  height: 28px;
  padding: 0 8px;
  border: 1px solid var(--primary);
  border-radius: 5px;
  background: var(--input-bg);
  color: var(--text);
  font-family: inherit;
  font-size: 13.5px;
  font-weight: 600;
  outline: none;
  box-shadow: 0 0 0 2px var(--focus-ring);
}
.url-row {
  flex: none;
  display: flex;
  align-items: center;
  gap: 8px;
  padding: 10px 14px;
  border-bottom: 1px solid var(--border);
}
.url-input {
  flex: 1;
  min-width: 0;
  height: 38px;
  font-size: 14px;
  background: var(--url-input-bg);
}
.proto-select {
  flex: none;
  width: auto;
  height: 38px;
  padding: 0 6px;
  font-size: 12px;
  color: var(--text-2);
  cursor: pointer;
}
.proto-select:hover {
  color: var(--text);
  border-color: var(--border-strong);
}
.send-btn {
  height: 38px;
  min-width: 84px;
  font-weight: 600;
}
.save-btn {
  height: 38px;
}
.param-tabs {
  padding: 0 10px 0 12px;
  flex: none;
}
.param-tabs em {
  font-style: normal;
  color: var(--primary);
  font-size: 12.5px;
  margin-left: 3px;
}
.param-body {
  flex: 1 1 0;
  min-height: 110px;
  overflow: auto;
  padding: 12px 16px;
}
.resp-wrap {
  flex: 1.3 1 0;
  min-height: 210px;
  border-top: 1px solid var(--border);
  display: flex;
  flex-direction: column;
  min-width: 0;
}
.body-type-row {
  margin-bottom: 10px;
}
.body-type-select {
  width: 280px;
}
.hint {
  margin: 0 0 10px;
  font-size: 13px;
  color: var(--muted);
  line-height: 1.7;
}
.inherit-box {
  margin: 0 0 10px;
  padding: 8px 10px;
  border: 1px dashed var(--border-strong);
  border-radius: 8px;
  background: var(--panel-2);
  display: flex;
  flex-direction: column;
  gap: 5px;
}
.inherit-title {
  font-size: 12px;
  color: var(--muted);
}
.inherit-row {
  display: flex;
  align-items: center;
  gap: 8px;
  min-width: 0;
  font-size: 12.5px;
}
.inherit-key {
  flex: none;
  max-width: 40%;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
  color: var(--text);
  font-weight: 600;
}
.inherit-val {
  flex: 1;
  min-width: 0;
  color: var(--text-2);
}
.inherit-from {
  flex: none;
  max-width: 40%;
  font-size: 11.5px;
  color: var(--muted);
}
</style>
