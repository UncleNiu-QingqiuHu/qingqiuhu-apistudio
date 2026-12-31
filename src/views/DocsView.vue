<script setup lang="ts">
import { computed, onMounted, ref, watch } from "vue";
import type { Marked } from "marked";
import { isTauri } from "@tauri-apps/api/core";
import { revealItemInDir } from "@tauri-apps/plugin-opener";
import { api } from "../api";
import { t } from "../i18n";
import { errText, useAppStore } from "../stores/app";
import { copyText } from "../utils";
import type { ExportFile } from "../types";

const store = useAppStore();
const format = ref("markdown");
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

function escapeHtml(value: string): string {
  return value.replace(/&/g, "&amp;").replace(/</g, "&lt;").replace(/>/g, "&gt;").replace(/"/g, "&quot;");
}

// 按需加载 marked，避免 Markdown 渲染库进入主包；渲染时转义内联 HTML 并限制链接协议，
// 防止接口名 / 描述里夹带的标签被当作 HTML 执行
const renderedMd = ref("");
let mdInstance: Marked | null = null;
let mdPromise: Promise<Marked> | null = null;

function loadMarked(): Promise<Marked> {
  if (mdInstance) return Promise.resolve(mdInstance);
  if (!mdPromise) {
    mdPromise = import("marked").then(({ Marked, Renderer }) => {
      const inst = new Marked({ gfm: true, breaks: false });
      const renderer = new Renderer();
      renderer.html = ({ text }) => escapeHtml(text);
      renderer.link = function ({ href, title, tokens }) {
        const raw = href ?? "";
        const safe = /^(https?:\/\/|mailto:|#|\/)/i.test(raw) ? raw : "#";
        const titleAttr = title ? ` title="${escapeHtml(title)}"` : "";
        return `<a href="${escapeHtml(safe)}"${titleAttr} target="_blank" rel="noopener noreferrer">${this.parser.parseInline(tokens)}</a>`;
      };
      inst.setOptions({ renderer });
      mdInstance = inst;
      return inst;
    });
  }
  return mdPromise;
}

async function renderMarkdown(src: string) {
  if (!src) {
    renderedMd.value = "";
    return;
  }
  try {
    const inst = await loadMarked();
    if (content.value === src) renderedMd.value = inst.parse(src) as string;
  } catch {
    renderedMd.value = "";
  }
}

function setFormat(key: string) {
  format.value = key;
}

async function load() {
  exported.value = null;
  error.value = "";
  renderedMd.value = "";
  const pid = store.activeProjectId;
  if (!pid) {
    content.value = "";
    return;
  }
  busy.value = true;
  try {
    content.value = await api.generateDocs(pid, format.value);
    if (format.value === "markdown") void renderMarkdown(content.value);
  } catch (e) {
    error.value = errText(e);
    content.value = "";
  } finally {
    busy.value = false;
  }
}

onMounted(load);
watch([() => store.activeProjectId, format], () => {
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
    exported.value = await api.exportDocsFile(store.activeProjectId, format.value);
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
        <div v-else-if="format === 'markdown'" class="docs-md" v-html="renderedMd"></div>
        <pre v-else class="docs-pre">{{ content }}</pre>
      </section>
      <p class="hint">{{ t("docs.previewNote") }}</p>
    </template>
  </div>
</template>
