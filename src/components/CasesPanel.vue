<script setup lang="ts">
import { computed, onMounted, ref, watch } from "vue";
import { api } from "../api";
import { t } from "../i18n";
import { errText, useAppStore } from "../stores/app";
import type { RequestTabState, TestCase, TestCaseResult } from "../types";
import { deepClone, statusClass } from "../utils";

const props = defineProps<{ tab: RequestTabState }>();
const store = useAppStore();

const cases = ref<TestCase[]>([]);
const results = ref<Record<number, TestCaseResult>>({});
const runningId = ref(0);
const creating = ref(false);
const loading = ref(false);
const savingApi = ref(false);

const apiId = computed(() => props.tab.api_id);

async function load() {
  const pid = store.activeProjectId;
  if (!apiId.value || !pid) {
    cases.value = [];
    return;
  }
  loading.value = true;
  try {
    const all = await api.listTestCases(pid);
    cases.value = all.filter((c) => c.api_id === apiId.value);
  } catch (e) {
    store.notify(errText(e), "err");
  } finally {
    loading.value = false;
  }
}

onMounted(load);
watch(() => props.tab.api_id, load);
watch(() => store.activeProjectId, load);

async function saveApi() {
  if (savingApi.value) return;
  savingApi.value = true;
  try {
    await store.saveTab(props.tab);
  } finally {
    savingApi.value = false;
  }
}

async function createFromAssertions() {
  if (!props.tab.api_id || creating.value) return;
  creating.value = true;
  try {
    const saved = await api.saveTestCase({
      id: 0,
      project_id: props.tab.project_id || store.activeProjectId,
      name: t("cases.newName", { name: props.tab.name }),
      api_id: props.tab.api_id,
      env_id: store.activeEnvId,
      assertions: deepClone(props.tab.spec.assertions),
      enabled: true,
      created_at: "",
      updated_at: "",
    });
    await load();
    store.notify(t("cases.created", { name: saved.name }), "ok");
  } catch (e) {
    store.notify(errText(e), "err");
  } finally {
    creating.value = false;
  }
}

async function runCase(c: TestCase) {
  if (runningId.value) return;
  runningId.value = c.id;
  try {
    const r = await api.runTestCase(c.id);
    results.value = { ...results.value, [c.id]: r };
    const failed = r.results.find((x) => !x.passed);
    if (r.passed) {
      store.notify(t("tests.casePassed", { status: r.status, ms: r.duration_ms }), "ok");
    } else {
      store.notify(t("tests.caseFailed", { reason: r.error || failed?.message || "" }), "warn");
    }
  } catch (e) {
    store.notify(errText(e), "err");
  } finally {
    runningId.value = 0;
  }
}

async function removeCase(c: TestCase) {
  const ok = await store.askConfirm(t("cases.deleteConfirm", { name: c.name }), t("cases.deleteTitle"));
  if (!ok) return;
  try {
    await api.deleteTestCase(c.id);
    const next = { ...results.value };
    delete next[c.id];
    results.value = next;
    await load();
    store.notify(t("cases.deleted"), "warn");
  } catch (e) {
    store.notify(errText(e), "err");
  }
}

function resultOf(c: TestCase): TestCaseResult | null {
  return results.value[c.id] ?? null;
}
</script>

<template>
  <div class="cp">
    <div class="cp-head">
      <div class="cp-heading">
        <div class="cp-title">{{ t("cases.title") }}</div>
        <div class="muted small">{{ t("cases.desc") }}</div>
      </div>
      <span class="spacer"></span>
      <button type="button" class="btn sm" :disabled="loading || !tab.api_id" @click="load">{{ t("cases.refresh") }}</button>
      <button type="button" class="btn sm" @click="store.goto('tests')">{{ t("cases.openTests") }}</button>
      <button type="button" class="btn sm primary" :disabled="creating || !tab.api_id" @click="createFromAssertions">
        {{ t("cases.newFromAssertions") }}
      </button>
    </div>

    <div v-if="!tab.api_id" class="cp-empty">
      <p>{{ t("cases.saveFirst") }}</p>
      <button type="button" class="btn primary" :disabled="savingApi" @click="saveApi">{{ t("cases.saveNow") }}</button>
    </div>

    <div v-else-if="!cases.length" class="cp-empty">
      <p>{{ t("cases.empty") }}</p>
    </div>

    <div v-else class="cp-list">
      <div v-for="c in cases" :key="c.id" class="cp-card">
        <div class="cp-row">
          <span class="cp-name ellipsis" :title="c.name">{{ c.name }}</span>
          <span class="pill">{{ t("cases.assertionCount", { n: c.assertions.length }) }}</span>
          <span class="pill" :class="c.enabled ? 'ok' : ''">{{ c.enabled ? t("tests.enabled") : t("tests.disabled") }}</span>
          <span class="spacer"></span>
          <button type="button" class="btn sm primary" :disabled="runningId === c.id" @click="runCase(c)">
            {{ runningId === c.id ? t("cases.running") : t("cases.run") }}
          </button>
          <button type="button" class="btn sm danger" @click="removeCase(c)">{{ t("cases.delete") }}</button>
        </div>

        <div v-if="resultOf(c)" class="cp-result" :class="resultOf(c)!.passed ? 'pass' : 'fail'">
          <div class="cp-result-meta">
            <span class="pill" :class="statusClass(resultOf(c)!.status)">{{ resultOf(c)!.status }}</span>
            <span class="muted small">{{ resultOf(c)!.duration_ms }} ms</span>
            <span class="pill" :class="resultOf(c)!.passed ? 'ok' : 'err'">
              {{ resultOf(c)!.passed ? t("tests.pass") : t("tests.fail") }}
            </span>
            <span v-if="resultOf(c)!.error" class="cp-result-err">{{ resultOf(c)!.error }}</span>
          </div>
          <div v-if="resultOf(c)!.results.length" class="cp-asserts">
            <div v-for="(tr, i) in resultOf(c)!.results" :key="i" class="cp-assert" :class="tr.passed ? 'pass' : 'fail'">
              <span class="cp-assert-icon">{{ tr.passed ? "✓" : "✗" }}</span>
              <span class="cp-assert-name">{{ tr.name }}</span>
              <span class="cp-assert-msg small muted">{{ tr.message }}</span>
              <span v-if="!tr.passed && (tr.expected || tr.actual)" class="cp-assert-detail small muted">
                {{ t("resp.expected") }}<code>{{ tr.expected }}</code>
                {{ t("resp.actual") }}<code>{{ tr.actual }}</code>
              </span>
            </div>
          </div>
          <div v-else class="muted small">{{ t("tests.noAssertions") }}</div>
        </div>
      </div>
    </div>
  </div>
</template>

<style scoped>
.cp {
  flex: 1;
  min-height: 0;
  overflow: auto;
  padding: 14px 16px 20px;
  display: flex;
  flex-direction: column;
  gap: 12px;
  background: var(--panel);
}
.cp-head {
  flex: none;
  display: flex;
  align-items: center;
  gap: 8px;
  flex-wrap: wrap;
}
.cp-heading {
  min-width: 0;
  display: flex;
  flex-direction: column;
  gap: 3px;
}
.cp-title {
  font-size: 15px;
  font-weight: 650;
}
.cp-empty {
  flex: 1;
  display: flex;
  flex-direction: column;
  align-items: center;
  justify-content: center;
  gap: 12px;
  padding: 40px 20px;
  color: var(--muted);
  font-size: 13.5px;
  text-align: center;
}
.cp-empty p {
  margin: 0;
}
.cp-list {
  display: flex;
  flex-direction: column;
  gap: 10px;
}
.cp-card {
  border: 1px solid var(--border);
  border-radius: 8px;
  background: var(--panel);
  padding: 10px 12px;
  display: flex;
  flex-direction: column;
  gap: 8px;
}
.cp-row {
  display: flex;
  align-items: center;
  gap: 8px;
  min-width: 0;
}
.cp-name {
  font-size: 13.5px;
  font-weight: 600;
  max-width: 46%;
}
.cp-result {
  border-top: 1px dashed var(--border);
  padding-top: 8px;
  display: flex;
  flex-direction: column;
  gap: 6px;
}
.cp-result.pass {
  border-top-color: var(--border);
  border-left: 2px solid var(--ok);
  padding-left: 10px;
}
.cp-result.fail {
  border-left: 2px solid var(--danger);
  padding-left: 10px;
}
.cp-result-meta {
  display: flex;
  align-items: center;
  gap: 8px;
  flex-wrap: wrap;
}
.cp-result-err {
  color: var(--danger-text);
  font-size: 12.5px;
  word-break: break-word;
}
.cp-asserts {
  display: flex;
  flex-direction: column;
  gap: 3px;
}
.cp-assert {
  display: flex;
  align-items: baseline;
  gap: 7px;
  flex-wrap: wrap;
  font-size: 13px;
  line-height: 1.6;
}
.cp-assert-icon {
  width: 14px;
  flex: none;
  font-weight: 700;
}
.cp-assert.pass .cp-assert-icon {
  color: var(--ok);
}
.cp-assert.fail .cp-assert-icon {
  color: var(--danger);
}
.cp-assert-name {
  font-weight: 600;
}
.cp-assert.fail .cp-assert-name {
  color: var(--danger-text);
}
.cp-assert-detail code {
  background: var(--inline-code-bg);
  color: var(--inline-code-text);
  padding: 1px 5px;
  border-radius: 4px;
  margin: 0 4px 0 2px;
  font-family: var(--mono);
  font-size: 12px;
}
</style>
