<script setup lang="ts">
// 置顶的「快速了解 青丘湖 ApiStudio」文档视图：左侧目录由 Markdown 的二级标题生成，右侧渲染正文。
import { computed, ref } from "vue";
import { isTauri } from "@tauri-apps/api/core";
import { openUrl } from "@tauri-apps/plugin-opener";
import { locale, t } from "../i18n";
import { useAppStore } from "../stores/app";
import { copyText } from "../utils";
import { renderMarkdown } from "../utils/markdown";
import zhDoc from "../quickstart/quickstart.zh.md?raw";
import enDoc from "../quickstart/quickstart.en.md?raw";

const WIKI_URL = "https://github.com/UncleNiu-QingqiuHu/qingqiuhu-apistudio/wiki";
const store = useAppStore();
const docRef = ref<HTMLElement | null>(null);

async function openWiki() {
  if (!isTauri()) {
    if (await copyText(WIKI_URL)) store.notify(t("quick.wikiCopied"), "ok");
    return;
  }
  try {
    await openUrl(WIKI_URL);
  } catch {
    if (await copyText(WIKI_URL)) store.notify(t("quick.wikiCopied"), "ok");
  }
}

const rendered = computed(() => renderMarkdown(locale.value === "en" ? enDoc : zhDoc));
const toc = computed(() => rendered.value.headings.filter((h) => h.level === 2));

function jump(id: string) {
  const root = docRef.value;
  if (!root) return;
  const el = root.querySelector<HTMLElement>(`#${CSS.escape(id)}`);
  el?.scrollIntoView({ behavior: "smooth", block: "start" });
}
</script>

<template>
  <div class="view qs-view">
    <div class="view-head">
      <h3>{{ t("quick.entry") }}</h3>
      <span class="muted small">{{ t("quick.subtitle") }}</span>
      <span class="spacer"></span>
      <button type="button" class="wiki-link" :title="WIKI_URL" @click="openWiki">
        <span class="wiki-badge">{{ t("quick.wiki") }}</span>
        <span class="wiki-url">{{ WIKI_URL }}</span>
      </button>
    </div>
    <div class="qs-body">
      <nav class="pane qs-toc" :aria-label="t('quick.toc')">
        <div class="qs-toc-title">{{ t("quick.toc") }}</div>
        <div class="qs-toc-list">
          <button v-for="h in toc" :key="h.id" type="button" class="qs-toc-item" @click="jump(h.id)">
            <span class="qs-dot" aria-hidden="true"></span>
            <span class="qs-toc-text">{{ h.text }}</span>
          </button>
        </div>
      </nav>
      <section class="pane qs-scroll">
        <article ref="docRef" class="qs-doc" v-html="rendered.html"></article>
      </section>
    </div>
  </div>
</template>

<style scoped>
.qs-body {
  flex: 1;
  min-height: 0;
  display: flex;
  gap: 14px;
}
.wiki-link {
  display: inline-flex;
  align-items: center;
  gap: 8px;
  max-width: 100%;
  padding: 4px 10px;
  border: 1px solid var(--border);
  border-radius: 999px;
  background: var(--btn-bg);
  color: var(--text-2);
  font-family: inherit;
  font-size: 12px;
  cursor: pointer;
}
.wiki-link:hover {
  color: var(--primary);
  border-color: var(--primary);
}
.wiki-badge {
  flex: none;
  font-weight: 650;
  color: var(--primary);
}
.wiki-url {
  min-width: 0;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
  font-family: var(--mono);
  font-size: 11.5px;
  color: var(--muted);
}
.qs-toc {
  width: 250px;
  flex: none;
  padding: 14px 10px;
  overflow-y: auto;
}
.qs-toc-title {
  padding: 0 8px 8px;
  font-size: 12.5px;
  font-weight: 650;
  color: var(--muted);
  letter-spacing: 0.04em;
}
.qs-toc-list {
  display: flex;
  flex-direction: column;
  gap: 2px;
}
.qs-toc-item {
  display: flex;
  align-items: flex-start;
  gap: 8px;
  padding: 7px 8px;
  border: none;
  border-radius: 6px;
  background: transparent;
  color: var(--text-2);
  font-size: 13.5px;
  line-height: 1.5;
  text-align: left;
  cursor: pointer;
}
.qs-toc-item:hover {
  background: var(--row-hover);
  color: var(--text);
}
.qs-dot {
  flex: none;
  width: 5px;
  height: 5px;
  margin-top: 8px;
  border-radius: 50%;
  background: var(--primary);
  opacity: 0.7;
}
.qs-toc-text {
  min-width: 0;
}
.qs-scroll {
  flex: 1;
  min-width: 0;
  overflow-y: auto;
  padding: 22px 34px 40px;
}
.qs-doc {
  max-width: 880px;
}
.qs-doc :deep(h1) {
  margin: 0 0 14px;
  font-size: 24px;
  font-weight: 700;
  letter-spacing: 0.01em;
}
.qs-doc :deep(h2) {
  margin: 30px 0 10px;
  padding-bottom: 8px;
  border-bottom: 1px solid var(--border);
  font-size: 18px;
  font-weight: 650;
  scroll-margin-top: 12px;
}
.qs-doc :deep(h3) {
  margin: 22px 0 8px;
  font-size: 15.5px;
  font-weight: 650;
}
.qs-doc :deep(p) {
  margin: 0 0 12px;
  color: var(--text-2);
  font-size: 14px;
  line-height: 1.85;
}
.qs-doc :deep(ul),
.qs-doc :deep(ol) {
  margin: 0 0 14px;
  padding-left: 22px;
  display: flex;
  flex-direction: column;
  gap: 7px;
}
.qs-doc :deep(li) {
  color: var(--text-2);
  font-size: 14px;
  line-height: 1.8;
}
.qs-doc :deep(li::marker) {
  color: var(--primary);
}
.qs-doc :deep(strong) {
  color: var(--text);
  font-weight: 650;
}
.qs-doc :deep(code) {
  padding: 1px 5px;
  border-radius: 4px;
  background: var(--inline-code-bg);
  color: var(--inline-code-text);
  font-family: var(--mono);
  font-size: 12.5px;
}
.qs-doc :deep(pre) {
  margin: 0 0 14px;
  padding: 12px 14px;
  border: 1px solid var(--border);
  border-radius: 8px;
  background: var(--code-bg);
  overflow-x: auto;
}
.qs-doc :deep(pre code) {
  padding: 0;
  background: transparent;
  font-size: 12.5px;
  line-height: 1.7;
}
.qs-doc :deep(blockquote) {
  margin: 0 0 14px;
  padding: 10px 14px;
  border-left: 3px solid var(--primary);
  border-radius: 0 6px 6px 0;
  background: var(--primary-soft);
  color: var(--text-2);
  font-size: 13.5px;
  line-height: 1.8;
}
.qs-doc :deep(a) {
  color: var(--primary);
  text-decoration: none;
}
.qs-doc :deep(a:hover) {
  text-decoration: underline;
}
.qs-doc :deep(hr) {
  margin: 22px 0;
  border: none;
  border-top: 1px solid var(--border);
}
@media (max-width: 1180px) {
  .qs-toc {
    width: 210px;
  }
  .qs-scroll {
    padding: 18px 22px 32px;
  }
}
</style>
