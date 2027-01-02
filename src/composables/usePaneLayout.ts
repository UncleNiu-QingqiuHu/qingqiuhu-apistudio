// 三栏布局尺寸与拖拽：左侧接口树宽度、右侧小青助理宽度、导航栏折叠状态，
// 统一管理 localStorage 持久化与视口下限约束，避免 App.vue 继续堆积布局细节。

import { type InjectionKey, ref } from "vue";

const RAIL_KEY = "apistudio.railCollapsed";
const AI_WIDTH_KEY = "apistudio.aiWidth";
const SIDEBAR_KEY = "apistudio.sidebarWidth";
const AI_WIDTH_DEFAULT = 420;
const AI_WIDTH_MIN = 320;
const AI_WIDTH_MAX = 680;
const AI_MAIN_MIN = 420;
export const RAIL_WIDTH = 92;
export const RAIL_WIDTH_COLLAPSED = 56;
const SIDEBAR_WIDTH_DEFAULT = 304;
const SIDEBAR_WIDTH_MIN = 220;
const SIDEBAR_WIDTH_MAX = 560;

export function usePaneLayout() {
  const railCollapsed = ref(readRailCollapsed());
  const aiOpen = ref(false);
  const aiWidth = ref(readAiWidth());
  const aiDragging = ref(false);
  const sidebarWidth = ref(readSidebarWidth());
  const sideDragging = ref(false);

  function clampAiWidth(value: number): number {
    const rail = railCollapsed.value ? RAIL_WIDTH_COLLAPSED : RAIL_WIDTH;
    const viewportMax = Math.max(AI_WIDTH_MIN, window.innerWidth - rail - sidebarWidth.value - AI_MAIN_MIN);
    return Math.min(Math.min(AI_WIDTH_MAX, viewportMax), Math.max(AI_WIDTH_MIN, Math.round(value)));
  }

  function clampSidebarWidth(value: number): number {
    const rail = railCollapsed.value ? RAIL_WIDTH_COLLAPSED : RAIL_WIDTH;
    const ai = aiOpen.value ? aiWidth.value : 46;
    const viewportMax = Math.max(SIDEBAR_WIDTH_MIN, window.innerWidth - rail - ai - AI_MAIN_MIN);
    return Math.min(Math.min(SIDEBAR_WIDTH_MAX, viewportMax), Math.max(SIDEBAR_WIDTH_MIN, Math.round(value)));
  }

  function readSidebarWidth(): number {
    try {
      const raw = localStorage.getItem(SIDEBAR_KEY);
      const n = raw ? Number(raw) : NaN;
      return Number.isFinite(n) ? clampSidebarWidth(n) : clampSidebarWidth(SIDEBAR_WIDTH_DEFAULT);
    } catch {
      return SIDEBAR_WIDTH_DEFAULT;
    }
  }

  function readAiWidth(): number {
    try {
      const raw = localStorage.getItem(AI_WIDTH_KEY);
      const n = raw ? Number(raw) : NaN;
      return Number.isFinite(n) ? clampAiWidth(n) : AI_WIDTH_DEFAULT;
    } catch {
      return AI_WIDTH_DEFAULT;
    }
  }

  function readRailCollapsed(): boolean {
    try {
      return localStorage.getItem(RAIL_KEY) === "1";
    } catch {
      return false;
    }
  }

  function toggleRail() {
    railCollapsed.value = !railCollapsed.value;
    try {
      localStorage.setItem(RAIL_KEY, railCollapsed.value ? "1" : "0");
    } catch {
      /* 存储不可用只影响下次是否记住折叠状态 */
    }
  }

  function toggleAi() {
    if (!aiOpen.value) aiWidth.value = clampAiWidth(aiWidth.value);
    aiOpen.value = !aiOpen.value;
  }

  /** 拖动侧栏右侧分隔条调整接口树宽度：向右拖变宽，松手后写入本地存储。 */
  function startSideResize(e: PointerEvent) {
    if (e.button !== 0) return;
    e.preventDefault();
    const startX = e.clientX;
    const startW = sidebarWidth.value;
    sideDragging.value = true;
    document.body.classList.add("col-resizing");
    const onMove = (ev: PointerEvent) => {
      sidebarWidth.value = clampSidebarWidth(startW + (ev.clientX - startX));
    };
    const onUp = () => {
      sideDragging.value = false;
      document.body.classList.remove("col-resizing");
      window.removeEventListener("pointermove", onMove);
      window.removeEventListener("pointerup", onUp);
      window.removeEventListener("pointercancel", onUp);
      try {
        localStorage.setItem(SIDEBAR_KEY, String(sidebarWidth.value));
      } catch {
        /* 存储不可用只影响下次是否记住宽度 */
      }
    };
    window.addEventListener("pointermove", onMove);
    window.addEventListener("pointerup", onUp);
    window.addEventListener("pointercancel", onUp);
  }

  function resetSidebarWidth() {
    sidebarWidth.value = clampSidebarWidth(SIDEBAR_WIDTH_DEFAULT);
    try {
      localStorage.setItem(SIDEBAR_KEY, String(sidebarWidth.value));
    } catch {
      /* 同上 */
    }
  }

  /** 拖动分隔条调整右栏宽度：向左拖变宽，松手后写入本地存储。 */
  function startAiResize(e: PointerEvent) {
    if (e.button !== 0) return;
    e.preventDefault();
    const startX = e.clientX;
    const startW = aiWidth.value;
    aiDragging.value = true;
    document.body.classList.add("col-resizing");
    const onMove = (ev: PointerEvent) => {
      aiWidth.value = clampAiWidth(startW + (startX - ev.clientX));
    };
    const onUp = () => {
      aiDragging.value = false;
      document.body.classList.remove("col-resizing");
      window.removeEventListener("pointermove", onMove);
      window.removeEventListener("pointerup", onUp);
      window.removeEventListener("pointercancel", onUp);
      try {
        localStorage.setItem(AI_WIDTH_KEY, String(aiWidth.value));
      } catch {
        /* 存储不可用只影响下次是否记住宽度 */
      }
    };
    window.addEventListener("pointermove", onMove);
    window.addEventListener("pointerup", onUp);
    window.addEventListener("pointercancel", onUp);
  }

  function resetAiWidth() {
    aiWidth.value = clampAiWidth(AI_WIDTH_DEFAULT);
    try {
      localStorage.setItem(AI_WIDTH_KEY, String(aiWidth.value));
    } catch {
      /* 同上 */
    }
  }

  return {
    railCollapsed,
    aiOpen,
    aiWidth,
    aiDragging,
    sidebarWidth,
    sideDragging,
    clampAiWidth,
    clampSidebarWidth,
    toggleRail,
    toggleAi,
    startSideResize,
    resetSidebarWidth,
    startAiResize,
    resetAiWidth,
  };
}

export type PaneLayout = ReturnType<typeof usePaneLayout>;
export const paneLayoutKey: InjectionKey<PaneLayout> = Symbol("paneLayout");
