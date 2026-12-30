<script setup lang="ts">
import { nextTick, onMounted, onUnmounted, ref } from "vue";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";
import { api } from "../api";
import { errText, useAppStore } from "../stores/app";
import type { AgentMessage, AgentToolTrace } from "../types";

interface ChatTurn {
  id: number;
  role: "user" | "assistant";
  content: string;
  steps?: AgentToolTrace[];
  error?: string;
  pending?: boolean;
}

interface LiveEvent {
  type: string;
  content?: string;
  name?: string;
  arguments?: unknown;
  ok?: boolean;
  result?: string;
}

const store = useAppStore();
const turns = ref<ChatTurn[]>([]);
const input = ref("");
const sending = ref(false);
const liveText = ref("");
const liveEvents = ref<LiveEvent[]>([]);
const scroller = ref<HTMLDivElement | null>(null);
let turnSeq = 0;
let unlisten: UnlistenFn | null = null;

const EXAMPLES = [
  "列出当前项目里的所有接口，并指出缺少描述或断言的接口",
  "帮我新建一个 GET 接口，请求 https://httpbin.org/get，并添加 200 状态码断言",
  "把当前项目里返回非 200 的接口跑一遍，总结哪些失败",
  "给「登录」接口写一个测试集并运行，告诉我结果",
  "导入这段 OpenAPI JSON：{...}",
];

onMounted(async () => {
  try {
    unlisten = await listen<LiveEvent>("agent:event", (e) => {
      const ev = e.payload;
      if (ev.type === "assistant_text" && ev.content) {
        liveText.value += ev.content;
      } else {
        liveEvents.value.push(ev);
      }
      void scrollToBottom();
    });
  } catch {
    /* 非 Tauri 环境下没有事件通道，退回一次性结果展示 */
  }
});

onUnmounted(() => {
  unlisten?.();
});

function scrollToBottom() {
  void nextTick(() => {
    const el = scroller.value;
    if (el) el.scrollTop = el.scrollHeight;
  });
}

function historyForApi(): AgentMessage[] {
  const list: AgentMessage[] = [];
  for (const t of turns.value) {
    if (t.pending || t.error) continue;
    list.push({ role: t.role, content: t.content });
  }
  return list;
}

async function send(text?: string) {
  const content = (text ?? input.value).trim();
  if (!content || sending.value) return;
  if (text === undefined) input.value = "";
  turns.value.push({ id: ++turnSeq, role: "user", content });
  const replyTurn: ChatTurn = { id: ++turnSeq, role: "assistant", content: "", pending: true };
  turns.value.push(replyTurn);
  sending.value = true;
  liveText.value = "";
  liveEvents.value = [];
  void scrollToBottom();
  try {
    const history = historyForApi();
    const reply = await api.agentChat(history);
    replyTurn.content = reply.content || "（模型没有返回文本，可能已通过工具完成操作）";
    replyTurn.steps = reply.steps;
    replyTurn.pending = false;
    if (reply.steps.some((s) => s.ok)) {
      // 工具可能改动了项目与接口，刷新左侧树
      await store.reloadTree();
      await store.refreshAfterRun();
    }
  } catch (e) {
    replyTurn.pending = false;
    replyTurn.error = errText(e);
  } finally {
    sending.value = false;
    liveText.value = "";
    liveEvents.value = [];
    void scrollToBottom();
  }
}

function clearChat() {
  turns.value = [];
  liveText.value = "";
  liveEvents.value = [];
}

function formatArgs(args: unknown): string {
  if (args === undefined || args === null) return "";
  try {
    return typeof args === "string" ? args : JSON.stringify(args, null, 2);
  } catch {
    return String(args);
  }
}

function onKeydown(e: KeyboardEvent) {
  if ((e.ctrlKey || e.metaKey) && e.key === "Enter") {
    e.preventDefault();
    void send();
  }
}

function goto(path: "settings" | "environments") {
  if (path === "settings") store.goto("settings");
  else store.goto("environments");
}
</script>

<template>
  <div class="view">
    <div class="view-head">
      <h3>AI Agent</h3>
      <span class="muted small">
        模型：{{ store.settings.agent.model || "未配置" }} · 端点：{{ store.settings.agent.base_url || "未配置" }}
      </span>
      <span v-if="!store.settings.agent.api_key" class="pill warn">尚未配置 API Key</span>
      <span class="spacer"></span>
      <button class="btn sm" @click="goto('settings')">模型设置</button>
      <button class="btn sm" :disabled="sending || !turns.length" @click="clearChat">清空对话</button>
    </div>

    <div v-if="!store.settings.agent.api_key" class="banner">
      <span>还没有填写模型 API Key。请到「设置」里配置兼容 OpenAI 协议的 Base URL、API Key 与模型名，Agent 才能调用工具操作你的项目。</span>
      <button class="btn sm primary" @click="goto('settings')">前往设置</button>
    </div>

    <section ref="scroller" class="chat panel">
      <div v-if="!turns.length" class="empty">
        <h4>让 Agent 直接操作青丘湖 API Studio</h4>
        <p class="muted small" style="max-width: 620px; line-height: 1.75; margin: 0">
          Agent 通过同一套工具（与 MCP 服务共享）读取项目、检索和新建接口、发送请求、管理环境与 Mock、运行测试集与流程，并生成调用代码或解析 cURL。
          它只能看到你本地数据库里的内容，发送请求会经过你配置的环境与变量。
        </p>
        <div class="examples">
          <button v-for="(ex, i) in EXAMPLES" :key="i" class="example" @click="send(ex)">{{ ex }}</button>
        </div>
      </div>

      <div v-for="t in turns" :key="t.id" class="turn" :class="t.role">
        <div class="avatar">{{ t.role === "user" ? "我" : "AI" }}</div>
        <div class="bubble">
          <template v-if="t.role === 'user'">
            <div class="text">{{ t.content }}</div>
          </template>
          <template v-else>
            <div v-if="t.pending" class="pending">
              <div v-if="liveEvents.length" class="live-events">
                <div v-for="(ev, i) in liveEvents.filter((x) => x.type === 'tool_call').slice(-6)" :key="i" class="live-tool">
                  <span class="pill info">调用工具</span>
                  <code>{{ ev.name }}</code>
                  <pre v-if="ev.arguments">{{ formatArgs(ev.arguments) }}</pre>
                </div>
              </div>
              <div v-if="liveText" class="text live-text">{{ liveText }}</div>
              <div class="thinking"><span class="spinner"></span>Agent 正在思考并调用工具…</div>
            </div>
            <template v-else>
              <div v-if="t.content" class="text">{{ t.content }}</div>
              <div v-if="t.steps && t.steps.length" class="steps">
                <details v-for="(s, i) in t.steps" :key="i" class="step" :open="!s.ok">
                  <summary>
                    <span class="pill" :class="s.ok ? 'ok' : 'err'">{{ s.ok ? "成功" : "失败" }}</span>
                    <code>{{ s.name }}</code>
                  </summary>
                  <div class="step-detail">
                    <div class="muted small">参数</div>
                    <pre>{{ formatArgs(s.arguments) }}</pre>
                    <div class="muted small">结果</div>
                    <pre>{{ s.result }}</pre>
                  </div>
                </details>
              </div>
              <div v-if="t.error" class="err-box">请求失败：{{ t.error }}</div>
            </template>
          </template>
        </div>
      </div>
    </section>

    <section class="composer panel">
      <textarea
        v-model="input"
        class="composer-input"
        rows="3"
        placeholder="描述你想做的事，例如：帮我给当前项目新建一个查询用户列表的接口，并补上 200 状态码断言。Ctrl+Enter 发送"
        :disabled="sending"
        @keydown="onKeydown"
      ></textarea>
      <div class="composer-foot">
        <span class="muted small">模型通过工具调用操作本地数据；修改类操作会立即生效，请确认后再让 Agent 删除内容。</span>
        <span class="spacer"></span>
        <button class="btn primary" :disabled="sending || !input.trim()" @click="send()">{{ sending ? "生成中…" : "发送" }}</button>
      </div>
    </section>
  </div>
</template>

<style scoped>
.view {
  flex: 1;
  min-height: 0;
  display: flex;
  flex-direction: column;
  padding: 12px 14px;
  gap: 10px;
  overflow: hidden;
  background: var(--bg);
}
.view-head {
  display: flex;
  align-items: center;
  gap: 8px;
  flex: none;
}
.view-head h3 {
  font-size: 15px;
}
.banner {
  display: flex;
  align-items: center;
  gap: 10px;
  padding: 8px 12px;
  border-radius: var(--radius);
  background: var(--warn-soft);
  color: #92400e;
  font-size: 12.5px;
  flex: none;
}
.banner .spacer {
  flex: 1;
}
.chat {
  flex: 1;
  min-height: 0;
  overflow: auto;
  padding: 14px 16px;
  display: flex;
  flex-direction: column;
  gap: 14px;
  background: var(--panel);
}
.examples {
  display: flex;
  flex-direction: column;
  gap: 6px;
  margin-top: 6px;
  max-width: 640px;
}
.example {
  text-align: left;
  border: 1px solid var(--border);
  background: var(--panel-2);
  border-radius: 6px;
  padding: 7px 10px;
  font-size: 12.5px;
  cursor: pointer;
  color: var(--text-2);
}
.example:hover {
  border-color: var(--primary);
  color: var(--primary);
  background: var(--primary-soft);
}
.turn {
  display: flex;
  gap: 8px;
  align-items: flex-start;
}
.turn.user {
  flex-direction: row-reverse;
}
.avatar {
  width: 26px;
  height: 26px;
  border-radius: 50%;
  flex: none;
  display: inline-flex;
  align-items: center;
  justify-content: center;
  font-size: 11px;
  font-weight: 700;
  color: #fff;
  background: #64748b;
}
.turn.assistant .avatar {
  background: linear-gradient(135deg, #2563eb, #7c3aed);
}
.bubble {
  max-width: min(820px, 82%);
  display: flex;
  flex-direction: column;
  gap: 8px;
}
.turn.user .bubble {
  background: var(--primary);
  color: #fff;
  border-radius: 10px 2px 10px 10px;
  padding: 8px 12px;
}
.turn.assistant .bubble {
  background: var(--panel-2);
  border: 1px solid var(--border);
  border-radius: 2px 10px 10px 10px;
  padding: 10px 12px;
}
.text {
  white-space: pre-wrap;
  word-break: break-word;
  font-size: 13px;
  line-height: 1.7;
}
.live-text {
  color: var(--text-2);
}
.pending {
  display: flex;
  flex-direction: column;
  gap: 6px;
}
.live-events {
  display: flex;
  flex-direction: column;
  gap: 4px;
}
.live-tool {
  display: flex;
  align-items: center;
  gap: 6px;
  flex-wrap: wrap;
  font-size: 12px;
}
.live-tool pre {
  flex-basis: 100%;
  max-height: 120px;
  overflow: auto;
  background: #fff;
  border: 1px solid var(--border);
  border-radius: 4px;
  padding: 6px;
  font-size: 11.5px;
}
.thinking {
  display: flex;
  align-items: center;
  gap: 6px;
  color: var(--muted);
  font-size: 12px;
}
.spinner {
  width: 11px;
  height: 11px;
  border: 2px solid #cbd5e1;
  border-top-color: var(--primary);
  border-radius: 50%;
  animation: spin 0.8s linear infinite;
}
@keyframes spin {
  to {
    transform: rotate(360deg);
  }
}
.steps {
  display: flex;
  flex-direction: column;
  gap: 4px;
  border-top: 1px dashed var(--border);
  padding-top: 6px;
}
.step summary {
  display: flex;
  align-items: center;
  gap: 6px;
  cursor: pointer;
  font-size: 12px;
  list-style: none;
}
.step summary::-webkit-details-marker {
  display: none;
}
.step-detail {
  margin-top: 6px;
  display: flex;
  flex-direction: column;
  gap: 4px;
}
.step-detail pre {
  max-height: 200px;
  overflow: auto;
  background: #fff;
  border: 1px solid var(--border);
  border-radius: 4px;
  padding: 6px;
  font-size: 11.5px;
}
.err-box {
  background: var(--danger-soft);
  color: var(--danger);
  padding: 7px 10px;
  border-radius: 5px;
  font-size: 12.5px;
  white-space: pre-wrap;
  word-break: break-word;
}
.composer {
  flex: none;
  background: var(--panel);
  padding: 8px;
  display: flex;
  flex-direction: column;
  gap: 6px;
}
.composer-input {
  width: 100%;
  border: none;
  outline: none;
  resize: none;
  font-size: 13px;
  line-height: 1.6;
  font-family: inherit;
  background: transparent;
}
.composer-foot {
  display: flex;
  align-items: center;
  gap: 8px;
}
</style>
