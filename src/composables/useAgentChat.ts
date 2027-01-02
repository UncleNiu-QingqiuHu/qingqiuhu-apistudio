// 小青助理会话管理：本地持久化多段对话（新建、切换历史、删除），
// 只保存已完成的轮次（pending 中的流式回复不入库），最多保留 30 段会话、每段 200 轮，防止 localStorage 膨胀。

import { computed, ref } from "vue";
import type { AgentToolTrace } from "../types";

export interface ChatTurn {
  id: number;
  role: "user" | "assistant";
  content: string;
  steps?: AgentToolTrace[];
  error?: string;
  pending?: boolean;
}

export interface ChatSession {
  id: string;
  title: string;
  createdAt: number;
  updatedAt: number;
  turns: ChatTurn[];
}

const STORAGE_KEY = "apistudio.agentChats.v1";
const MAX_SESSIONS = 30;
const MAX_TURNS = 200;
const TITLE_MAX = 36;

let idSeq = 0;
let turnIdSeq = 0;
function nextId(prefix: string): string {
  idSeq += 1;
  return `${prefix}_${Date.now().toString(36)}_${idSeq}`;
}

function sanitizeTurns(raw: unknown): ChatTurn[] {
  if (!Array.isArray(raw)) return [];
  const out: ChatTurn[] = [];
  for (const item of raw) {
    if (!item || typeof item !== "object") continue;
    const t = item as Partial<ChatTurn>;
    if (t.role !== "user" && t.role !== "assistant") continue;
    if (typeof t.content !== "string") continue;
    if (t.pending) continue;
    out.push({
      id: typeof t.id === "number" ? t.id : Date.now() + ++turnIdSeq,
      role: t.role,
      content: t.content,
      steps: Array.isArray(t.steps) ? (t.steps as AgentToolTrace[]) : undefined,
      error: typeof t.error === "string" && t.error ? t.error : undefined,
    });
  }
  return out.slice(-MAX_TURNS);
}

function loadSessions(): ChatSession[] {
  try {
    const raw = JSON.parse(localStorage.getItem(STORAGE_KEY) || "[]") as unknown;
    if (!Array.isArray(raw)) return [];
    const out: ChatSession[] = [];
    for (const item of raw) {
      if (!item || typeof item !== "object") continue;
      const s = item as Partial<ChatSession>;
      if (typeof s.id !== "string" || !s.id) continue;
      const turns = sanitizeTurns(s.turns);
      if (!turns.length) continue;
      out.push({
        id: s.id,
        title: typeof s.title === "string" ? s.title : "",
        createdAt: typeof s.createdAt === "number" ? s.createdAt : Date.now(),
        updatedAt: typeof s.updatedAt === "number" ? s.updatedAt : Date.now(),
        turns,
      });
    }
    return out.sort((a, b) => b.updatedAt - a.updatedAt).slice(0, MAX_SESSIONS);
  } catch {
    return [];
  }
}

function titleFromTurns(turns: ChatTurn[]): string {
  const first = turns.find((t) => t.role === "user" && t.content.trim());
  if (!first) return "";
  const text = first.content.replace(/\s+/g, " ").trim();
  return text.length > TITLE_MAX ? `${text.slice(0, TITLE_MAX)}…` : text;
}

export function useAgentChat() {
  const sessions = ref<ChatSession[]>(loadSessions());
  const activeId = ref(sessions.value[0]?.id ?? "");
  const turns = ref<ChatTurn[]>(
    sessions.value[0] ? sanitizeTurns(sessions.value[0].turns) : [],
  );

  const sortedSessions = computed(() => [...sessions.value].sort((a, b) => b.updatedAt - a.updatedAt));

  function saveToStorage() {
    try {
      localStorage.setItem(STORAGE_KEY, JSON.stringify(sessions.value.slice(0, MAX_SESSIONS)));
    } catch {
      /* 本地存储不可用或超限时只影响下次启动回显，不影响当前会话 */
    }
  }

  /** 把当前轮次写回会话列表并落盘；只保存已完成（非 pending）的轮次。 */
  function persist() {
    const clean = turns.value.filter((t) => !t.pending);
    if (!clean.length) {
      if (activeId.value) {
        sessions.value = sessions.value.filter((s) => s.id !== activeId.value);
        activeId.value = "";
        saveToStorage();
      }
      return;
    }
    const now = Date.now();
    let session = sessions.value.find((s) => s.id === activeId.value);
    if (!session) {
      session = { id: nextId("chat"), title: titleFromTurns(clean), createdAt: now, updatedAt: now, turns: [] };
      sessions.value = [session, ...sessions.value].slice(0, MAX_SESSIONS);
      activeId.value = session.id;
    }
    session.title = titleFromTurns(clean) || session.title;
    session.updatedAt = now;
    session.turns = clean.slice(-MAX_TURNS);
    saveToStorage();
  }

  function newChat() {
    activeId.value = "";
    turns.value = [];
  }

  function selectChat(id: string) {
    const session = sessions.value.find((s) => s.id === id);
    if (!session) return;
    activeId.value = session.id;
    turns.value = sanitizeTurns(session.turns);
  }

  function deleteSession(id: string) {
    sessions.value = sessions.value.filter((s) => s.id !== id);
    if (activeId.value === id) newChat();
    saveToStorage();
  }

  return { sessions, sortedSessions, activeId, turns, persist, newChat, selectChat, deleteSession };
}
