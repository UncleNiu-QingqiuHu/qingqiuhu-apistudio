<script setup lang="ts">
import { onMounted, onUnmounted, ref, watch } from "vue";
import { api } from "../api";
import KvEditor from "../components/KvEditor.vue";
import { t } from "../i18n";
import { errText, useAppStore } from "../stores/app";
import type { MockRule } from "../types";
import { copyText, deepClone } from "../utils";

const store = useAppStore();
const rules = ref<MockRule[]>([]);
const current = ref<MockRule | null>(null);
const port = ref(store.settings.mock_port || 3658);
const busy = ref(false);
let timer: number | undefined;

const METHODS = ["ANY", "GET", "POST", "PUT", "DELETE", "PATCH", "HEAD", "OPTIONS"];

function emptyRule(): MockRule {
  return {
    id: 0,
    project_id: store.activeProjectId,
    name: t("mock.newRuleName"),
    method: "GET",
    path: "/api/hello",
    status_code: 200,
    headers: [{ key: "Content-Type", value: "application/json", enabled: true, description: "" }],
    body: '{\n  "code": 0,\n  "message": "ok"\n}',
    delay_ms: 0,
    enabled: true,
    created_at: "",
    updated_at: "",
  };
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

function newRule() {
  if (!store.activeProjectId) {
    store.notify(t("mock.pickProject"), "err");
    return;
  }
  current.value = emptyRule();
}

function selectRule(r: MockRule) {
  current.value = deepClone(r);
}

async function saveRule(): Promise<MockRule | null> {
  const cur = current.value;
  if (!cur) return null;
  if (!cur.path.trim()) {
    store.notify(t("mock.pathRequired"), "err");
    return null;
  }
  try {
    const payload: MockRule = {
      ...cur,
      project_id: cur.project_id || store.activeProjectId,
      name: cur.name.trim() || cur.path.trim(),
      path: cur.path.trim().startsWith("/") ? cur.path.trim() : `/${cur.path.trim()}`,
    };
    const saved = await api.saveMockRule(payload);
    current.value = deepClone(saved);
    await load();
    await refreshStatus();
    store.notify(t("mock.saved"), "ok");
    return saved;
  } catch (e) {
    store.notify(errText(e), "err");
    return null;
  }
}

async function removeRule(r: MockRule) {
  const ok = await store.askConfirm(t("mock.deleteConfirm", { name: r.name }), t("mock.deleteTitle"));
  if (!ok) return;
  try {
    await api.deleteMockRule(r.id);
    if (current.value?.id === r.id) current.value = null;
    await load();
    await refreshStatus();
    store.notify(t("mock.deleted"), "ok");
  } catch (e) {
    store.notify(errText(e), "err");
  }
}

async function start() {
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

async function stop() {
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

async function copyUrl() {
  const ok = await copyText(store.mockStatus.url);
  store.notify(ok ? t("mock.copiedUrl") : t("common.copyFailed"), ok ? "ok" : "err");
}

function formatTime(iso: string): string {
  return iso ? iso.replace("T", " ").slice(11, 19) : "";
}
</script>

<template>
  <div class="view">
    <div class="view-head">
      <h3>{{ t("mock.title") }}</h3>
      <span class="muted small">{{ t("mock.subtitle") }}</span>
      <span class="spacer"></span>
      <button class="btn sm" :disabled="!store.activeProjectId" @click="newRule">{{ t("mock.newRule") }}</button>
    </div>

    <section class="panel status-bar">
      <span class="pill" :class="store.mockStatus.running ? 'ok' : ''">
        {{ store.mockStatus.running ? t("mock.running") : t("mock.stopped") }}
      </span>
      <label class="row small">
        <span class="muted">{{ t("mock.port") }}</span>
        <input v-model.number="port" class="input port-input" type="number" min="1024" max="65535" :disabled="store.mockStatus.running" />
      </label>
      <button v-if="!store.mockStatus.running" class="btn sm primary" :disabled="busy" @click="start">{{ t("mock.start") }}</button>
      <button v-else class="btn sm danger" :disabled="busy" @click="stop">{{ t("mock.stop") }}</button>
      <template v-if="store.mockStatus.running">
        <code class="mock-url">http://127.0.0.1:{{ store.mockStatus.port }}{{ current?.path || "/api/hello" }}</code>
        <button class="btn sm" @click="copyUrl">{{ t("mock.copyUrl") }}</button>
      </template>
      <span class="spacer"></span>
      <span class="muted small">{{ t("mock.rulesSummary", { n: rules.length }) }}</span>
    </section>

    <div class="grid">
      <section class="pane rules">
        <div class="pane-head">{{ t("mock.rules") }}</div>
        <div class="pane-body">
          <div v-if="!rules.length" class="empty">{{ t("mock.emptyRules") }}</div>
          <div v-for="r in rules" :key="r.id" class="rule-item" :class="{ active: current?.id === r.id }" @click="selectRule(r)">
            <span class="method" :class="`m-${r.method === 'ANY' ? 'GET' : r.method}`">{{ r.method }}</span>
            <span class="mono ellipsis rule-path" :title="r.path">{{ r.path }}</span>
            <span class="pill" :class="r.enabled ? 'ok' : ''">{{ r.status_code }}</span>
            <button class="btn xs danger" @click.stop="removeRule(r)">{{ t("mock.delete") }}</button>
          </div>
        </div>
      </section>

      <section class="pane editor">
        <div class="pane-head">
          {{ t("mock.edit") }}
          <span class="spacer"></span>
          <button class="btn sm primary" :disabled="!current" @click="saveRule">{{ t("mock.saveRule") }}</button>
        </div>
        <div class="pane-body pad">
          <div v-if="!current" class="empty">{{ t("mock.pick") }}</div>
          <template v-else>
            <div class="form-grid">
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
                <label class="row" style="height: 28px">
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
              <textarea v-model="current.body" class="code-area" rows="8" placeholder='{"code":0}'></textarea>
            </div>
          </template>
        </div>
      </section>

      <section class="pane logs">
        <div class="pane-head">
          {{ t("mock.logs") }}
          <span class="spacer"></span>
          <span class="muted small">{{ t("mock.recentLogs", { n: store.mockStatus.logs.length }) }}</span>
        </div>
        <div class="pane-body">
          <div v-if="!store.mockStatus.logs.length" class="empty">{{ t("mock.noRequests") }}</div>
          <table v-else class="tbl">
            <thead>
              <tr>
                <th>{{ t("mock.col.time") }}</th>
                <th>{{ t("mock.col.method") }}</th>
                <th>{{ t("mock.col.path") }}</th>
                <th>{{ t("mock.col.rule") }}</th>
                <th>{{ t("mock.col.status") }}</th>
              </tr>
            </thead>
            <tbody>
              <tr v-for="(h, i) in store.mockStatus.logs" :key="i">
                <td class="mono small">{{ formatTime(h.time) }}</td>
                <td class="method">{{ h.method }}</td>
                <td class="mono small ellipsis" style="max-width: 240px" :title="h.path">{{ h.path }}</td>
                <td>
                  <span v-if="h.matched" class="pill ok ellipsis" style="max-width: 120px">{{ h.rule_name }}</span>
                  <span v-else class="pill err">{{ t("mock.miss") }}</span>
                </td>
                <td class="mono">{{ h.status }}</td>
              </tr>
            </tbody>
          </table>
        </div>
      </section>
    </div>
  </div>
</template>

<style scoped>
.view {
  flex: 1;
  min-height: 0;
  display: flex;
  flex-direction: column;
  padding: 12px 14px;
  gap: 10px;
  overflow: hidden;
  background: var(--bg);
}
.view-head {
  display: flex;
  align-items: center;
  gap: 8px;
  flex: none;
}
.view-head h3 {
  font-size: 15px;
}
.status-bar {
  display: flex;
  align-items: center;
  gap: 10px;
  padding: 8px 12px;
  flex-wrap: wrap;
  flex: none;
}
.port-input {
  width: 90px;
}
.mock-url {
  background: var(--panel-2);
  border: 1px solid var(--border);
  border-radius: 4px;
  padding: 3px 8px;
  font-size: 12px;
}
.grid {
  flex: 1;
  min-height: 0;
  display: grid;
  grid-template-columns: 300px 1fr 360px;
  gap: 10px;
}
.pane {
  background: var(--panel);
  border: 1px solid var(--border);
  border-radius: var(--radius);
  display: flex;
  flex-direction: column;
  min-height: 0;
}
.pane-head {
  display: flex;
  align-items: center;
  gap: 6px;
  padding: 8px 10px;
  border-bottom: 1px solid var(--border);
  font-weight: 600;
  font-size: 12.5px;
  flex: none;
}
.pane-body {
  flex: 1;
  min-height: 0;
  overflow: auto;
  padding: 6px;
}
.pane-body.pad {
  padding: 10px;
  display: flex;
  flex-direction: column;
  gap: 10px;
}
.rule-item {
  display: flex;
  align-items: center;
  gap: 6px;
  padding: 6px 8px;
  border-radius: 5px;
  cursor: pointer;
  border: 1px solid transparent;
}
.rule-item:hover {
  background: var(--item-hover);
}
.rule-item.active {
  background: var(--primary-soft);
  border-color: var(--primary-border);
}
.rule-item .method {
  width: 44px;
  flex: none;
  font-size: 10.5px;
}
.rule-path {
  flex: 1;
  font-size: 12px;
}
.form-grid {
  display: grid;
  grid-template-columns: 1fr 1fr;
  gap: 10px;
}
.logs .tbl td,
.logs .tbl th {
  padding: 5px 6px;
}
</style>
