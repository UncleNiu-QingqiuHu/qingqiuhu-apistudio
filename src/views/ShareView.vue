<script setup lang="ts">
import { computed, onMounted, ref, watch } from "vue";
import { isTauri } from "@tauri-apps/api/core";
import { revealItemInDir } from "@tauri-apps/plugin-opener";
import { api } from "../api";
import { t } from "../i18n";
import { errText, useAppStore } from "../stores/app";
import { copyText } from "../utils";
import type { ExportFile, Workspace } from "../types";

const store = useAppStore();

// 导出分享包
const shareContent = ref("");
const shareBusy = ref(false);
const shareFile = ref<ExportFile | null>(null);
const shareError = ref("");

// 导入为新项目
const workspaces = ref<Workspace[]>([]);
const targetWorkspaceId = ref(0);
const importContent = ref("");
const importError = ref("");
const importBusy = ref(false);

const canImport = computed(
  () => !!importContent.value.trim() && targetWorkspaceId.value > 0 && workspaces.value.length > 0 && !importBusy.value,
);

async function loadWorkspaces() {
  try {
    workspaces.value = await api.workspaceList();
  } catch (e) {
    workspaces.value = [];
    store.notify(errText(e), "err");
  }
  if (!workspaces.value.some((w) => w.id === targetWorkspaceId.value)) {
    targetWorkspaceId.value = workspaces.value[0]?.id ?? 0;
  }
}

onMounted(() => {
  void loadWorkspaces();
});

watch(
  () => store.activeProjectId,
  () => {
    shareContent.value = "";
    shareFile.value = null;
    shareError.value = "";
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
  store.notify(ok ? t("share.copied") : t("common.copyFailed"), ok ? "ok" : "err");
}

async function saveShareFile() {
  if (!store.activeProjectId) return;
  try {
    shareFile.value = await api.exportShareFile(store.activeProjectId);
    store.notify(t("share.saved", { path: shareFile.value.path }), "ok");
  } catch (e) {
    store.notify(errText(e), "err");
  }
}

async function onImportFile(e: Event) {
  const input = e.target as HTMLInputElement;
  const file = input.files?.[0];
  if (!file) return;
  try {
    importContent.value = await file.text();
    importError.value = "";
  } catch (e) {
    importError.value = errText(e);
    store.notify(importError.value, "err");
  } finally {
    input.value = "";
  }
}

async function doImport() {
  if (importBusy.value) return;
  if (!targetWorkspaceId.value) {
    importError.value = t("share.noWorkspace");
    return;
  }
  if (!importContent.value.trim()) {
    importError.value = t("share.needContent");
    return;
  }
  importBusy.value = true;
  importError.value = "";
  try {
    const project = await api.importShareProject(importContent.value, targetWorkspaceId.value);
    importContent.value = "";
    store.notify(t("share.imported", { name: project.name }), "ok");
    await store.reloadProjects(project.id);
  } catch (e) {
    importError.value = errText(e);
    store.notify(importError.value, "err");
  } finally {
    importBusy.value = false;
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
</script>

<style scoped>
/* 分享页固定单列：导出与导入上下堆叠，宽内容区下两侧卡片不再并排挤压文本域 */
.collab-grid {
  grid-template-columns: minmax(0, 1fr);
}
</style>

<template>
  <div class="view">
    <div class="view-head">
      <h3>{{ t("share.title") }}</h3>
      <span class="muted small">{{ t("share.subtitle") }}</span>
    </div>

    <div class="collab-scroll">
      <div class="collab-grid">
        <!-- 导出分享包 -->
        <section class="panel collab-card">
          <div class="collab-card-head">{{ t("share.exportTitle") }}</div>
          <div class="collab-card-body">
            <p class="hint">{{ t("share.exportDesc") }}</p>
            <p v-if="!store.activeProjectId" class="hint">{{ t("share.needProject") }}</p>
            <div class="row wrap">
              <button class="btn sm primary" :disabled="shareBusy || !store.activeProjectId" @click="generateShare">
                {{ shareBusy ? t("share.busy") : t("share.generate") }}
              </button>
              <button class="btn sm" :disabled="!shareContent" @click="copyShare">{{ t("share.copy") }}</button>
              <button class="btn sm" :disabled="!store.activeProjectId" @click="saveShareFile">
                {{ t("share.saveFile") }}
              </button>
            </div>
            <div v-if="shareError" class="about-alert error" style="margin-top: 0">{{ shareError }}</div>
            <div v-if="shareFile" class="docs-exported">
              <span class="ellipsis" :title="shareFile.path">{{ t("share.saved", { path: shareFile.path }) }}</span>
              <button class="btn xs" @click="reveal(shareFile.path)">{{ t("docs.reveal") }}</button>
              <button class="btn xs" @click="openDir(shareFile.dir)">{{ t("docs.openDir") }}</button>
            </div>
            <textarea
              v-model="shareContent"
              class="textarea mono"
              rows="11"
              readonly
              :placeholder="t('share.placeholder')"
            ></textarea>
          </div>
        </section>

        <!-- 导入为新项目 -->
        <section class="panel collab-card">
          <div class="collab-card-head">{{ t("share.importTitle") }}</div>
          <div class="collab-card-body">
            <p class="hint">{{ t("share.importDesc") }}</p>
            <div class="field">
              <label>{{ t("share.targetWorkspace") }}</label>
              <div class="row">
                <select v-model.number="targetWorkspaceId" class="select" :disabled="!workspaces.length || importBusy">
                  <option v-for="w in workspaces" :key="w.id" :value="w.id">{{ w.name }} — {{ w.path }}</option>
                </select>
                <button class="btn sm" :disabled="importBusy" @click="loadWorkspaces">{{ t("common.refresh") }}</button>
              </div>
            </div>
            <div v-if="!workspaces.length" class="about-alert info" style="margin-top: 0">
              {{ t("share.noWorkspace") }}
            </div>
            <div class="row wrap">
              <label class="btn sm">
                {{ t("share.pickFile") }}
                <input type="file" accept=".json,application/json" style="display: none" @change="onImportFile" />
              </label>
            </div>
            <textarea
              v-model="importContent"
              class="textarea mono"
              rows="9"
              :placeholder="t('share.importPlaceholder')"
            ></textarea>
            <div v-if="importError" class="about-alert error" style="margin-top: 0">{{ importError }}</div>
            <div class="row">
              <button class="btn primary" :disabled="!canImport" @click="doImport">
                {{ importBusy ? t("share.importBusy") : t("share.importBtn") }}
              </button>
            </div>
          </div>
        </section>
      </div>
    </div>
  </div>
</template>
