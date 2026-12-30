<script setup lang="ts">
import { computed, nextTick, onMounted, onUnmounted, ref } from "vue";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";
import { api } from "../api";
import { t } from "../i18n";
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

const EXAMPLES = computed(() => [t("agent.ex.1"), t("agent.ex.2"), t("agent.ex.3"), t("agent.ex.4"), t("agent.ex.5")]);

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
  for (const turn of turns.value) {
    if (turn.pending || turn.error) continue;
    list.push({ role: turn.role, content: turn.content });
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
    replyTurn.content = reply.content || t("agent.noText");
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

function gotoSettings() {
  store.goto("settings");
}
</script>

<template>
  <div class="view">
    <div class="view-head">
      <h3>{{ t("agent.title") }}</h3>
      <span class="muted small">
        {{ t("agent.meta", { model: store.settings.agent.model || t("agent.notConfigured"), url: store.settings.agent.base_url || t("agent.notConfigured") }) }}
      </span>
      <span v-if="!store.settings.agent.api_key" class="pill warn">{{ t("agent.noKeyPill") }}</span>
      <span class="spacer"></span>
      <button class="btn sm" @click="gotoSettings">{{ t("agent.modelSettings") }}</button>
      <button class="btn sm" :disabled="sending || !turns.length" @click="clearChat">{{ t("agent.clearChat") }}</button>
    </div>

    <div v-if="!store.settings.agent.api_key" class="banner">
      <span>{{ t("agent.banner") }}</span>
      <button class="btn sm primary" @click="gotoSettings">{{ t("agent.goSettings") }}</button>
    </div>

    <section ref="scroller" class="chat panel">
      <div v-if="!turns.length" class="empty">
        <h4>{{ t("agent.emptyTitle") }}</h4>
        <p class="muted small" style="max-width: 620px; line-height: 1.75; margin: 0">
          {{ t("agent.emptyDesc") }}
        </p>
        <div class="examples">
          <button v-for="(ex, i) in EXAMPLES" :key="i" class="example" @click="send(ex)">{{ ex }}</button>
        </div>
      </div>

      <div v-for="turn in turns" :key="turn.id" class="turn" :class="turn.role">
        <div class="avatar">{{ turn.role === "user" ? t("agent.me") : t("agent.ai") }}</div>
        <div class="bubble">
          <template v-if="turn.role === 'user'">
            <div class="text">{{ turn.content }}</div>
          </template>
          <template v-else>
            <div v-if="turn.pending" class="pending">
              <div v-if="liveEvents.length" class="live-events">
                <div v-for="(ev, i) in liveEvents.filter((x) => x.type === 'tool_call').slice(-6)" :key="i" class="live-tool">
                  <span class="pill info">{{ t("agent.callingTool") }}</span>
                  <code>{{ ev.name }}</code>
                  <pre v-if="ev.arguments">{{ formatArgs(ev.arguments) }}</pre>
                </div>
              </div>
              <div v-if="liveText" class="text live-text">{{ liveText }}</div>
              <div class="thinking"><span class="spinner"></span>{{ t("agent.thinking") }}</div>
            </div>
            <template v-else>
              <div v-if="turn.content" class="text">{{ turn.content }}</div>
              <div v-if="turn.steps && turn.steps.length" class="steps">
                <details v-for="(s, i) in turn.steps" :key="i" class="step" :open="!s.ok">
                  <summary>
                    <span class="pill" :class="s.ok ? 'ok' : 'err'">{{ s.ok ? t("agent.stepOk") : t("agent.stepFail") }}</span>
                    <code>{{ s.name }}</code>
                  </summary>
                  <div class="step-detail">
                    <div class="muted small">{{ t("agent.params") }}</div>
                    <pre>{{ formatArgs(s.arguments) }}</pre>
                    <div class="muted small">{{ t("agent.result") }}</div>
                    <pre>{{ s.result }}</pre>
                  </div>
                </details>
              </div>
              <div v-if="turn.error" class="err-box">{{ t("agent.requestFailed", { error: turn.error }) }}</div>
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
        :placeholder="t('agent.placeholder')"
        :disabled="sending"
        @keydown="onKeydown"
      ></textarea>
      <div class="composer-foot">
        <span class="muted small">{{ t("agent.composerNote") }}</span>
        <span class="spacer"></span>
        <button class="btn primary" :disabled="sending || !input.trim()" @click="send()">{{ sending ? t("agent.generating") : t("agent.send") }}</button>
      </div>
    </section>
  </div>
</template>

<style scoped>
.banner {
  display: flex;
  align-items: center;
  gap: 12px;
  padding: 10px 14px;
  border-radius: var(--radius);
  background: var(--warn-soft);
  color: var(--warn-text);
  font-size: 13.5px;
  flex: none;
}
.banner .spacer {
  flex: 1;
}
.chat {
  flex: 1;
  min-height: 0;
  overflow: auto;
  padding: 18px 20px;
  display: flex;
  flex-direction: column;
  gap: 16px;
  background: var(--panel);
}
.examples {
  display: flex;
  flex-direction: column;
  gap: 8px;
  margin-top: 8px;
  max-width: 680px;
}
.example {
  text-align: left;
  border: 1px solid var(--border);
  background: var(--panel-2);
  border-radius: 8px;
  padding: 10px 13px;
  font-size: 13.5px;
  cursor: pointer;
  color: var(--text-2);
  line-height: 1.6;
}
.example:hover {
  border-color: var(--primary);
  color: var(--primary);
  background: var(--primary-soft);
}
.turn {
  display: flex;
  gap: 10px;
  align-items: flex-start;
}
.turn.user {
  flex-direction: row-reverse;
}
.avatar {
  width: 32px;
  height: 32px;
  border-radius: 50%;
  flex: none;
  display: inline-flex;
  align-items: center;
  justify-content: center;
  font-size: 12.5px;
  font-weight: 700;
  color: #fff;
  background: var(--avatar-bg);
}
.turn.assistant .avatar {
  background: linear-gradient(135deg, #2da4a8, #2563eb 60%, #7c3aed);
}
.bubble {
  max-width: min(860px, 82%);
  display: flex;
  flex-direction: column;
  gap: 10px;
  min-width: 0;
}
.turn.user .bubble {
  background: var(--primary);
  color: #fff;
  border-radius: 12px 3px 12px 12px;
  padding: 10px 14px;
}
.turn.assistant .bubble {
  background: var(--panel-2);
  border: 1px solid var(--border);
  border-radius: 3px 12px 12px 12px;
  padding: 12px 14px;
}
.text {
  white-space: pre-wrap;
  word-break: break-word;
  font-size: 14px;
  line-height: 1.75;
}
.live-text {
  color: var(--text-2);
}
.pending {
  display: flex;
  flex-direction: column;
  gap: 8px;
}
.live-events {
  display: flex;
  flex-direction: column;
  gap: 6px;
}
.live-tool {
  display: flex;
  align-items: center;
  gap: 8px;
  flex-wrap: wrap;
  font-size: 13px;
}
.live-tool pre {
  flex-basis: 100%;
  max-height: 140px;
  overflow: auto;
  background: var(--code-bg);
  border: 1px solid var(--border);
  border-radius: 6px;
  padding: 8px;
  font-size: 12.5px;
}
.thinking {
  display: flex;
  align-items: center;
  gap: 8px;
  color: var(--muted);
  font-size: 13.5px;
}
.spinner {
  width: 14px;
  height: 14px;
  border: 2px solid var(--spinner-track);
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
  gap: 6px;
  border-top: 1px dashed var(--border);
  padding-top: 8px;
}
.step summary {
  display: flex;
  align-items: center;
  gap: 8px;
  cursor: pointer;
  font-size: 13.5px;
  list-style: none;
}
.step summary::-webkit-details-marker {
  display: none;
}
.step-detail {
  margin-top: 8px;
  display: flex;
  flex-direction: column;
  gap: 6px;
}
.step-detail pre {
  max-height: 220px;
  overflow: auto;
  background: var(--code-bg);
  border: 1px solid var(--border);
  border-radius: 6px;
  padding: 8px;
  font-size: 12.5px;
}
.err-box {
  background: var(--danger-soft);
  color: var(--danger);
  padding: 10px 12px;
  border-radius: 6px;
  font-size: 13.5px;
  white-space: pre-wrap;
  word-break: break-word;
}
.composer {
  flex: none;
  background: var(--panel);
  padding: 12px 14px;
  display: flex;
  flex-direction: column;
  gap: 8px;
}
.composer-input {
  width: 100%;
  border: none;
  outline: none;
  resize: none;
  font-size: 14px;
  line-height: 1.65;
  font-family: inherit;
  background: transparent;
  color: var(--text);
}
.composer-foot {
  display: flex;
  align-items: center;
  gap: 10px;
}
</style>
