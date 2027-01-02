<script setup lang="ts">
import { computed, onMounted, ref, watch } from "vue";
import { isTauri } from "@tauri-apps/api/core";
import { revealItemInDir } from "@tauri-apps/plugin-opener";
import { api } from "../api";
import JsonView from "../components/JsonView.vue";
import MarkdownView from "../components/MarkdownView.vue";
import { locale, t } from "../i18n";
import { errText, useAppStore } from "../stores/app";
import { copyText } from "../utils";
import type { ExportFile } from "../types";

const store = useAppStore();
const format = ref("markdown");
// 文档语言：默认跟随界面语言，可独立切换后重新生成与导出（英文文件名自动追加 -en）
const lang = ref<"zh" | "en">(locale.value === "en" ? "en" : "zh");
const LANGS: { key: "zh" | "en"; label: Parameters<typeof t>[0] }[] = [
  { key: "zh", label: "docs.langZh" },
  { key: "en", label: "docs.langEn" },
];
const content = ref("");
const error = ref("");
const busy = ref(false);
const exporting = ref(false);
const exported = ref<ExportFile | null>(null);

// HTML 预览用 data URL 装入沙箱 iframe：避免 srcdoc 在部分 WebView 下不刷新的问题，同时隔离样式与脚本
const htmlSrc = computed(() =>
  format.value === "html" && content.value ? `data:text/html;charset=utf-8,${encodeURIComponent(content.value)}` : "",
);

const FORMATS: { key: string; label: Parameters<typeof t>[0] }[] = [
  { key: "markdown", label: "docs.fmtMarkdown" },
  { key: "openapi", label: "docs.fmtOpenapi" },
  { key: "html", label: "docs.fmtHtml" },
];

function setFormat(key: string) {
  format.value = key;
}

async function load() {
  exported.value = null;
  error.value = "";
  const pid = store.activeProjectId;
  if (!pid) {
    content.value = "";
    return;
  }
  busy.value = true;
  try {
    content.value = await api.generateDocs(pid, format.value, lang.value);
  } catch (e) {
    error.value = errText(e);
    content.value = "";
  } finally {
    busy.value = false;
  }
}

onMounted(load);
watch([() => store.activeProjectId, format, lang], () => {
  void load();
});

async function copy() {
  const ok = await copyText(content.value);
  store.notify(ok ? t("docs.copied") : t("common.copyFailed"), ok ? "ok" : "err");
}

async function exportFile() {
  if (!store.activeProjectId || exporting.value) return;
  exporting.value = true;
  try {
    exported.value = await api.exportDocsFile(store.activeProjectId, format.value, lang.value);
    store.notify(t("docs.exported", { path: exported.value.path }), "ok");
  } catch (e) {
    store.notify(errText(e), "err");
  } finally {
    exporting.value = false;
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

<template>
  <div class="view">
    <div class="view-head">
      <h3>{{ t("docs.title") }}</h3>
      <span class="muted small">{{ t("docs.subtitle") }}</span>
      <span class="spacer"></span>
      <div class="seg-tabs" role="tablist" :aria-label="t('docs.lang')">
        <button
          v-for="l in LANGS"
          :key="l.key"
          type="button"
          :class="{ on: lang === l.key }"
          @click="lang = l.key"
        >
          {{ t(l.label) }}
        </button>
      </div>
      <div class="seg-tabs" role="tablist" :aria-label="t('docs.format')">
        <button
          v-for="f in FORMATS"
          :key="f.key"
          type="button"
          :class="{ on: format === f.key }"
          @click="setFormat(f.key)"
        >
          {{ t(f.label) }}
        </button>
      </div>
      <button class="btn sm" :disabled="busy || !store.activeProjectId" @click="load">{{ t("docs.refresh") }}</button>
      <button class="btn sm" :disabled="!content" @click="copy">{{ t("docs.copy") }}</button>
      <button class="btn sm primary" :disabled="!store.activeProjectId || exporting" @click="exportFile">
        {{ exporting ? t("docs.exporting") : t("docs.export") }}
      </button>
    </div>

    <div v-if="!store.activeProjectId" class="empty panel docs-empty">{{ t("docs.needProject") }}</div>
    <template v-else>
      <div v-if="exported" class="docs-exported">
        <span class="ellipsis" :title="exported.path">{{ t("docs.exported", { path: exported.path }) }}</span>
        <button class="btn xs" @click="reveal(exported.path)">{{ t("docs.reveal") }}</button>
        <button class="btn xs" @click="openDir(exported.dir)">{{ t("docs.openDir") }}</button>
      </div>
      <div v-if="error" class="about-alert error" style="margin-top: 0">{{ error }}</div>
      <div v-else-if="busy && !content" class="empty panel docs-empty">{{ t("docs.loading") }}</div>
      <div v-else-if="!content" class="empty panel docs-empty">{{ t("docs.empty") }}</div>
      <section v-else class="panel docs-panel">
        <iframe v-if="format === 'html'" class="docs-frame" :src="htmlSrc" sandbox="" :title="t('docs.title')"></iframe>
        <div v-else-if="format === 'markdown'" class="docs-md"><MarkdownView :source="content" /></div>
        <JsonView v-else :text="content" class="docs-pre" />
      </section>
      <p class="hint">{{ t("docs.previewNote") }}</p>
    </template>
  </div>
</template>
