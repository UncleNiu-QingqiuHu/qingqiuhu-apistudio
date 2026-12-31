<script setup lang="ts">
import { onMounted, ref, watch } from "vue";
import { isTauri } from "@tauri-apps/api/core";
import { revealItemInDir } from "@tauri-apps/plugin-opener";
import { api } from "../api";
import { t } from "../i18n";
import { errText, useAppStore } from "../stores/app";
import { copyText } from "../utils";
import type { ChangeLogEntry, ExportFile, MergeItem, MergePlan, MergeResult } from "../types";

const store = useAppStore();

const shareContent = ref("");
const shareBusy = ref(false);
const shareFile = ref<ExportFile | null>(null);
const shareError = ref("");

const importContent = ref("");
const plan = ref<MergePlan | null>(null);
const planError = ref("");
const previewBusy = ref(false);
const strategy = ref("skip");
const merging = ref(false);
const result = ref<MergeResult | null>(null);

const log = ref<ChangeLogEntry[]>([]);
const logBusy = ref(false);

type Key = Parameters<typeof t>[0];

const KIND_LABELS: Record<string, Key> = {
  folder: "collab.kindFolder",
  api: "collab.kindApi",
  environment: "collab.kindEnvironment",
  mock_rule: "collab.kindMock",
  test_case: "collab.kindTestCase",
  test_suite: "collab.kindTestSuite",
  flow: "collab.kindFlow",
  project: "collab.kindApi",
};

const STATUS_LABELS: Record<string, Key> = {
  new: "collab.statusNew",
  conflict: "collab.statusConflict",
  same: "collab.statusSame",
  added: "collab.statusAdded",
  updated: "collab.statusUpdated",
  skipped: "collab.statusSkipped",
  renamed: "collab.statusRenamed",
};

const ACTION_LABELS: Record<string, Key> = {
  create: "collab.actionCreate",
  update: "collab.actionUpdate",
  delete: "collab.actionDelete",
  merge: "collab.actionMerge",
  import: "collab.actionImport",
};

const STRATEGIES: { key: string; label: Key }[] = [
  { key: "skip", label: "collab.strategySkip" },
  { key: "overwrite", label: "collab.strategyOverwrite" },
  { key: "rename", label: "collab.strategyRename" },
];

function kindLabel(kind: string): string {
  return t(KIND_LABELS[kind] ?? "collab.kindApi");
}

function statusLabel(status: string): string {
  return t(STATUS_LABELS[status] ?? "collab.statusSame");
}

function actionLabel(action: string): string {
  return t(ACTION_LABELS[action] ?? "collab.actionUpdate");
}

function formatTime(value: string): string {
  return value ? value.replace("T", " ").slice(0, 19) : "";
}

async function loadLog() {
  logBusy.value = true;
  try {
    log.value = await api.listChangelog(store.activeProjectId || 0, 100);
  } catch (e) {
    store.notify(errText(e), "err");
  } finally {
    logBusy.value = false;
  }
}

function resetTransient() {
  shareContent.value = "";
  shareFile.value = null;
  importContent.value = "";
  plan.value = null;
  planError.value = "";
  result.value = null;
}

onMounted(() => {
  void loadLog();
});
watch(
  () => store.activeProjectId,
  () => {
    resetTransient();
    void loadLog();
  },
);

async function generateShare() {
  if (!store.activeProjectId || shareBusy.value) return;
  shareBusy.value = true;
  shareFile.value = null;
  shareError.value = "";
  try {
    shareContent.value = await api.exportShare(store.activeProjectId);
  } catch (e) {
    shareError.value = errText(e);
    store.notify(shareError.value, "err");
  } finally {
    shareBusy.value = false;
  }
}

async function copyShare() {
  const ok = await copyText(shareContent.value);
  store.notify(ok ? t("collab.shareCopied") : t("common.copyFailed"), ok ? "ok" : "err");
}

async function saveShareFile() {
  if (!store.activeProjectId) return;
  try {
    shareFile.value = await api.exportShareFile(store.activeProjectId);
    store.notify(t("collab.shareSaved", { path: shareFile.value.path }), "ok");
  } catch (e) {
    store.notify(errText(e), "err");
  }
}

async function onShareFile(e: Event) {
  const input = e.target as HTMLInputElement;
  const file = input.files?.[0];
  if (!file) return;
  importContent.value = await file.text();
  plan.value = null;
  planError.value = "";
  result.value = null;
  input.value = "";
}

async function previewMerge() {
  if (!importContent.value.trim()) {
    planError.value = t("collab.needContent");
    return;
  }
  if (!store.activeProjectId) return;
  previewBusy.value = true;
  planError.value = "";
  result.value = null;
  try {
    plan.value = await api.previewMerge(store.activeProjectId, importContent.value);
  } catch (e) {
    planError.value = errText(e);
    plan.value = null;
  } finally {
    previewBusy.value = false;
  }
}

async function applyMerge() {
  if (!store.activeProjectId || !importContent.value.trim() || merging.value) return;
  merging.value = true;
  try {
    const res = await api.applyMerge(store.activeProjectId, importContent.value, strategy.value);
    result.value = res;
    plan.value = null;
    store.notify(
      t("collab.applied", { added: res.added, updated: res.updated, skipped: res.skipped, renamed: res.renamed }),
      "ok",
    );
    await Promise.all([store.reloadTree(), store.refreshEnvironments(), loadLog()]);
  } catch (e) {
    planError.value = errText(e);
  } finally {
    merging.value = false;
  }
}

async function clearLog() {
  const ok = await store.askConfirm(t("collab.logClear") + "？", t("collab.logTitle"));
  if (!ok) return;
  try {
    await api.clearChangelog(store.activeProjectId || 0);
    store.notify(t("collab.logCleared"), "warn");
    await loadLog();
  } catch (e) {
    store.notify(errText(e), "err");
  }
}

async function openDir(dir: string) {
  if (!isTauri()) {
    if (await copyText(dir)) store.notify(t("about.copiedUrl"), "ok");
    return;
  }
  try {
    await api.openAppFolder("exports");
  } catch (e) {
    store.notify(t("docs.openFailed", { err: errText(e) }), "err");
  }
}

async function reveal(path: string) {
  if (!isTauri()) return;
  try {
    await revealItemInDir(path);
  } catch (e) {
    store.notify(t("docs.openFailed", { err: errText(e) }), "err");
  }
}

function statusClass(item: MergeItem): string {
  if (item.status === "conflict") return "warn";
  if (item.status === "new" || item.status === "added") return "ok";
  if (item.status === "renamed" || item.status === "updated") return "info";
  return "";
}
</script>

<template>
  <div class="view">
    <div class="view-head">
      <h3>{{ t("collab.title") }}</h3>
      <span class="muted small">{{ t("collab.subtitle") }}</span>
    </div>

    <div v-if="!store.activeProjectId" class="empty panel docs-empty">{{ t("collab.needProject") }}</div>
    <div v-else class="collab-scroll">
      <div class="collab-grid">
        <!-- 导出分享包 -->
        <section class="panel collab-card">
          <div class="collab-card-head">{{ t("collab.shareTitle") }}</div>
          <div class="collab-card-body">
            <p class="hint">{{ t("collab.shareDesc") }}</p>
            <div class="row wrap">
              <button class="btn sm primary" :disabled="shareBusy" @click="generateShare">
                {{ shareBusy ? t("collab.shareBusy") : t("collab.shareBtn") }}
              </button>
              <button class="btn sm" :disabled="!shareContent" @click="copyShare">{{ t("collab.shareCopy") }}</button>
              <button class="btn sm" :disabled="!store.activeProjectId" @click="saveShareFile">{{ t("collab.shareSave") }}</button>
            </div>
            <div v-if="shareError" class="about-alert error" style="margin-top: 0">{{ shareError }}</div>
            <div v-if="shareFile" class="docs-exported">
              <span class="ellipsis" :title="shareFile.path">{{ t("collab.shareSaved", { path: shareFile.path }) }}</span>
              <button class="btn xs" @click="reveal(shareFile.path)">{{ t("docs.reveal") }}</button>
              <button class="btn xs" @click="openDir(shareFile.dir)">{{ t("docs.openDir") }}</button>
            </div>
            <textarea
              v-model="shareContent"
              class="textarea mono"
              rows="9"
              readonly
              :placeholder="t('collab.sharePlaceholder')"
            ></textarea>
          </div>
        </section>

        <!-- 导入合并 -->
        <section class="panel collab-card">
          <div class="collab-card-head">{{ t("collab.mergeTitle") }}</div>
          <div class="collab-card-body">
            <p class="hint">{{ t("collab.mergeDesc") }}</p>
            <div class="row wrap">
              <label class="btn sm">
                {{ t("collab.pickFile") }}
                <input type="file" accept=".json,application/json" style="display: none" @change="onShareFile" />
              </label>
              <button class="btn sm" :disabled="previewBusy || !importContent.trim()" @click="previewMerge">
                {{ previewBusy ? t("collab.previewBusy") : t("collab.preview") }}
              </button>
            </div>
            <textarea
              v-model="importContent"
              class="textarea mono"
              rows="7"
              :placeholder="t('collab.mergePlaceholder')"
            ></textarea>
            <div v-if="planError" class="about-alert error" style="margin-top: 0">{{ planError }}</div>

            <template v-if="plan">
              <div class="collab-plan-head">
                <span class="pill info">{{ t("collab.sourceProject", { name: plan.project_name || "—" }) }}</span>
                <span class="muted small">{{ t("collab.sourceMeta", { by: plan.exported_by || "—", at: formatTime(plan.exported_at) || "—" }) }}</span>
                <span class="pill" :class="plan.checksum_ok ? 'ok' : 'err'">
                  {{ plan.checksum_ok ? t("collab.checksumOk") : t("collab.checksumBad") }}
                </span>
              </div>
              <div class="collab-stats">
                <span class="pill ok">{{ t("collab.statNew", { n: plan.new_count }) }}</span>
                <span class="pill warn">{{ t("collab.statConflict", { n: plan.conflict_count }) }}</span>
                <span class="pill">{{ t("collab.statSame", { n: plan.same_count }) }}</span>
              </div>

              <div v-if="plan.items.length" class="collab-items">
                <div v-for="(it, i) in plan.items" :key="i" class="collab-item">
                  <span class="pill">{{ kindLabel(it.kind) }}</span>
                  <span class="ellipsis collab-item-name" :title="it.name">{{ it.name }}</span>
                  <span class="ellipsis muted small collab-item-detail" :title="it.detail">{{ it.detail }}</span>
                  <span class="pill" :class="statusClass(it)">{{ statusLabel(it.status) }}</span>
                </div>
              </div>
              <p v-else class="hint">{{ t("collab.planEmpty") }}</p>

              <template v-if="plan.checksum_ok">
                <div class="field">
                  <label>{{ t("collab.strategy") }}</label>
                  <div class="collab-strategies">
                    <label v-for="s in STRATEGIES" :key="s.key" class="check-row">
                      <input v-model="strategy" type="radio" name="merge-strategy" :value="s.key" />
                      <span>{{ t(s.label) }}</span>
                    </label>
                  </div>
                </div>
                <div class="row">
                  <button class="btn primary" :disabled="merging" @click="applyMerge">
                    {{ merging ? t("collab.applying") : t("collab.apply") }}
                  </button>
                </div>
              </template>
            </template>

            <template v-if="result">
              <div class="about-alert ok" style="margin-top: 0">
                {{ t("collab.applied", { added: result.added, updated: result.updated, skipped: result.skipped, renamed: result.renamed }) }}
              </div>
              <div v-if="result.items.length" class="collab-items">
                <div v-for="(it, i) in result.items" :key="i" class="collab-item">
                  <span class="pill">{{ kindLabel(it.kind) }}</span>
                  <span class="ellipsis collab-item-name" :title="it.name">{{ it.name }}</span>
                  <span class="ellipsis muted small collab-item-detail" :title="it.detail">{{ it.detail }}</span>
                  <span class="pill" :class="statusClass(it)">{{ statusLabel(it.status) }}</span>
                </div>
              </div>
            </template>
          </div>
        </section>
      </div>

      <!-- 变更记录 -->
      <section class="panel collab-card">
        <div class="collab-card-head">
          <span>{{ t("collab.logTitle") }}</span>
          <span class="spacer"></span>
          <button class="btn xs" :disabled="logBusy" @click="loadLog">{{ t("common.refresh") }}</button>
          <button class="btn xs danger" :disabled="!log.length" @click="clearLog">{{ t("collab.logClear") }}</button>
        </div>
        <div class="collab-card-body">
          <p class="hint">{{ t("collab.logDesc") }}</p>
          <div v-if="!log.length" class="empty">{{ t("collab.logEmpty") }}</div>
          <div v-else class="collab-log">
            <table class="tbl">
              <thead>
                <tr>
                  <th style="width: 150px">{{ t("collab.logTime") }}</th>
                  <th style="width: 110px">{{ t("collab.logActor") }}</th>
                  <th style="width: 74px">{{ t("collab.logAction") }}</th>
                  <th style="width: 190px">{{ t("collab.logTarget") }}</th>
                  <th>{{ t("collab.logDetail") }}</th>
                </tr>
              </thead>
              <tbody>
                <tr v-for="entry in log" :key="entry.id">
                  <td class="mono small muted">{{ formatTime(entry.created_at) }}</td>
                  <td class="ellipsis" style="max-width: 110px" :title="entry.actor">{{ entry.actor || "—" }}</td>
                  <td>
                    <span class="pill" :class="entry.action === 'delete' ? 'err' : entry.action === 'merge' ? 'info' : ''">
                      {{ actionLabel(entry.action) }}
                    </span>
                  </td>
                  <td class="ellipsis" style="max-width: 190px" :title="`${kindLabel(entry.target_type)} · ${entry.target_name}`">
                    <span class="muted small">{{ kindLabel(entry.target_type) }}</span>
                    {{ entry.target_name }}
                  </td>
                  <td class="small ellipsis" style="max-width: 420px" :title="entry.detail">{{ entry.detail || "—" }}</td>
                </tr>
              </tbody>
            </table>
          </div>
        </div>
      </section>
    </div>
  </div>
</template>
