<script setup lang="ts">
import { computed, onMounted, onUnmounted, ref, watch } from "vue";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";
import { api } from "../api";
import { t } from "../i18n";
import { errText, useAppStore } from "../stores/app";
import type { PerfReport, RequestTabState } from "../types";
import { statusClass } from "../utils";

const props = defineProps<{ tab: RequestTabState }>();
const store = useAppStore();

interface DistRow {
  label: string;
  count: number;
  pct: number;
}
interface StatusRow extends DistRow {
  status: number;
}
interface PerfResult {
  total: number;
  success: number;
  failed: number;
  elapsedMs: number;
  qps: number;
  avg: number;
  p50: number;
  p95: number;
  p99: number;
  max: number;
  statuses: StatusRow[];
  buckets: DistRow[];
  errors: { message: string; count: number }[];
}

const concurrency = ref(10);
const totalReq = ref(100);
const running = ref(false);
const done = ref(0);
const targetTotal = ref(0);
const result = ref<PerfResult | null>(null);

let disposed = false;
// 压测批次序号：切换标签或重新开始时递增，旧的运行结果不再回写界面
let runSeq = 0;
let currentRunId = 0;
let runIdSeq = 0;
let unlisten: UnlistenFn | null = null;

const progressPct = computed(() => (targetTotal.value ? Math.min(100, Math.round((done.value / targetTotal.value) * 100)) : 0));

const BUCKET_LABELS = ["0–50 ms", "50–100 ms", "100–200 ms", "200–500 ms", "500–1000 ms", "≥1000 ms"];

function formatMs(ms: number): string {
  if (ms >= 1000) return `${(ms / 1000).toFixed(2)} s`;
  return `${ms.toFixed(1)} ms`;
}

function percent(part: number, total: number): string {
  if (!total) return "0%";
  return `${((part / total) * 100).toFixed(1)}%`;
}

function fromReport(report: PerfReport): PerfResult {
  const total = report.total;
  const statuses: StatusRow[] = report.statuses.map((s) => ({
    status: s.status,
    label: s.status ? String(s.status) : t("perf.networkError"),
    count: s.count,
    pct: total ? (s.count / total) * 100 : 0,
  }));
  const buckets: DistRow[] = BUCKET_LABELS.map((label, i) => {
    const count = report.buckets[i] ?? 0;
    return { label, count, pct: total ? (count / total) * 100 : 0 };
  });
  return {
    total,
    success: report.success,
    failed: report.failed,
    elapsedMs: report.elapsed_ms,
    qps: report.qps,
    avg: report.avg_ms,
    p50: report.p50_ms,
    p95: report.p95_ms,
    p99: report.p99_ms,
    max: report.max_ms,
    statuses,
    buckets,
    errors: report.errors.map((e) => ({ message: e.message, count: e.count })),
  };
}

async function start() {
  if (running.value) return;
  const c = Math.floor(Number(concurrency.value));
  const n = Math.floor(Number(totalReq.value));
  if (!props.tab.spec.url.trim()) {
    store.notify(t("perf.needUrl"), "err");
    return;
  }
  if (!(c >= 1 && c <= 1000) || !(n >= 1 && n <= 100000)) {
    store.notify(t("perf.badRange"), "err");
    return;
  }
  concurrency.value = c;
  totalReq.value = n;
  const seq = ++runSeq;
  const runId = Date.now() * 100 + (++runIdSeq % 100);
  currentRunId = runId;
  done.value = 0;
  targetTotal.value = n;
  result.value = null;
  running.value = true;
  try {
    const report = await api.perfRun({
      run_id: runId,
      api_id: props.tab.api_id ?? null,
      project_id: props.tab.project_id || store.activeProjectId,
      env_id: store.activeEnvId,
      spec: props.tab.spec,
      concurrency: c,
      total: n,
    });
    if (disposed || seq !== runSeq) return;
    done.value = report.total;
    targetTotal.value = report.total;
    result.value = fromReport(report);
  } catch (e) {
    if (seq === runSeq) store.notify(errText(e), "err");
  } finally {
    if (seq === runSeq && !disposed) running.value = false;
    if (currentRunId === runId) currentRunId = 0;
  }
}

function stop() {
  if (!currentRunId) return;
  const id = currentRunId;
  void api.perfStop(id).catch(() => {});
}

// 标签切换时复用同一面板：中止上一个标签的压测并清空展示，避免结果串到新标签
watch(
  () => props.tab.key,
  () => {
    runSeq++;
    stop();
    running.value = false;
    done.value = 0;
    targetTotal.value = 0;
    result.value = null;
  },
);

onMounted(async () => {
  try {
    unlisten = await listen<{ run_id: number; done: number; total: number }>("perf:progress", (e) => {
      const ev = e.payload;
      if (running.value && ev.run_id === currentRunId) done.value = ev.done;
    });
  } catch {
    /* 非 Tauri 环境没有事件通道，进度条保持初始值 */
  }
});

onUnmounted(() => {
  disposed = true;
  stop();
  unlisten?.();
});
</script>

<template>
  <div class="perf">
    <div class="perf-heading">
      <div class="perf-title">{{ t("perf.title") }}</div>
      <div class="muted small">{{ t("perf.desc") }}</div>
    </div>

    <div class="perf-bar">
      <label class="perf-field">
        <span>{{ t("perf.concurrency") }}</span>
        <input v-model.number="concurrency" class="input perf-num" type="number" min="1" max="1000" :disabled="running" />
      </label>
      <label class="perf-field">
        <span>{{ t("perf.total") }}</span>
        <input v-model.number="totalReq" class="input perf-num" type="number" min="1" max="100000" :disabled="running" />
      </label>
      <button v-if="!running" type="button" class="btn primary" @click="start">{{ t("perf.start") }}</button>
      <button v-else type="button" class="btn danger" @click="stop">{{ t("perf.stop") }}</button>
      <span v-if="running" class="muted small">{{ t("perf.progress", { done, total: targetTotal }) }}</span>
      <span class="spacer"></span>
      <span v-if="running" class="perf-spin" aria-hidden="true"></span>
    </div>

    <div v-if="running" class="perf-progress">
      <div class="perf-progress-fill" :style="{ width: `${progressPct}%` }"></div>
    </div>

    <div v-if="!running && !result" class="perf-empty">{{ t("perf.empty") }}</div>

    <template v-else-if="result">
      <div class="perf-stats">
        <div class="perf-stat">
          <div class="perf-stat-label">{{ t("perf.successRate") }}</div>
          <div class="perf-stat-val" :class="result.failed ? 'warn' : 'ok'">{{ percent(result.success, result.total) }}</div>
          <div class="perf-stat-sub muted small">{{ result.success }} / {{ result.total }}</div>
        </div>
        <div class="perf-stat">
          <div class="perf-stat-label">{{ t("perf.qps") }}</div>
          <div class="perf-stat-val">{{ result.qps.toFixed(1) }}</div>
        </div>
        <div class="perf-stat">
          <div class="perf-stat-label">{{ t("perf.totalTime") }}</div>
          <div class="perf-stat-val">{{ formatMs(result.elapsedMs) }}</div>
        </div>
        <div class="perf-stat">
          <div class="perf-stat-label">{{ t("perf.avg") }}</div>
          <div class="perf-stat-val">{{ formatMs(result.avg) }}</div>
        </div>
        <div class="perf-stat">
          <div class="perf-stat-label">{{ t("perf.p50") }}</div>
          <div class="perf-stat-val">{{ formatMs(result.p50) }}</div>
        </div>
        <div class="perf-stat">
          <div class="perf-stat-label">{{ t("perf.p95") }}</div>
          <div class="perf-stat-val">{{ formatMs(result.p95) }}</div>
        </div>
        <div class="perf-stat">
          <div class="perf-stat-label">{{ t("perf.p99") }}</div>
          <div class="perf-stat-val">{{ formatMs(result.p99) }}</div>
        </div>
        <div class="perf-stat">
          <div class="perf-stat-label">{{ t("perf.max") }}</div>
          <div class="perf-stat-val">{{ formatMs(result.max) }}</div>
        </div>
      </div>

      <div class="perf-grid">
        <section class="perf-card">
          <div class="perf-card-title">{{ t("perf.latencyDist") }}</div>
          <div class="perf-bars">
            <div v-for="b in result.buckets" :key="b.label" class="perf-bar-row">
              <span class="perf-bar-label">{{ b.label }}</span>
              <span class="perf-bar-track"><span class="perf-bar-fill" :style="{ width: `${b.pct}%` }"></span></span>
              <span class="perf-bar-num">{{ b.count }}</span>
            </div>
          </div>
        </section>
        <section class="perf-card">
          <div class="perf-card-title">{{ t("perf.statusDist") }}</div>
          <div v-if="result.statuses.length" class="perf-bars">
            <div v-for="s in result.statuses" :key="s.status" class="perf-bar-row">
              <span class="perf-bar-label" :class="s.status ? statusClass(s.status) : 'err'">{{ s.label }}</span>
              <span class="perf-bar-track"><span class="perf-bar-fill" :style="{ width: `${s.pct}%` }"></span></span>
              <span class="perf-bar-num">{{ s.count }}</span>
            </div>
          </div>
        </section>
      </div>

      <section class="perf-card">
        <div class="perf-card-title">{{ t("perf.errors") }}</div>
        <div v-if="result.errors.length" class="perf-errors">
          <div v-for="(e, i) in result.errors" :key="i" class="perf-error-row">
            <span class="pill err">{{ e.count }}</span>
            <span class="perf-error-msg mono">{{ e.message }}</span>
          </div>
        </div>
        <div v-else class="muted small">{{ t("perf.noErrors") }}</div>
      </section>
    </template>
  </div>
</template>

<style scoped>
.perf {
  flex: 1;
  min-height: 0;
  overflow: auto;
  padding: 14px 16px 20px;
  display: flex;
  flex-direction: column;
  gap: 14px;
  background: var(--panel);
}
.perf-heading {
  display: flex;
  flex-direction: column;
  gap: 3px;
}
.perf-title {
  font-size: 15px;
  font-weight: 650;
}
.perf-bar {
  display: flex;
  align-items: center;
  gap: 12px;
  flex-wrap: wrap;
  padding: 10px 12px;
  border: 1px solid var(--border);
  border-radius: 8px;
  background: var(--panel-2);
}
.perf-field {
  display: inline-flex;
  align-items: center;
  gap: 8px;
  font-size: 13px;
  color: var(--text-2);
}
.perf-num {
  width: 104px;
  height: 32px;
}
.perf-progress {
  height: 6px;
  border-radius: 99px;
  background: var(--pill-bg);
  overflow: hidden;
}
.perf-progress-fill {
  height: 100%;
  border-radius: 99px;
  background: var(--primary);
  transition: width 0.12s linear;
}
.perf-spin {
  width: 14px;
  height: 14px;
  border: 2px solid var(--spinner-track);
  border-top-color: var(--primary);
  border-radius: 50%;
  animation: perf-spin 0.8s linear infinite;
}
@keyframes perf-spin {
  to {
    transform: rotate(360deg);
  }
}
.perf-empty {
  flex: 1;
  display: flex;
  align-items: center;
  justify-content: center;
  padding: 36px 16px;
  color: var(--muted);
  font-size: 13.5px;
}
.perf-stats {
  display: grid;
  grid-template-columns: repeat(auto-fit, minmax(142px, 1fr));
  gap: 10px;
}
.perf-stat {
  border: 1px solid var(--border);
  border-radius: 8px;
  padding: 10px 12px;
  background: var(--panel);
  display: flex;
  flex-direction: column;
  gap: 4px;
  min-width: 0;
}
.perf-stat-label {
  font-size: 12px;
  color: var(--muted);
}
.perf-stat-val {
  font-family: var(--mono);
  font-size: 18px;
  font-weight: 650;
  color: var(--text);
  white-space: nowrap;
  overflow: hidden;
  text-overflow: ellipsis;
}
.perf-stat-val.ok {
  color: var(--ok);
}
.perf-stat-val.warn {
  color: var(--danger);
}
.perf-stat-sub {
  font-family: var(--mono);
}
.perf-grid {
  display: grid;
  grid-template-columns: repeat(auto-fit, minmax(320px, 1fr));
  gap: 12px;
}
.perf-card {
  border: 1px solid var(--border);
  border-radius: 8px;
  padding: 12px 14px;
  background: var(--panel);
  display: flex;
  flex-direction: column;
  gap: 10px;
  min-width: 0;
}
.perf-card-title {
  font-size: 13.5px;
  font-weight: 600;
  color: var(--text-2);
}
.perf-bars {
  display: flex;
  flex-direction: column;
  gap: 7px;
}
.perf-bar-row {
  display: grid;
  grid-template-columns: 92px 1fr 46px;
  align-items: center;
  gap: 10px;
  font-size: 12.5px;
}
.perf-bar-label {
  font-family: var(--mono);
  color: var(--text-2);
  white-space: nowrap;
}
.perf-bar-track {
  height: 8px;
  border-radius: 99px;
  background: var(--pill-bg);
  overflow: hidden;
}
.perf-bar-fill {
  display: block;
  height: 100%;
  border-radius: 99px;
  background: var(--primary);
  transition: width 0.2s;
}
.perf-bar-num {
  text-align: right;
  font-family: var(--mono);
  color: var(--text-2);
}
.perf-errors {
  display: flex;
  flex-direction: column;
  gap: 6px;
}
.perf-error-row {
  display: flex;
  align-items: flex-start;
  gap: 8px;
}
.perf-error-msg {
  font-size: 12px;
  color: var(--danger-text);
  word-break: break-word;
  line-height: 1.6;
}
</style>
