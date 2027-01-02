<script setup lang="ts">
import { onMounted, ref, watch } from "vue";
import { api } from "../api";
import AssertEditor from "../components/AssertEditor.vue";
import JsonView from "../components/JsonView.vue";
import { t } from "../i18n";
import { deepClone } from "../utils";
import { errText, useAppStore } from "../stores/app";
import type { SuiteReport, TestCase, TestCaseResult, TestSuite } from "../types";

const store = useAppStore();
const cases = ref<TestCase[]>([]);
const suites = ref<TestSuite[]>([]);
const currentCase = ref<TestCase | null>(null);
const currentSuite = ref<TestSuite | null>(null);
const caseResult = ref<TestCaseResult | null>(null);
const report = ref<SuiteReport | null>(null);
const runningCase = ref(false);
const runningSuite = ref(false);
const loading = ref(false);

async function load() {
  if (!store.activeProjectId) {
    cases.value = [];
    suites.value = [];
    return;
  }
  loading.value = true;
  try {
    const [c, s] = await Promise.all([
      api.listTestCases(store.activeProjectId),
      api.listTestSuites(store.activeProjectId),
    ]);
    cases.value = c;
    suites.value = s;
    // 当前选中的对象若已被删除则清空编辑区
    if (currentCase.value && !c.some((x) => x.id === currentCase.value?.id)) currentCase.value = null;
    if (currentSuite.value && !s.some((x) => x.id === currentSuite.value?.id)) currentSuite.value = null;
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
    currentCase.value = null;
    currentSuite.value = null;
    caseResult.value = null;
    report.value = null;
    void load();
  },
);

function apiName(id: number): string {
  const a = store.apis.find((x) => x.id === id);
  return a ? a.name : id ? t("tests.deletedApi", { id }) : t("tests.noApi");
}

function apiMethod(id: number): string {
  return store.apis.find((x) => x.id === id)?.method ?? "";
}

function newCase() {
  if (!store.activeProjectId) {
    store.notify(t("tests.pickProject"), "err");
    return;
  }
  currentCase.value = {
    id: 0,
    project_id: store.activeProjectId,
    name: t("tests.newCaseName"),
    api_id: store.apis[0]?.id ?? 0,
    env_id: store.activeEnvId,
    assertions: [],
    enabled: true,
    created_at: "",
    updated_at: "",
  };
  caseResult.value = null;
}

function selectCase(c: TestCase) {
  currentCase.value = deepClone(c);
  caseResult.value = null;
}

async function saveCase(): Promise<TestCase | null> {
  const cur = currentCase.value;
  if (!cur) return null;
  if (!cur.name.trim()) {
    store.notify(t("tests.nameRequired"), "err");
    return null;
  }
  try {
    const saved = await api.saveTestCase({ ...cur, name: cur.name.trim() });
    currentCase.value = deepClone(saved);
    await load();
    store.notify(t("tests.caseSaved"), "ok");
    return saved;
  } catch (e) {
    store.notify(errText(e), "err");
    return null;
  }
}

async function removeCase(c: TestCase) {
  const ok = await store.askConfirm(t("tests.deleteCaseConfirm", { name: c.name }), t("tests.deleteCaseTitle"));
  if (!ok) return;
  try {
    await api.deleteTestCase(c.id);
    if (currentCase.value?.id === c.id) currentCase.value = null;
    await load();
    store.notify(t("tests.caseDeleted"), "warn");
  } catch (e) {
    store.notify(errText(e), "err");
  }
}

async function runCase(c: TestCase) {
  if (runningCase.value) return;
  let id = c.id;
  if (!id) {
    if (currentCase.value?.id === 0) {
      const saved = await saveCase();
      if (!saved) return;
      id = saved.id;
    } else {
      store.notify(t("tests.saveFirst"), "err");
      return;
    }
  }
  runningCase.value = true;
  caseResult.value = null;
  try {
    const res = await api.runTestCase(id);
    caseResult.value = res;
    store.notify(
      res.passed
        ? t("tests.casePassed", { status: res.status, ms: res.duration_ms })
        : t("tests.caseFailed", { reason: res.error || res.status }),
      res.passed ? "ok" : "err",
    );
    await store.refreshAfterRun();
  } catch (e) {
    store.notify(errText(e), "err");
  } finally {
    runningCase.value = false;
  }
}

function newSuite() {
  if (!store.activeProjectId) {
    store.notify(t("tests.pickProject"), "err");
    return;
  }
  currentSuite.value = {
    id: 0,
    project_id: store.activeProjectId,
    name: t("tests.newSuiteName"),
    case_ids: [],
    created_at: "",
    updated_at: "",
  };
}

function selectSuite(s: TestSuite) {
  currentSuite.value = deepClone(s);
}

function toggleSuiteCase(caseId: number) {
  const s = currentSuite.value;
  if (!s) return;
  const i = s.case_ids.indexOf(caseId);
  if (i >= 0) s.case_ids.splice(i, 1);
  else s.case_ids.push(caseId);
}

async function saveSuite(): Promise<TestSuite | null> {
  const cur = currentSuite.value;
  if (!cur) return null;
  if (!cur.name.trim()) {
    store.notify(t("tests.suiteNameRequired"), "err");
    return null;
  }
  try {
    const saved = await api.saveTestSuite({ ...cur, name: cur.name.trim() });
    currentSuite.value = deepClone(saved);
    await load();
    store.notify(t("tests.suiteSaved"), "ok");
    return saved;
  } catch (e) {
    store.notify(errText(e), "err");
    return null;
  }
}

async function removeSuite(s: TestSuite) {
  const ok = await store.askConfirm(t("tests.deleteSuiteConfirm", { name: s.name }), t("tests.deleteSuiteTitle"));
  if (!ok) return;
  try {
    await api.deleteTestSuite(s.id);
    if (currentSuite.value?.id === s.id) currentSuite.value = null;
    await load();
    store.notify(t("tests.suiteDeleted"), "warn");
  } catch (e) {
    store.notify(errText(e), "err");
  }
}

async function runSuite(s: TestSuite) {
  if (runningSuite.value) return;
  let id = s.id;
  if (!id) {
    if (currentSuite.value?.id === 0) {
      const saved = await saveSuite();
      if (!saved) return;
      id = saved.id;
    } else {
      store.notify(t("tests.saveSuiteFirst"), "err");
      return;
    }
  }
  runningSuite.value = true;
  report.value = null;
  try {
    const r = await api.runTestSuite(id);
    report.value = r;
    store.notify(t("tests.suiteDone", { passed: r.passed, total: r.total, failed: r.failed }), r.failed === 0 ? "ok" : "err");
    await store.refreshAfterRun();
  } catch (e) {
    store.notify(errText(e), "err");
  } finally {
    runningSuite.value = false;
  }
}

function formatTime(iso: string): string {
  return iso ? iso.replace("T", " ").slice(0, 19) : "";
}
</script>

<template>
  <div class="view">
    <div class="view-head">
      <h3>{{ t("tests.title") }}</h3>
      <span class="muted small">
        {{ t("tests.subtitle", { project: store.activeProject?.name ?? t("tests.none"), cases: cases.length, suites: suites.length }) }}
      </span>
      <span class="spacer"></span>
      <button class="btn sm" :disabled="loading" @click="load">{{ t("common.refresh") }}</button>
      <button class="btn sm primary" :disabled="!store.activeProjectId" @click="newCase">{{ t("tests.newCase") }}</button>
      <button class="btn sm" :disabled="!store.activeProjectId" @click="newSuite">{{ t("tests.newSuite") }}</button>
    </div>

    <div class="grid">
      <!-- 用例列表 -->
      <section class="pane">
        <div class="pane-head">{{ t("tests.caseList") }}</div>
        <div class="pane-body">
          <div v-if="!cases.length" class="empty">{{ t("tests.casesEmpty") }}</div>
          <div
            v-for="c in cases"
            :key="c.id"
            class="item"
            :class="{ active: currentCase?.id === c.id }"
            @click="selectCase(c)"
          >
            <div class="item-main">
              <span class="pill" :class="c.enabled ? 'ok' : ''">{{ c.enabled ? t("tests.enabled") : t("tests.disabled") }}</span>
              <span class="ellipsis" :title="c.name">{{ c.name }}</span>
            </div>
            <div class="item-sub muted small ellipsis">
              <span v-if="apiMethod(c.api_id)" class="method" :class="`m-${apiMethod(c.api_id)}`">{{ apiMethod(c.api_id) }}</span>
              {{ apiName(c.api_id) }}
            </div>
            <div class="item-actions">
              <button class="btn xs" @click.stop="selectCase(c); runCase(c)">{{ t("tests.run") }}</button>
              <button class="btn xs danger" @click.stop="removeCase(c)">{{ t("tests.delete") }}</button>
            </div>
          </div>
        </div>
      </section>

      <!-- 用例编辑 -->
      <section class="pane">
        <div class="pane-head">
          {{ t("tests.caseEdit") }}
          <span class="spacer"></span>
          <button class="btn sm" :disabled="!currentCase || runningCase" @click="saveCase">{{ t("common.save") }}</button>
          <button class="btn sm primary" :disabled="!currentCase || runningCase" @click="currentCase && runCase(currentCase)">
            {{ runningCase ? t("tests.running") : t("tests.runCase") }}
          </button>
        </div>
        <div class="pane-body pad">
          <div v-if="!currentCase" class="empty">{{ t("tests.pickCase") }}</div>
          <template v-else>
            <div class="form-grid">
              <div class="field">
                <label>{{ t("tests.caseName") }}</label>
                <input v-model="currentCase.name" class="input" :placeholder="t('tests.caseNamePh')" />
              </div>
              <div class="field">
                <label>{{ t("tests.targetApi") }}</label>
                <select v-model.number="currentCase.api_id" class="select">
                  <option :value="0">{{ t("tests.pickApi") }}</option>
                  <option v-for="a in store.apis" :key="a.id" :value="a.id">{{ a.method }} {{ a.name }}</option>
                </select>
              </div>
              <div class="field">
                <label>{{ t("tests.env") }}</label>
                <select v-model.number="currentCase.env_id" class="select">
                  <option :value="0">{{ t("tests.envDefault") }}</option>
                  <option v-for="e in store.environments" :key="e.id" :value="e.id">{{ e.name }}</option>
                </select>
              </div>
              <div class="field">
                <label>{{ t("tests.enabledLabel") }}</label>
                <label class="row" style="height: 34px">
                  <input v-model="currentCase.enabled" type="checkbox" />
                  <span class="small">{{ t("tests.includeInSuite") }}</span>
                </label>
              </div>
            </div>
            <div class="field">
              <label>{{ t("tests.assertionsLabel") }}</label>
              <AssertEditor v-model="currentCase.assertions" />
            </div>
          </template>
        </div>
      </section>

      <!-- 测试集 -->
      <section class="pane">
        <div class="pane-head">
          {{ t("tests.suiteTitle") }}
          <span class="spacer"></span>
          <button class="btn sm" :disabled="!currentSuite || runningSuite" @click="saveSuite">{{ t("common.save") }}</button>
          <button class="btn sm primary" :disabled="!currentSuite || runningSuite" @click="currentSuite && runSuite(currentSuite)">
            {{ runningSuite ? t("tests.running") : t("tests.runSuite") }}
          </button>
        </div>
        <div class="pane-body">
          <div class="suite-list">
            <div
              v-for="s in suites"
              :key="s.id"
              class="item"
              :class="{ active: currentSuite?.id === s.id }"
              @click="selectSuite(s)"
            >
              <div class="item-main">
                <span class="ellipsis" :title="s.name">{{ s.name }}</span>
                <span class="muted small">{{ t("tests.caseCount", { n: s.case_ids.length }) }}</span>
              </div>
              <div class="item-actions">
                <button class="btn xs" @click.stop="selectSuite(s); runSuite(s)">{{ t("tests.run") }}</button>
                <button class="btn xs danger" @click.stop="removeSuite(s)">{{ t("tests.delete") }}</button>
              </div>
            </div>
            <div v-if="!suites.length" class="empty">{{ t("tests.noSuites") }}</div>
          </div>
          <div v-if="currentSuite" class="suite-edit">
            <div class="field">
              <label>{{ t("tests.suiteName") }}</label>
              <input v-model="currentSuite.name" class="input" :placeholder="t('tests.suiteName')" />
            </div>
            <div class="field">
              <label>{{ t("tests.includedCases") }}</label>
              <div class="check-list">
                <label v-for="c in cases" :key="c.id" class="check-row">
                  <input type="checkbox" :checked="currentSuite.case_ids.includes(c.id)" @change="toggleSuiteCase(c.id)" />
                  <span class="ellipsis">{{ c.name }}</span>
                </label>
                <div v-if="!cases.length" class="muted small">{{ t("tests.noCasesToPick") }}</div>
              </div>
            </div>
          </div>
        </div>
      </section>
    </div>

    <!-- 单用例结果 -->
    <section v-if="caseResult" class="panel result-panel">
      <div class="result-head">
        <span class="pill" :class="caseResult.passed ? 'ok' : 'err'">{{ caseResult.passed ? t("tests.pass") : t("tests.fail") }}</span>
        <strong>{{ caseResult.name }}</strong>
        <span class="method" :class="`m-${caseResult.method}`">{{ caseResult.method }}</span>
        <span class="mono small ellipsis" style="max-width: 480px">{{ caseResult.url }}</span>
        <span class="muted small">{{ t("tests.statusPrefix") }} {{ caseResult.status }} · {{ caseResult.duration_ms }}ms · {{ caseResult.size_bytes }}B</span>
        <span class="spacer"></span>
        <button class="btn xs" @click="caseResult = null">{{ t("tests.close") }}</button>
      </div>
      <div class="result-body">
        <p v-if="caseResult.error" class="err-line">{{ t("tests.requestError", { error: caseResult.error }) }}</p>
        <div v-for="(tr, i) in caseResult.results" :key="i" class="test-row">
          <span class="pill" :class="tr.passed ? 'ok' : 'err'">{{ tr.passed ? "PASS" : "FAIL" }}</span>
          <span>{{ tr.name }}</span>
          <span class="muted small">{{ tr.message }}</span>
          <span v-if="!tr.passed && (tr.expected || tr.actual)" class="muted small mono">{{ t("tests.expectedActual", { expected: tr.expected ?? "", actual: tr.actual ?? "" }) }}</span>
        </div>
        <div v-if="!caseResult.results.length && !caseResult.error" class="muted small">{{ t("tests.noAssertions") }}</div>
        <details v-if="caseResult.body_preview" class="body-preview">
          <summary class="small">{{ t("tests.bodyPreview") }}</summary>
          <JsonView :text="caseResult.body_preview" />
        </details>
      </div>
    </section>

    <!-- 测试集报告 -->
    <section v-if="report" class="panel result-panel">
      <div class="result-head">
        <span class="pill" :class="report.failed === 0 ? 'ok' : 'err'">{{ report.failed === 0 ? t("tests.allPassed") : t("tests.failedCount", { n: report.failed }) }}</span>
        <strong>{{ report.suite_name }}</strong>
        <span class="muted small">
          {{ t("tests.reportMeta", { env: report.env_name || t("common.default"), passed: report.passed, total: report.total, ms: report.duration_ms, time: formatTime(report.started_at) }) }}
        </span>
        <span class="spacer"></span>
        <button class="btn xs" @click="report = null">{{ t("tests.close") }}</button>
      </div>
      <div class="result-body">
        <table class="tbl">
          <thead>
            <tr>
              <th>{{ t("tests.col.result") }}</th>
              <th>{{ t("tests.col.case") }}</th>
              <th>{{ t("tests.col.api") }}</th>
              <th>{{ t("tests.col.status") }}</th>
              <th>{{ t("tests.col.duration") }}</th>
              <th>{{ t("tests.col.assertions") }}</th>
              <th>{{ t("tests.col.note") }}</th>
            </tr>
          </thead>
          <tbody>
            <tr v-for="c in report.cases" :key="c.case_id">
              <td><span class="pill" :class="c.passed ? 'ok' : 'err'">{{ c.passed ? t("tests.pass") : t("tests.fail") }}</span></td>
              <td>{{ c.name }}</td>
              <td>
                <span class="method" :class="`m-${c.method}`">{{ c.method }}</span>
                {{ c.api_name || "—" }}
              </td>
              <td class="mono">{{ c.status || "—" }}</td>
              <td>{{ c.duration_ms }}ms</td>
              <td>{{ c.results.filter((x) => x.passed).length }} / {{ c.results.length }}</td>
              <td class="small">
                <span v-if="c.error" style="color: var(--danger)">{{ c.error }}</span>
                <span v-for="(tr, i) in c.results.filter((x) => !x.passed)" :key="i" style="color: var(--danger)">
                  {{ tr.name }}：{{ tr.message }}<br />
                </span>
              </td>
            </tr>
          </tbody>
        </table>
      </div>
    </section>
  </div>
</template>

<style scoped>
.grid {
  flex: 1;
  min-height: 0;
  display: grid;
  grid-template-columns: minmax(232px, 0.9fr) minmax(320px, 1.6fr) minmax(244px, 1fr);
  gap: 14px;
}
.item-sub {
  margin-top: 3px;
  padding-left: 2px;
}
.suite-list {
  border-bottom: 1px solid var(--border);
  padding-bottom: 8px;
  margin-bottom: 8px;
}
.suite-edit {
  display: flex;
  flex-direction: column;
  gap: 12px;
  padding: 6px 4px 10px;
}
.check-list {
  display: flex;
  flex-direction: column;
  gap: 6px;
  max-height: 260px;
  overflow: auto;
  border: 1px solid var(--border);
  border-radius: var(--radius);
  padding: 8px 10px;
  background: var(--panel-2);
}
</style>
