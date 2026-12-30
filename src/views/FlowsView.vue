<script setup lang="ts">
import { computed, onMounted, ref, watch } from "vue";
import { api } from "../api";
import AssertEditor from "../components/AssertEditor.vue";
import { t } from "../i18n";
import { deepClone } from "../utils";
import { errText, useAppStore } from "../stores/app";
import type { ExtractRule, Flow, FlowReport, FlowStep } from "../types";

const store = useAppStore();
const flows = ref<Flow[]>([]);
const current = ref<Flow | null>(null);
const report = ref<FlowReport | null>(null);
const running = ref(false);
const loading = ref(false);
let stepSeq = 0;

const SOURCES = computed(() => [
  { value: "jsonpath", label: t("flows.src.jsonpath") },
  { value: "header", label: t("flows.src.header") },
  { value: "status", label: t("flows.src.status") },
  { value: "body", label: t("flows.src.body") },
]);

async function load() {
  if (!store.activeProjectId) {
    flows.value = [];
    return;
  }
  loading.value = true;
  try {
    flows.value = await api.listFlows(store.activeProjectId);
    if (current.value && !flows.value.some((f) => f.id === current.value?.id)) current.value = null;
  } catch (e) {
    store.notify(errText(e), "err");
  } finally {
    loading.value = false;
  }
}

onMounted(load);
watch(
  () => store.activeProjectId,
  () => {
    current.value = null;
    report.value = null;
    void load();
  },
);

function newFlow() {
  if (!store.activeProjectId) {
    store.notify(t("tests.pickProject"), "err");
    return;
  }
  current.value = {
    id: 0,
    project_id: store.activeProjectId,
    name: t("flows.newName"),
    description: "",
    steps: [],
    created_at: "",
    updated_at: "",
  };
  report.value = null;
}

function selectFlow(f: Flow) {
  current.value = deepClone(f);
  report.value = null;
}

async function saveFlow(): Promise<Flow | null> {
  const cur = current.value;
  if (!cur) return null;
  if (!cur.name.trim()) {
    store.notify(t("flows.nameRequired"), "err");
    return null;
  }
  try {
    const saved = await api.saveFlow({ ...cur, name: cur.name.trim() });
    current.value = deepClone(saved);
    await load();
    store.notify(t("flows.saved"), "ok");
    return saved;
  } catch (e) {
    store.notify(errText(e), "err");
    return null;
  }
}

async function removeFlow(f: Flow) {
  const ok = await store.askConfirm(t("flows.deleteConfirm", { name: f.name }), t("flows.deleteTitle"));
  if (!ok) return;
  try {
    await api.deleteFlow(f.id);
    if (current.value?.id === f.id) current.value = null;
    await load();
    store.notify(t("flows.deleted"), "ok");
  } catch (e) {
    store.notify(errText(e), "err");
  }
}

async function runFlow(f: Flow) {
  if (running.value) return;
  let id = f.id;
  if (!id) {
    if (current.value?.id === 0) {
      const saved = await saveFlow();
      if (!saved) return;
      id = saved.id;
    } else {
      store.notify(t("flows.saveFirst"), "err");
      return;
    }
  }
  running.value = true;
  report.value = null;
  try {
    const r = await api.runFlow(id);
    report.value = r;
    store.notify(t("flows.done", { passed: r.passed, total: r.total, ms: r.duration_ms }), r.failed === 0 ? "ok" : "err");
    await store.refreshAfterRun();
  } catch (e) {
    store.notify(errText(e), "err");
  } finally {
    running.value = false;
  }
}

function addStep() {
  const cur = current.value;
  if (!cur) return;
  cur.steps.push({
    id: `s${Date.now()}_${++stepSeq}`,
    name: "",
    api_id: store.apis[0]?.id ?? 0,
    enabled: true,
    extract: [],
    assertions: [],
  });
}

function removeStep(i: number) {
  current.value?.steps.splice(i, 1);
}

function moveStep(i: number, delta: number) {
  const steps = current.value?.steps;
  if (!steps) return;
  const j = i + delta;
  if (j < 0 || j >= steps.length) return;
  const [s] = steps.splice(i, 1);
  steps.splice(j, 0, s);
}

function addExtract(step: FlowStep) {
  step.extract.push({ var_name: "", source: "jsonpath", expression: "$.data.id" });
}

function removeExtract(step: FlowStep, i: number) {
  step.extract.splice(i, 1);
}

function onExtractSource(e: Event, rule: ExtractRule) {
  const v = (e.target as HTMLSelectElement).value;
  rule.source = v;
}

function formatTime(iso: string): string {
  return iso ? iso.replace("T", " ").slice(0, 19) : "";
}
</script>

<template>
  <div class="view">
    <div class="view-head">
      <h3>{{ t("flows.title") }}</h3>
      <span class="muted small">{{ t("flows.subtitle") }}</span>
      <span class="spacer"></span>
      <button class="btn sm" :disabled="loading" @click="load">{{ t("common.refresh") }}</button>
      <button class="btn sm primary" :disabled="!store.activeProjectId" @click="newFlow">{{ t("flows.new") }}</button>
    </div>

    <div class="grid">
      <section class="pane left">
        <div class="pane-head">{{ t("flows.list") }}</div>
        <div class="pane-body">
          <div v-if="!flows.length" class="empty">{{ t("flows.empty") }}</div>
          <div
            v-for="f in flows"
            :key="f.id"
            class="item"
            :class="{ active: current?.id === f.id }"
            @click="selectFlow(f)"
          >
            <div class="item-main">
              <span class="ellipsis" :title="f.name">{{ f.name }}</span>
              <span class="muted small">{{ t("flows.stepCount", { n: f.steps.length }) }}</span>
            </div>
            <div class="item-actions" @click.stop>
              <button class="btn xs" @click="selectFlow(f); runFlow(f)">{{ t("flows.run") }}</button>
              <button class="btn xs danger" @click="removeFlow(f)">{{ t("flows.delete") }}</button>
            </div>
          </div>
        </div>
      </section>

      <section class="pane">
        <div class="pane-head">
          {{ t("flows.edit") }}
          <span class="spacer"></span>
          <button class="btn sm" :disabled="!current" @click="saveFlow">{{ t("flows.save") }}</button>
          <button class="btn sm primary" :disabled="!current || running" @click="current && runFlow(current)">
            {{ running ? t("flows.running") : t("flows.runFlow") }}
          </button>
        </div>
        <div class="pane-body pad">
          <div v-if="!current" class="empty">{{ t("flows.pick") }}</div>
          <template v-else>
            <div class="form-grid">
              <div class="field">
                <label>{{ t("flows.name") }}</label>
                <input v-model="current.name" class="input" :placeholder="t('flows.namePh')" />
              </div>
              <div class="field">
                <label>{{ t("flows.desc") }}</label>
                <input v-model="current.description" class="input" :placeholder="t('flows.optional')" />
              </div>
            </div>

            <div class="row">
              <strong class="small">{{ t("flows.stepsTitle", { n: current.steps.length }) }}</strong>
              <span class="muted small">{{ t("flows.stepsHint") }}</span>
              <span class="spacer"></span>
              <button class="btn sm" @click="addStep">{{ t("flows.addStep") }}</button>
            </div>

            <div v-if="!current.steps.length" class="empty">{{ t("flows.noSteps") }}</div>

            <div v-for="(step, i) in current.steps" :key="step.id" class="step-card">
              <div class="row">
                <input v-model="step.enabled" type="checkbox" :title="t('flows.stepEnabled')" />
                <span class="step-no">{{ i + 1 }}</span>
                <input v-model="step.name" class="input" style="width: 180px" :placeholder="t('flows.stepNamePh')" />
                <select v-model.number="step.api_id" class="select" style="flex: 1">
                  <option :value="0">{{ t("tests.pickApi") }}</option>
                  <option v-for="a in store.apis" :key="a.id" :value="a.id">{{ a.method }} {{ a.name }} — {{ a.url }}</option>
                </select>
                <button class="btn xs" :title="t('flows.moveUp')" :disabled="i === 0" @click="moveStep(i, -1)">↑</button>
                <button class="btn xs" :title="t('flows.moveDown')" :disabled="i === current.steps.length - 1" @click="moveStep(i, 1)">↓</button>
                <button class="btn xs danger" @click="removeStep(i)">{{ t("flows.delete") }}</button>
              </div>

              <div class="sub-block">
                <div class="row">
                  <span class="sub-title">{{ t("flows.extract") }}</span>
                  <span class="spacer"></span>
                  <button class="btn xs" @click="addExtract(step)">{{ t("flows.addExtract") }}</button>
                </div>
                <div v-for="(rule, ri) in step.extract" :key="ri" class="extract-row">
                  <input v-model="rule.var_name" class="input" :placeholder="t('flows.varNamePh')" />
                  <select class="select" :value="rule.source" @change="onExtractSource($event, rule)">
                    <option v-for="s in SOURCES" :key="s.value" :value="s.value">{{ s.label }}</option>
                  </select>
                  <input
                    v-model="rule.expression"
                    class="input mono"
                    :placeholder="rule.source === 'jsonpath' ? t('flows.exprJsonPh') : rule.source === 'header' ? t('flows.exprHeaderPh') : t('flows.exprNonePh')"
                    :disabled="rule.source === 'status' || rule.source === 'body'"
                  />
                  <button class="btn xs danger" @click="removeExtract(step, ri)">{{ t("flows.deleteBtn") }}</button>
                </div>
                <div v-if="!step.extract.length" class="muted small">{{ t("flows.noExtract") }}</div>
              </div>

              <div class="sub-block">
                <div class="sub-title">{{ t("flows.stepAssertions") }}</div>
                <AssertEditor v-model="step.assertions" />
              </div>
            </div>
          </template>
        </div>
      </section>
    </div>

    <section v-if="report" class="panel result-panel">
      <div class="result-head">
        <span class="pill" :class="report.failed === 0 ? 'ok' : 'err'">{{ report.failed === 0 ? t("flows.allPassed") : t("flows.failedSteps", { n: report.failed }) }}</span>
        <strong>{{ report.flow_name }}</strong>
        <span class="muted small">
          {{ t("flows.reportMeta", { env: report.env_name || t("common.default"), passed: report.passed, total: report.total, ms: report.duration_ms, time: formatTime(report.started_at) }) }}
        </span>
        <span class="spacer"></span>
        <button class="btn xs" @click="report = null">{{ t("flows.close") }}</button>
      </div>
      <div class="result-body">
        <div v-for="(s, i) in report.steps" :key="s.step_id" class="step-result">
          <div class="row">
            <span class="step-no">{{ i + 1 }}</span>
            <span class="pill" :class="s.passed ? 'ok' : 'err'">{{ s.passed ? t("flows.pass") : t("flows.fail") }}</span>
            <strong class="small">{{ s.name }}</strong>
            <span v-if="s.method" class="method" :class="`m-${s.method}`">{{ s.method }}</span>
            <span class="mono small ellipsis" style="max-width: 380px">{{ s.url }}</span>
            <span class="muted small">{{ t("flows.statusLine", { status: s.status, ms: s.duration_ms }) }}</span>
          </div>
          <div v-if="s.error" class="err-line">{{ t("flows.error", { error: s.error }) }}</div>
          <div v-for="(tr, ti) in s.results" :key="ti" class="test-row">
            <span class="pill" :class="tr.passed ? 'ok' : 'err'">{{ tr.passed ? "PASS" : "FAIL" }}</span>
            <span>{{ tr.name }}</span>
            <span class="muted small">{{ tr.message }}</span>
            <span v-if="!tr.passed && (tr.expected || tr.actual)" class="muted small mono">{{ t("flows.expectedActual", { expected: tr.expected ?? "", actual: tr.actual ?? "" }) }}</span>
          </div>
          <div v-if="s.extracted.length" class="extracted">
            <span class="muted small">{{ t("flows.extracted") }}</span>
            <span v-for="kv in s.extracted" :key="kv.key" class="pill info mono">{{ kv.key }} = {{ kv.value }}</span>
          </div>
          <details v-if="s.body_preview" class="body-preview">
            <summary class="small">{{ t("flows.bodyPreview") }}</summary>
            <pre>{{ s.body_preview }}</pre>
          </details>
        </div>
      </div>
    </section>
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
.grid {
  flex: 1;
  min-height: 0;
  display: grid;
  grid-template-columns: 270px 1fr;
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
.item {
  padding: 6px 8px;
  border-radius: 5px;
  cursor: pointer;
  border: 1px solid transparent;
}
.item:hover {
  background: var(--item-hover);
}
.item.active {
  background: var(--primary-soft);
  border-color: var(--primary-border);
}
.item-main {
  display: flex;
  align-items: center;
  gap: 6px;
  font-size: 12.5px;
}
.item-actions {
  display: flex;
  gap: 4px;
  margin-top: 4px;
}
.form-grid {
  display: grid;
  grid-template-columns: 1fr 1fr;
  gap: 10px;
}
.step-card {
  border: 1px solid var(--border);
  border-radius: var(--radius);
  background: var(--panel-2);
  padding: 8px 10px;
  display: flex;
  flex-direction: column;
  gap: 8px;
}
.step-no {
  width: 20px;
  height: 20px;
  border-radius: 50%;
  background: var(--primary-soft);
  color: var(--primary);
  font-size: 11px;
  font-weight: 700;
  display: inline-flex;
  align-items: center;
  justify-content: center;
  flex: none;
}
.sub-block {
  display: flex;
  flex-direction: column;
  gap: 5px;
  border-top: 1px dashed var(--border);
  padding-top: 6px;
}
.sub-title {
  font-size: 12px;
  font-weight: 600;
  color: var(--text-2);
}
.extract-row {
  display: grid;
  grid-template-columns: 160px 190px 1fr 34px;
  gap: 5px;
  align-items: center;
}
.result-panel {
  flex: none;
  max-height: 300px;
  display: flex;
  flex-direction: column;
  min-height: 0;
}
.result-head {
  display: flex;
  align-items: center;
  gap: 8px;
  padding: 8px 12px;
  border-bottom: 1px solid var(--border);
  flex: none;
}
.result-body {
  overflow: auto;
  padding: 8px 12px;
  display: flex;
  flex-direction: column;
  gap: 10px;
  min-height: 0;
}
.step-result {
  display: flex;
  flex-direction: column;
  gap: 4px;
  padding-bottom: 8px;
  border-bottom: 1px solid var(--table-row-border);
}
.test-row {
  display: flex;
  align-items: center;
  gap: 8px;
  font-size: 12.5px;
  flex-wrap: wrap;
  padding-left: 26px;
}
.extracted {
  display: flex;
  align-items: center;
  gap: 5px;
  flex-wrap: wrap;
  padding-left: 26px;
}
.err-line {
  margin: 0;
  color: var(--danger);
  font-size: 12.5px;
  padding-left: 26px;
}
.body-preview {
  padding-left: 26px;
}
.body-preview summary {
  cursor: pointer;
  color: var(--text-2);
}
.body-preview pre {
  margin-top: 6px;
  max-height: 140px;
  overflow: auto;
  background: var(--panel-2);
  border: 1px solid var(--border);
  border-radius: var(--radius);
  padding: 8px;
}
</style>
