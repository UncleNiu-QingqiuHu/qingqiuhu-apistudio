<script setup lang="ts">
import { computed } from "vue";
import { t } from "../i18n";
import { useAppStore } from "../stores/app";
import type { HttpResponsePayload, RequestTabState } from "../types";
import { copyText, formatBytes, formatJsonText, statusClass } from "../utils";

const props = defineProps<{ tab: RequestTabState }>();
const store = useAppStore();

interface CookieRow {
  name: string;
  value: string;
  attrs: string;
}

const resp = computed<HttpResponsePayload | null>(() => props.tab.outcome?.response ?? null);
const tests = computed(() => props.tab.outcome?.tests ?? []);
const testStat = computed(() => store.countTests(tests.value));
const logs = computed(() => props.tab.outcome?.logs ?? []);
const prettyBody = computed(() => (resp.value ? formatJsonText(resp.value.body, resp.value.content_kind) : ""));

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

async function copyTextValue(text: string) {
  const ok = await copyText(text);
  store.notify(ok ? t("common.copiedClipboard") : t("common.copyFailed"), ok ? "ok" : "err");
}
</script>

<template>
  <div class="resp">
    <div v-if="tab.sendError" class="err-box">
      <strong>{{ t("resp.failed") }}</strong>{{ tab.sendError }}
    </div>

    <div v-else-if="!resp || !tab.outcome" class="empty resp-empty">
      <p>{{ t("resp.empty1") }}</p>
      <p class="small">{{ t("resp.empty2") }}</p>
    </div>

    <template v-else>
      <div class="resp-head">
        <span class="pill" :class="statusClass(resp.status)">{{ resp.status }} {{ resp.status_text }}</span>
        <span class="pill">{{ t("resp.duration", { ms: resp.duration_ms }) }}</span>
        <span class="pill">{{ t("resp.size", { size: formatBytes(resp.size_bytes) }) }}</span>
        <span v-if="resp.truncated" class="pill warn" :title="t('resp.truncatedTitle')">{{ t("resp.truncated") }}</span>
        <span v-if="tests.length" class="pill" :class="testStat.failed ? 'err' : 'ok'">
          {{ t("resp.testStat", { passed: testStat.passed, failed: testStat.failed }) }}
        </span>
        <span v-if="tab.outcome.script_error" class="pill warn" :title="tab.outcome.script_error">{{ t("resp.scriptError") }}</span>
        <span class="spacer"></span>
        <span class="muted small">{{ t("resp.actualRequest", { method: tab.outcome.request.method, url: tab.outcome.request.url }) }}</span>
      </div>

      <div class="tabs resp-tabs">
        <button type="button" class="tab" :class="{ active: tab.respTab === 'body' }" @click="tab.respTab = 'body'">{{ t("resp.tab.body") }}</button>
        <button type="button" class="tab" :class="{ active: tab.respTab === 'headers' }" @click="tab.respTab = 'headers'">
          {{ t("resp.tab.headers") }} <em>{{ resp.headers.length }}</em>
        </button>
        <button type="button" class="tab" :class="{ active: tab.respTab === 'cookies' }" @click="tab.respTab = 'cookies'">
          {{ t("resp.tab.cookies") }} <em>{{ setCookies.length }}</em>
        </button>
        <button type="button" class="tab" :class="{ active: tab.respTab === 'request' }" @click="tab.respTab = 'request'">{{ t("resp.tab.request") }}</button>
        <button type="button" class="tab" :class="{ active: tab.respTab === 'tests' }" @click="tab.respTab = 'tests'">
          {{ t("resp.tab.tests") }} <em>{{ tests.length }}</em>
        </button>
        <button type="button" class="tab" :class="{ active: tab.respTab === 'console' }" @click="tab.respTab = 'console'">
          {{ t("resp.tab.console") }} <em>{{ logs.length }}</em>
        </button>
      </div>

      <div class="resp-body">
        <!-- 响应体 -->
        <div v-if="tab.respTab === 'body'" class="pane">
          <div class="row toolbar">
            <div class="seg">
              <button :class="{ on: tab.respView === 'pretty' }" @click="tab.respView = 'pretty'">{{ t("resp.pretty") }}</button>
              <button :class="{ on: tab.respView === 'raw' }" @click="tab.respView = 'raw'">{{ t("resp.raw") }}</button>
              <button v-if="resp.content_kind === 'html'" :class="{ on: tab.respView === 'preview' }" @click="tab.respView = 'preview'">{{ t("resp.preview") }}</button>
            </div>
            <span class="pill info">{{ resp.content_kind.toUpperCase() }}</span>
            <span class="spacer"></span>
            <button class="btn sm" @click="copyBody">{{ t("common.copy") }}</button>
          </div>
          <div class="scroll">
            <iframe
              v-if="tab.respView === 'preview' && resp.content_kind === 'html'"
              class="preview-frame"
              sandbox=""
              :srcdoc="resp.body"
            ></iframe>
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
              <pre class="code-view">{{ tab.outcome.request.body_preview }}</pre>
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
                <div class="test-msg small" :class="tr.passed ? 'muted' : ''">{{ tr.message }}</div>
                <div v-if="!tr.passed && (tr.expected || tr.actual)" class="small muted">
                  <span v-if="tr.expected !== undefined">{{ t("resp.expected") }}<code>{{ tr.expected }}</code>　</span>
                  <span v-if="tr.actual !== undefined">{{ t("resp.actual") }}<code>{{ tr.actual }}</code></span>
                </div>
              </div>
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
      </div>

      <div class="resp-foot">
        <button class="btn xs" @click="copyTextValue(resp.body)">{{ t("resp.copyRaw") }}</button>
        <button class="btn xs" @click="copyTextValue(tab.outcome.request.url)">{{ t("resp.copyUrl") }}</button>
      </div>
    </template>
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
.resp-empty {
  flex: 1;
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
.resp-head {
  display: flex;
  align-items: center;
  gap: 8px;
  padding: 10px 16px;
  border-bottom: 1px solid var(--border);
  flex-wrap: wrap;
}
.resp-tabs {
  padding: 0 10px 0 12px;
}
.resp-tabs em {
  font-style: normal;
  color: var(--muted);
  font-size: 12px;
  margin-left: 2px;
}
.resp-body {
  flex: 1;
  min-height: 0;
  display: flex;
  flex-direction: column;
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
.code-view {
  white-space: pre-wrap;
  word-break: break-word;
  font-size: 13px;
  line-height: 1.6;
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
.test-name {
  font-weight: 600;
  font-size: 14px;
}
.test-msg {
  margin-top: 2px;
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
  gap: 8px;
  padding: 8px 16px;
  border-top: 1px solid var(--border);
  flex: none;
}
</style>
