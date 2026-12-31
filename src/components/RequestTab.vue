<script setup lang="ts">
import { computed, nextTick, onMounted, onUnmounted, ref, watch } from "vue";
import { t, type MessageKey } from "../i18n";
import { useAppStore } from "../stores/app";
import type { Folder, KV, ReqMode, RequestTabState, SharedParams } from "../types";
import CodeGenDialog from "../dialogs/CodeGenDialog.vue";
import AssertEditor from "./AssertEditor.vue";
import AuthEditor from "./AuthEditor.vue";
import CasesPanel from "./CasesPanel.vue";
import DesignPanel from "./DesignPanel.vue";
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
  const folders: Folder[] = store.trees[pid]?.folders ?? store.folders;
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
    editingName.value = false;
    codegenOpen.value = false;
  },
);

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
  if (!statusOpen.value) return;
  const el = statusRef.value;
  if (el && !el.contains(e.target as Node)) statusOpen.value = false;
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
          @click="statusOpen = !statusOpen"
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
          <KvEditor v-model:rows="tab.spec.headers" :key-placeholder="t('kv.headerName')" :value-placeholder="t('kv.headerValue')" show-description />
        </div>

        <div v-else-if="tab.reqTab === 'params'">
          <p class="hint">{{ t("req.paramsHint") }}</p>
          <KvEditor v-model:rows="tab.spec.query" :key-placeholder="t('kv.paramName')" :value-placeholder="t('kv.paramValue')" show-description />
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
            <KvEditor v-model:rows="tab.spec.form_data" :key-placeholder="t('kv.fieldName')" :value-placeholder="t('kv.formValuePh')" show-description />
          </template>
          <template v-else-if="tab.spec.body_type === 'urlencoded'">
            <p class="hint">{{ t("req.urlencodedHint") }}</p>
            <KvEditor v-model:rows="tab.spec.urlencoded" :key-placeholder="t('kv.fieldName')" :value-placeholder="t('kv.fieldValue')" show-description />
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
          <KvEditor v-model:rows="tab.spec.cookies" :key-placeholder="t('kv.cookieName')" :value-placeholder="t('kv.cookieValue')" show-description />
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
.status-btn {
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
.status-btn:hover {
  border-color: var(--border-strong);
  color: var(--text);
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
