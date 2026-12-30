<script setup lang="ts">
import { computed, onMounted, ref } from "vue";
import { isTauri } from "@tauri-apps/api/core";
import { api } from "../api";
import { t, type MessageKey } from "../i18n";
import { errText, useAppStore } from "../stores/app";
import type { UpdateConfig, UpdatePhase } from "../types";
import { downloadPercent, formatBytes, updateStatus } from "../updater";

const PHASE_KEYS: Record<UpdatePhase, MessageKey> = {
  idle: "update.phase.idle",
  checking: "update.phase.checking",
  up_to_date: "update.phase.up_to_date",
  available: "update.phase.available",
  downloading: "update.phase.downloading",
  ready: "update.phase.ready",
  installing: "update.phase.installing",
  error: "update.phase.error",
};

const store = useAppStore();
const config = ref<UpdateConfig | null>(null);
const actionBusy = ref(false);
const configBusy = ref(false);
const actionError = ref("");
const configError = ref("");

onMounted(async () => {
  if (!isTauri()) return;
  try {
    config.value = await api.updateConfigGet();
  } catch (e) {
    configError.value = errText(e);
  }
});

const status = computed(() => updateStatus.value);
const phase = computed(() => status.value.phase);
const percent = computed(() => downloadPercent(status.value));
const busyPhase = computed(() => phase.value === "checking" || phase.value === "downloading" || phase.value === "installing");
const canCheck = computed(() => isTauri() && !actionBusy.value && !busyPhase.value && phase.value !== "ready");
const showDownload = computed(() => phase.value === "available" || (phase.value === "error" && status.value.version !== null));
const errorText = computed(() => status.value.error || actionError.value);
const phaseLabel = computed(() => t(PHASE_KEYS[phase.value]));

async function runCheck() {
  if (actionBusy.value) return;
  actionBusy.value = true;
  actionError.value = "";
  try {
    updateStatus.value = await api.updateCheck();
  } catch (e) {
    actionError.value = errText(e);
  } finally {
    actionBusy.value = false;
  }
}

async function runDownload() {
  if (actionBusy.value) return;
  actionBusy.value = true;
  actionError.value = "";
  try {
    updateStatus.value = await api.updateDownload();
  } catch (e) {
    actionError.value = errText(e);
  } finally {
    actionBusy.value = false;
  }
}

async function runInstall() {
  if (actionBusy.value) return;
  actionBusy.value = true;
  actionError.value = "";
  try {
    // 正常情况下命令不会返回：Windows 上安装器接管并退出进程，macOS / Linux 安装后自动重启。
    await api.updateInstall();
  } catch (e) {
    actionError.value = errText(e);
  } finally {
    actionBusy.value = false;
  }
}

async function toggle(key: keyof UpdateConfig, value: boolean) {
  if (!config.value || configBusy.value) return;
  const previous = config.value;
  const next = { ...config.value, [key]: value };
  config.value = next;
  configError.value = "";
  configBusy.value = true;
  try {
    config.value = await api.updateConfigSet(next);
  } catch (e) {
    config.value = previous;
    configError.value = errText(e);
  } finally {
    configBusy.value = false;
  }
}

function onToggle(key: keyof UpdateConfig, e: Event) {
  void toggle(key, (e.target as HTMLInputElement).checked);
}
</script>

<template>
  <section class="about-card">
    <div class="about-card-head">
      <span class="about-card-title">{{ t("update.title") }}</span>
      <span class="upd-state" :class="phase">{{ phaseLabel }}</span>
    </div>

    <div v-if="!isTauri()" class="about-alert info" style="margin-top: 0; margin-bottom: 12px">{{ t("update.browserOnly") }}</div>

    <div class="about-kv">
      <div class="about-row about-row-pair">
        <div class="about-pair">
          <span class="about-k">{{ t("update.currentVersion") }}</span>
          <span class="about-v">v{{ status.current_version || store.appInfo?.version || "0.0.0" }}</span>
        </div>
        <div class="about-pair">
          <span class="about-k">{{ t("update.latestVersion") }}</span>
          <span class="about-v">{{ status.version ? `v${status.version}` : "—" }}</span>
        </div>
      </div>
    </div>

    <div v-if="phase === 'checking'" class="upd-line">
      <span class="upd-spin"></span>
      <span>{{ t("update.checking") }}</span>
    </div>

    <div v-else-if="phase === 'up_to_date'" class="about-alert ok">{{ t("update.upToDate") }}</div>

    <div v-else-if="phase === 'available'" class="about-alert info">
      {{ t("update.available", { version: status.version ?? "" }) }}
    </div>

    <div v-else-if="phase === 'downloading'" class="upd-progress">
      <div class="upd-bar">
        <div class="upd-bar-fill" :class="{ indeterminate: percent === null }" :style="percent !== null ? { width: `${percent}%` } : undefined"></div>
      </div>
      <div class="upd-progress-line">
        <span>{{ t("update.downloading", { version: status.version ?? "" }) }}</span>
        <span class="upd-progress-num">
          {{ percent !== null ? `${percent}% · ` : "" }}
          {{
            status.total
              ? t("update.downloadedKnown", { done: formatBytes(status.downloaded), total: formatBytes(status.total) })
              : t("update.downloadedUnknown", { done: formatBytes(status.downloaded) })
          }}
        </span>
      </div>
    </div>

    <div v-else-if="phase === 'ready'" class="about-alert ok">
      {{ t("update.ready", { version: status.version ?? "" }) }}
    </div>

    <div v-else-if="phase === 'installing'" class="upd-line">
      <span class="upd-spin"></span>
      <span>{{ t("update.installing") }}</span>
    </div>

    <div v-if="errorText && phase !== 'idle'" class="about-alert error">{{ errorText }}</div>

    <div v-if="status.version && status.notes" class="upd-notes">
      <div class="upd-notes-head">
        <span>{{ t("update.notes") }}</span>
        <span v-if="status.published_at" class="about-dim">{{ t("update.publishedAt", { date: status.published_at }) }}</span>
      </div>
      <p class="upd-notes-body">{{ status.notes }}</p>
    </div>

    <div class="upd-actions">
      <button class="btn" type="button" :disabled="!canCheck" @click="runCheck">
        {{ phase === "checking" ? t("update.checkingBtn") : t("update.check") }}
      </button>
      <button v-if="phase === 'downloading'" class="btn" type="button" disabled>{{ t("update.downloadingBtn") }}</button>
      <button v-if="phase === 'installing'" class="btn" type="button" disabled>{{ t("update.installingBtn") }}</button>
      <button v-if="showDownload" class="btn primary" type="button" :disabled="actionBusy" @click="runDownload">
        {{ phase === "error" ? t("update.retryDownload") : t("update.download") }}
      </button>
      <button v-if="phase === 'ready'" class="btn primary" type="button" :disabled="actionBusy" @click="runInstall">
        {{ t("update.installNow") }}
      </button>
      <div class="upd-prefs">
        <label class="upd-check">
          <input type="checkbox" :checked="config?.auto_check ?? false" :disabled="!isTauri() || !config || configBusy" @change="onToggle('auto_check', $event)" />
          <span>{{ t("update.autoCheck") }}</span>
        </label>
        <label class="upd-check">
          <input type="checkbox" :checked="config?.auto_download ?? false" :disabled="!isTauri() || !config || configBusy" @change="onToggle('auto_download', $event)" />
          <span>{{ t("update.autoDownload") }}</span>
        </label>
      </div>
    </div>

    <div v-if="configError" class="about-alert error" style="margin-top: 10px">{{ configError }}</div>
  </section>
</template>
