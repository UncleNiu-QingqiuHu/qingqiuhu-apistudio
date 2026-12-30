<script setup lang="ts">
import { onMounted, ref, watch } from "vue";
import { api } from "../api";
import AssertEditor from "../components/AssertEditor.vue";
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
  return a ? a.name : id ? `#${id}（已删除）` : "未选择接口";
}

function apiMethod(id: number): string {
  return store.apis.find((x) => x.id === id)?.method ?? "";
}

function newCase() {
  if (!store.activeProjectId) {
    store.notify("请先选择项目", "err");
    return;
  }
  currentCase.value = {
    id: 0,
    project_id: store.activeProjectId,
    name: "新建测试用例",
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
  currentCase.value = structuredClone(c);
  caseResult.value = null;
}

async function saveCase(): Promise<TestCase | null> {
  const cur = currentCase.value;
  if (!cur) return null;
  if (!cur.name.trim()) {
    store.notify("用例名称不能为空", "err");
    return null;
  }
  try {
    const saved = await api.saveTestCase({ ...cur, name: cur.name.trim() });
    currentCase.value = structuredClone(saved);
    await load();
    store.notify("测试用例已保存", "ok");
    return saved;
  } catch (e) {
    store.notify(errText(e), "err");
    return null;
  }
}

async function removeCase(c: TestCase) {
  const ok = await store.askConfirm(`确认删除测试用例「${c.name}」？`, "删除用例");
  if (!ok) return;
  try {
    await api.deleteTestCase(c.id);
    if (currentCase.value?.id === c.id) currentCase.value = null;
    await load();
    store.notify("用例已删除", "ok");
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
      store.notify("请先保存用例再运行", "err");
      return;
    }
  }
  runningCase.value = true;
  caseResult.value = null;
  try {
    const res = await api.runTestCase(id);
    caseResult.value = res;
    store.notify(res.passed ? `用例通过（${res.status}，${res.duration_ms}ms）` : `用例失败：${res.error || res.status}`, res.passed ? "ok" : "err");
    await store.refreshAfterRun();
  } catch (e) {
    store.notify(errText(e), "err");
  } finally {
    runningCase.value = false;
  }
}

function newSuite() {
  if (!store.activeProjectId) {
    store.notify("请先选择项目", "err");
    return;
  }
  currentSuite.value = {
    id: 0,
    project_id: store.activeProjectId,
    name: "新建测试集",
    case_ids: [],
    created_at: "",
    updated_at: "",
  };
}

function selectSuite(s: TestSuite) {
  currentSuite.value = structuredClone(s);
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
    store.notify("测试集名称不能为空", "err");
    return null;
  }
  try {
    const saved = await api.saveTestSuite({ ...cur, name: cur.name.trim() });
    currentSuite.value = structuredClone(saved);
    await load();
    store.notify("测试集已保存", "ok");
    return saved;
  } catch (e) {
    store.notify(errText(e), "err");
    return null;
  }
}

async function removeSuite(s: TestSuite) {
  const ok = await store.askConfirm(`确认删除测试集「${s.name}」？`, "删除测试集");
  if (!ok) return;
  try {
    await api.deleteTestSuite(s.id);
    if (currentSuite.value?.id === s.id) currentSuite.value = null;
    await load();
    store.notify("测试集已删除", "ok");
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
      store.notify("请先保存测试集再运行", "err");
      return;
    }
  }
  runningSuite.value = true;
  report.value = null;
  try {
    const r = await api.runTestSuite(id);
    report.value = r;
    store.notify(`测试集完成：通过 ${r.passed} / ${r.total}，失败 ${r.failed}`, r.failed === 0 ? "ok" : "err");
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
      <h3>自动化测试</h3>
      <span class="muted small">项目：{{ store.activeProject?.name ?? "未选择" }}，共 {{ cases.length }} 个用例、{{ suites.length }} 个测试集</span>
      <span class="spacer"></span>
      <button class="btn sm" :disabled="loading" @click="load">刷新</button>
      <button class="btn sm primary" :disabled="!store.activeProjectId" @click="newCase">+ 测试用例</button>
      <button class="btn sm" :disabled="!store.activeProjectId" @click="newSuite">+ 测试集</button>
    </div>

    <div class="grid">
      <!-- 用例列表 -->
      <section class="pane">
        <div class="pane-head">用例列表</div>
        <div class="pane-body">
          <div v-if="!cases.length" class="empty">暂无测试用例<br />点击右上角「+ 测试用例」创建</div>
          <div
            v-for="c in cases"
            :key="c.id"
            class="item"
            :class="{ active: currentCase?.id === c.id }"
            @click="selectCase(c)"
          >
            <div class="item-main">
              <span class="pill" :class="c.enabled ? 'ok' : ''">{{ c.enabled ? "启用" : "停用" }}</span>
              <span class="ellipsis" :title="c.name">{{ c.name }}</span>
            </div>
            <div class="item-sub muted small ellipsis">
              <span v-if="apiMethod(c.api_id)" class="method" :class="`m-${apiMethod(c.api_id)}`">{{ apiMethod(c.api_id) }}</span>
              {{ apiName(c.api_id) }}
            </div>
            <div class="item-actions" @click.stop>
              <button class="btn xs" @click="selectCase(c); runCase(c)">运行</button>
              <button class="btn xs danger" @click="removeCase(c)">删除</button>
            </div>
          </div>
        </div>
      </section>

      <!-- 用例编辑 -->
      <section class="pane">
        <div class="pane-head">
          用例编辑
          <span class="spacer"></span>
          <button class="btn sm" :disabled="!currentCase || runningCase" @click="saveCase">保存</button>
          <button class="btn sm primary" :disabled="!currentCase || runningCase" @click="currentCase && runCase(currentCase)">
            {{ runningCase ? "运行中…" : "运行用例" }}
          </button>
        </div>
        <div class="pane-body pad">
          <div v-if="!currentCase" class="empty">从左侧选择用例，或新建一个测试用例</div>
          <template v-else>
            <div class="form-grid">
              <div class="field">
                <label>用例名称</label>
                <input v-model="currentCase.name" class="input" placeholder="用例名称" />
              </div>
              <div class="field">
                <label>测试接口</label>
                <select v-model.number="currentCase.api_id" class="select">
                  <option :value="0">请选择接口</option>
                  <option v-for="a in store.apis" :key="a.id" :value="a.id">{{ a.method }} {{ a.name }}</option>
                </select>
              </div>
              <div class="field">
                <label>运行环境</label>
                <select v-model.number="currentCase.env_id" class="select">
                  <option :value="0">默认（当前激活环境）</option>
                  <option v-for="e in store.environments" :key="e.id" :value="e.id">{{ e.name }}</option>
                </select>
              </div>
              <div class="field">
                <label>启用状态</label>
                <label class="row" style="height: 28px">
                  <input v-model="currentCase.enabled" type="checkbox" />
                  <span class="small">参与测试集执行</span>
                </label>
              </div>
            </div>
            <div class="field">
              <label>断言（覆盖该接口自身的断言；留空则沿用接口定义里的断言）</label>
              <AssertEditor v-model="currentCase.assertions" />
            </div>
          </template>
        </div>
      </section>

      <!-- 测试集 -->
      <section class="pane">
        <div class="pane-head">
          测试集
          <span class="spacer"></span>
          <button class="btn sm" :disabled="!currentSuite || runningSuite" @click="saveSuite">保存</button>
          <button class="btn sm primary" :disabled="!currentSuite || runningSuite" @click="currentSuite && runSuite(currentSuite)">
            {{ runningSuite ? "运行中…" : "运行测试集" }}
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
                <span class="muted small">{{ s.case_ids.length }} 个用例</span>
              </div>
              <div class="item-actions" @click.stop>
                <button class="btn xs" @click="selectSuite(s); runSuite(s)">运行</button>
                <button class="btn xs danger" @click="removeSuite(s)">删除</button>
              </div>
            </div>
            <div v-if="!suites.length" class="empty">暂无测试集</div>
          </div>
          <div v-if="currentSuite" class="suite-edit">
            <div class="field">
              <label>测试集名称</label>
              <input v-model="currentSuite.name" class="input" placeholder="测试集名称" />
            </div>
            <div class="field">
              <label>包含的用例</label>
              <div class="check-list">
                <label v-for="c in cases" :key="c.id" class="check-row">
                  <input type="checkbox" :checked="currentSuite.case_ids.includes(c.id)" @change="toggleSuiteCase(c.id)" />
                  <span class="ellipsis">{{ c.name }}</span>
                </label>
                <div v-if="!cases.length" class="muted small">暂无可选用例</div>
              </div>
            </div>
          </div>
        </div>
      </section>
    </div>

    <!-- 单用例结果 -->
    <section v-if="caseResult" class="panel result-panel">
      <div class="result-head">
        <span class="pill" :class="caseResult.passed ? 'ok' : 'err'">{{ caseResult.passed ? "通过" : "失败" }}</span>
        <strong>{{ caseResult.name }}</strong>
        <span class="method" :class="`m-${caseResult.method}`">{{ caseResult.method }}</span>
        <span class="mono small ellipsis" style="max-width: 420px">{{ caseResult.url }}</span>
        <span class="muted small">状态 {{ caseResult.status }} · {{ caseResult.duration_ms }}ms · {{ caseResult.size_bytes }}B</span>
        <span class="spacer"></span>
        <button class="btn xs" @click="caseResult = null">关闭</button>
      </div>
      <div class="result-body">
        <p v-if="caseResult.error" class="err-line">请求错误：{{ caseResult.error }}</p>
        <div v-for="(t, i) in caseResult.results" :key="i" class="test-row">
          <span class="pill" :class="t.passed ? 'ok' : 'err'">{{ t.passed ? "PASS" : "FAIL" }}</span>
          <span>{{ t.name }}</span>
          <span class="muted small">{{ t.message }}</span>
          <span v-if="!t.passed && (t.expected || t.actual)" class="muted small mono">期望 {{ t.expected }} / 实际 {{ t.actual }}</span>
        </div>
        <div v-if="!caseResult.results.length && !caseResult.error" class="muted small">该用例没有断言，仅完成请求发送。</div>
        <details v-if="caseResult.body_preview" class="body-preview">
          <summary class="small">响应预览</summary>
          <pre>{{ caseResult.body_preview }}</pre>
        </details>
      </div>
    </section>

    <!-- 测试集报告 -->
    <section v-if="report" class="panel result-panel">
      <div class="result-head">
        <span class="pill" :class="report.failed === 0 ? 'ok' : 'err'">{{ report.failed === 0 ? "全部通过" : `${report.failed} 个失败` }}</span>
        <strong>{{ report.suite_name }}</strong>
        <span class="muted small">环境：{{ report.env_name || "默认" }} · 通过 {{ report.passed }} / {{ report.total }} · 总耗时 {{ report.duration_ms }}ms · {{ formatTime(report.started_at) }}</span>
        <span class="spacer"></span>
        <button class="btn xs" @click="report = null">关闭</button>
      </div>
      <div class="result-body">
        <table class="tbl">
          <thead>
            <tr>
              <th>结果</th>
              <th>用例</th>
              <th>接口</th>
              <th>状态</th>
              <th>耗时</th>
              <th>断言</th>
              <th>说明</th>
            </tr>
          </thead>
          <tbody>
            <tr v-for="c in report.cases" :key="c.case_id">
              <td><span class="pill" :class="c.passed ? 'ok' : 'err'">{{ c.passed ? "通过" : "失败" }}</span></td>
              <td>{{ c.name }}</td>
              <td>
                <span class="method" :class="`m-${c.method}`">{{ c.method }}</span>
                {{ c.api_name || "—" }}
              </td>
              <td class="mono">{{ c.status || "—" }}</td>
              <td>{{ c.duration_ms }}ms</td>
              <td>{{ c.results.filter((t) => t.passed).length }} / {{ c.results.length }}</td>
              <td class="small">
                <span v-if="c.error" style="color: var(--danger)">{{ c.error }}</span>
                <span v-for="(t, i) in c.results.filter((x) => !x.passed)" :key="i" style="color: var(--danger)">
                  {{ t.name }}：{{ t.message }}<br />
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
  grid-template-columns: 270px 1fr 300px;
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
  background: #f3f6fa;
}
.item.active {
  background: var(--primary-soft);
  border-color: #c7d8fb;
}
.item-main {
  display: flex;
  align-items: center;
  gap: 6px;
  font-size: 12.5px;
}
.item-sub {
  margin-top: 2px;
  padding-left: 2px;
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
.suite-list {
  border-bottom: 1px solid var(--border);
  padding-bottom: 6px;
  margin-bottom: 6px;
}
.suite-edit {
  display: flex;
  flex-direction: column;
  gap: 10px;
  padding: 4px 4px 8px;
}
.check-list {
  display: flex;
  flex-direction: column;
  gap: 4px;
  max-height: 220px;
  overflow: auto;
  border: 1px solid var(--border);
  border-radius: var(--radius);
  padding: 6px 8px;
  background: var(--panel-2);
}
.check-row {
  display: flex;
  align-items: center;
  gap: 6px;
  font-size: 12.5px;
  cursor: pointer;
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
  gap: 6px;
  min-height: 0;
}
.test-row {
  display: flex;
  align-items: center;
  gap: 8px;
  font-size: 12.5px;
  flex-wrap: wrap;
}
.err-line {
  margin: 0;
  color: var(--danger);
  font-size: 12.5px;
}
.body-preview summary {
  cursor: pointer;
  color: var(--text-2);
}
.body-preview pre {
  margin-top: 6px;
  max-height: 160px;
  overflow: auto;
  background: var(--panel-2);
  border: 1px solid var(--border);
  border-radius: var(--radius);
  padding: 8px;
}
</style>
