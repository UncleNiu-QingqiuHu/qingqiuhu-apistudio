<script setup lang="ts">
import { computed, onMounted, onUnmounted, ref, watch } from "vue";
import { api } from "../api";
import { t } from "../i18n";
import { errText, useAppStore } from "../stores/app";
import type { MockRule, RequestTabState } from "../types";
import { copyText, deepClone } from "../utils";
import KvEditor from "./KvEditor.vue";

const props = defineProps<{ tab: RequestTabState }>();
const store = useAppStore();
const METHODS = ["ANY", "GET", "POST", "PUT", "DELETE", "PATCH", "HEAD", "OPTIONS"];

const rules = ref<MockRule[]>([]);
const current = ref<MockRule | null>(null);
const port = ref(store.settings.mock_port || 3658);
const busy = ref(false);
const saving = ref(false);
const showAll = ref(false);
let timer: number | undefined;

const derivedPath = computed(() => extractPath(props.tab.spec.url));
const visibleRules = computed(() => (showAll.value ? rules.value : rules.value.filter((r) => ruleMatches(r.path, derivedPath.value))));
const mockUrl = computed(() => `http://127.0.0.1:${store.mockStatus.port}${current.value?.path || derivedPath.value}`);

/** 从请求 URL 提取路径：去掉 {{变量}} 前缀、协议与主机、查询串与锚点。 */
function extractPath(raw: string): string {
  let s = (raw || "").trim();
  if (!s) return "/";
  s = s.replace(/^(\{\{[^}]+\}\})+/, "");
  s = s.replace(/^https?:\/\/[^/]+/i, "");
  s = s.split("#")[0].split("?")[0];
  if (!s.startsWith("/")) s = `/${s}`;
  return s;
}

/** 与后端 mock.rs 的匹配规则保持一致：精确路径或以 * 结尾的前缀。 */
function ruleMatches(rulePath: string, path: string): boolean {
  const rp = rulePath.trim();
  if (rp.endsWith("*")) return path.startsWith(rp.slice(0, -1));
  return path === rp;
}

async function load() {
  if (!store.activeProjectId) {
    rules.value = [];
    return;
  }
  try {
    rules.value = await api.listMockRules(store.activeProjectId);
    if (current.value && !rules.value.some((r) => r.id === current.value?.id)) current.value = null;
  } catch (e) {
    store.notify(errText(e), "err");
  }
}

async function refreshStatus() {
  try {
    store.mockStatus = await api.mockStatus();
    if (store.mockStatus.running) port.value = store.mockStatus.port;
  } catch {
    /* 状态轮询失败不打扰用户 */
  }
}

onMounted(async () => {
  await load();
  await refreshStatus();
  timer = window.setInterval(refreshStatus, 2500);
});
onUnmounted(() => {
  if (timer) window.clearInterval(timer);
});
watch(
  () => store.activeProjectId,
  () => {
    current.value = null;
    void load();
  },
);

function selectRule(r: MockRule) {
  current.value = deepClone(r);
}

async function newFromApi() {
  if (!store.activeProjectId) {
    store.notify(t("reqmock.pickProject"), "err");
    return;
  }
  const response = props.tab.outcome?.response;
  const body = response?.body?.trim() || '{\n  "code": 0,\n  "message": "ok"\n}';
  const contentType = !response
    ? "application/json"
    : response.content_kind === "json"
      ? "application/json"
      : response.content_kind === "html"
        ? "text/html"
        : "text/plain";
  try {
    const saved = await api.saveMockRule({
      id: 0,
      project_id: store.activeProjectId,
      name: t("reqmock.newName", { name: props.tab.name }),
      method: METHODS.includes(props.tab.spec.method) ? props.tab.spec.method : "ANY",
      path: derivedPath.value,
      status_code: 200,
      headers: [{ key: "Content-Type", value: contentType, enabled: true, description: "" }],
      body,
      delay_ms: 0,
      enabled: true,
      created_at: "",
      updated_at: "",
    });
    await load();
    current.value = deepClone(saved);
    await refreshStatus();
    store.notify(t("reqmock.saved"), "ok");
  } catch (e) {
    store.notify(errText(e), "err");
  }
}

async function saveRule() {
  const cur = current.value;
  if (!cur || saving.value) return;
  if (!cur.path.trim()) {
    store.notify(t("reqmock.pathRequired"), "err");
    return;
  }
  saving.value = true;
  try {
    const rawPath = cur.path.trim();
    const saved = await api.saveMockRule({
      ...cur,
      project_id: cur.project_id || store.activeProjectId,
      name: cur.name.trim() || rawPath,
      path: rawPath.startsWith("/") ? rawPath : `/${rawPath}`,
    });
    current.value = deepClone(saved);
    await load();
    await refreshStatus();
    store.notify(t("reqmock.saved"), "ok");
  } catch (e) {
    store.notify(errText(e), "err");
  } finally {
    saving.value = false;
  }
}

async function removeRule(r: MockRule) {
  const ok = await store.askConfirm(t("reqmock.deleteConfirm", { name: r.name }), t("reqmock.deleteTitle"));
  if (!ok) return;
  try {
    await api.deleteMockRule(r.id);
    if (current.value?.id === r.id) current.value = null;
    await load();
    await refreshStatus();
    store.notify(t("reqmock.deleted"), "warn");
  } catch (e) {
    store.notify(errText(e), "err");
  }
}

async function startMock() {
  if (busy.value) return;
  busy.value = true;
  try {
    store.mockStatus = await api.mockStart(port.value);
    store.notify(t("mock.started", { url: store.mockStatus.url }), "ok");
  } catch (e) {
    store.notify(errText(e), "err");
  } finally {
    busy.value = false;
  }
}

async function stopMock() {
  if (busy.value) return;
  busy.value = true;
  try {
    store.mockStatus = await api.mockStop();
    store.notify(t("mock.stoppedMsg"), "ok");
  } catch (e) {
    store.notify(errText(e), "err");
  } finally {
    busy.value = false;
  }
}

async function copyMockUrl() {
  const ok = await copyText(mockUrl.value);
  store.notify(ok ? t("reqmock.copied") : t("common.copyFailed"), ok ? "ok" : "err");
}
</script>

<template>
  <div class="mp">
    <div class="mp-head">
      <div class="mp-heading">
        <div class="mp-title">{{ t("reqmock.title") }}</div>
        <div class="muted small">{{ t("reqmock.desc") }}</div>
      </div>
      <span class="spacer"></span>
      <code class="mp-path mono" :title="derivedPath">{{ t("reqmock.path", { path: derivedPath }) }}</code>
    </div>

    <div class="mp-service">
      <span class="pill" :class="store.mockStatus.running ? 'ok' : ''">
        {{ store.mockStatus.running ? t("mock.running") : t("mock.stopped") }}
      </span>
      <label class="row small">
        <span class="muted">{{ t("mock.port") }}</span>
        <input v-model.number="port" class="input mp-port" type="number" min="1024" max="65535" :disabled="store.mockStatus.running" />
      </label>
      <button v-if="!store.mockStatus.running" type="button" class="btn sm primary" :disabled="busy" @click="startMock">{{ t("mock.start") }}</button>
      <button v-else type="button" class="btn sm danger" :disabled="busy" @click="stopMock">{{ t("mock.stop") }}</button>
      <code class="mp-url mono ellipsis" :title="mockUrl">{{ mockUrl }}</code>
      <button type="button" class="btn sm" @click="copyMockUrl">{{ t("reqmock.copyUrl") }}</button>
      <span class="spacer"></span>
      <button type="button" class="btn sm" @click="store.goto('mock')">{{ t("reqmock.open") }}</button>
    </div>

    <div class="mp-grid">
      <section class="mp-card">
        <div class="mp-card-head">
          <span>{{ showAll ? t("reqmock.allRules") : t("reqmock.rules") }}</span>
          <span class="muted small">{{ t("reqmock.ruleCount", { n: visibleRules.length }) }}</span>
          <span class="spacer"></span>
          <label class="mp-check small muted">
            <input v-model="showAll" type="checkbox" />{{ t("reqmock.allRules") }}
          </label>
        </div>
        <div class="mp-card-body">
          <button type="button" class="btn sm primary mp-new" :disabled="!store.activeProjectId" @click="newFromApi">
            + {{ t("reqmock.newFromApi") }}
          </button>
          <div v-if="!visibleRules.length" class="mp-empty">{{ t("reqmock.empty") }}</div>
          <button
            v-for="r in visibleRules"
            :key="r.id"
            type="button"
            class="mp-rule"
            :class="{ active: current?.id === r.id }"
            @click="selectRule(r)"
          >
            <span class="method" :class="`m-${r.method === 'ANY' ? 'GET' : r.method}`">{{ r.method }}</span>
            <span class="mono ellipsis mp-rule-path" :title="r.path">{{ r.path }}</span>
            <span class="pill" :class="r.enabled ? 'ok' : ''">{{ r.status_code }}</span>
          </button>
        </div>
      </section>

      <section class="mp-card">
        <div class="mp-card-head">
          <span>{{ t("reqmock.editor") }}</span>
          <span class="spacer"></span>
          <button v-if="current" type="button" class="btn sm danger" @click="removeRule(current)">{{ t("reqmock.delete") }}</button>
          <button type="button" class="btn sm primary" :disabled="!current || saving" @click="saveRule">{{ t("reqmock.save") }}</button>
        </div>
        <div class="mp-card-body">
          <div v-if="!current" class="mp-empty">{{ t("mock.pick") }}</div>
          <template v-else>
            <div class="mp-form">
              <div class="field">
                <label>{{ t("mock.name") }}</label>
                <input v-model="current.name" class="input" :placeholder="t('mock.namePh')" />
              </div>
              <div class="field">
                <label>{{ t("mock.method") }}</label>
                <select v-model="current.method" class="select">
                  <option v-for="m in METHODS" :key="m" :value="m">{{ m }}</option>
                </select>
              </div>
              <div class="field">
                <label>{{ t("mock.path") }}</label>
                <input v-model="current.path" class="input mono" :placeholder="t('mock.pathPh')" />
              </div>
              <div class="field">
                <label>{{ t("mock.statusCode") }}</label>
                <input v-model.number="current.status_code" class="input" type="number" min="100" max="599" />
              </div>
              <div class="field">
                <label>{{ t("mock.delay") }}</label>
                <input v-model.number="current.delay_ms" class="input" type="number" min="0" max="60000" />
              </div>
              <div class="field">
                <label>{{ t("mock.enabled") }}</label>
                <label class="mp-enabled">
                  <input v-model="current.enabled" type="checkbox" />
                  <span class="small">{{ t("mock.enabledLabel") }}</span>
                </label>
              </div>
            </div>
            <div class="field">
              <label>{{ t("mock.respHeaders") }}</label>
              <KvEditor v-model:rows="current.headers" :key-placeholder="t('kv.headerName')" :value-placeholder="t('kv.headerValue')" />
            </div>
            <div class="field">
              <label>{{ t("mock.respBody") }}</label>
              <textarea v-model="current.body" class="code-area mp-body" rows="8" placeholder='{"code":0}'></textarea>
            </div>
          </template>
        </div>
      </section>
    </div>
  </div>
</template>

<style scoped>
.mp {
  flex: 1;
  min-height: 0;
  overflow: auto;
  padding: 14px 16px 20px;
  display: flex;
  flex-direction: column;
  gap: 12px;
  background: var(--panel);
}
.mp-head {
  display: flex;
  align-items: center;
  gap: 10px;
  flex-wrap: wrap;
}
.mp-heading {
  display: flex;
  flex-direction: column;
  gap: 3px;
  min-width: 0;
}
.mp-title {
  font-size: 15px;
  font-weight: 650;
}
.mp-path {
  padding: 4px 10px;
  border-radius: 6px;
  background: var(--panel-2);
  border: 1px solid var(--border);
  font-size: 12.5px;
  max-width: 100%;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}
.mp-service {
  display: flex;
  align-items: center;
  gap: 10px;
  flex-wrap: wrap;
  padding: 10px 12px;
  border: 1px solid var(--border);
  border-radius: 8px;
  background: var(--panel-2);
}
.mp-port {
  width: 96px;
  height: 30px;
}
.mp-url {
  max-width: 280px;
  padding: 5px 10px;
  border-radius: 6px;
  border: 1px solid var(--border);
  background: var(--panel);
  font-size: 12.5px;
}
.mp-grid {
  display: grid;
  grid-template-columns: minmax(260px, 0.9fr) minmax(360px, 1.5fr);
  gap: 14px;
  align-items: start;
}
.mp-card {
  border: 1px solid var(--border);
  border-radius: 8px;
  background: var(--panel);
  display: flex;
  flex-direction: column;
  min-width: 0;
}
.mp-card-head {
  display: flex;
  align-items: center;
  gap: 8px;
  padding: 10px 12px;
  border-bottom: 1px solid var(--border);
  font-weight: 600;
  font-size: 13.5px;
  min-height: 44px;
  flex-wrap: wrap;
  row-gap: 6px;
}
.mp-card-body {
  padding: 12px;
  display: flex;
  flex-direction: column;
  gap: 10px;
  min-width: 0;
}
.mp-check {
  display: inline-flex;
  align-items: center;
  gap: 5px;
  cursor: pointer;
  font-weight: 400;
}
.mp-new {
  align-self: flex-start;
}
.mp-empty {
  padding: 24px 12px;
  text-align: center;
  color: var(--muted);
  font-size: 13px;
}
.mp-rule {
  display: flex;
  align-items: center;
  gap: 8px;
  padding: 8px 10px;
  border: 1px solid transparent;
  border-radius: 7px;
  background: transparent;
  color: var(--text);
  font-family: inherit;
  font-size: 13px;
  text-align: left;
  cursor: pointer;
  min-width: 0;
}
.mp-rule:hover {
  background: var(--item-hover);
}
.mp-rule.active {
  background: var(--primary-soft);
  border-color: var(--primary-border);
}
.mp-rule .method {
  width: 46px;
  flex: none;
  font-size: 12px;
}
.mp-rule-path {
  flex: 1;
  min-width: 0;
}
.mp-form {
  display: grid;
  grid-template-columns: repeat(auto-fit, minmax(190px, 1fr));
  gap: 12px;
}
.mp-enabled {
  display: inline-flex;
  align-items: center;
  gap: 6px;
  height: 34px;
  cursor: pointer;
}
.mp-body {
  min-height: 150px;
}
@media (max-width: 980px) {
  .mp-grid {
    grid-template-columns: 1fr;
  }
}
</style>
