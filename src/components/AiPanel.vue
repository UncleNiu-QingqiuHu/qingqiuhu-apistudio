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

defineProps<{ collapsed: boolean }>();
const emit = defineEmits<{ (e: "toggle"): void }>();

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
  <aside class="ai-panel" :class="{ collapsed }">
    <template v-if="collapsed">
      <button class="ai-expand" type="button" :title="t('ai.expand')" :aria-label="t('ai.expand')" @click="emit('toggle')">
        <span aria-hidden="true">‹</span>
      </button>
      <div class="ai-collapsed-label">AI Agent</div>
    </template>

    <template v-else>
      <div class="ai-head">
        <span class="ai-title">
          <span class="pulse" aria-hidden="true"></span>
          <span>{{ t("agent.title") }}</span>
        </span>
        <span v-if="!store.settings.agent.api_key" class="pill warn">{{ t("agent.noKeyPill") }}</span>
        <span class="spacer"></span>
        <button class="btn xs" type="button" @click="gotoSettings">{{ t("agent.modelSettings") }}</button>
        <button class="btn xs" type="button" :disabled="sending || !turns.length" @click="clearChat">{{ t("agent.clearChat") }}</button>
        <button class="icon-btn" type="button" :title="t('ai.collapse')" :aria-label="t('ai.collapse')" @click="emit('toggle')">
          <span aria-hidden="true">›</span>
        </button>
      </div>

      <div class="ai-meta muted small ellipsis" :title="`${store.settings.agent.model || t('agent.notConfigured')} · ${store.settings.agent.base_url || t('agent.notConfigured')}`">
        {{ t("agent.meta", { model: store.settings.agent.model || t("agent.notConfigured"), url: store.settings.agent.base_url || t("agent.notConfigured") }) }}
      </div>

      <div v-if="!store.settings.agent.api_key" class="banner">
        <span>{{ t("agent.banner") }}</span>
        <button class="btn xs primary" type="button" @click="gotoSettings">{{ t("agent.goSettings") }}</button>
      </div>

      <section ref="scroller" class="chat">
        <div v-if="!turns.length" class="empty chat-empty">
          <h4>{{ t("agent.emptyTitle") }}</h4>
          <p class="muted small">{{ t("agent.emptyDesc") }}</p>
          <div class="examples">
            <button v-for="(ex, i) in EXAMPLES" :key="i" class="example" type="button" @click="send(ex)">{{ ex }}</button>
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

      <section class="composer">
        <textarea
          v-model="input"
          class="composer-input"
          rows="3"
          :placeholder="t('agent.placeholder')"
          :disabled="sending"
          @keydown="onKeydown"
        ></textarea>
        <div class="composer-foot">
          <span class="muted small composer-note">{{ t("agent.composerNote") }}</span>
          <button class="btn primary sm" type="button" :disabled="sending || !input.trim()" @click="send()">
            {{ sending ? t("agent.generating") : t("agent.send") }}
          </button>
        </div>
      </section>
    </template>
  </aside>
</template>

<style scoped>
.ai-panel {
  height: 100%;
  min-height: 0;
  min-width: 0;
  display: flex;
  flex-direction: column;
  background: var(--sidebar-bg);
  border-left: 1px solid var(--sidebar-border);
  transition: background 0.15s, border-color 0.15s;
}
.ai-panel.collapsed {
  align-items: center;
}
.ai-expand {
  width: 30px;
  height: 30px;
  margin-top: 11px;
  display: inline-flex;
  align-items: center;
  justify-content: center;
  border: 1px solid var(--border);
  border-radius: 7px;
  background: var(--panel);
  color: var(--text-2);
  font-size: 18px;
  line-height: 1;
  cursor: pointer;
  flex: none;
}
.ai-expand:hover {
  border-color: var(--primary);
  color: var(--primary);
  background: var(--primary-soft);
}
.ai-collapsed-label {
  margin-top: 12px;
  writing-mode: vertical-rl;
  font-size: 12px;
  letter-spacing: 0.04em;
  color: var(--muted);
  user-select: none;
}
.ai-head {
  display: flex;
  align-items: center;
  gap: 6px;
  height: 52px;
  padding: 0 8px 0 12px;
  border-bottom: 1px solid var(--sidebar-border);
  flex: none;
  min-width: 0;
}
.ai-title {
  display: inline-flex;
  align-items: center;
  gap: 7px;
  font-weight: 650;
  font-size: 14px;
  white-space: nowrap;
}
.pulse {
  width: 7px;
  height: 7px;
  border-radius: 50%;
  background: var(--warn);
  flex: none;
}
.ai-head .pill {
  height: 22px;
  padding: 0 8px;
  font-size: 12px;
  overflow: hidden;
  text-overflow: ellipsis;
  max-width: 130px;
}
.icon-btn {
  width: 26px;
  height: 26px;
  display: inline-flex;
  align-items: center;
  justify-content: center;
  border: 1px solid transparent;
  border-radius: 6px;
  background: transparent;
  color: var(--muted);
  font-size: 18px;
  line-height: 1;
  cursor: pointer;
  flex: none;
}
.icon-btn:hover {
  background: var(--ghost-hover);
  color: var(--text);
}
.ai-meta {
  flex: none;
  padding: 6px 12px;
  border-bottom: 1px solid var(--sidebar-border);
}
.banner {
  display: flex;
  align-items: center;
  gap: 8px;
  margin: 10px 10px 0;
  padding: 9px 10px;
  border-radius: var(--radius);
  background: var(--warn-soft);
  color: var(--warn-text);
  font-size: 12.5px;
  line-height: 1.6;
  flex: none;
}
.banner .btn {
  flex: none;
}
.chat {
  flex: 1;
  min-height: 0;
  overflow: auto;
  padding: 12px;
  display: flex;
  flex-direction: column;
  gap: 12px;
}
.chat-empty {
  padding: 20px 8px;
  gap: 8px;
}
.chat-empty h4 {
  font-size: 15px;
}
.chat-empty p {
  margin: 0;
  line-height: 1.7;
  text-align: left;
}
.examples {
  display: flex;
  flex-direction: column;
  gap: 6px;
  margin-top: 6px;
  width: 100%;
}
.example {
  text-align: left;
  border: 1px solid var(--border);
  background: var(--panel);
  border-radius: 8px;
  padding: 8px 10px;
  font-size: 12.5px;
  line-height: 1.55;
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
  min-width: 0;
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
  font-size: 11.5px;
  font-weight: 700;
  color: #fff;
  background: var(--avatar-bg);
}
.turn.assistant .avatar {
  background: linear-gradient(135deg, #2da4a8, #2563eb 60%, #7c3aed);
}
.bubble {
  max-width: calc(100% - 36px);
  display: flex;
  flex-direction: column;
  gap: 8px;
  min-width: 0;
}
.turn.user .bubble {
  background: var(--primary);
  color: #fff;
  border-radius: 12px 3px 12px 12px;
  padding: 8px 11px;
}
.turn.assistant .bubble {
  background: var(--panel);
  border: 1px solid var(--border);
  border-radius: 3px 12px 12px 12px;
  padding: 10px 11px;
}
.text {
  white-space: pre-wrap;
  word-break: break-word;
  font-size: 13.5px;
  line-height: 1.7;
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
  gap: 6px;
  flex-wrap: wrap;
  font-size: 12.5px;
}
.live-tool pre {
  flex-basis: 100%;
  max-height: 130px;
  overflow: auto;
  background: var(--code-bg);
  border: 1px solid var(--border);
  border-radius: 6px;
  padding: 7px;
  font-size: 12px;
}
.thinking {
  display: flex;
  align-items: center;
  gap: 8px;
  color: var(--muted);
  font-size: 13px;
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
  gap: 6px;
  cursor: pointer;
  font-size: 12.5px;
  list-style: none;
  flex-wrap: wrap;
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
  max-height: 180px;
  overflow: auto;
  background: var(--code-bg);
  border: 1px solid var(--border);
  border-radius: 6px;
  padding: 7px;
  font-size: 12px;
}
.err-box {
  background: var(--danger-soft);
  color: var(--danger);
  padding: 9px 10px;
  border-radius: 6px;
  font-size: 13px;
  white-space: pre-wrap;
  word-break: break-word;
}
.composer {
  flex: none;
  border-top: 1px solid var(--sidebar-border);
  background: var(--panel);
  padding: 10px 12px 12px;
  display: flex;
  flex-direction: column;
  gap: 8px;
}
.composer-input {
  width: 100%;
  border: 1px solid var(--border);
  border-radius: var(--radius);
  outline: none;
  resize: none;
  padding: 8px 10px;
  font-size: 13.5px;
  line-height: 1.6;
  font-family: inherit;
  background: var(--input-bg);
  color: var(--text);
}
.composer-input:focus {
  border-color: var(--primary);
  box-shadow: 0 0 0 2px var(--focus-ring);
}
.composer-foot {
  display: flex;
  align-items: center;
  gap: 8px;
  min-width: 0;
}
.composer-note {
  flex: 1;
  min-width: 0;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}
</style>
