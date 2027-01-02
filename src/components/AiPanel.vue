<script setup lang="ts">
import { computed, nextTick, onMounted, onUnmounted, ref } from "vue";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";
import { api } from "../api";
import JsonView from "./JsonView.vue";
import MarkdownView from "./MarkdownView.vue";
import { locale, t, type MessageKey } from "../i18n";
import { errText, useAppStore } from "../stores/app";
import { useAgentChat, type ChatSession, type ChatTurn } from "../composables/useAgentChat";
import type { AgentConfig, AgentMessage } from "../types";

type Effort = "low" | "medium" | "high" | "max";
const EFFORTS: Effort[] = ["low", "medium", "high", "max"];
const COMPOSER_H_KEY = "apistudio.composerHeight";
const COMPOSER_H_DEFAULT = 112;
const COMPOSER_H_MIN = 72;
const COMPOSER_H_MAX = 420;

interface LiveEvent {
  type: string;
  id?: string;
  content?: string;
  name?: string;
  arguments?: unknown;
  ok?: boolean;
  result?: string;
  approved?: boolean;
}

interface ApprovalItem {
  id: string;
  name: string;
  arguments: unknown;
  decision?: "approved" | "denied";
}

defineProps<{ collapsed: boolean }>();
const emit = defineEmits<{ (e: "toggle"): void }>();

const store = useAppStore();
const { turns, sortedSessions, activeId, persist, newChat, selectChat, deleteSession } = useAgentChat();
const input = ref("");
const sending = ref(false);
const liveText = ref("");
const liveEvents = ref<LiveEvent[]>([]);
const approvals = ref<ApprovalItem[]>([]);
const scroller = ref<HTMLDivElement | null>(null);
const modelOpen = ref(false);
const effortOpen = ref(false);
const modelRef = ref<HTMLElement | null>(null);
const effortRef = ref<HTMLElement | null>(null);
const histRef = ref<HTMLElement | null>(null);
const histOpen = ref(false);
const refreshingModels = ref(false);
const composerHeight = ref(readComposerHeight());
let turnSeq = Date.now();
let unlisten: UnlistenFn | null = null;

const EXAMPLES = computed(() => [t("agent.ex.1"), t("agent.ex.2"), t("agent.ex.3"), t("agent.ex.4"), t("agent.ex.5")]);
const currentModel = computed(() => store.settings.agent.model?.trim() || t("agent.notConfigured"));
const currentEffort = computed<Effort>(() => {
  const v = store.settings.agent.reasoning_effort;
  return EFFORTS.includes(v as Effort) ? (v as Effort) : "medium";
});
// 只列用户刷新得到的真实模型，不做预置
const models = computed(() => store.agentModels);

function readComposerHeight(): number {
  try {
    const raw = Number(localStorage.getItem(COMPOSER_H_KEY));
    if (Number.isFinite(raw) && raw >= COMPOSER_H_MIN && raw <= COMPOSER_H_MAX) return Math.round(raw);
  } catch {
    /* 本地存储不可用时使用默认高度 */
  }
  return COMPOSER_H_DEFAULT;
}

function persistComposerHeight() {
  try {
    localStorage.setItem(COMPOSER_H_KEY, String(composerHeight.value));
  } catch {
    /* 忽略写入失败 */
  }
}

// 拖动输入框顶部横条调整高度：向上拖变高、向下拖变矮，范围 72–420px
function onComposerResize(e: PointerEvent) {
  const startY = e.clientY;
  const startH = composerHeight.value;
  const onMove = (ev: PointerEvent) => {
    composerHeight.value = Math.max(COMPOSER_H_MIN, Math.min(COMPOSER_H_MAX, Math.round(startH + (startY - ev.clientY))));
  };
  const onUp = () => {
    window.removeEventListener("pointermove", onMove);
    window.removeEventListener("pointerup", onUp);
    persistComposerHeight();
  };
  window.addEventListener("pointermove", onMove);
  window.addEventListener("pointerup", onUp);
}

function resetComposerHeight() {
  composerHeight.value = COMPOSER_H_DEFAULT;
  persistComposerHeight();
}

function effortLabel(value: Effort): string {
  return t(`agent.effort.${value}` as MessageKey);
}

function toggleModelMenu() {
  effortOpen.value = false;
  modelOpen.value = !modelOpen.value;
  // 首次打开且本地还没有该端点的模型缓存时，自动拉取一次真实模型列表
  if (modelOpen.value && !models.value.length && !refreshingModels.value && store.settings.agent.api_key) {
    void refreshModels();
  }
}

async function refreshModels() {
  if (refreshingModels.value) return;
  refreshingModels.value = true;
  try {
    const cfg = store.settings.agent;
    const list = await api.listAgentModels({ ...cfg });
    store.setAgentModels(cfg.base_url, list);
    store.notify(t("agent.modelsFetched", { n: list.length }), "ok");
    if (list.length && !list.includes(cfg.model)) await saveAgent({ model: list[0] });
  } catch (e) {
    store.notify(errText(e), "err");
  } finally {
    refreshingModels.value = false;
  }
}

function toggleEffortMenu() {
  modelOpen.value = false;
  effortOpen.value = !effortOpen.value;
}

async function saveAgent(patch: Partial<AgentConfig>) {
  try {
    await store.saveSettings({ ...store.settings, agent: { ...store.settings.agent, ...patch } });
  } catch (e) {
    store.notify(errText(e), "err");
  }
}

async function pickModel(model: string) {
  modelOpen.value = false;
  if (model === store.settings.agent.model) return;
  await saveAgent({ model });
}

async function pickEffort(value: Effort) {
  effortOpen.value = false;
  if (value === currentEffort.value) return;
  await saveAgent({ reasoning_effort: value });
}

function openSettingsFromMenu() {
  modelOpen.value = false;
  gotoSettings();
}

function onDocPointerDown(e: PointerEvent) {
  const node = e.target as Node | null;
  if (!node) return;
  if (modelOpen.value && modelRef.value && !modelRef.value.contains(node)) modelOpen.value = false;
  if (effortOpen.value && effortRef.value && !effortRef.value.contains(node)) effortOpen.value = false;
  if (histOpen.value && histRef.value && !histRef.value.contains(node)) histOpen.value = false;
}

function onDocKeydown(e: KeyboardEvent) {
  if (e.key !== "Escape") return;
  modelOpen.value = false;
  effortOpen.value = false;
  histOpen.value = false;
}

onMounted(async () => {
  document.addEventListener("pointerdown", onDocPointerDown, true);
  document.addEventListener("keydown", onDocKeydown);
  try {
    unlisten = await listen<LiveEvent>("agent:event", (e) => {
      const ev = e.payload;
      if (ev.type === "assistant_text" && ev.content) {
        liveText.value += ev.content;
      } else {
        if (ev.type === "tool_approval" && ev.id) {
          approvals.value.push({ id: ev.id, name: ev.name || "", arguments: ev.arguments });
        } else if (ev.type === "tool_approval_result" && ev.id) {
          const item = approvals.value.find((a) => a.id === ev.id);
          if (item) item.decision = ev.approved ? "approved" : "denied";
        }
        liveEvents.value.push(ev);
      }
      void scrollToBottom();
    });
  } catch {
    /* 非 Tauri 环境下没有事件通道，退回一次性结果展示 */
  }
});

onUnmounted(() => {
  document.removeEventListener("pointerdown", onDocPointerDown, true);
  document.removeEventListener("keydown", onDocKeydown);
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
  approvals.value = [];
  // 先把用户这一轮落入会话（pending 的助手占位不落盘）
  persist();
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
    approvals.value = [];
    persist();
    void scrollToBottom();
  }
}

function startNewChat() {
  if (sending.value) return;
  histOpen.value = false;
  modelOpen.value = false;
  effortOpen.value = false;
  newChat();
}

function toggleHistory() {
  if (sending.value) return;
  modelOpen.value = false;
  effortOpen.value = false;
  histOpen.value = !histOpen.value;
}

function openSession(id: string) {
  if (sending.value) return;
  histOpen.value = false;
  selectChat(id);
  scrollToBottom();
}

function removeSession(id: string) {
  deleteSession(id);
  if (!sortedSessions.value.length) histOpen.value = false;
  scrollToBottom();
}

function sessionMeta(s: ChatSession): string {
  return `${t("agent.turnsCount", { n: s.turns.length })} · ${new Date(s.updatedAt).toLocaleString(locale.value === "en" ? "en-US" : "zh-CN")}`;
}

function formatArgs(args: unknown): string {
  if (args === undefined || args === null) return "";
  try {
    return typeof args === "string" ? args : JSON.stringify(args, null, 2);
  } catch {
    return String(args);
  }
}

async function approveTool(id: string, approved: boolean) {
  const item = approvals.value.find((a) => a.id === id);
  if (!item || item.decision) return;
  try {
    await api.agentApproveTool(id, approved);
    if (!item.decision) item.decision = approved ? "approved" : "denied";
  } catch (e) {
    store.notify(errText(e), "err");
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
      <div class="ai-collapsed-label">{{ t("agent.title") }}</div>
    </template>

    <template v-else>
      <div class="ai-head">
        <span class="ai-title">
          <span class="pulse" aria-hidden="true"></span>
          <span>{{ t("agent.title") }}</span>
        </span>
        <span v-if="!store.settings.agent.api_key" class="pill warn">{{ t("agent.noKeyPill") }}</span>
        <span class="spacer"></span>
        <button class="icon-btn" type="button" :title="t('agent.modelSettings')" :aria-label="t('agent.modelSettings')" @click="gotoSettings">
          <span aria-hidden="true">⚙</span>
        </button>
        <button class="icon-btn" type="button" :title="t('agent.newChat')" :aria-label="t('agent.newChat')" :disabled="sending" @click="startNewChat">
          <span aria-hidden="true">＋</span>
        </button>
        <div ref="histRef" class="chip-dd">
          <button
            class="icon-btn"
            type="button"
            :title="t('agent.history')"
            :aria-label="t('agent.history')"
            :aria-expanded="histOpen"
            aria-haspopup="menu"
            :disabled="sending"
            @click="toggleHistory"
          >
            <span aria-hidden="true">◷</span>
          </button>
          <div v-if="histOpen" class="chip-menu hist-menu" role="menu">
            <div class="chip-menu-title">{{ t("agent.history") }}</div>
            <div v-if="!sortedSessions.length" class="chip-empty">{{ t("agent.historyEmpty") }}</div>
            <div v-for="s in sortedSessions" :key="s.id" class="hist-item" :class="{ active: s.id === activeId }">
              <button type="button" class="hist-open" role="menuitem" @click="openSession(s.id)">
                <span class="ellipsis hist-title">{{ s.title || t("agent.untitled") }}</span>
                <span class="hist-meta">{{ sessionMeta(s) }}</span>
              </button>
              <button
                type="button"
                class="hist-del"
                :title="t('agent.historyDelete')"
                :aria-label="t('agent.historyDelete')"
                @click.stop="removeSession(s.id)"
              >
                ×
              </button>
            </div>
          </div>
        </div>
        <button class="icon-btn" type="button" :title="t('ai.collapse')" :aria-label="t('ai.collapse')" @click="emit('toggle')">
          <span aria-hidden="true">›</span>
        </button>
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
                <div v-if="approvals.length" class="approvals">
                  <div v-for="a in approvals" :key="a.id" class="approval-card">
                    <div class="approval-title">
                      <span class="pill warn">{{ t("agent.approvalTitle") }}</span>
                      <code>{{ a.name }}</code>
                    </div>
                    <JsonView v-if="a.arguments" :text="formatArgs(a.arguments)" />
                    <div v-if="a.decision === 'approved'" class="muted small">{{ t("agent.approved") }}</div>
                    <div v-else-if="a.decision === 'denied'" class="muted small">{{ t("agent.denied") }}</div>
                    <div v-else class="approval-actions">
                      <button class="btn xs primary" type="button" @click="approveTool(a.id, true)">{{ t("agent.approve") }}</button>
                      <button class="btn xs danger" type="button" @click="approveTool(a.id, false)">{{ t("agent.reject") }}</button>
                    </div>
                  </div>
                </div>
                <div v-if="liveEvents.length" class="live-events">
                  <div v-for="(ev, i) in liveEvents.filter((x) => x.type === 'tool_call').slice(-6)" :key="i" class="live-tool">
                    <span class="pill info">{{ t("agent.callingTool") }}</span>
                    <code>{{ ev.name }}</code>
                    <JsonView v-if="ev.arguments" :text="formatArgs(ev.arguments)" />
                  </div>
                </div>
                <div v-if="liveText" class="live-text"><MarkdownView :source="liveText" /></div>
                <div class="thinking"><span class="spinner"></span>{{ t("agent.thinking") }}</div>
              </div>
              <template v-else>
                <div v-if="turn.content" class="md-text"><MarkdownView :source="turn.content" /></div>
                <div v-if="turn.steps && turn.steps.length" class="steps">
                  <details v-for="(s, i) in turn.steps" :key="i" class="step" :open="!s.ok">
                    <summary>
                      <span class="pill" :class="s.ok ? 'ok' : 'err'">{{ s.ok ? t("agent.stepOk") : t("agent.stepFail") }}</span>
                      <code>{{ s.name }}</code>
                    </summary>
                    <div class="step-detail">
                      <div class="muted small">{{ t("agent.params") }}</div>
                      <JsonView :text="formatArgs(s.arguments)" />
                      <div class="muted small">{{ t("agent.result") }}</div>
                      <JsonView :text="s.result" />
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
        <div class="composer-box">
          <div
            class="composer-resize"
            role="separator"
            aria-orientation="horizontal"
            :title="t('agent.resizeTip')"
            :aria-label="t('agent.resizeTip')"
            @pointerdown.prevent="onComposerResize"
            @dblclick="resetComposerHeight"
          ></div>
          <textarea
            v-model="input"
            class="composer-input"
            :style="{ height: `${composerHeight}px` }"
            :placeholder="t('agent.placeholder')"
            :disabled="sending"
            @keydown="onKeydown"
          ></textarea>
          <div class="composer-bar">
            <div ref="modelRef" class="chip-dd">
              <button
                type="button"
                class="chip"
                :class="{ open: modelOpen }"
                :title="t('agent.modelTip')"
                :aria-expanded="modelOpen"
                aria-haspopup="menu"
                @click="toggleModelMenu"
              >
                <span class="chip-label ellipsis">{{ currentModel }}</span>
                <span class="caret" aria-hidden="true">▾</span>
              </button>
              <div v-if="modelOpen" class="chip-menu" role="menu">
                <div class="chip-menu-title">{{ t("agent.modelMenuTitle") }}</div>
                <template v-if="models.length">
                  <button
                    v-for="m in models"
                    :key="m"
                    type="button"
                    role="menuitem"
                    class="chip-opt"
                    :class="{ active: m === store.settings.agent.model }"
                    @click="pickModel(m)"
                  >
                    <span class="ellipsis">{{ m }}</span>
                    <span v-if="m === store.settings.agent.model" class="tick" aria-hidden="true">✓</span>
                  </button>
                </template>
                <div v-else class="chip-empty">
                  {{ store.settings.agent.api_key ? t("agent.modelsEmptyHint") : t("agent.modelsNeedKey") }}
                </div>
                <div class="chip-sep"></div>
                <button type="button" role="menuitem" class="chip-opt" :disabled="refreshingModels" @click="refreshModels()">
                  {{ refreshingModels ? t("agent.refreshingModels") : t("agent.refreshModels") }}
                </button>
                <button type="button" role="menuitem" class="chip-opt" @click="openSettingsFromMenu">
                  {{ t("agent.customModel") }}
                </button>
              </div>
            </div>
            <div ref="effortRef" class="chip-dd">
              <button
                type="button"
                class="chip"
                :class="{ open: effortOpen }"
                :title="t('agent.effortTip')"
                :aria-expanded="effortOpen"
                aria-haspopup="menu"
                @click="toggleEffortMenu"
              >
                <span>{{ t("agent.effortPrefix") }} · {{ effortLabel(currentEffort) }}</span>
                <span class="caret" aria-hidden="true">▾</span>
              </button>
              <div v-if="effortOpen" class="chip-menu" role="menu">
                <button
                  v-for="e in EFFORTS"
                  :key="e"
                  type="button"
                  role="menuitem"
                  class="chip-opt"
                  :class="{ active: e === currentEffort }"
                  @click="pickEffort(e)"
                >
                  <span>{{ effortLabel(e) }}</span>
                  <span v-if="e === currentEffort" class="tick" aria-hidden="true">✓</span>
                </button>
              </div>
            </div>
            <span class="spacer"></span>
            <button
              type="button"
              class="send-circle"
              :class="{ sending }"
              :disabled="sending || !input.trim()"
              :title="sending ? t('agent.generating') : t('agent.send')"
              :aria-label="sending ? t('agent.generating') : t('agent.send')"
              @click="send()"
            >
              <span v-if="sending" class="spinner"></span>
              <svg v-else class="send-plane" viewBox="0 0 24 24" width="16" height="16" fill="currentColor" aria-hidden="true">
                <path
                  d="M3.478 2.404a.75.75 0 0 0-.926.941l2.432 7.905H13.5a.75.75 0 0 1 0 1.5H4.984l-2.432 7.905a.75.75 0 0 0 .926.94 60.519 60.519 0 0 0 18.445-8.986.75.75 0 0 0 0-1.218A60.517 60.517 0 0 0 3.478 2.404Z"
                />
              </svg>
            </button>
          </div>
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
.ai-head .pill {
  min-width: 0;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}
.ai-title {
  flex: none;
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
}
.composer-box {
  display: flex;
  flex-direction: column;
  border: 1px solid var(--border-strong);
  border-radius: 12px;
  background: var(--input-bg);
  transition: border-color 0.12s, box-shadow 0.12s;
}
.composer-box:focus-within {
  border-color: var(--primary);
  box-shadow: 0 0 0 2px var(--focus-ring);
}
.composer-resize {
  flex: none;
  height: 10px;
  display: flex;
  align-items: center;
  justify-content: center;
  cursor: ns-resize;
  touch-action: none;
}
.composer-resize::before {
  content: "";
  width: 36px;
  height: 4px;
  border-radius: 99px;
  background: var(--border-strong);
  transition: background 0.12s, width 0.12s;
}
.composer-resize:hover::before {
  width: 48px;
  background: var(--primary);
}
.composer-input {
  width: 100%;
  min-height: 72px;
  max-height: 420px;
  border: none;
  outline: none;
  resize: none;
  background: transparent;
  color: var(--text);
  padding: 2px 12px 4px;
  font-size: 13.5px;
  line-height: 1.6;
  font-family: inherit;
}
.composer-bar {
  display: flex;
  align-items: center;
  gap: 6px;
  min-width: 0;
  padding: 4px 8px 8px 9px;
}
.chip-dd {
  position: relative;
  flex: 0 1 auto;
  min-width: 0;
}
.chip {
  display: inline-flex;
  align-items: center;
  gap: 4px;
  height: 26px;
  max-width: 100%;
  padding: 0 9px;
  border: 1px solid var(--border);
  border-radius: 999px;
  background: var(--panel);
  color: var(--text-2);
  font-family: inherit;
  font-size: 12px;
  cursor: pointer;
  white-space: nowrap;
  transition: border-color 0.12s, color 0.12s, background 0.12s;
}
.chip:hover,
.chip.open {
  border-color: var(--primary);
  color: var(--primary);
  background: var(--primary-soft);
}
.chip-label {
  min-width: 0;
  max-width: 132px;
}
.caret {
  flex: none;
  font-size: 10px;
  color: var(--muted);
}
.chip:hover .caret,
.chip.open .caret {
  color: inherit;
}
.chip-menu {
  position: absolute;
  bottom: calc(100% + 6px);
  left: 0;
  z-index: 70;
  min-width: 172px;
  max-width: 264px;
  max-height: 280px;
  overflow: auto;
  padding: 4px;
  display: flex;
  flex-direction: column;
  gap: 2px;
  background: var(--panel);
  border: 1px solid var(--border-strong);
  border-radius: 8px;
  box-shadow: 0 8px 24px var(--modal-shadow);
}
.chip-empty {
  padding: 6px 9px;
  max-width: 220px;
  font-size: 12px;
  line-height: 1.6;
  color: var(--muted);
  white-space: normal;
}
.chip-opt:disabled {
  opacity: 0.55;
  cursor: default;
}
.chip-menu-title {
  padding: 5px 9px 3px;
  font-size: 11.5px;
  color: var(--muted);
}
.chip-opt {
  display: flex;
  align-items: center;
  gap: 8px;
  padding: 6px 9px;
  border: none;
  border-radius: 6px;
  background: transparent;
  color: var(--text);
  font-family: inherit;
  font-size: 13px;
  text-align: left;
  cursor: pointer;
  white-space: nowrap;
}
.chip-opt > .ellipsis {
  flex: 1;
  min-width: 0;
}
.chip-opt:hover {
  background: var(--row-hover);
}
.chip-opt.active {
  color: var(--primary);
  font-weight: 600;
}
.tick {
  margin-left: auto;
  font-size: 11px;
  color: var(--primary);
}
.chip-sep {
  height: 1px;
  margin: 3px 4px;
  background: var(--border);
}
.send-circle {
  flex: none;
  width: 30px;
  height: 30px;
  display: inline-flex;
  align-items: center;
  justify-content: center;
  border: 1px solid transparent;
  border-radius: 50%;
  background: var(--primary);
  color: #fff;
  cursor: pointer;
  transition: background 0.12s, color 0.12s, filter 0.12s;
}
.send-circle:hover:not(:disabled) {
  filter: brightness(1.08);
}
.send-circle:disabled {
  background: var(--seg-bg);
  color: var(--muted);
  border-color: var(--border);
  cursor: not-allowed;
}
.send-circle.sending:disabled {
  background: var(--primary);
  color: #fff;
  border-color: transparent;
}
.send-plane {
  display: block;
  /* 纸飞机图标原朝右，逆时针旋转 90° 让尖端朝上 */
  transform: rotate(-90deg);
}
.send-circle .spinner {
  width: 14px;
  height: 14px;
  border: 2px solid rgba(255, 255, 255, 0.35);
  border-top-color: #fff;
  border-radius: 50%;
  animation: spin 0.8s linear infinite;
}
.approvals {
  display: flex;
  flex-direction: column;
  gap: 8px;
  margin-bottom: 8px;
}
.approval-card {
  border: 1px solid var(--border);
  border-radius: 8px;
  padding: 8px 10px;
  background: var(--surface);
}
.approval-title {
  display: flex;
  align-items: center;
  gap: 6px;
  margin-bottom: 6px;
}
.approval-card pre {
  margin: 0 0 6px;
  font-size: 11px;
  max-height: 120px;
  overflow: auto;
  white-space: pre-wrap;
  word-break: break-all;
}
.approval-actions {
  display: flex;
  gap: 6px;
}

/* 助手回复 Markdown 排版：表格、代码块与列表在 420px 侧栏内可横向滚动，不撑破气泡 */
.md-text {
  font-size: 13.5px;
  line-height: 1.7;
  word-break: break-word;
}
.md-text :deep(.md-view > :first-child),
.live-text :deep(.md-view > :first-child) {
  margin-top: 0;
}
.md-text :deep(.md-view > :last-child),
.live-text :deep(.md-view > :last-child) {
  margin-bottom: 0;
}
.md-text :deep(p),
.live-text :deep(p) {
  margin: 0 0 8px;
}
.md-text :deep(ul),
.md-text :deep(ol),
.live-text :deep(ul),
.live-text :deep(ol) {
  margin: 0 0 8px;
  padding-left: 20px;
}
.md-text :deep(h1),
.md-text :deep(h2),
.md-text :deep(h3),
.md-text :deep(h4),
.live-text :deep(h1),
.live-text :deep(h2),
.live-text :deep(h3),
.live-text :deep(h4) {
  margin: 10px 0 6px;
  font-size: 13.5px;
  font-weight: 650;
}
.md-text :deep(code),
.live-text :deep(code) {
  font-family: var(--mono);
  font-size: 12.5px;
  background: var(--inline-code-bg);
  color: var(--inline-code-text);
  padding: 1px 4px;
  border-radius: 4px;
}
.md-text :deep(pre),
.live-text :deep(pre) {
  margin: 6px 0 8px;
  padding: 8px 10px;
  border-radius: 6px;
  background: var(--code-bg);
  border: 1px solid var(--border);
  overflow: auto;
  max-height: 260px;
}
.md-text :deep(pre code),
.live-text :deep(pre code) {
  background: transparent;
  padding: 0;
  color: var(--text);
  white-space: pre;
}
.md-text :deep(table),
.live-text :deep(table) {
  border-collapse: collapse;
  margin: 6px 0 8px;
  font-size: 12.5px;
  display: block;
  max-width: 100%;
  overflow-x: auto;
}
.md-text :deep(th),
.md-text :deep(td),
.live-text :deep(th),
.live-text :deep(td) {
  border: 1px solid var(--border);
  padding: 4px 7px;
  text-align: left;
  vertical-align: top;
}
.md-text :deep(th),
.live-text :deep(th) {
  background: var(--code-bg);
  font-weight: 600;
}
.md-text :deep(a),
.live-text :deep(a) {
  color: var(--primary);
  text-decoration: underline;
  word-break: break-all;
}
.md-text :deep(blockquote),
.live-text :deep(blockquote) {
  margin: 6px 0 8px;
  padding: 2px 10px;
  border-left: 3px solid var(--border-strong);
  color: var(--text-2);
}
.md-text :deep(hr),
.live-text :deep(hr) {
  border: 0;
  border-top: 1px solid var(--border);
  margin: 10px 0;
}
.hist-menu {
  top: calc(100% + 6px);
  bottom: auto;
  right: 0;
  left: auto;
  width: 280px;
  max-height: 340px;
  overflow: auto;
}
.hist-item {
  display: flex;
  align-items: center;
  gap: 4px;
  padding: 2px 4px;
  border-radius: 6px;
}
.hist-item:hover,
.hist-item.active {
  background: var(--ghost-hover);
}
.hist-open {
  flex: 1;
  min-width: 0;
  display: flex;
  flex-direction: column;
  align-items: flex-start;
  gap: 1px;
  padding: 5px 6px;
  border: 0;
  background: transparent;
  color: var(--text);
  font-family: inherit;
  text-align: left;
  cursor: pointer;
}
.hist-title {
  max-width: 100%;
  font-size: 12.5px;
  font-weight: 550;
}
.hist-meta {
  font-size: 11px;
  color: var(--muted);
}
.hist-del {
  flex: none;
  width: 22px;
  height: 22px;
  border: 0;
  border-radius: 5px;
  background: transparent;
  color: var(--muted);
  font-size: 15px;
  line-height: 1;
  cursor: pointer;
}
.hist-del:hover {
  background: var(--danger-soft, rgba(239, 68, 68, 0.14));
  color: var(--danger);
}
.icon-btn:disabled {
  opacity: 0.45;
  cursor: not-allowed;
}
</style>
