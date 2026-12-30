<script setup lang="ts">
import { computed } from "vue";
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
  store.notify(ok ? "已复制到剪贴板" : "复制失败", ok ? "ok" : "err");
}

async function copyTextValue(text: string) {
  const ok = await copyText(text);
  store.notify(ok ? "已复制到剪贴板" : "复制失败", ok ? "ok" : "err");
}
</script>

<template>
  <div class="resp">
    <div v-if="tab.sendError" class="err-box">
      <strong>请求失败：</strong>{{ tab.sendError }}
    </div>

    <div v-else-if="!resp || !tab.outcome" class="empty resp-empty">
      <p>还没有响应</p>
      <p class="small">填写请求信息后点击「发送」（或按 Ctrl+Enter）查看结果</p>
    </div>

    <template v-else>
      <div class="resp-head">
        <span class="pill" :class="statusClass(resp.status)">{{ resp.status }} {{ resp.status_text }}</span>
        <span class="pill">耗时 {{ resp.duration_ms }} ms</span>
        <span class="pill">大小 {{ formatBytes(resp.size_bytes) }}</span>
        <span v-if="resp.truncated" class="pill warn" title="响应体超过 2MB 的部分只计数，不写入内存">已截断（保留前 2MB）</span>
        <span v-if="tests.length" class="pill" :class="testStat.failed ? 'err' : 'ok'">
          测试 {{ testStat.passed }} 通过 / {{ testStat.failed }} 失败
        </span>
        <span v-if="tab.outcome.script_error" class="pill warn" :title="tab.outcome.script_error">脚本异常</span>
        <span class="spacer"></span>
        <span class="muted small">实际请求：{{ tab.outcome.request.method }} {{ tab.outcome.request.url }}</span>
      </div>

      <div class="tabs resp-tabs">
        <span class="tab" :class="{ active: tab.respTab === 'body' }" @click="tab.respTab = 'body'">响应体</span>
        <span class="tab" :class="{ active: tab.respTab === 'headers' }" @click="tab.respTab = 'headers'">
          响应头 <em>{{ resp.headers.length }}</em>
        </span>
        <span class="tab" :class="{ active: tab.respTab === 'cookies' }" @click="tab.respTab = 'cookies'">
          Cookie <em>{{ setCookies.length }}</em>
        </span>
        <span class="tab" :class="{ active: tab.respTab === 'request' }" @click="tab.respTab = 'request'">实际请求</span>
        <span class="tab" :class="{ active: tab.respTab === 'tests' }" @click="tab.respTab = 'tests'">
          测试结果 <em>{{ tests.length }}</em>
        </span>
        <span class="tab" :class="{ active: tab.respTab === 'console' }" @click="tab.respTab = 'console'">
          控制台 <em>{{ logs.length }}</em>
        </span>
      </div>

      <div class="resp-body">
        <!-- 响应体 -->
        <div v-if="tab.respTab === 'body'" class="pane">
          <div class="row toolbar">
            <div class="seg">
              <button :class="{ on: tab.respView === 'pretty' }" @click="tab.respView = 'pretty'">Pretty</button>
              <button :class="{ on: tab.respView === 'raw' }" @click="tab.respView = 'raw'">原始</button>
              <button v-if="resp.content_kind === 'html'" :class="{ on: tab.respView === 'preview' }" @click="tab.respView = 'preview'">预览</button>
            </div>
            <span class="pill info">{{ resp.content_kind.toUpperCase() }}</span>
            <span class="spacer"></span>
            <button class="btn sm" @click="copyBody">复制</button>
          </div>
          <div class="scroll">
            <iframe
              v-if="tab.respView === 'preview' && resp.content_kind === 'html'"
              class="preview-frame"
              sandbox=""
              :srcdoc="resp.body"
            ></iframe>
            <pre v-else class="code-view">{{ tab.respView === 'pretty' ? prettyBody : resp.body }}</pre>
          </div>
        </div>

        <!-- 响应头 -->
        <div v-else-if="tab.respTab === 'headers'" class="pane">
          <div class="scroll">
            <table v-if="resp.headers.length" class="tbl">
              <thead>
                <tr><th style="width: 240px">Header</th><th>Value</th></tr>
              </thead>
              <tbody>
                <tr v-for="(h, i) in resp.headers" :key="i">
                  <td class="mono">{{ h.key }}</td>
                  <td class="mono" style="word-break: break-all">{{ h.value }}</td>
                </tr>
              </tbody>
            </table>
            <div v-else class="empty">没有响应头</div>
          </div>
        </div>

        <!-- Cookie -->
        <div v-else-if="tab.respTab === 'cookies'" class="pane">
          <div class="scroll">
            <table v-if="setCookies.length" class="tbl">
              <thead>
                <tr><th style="width: 180px">Name</th><th>Value</th><th>Attributes</th></tr>
              </thead>
              <tbody>
                <tr v-for="(c, i) in setCookies" :key="i">
                  <td class="mono">{{ c.name }}</td>
                  <td class="mono" style="word-break: break-all">{{ c.value }}</td>
                  <td class="mono muted">{{ c.attrs }}</td>
                </tr>
              </tbody>
            </table>
            <div v-else class="empty">响应未设置 Cookie</div>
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
                <tr><th style="width: 240px">Header</th><th>Value</th></tr>
              </thead>
              <tbody>
                <tr v-for="(h, i) in tab.outcome.request.headers" :key="i">
                  <td class="mono">{{ h.key }}</td>
                  <td class="mono" style="word-break: break-all">{{ h.value }}</td>
                </tr>
              </tbody>
            </table>
            <template v-if="tab.outcome.request.body_preview">
              <h4 style="margin: 12px 0 6px">请求体</h4>
              <pre class="code-view">{{ tab.outcome.request.body_preview }}</pre>
            </template>
          </div>
        </div>

        <!-- 测试结果 -->
        <div v-else-if="tab.respTab === 'tests'" class="pane">
          <div class="scroll">
            <div v-if="tab.outcome.script_error" class="err-box" style="margin: 8px">
              <strong>脚本异常：</strong>{{ tab.outcome.script_error }}
            </div>
            <div v-if="!tests.length" class="empty">没有测试或断言结果。可在「断言」页配置断言，或在后执行脚本里用 pm.test() 编写测试。</div>
            <div v-for="(t, i) in tests" :key="i" class="test-item" :class="t.passed ? 'pass' : 'fail'">
              <span class="test-icon">{{ t.passed ? "✓" : "✗" }}</span>
              <div class="test-main">
                <div class="test-name">{{ t.name }}</div>
                <div class="test-msg small" :class="t.passed ? 'muted' : ''">{{ t.message }}</div>
                <div v-if="!t.passed && (t.expected || t.actual)" class="small muted">
                  <span v-if="t.expected !== undefined">期望：<code>{{ t.expected }}</code>　</span>
                  <span v-if="t.actual !== undefined">实际：<code>{{ t.actual }}</code></span>
                </div>
              </div>
            </div>
          </div>
        </div>

        <!-- 控制台 -->
        <div v-else class="pane">
          <div class="scroll console">
            <div v-if="tab.outcome.script_error" class="log-line error">脚本异常：{{ tab.outcome.script_error }}</div>
            <div v-for="(line, i) in logs" :key="i" class="log-line">{{ line }}</div>
            <div v-if="!logs.length && !tab.outcome.script_error" class="empty">暂无脚本日志（console.log 的输出会显示在这里）</div>
          </div>
        </div>
      </div>

      <div class="resp-foot">
        <button class="btn xs" @click="copyTextValue(resp.body)">复制原始响应</button>
        <button class="btn xs" @click="copyTextValue(tab.outcome.request.url)">复制请求 URL</button>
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
  margin: 10px;
  padding: 10px 12px;
  border: 1px solid #f3b9b9;
  background: var(--danger-soft);
  color: #9b1c1c;
  border-radius: var(--radius);
  font-size: 12.5px;
  word-break: break-word;
}
.resp-head {
  display: flex;
  align-items: center;
  gap: 8px;
  padding: 8px 12px;
  border-bottom: 1px solid var(--border);
  flex-wrap: wrap;
}
.resp-tabs {
  padding: 0 8px;
  flex: none;
}
.resp-tabs em {
  font-style: normal;
  color: var(--muted);
  font-size: 11px;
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
  padding: 6px 12px;
  border-bottom: 1px solid #eef1f5;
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
  background: #fff;
  padding: 3px 10px;
  cursor: pointer;
  font-size: 12px;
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
  padding: 8px 12px;
}
.code-view {
  white-space: pre-wrap;
  word-break: break-word;
}
.preview-frame {
  width: 100%;
  height: 100%;
  min-height: 260px;
  border: 1px solid var(--border);
  border-radius: var(--radius);
  background: #fff;
}
.req-line {
  padding: 8px 10px;
  background: var(--panel-2);
  border-radius: var(--radius);
  word-break: break-all;
  font-size: 12.5px;
}
.test-item {
  display: flex;
  gap: 8px;
  padding: 8px 10px;
  border: 1px solid var(--border);
  border-radius: var(--radius);
  margin-bottom: 6px;
  background: #fff;
}
.test-item.pass {
  border-left: 3px solid var(--ok);
}
.test-item.fail {
  border-left: 3px solid var(--danger);
  background: #fffafa;
}
.test-icon {
  font-weight: 700;
  font-size: 14px;
  line-height: 1.3;
  width: 16px;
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
}
.test-msg {
  margin-top: 2px;
  word-break: break-word;
}
.test-item.fail .test-msg {
  color: #b91c1c;
}
.console {
  font-family: var(--mono);
  font-size: 12px;
  background: #fbfcfe;
}
.log-line {
  padding: 2px 0;
  white-space: pre-wrap;
  word-break: break-word;
}
.log-line.error {
  color: var(--danger);
}
.resp-foot {
  display: flex;
  gap: 8px;
  padding: 6px 12px;
  border-top: 1px solid var(--border);
  flex: none;
}
</style>
