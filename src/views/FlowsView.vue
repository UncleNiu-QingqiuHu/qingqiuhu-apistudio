<script setup lang="ts">
import { onMounted, ref, watch } from "vue";
import { api } from "../api";
import AssertEditor from "../components/AssertEditor.vue";
import { errText, useAppStore } from "../stores/app";
import type { ExtractRule, Flow, FlowReport, FlowStep } from "../types";

const store = useAppStore();
const flows = ref<Flow[]>([]);
const current = ref<Flow | null>(null);
const report = ref<FlowReport | null>(null);
const running = ref(false);
const loading = ref(false);
let stepSeq = 0;

const SOURCES = [
  { value: "jsonpath", label: "JSONPath（响应体）" },
  { value: "header", label: "响应头" },
  { value: "status", label: "状态码" },
  { value: "body", label: "响应体全文" },
];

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
    store.notify("请先选择项目", "err");
    return;
  }
  current.value = {
    id: 0,
    project_id: store.activeProjectId,
    name: "新建流程",
    description: "",
    steps: [],
    created_at: "",
    updated_at: "",
  };
  report.value = null;
}

function selectFlow(f: Flow) {
  current.value = structuredClone(f);
  report.value = null;
}

async function saveFlow(): Promise<Flow | null> {
  const cur = current.value;
  if (!cur) return null;
  if (!cur.name.trim()) {
    store.notify("流程名称不能为空", "err");
    return null;
  }
  try {
    const saved = await api.saveFlow({ ...cur, name: cur.name.trim() });
    current.value = structuredClone(saved);
    await load();
    store.notify("流程已保存", "ok");
    return saved;
  } catch (e) {
    store.notify(errText(e), "err");
    return null;
  }
}

async function removeFlow(f: Flow) {
  const ok = await store.askConfirm(`确认删除流程「${f.name}」？`, "删除流程");
  if (!ok) return;
  try {
    await api.deleteFlow(f.id);
    if (current.value?.id === f.id) current.value = null;
    await load();
    store.notify("流程已删除", "ok");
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
      store.notify("请先保存流程再运行", "err");
      return;
    }
  }
  running.value = true;
  report.value = null;
  try {
    const r = await api.runFlow(id);
    report.value = r;
    store.notify(`流程完成：${r.passed} 步通过 / ${r.total} 步，耗时 ${r.duration_ms}ms`, r.failed === 0 ? "ok" : "err");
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
      <h3>流程测试</h3>
      <span class="muted small">按顺序执行多个接口，并从响应中提取变量供后续步骤通过 &#123;&#123;变量&#125;&#125; 引用</span>
      <span class="spacer"></span>
      <button class="btn sm" :disabled="loading" @click="load">刷新</button>
      <button class="btn sm primary" :disabled="!store.activeProjectId" @click="newFlow">+ 新建流程</button>
    </div>

    <div class="grid">
      <section class="pane left">
        <div class="pane-head">流程列表</div>
        <div class="pane-body">
          <div v-if="!flows.length" class="empty">暂无流程</div>
          <div
            v-for="f in flows"
            :key="f.id"
            class="item"
            :class="{ active: current?.id === f.id }"
            @click="selectFlow(f)"
          >
            <div class="item-main">
              <span class="ellipsis" :title="f.name">{{ f.name }}</span>
              <span class="muted small">{{ f.steps.length }} 步</span>
            </div>
            <div class="item-actions" @click.stop>
              <button class="btn xs" @click="selectFlow(f); runFlow(f)">运行</button>
              <button class="btn xs danger" @click="removeFlow(f)">删除</button>
            </div>
          </div>
        </div>
      </section>

      <section class="pane">
        <div class="pane-head">
          流程编辑
          <span class="spacer"></span>
          <button class="btn sm" :disabled="!current" @click="saveFlow">保存</button>
          <button class="btn sm primary" :disabled="!current || running" @click="current && runFlow(current)">
            {{ running ? "运行中…" : "运行流程" }}
          </button>
        </div>
        <div class="pane-body pad">
          <div v-if="!current" class="empty">从左侧选择流程，或新建一个流程</div>
          <template v-else>
            <div class="form-grid">
              <div class="field">
                <label>流程名称</label>
                <input v-model="current.name" class="input" placeholder="如：登录 → 查询订单 → 删除订单" />
              </div>
              <div class="field">
                <label>流程说明</label>
                <input v-model="current.description" class="input" placeholder="可选" />
              </div>
            </div>

            <div class="row">
              <strong class="small">步骤（{{ current.steps.length }}）</strong>
              <span class="muted small">步骤内若填写了启用的断言，会覆盖接口自身断言的响应校验；提取的变量只在本流程内有效。</span>
              <span class="spacer"></span>
              <button class="btn sm" @click="addStep">+ 添加步骤</button>
            </div>

            <div v-if="!current.steps.length" class="empty">还没有步骤，点击「+ 添加步骤」开始编排流程</div>

            <div v-for="(step, i) in current.steps" :key="step.id" class="step-card">
              <div class="row">
                <input v-model="step.enabled" type="checkbox" title="是否启用该步骤" />
                <span class="step-no">{{ i + 1 }}</span>
                <input v-model="step.name" class="input" style="width: 180px" placeholder="步骤名称（可空）" />
                <select v-model.number="step.api_id" class="select" style="flex: 1">
                  <option :value="0">请选择接口</option>
                  <option v-for="a in store.apis" :key="a.id" :value="a.id">{{ a.method }} {{ a.name }} — {{ a.url }}</option>
                </select>
                <button class="btn xs" title="上移" :disabled="i === 0" @click="moveStep(i, -1)">↑</button>
                <button class="btn xs" title="下移" :disabled="i === current.steps.length - 1" @click="moveStep(i, 1)">↓</button>
                <button class="btn xs danger" @click="removeStep(i)">删除</button>
              </div>

              <div class="sub-block">
                <div class="row">
                  <span class="sub-title">提取变量</span>
                  <span class="spacer"></span>
                  <button class="btn xs" @click="addExtract(step)">+ 提取规则</button>
                </div>
                <div v-for="(rule, ri) in step.extract" :key="ri" class="extract-row">
                  <input v-model="rule.var_name" class="input" placeholder="变量名，如 token" />
                  <select class="select" :value="rule.source" @change="onExtractSource($event, rule)">
                    <option v-for="s in SOURCES" :key="s.value" :value="s.value">{{ s.label }}</option>
                  </select>
                  <input
                    v-model="rule.expression"
                    class="input mono"
                    :placeholder="rule.source === 'jsonpath' ? '$.data.token' : rule.source === 'header' ? '响应头名称，如 X-Token' : '无需填写'"
                    :disabled="rule.source === 'status' || rule.source === 'body'"
                  />
                  <button class="btn xs danger" @click="removeExtract(step, ri)">删</button>
                </div>
                <div v-if="!step.extract.length" class="muted small">暂未配置提取规则</div>
              </div>

              <div class="sub-block">
                <div class="sub-title">步骤断言</div>
                <AssertEditor v-model="step.assertions" />
              </div>
            </div>
          </template>
        </div>
      </section>
    </div>

    <section v-if="report" class="panel result-panel">
      <div class="result-head">
        <span class="pill" :class="report.failed === 0 ? 'ok' : 'err'">{{ report.failed === 0 ? "全部通过" : `${report.failed} 步失败` }}</span>
        <strong>{{ report.flow_name }}</strong>
        <span class="muted small">环境：{{ report.env_name || "默认" }} · 通过 {{ report.passed }} / {{ report.total }} · 总耗时 {{ report.duration_ms }}ms · {{ formatTime(report.started_at) }}</span>
        <span class="spacer"></span>
        <button class="btn xs" @click="report = null">关闭</button>
      </div>
      <div class="result-body">
        <div v-for="(s, i) in report.steps" :key="s.step_id" class="step-result">
          <div class="row">
            <span class="step-no">{{ i + 1 }}</span>
            <span class="pill" :class="s.passed ? 'ok' : 'err'">{{ s.passed ? "通过" : "失败" }}</span>
            <strong class="small">{{ s.name }}</strong>
            <span v-if="s.method" class="method" :class="`m-${s.method}`">{{ s.method }}</span>
            <span class="mono small ellipsis" style="max-width: 380px">{{ s.url }}</span>
            <span class="muted small">状态 {{ s.status }} · {{ s.duration_ms }}ms</span>
          </div>
          <div v-if="s.error" class="err-line">错误：{{ s.error }}</div>
          <div v-for="(t, ti) in s.results" :key="ti" class="test-row">
            <span class="pill" :class="t.passed ? 'ok' : 'err'">{{ t.passed ? "PASS" : "FAIL" }}</span>
            <span>{{ t.name }}</span>
            <span class="muted small">{{ t.message }}</span>
            <span v-if="!t.passed && (t.expected || t.actual)" class="muted small mono">期望 {{ t.expected }} / 实际 {{ t.actual }}</span>
          </div>
          <div v-if="s.extracted.length" class="extracted">
            <span class="muted small">已提取：</span>
            <span v-for="kv in s.extracted" :key="kv.key" class="pill info mono">{{ kv.key }} = {{ kv.value }}</span>
          </div>
          <details v-if="s.body_preview" class="body-preview">
            <summary class="small">响应预览</summary>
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
  border-bottom: 1px solid #edf0f4;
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
