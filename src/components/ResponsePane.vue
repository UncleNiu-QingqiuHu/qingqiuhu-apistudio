<script setup lang="ts">
import { computed, ref, toRaw } from "vue";
import { isTauri } from "@tauri-apps/api/core";
import { api } from "../api";
import { t } from "../i18n";
import { errText, useAppStore } from "../stores/app";
import type { HttpResponsePayload, RequestTabState } from "../types";
import { copyText, formatBytes, formatJsonText, isJsonText, statusClass, tokenizeJsonLine, type JsonToken } from "../utils";

const props = defineProps<{ tab: RequestTabState }>();
const store = useAppStore();
const downloading = ref(false);

interface CookieRow {
  name: string;
  value: string;
  attrs: string;
}

interface PrettyCache {
  prettyBody: string;
  prettyLines: string[];
  isJson: boolean;
  prettyTokens: JsonToken[][];
}

// 美化与分词结果按响应对象缓存：切换标签或页面后回到同一响应时不再重复格式化与切分（大响应下开销明显）
const prettyCache = new WeakMap<HttpResponsePayload, PrettyCache>();

const resp = computed<HttpResponsePayload | null>(() => props.tab.outcome?.response ?? null);
const tests = computed(() => props.tab.outcome?.tests ?? []);
const testStat = computed(() => store.countTests(tests.value));
const logs = computed(() => props.tab.outcome?.logs ?? []);
const prettyInfo = computed<PrettyCache | null>(() => {
  const r = resp.value;
  // 仅「美化」视图需要格式化与着色，「原始」视图直接输出原文，避免无谓开销
  if (!r || props.tab.respView !== "pretty") return null;
  const raw = toRaw(r);
  let hit = prettyCache.get(raw);
  if (!hit) {
    const prettyBody = formatJsonText(raw.body, raw.content_kind);
    const prettyLines = prettyBody.split("\n");
    const isJson = isJsonText(raw.body, raw.content_kind);
    // 行号美化只对中等长度响应启用，超大响应回退到单个 pre 节点避免生成大量 DOM
    const withTokens = isJson && prettyLines.length <= 3000;
    hit = { prettyBody, prettyLines, isJson, prettyTokens: withTokens ? prettyLines.map(tokenizeJsonLine) : [] };
    prettyCache.set(raw, hit);
  }
  return hit;
});
const prettyBody = computed(() => prettyInfo.value?.prettyBody ?? "");
const prettyLines = computed(() => prettyInfo.value?.prettyLines ?? []);
const showLineNumbers = computed(() => prettyInfo.value !== null && prettyLines.value.length > 0 && prettyLines.value.length <= 3000);
const isJsonResp = computed(() => prettyInfo.value?.isJson ?? false);
const prettyTokens = computed(() => prettyInfo.value?.prettyTokens ?? []);
// 原始视图同样对 JSON 响应着色：不重排格式，只按行分词，保持与后端返回逐字符一致
const rawJsonLines = computed(() => {
  const r = resp.value;
  if (!r || props.tab.respView !== "raw") return [] as ReturnType<typeof tokenizeJsonLine>[];
  if (!isJsonText(r.body, r.content_kind)) return [];
  const lines = r.body.split("\n");
  return lines.length <= 3000 ? lines.map(tokenizeJsonLine) : [];
});
const reqPreview = computed(() => props.tab.outcome?.request.body_preview ?? "");
const reqPreviewIsJson = computed(() => isJsonText(reqPreview.value));
const reqPreviewLines = computed(() => reqPreview.value.split("\n"));
const reqPreviewTokens = computed(() => (reqPreviewIsJson.value ? reqPreviewLines.value.map(tokenizeJsonLine) : []));

const setCookies = computed<CookieRow[]>(() => {
  const list: CookieRow[] = [];
  const all = resp.value?.headers ?? [];
  for (const h of all) {
    if (h.key.toLowerCase() === "set-cookie") {
      const parts = h.value.split(";");
      const first = parts[0] ?? "";
      const idx = first.indexOf("=");
      if (idx > 0) {
        list.push({
          name: first.slice(0, idx).trim(),
          value: first.slice(idx + 1).trim(),
          attrs: parts.slice(1).join(";").trim(),
        });
      }
    }
  }
  return list;
});

async function copyBody() {
  const text = props.tab.respView === "pretty" ? prettyBody.value : (resp.value?.body ?? "");
  const ok = await copyText(text);
  store.notify(ok ? t("common.copiedClipboard") : t("common.copyFailed"), ok ? "ok" : "err");
}

function headerValue(name: string): string {
  const hit = resp.value?.headers.find((h) => h.key.toLowerCase() === name);
  return hit?.value ?? "";
}

/** 浏览器 / mock 环境下生成下载文件名：Content-Disposition → URL 末段 → response.bin。 */
function guessFileName(): string {
  const cd = headerValue("content-disposition");
  const star = /filename\*\s*=\s*[^']*''([^;]+)/i.exec(cd);
  if (star?.[1]) {
    const raw = star[1].trim().replace(/^["']|["']$/g, "");
    try {
      return decodeURIComponent(raw);
    } catch {
      return raw;
    }
  }
  const plain = /filename\s*=\s*"?([^";]+)"?/i.exec(cd);
  if (plain?.[1]) return plain[1].trim();
  try {
    const u = new URL(props.tab.outcome?.request.url ?? "");
    const last = u.pathname.split("/").filter(Boolean).pop();
    if (last) return decodeURIComponent(last);
  } catch {
    /* 非法 URL 回退默认文件名 */
  }
  return "response.bin";
}

async function downloadResponse() {
  const r = resp.value;
  if (!r || downloading.value) return;
  downloading.value = true;
  try {
    if (!isTauri()) {
      // 非桌面环境（浏览器预览 / mock）用当前响应体直接触发浏览器下载
      const blob = new Blob([r.body], { type: headerValue("content-type") || "application/octet-stream" });
      const url = URL.createObjectURL(blob);
      const a = document.createElement("a");
      a.href = url;
      a.download = guessFileName();
      document.body.appendChild(a);
      a.click();
      a.remove();
      window.setTimeout(() => URL.revokeObjectURL(url), 1000);
      store.notify(t("resp.downloadedMock", { name: a.download }), "ok");
      return;
    }
    // 桌面端由 Rust 按当前请求重新执行并流式落盘，二进制文件不经过文本解码、不限大小
    const saved = await api.downloadResponse({
      api_id: props.tab.api_id,
      project_id: props.tab.project_id || store.activeProjectId,
      spec: props.tab.spec,
      env_id: store.activeEnvId,
    });
    store.notify(t("resp.downloaded", { path: saved.path }), "ok");
  } catch (e) {
    store.notify(t("resp.downloadFailed", { err: errText(e) }), "err");
  } finally {
    downloading.value = false;
  }
}

async function copyTextValue(text: string) {
  const ok = await copyText(text);
  store.notify(ok ? t("common.copiedClipboard") : t("common.copyFailed"), ok ? "ok" : "err");
}
</script>

<template>
  <div class="resp">
    <!-- 响应页签 + 右侧状态码 / 耗时 / 大小 -->
    <div class="resp-top">
      <div class="tabs resp-tabs" role="tablist">
        <button type="button" class="tab" :class="{ active: tab.respTab === 'body' }" @click="tab.respTab = 'body'">{{ t("resp.tab.body") }}</button>
        <button type="button" class="tab" :class="{ active: tab.respTab === 'headers' }" @click="tab.respTab = 'headers'">
          {{ t("resp.tab.headers") }} <em v-if="resp">{{ resp.headers.length }}</em>
        </button>
        <button type="button" class="tab" :class="{ active: tab.respTab === 'cookies' }" @click="tab.respTab = 'cookies'">
          {{ t("resp.tab.cookies") }} <em v-if="resp">{{ setCookies.length }}</em>
        </button>
        <button type="button" class="tab" :class="{ active: tab.respTab === 'request' }" @click="tab.respTab = 'request'">{{ t("resp.tab.request") }}</button>
        <button type="button" class="tab" :class="{ active: tab.respTab === 'tests' }" @click="tab.respTab = 'tests'">
          {{ t("resp.tab.tests") }} <em v-if="tests.length">{{ tests.length }}</em>
        </button>
        <button type="button" class="tab" :class="{ active: tab.respTab === 'console' }" @click="tab.respTab = 'console'">
          {{ t("resp.tab.console") }} <em v-if="logs.length">{{ logs.length }}</em>
        </button>
      </div>
      <span class="spacer"></span>
      <div v-if="resp" class="resp-meta">
        <button
          type="button"
          class="resp-dl"
          :disabled="downloading"
          :title="downloading ? t('resp.downloading') : t('resp.downloadTitle')"
          :aria-label="t('resp.downloadTitle')"
          @click="downloadResponse"
        >
          <svg viewBox="0 0 24 24" width="15" height="15" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
            <path d="M12 4v11" />
            <path d="m7.5 10.5 4.5 4.5 4.5-4.5" />
            <path d="M5 19h14" />
          </svg>
        </button>
        <span class="pill" :class="statusClass(resp.status)">{{ resp.status }} {{ resp.status_text }}</span>
        <span v-if="resp.http_version" class="resp-meta-txt" :title="t('resp.httpVersionTitle')">{{ resp.http_version }}</span>
        <span class="resp-meta-txt" :title="t('resp.duration', { ms: resp.duration_ms })">{{ resp.duration_ms }} ms</span>
        <span class="resp-meta-dot" aria-hidden="true">·</span>
        <span class="resp-meta-txt" :title="t('resp.size', { size: formatBytes(resp.size_bytes) })">{{ formatBytes(resp.size_bytes) }}</span>
        <span v-if="tests.length" class="pill" :class="testStat.failed ? 'err' : 'ok'">
          {{ t("resp.testStat", { passed: testStat.passed, failed: testStat.failed }) }}
        </span>
        <span v-if="resp.truncated" class="pill warn" :title="t('resp.truncatedTitle')">{{ t("resp.truncated") }}</span>
        <span v-if="tab.outcome?.script_error" class="pill warn" :title="tab.outcome.script_error">{{ t("resp.scriptError") }}</span>
      </div>
    </div>

    <div class="resp-body">
      <div v-if="tab.sendError" class="err-box">
        <strong>{{ t("resp.failed") }}</strong>{{ tab.sendError }}
      </div>

      <div v-else-if="!resp || !tab.outcome" class="empty resp-empty">
        <p>{{ t("resp.empty1") }}</p>
        <p class="small">{{ t("resp.empty2") }}</p>
      </div>

      <template v-else>
        <!-- 响应体 -->
        <div v-if="tab.respTab === 'body'" class="pane">
          <div class="row toolbar">
            <div class="seg">
              <button type="button" :class="{ on: tab.respView === 'pretty' }" @click="tab.respView = 'pretty'">{{ t("resp.pretty") }}</button>
              <button type="button" :class="{ on: tab.respView === 'raw' }" @click="tab.respView = 'raw'">{{ t("resp.raw") }}</button>
              <button
                v-if="resp.content_kind === 'html'"
                type="button"
                :class="{ on: tab.respView === 'preview' }"
                @click="tab.respView = 'preview'"
              >
                {{ t("resp.preview") }}
              </button>
            </div>
            <span class="pill info">{{ resp.content_kind.toUpperCase() }}</span>
            <span class="spacer"></span>
            <button type="button" class="btn sm" @click="copyBody">{{ t("common.copy") }}</button>
          </div>
          <div class="scroll" :class="{ 'code-scroll': showLineNumbers || tab.respView === 'raw' }">
            <iframe
              v-if="tab.respView === 'preview' && resp.content_kind === 'html'"
              class="preview-frame"
              sandbox=""
              :srcdoc="resp.body"
            ></iframe>
            <div v-else-if="showLineNumbers" class="code-lines">
              <div v-for="(line, i) in prettyLines" :key="i" class="code-line">
                <span class="ln" aria-hidden="true">{{ i + 1 }}</span>
                <span class="lc"><template v-if="isJsonResp"><span v-for="(tk, j) in prettyTokens[i]" :key="j" :class="tk.type ? 'tk-' + tk.type : undefined">{{ tk.text }}</span></template><template v-else>{{ line }}</template></span>
              </div>
            </div>
            <pre v-else-if="tab.respView === 'raw' && rawJsonLines.length" class="code-view code-json"><template v-for="(tokens, i) in rawJsonLines" :key="i"><span v-for="(tk, j) in tokens" :key="j" :class="tk.type ? 'tk-' + tk.type : undefined">{{ tk.text }}</span>{{ i < rawJsonLines.length - 1 ? "\n" : "" }}</template></pre>
            <pre v-else class="code-view">{{ tab.respView === "pretty" ? prettyBody : resp.body }}</pre>
          </div>
        </div>

        <!-- 响应头 -->
        <div v-else-if="tab.respTab === 'headers'" class="pane">
          <div class="scroll">
            <table v-if="resp.headers.length" class="tbl">
              <thead>
                <tr><th style="width: 260px">{{ t("resp.colHeader") }}</th><th>{{ t("resp.colValue") }}</th></tr>
              </thead>
              <tbody>
                <tr v-for="(h, i) in resp.headers" :key="i">
                  <td class="mono">{{ h.key }}</td>
                  <td class="mono" style="word-break: break-all">{{ h.value }}</td>
                </tr>
              </tbody>
            </table>
            <div v-else class="empty">{{ t("resp.noHeaders") }}</div>
          </div>
        </div>

        <!-- Cookie -->
        <div v-else-if="tab.respTab === 'cookies'" class="pane">
          <div class="scroll">
            <table v-if="setCookies.length" class="tbl">
              <thead>
                <tr><th style="width: 200px">{{ t("resp.colName") }}</th><th>{{ t("resp.colValue") }}</th><th>{{ t("resp.colAttributes") }}</th></tr>
              </thead>
              <tbody>
                <tr v-for="(c, i) in setCookies" :key="i">
                  <td class="mono">{{ c.name }}</td>
                  <td class="mono" style="word-break: break-all">{{ c.value }}</td>
                  <td class="mono muted">{{ c.attrs }}</td>
                </tr>
              </tbody>
            </table>
            <div v-else class="empty">{{ t("resp.noCookies") }}</div>
          </div>
        </div>

        <!-- 实际请求 -->
        <div v-else-if="tab.respTab === 'request'" class="pane">
          <div class="scroll">
            <div class="req-line mono">
              <span class="method" :class="`m-${tab.outcome.request.method}`">{{ tab.outcome.request.method }}</span>
              {{ tab.outcome.request.url }}
            </div>
            <table class="tbl" style="margin-top: 8px">
              <thead>
                <tr><th style="width: 260px">{{ t("resp.colHeader") }}</th><th>{{ t("resp.colValue") }}</th></tr>
              </thead>
              <tbody>
                <tr v-for="(h, i) in tab.outcome.request.headers" :key="i">
                  <td class="mono">{{ h.key }}</td>
                  <td class="mono" style="word-break: break-all">{{ h.value }}</td>
                </tr>
              </tbody>
            </table>
            <template v-if="tab.outcome.request.body_preview">
              <h4 style="margin: 12px 0 6px">{{ t("resp.reqBody") }}</h4>
              <pre v-if="reqPreviewIsJson" class="code-view code-json"><template v-for="(tokens, i) in reqPreviewTokens" :key="i"><span v-for="(tk, j) in tokens" :key="j" :class="tk.type ? 'tk-' + tk.type : undefined">{{ tk.text }}</span>{{ i < reqPreviewTokens.length - 1 ? "\n" : "" }}</template></pre>
              <pre v-else class="code-view">{{ tab.outcome.request.body_preview }}</pre>
            </template>
          </div>
        </div>

        <!-- 测试结果 -->
        <div v-else-if="tab.respTab === 'tests'" class="pane">
          <div class="scroll">
            <div v-if="tab.outcome.script_error" class="err-box" style="margin: 8px">
              <strong>{{ t("resp.scriptErrorPrefix") }}</strong>{{ tab.outcome.script_error }}
            </div>
            <div v-if="!tests.length" class="empty">{{ t("resp.noTests") }}</div>
            <div v-for="(tr, i) in tests" :key="i" class="test-item" :class="tr.passed ? 'pass' : 'fail'">
              <span class="test-icon">{{ tr.passed ? "✓" : "✗" }}</span>
              <div class="test-main">
                <div class="test-name">{{ tr.name }}</div>
                <div v-if="!tr.passed && (tr.expected || tr.actual)" class="small muted">
                  <span v-if="tr.expected !== undefined">{{ t("resp.expected") }}<code>{{ tr.expected }}</code>　</span>
                  <span v-if="tr.actual !== undefined">{{ t("resp.actual") }}<code>{{ tr.actual }}</code></span>
                </div>
              </div>
              <span class="test-msg small" :class="tr.passed ? 'muted' : ''">{{ tr.message }}</span>
            </div>
          </div>
        </div>

        <!-- 控制台 -->
        <div v-else class="pane">
          <div class="scroll console">
            <div v-if="tab.outcome.script_error" class="log-line error">{{ t("resp.scriptErrorPrefix") }}{{ tab.outcome.script_error }}</div>
            <div v-for="(line, i) in logs" :key="i" class="log-line">{{ line }}</div>
            <div v-if="!logs.length && !tab.outcome.script_error" class="empty">{{ t("resp.noLogs") }}</div>
          </div>
        </div>
      </template>
    </div>

    <div v-if="resp && tab.outcome" class="resp-foot">
      <span class="muted small ellipsis resp-actual" :title="tab.outcome.request.url">
        {{ t("resp.actualRequest", { method: tab.outcome.request.method, url: tab.outcome.request.url }) }}
      </span>
      <span class="spacer"></span>
      <button type="button" class="btn xs" @click="copyTextValue(resp.body)">{{ t("resp.copyRaw") }}</button>
      <button type="button" class="btn xs" @click="copyTextValue(tab.outcome.request.url)">{{ t("resp.copyUrl") }}</button>
    </div>
  </div>
</template>

<style scoped>
.resp {
  display: flex;
  flex-direction: column;
  min-height: 0;
  height: 100%;
  background: var(--panel);
}
.resp-top {
  flex: none;
  display: flex;
  align-items: center;
  gap: 10px;
  min-height: 42px;
  padding: 0 12px 0 8px;
  border-bottom: 1px solid var(--border);
  overflow: hidden;
}
.resp-tabs {
  flex: 0 1 auto;
  min-width: 0;
  border-bottom: none;
  padding: 0;
}
.resp-tabs em {
  font-style: normal;
  color: var(--muted);
  font-size: 12px;
  margin-left: 2px;
}
.resp-meta {
  flex: none;
  display: flex;
  align-items: center;
  gap: 8px;
  white-space: nowrap;
}
.resp-dl {
  flex: none;
  width: 26px;
  height: 26px;
  display: inline-flex;
  align-items: center;
  justify-content: center;
  padding: 0;
  border: 1px solid transparent;
  border-radius: 6px;
  background: transparent;
  color: var(--ok);
  cursor: pointer;
  transition: background 0.12s, border-color 0.12s, color 0.12s;
}
.resp-dl:hover:not(:disabled) {
  background: var(--ok-soft);
  border-color: var(--ok);
}
.resp-dl:disabled {
  opacity: 0.55;
  cursor: progress;
}
.resp-dl svg {
  display: block;
}
.resp-meta-txt {
  font-family: var(--mono);
  font-size: 12.5px;
  color: var(--muted);
}
.resp-meta-dot {
  color: var(--muted);
}
.resp-body {
  flex: 1;
  min-height: 0;
  display: flex;
  flex-direction: column;
}
.resp-empty {
  flex: 1;
  padding: 24px 16px;
  gap: 6px;
}
.resp-empty p {
  margin: 0;
}
.err-box {
  margin: 12px 16px;
  padding: 12px 14px;
  border: 1px solid var(--danger-border);
  background: var(--danger-soft);
  color: var(--danger-text);
  border-radius: var(--radius);
  font-size: 13.5px;
  line-height: 1.6;
  word-break: break-word;
}
.pane {
  flex: 1;
  min-height: 0;
  display: flex;
  flex-direction: column;
}
.toolbar {
  padding: 8px 16px;
  border-bottom: 1px solid var(--table-row-border);
  flex: none;
}
.seg {
  display: inline-flex;
  border: 1px solid var(--border-strong);
  border-radius: var(--radius);
  overflow: hidden;
}
.seg button {
  border: none;
  background: var(--seg-bg);
  padding: 5px 12px;
  cursor: pointer;
  font-size: 13px;
  font-family: inherit;
  color: var(--text);
}
.seg button + button {
  border-left: 1px solid var(--border-strong);
}
.seg button.on {
  background: var(--primary-soft);
  color: var(--primary);
  font-weight: 600;
}
.scroll {
  flex: 1;
  min-height: 0;
  overflow: auto;
  padding: 10px 16px;
}
.code-scroll {
  padding: 8px 0 12px;
}
.code-lines {
  min-width: max-content;
  font-family: var(--mono);
  font-size: 13px;
  line-height: 1.65;
}
.code-line {
  display: flex;
  padding-right: 16px;
  min-height: 1.65em;
}
.ln {
  flex: none;
  width: 52px;
  padding-right: 14px;
  text-align: right;
  color: var(--muted);
  opacity: 0.75;
  user-select: none;
}
.lc {
  flex: 1;
  white-space: pre;
  color: var(--text);
}
.code-view {
  white-space: pre-wrap;
  word-break: break-word;
  font-size: 13px;
  line-height: 1.6;
  margin: 0;
}
.code-json {
  white-space: pre;
  word-break: normal;
  overflow-x: auto;
}
.preview-frame {
  width: 100%;
  height: 100%;
  min-height: 300px;
  border: 1px solid var(--border);
  border-radius: var(--radius);
  background: #fff;
}
.req-line {
  padding: 10px 12px;
  background: var(--panel-2);
  border-radius: var(--radius);
  word-break: break-all;
  font-size: 13px;
}
.test-item {
  display: flex;
  align-items: center;
  gap: 10px;
  padding: 10px 12px;
  border: 1px solid var(--border);
  border-radius: var(--radius);
  margin-bottom: 8px;
  background: var(--panel);
}
.test-item.pass {
  border-left: 3px solid var(--ok);
}
.test-item.fail {
  border-left: 3px solid var(--danger);
  background: var(--fail-bg);
}
.test-icon {
  font-weight: 700;
  font-size: 15px;
  line-height: 1.4;
  width: 18px;
  flex: none;
}
.test-item.pass .test-icon {
  color: var(--ok);
}
.test-item.fail .test-icon {
  color: var(--danger);
}
.test-main {
  flex: 1;
  min-width: 0;
}
.test-name {
  font-weight: 600;
  font-size: 14px;
}
.test-msg {
  flex: 0 1 auto;
  max-width: 58%;
  text-align: right;
  line-height: 1.5;
  word-break: break-word;
}
.test-item.fail .test-msg {
  color: var(--danger-text-2);
}
.console {
  font-family: var(--mono);
  font-size: 13px;
  line-height: 1.6;
  background: var(--code-bg);
}
.log-line {
  padding: 3px 0;
  white-space: pre-wrap;
  word-break: break-word;
}
.log-line.error {
  color: var(--danger);
}
.resp-foot {
  display: flex;
  align-items: center;
  gap: 8px;
  padding: 6px 16px;
  border-top: 1px solid var(--border);
  flex: none;
  min-width: 0;
}
.resp-actual {
  min-width: 0;
  flex: 0 1 auto;
}
</style>
