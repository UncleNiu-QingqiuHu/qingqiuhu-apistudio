<script setup lang="ts">
import { nextTick, onMounted, onUnmounted, ref, watch } from "vue";
import { t, type MessageKey } from "../i18n";
import { useAppStore } from "../stores/app";
import type { RequestTabState } from "../types";

const store = useAppStore();
const scroller = ref<HTMLElement | null>(null);
const menuRef = ref<HTMLElement | null>(null);

type TabMenuKey = "clone" | "close" | "closeAll" | "forceCloseAll" | "closeOthers" | "forceCloseOthers" | "saveAll";
const MENU_ITEMS: { key: TabMenuKey; labelKey: MessageKey }[] = [
  { key: "clone", labelKey: "tabctx.clone" },
  { key: "close", labelKey: "tabctx.close" },
  { key: "closeAll", labelKey: "tabctx.closeAll" },
  { key: "forceCloseAll", labelKey: "tabctx.forceCloseAll" },
  { key: "closeOthers", labelKey: "tabctx.closeOthers" },
  { key: "forceCloseOthers", labelKey: "tabctx.forceCloseOthers" },
  { key: "saveAll", labelKey: "tabctx.saveAll" },
];
const menu = ref<{ x: number; y: number; tabKey: string } | null>(null);

function openMenu(e: MouseEvent, tab: RequestTabState) {
  e.preventDefault();
  e.stopPropagation();
  const w = 208;
  const h = 276;
  menu.value = {
    x: Math.max(8, Math.min(e.clientX, window.innerWidth - w - 8)),
    y: Math.max(8, Math.min(e.clientY, window.innerHeight - h - 8)),
    tabKey: tab.key,
  };
  void nextTick(() => {
    const el = menuRef.value;
    if (!el || !menu.value) return;
    const rect = el.getBoundingClientRect();
    if (rect.bottom > window.innerHeight - 8) {
      menu.value.y = Math.max(8, window.innerHeight - rect.height - 8);
    }
    if (rect.right > window.innerWidth - 8) {
      menu.value.x = Math.max(8, window.innerWidth - rect.width - 8);
    }
  });
}

function closeMenu() {
  menu.value = null;
}

async function runAction(key: TabMenuKey) {
  const current = menu.value;
  if (!current) return;
  menu.value = null;
  const tabKey = current.tabKey;
  switch (key) {
    case "clone":
      store.cloneTab(tabKey);
      break;
    case "close":
      await store.closeTabGuarded(tabKey);
      break;
    case "closeAll":
      await store.closeAllTabs(false);
      break;
    case "forceCloseAll":
      await store.closeAllTabs(true);
      break;
    case "closeOthers":
      await store.closeOtherTabs(tabKey, false);
      break;
    case "forceCloseOthers":
      await store.closeOtherTabs(tabKey, true);
      break;
    case "saveAll":
      await store.saveAllTabs();
      break;
  }
}

function onDocPointerDown(e: PointerEvent) {
  if (!menu.value) return;
  const el = menuRef.value;
  if (el && !el.contains(e.target as Node)) closeMenu();
}

function onKeydown(e: KeyboardEvent) {
  if (e.key === "Escape" && menu.value) {
    e.stopPropagation();
    closeMenu();
  }
}

function onBlurOrResize() {
  if (menu.value) closeMenu();
}

onMounted(() => {
  document.addEventListener("pointerdown", onDocPointerDown, true);
  document.addEventListener("keydown", onKeydown, true);
  window.addEventListener("resize", onBlurOrResize);
  window.addEventListener("blur", onBlurOrResize);
});
onUnmounted(() => {
  document.removeEventListener("pointerdown", onDocPointerDown, true);
  document.removeEventListener("keydown", onKeydown, true);
  window.removeEventListener("resize", onBlurOrResize);
  window.removeEventListener("blur", onBlurOrResize);
});

function activate(tab: RequestTabState) {
  if (tab.key === store.activeTabKey) return;
  void store.activateTab(tab.key);
}

function close(tab: RequestTabState) {
  void store.closeTabGuarded(tab.key);
}

function onAuxClick(e: MouseEvent, tab: RequestTabState) {
  if (e.button === 1) {
    e.preventDefault();
    close(tab);
  }
}

function openNew() {
  if (!store.activeProject) {
    store.notify(t("store.needProject"), "err");
    return;
  }
  store.createTab({ name: t("app.newRequest") });
}

/** 竖向滚轮转横向滚动，标签较多时不必按住 Shift。 */
function onWheel(e: WheelEvent) {
  const el = scroller.value;
  if (!el) return;
  if (Math.abs(e.deltaY) > Math.abs(e.deltaX)) {
    el.scrollLeft += e.deltaY;
    e.preventDefault();
  }
}

/** 激活标签滚动到可见区域（不触发整页滚动）。 */
function revealActive() {
  const el = scroller.value;
  if (!el) return;
  const key = store.activeTabKey;
  const tabEl = el.querySelector<HTMLElement>(`[data-tab-key="${key}"]`);
  if (!tabEl) return;
  const left = tabEl.offsetLeft;
  const right = left + tabEl.offsetWidth;
  if (left < el.scrollLeft) el.scrollLeft = Math.max(0, left - 6);
  else if (right > el.scrollLeft + el.clientWidth) el.scrollLeft = right - el.clientWidth + 6;
}

watch(
  () => [store.activeTabKey, store.tabs.length],
  async () => {
    await nextTick();
    revealActive();
  },
);
</script>

<template>
  <div class="req-tabs">
    <div ref="scroller" class="rt-scroll" role="tablist" :aria-label="t('req.tabs.title')" @wheel="onWheel">
      <div
        v-for="tab in store.tabs"
        :key="tab.key"
        class="ttab"
        :class="{ active: tab.key === store.activeTabKey }"
        :data-tab-key="tab.key"
        role="tab"
        tabindex="0"
        :aria-selected="tab.key === store.activeTabKey"
        :title="tab.spec.url ? `${tab.spec.method} ${tab.spec.url}` : tab.name"
        @click="activate(tab)"
        @keydown.enter.prevent="activate(tab)"
        @auxclick="onAuxClick($event, tab)"
        @contextmenu.prevent="openMenu($event, tab)"
      >
        <span class="method" :class="`m-${tab.spec.method}`">{{ tab.spec.method }}</span>
        <span class="ttab-name ellipsis">{{ tab.name }}</span>
        <span v-if="tab.dirty" class="ttab-dirty" :title="t('req.unsaved')"></span>
        <button class="ttab-close" type="button" :title="t('req.tabs.close')" :aria-label="t('req.tabs.close')" @click.stop="close(tab)">
          ×
        </button>
      </div>
    </div>
    <button class="ttab-add" type="button" :title="t('req.tabs.new')" :aria-label="t('req.tabs.new')" @click="openNew">＋</button>
  </div>

  <Teleport to="body">
    <div
      v-if="menu"
      ref="menuRef"
      class="tab-ctx"
      role="menu"
      :style="{ left: `${menu.x}px`, top: `${menu.y}px` }"
      @contextmenu.prevent
    >
      <button
        v-for="item in MENU_ITEMS"
        :key="item.key"
        type="button"
        role="menuitem"
        class="tab-ctx-item"
        @click="runAction(item.key)"
      >
        {{ t(item.labelKey) }}
      </button>
    </div>
  </Teleport>
</template>

<style scoped>
.req-tabs {
  flex: none;
  display: flex;
  align-items: stretch;
  height: 42px;
  background: var(--tabbar-bg);
  border-bottom: 1px solid var(--border);
  min-width: 0;
}
.rt-scroll {
  display: flex;
  align-items: stretch;
  flex: 0 1 auto;
  min-width: 0;
  overflow-x: auto;
  overflow-y: hidden;
  scrollbar-width: none;
}
.rt-scroll::-webkit-scrollbar {
  display: none;
}
.ttab {
  position: relative;
  flex: none;
  display: flex;
  align-items: center;
  gap: 8px;
  min-width: 132px;
  max-width: 240px;
  padding: 0 8px 0 14px;
  border-right: 1px solid var(--border);
  color: var(--text-2);
  font-size: 13.5px;
  cursor: pointer;
  user-select: none;
  transition: background 0.12s, color 0.12s;
}
.ttab:hover {
  background: var(--ttab-hover);
  color: var(--text);
}
.ttab.active {
  background: var(--panel);
  color: var(--text);
  font-weight: 600;
  box-shadow: inset 0 2px 0 0 var(--primary);
}
.ttab.active::after {
  content: "";
  position: absolute;
  left: 0;
  right: 0;
  bottom: -1px;
  height: 1px;
  background: var(--panel);
}
.ttab .method {
  flex: none;
  width: 42px;
  font-size: 12px;
}
.ttab-name {
  flex: 1;
  min-width: 0;
}
.ttab-dirty {
  flex: none;
  width: 6px;
  height: 6px;
  border-radius: 50%;
  background: var(--warn);
}
.ttab-close {
  flex: none;
  width: 20px;
  height: 20px;
  display: inline-flex;
  align-items: center;
  justify-content: center;
  border: none;
  border-radius: 4px;
  background: transparent;
  color: var(--muted);
  font-size: 16px;
  line-height: 1;
  cursor: pointer;
  opacity: 0.7;
}
.ttab-close:hover {
  background: var(--ghost-hover);
  color: var(--text);
  opacity: 1;
}
.ttab-add {
  flex: none;
  width: 38px;
  border: none;
  background: transparent;
  color: var(--text-2);
  font-size: 17px;
  line-height: 1;
  cursor: pointer;
}
.ttab-add:hover {
  background: var(--ttab-hover);
  color: var(--primary);
}
.tab-ctx {
  position: fixed;
  z-index: 230;
  min-width: 196px;
  padding: 5px;
  display: flex;
  flex-direction: column;
  gap: 1px;
  background: var(--panel);
  border: 1px solid var(--border-strong);
  border-radius: 9px;
  box-shadow: 0 10px 30px var(--modal-shadow);
}
.tab-ctx-item {
  display: flex;
  align-items: center;
  width: 100%;
  padding: 8px 12px;
  border: none;
  border-radius: 6px;
  background: transparent;
  color: var(--text);
  font-family: inherit;
  font-size: 13.5px;
  text-align: left;
  cursor: pointer;
  white-space: nowrap;
}
.tab-ctx-item:hover {
  background: var(--row-hover);
}
</style>
