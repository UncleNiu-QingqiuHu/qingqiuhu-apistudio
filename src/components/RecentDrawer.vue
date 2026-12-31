<script setup lang="ts">
import { onMounted, onUnmounted } from "vue";
import { t } from "../i18n";
import type { HistoryItem } from "../types";
import { statusClass } from "../utils";

const props = defineProps<{ open: boolean; items: HistoryItem[] }>();
const emit = defineEmits<{
  "update:open": [value: boolean];
  open: [item: HistoryItem];
  history: [];
}>();

function close() {
  emit("update:open", false);
}

function pick(item: HistoryItem) {
  emit("open", item);
}

function formatTime(iso: string): string {
  return iso ? iso.replace("T", " ").slice(0, 19) : "";
}

function onKeydown(e: KeyboardEvent) {
  if (e.key === "Escape" && props.open) {
    e.stopPropagation();
    close();
  }
}

onMounted(() => document.addEventListener("keydown", onKeydown, true));
onUnmounted(() => document.removeEventListener("keydown", onKeydown, true));
</script>

<template>
  <Teleport to="body">
    <div v-if="open" class="rd-mask" data-recent @click.self="close">
      <aside class="rd-drawer" role="dialog" aria-modal="true" :aria-label="t('recent.menuTitle')">
        <div class="rd-head">
          <span class="rd-title">{{ t("recent.menuTitle") }}</span>
          <button type="button" class="rd-x" :title="t('common.close')" :aria-label="t('common.close')" @click="close">
            <svg viewBox="0 0 24 24" width="16" height="16" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" aria-hidden="true">
              <path d="M6 6l12 12M18 6 6 18" />
            </svg>
          </button>
        </div>

        <div class="rd-body">
          <div v-if="!items.length" class="rd-empty">{{ t("recent.empty") }}</div>
          <div v-else class="rd-list" role="menu" :aria-label="t('recent.menuTitle')">
            <button
              v-for="h in items"
              :key="h.id"
              class="rd-item"
              type="button"
              role="menuitem"
              :title="`${h.method} ${h.url}`"
              @click="pick(h)"
            >
              <span class="rd-top">
                <span class="method" :class="`m-${h.method}`">{{ h.method }}</span>
                <span class="rd-name ellipsis">{{ h.name || h.url }}</span>
              </span>
              <span class="rd-url ellipsis">{{ h.url }}</span>
              <span class="rd-meta">
                <span class="pill" :class="statusClass(h.status)">{{ h.status || "ERR" }}</span>
                <span class="muted small">{{ h.duration_ms }} ms</span>
                <span class="spacer"></span>
                <span class="muted small rd-time">{{ formatTime(h.created_at) }}</span>
              </span>
            </button>
          </div>
        </div>

        <div class="rd-foot">
          <span class="muted small">{{ t("recent.count", { n: items.length }) }}</span>
          <span class="spacer"></span>
          <button type="button" class="btn sm" @click="emit('history')">{{ t("recent.all") }}</button>
        </div>
      </aside>
    </div>
  </Teleport>
</template>

<style scoped>
.rd-mask {
  position: fixed;
  inset: 0;
  z-index: 230;
  display: flex;
  justify-content: flex-start;
  background: var(--modal-mask);
}
.rd-drawer {
  width: 460px;
  max-width: 94vw;
  height: 100%;
  display: flex;
  flex-direction: column;
  min-height: 0;
  background: var(--panel);
  border-right: 1px solid var(--border);
  box-shadow: 14px 0 42px var(--modal-shadow);
  animation: rd-slide-in 0.18s ease-out;
}
@keyframes rd-slide-in {
  from {
    transform: translateX(-24px);
    opacity: 0.6;
  }
  to {
    transform: translateX(0);
    opacity: 1;
  }
}
.rd-head {
  flex: none;
  display: flex;
  align-items: center;
  gap: 8px;
  height: 52px;
  padding: 0 14px 0 18px;
  border-bottom: 1px solid var(--border);
}
.rd-title {
  flex: 1;
  font-size: 15px;
  font-weight: 600;
}
.rd-x {
  flex: none;
  width: 28px;
  height: 28px;
  display: inline-flex;
  align-items: center;
  justify-content: center;
  border: none;
  border-radius: 6px;
  background: transparent;
  color: var(--muted);
  cursor: pointer;
}
.rd-x:hover {
  background: var(--ghost-hover);
  color: var(--text);
}
.rd-body {
  flex: 1;
  min-height: 0;
  overflow-y: auto;
  padding: 8px 10px;
}
.rd-list {
  display: flex;
  flex-direction: column;
  gap: 4px;
}
.rd-item {
  display: flex;
  flex-direction: column;
  gap: 4px;
  width: 100%;
  padding: 10px 12px;
  border: 1px solid transparent;
  border-radius: 8px;
  background: transparent;
  color: var(--text);
  text-align: left;
  cursor: pointer;
}
.rd-item:hover {
  background: var(--row-hover);
  border-color: var(--border);
}
.rd-top {
  display: flex;
  align-items: center;
  gap: 8px;
  min-width: 0;
}
.rd-name {
  flex: 1;
  min-width: 0;
  font-size: 13.5px;
  font-weight: 500;
}
.rd-url {
  font-family: var(--mono);
  font-size: 12px;
  color: var(--muted);
}
.rd-meta {
  display: flex;
  align-items: center;
  gap: 8px;
  margin-top: 2px;
}
.rd-time {
  white-space: nowrap;
}
.rd-empty {
  padding: 28px 12px;
  text-align: center;
  color: var(--muted);
  font-size: 13px;
}
.rd-foot {
  flex: none;
  display: flex;
  align-items: center;
  gap: 8px;
  padding: 10px 18px 14px;
  border-top: 1px solid var(--border);
}
</style>
