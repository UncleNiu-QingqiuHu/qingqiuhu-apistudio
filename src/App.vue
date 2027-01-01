<script setup lang="ts">
import { computed, nextTick, onMounted, onUnmounted, ref, watch } from "vue";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";
import { api } from "./api";
import { t, toggleLocale, locale, type MessageKey } from "./i18n";
import { emptySpec, errText, useAppStore } from "./stores/app";
import { theme, toggleTheme } from "./theme";
import { downloadPercent, initUpdater, updateStatus } from "./updater";
import type {
  ApiDoc,
  GlobalSearchResult,
  HistoryItem,
  RequestSpec,
  SearchApiHit,
  SearchFolderHit,
  SearchProjectHit,
  UpdatePhase,
  ViewKey,
  WorkspaceStatus,
} from "./types";
import FolderNode from "./components/FolderNode.vue";
import RequestTab from "./components/RequestTab.vue";
import RequestTabs from "./components/RequestTabs.vue";
import ApiContextMenu from "./components/ApiContextMenu.vue";
import FolderContextMenu from "./components/FolderContextMenu.vue";
import RecentDrawer from "./components/RecentDrawer.vue";
import ExportDialog from "./dialogs/ExportDialog.vue";
import SharedParamsDialog from "./dialogs/SharedParamsDialog.vue";
import ProjectEditDialog from "./dialogs/ProjectEditDialog.vue";
import ImportDialog from "./dialogs/ImportDialog.vue";
import AiPanel from "./components/AiPanel.vue";
import AboutView from "./views/AboutView.vue";
import ShareView from "./views/ShareView.vue";
import WorkspaceView from "./views/WorkspaceView.vue";
import DocsView from "./views/DocsView.vue";
import EnvironmentsView from "./views/EnvironmentsView.vue";
import FlowsView from "./views/FlowsView.vue";
import HistoryView from "./views/HistoryView.vue";
import LicenseView from "./views/LicenseView.vue";
import MockView from "./views/MockView.vue";
import QuickStartView from "./views/QuickStartView.vue";
import SettingsView from "./views/SettingsView.vue";
import TestsView from "./views/TestsView.vue";
import TrashView from "./views/TrashView.vue";

const store = useAppStore();
const importOpen = ref(false);
const exportOpen = ref(false);
const booted = ref(false);
// 左侧导航栏（接口调试 / 文档 / 协作…）可收起 / 展开，状态写入 localStorage 持久化
const RAIL_KEY = "apistudio.railCollapsed";
const railCollapsed = ref(readRailCollapsed());
// 右侧小青助理面板默认收起，点右侧竖条或标题栏按钮展开
const aiOpen = ref(false);
const aiWidth = ref(readAiWidth());
const aiDragging = ref(false);
// 关闭窗口询问弹窗：由 Rust 侧拦截关闭请求后推送 app:close-requested 触发
const closeDialog = ref(false);
const closeRemember = ref(true);
let unlistenClose: UnlistenFn | null = null;
// 接口树头部「+」新建面板（新建接口 / GraphQL / 目录 与 cURL、文件导入）
const newMenuOpen = ref(false);
const sideNewRef = ref<HTMLElement | null>(null);
const newAddRef = ref<HTMLElement | null>(null);
const newPanelPos = ref({ x: 0, y: 0 });
const newPanelStyle = computed(() => {
  const w = 392;
  const x = Math.max(8, Math.min(newPanelPos.value.x - 40, window.innerWidth - w - 8));
  const y = Math.max(8, Math.min(newPanelPos.value.y, window.innerHeight - 344));
  return { left: `${x}px`, top: `${y}px` };
});
// 根目录 cURL 导入弹窗
const curlOpen = ref(false);
const curlText = ref("");
const curlError = ref("");
const curlBusy = ref(false);
// 导航栏顶部「最近」右侧抽屉（最近使用的请求）
const recentOpen = ref(false);
const recentItems = computed(() => store.history.slice(0, 20));

const NAV: { key: ViewKey; labelKey: Parameters<typeof t>[0]; icon: string }[] = [
  { key: "workbench", labelKey: "nav.workbench", icon: "⚡" },
  { key: "docs", labelKey: "nav.docs", icon: "▤" },
  { key: "share", labelKey: "nav.share", icon: "↗" },
  { key: "workspace", labelKey: "nav.workspace", icon: "⑂" },
  { key: "tests", labelKey: "nav.tests", icon: "✓" },
  { key: "flows", labelKey: "nav.flows", icon: "⇉" },
  { key: "mock", labelKey: "nav.mock", icon: "◍" },
  { key: "environments", labelKey: "nav.environments", icon: "{}" },
  { key: "history", labelKey: "nav.history", icon: "◷" },
];

// 回收站 / 设置 / 关于 / 许可放在主区域底部状态栏右侧
const FOOT_NAV: { key: ViewKey; labelKey: Parameters<typeof t>[0]; icon: string }[] = [
  { key: "trash", labelKey: "nav.trash", icon: "" },
  { key: "settings", labelKey: "nav.settings", icon: "⚙" },
  { key: "about", labelKey: "nav.about", icon: "ⓘ" },
  { key: "license", labelKey: "nav.license", icon: "§" },
];

const AI_WIDTH_KEY = "apistudio.aiWidth";
const AI_WIDTH_DEFAULT = 420;
const AI_WIDTH_MIN = 320;
const AI_WIDTH_MAX = 680;
const AI_MAIN_MIN = 420;
const RAIL_WIDTH = 92;
const RAIL_WIDTH_COLLAPSED = 56;
// 接口树侧栏宽度支持用户拖拉调整，宽度写入 localStorage 持久化（双击分隔条复位）
const SIDEBAR_KEY = "apistudio.sidebarWidth";
const SIDEBAR_WIDTH_DEFAULT = 304;
const SIDEBAR_WIDTH_MIN = 220;
const SIDEBAR_WIDTH_MAX = 560;
const sidebarWidth = ref(readSidebarWidth());
const sideDragging = ref(false);
// 置顶示例接口分组默认展开
const examplesOpen = ref(true);
// 接口树搜索：关键字（名称 / URL / 描述）与接口状态筛选，搜索时目录只保留命中路径并强制展开
const searchText = ref("");
const searchStatus = ref("");
const SEARCH_STATUSES = ["developing", "done", "modify", "deprecated"] as const;
const searching = computed(() => searchText.value.trim() !== "" || searchStatus.value !== "");
// 状态筛选下拉：自绘弹层替代原生 select，选项带状态圆点
const searchFilterOpen = ref(false);
const searchFilterRef = ref<HTMLElement | null>(null);
const searchStatusOptions = computed(() => [
  { value: "", label: t("side.searchAll") },
  ...SEARCH_STATUSES.map((s) => ({ value: s as string, label: statusLabel(s) })),
]);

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

// 置顶示例接口：目录来自后端的 examples_info，再从对应项目的树快照里取出目录与接口
const examplesFolder = computed(() => {
  const ex = store.examples;
  if (!ex) return null;
  const tree = store.trees[ex.project_id];
  const folders = ex.project_id === store.activeProjectId ? store.folders : (tree?.folders ?? []);
  return folders.find((f) => f.id === ex.folder_id) ?? null;
});
const examplesApis = computed(() => {
  const ex = store.examples;
  if (!ex) return [];
  const tree = store.trees[ex.project_id];
  const apis = ex.project_id === store.activeProjectId ? store.apis : (tree?.apis ?? []);
  return apis.filter((a) => a.folder_id === ex.folder_id);
});

/** 置顶示例分组右键：与普通目录共用同一套 FolderContextMenu。 */
function openExamplesMenu(e: MouseEvent) {
  if (!examplesFolder.value) return;
  store.openFolderMenu(examplesFolder.value, e.clientX, e.clientY);
}

/** 当前项目的目录清单：示例目录已置顶展示，从项目树里剔除以免重复。 */
const currentFolders = computed(() => {
  const ex = store.examples;
  return store.folders.filter((f) => !(ex && ex.project_id === store.activeProjectId && f.id === ex.folder_id));
});
const rootFolders = computed(() => currentFolders.value.filter((f) => f.parent_id === 0));
const rootApis = computed(() => store.apis.filter((a) => a.folder_id === 0));

function statusLabel(status: string): string {
  return t(`req.status.${status}` as MessageKey);
}
function pickSearchStatus(value: string) {
  searchFilterOpen.value = false;
  searchStatus.value = value;
}
function apiMatches(apiDoc: ApiDoc): boolean {
  const st = searchStatus.value;
  if (st && (apiDoc.status || "developing") !== st) return false;
  const kw = searchText.value.trim().toLowerCase();
  if (!kw) return true;
  return [apiDoc.name, apiDoc.url, apiDoc.description, apiDoc.method].some((v) => (v || "").toLowerCase().includes(kw));
}
const visibleExamples = computed(() => (searching.value ? examplesApis.value.filter(apiMatches) : examplesApis.value));
const matchedApis = computed(() => (searching.value ? store.apis.filter(apiMatches) : store.apis));
const visibleFolders = computed(() => {
  if (!searching.value) return currentFolders.value;
  const keep = new Set<number>();
  for (const a of matchedApis.value) {
    let fid = a.folder_id;
    while (fid) {
      if (keep.has(fid)) break;
      keep.add(fid);
      fid = currentFolders.value.find((f) => f.id === fid)?.parent_id ?? 0;
    }
  }
  return currentFolders.value.filter((f) => keep.has(f.id));
});
const visibleRootFolders = computed(() => visibleFolders.value.filter((f) => f.parent_id === 0));
const visibleRootApis = computed(() => matchedApis.value.filter((a) => a.folder_id === 0));
const searchEmpty = computed(() => searching.value && matchedApis.value.length === 0 && visibleExamples.value.length === 0);

// 全局搜索：关键字非空时跨全部项目匹配项目 / 目录 / 接口，结果分三组展示，支持方向键选择与回车打开
const globalResult = ref<GlobalSearchResult | null>(null);
const globalLoading = ref(false);
const globalError = ref("");
const activeHitIndex = ref(0);
// 点击目录命中后用于定位展开的目录链（根到目标），数秒后自动清除恢复可折叠
const revealFolderIds = ref<number[]>([]);
let revealTimer: number | undefined;
let searchTimer: number | undefined;
let searchSeq = 0;

const globalKeyword = computed(() => searchText.value.trim());
const globalSearching = computed(() => globalKeyword.value !== "");
// 结果面板挂在顶栏搜索框下方：点外部或清空关键字时收起，聚焦输入框时重新展开
const resultsOpen = ref(false);
const topSearchRef = ref<HTMLElement | null>(null);
const searchPopStyle = ref<{ left: string; top: string; width: string }>({ left: "0px", top: "0px", width: "360px" });

function updateSearchPopPos() {
  const el = topSearchRef.value;
  if (!el) return;
  const r = el.getBoundingClientRect();
  searchPopStyle.value = {
    left: `${Math.round(r.left)}px`,
    top: `${Math.round(r.bottom + 6)}px`,
    width: `${Math.max(360, Math.round(r.width))}px`,
  };
}

function onSearchFocus() {
  if (globalKeyword.value) {
    resultsOpen.value = true;
    updateSearchPopPos();
  }
}

function onSearchInput() {
  if (globalKeyword.value) {
    resultsOpen.value = true;
    updateSearchPopPos();
  }
}

function onWindowScrollCapture() {
  if (globalSearching.value && resultsOpen.value) updateSearchPopPos();
}

type FlatHit =
  | { kind: "project"; hit: SearchProjectHit }
  | { kind: "folder"; hit: SearchFolderHit }
  | { kind: "api"; hit: SearchApiHit };

const flatHits = computed<FlatHit[]>(() => {
  const r = globalResult.value;
  if (!r) return [];
  return [
    ...r.projects.map((hit) => ({ kind: "project" as const, hit })),
    ...r.folders.map((hit) => ({ kind: "folder" as const, hit })),
    ...r.apis.map((hit) => ({ kind: "api" as const, hit })),
  ];
});
const folderHitBase = computed(() => globalResult.value?.projects.length ?? 0);
const apiHitBase = computed(() => folderHitBase.value + (globalResult.value?.folders.length ?? 0));

/** 把命中文本按关键字词项切分，供模板用 <mark> 高亮（不使用 v-html，避免引入转义风险）。 */
function highlightParts(text: string): { text: string; hit: boolean }[] {
  const kw = globalKeyword.value.toLowerCase();
  if (!text || !kw) return [{ text: text || "", hit: false }];
  const tokens = kw
    .split(/\s+/)
    .filter(Boolean)
    .map((tok) => tok.replace(/[.*+?^${}()|[\]\\]/g, "\\$&"));
  if (!tokens.length) return [{ text, hit: false }];
  const re = new RegExp(tokens.join("|"), "gi");
  const parts: { text: string; hit: boolean }[] = [];
  let last = 0;
  for (const m of text.matchAll(re)) {
    const idx = m.index ?? 0;
    if (idx > last) parts.push({ text: text.slice(last, idx), hit: false });
    parts.push({ text: m[0], hit: true });
    last = idx + m[0].length;
  }
  if (last < text.length) parts.push({ text: text.slice(last), hit: false });
  return parts.length ? parts : [{ text, hit: false }];
}

async function runGlobalSearch(keyword: string, status: string) {
  const seq = ++searchSeq;
  globalLoading.value = true;
  try {
    const res = await api.globalSearch(keyword, status);
    if (seq !== searchSeq) return;
    globalResult.value = res;
    globalError.value = "";
    activeHitIndex.value = 0;
  } catch (e) {
    if (seq !== searchSeq) return;
    globalResult.value = null;
    globalError.value = errText(e);
  } finally {
    if (seq === searchSeq) globalLoading.value = false;
  }
}

watch([searchText, searchStatus], ([kw, st]) => {
  if (searchTimer) window.clearTimeout(searchTimer);
  searchTimer = undefined;
  const keyword = kw.trim();
  if (!keyword) {
    searchSeq++;
    globalResult.value = null;
    globalLoading.value = false;
    globalError.value = "";
    activeHitIndex.value = 0;
    resultsOpen.value = false;
    return;
  }
  resultsOpen.value = true;
  updateSearchPopPos();
  // 输入防抖：停顿 120ms 再请求，避免每个按键都扫一遍全部接口
  globalLoading.value = true;
  searchTimer = window.setTimeout(() => {
    searchTimer = undefined;
    void runGlobalSearch(keyword, st);
  }, 120);
});

function clearReveal() {
  if (revealTimer) {
    window.clearTimeout(revealTimer);
    revealTimer = undefined;
  }
  revealFolderIds.value = [];
}

function revealFolder(pathIds: number[]) {
  clearReveal();
  revealFolderIds.value = pathIds;
  void nextTick(() => {
    const el = document.querySelector(".folder-row.reveal-hit");
    el?.scrollIntoView({ block: "nearest" });
  });
  revealTimer = window.setTimeout(() => {
    revealFolderIds.value = [];
    revealTimer = undefined;
  }, 4000);
}

function scrollActiveHitIntoView() {
  void nextTick(() => {
    const el = document.querySelector(`[data-hit-index="${activeHitIndex.value}"]`);
    el?.scrollIntoView({ block: "nearest" });
  });
}

function moveHit(delta: number) {
  const total = flatHits.value.length;
  if (!total) return;
  activeHitIndex.value = (activeHitIndex.value + delta + total) % total;
  scrollActiveHitIntoView();
}

async function openSearchProject(hit: SearchProjectHit) {
  clearSearch();
  try {
    await store.selectProject(hit.id);
    store.goto("workbench");
  } catch (e) {
    store.notify(t("side.searchFailed", { err: errText(e) }), "err");
  }
}

async function openSearchFolder(hit: SearchFolderHit) {
  clearSearch();
  try {
    if (hit.project_id !== store.activeProjectId) await store.selectProject(hit.project_id);
    store.goto("workbench");
    revealFolder([...hit.ancestor_ids, hit.id]);
  } catch (e) {
    store.notify(t("side.searchFailed", { err: errText(e) }), "err");
  }
}

async function openSearchApi(hit: SearchApiHit) {
  clearSearch();
  try {
    const doc = await api.getApi(hit.id);
    if (!doc) {
      store.notify(t("side.searchEmpty"), "err");
      return;
    }
    await store.openApi(doc);
  } catch (e) {
    store.notify(t("side.searchFailed", { err: errText(e) }), "err");
  }
}

async function openActiveHit() {
  const hit = flatHits.value[activeHitIndex.value];
  if (!hit) return;
  if (hit.kind === "project") await openSearchProject(hit.hit);
  else if (hit.kind === "folder") await openSearchFolder(hit.hit);
  else await openSearchApi(hit.hit);
}

function onSearchKeydown(e: KeyboardEvent) {
  // 中文输入法组合期间的 Enter / 方向键交给输入法处理
  if (e.isComposing) return;
  if (e.key === "ArrowDown") {
    e.preventDefault();
    moveHit(1);
  } else if (e.key === "ArrowUp") {
    e.preventDefault();
    moveHit(-1);
  } else if (e.key === "Enter") {
    e.preventDefault();
    void openActiveHit();
  } else if (e.key === "Escape") {
    e.preventDefault();
    clearSearch();
  }
}

function clearSearch() {
  searchText.value = "";
  searchStatus.value = "";
  searchFilterOpen.value = false;
  globalResult.value = null;
  globalLoading.value = false;
  globalError.value = "";
  activeHitIndex.value = 0;
  resultsOpen.value = false;
}

function openQuickstart() {
  store.goto("quickstart");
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

function readAiWidth(): number {
  try {
    const raw = localStorage.getItem(AI_WIDTH_KEY);
    const n = raw ? Number(raw) : NaN;
    return Number.isFinite(n) ? clampAiWidth(n) : AI_WIDTH_DEFAULT;
  } catch {
    return AI_WIDTH_DEFAULT;
  }
}

const currentViewLabel = computed(() => {
  if (store.currentView === "quickstart") return t("quick.title");
  const item = [...NAV, ...FOOT_NAV].find((n) => n.key === store.currentView);
  return item ? t(item.labelKey) : "";
});
const workspaceSync = ref<WorkspaceStatus | null>(null);
let syncTimer: number | undefined;
async function refreshWorkspaceSync() {
  if (!store.activeProjectId) {
    workspaceSync.value = null;
    return;
  }
  try {
    workspaceSync.value = await api.projectWorkspaceStatus(store.activeProjectId);
  } catch {
    workspaceSync.value = null;
  }
}
const syncLabel = computed(() => {
  const st = workspaceSync.value;
  if (!st || !st.collab) return "";
  if (st.merging) return t("sync.merging");
  if (st.files.length) return t("sync.dirty", { n: st.files.length });
  if (st.ahead || st.behind) return t("sync.aheadBehind", { ahead: st.ahead, behind: st.behind });
  return t("sync.clean");
});
const syncTone = computed(() => {
  const st = workspaceSync.value;
  if (!st || !st.collab) return "";
  if (st.merging || st.files.length) return "warn";
  return "ok";
});
watch(
  () => store.activeProjectId,
  () => {
    void refreshWorkspaceSync();
  },
);
onMounted(() => {
  void refreshWorkspaceSync();
  syncTimer = window.setInterval(() => void refreshWorkspaceSync(), 30000);
  document.addEventListener("scroll", onWindowScrollCapture, true);
  window.addEventListener("resize", onWindowScrollCapture);
});
onUnmounted(() => {
  if (syncTimer) window.clearInterval(syncTimer);
  document.removeEventListener("scroll", onWindowScrollCapture, true);
  window.removeEventListener("resize", onWindowScrollCapture);
});
const version = computed(() => store.appInfo?.version ?? "0.0.0");
const themeTitle = computed(() =>
  t("top.toggleThemeTitle", { theme: theme.value === "dark" ? t("top.themeDark") : t("top.themeLight") }),
);
const updateNotice = computed(() => {
  const st = updateStatus.value;
  if (st.phase === "available" && st.version) return t("update.pillAvailable", { version: st.version });
  if (st.phase === "downloading") {
    const pct = downloadPercent(st);
    return pct !== null ? t("update.pillDownloading", { percent: pct }) : t("update.pillDownloadingUnknown");
  }
  if (st.phase === "ready" && st.version) return t("update.pillReady", { version: st.version });
  if (st.phase === "installing") return t("update.pillInstalling");
  return "";
});
const aiBusy = computed(() => updateStatus.value.phase === "downloading" || updateStatus.value.phase === "installing");

// 自动检查 / 自动下载由 Rust 后台线程推进，界面上只被动刷新顶栏提示；这里对相变补一条主动 toast，
// 保证「自动检查发现新版本」与「自动下载完成」两个事件不会错过（用户没盯着「关于」页也能收到提醒）。
let lastUpdatePhase: UpdatePhase = "idle";
watch(updateStatus, (st) => {
  if (st.phase === "available" && lastUpdatePhase !== "available" && st.version) {
    store.notify(t("update.notifyAvailable", { version: st.version }), "ok");
  } else if (st.phase === "ready" && lastUpdatePhase !== "ready" && st.version) {
    store.notify(t("update.notifyReady", { version: st.version }), "ok");
  }
  lastUpdatePhase = st.phase;
});

onMounted(async () => {
  initUpdater();
  try {
    unlistenClose = await listen("app:close-requested", () => {
      closeRemember.value = true;
      closeDialog.value = true;
    });
  } catch {
    /* 非 Tauri 环境没有关闭事件通道 */
  }
  await store.bootstrap();
  booted.value = true;
  document.title = `青丘湖 ApiStudio v${version.value}`;
  document.addEventListener("pointerdown", onDocPointerDown, true);
});

onUnmounted(() => {
  unlistenClose?.();
  document.removeEventListener("pointerdown", onDocPointerDown, true);
});

function toggleNewMenu() {
  if (!store.activeProject) return;
  if (!newMenuOpen.value) {
    const r = newAddRef.value?.getBoundingClientRect();
    if (r) newPanelPos.value = { x: r.left, y: r.bottom + 8 };
  }
  newMenuOpen.value = !newMenuOpen.value;
}

/** 菜单打开时，点击菜单区域外的任意位置关闭（捕获阶段判断，避免与冒泡顺序耦合）。 */
function onDocPointerDown(e: PointerEvent) {
  if (newMenuOpen.value) {
    const el = sideNewRef.value;
    if (el && !el.contains(e.target as Node)) newMenuOpen.value = false;
  }
  if (searchFilterOpen.value) {
    const el = searchFilterRef.value;
    if (el && !el.contains(e.target as Node)) searchFilterOpen.value = false;
  }
  if (resultsOpen.value) {
    const el = topSearchRef.value;
    const pop = document.querySelector(".search-pop");
    const inSearch = (el && el.contains(e.target as Node)) || (pop && pop.contains(e.target as Node));
    if (!inSearch) resultsOpen.value = false;
  }
}

function toggleRecent() {
  recentOpen.value = !recentOpen.value;
}

async function openRecent(item: HistoryItem) {
  recentOpen.value = false;
  try {
    await store.openHistoryItem(item);
  } catch (err) {
    store.notify(errText(err), "err");
  }
}

function goHistory() {
  recentOpen.value = false;
  switchView("history");
}

function pickNew(kind: "api" | "folder") {
  newMenuOpen.value = false;
  if (kind === "api") newRootApi();
  else void newRootFolder();
}

function newGraphqlRoot() {
  newMenuOpen.value = false;
  if (!store.activeProject) {
    store.notify(t("store.needProject"), "err");
    return;
  }
  store.createTab({
    folderId: 0,
    name: t("side.graphqlName"),
    prefill: {
      method: "POST",
      body_type: "graphql",
      body: '{\n  "query": "",\n  "variables": {}\n}',
    },
  });
}

function openCurlImport() {
  newMenuOpen.value = false;
  curlText.value = "";
  curlError.value = "";
  curlOpen.value = true;
}

function openImportDialog() {
  newMenuOpen.value = false;
  importOpen.value = true;
}

function curlSuggestName(url: string): string {
  const clean = url.replace(/^(\{\{[^}]+\}\})+/, "").split("#")[0].split("?")[0];
  const m = clean.match(/^https?:\/\/[^/]+(\/.*)?$/i);
  const path = m ? (m[1] ?? "") : clean;
  const seg = path.split("/").filter(Boolean).pop() ?? "";
  if (!seg) return t("side.curlDefaultName");
  try {
    return decodeURIComponent(seg);
  } catch {
    return seg;
  }
}

async function confirmCurlImport() {
  if (curlBusy.value) return;
  const pid = store.activeProjectId;
  if (!pid) {
    store.notify(t("store.needProject"), "err");
    return;
  }
  const text = curlText.value.trim();
  curlError.value = "";
  if (!/^curl\b/i.test(text) && !/^https?:\/\//i.test(text)) {
    curlError.value = t("side.curlNeed");
    return;
  }
  curlBusy.value = true;
  try {
    let spec: RequestSpec;
    if (/^https?:\/\//i.test(text)) {
      spec = { ...emptySpec(), url: text };
    } else {
      spec = await api.parseCurl(text);
    }
    const saved = await api.saveApi({
      id: 0,
      project_id: pid,
      folder_id: 0,
      name: curlSuggestName(spec.url),
      description: "",
      status: "developing",
      sort_order: 0,
      created_at: "",
      updated_at: "",
      ...spec,
    });
    await store.reloadTreeFor(saved.project_id || pid);
    curlOpen.value = false;
    store.notify(t("side.curlSaved", { name: saved.name }), "ok");
    await store.openApi(saved);
  } catch (err) {
    curlError.value = t("side.curlInvalid", { err: errText(err) });
  } finally {
    curlBusy.value = false;
  }
}

async function chooseClose(action: "tray" | "exit") {
  try {
    await api.closeDecision(action, closeRemember.value);
    closeDialog.value = false;
  } catch (err) {
    store.notify(errText(err), "err");
  }
}

function toggleAi() {
  if (!aiOpen.value) aiWidth.value = clampAiWidth(aiWidth.value);
  aiOpen.value = !aiOpen.value;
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

function switchView(key: ViewKey) {
  store.goto(key);
}

async function onProjectChange(e: Event) {
  const id = Number((e.target as HTMLSelectElement).value);
  if (id) await store.selectProject(id);
}

async function onEnvChange(e: Event) {
  const id = Number((e.target as HTMLSelectElement).value);
  await store.selectEnv(id);
}

async function newProject() {
  const name = await store.askText(t("app.newProjectTitle"), t("app.newProjectPrompt"), t("app.newProjectDefault"));
  if (!name || !name.trim()) return;
  try {
    await store.createProject(name.trim());
  } catch (err) {
    store.notify(errText(err), "err");
  }
}

function openProjectEdit() {
  if (store.activeProject) store.openProjectEdit(store.activeProject);
}

async function newRootFolder() {
  if (!store.activeProject) {
    store.notify(t("store.needProject"), "err");
    return;
  }
  const name = await store.askText(t("app.newFolderTitle"), t("app.newFolderPrompt"), t("app.newFolderDefault"));
  if (!name || !name.trim()) return;
  try {
    await store.createFolder(store.activeProjectId, 0, name.trim());
  } catch (err) {
    store.notify(errText(err), "err");
  }
}

function newRootApi() {
  store.createTab({ folderId: 0 });
}

function openApiRow(apiDoc: ApiDoc) {
  void store.openApi(apiDoc);
}

function openApiMenu(apiDoc: ApiDoc, e: MouseEvent) {
  store.openApiMenu(apiDoc, e.clientX, e.clientY);
}

function openApiMenuAt(apiDoc: ApiDoc, e: MouseEvent) {
  const r = (e.currentTarget as HTMLElement).getBoundingClientRect();
  store.openApiMenu(apiDoc, Math.round(r.left), Math.round(r.bottom + 4));
}

/** 当前打开的请求对应的接口行高亮为激活态。 */
function isActiveApi(apiDoc: ApiDoc): boolean {
  return store.activeTab?.api_id === apiDoc.id;
}

function onImported(projectId: number) {
  void store.reloadProjects(projectId).then(() => {
    store.notify(t("app.importDone"), "ok");
  });
}

function quickStart() {
  if (!store.activeProject) {
    store.notify(t("store.needProject"), "err");
    return;
  }
  store.createTab({ name: t("app.newRequest") });
}
</script>

<template>
  <div class="shell">
    <nav class="rail" :class="{ collapsed: railCollapsed }" :aria-label="t('nav.title')">
      <div class="rail-scroll">
        <button
          class="rail-item rail-recent"
          :class="{ active: recentOpen }"
          type="button"
          data-recent
          :title="t('recent.menuTitle')"
          :aria-label="t('recent.menuTitle')"
          :aria-expanded="recentOpen"
          @click="toggleRecent"
        >
          <span class="rail-icon rail-clock" aria-hidden="true">
            <svg viewBox="0 0 24 24" width="19" height="19" fill="none" stroke="currentColor" stroke-width="1.9" stroke-linecap="round" stroke-linejoin="round">
              <circle cx="12" cy="12" r="9" />
              <path d="M12 7.2V12l3.2 1.9" />
            </svg>
          </span>
          <span class="rail-label">{{ t("recent.title") }}</span>
        </button>
        <div class="rail-sep" aria-hidden="true"></div>
        <button
          v-for="n in NAV"
          :key="n.key"
          class="rail-item"
          :class="{ active: store.currentView === n.key }"
          :title="t(n.labelKey)"
          :aria-label="t(n.labelKey)"
          :aria-current="store.currentView === n.key ? 'page' : undefined"
          @click="switchView(n.key)"
        >
          <span class="rail-icon">{{ n.icon }}</span>
          <span class="rail-label">{{ t(n.labelKey) }}</span>
        </button>
      </div>
      <button
        class="rail-item rail-toggle"
        type="button"
        :title="railCollapsed ? t('top.expandSide') : t('top.collapseSide')"
        :aria-label="railCollapsed ? t('top.expandSide') : t('top.collapseSide')"
        :aria-expanded="!railCollapsed"
        @click="toggleRail"
      >
        <span class="rail-icon">{{ railCollapsed ? "»" : "«" }}</span>
        <span class="rail-label">{{ railCollapsed ? t("rail.expand") : t("rail.collapse") }}</span>
      </button>
    </nav>

    <RecentDrawer
      :open="recentOpen"
      :items="recentItems"
      @update:open="recentOpen = $event"
      @open="openRecent"
      @history="goHistory"
    />

    <aside class="sidebar" :style="{ width: `${sidebarWidth}px` }">
      <div class="side-head">
        <select class="select side-proj-select" :value="store.activeProjectId" :title="t('top.projectPrefix', { name: store.activeProject?.name ?? '' })" @change="onProjectChange">
          <option v-if="!store.projects.length" :value="0">{{ t("top.noProject") }}</option>
          <option v-for="p in store.projects" :key="p.id" :value="p.id">{{ p.name }}</option>
        </select>
        <button class="btn sm side-head-btn" :title="t('top.newProject')" @click="newProject">{{ t("top.newProject") }}</button>
        <button class="btn sm side-head-btn" :title="t('top.editProject')" :disabled="!store.activeProject" @click="openProjectEdit">{{ t("top.edit") }}</button>
        <div ref="sideNewRef" class="side-new">
          <button
            ref="newAddRef"
            class="search-add"
            type="button"
            :title="t('side.newMenuTitle')"
            :aria-label="t('side.newMenuTitle')"
            :aria-expanded="newMenuOpen"
            :disabled="!store.activeProject"
            @click="toggleNewMenu"
          >
            <svg viewBox="0 0 24 24" width="17" height="17" fill="none" stroke="currentColor" stroke-width="2.4" stroke-linecap="round" aria-hidden="true">
              <path d="M12 5v14M5 12h14" />
            </svg>
          </button>
          <div v-if="newMenuOpen" class="new-panel" :style="newPanelStyle" role="menu">
            <div class="new-panel-title">{{ t("side.addPanelTitle") }}</div>
            <div class="new-grid">
              <button type="button" class="new-card" role="menuitem" @click="pickNew('api')">
                <span class="new-badge badge-http" aria-hidden="true">H</span>
                <span class="ellipsis">{{ t("side.newHttp") }}</span>
              </button>
              <button type="button" class="new-card" role="menuitem" @click="newGraphqlRoot">
                <span class="new-badge badge-gql" aria-hidden="true">G</span>
                <span class="ellipsis">{{ t("side.newGraphql") }}</span>
              </button>
              <button type="button" class="new-card span2" role="menuitem" @click="pickNew('folder')">
                <span class="new-badge badge-dir" aria-hidden="true">
                  <svg viewBox="0 0 24 24" width="13" height="13" fill="none" stroke="currentColor" stroke-width="1.9" stroke-linecap="round" stroke-linejoin="round">
                    <path d="M3 7a2 2 0 0 1 2-2h5l2 2h7a2 2 0 0 1 2 2v8a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2Z" />
                  </svg>
                </span>
                <span class="ellipsis">{{ t("side.newFolderTitle") }}</span>
              </button>
            </div>
            <div class="new-panel-title">{{ t("side.importTitle") }}</div>
            <div class="new-grid">
              <button type="button" class="new-card" role="menuitem" @click="openCurlImport">
                <span class="new-badge badge-curl" aria-hidden="true">
                  <svg viewBox="0 0 24 24" width="13" height="13" fill="none" stroke="currentColor" stroke-width="1.9" stroke-linecap="round" stroke-linejoin="round">
                    <path d="M12 3v12" />
                    <path d="m7 10 5 5 5-5" />
                    <path d="M4 17v2a2 2 0 0 0 2 2h12a2 2 0 0 0 2-2v-2" />
                  </svg>
                </span>
                <span class="ellipsis">{{ t("side.importCurl") }}</span>
              </button>
              <button type="button" class="new-card" role="menuitem" :title="t('side.importOtherHint')" @click="openImportDialog">
                <span class="new-badge badge-file" aria-hidden="true">
                  <svg viewBox="0 0 24 24" width="13" height="13" fill="none" stroke="currentColor" stroke-width="1.9" stroke-linecap="round" stroke-linejoin="round">
                    <path d="M14 3v5h5" />
                    <path d="M6 3h8l5 5v11a2 2 0 0 1-2 2H6a2 2 0 0 1-2-2V5a2 2 0 0 1 2-2Z" />
                  </svg>
                </span>
                <span class="ellipsis">{{ t("side.importOther") }}</span>
              </button>
            </div>
          </div>
        </div>
      </div>
      <div class="side-scroll">
        <button
          type="button"
          class="qs-entry"
          :class="{ active: store.currentView === 'quickstart' }"
          :title="t('quick.entry')"
          @click="openQuickstart"
        >
          <span class="qs-ico" aria-hidden="true">?</span>
          <span class="ellipsis qs-entry-text">{{ t("quick.entry") }}</span>
        </button>

        <template v-if="!globalSearching">

          <div v-if="examplesFolder && (!searching || visibleExamples.length)" class="examples-block">
            <div class="tree-row examples-head" @click="examplesOpen = !examplesOpen" @contextmenu.prevent.stop="openExamplesMenu">
              <span class="caret">{{ examplesOpen ? "▾" : "▸" }}</span>
              <span class="tree-name ellipsis" :title="t('side.examplesTitle')">{{ t("side.examplesTitle") }}</span>
            </div>
            <template v-if="examplesOpen">
              <div
                v-for="api in visibleExamples"
                :key="api.id"
                class="tree-row api-row examples-api"
                :class="{ active: isActiveApi(api) }"
                @click="openApiRow(api)"
                @contextmenu.prevent.stop="openApiMenu(api, $event)"
              >
                <span class="method" :class="`m-${api.method}`">{{ api.method }}</span>
                <span class="tree-name ellipsis" :title="api.url">{{ api.name }}</span>
                <span class="tree-actions" @click.stop>
                  <button
                    type="button"
                    class="row-more"
                    :title="t('node.moreActions')"
                    :aria-label="t('node.moreActions')"
                    @click="openApiMenuAt(api, $event)"
                  >
                    <svg viewBox="0 0 24 24" width="15" height="15" fill="currentColor" aria-hidden="true">
                      <circle cx="5" cy="12" r="1.6" />
                      <circle cx="12" cy="12" r="1.6" />
                      <circle cx="19" cy="12" r="1.6" />
                    </svg>
                  </button>
                </span>
              </div>
              <div v-if="!visibleExamples.length" class="tree-empty">{{ t("side.examplesEmpty") }}</div>
            </template>
          </div>

          <div v-if="!searching || !searchEmpty" class="tree-sep" aria-hidden="true"></div>

          <template v-if="store.activeProject">
            <FolderNode
              v-for="f in visibleRootFolders"
              :key="f.id"
              :folder="f"
              :depth="0"
              :project-id="store.activeProjectId"
              :folders="visibleFolders"
              :apis="matchedApis"
              :force-expand="searching"
              :reveal-ids="revealFolderIds"
            />
            <div
              v-for="api in visibleRootApis"
              :key="api.id"
              class="tree-row api-row root-api"
              :class="{ active: isActiveApi(api) }"
              @click="openApiRow(api)"
              @contextmenu.prevent.stop="openApiMenu(api, $event)"
            >
              <span class="method" :class="`m-${api.method}`">{{ api.method }}</span>
              <span class="tree-name ellipsis" :title="api.url">{{ api.name }}</span>
              <span class="tree-actions" @click.stop>
                <button
                  type="button"
                  class="row-more"
                  :title="t('node.moreActions')"
                  :aria-label="t('node.moreActions')"
                  @click="openApiMenuAt(api, $event)"
                >
                  <svg viewBox="0 0 24 24" width="15" height="15" fill="currentColor" aria-hidden="true">
                    <circle cx="5" cy="12" r="1.6" />
                    <circle cx="12" cy="12" r="1.6" />
                    <circle cx="19" cy="12" r="1.6" />
                  </svg>
                </button>
              </span>
            </div>
            <div v-if="searchEmpty" class="side-search-empty">{{ t("side.searchEmpty") }}</div>
            <div v-else-if="!searching && !rootFolders.length && !rootApis.length" class="empty side-empty">
              <span>{{ t("side.projectEmpty") }}</span>
              <button class="btn sm" @click="newRootApi">{{ t("side.firstApi") }}</button>
            </div>
          </template>
          <div v-else class="empty side-empty">
            <span>{{ t("side.noProjects") }}</span>
            <button class="btn sm primary" @click="newProject">{{ t("top.newProject") }}</button>
          </div>
        </template>
        <button v-if="store.activeProject" type="button" class="side-new-api" @click="newRootApi">
          <svg viewBox="0 0 24 24" width="15" height="15" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" aria-hidden="true">
            <path d="M12 5v14M5 12h14" />
          </svg>
          <span>{{ t("side.newApiBtn") }}</span>
        </button>
      </div>
      <div class="side-foot">
        <span class="muted small">{{ t("side.foot", { apis: store.apis.length, folders: store.folders.length }) }}</span>
        <span class="muted small side-foot-projects">{{ t("side.footProjects", { projects: store.projects.length }) }}</span>
      </div>
    </aside>
    <Teleport to="body">
        <div v-if="globalSearching && resultsOpen" class="search-results search-pop" role="listbox" :style="searchPopStyle" :aria-label="t('side.searchPh')">
          <div v-if="globalError" class="side-search-empty">{{ t("side.searchFailed", { err: globalError }) }}</div>
          <div v-else-if="!globalResult && globalLoading" class="side-search-empty">{{ t("side.searchLoading") }}</div>
          <template v-else-if="globalResult && flatHits.length">
            <template v-if="globalResult.projects.length">
              <div class="search-group">
                <span>{{ t("side.searchGroupProject") }}</span>
                <span class="search-group-count">{{ globalResult.totals.projects }}</span>
              </div>
              <button
                v-for="(hit, i) in globalResult.projects"
                :key="`p-${hit.id}`"
                type="button"
                role="option"
                class="search-hit"
                :class="{ active: activeHitIndex === i }"
                :aria-selected="activeHitIndex === i"
                :data-hit-index="i"
                @click="openSearchProject(hit)"
                @mouseenter="activeHitIndex = i"
              >
                <span class="hit-ico" aria-hidden="true">
                  <svg viewBox="0 0 24 24" width="14" height="14" fill="none" stroke="currentColor" stroke-width="1.9" stroke-linecap="round" stroke-linejoin="round">
                    <rect x="3.5" y="4.5" width="17" height="15" rx="2" />
                    <path d="M3.5 9h17" />
                  </svg>
                </span>
                <span class="hit-main">
                  <span class="hit-name ellipsis"><template v-for="(seg, si) in highlightParts(hit.name)" :key="si"><mark v-if="seg.hit">{{ seg.text }}</mark><template v-else>{{ seg.text }}</template></template></span>
                  <span v-if="hit.description" class="hit-sub ellipsis">{{ hit.description }}</span>
                </span>
              </button>
              <div v-if="globalResult.totals.projects > globalResult.projects.length" class="search-more">
                {{ t("side.searchMore", { n: globalResult.totals.projects, m: globalResult.projects.length }) }}
              </div>
            </template>

            <template v-if="globalResult.folders.length">
              <div class="search-group">
                <span>{{ t("side.searchGroupFolder") }}</span>
                <span class="search-group-count">{{ globalResult.totals.folders }}</span>
              </div>
              <button
                v-for="(hit, i) in globalResult.folders"
                :key="`f-${hit.id}`"
                type="button"
                role="option"
                class="search-hit"
                :class="{ active: activeHitIndex === folderHitBase + i }"
                :aria-selected="activeHitIndex === folderHitBase + i"
                :data-hit-index="folderHitBase + i"
                @click="openSearchFolder(hit)"
                @mouseenter="activeHitIndex = folderHitBase + i"
              >
                <span class="hit-ico" aria-hidden="true">
                  <svg viewBox="0 0 24 24" width="14" height="14" fill="none" stroke="currentColor" stroke-width="1.9" stroke-linecap="round" stroke-linejoin="round">
                    <path d="M3 7a2 2 0 0 1 2-2h5l2 2h7a2 2 0 0 1 2 2v8a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2Z" />
                  </svg>
                </span>
                <span class="hit-main">
                  <span class="hit-name ellipsis"><template v-for="(seg, si) in highlightParts(hit.name)" :key="si"><mark v-if="seg.hit">{{ seg.text }}</mark><template v-else>{{ seg.text }}</template></template></span>
                  <span class="hit-sub ellipsis">{{ hit.project_name }} / {{ hit.path }}</span>
                </span>
              </button>
              <div v-if="globalResult.totals.folders > globalResult.folders.length" class="search-more">
                {{ t("side.searchMore", { n: globalResult.totals.folders, m: globalResult.folders.length }) }}
              </div>
            </template>

            <template v-if="globalResult.apis.length">
              <div class="search-group">
                <span>{{ t("side.searchGroupApi") }}</span>
                <span class="search-group-count">{{ globalResult.totals.apis }}</span>
              </div>
              <button
                v-for="(hit, i) in globalResult.apis"
                :key="`a-${hit.id}`"
                type="button"
                role="option"
                class="search-hit"
                :class="{ active: activeHitIndex === apiHitBase + i }"
                :aria-selected="activeHitIndex === apiHitBase + i"
                :data-hit-index="apiHitBase + i"
                :title="hit.url"
                @click="openSearchApi(hit)"
                @mouseenter="activeHitIndex = apiHitBase + i"
              >
                <span class="method hit-method" :class="`m-${hit.method}`">{{ hit.method }}</span>
                <span class="hit-main">
                  <span class="hit-name ellipsis"><template v-for="(seg, si) in highlightParts(hit.name)" :key="si"><mark v-if="seg.hit">{{ seg.text }}</mark><template v-else>{{ seg.text }}</template></template></span>
                  <span class="hit-sub ellipsis">{{ hit.project_name }}<template v-if="hit.folder_path"> / {{ hit.folder_path }}</template></span>
                </span>
              </button>
              <div v-if="globalResult.totals.apis > globalResult.apis.length" class="search-more">
                {{ t("side.searchMore", { n: globalResult.totals.apis, m: globalResult.apis.length }) }}
              </div>
            </template>

            <div class="search-hint">{{ t("side.searchHint") }}</div>
          </template>
          <div v-else-if="!globalLoading" class="side-search-empty">{{ t("side.searchEmpty") }}</div>
        </div>
    </Teleport>

    <div
      class="side-resizer"
      :class="{ dragging: sideDragging }"
      role="separator"
      aria-orientation="vertical"
      :aria-label="t('side.resizeTitle')"
      :title="t('side.resizeTitle')"
      @pointerdown="startSideResize"
      @dblclick="resetSidebarWidth"
    ></div>

    <div class="work">
      <header class="topbar">
        <div class="top-ctl">
          <div class="top-ctl-inner">
          <div ref="topSearchRef" class="top-search">
        <div class="search-box">
          <svg class="search-ico" viewBox="0 0 24 24" width="15" height="15" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" aria-hidden="true">
            <circle cx="11" cy="11" r="7" />
            <path d="m20 20-3.2-3.2" />
          </svg>
          <input
            v-model="searchText"
            class="search-input"
            type="text"
            :placeholder="t('side.searchPh')"
            :aria-label="t('side.searchPh')"
            :disabled="!store.projects.length"
            @focus="onSearchFocus"
            @input="onSearchInput"
            @keydown="onSearchKeydown"
          />
          <button
            v-if="searchText"
            type="button"
            class="search-clear"
            :title="t('side.searchClear')"
            :aria-label="t('side.searchClear')"
            @click="clearSearch"
          >
            ×
          </button>
          <div ref="searchFilterRef" class="search-filter">
            <button
              type="button"
              class="search-filter-btn"
              :title="t('side.searchFilter')"
              :aria-label="t('side.searchFilter')"
              :aria-expanded="searchFilterOpen"
              :disabled="!store.activeProject"
              @click="searchFilterOpen = !searchFilterOpen"
            >
              <span class="search-dot" :class="searchStatus ? `st-${searchStatus}` : 'dot-all'" aria-hidden="true"></span>
              <span>{{ searchStatus ? statusLabel(searchStatus) : t("side.searchAll") }}</span>
              <svg class="search-caret" viewBox="0 0 24 24" width="12" height="12" fill="none" stroke="currentColor" stroke-width="2.2" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
                <path d="m6 9 6 6 6-6" />
              </svg>
            </button>
            <div v-if="searchFilterOpen" class="search-filter-menu" role="listbox">
              <button
                v-for="opt in searchStatusOptions"
                :key="opt.value"
                type="button"
                role="option"
                class="search-opt"
                :class="{ active: searchStatus === opt.value }"
                :aria-selected="searchStatus === opt.value"
                @click="pickSearchStatus(opt.value)"
              >
                <span class="search-dot" :class="opt.value ? `st-${opt.value}` : 'dot-all'" aria-hidden="true"></span>
                <span>{{ opt.label }}</span>
              </button>
            </div>
          </div>
        </div>
          </div>
          <span class="divider"></span>
          <select class="select env-top" :value="store.activeEnvId" :title="t('top.envPrefix', { name: store.activeEnv?.name ?? '' })" @change="onEnvChange">
            <option v-if="!store.environments.length" :value="0">{{ t("top.noEnv") }}</option>
            <option v-for="e in store.environments" :key="e.id" :value="e.id">{{ t("top.envPrefix", { name: e.name }) }}</option>
          </select>
          <span class="pill" :class="store.mockStatus.running ? 'ok' : ''" :title="t('top.mockStatusTitle')">
            Mock {{ store.mockStatus.running ? `:${store.mockStatus.port}` : t("top.mockNotRunning") }}
          </span>
          <span class="divider"></span>
          <button class="btn sm" @click="importOpen = true">{{ t("top.import") }}</button>
          <button class="btn sm" :disabled="!store.activeProject" @click="exportOpen = true">{{ t("top.export") }}</button>
          </div>
        </div>
        <div class="row top-end">
          <button
            v-if="updateNotice"
            class="upd-pill"
            :class="updateStatus.phase"
            type="button"
            :title="t('update.pillTitle')"
            :aria-label="updateNotice"
            @click="switchView('about')"
          >
            <span v-if="aiBusy" class="upd-pill-spin"></span>
            <span v-else class="upd-pill-dot" aria-hidden="true"></span>
            <span class="upd-pill-text">{{ updateNotice }}</span>
          </button>
          <button class="btn sm icon-toggle" :title="themeTitle" :aria-label="themeTitle" @click="toggleTheme">
            <span>{{ theme === "dark" ? "☀" : "☾" }}</span>
          </button>
          <button class="btn sm lang-toggle" :title="t('top.langTitle')" :aria-label="t('top.langTitle')" @click="toggleLocale">
            {{ locale === "en" ? "中" : "EN" }}
          </button>
        </div>
      </header>

      <div class="body">
        <main class="main">
          <!-- 接口工作台常驻：用 v-show 隐藏而非销毁，避免从其它页面切回时重建整个调试区 -->
          <div v-show="store.currentView === 'workbench'" class="workbench-body">
            <template v-if="store.tabs.length">
              <RequestTabs />
              <div class="workbench-pane">
                <RequestTab v-if="store.activeTab" :tab="store.activeTab" />
              </div>
            </template>
            <div v-else class="empty welcome">
              <h3>{{ t("welcome.title") }}</h3>
              <p>{{ t("welcome.desc") }}</p>
              <div class="row">
                <button class="btn primary" @click="quickStart">{{ t("app.newRequest") }}</button>
                <button class="btn" @click="importOpen = true">{{ t("welcome.import") }}</button>
              </div>
            </div>
          </div>
          <template v-if="store.currentView !== 'workbench'">
            <QuickStartView v-if="store.currentView === 'quickstart'" />
            <DocsView v-else-if="store.currentView === 'docs'" />
            <ShareView v-else-if="store.currentView === 'share'" />
            <WorkspaceView v-else-if="store.currentView === 'workspace'" />
            <TestsView v-else-if="store.currentView === 'tests'" />
            <FlowsView v-else-if="store.currentView === 'flows'" />
            <MockView v-else-if="store.currentView === 'mock'" />
            <HistoryView v-else-if="store.currentView === 'history'" />
            <EnvironmentsView v-else-if="store.currentView === 'environments'" />
            <TrashView v-else-if="store.currentView === 'trash'" />
            <AboutView v-else-if="store.currentView === 'about'" />
            <LicenseView v-else-if="store.currentView === 'license'" />
            <SettingsView v-else />
          </template>
          <footer class="statusbar">
            <span class="status-view">{{ currentViewLabel }}</span>
            <span v-if="syncLabel" class="pill" :class="syncTone" :title="t('sync.title')">{{ syncLabel }}</span>
            <span class="status-sep" aria-hidden="true">·</span>
            <span class="status-project ellipsis" :title="store.activeProject?.name ?? ''">
              {{ store.activeProject?.name ?? t("side.noProject") }}
            </span>
            <span class="status-spacer"></span>
            <button
              v-for="n in FOOT_NAV"
              :key="n.key"
              class="status-link"
              :class="{ active: store.currentView === n.key }"
              type="button"
              :title="t(n.labelKey)"
              :aria-label="t(n.labelKey)"
              :aria-current="store.currentView === n.key ? 'page' : undefined"
              @click="switchView(n.key)"
            >
              <span class="status-ico" aria-hidden="true">
                <svg
                  v-if="n.key === 'trash'"
                  class="status-ico-svg"
                  viewBox="0 0 24 24"
                  width="14"
                  height="14"
                  fill="none"
                  stroke="currentColor"
                  stroke-width="2"
                  stroke-linecap="round"
                  stroke-linejoin="round"
                >
                  <path d="M3 6h18" />
                  <path d="M8 6V4a1 1 0 0 1 1-1h6a1 1 0 0 1 1 1v2" />
                  <path d="M19 6l-1 14a2 2 0 0 1-2 2H8a2 2 0 0 1-2-2L5 6" />
                  <path d="M10 11v6" />
                  <path d="M14 11v6" />
                </svg>
                <template v-else>{{ n.icon }}</template>
              </span>
              <span>{{ t(n.labelKey) }}</span>
            </button>
          </footer>
        </main>

        <div class="ai-wrap" :class="{ open: aiOpen }" :style="{ '--ai-w': `${aiWidth}px` }">
          <div
            v-if="aiOpen"
            class="ai-resizer"
            :class="{ dragging: aiDragging }"
            role="separator"
            aria-orientation="vertical"
            :aria-label="t('ai.resizeTitle')"
            :title="t('ai.resizeTitle')"
            @pointerdown="startAiResize"
            @dblclick="resetAiWidth"
          ></div>
          <AiPanel :collapsed="!aiOpen" @toggle="toggleAi" />
        </div>
      </div>
    </div>

    <ApiContextMenu />
    <FolderContextMenu />
    <div v-if="curlOpen" class="modal-mask" @click.self="curlOpen = false">
      <div class="modal wide">
        <div class="modal-head">{{ t("side.curlTitle") }}</div>
        <div class="modal-body">
          <p class="muted small" style="margin: 0 0 8px; line-height: 1.6">{{ t("side.curlTip") }}</p>
          <textarea
            v-model="curlText"
            class="textarea code-area"
            rows="7"
            :placeholder="t('side.curlPh')"
            @input="curlError = ''"
          ></textarea>
          <div v-if="curlError" class="pill err" style="margin-top: 8px">{{ curlError }}</div>
        </div>
        <div class="modal-foot">
          <button class="btn" @click="curlOpen = false">{{ t("common.cancel") }}</button>
          <button class="btn primary" :disabled="curlBusy" @click="confirmCurlImport">{{ t("common.save") }}</button>
        </div>
      </div>
    </div>
    <ImportDialog v-model:open="importOpen" @imported="onImported" />
    <ExportDialog v-model:open="exportOpen" :project-id="store.activeProjectId" :project-name="store.activeProject?.name ?? ''" />
    <SharedParamsDialog />
    <ProjectEditDialog />

    <transition name="toast">
      <div v-if="store.toast" :key="store.toast.id" class="toast" :class="store.toast.kind">
        {{ store.toast.text }}
      </div>
    </transition>

    <div v-if="store.dialog.open" class="modal-mask" @click.self="store.resolveDialog(null)">
      <div class="modal" style="width: 440px">
        <div class="modal-head">{{ store.dialog.title }}</div>
        <div class="modal-body">
          <p style="margin: 0; line-height: 1.7; white-space: pre-wrap">{{ store.dialog.message }}</p>
          <input
            v-if="store.dialog.kind === 'prompt'"
            v-model="store.dialog.value"
            class="input"
            autofocus
            @keydown.enter.prevent="store.resolveDialog(store.dialog.value)"
            @keydown.esc.prevent="store.resolveDialog(null)"
          />
        </div>
        <div class="modal-foot">
          <button class="btn" @click="store.resolveDialog(null)">{{ t("common.cancel") }}</button>
          <button
            class="btn"
            :class="store.dialog.kind === 'confirm' ? 'danger' : 'primary'"
            @click="store.resolveDialog(store.dialog.kind === 'confirm' ? 'yes' : store.dialog.value)"
          >
            {{ store.dialog.kind === "confirm" ? t("common.confirm") : t("common.ok") }}
          </button>
        </div>
      </div>
    </div>

    <div v-if="closeDialog" class="modal-mask" @click.self="closeDialog = false">
      <div class="modal" style="width: 480px">
        <div class="modal-head">{{ t("close.title") }}</div>
        <div class="modal-body">
          <p style="margin: 0; line-height: 1.7">{{ t("close.message") }}</p>
          <label class="check-row">
            <input v-model="closeRemember" type="checkbox" />
            <span>{{ t("close.remember") }}</span>
          </label>
          <p class="hint">{{ t("close.hint") }}</p>
        </div>
        <div class="modal-foot">
          <button class="btn" @click="closeDialog = false">{{ t("common.cancel") }}</button>
          <button class="btn danger" @click="chooseClose('exit')">{{ t("close.exit") }}</button>
          <button class="btn primary" @click="chooseClose('tray')">{{ t("close.tray") }}</button>
        </div>
      </div>
    </div>

    <div v-if="!booted && !store.toast" class="boot-mask">{{ t("boot.loading") }}</div>
  </div>
</template>

<style scoped>
.shell {
  display: flex;
  flex-direction: row;
  height: 100%;
  background: var(--bg);
}
.work {
  flex: 1;
  min-width: 0;
  min-height: 0;
  display: flex;
  flex-direction: column;
}
.topbar {
  height: 54px;
  flex: none;
  display: flex;
  align-items: center;
  gap: 12px;
  padding: 0 16px;
  background: var(--panel);
  border-bottom: 1px solid var(--border);
  overflow: hidden;
}
.top-ctl {
  flex: 1;
  display: flex;
  min-width: 0;
  overflow-x: auto;
  scrollbar-width: none;
  white-space: nowrap;
}
.top-ctl::-webkit-scrollbar {
  display: none;
}
.top-ctl-inner {
  margin-left: 0;
  display: flex;
  align-items: center;
  gap: 8px;
  padding: 0 2px;
}
.top-ctl-inner > * {
  flex: none;
}
.top-end {
  flex: none;
  gap: 6px;
  padding-left: 10px;
  border-left: 1px solid var(--border);
}
.top-ctl .pill {
  height: 26px;
}
.env-top {
  width: 160px;
}
.divider {
  width: 1px;
  height: 24px;
  background: var(--border);
  margin: 0 4px;
}
.icon-toggle,
.lang-toggle {
  min-width: 34px;
  padding: 0 8px;
  font-size: 14px;
}
.lang-toggle {
  font-weight: 700;
  letter-spacing: 0.02em;
}
.body {
  flex: 1;
  min-height: 0;
  display: flex;
}
.ai-wrap {
  position: relative;
  width: 46px;
  flex: none;
  min-height: 0;
}
.ai-wrap.open {
  width: var(--ai-w, 420px);
}
.ai-wrap :deep(.ai-panel) {
  width: 100%;
}
.ai-resizer {
  position: absolute;
  top: 0;
  bottom: 0;
  left: -4px;
  z-index: 40;
  width: 8px;
  cursor: col-resize;
  touch-action: none;
}
.ai-resizer::after {
  content: "";
  position: absolute;
  top: 0;
  bottom: 0;
  left: 3px;
  width: 2px;
  background: transparent;
  transition: background 0.15s;
}
.ai-resizer:hover::after,
.ai-resizer.dragging::after {
  background: var(--primary);
}
:global(body.col-resizing) {
  cursor: col-resize;
  user-select: none;
}
.upd-pill {
  display: inline-flex;
  align-items: center;
  gap: 7px;
  height: 28px;
  max-width: 220px;
  padding: 0 11px;
  border: 1px solid transparent;
  border-radius: 99px;
  background: var(--warn-soft);
  color: var(--warn);
  font-size: 12.5px;
  cursor: pointer;
  white-space: nowrap;
  flex: none;
}
.upd-pill:hover {
  border-color: var(--warn);
}
.upd-pill.ready {
  background: var(--ok-soft);
  color: var(--ok);
}
.upd-pill.ready:hover {
  border-color: var(--ok);
}
.upd-pill.downloading,
.upd-pill.installing {
  background: var(--primary-soft);
  color: var(--primary);
}
.upd-pill.downloading:hover,
.upd-pill.installing:hover {
  border-color: var(--primary);
}
.upd-pill-text {
  overflow: hidden;
  text-overflow: ellipsis;
}
.upd-pill-dot {
  flex: none;
  width: 7px;
  height: 7px;
  border-radius: 50%;
  background: currentColor;
  animation: upd-pulse 1.6s ease-in-out infinite;
}
@keyframes upd-pulse {
  0%,
  100% {
    opacity: 1;
  }
  50% {
    opacity: 0.35;
  }
}
.upd-pill-spin {
  flex: none;
  width: 11px;
  height: 11px;
  border: 1.5px solid var(--spinner-track);
  border-top-color: currentColor;
  border-radius: 50%;
  animation: upd-pill-spin 0.8s linear infinite;
}
@keyframes upd-pill-spin {
  to {
    transform: rotate(360deg);
  }
}
.rail {
  width: 92px;
  flex: none;
  background: var(--rail-bg);
  border-right: 1px solid var(--rail-border);
  display: flex;
  flex-direction: column;
  padding: 8px 6px 6px;
  overflow: hidden;
  transition: width 0.18s ease, background 0.15s, border-color 0.15s;
}
.rail-scroll {
  flex: 1;
  min-height: 0;
  display: flex;
  flex-direction: column;
  gap: 2px;
  overflow-y: auto;
  overflow-x: hidden;
  scrollbar-width: thin;
}
.rail.collapsed {
  width: 56px;
  padding-left: 5px;
  padding-right: 5px;
}
.rail.collapsed .rail-label {
  display: none;
}
.rail.collapsed .rail-item {
  padding: 10px 0;
}
.rail-toggle {
  flex: none;
  margin-top: 6px;
  color: var(--muted);
  border-top: 1px solid var(--rail-border);
  border-radius: 0 0 8px 8px;
  padding-top: 9px;
}
.rail-toggle:hover {
  color: var(--rail-hover-text);
}
.rail-item {
  display: flex;
  flex-direction: column;
  align-items: center;
  gap: 3px;
  padding: 7px 0 6px;
  border: none;
  border-radius: 8px;
  background: transparent;
  color: var(--rail-text);
  cursor: pointer;
  font-size: 12.5px;
  transition: background 0.12s, color 0.12s;
}
.rail-item:hover {
  background: var(--rail-hover-bg);
  color: var(--rail-hover-text);
}
.rail-item.active {
  background: var(--rail-active-bg);
  color: var(--rail-active-text);
}
.rail-icon {
  font-size: 19px;
  line-height: 1;
}
.rail-label {
  white-space: nowrap;
}
.rail-recent.active {
  background: var(--rail-active-bg);
  color: var(--rail-active-text);
}
.rail-sep {
  flex: none;
  height: 1px;
  margin: 4px 6px;
  background: var(--rail-border);
}
.rail-recent .rail-clock {
  display: inline-flex;
  align-items: center;
  justify-content: center;
  width: 19px;
  height: 19px;
}
.rail-recent .rail-clock svg {
  display: block;
}
.sidebar {
  width: 304px;
  flex: none;
  background: var(--sidebar-bg);
  border-right: 1px solid var(--sidebar-border);
  display: flex;
  flex-direction: column;
  min-height: 0;
  overflow: hidden;
  transition: background 0.15s, border-color 0.15s;
}
.sidebar > * {
  min-width: 0;
}
.side-resizer {
  position: relative;
  flex: none;
  width: 8px;
  margin: 0 -4px;
  z-index: 40;
  cursor: col-resize;
  touch-action: none;
}
.side-resizer::after {
  content: "";
  position: absolute;
  top: 0;
  bottom: 0;
  left: 3px;
  width: 2px;
  background: transparent;
  transition: background 0.15s;
}
.side-resizer:hover::after,
.side-resizer.dragging::after {
  background: var(--primary);
}
.side-head {
  display: flex;
  align-items: center;
  flex-wrap: nowrap;
  gap: 6px;
  height: 52px;
  padding: 0 10px 0 14px;
  border-bottom: 1px solid var(--sidebar-border);
  flex: none;
}
/* 接口树顶部的项目下拉与「新建项目 / 编辑 / +」行 */
.side-proj-select {
  flex: 1;
  min-width: 0;
  height: 30px;
  font-size: 12.5px;
  padding-left: 8px;
  padding-right: 20px;
}
.side-head-btn {
  flex: none;
  height: 30px;
  padding: 0 8px;
  font-size: 12px;
}
/* 顶栏全局搜索框：固定宽度，结果面板以 fixed 弹层挂在输入框正下方 */
.top-search {
  position: relative;
  flex: none;
}
.top-search .search-box {
  width: 240px;
  flex: none;
}
.search-pop {
  position: fixed;
  z-index: 300;
  max-height: min(480px, 62vh);
  overflow-y: auto;
  padding: 6px;
  border: 1px solid var(--border);
  border-radius: 10px;
  background: var(--panel);
  box-shadow: 0 12px 32px rgba(0, 0, 0, 0.18);
}
.search-box {
  flex: 1;
  min-width: 0;
  display: flex;
  align-items: center;
  gap: 5px;
  height: 32px;
  padding: 0 6px 0 8px;
  border: 1px solid var(--border);
  border-radius: 7px;
  background: var(--input-bg);
  transition: border-color 0.12s, box-shadow 0.12s;
}
.search-box:focus-within {
  border-color: var(--primary);
  box-shadow: 0 0 0 2px var(--focus-ring);
}
.search-ico {
  flex: none;
  color: var(--muted);
}
.search-input {
  flex: 1;
  min-width: 0;
  height: 100%;
  padding: 0;
  border: none;
  background: transparent;
  color: var(--text);
  font-family: inherit;
  font-size: 13px;
  outline: none;
}
.search-input::placeholder {
  color: var(--muted);
}
.search-input:disabled {
  cursor: not-allowed;
}
.search-clear {
  flex: none;
  width: 18px;
  height: 18px;
  display: inline-flex;
  align-items: center;
  justify-content: center;
  padding: 0;
  border: none;
  border-radius: 50%;
  background: var(--ghost-hover);
  color: var(--muted);
  font-size: 13px;
  line-height: 1;
  cursor: pointer;
}
.search-clear:hover {
  color: var(--text);
}
.search-filter {
  position: relative;
  flex: none;
  padding-left: 5px;
  border-left: 1px solid var(--border);
}
.search-dot {
  flex: none;
  width: 7px;
  height: 7px;
  border-radius: 50%;
  background: currentColor;
}
.search-dot.dot-all {
  color: var(--muted);
}
.search-dot.st-developing {
  color: var(--primary);
}
.search-dot.st-done {
  color: var(--m-get);
}
.search-dot.st-modify {
  color: #f59e0b;
}
.search-dot.st-deprecated {
  color: #ef4444;
}
.search-filter-btn {
  display: inline-flex;
  align-items: center;
  gap: 5px;
  height: 24px;
  padding: 0 4px;
  border: none;
  border-radius: 5px;
  background: transparent;
  color: var(--text-2);
  font-family: inherit;
  font-size: 12.5px;
  cursor: pointer;
  white-space: nowrap;
}
.search-filter-btn:hover {
  background: var(--row-hover);
  color: var(--text);
}
.search-filter-btn:disabled {
  cursor: not-allowed;
}
.search-caret {
  flex: none;
  color: var(--muted);
  transition: transform 0.12s;
}
.search-filter-btn[aria-expanded="true"] .search-caret {
  transform: rotate(180deg);
}
.search-filter-menu {
  position: absolute;
  top: calc(100% + 8px);
  right: -4px;
  z-index: 230;
  min-width: 124px;
  padding: 4px;
  display: flex;
  flex-direction: column;
  gap: 2px;
  background: var(--panel);
  border: 1px solid var(--border-strong);
  border-radius: 8px;
  box-shadow: 0 8px 24px var(--modal-shadow);
}
.search-opt {
  display: flex;
  align-items: center;
  gap: 7px;
  padding: 7px 9px;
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
.search-opt:hover {
  background: var(--row-hover);
}
.search-opt.active {
  color: var(--primary);
  font-weight: 600;
}
.search-add {
  flex: none;
  width: 32px;
  height: 32px;
  display: inline-flex;
  align-items: center;
  justify-content: center;
  padding: 0;
  border: none;
  border-radius: 7px;
  background: #ff8a00;
  color: #fff;
  cursor: pointer;
  transition: background 0.12s;
}
.search-add:hover {
  background: #ea7a00;
}
.search-add:disabled {
  opacity: 0.5;
  cursor: not-allowed;
}
.search-add:focus-visible {
  outline: none;
  box-shadow: 0 0 0 2px var(--focus-ring);
}
.side-search-empty {
  padding: 18px 10px;
  color: var(--muted);
  font-size: 12.5px;
  text-align: center;
}
/* 全局搜索结果面板：项目 / 目录 / 接口三组，键盘高亮当前项 */
.search-results {
  display: flex;
  flex-direction: column;
  gap: 2px;
}
.search-group {
  display: flex;
  align-items: center;
  gap: 6px;
  padding: 8px 8px 4px;
  color: var(--muted);
  font-size: 11.5px;
  font-weight: 600;
  letter-spacing: 0.02em;
}
.search-group-count {
  padding: 0 5px;
  border-radius: 8px;
  background: var(--panel-2);
  color: var(--muted);
  font-weight: 500;
  font-size: 11px;
}
.search-hit {
  display: flex;
  align-items: center;
  gap: 7px;
  width: 100%;
  min-width: 0;
  padding: 5px 8px;
  border: 0;
  border-radius: 6px;
  background: transparent;
  color: inherit;
  text-align: left;
  cursor: pointer;
  font: inherit;
}
.search-hit:hover,
.search-hit.active {
  background: var(--row-hover);
}
.search-hit.active {
  box-shadow: inset 2px 0 0 var(--primary);
}
.search-hit:focus-visible {
  outline: none;
  box-shadow: 0 0 0 2px var(--focus-ring);
}
.hit-ico {
  flex: none;
  display: inline-flex;
  align-items: center;
  justify-content: center;
  width: 18px;
  color: var(--muted);
}
.hit-method {
  flex: none;
  min-width: 40px;
  text-align: center;
  font-size: 10.5px;
}
.hit-main {
  display: flex;
  flex-direction: column;
  min-width: 0;
  flex: 1;
  gap: 1px;
}
.hit-name {
  font-size: 13px;
  line-height: 18px;
  color: inherit;
}
.hit-name mark {
  background: transparent;
  color: var(--primary);
  font-weight: 600;
}
.hit-sub {
  font-size: 11px;
  line-height: 15px;
  color: var(--muted);
}
.search-more {
  padding: 2px 10px 4px;
  color: var(--muted);
  font-size: 11px;
}
.search-hint {
  margin-top: 6px;
  padding: 6px 10px 0;
  border-top: 1px dashed var(--border);
  color: var(--muted);
  font-size: 11px;
}
.side-new {
  position: relative;
  flex: none;
}
.new-panel {
  position: fixed;
  z-index: 220;
  width: 392px;
  max-width: calc(100vw - 16px);
  padding: 12px;
  display: flex;
  flex-direction: column;
  gap: 8px;
  background: var(--panel);
  border: 1px solid var(--border-strong);
  border-radius: 12px;
  box-shadow: 0 14px 36px var(--modal-shadow);
  cursor: default;
}
.new-panel-title {
  font-size: 12.5px;
  color: var(--muted);
  padding: 2px 2px 0;
}
.new-grid {
  display: grid;
  grid-template-columns: 1fr 1fr;
  gap: 8px;
}
.new-card {
  display: flex;
  align-items: center;
  gap: 9px;
  min-width: 0;
  height: 42px;
  padding: 0 10px;
  border: 1px solid var(--border);
  border-radius: 8px;
  background: var(--panel);
  color: var(--text);
  font-family: inherit;
  font-size: 13.5px;
  text-align: left;
  cursor: pointer;
  transition: border-color 0.12s, background 0.12s;
}
.new-card:hover {
  border-color: var(--primary);
  background: var(--row-hover);
}
.new-card:focus-visible {
  outline: none;
  border-color: var(--primary);
  box-shadow: 0 0 0 2px var(--focus-ring);
}
.new-card.span2 {
  grid-column: 1 / -1;
}
.new-badge {
  flex: none;
  width: 22px;
  height: 22px;
  display: inline-flex;
  align-items: center;
  justify-content: center;
  border-radius: 6px;
  color: #fff;
  font-size: 11.5px;
  font-weight: 700;
  line-height: 1;
}
.badge-http {
  background: #e5484d;
}
.badge-gql {
  background: #e535ab;
}
.badge-dir {
  background: #8b5cf6;
}
.badge-curl {
  background: #f97316;
}
.badge-file {
  background: #3b82f6;
}
.side-new-menu {
  position: absolute;
  top: calc(100% + 4px);
  right: 0;
  z-index: 50;
  min-width: 120px;
  padding: 4px;
  display: flex;
  flex-direction: column;
  gap: 2px;
  background: var(--panel);
  border: 1px solid var(--border-strong);
  border-radius: 8px;
  box-shadow: 0 8px 24px var(--modal-shadow);
}
.side-new-menu button {
  display: flex;
  align-items: center;
  gap: 8px;
  padding: 7px 10px;
  border: none;
  border-radius: 6px;
  background: transparent;
  color: var(--text);
  font-size: 13px;
  text-align: left;
  white-space: nowrap;
  cursor: pointer;
}
.side-new-menu button:hover {
  background: var(--row-hover);
}
.side-scroll {
  flex: 1;
  overflow-y: auto;
  overflow-x: hidden;
  padding: 8px 6px;
  min-height: 0;
  min-width: 0;
}
/* 接口树末尾的虚线「新建接口」按钮：跟随树内容排布，随内容增长自动下移并在滚动区内滚动 */
.side-new-api {
  display: flex;
  align-items: center;
  justify-content: center;
  gap: 6px;
  width: 100%;
  height: 38px;
  margin: 12px 0 6px;
  padding: 0 10px;
  border: 1px dashed #ff8a00;
  border-radius: 8px;
  background: transparent;
  color: #ff8a00;
  font-family: inherit;
  font-size: 13px;
  cursor: pointer;
  transition: border-color 0.12s, color 0.12s, background 0.12s;
}
.side-new-api:hover {
  border-color: #ea7a00;
  color: #ea7a00;
  background: rgba(255, 138, 0, 0.1);
}
.side-new-api:focus-visible {
  outline: none;
  border-color: #ff8a00;
  box-shadow: 0 0 0 2px var(--focus-ring);
}
.side-foot {
  height: 36px;
  display: flex;
  flex-direction: row;
  align-items: center;
  justify-content: flex-start;
  gap: 8px;
  padding: 0 14px;
  border-top: 1px solid var(--sidebar-border);
  flex: none;
  white-space: nowrap;
  overflow: hidden;
}
.side-foot > span {
  min-width: 0;
  overflow: hidden;
  text-overflow: ellipsis;
}
.statusbar {
  height: 36px;
  flex: none;
  display: flex;
  align-items: center;
  gap: 8px;
  padding: 0 12px 0 16px;
  border-top: 1px solid var(--border);
  background: var(--panel);
  color: var(--muted);
  font-size: 12.5px;
  white-space: nowrap;
  overflow: hidden;
}
.status-view {
  color: var(--text-2);
  font-weight: 600;
  flex: none;
}
.status-sep {
  flex: none;
}
.status-project {
  min-width: 0;
  max-width: 280px;
}
.status-spacer {
  flex: 1;
}
.status-link {
  display: inline-flex;
  align-items: center;
  gap: 5px;
  height: 26px;
  flex: none;
  padding: 0 9px;
  border: none;
  border-radius: 6px;
  background: transparent;
  color: var(--text-2);
  font-size: 12.5px;
  cursor: pointer;
  transition: background 0.12s, color 0.12s;
}
.status-link:hover {
  background: var(--row-hover);
  color: var(--text);
}
.status-link.active {
  background: var(--primary-soft);
  color: var(--primary);
  font-weight: 600;
}
.status-ico {
  display: inline-flex;
  align-items: center;
  justify-content: center;
  font-size: 15px;
  line-height: 1;
}
.status-ico-svg {
  width: 14px;
  height: 14px;
  display: block;
}
.side-empty {
  padding: 30px 12px;
}
.qs-entry {
  display: flex;
  align-items: center;
  gap: 8px;
  width: 100%;
  height: 34px;
  padding: 0 8px 0 6px;
  margin-bottom: 6px;
  border: none;
  border-radius: 6px;
  background: transparent;
  color: var(--primary);
  font-size: 14px;
  font-weight: 600;
  text-align: left;
  cursor: pointer;
}
.qs-entry:hover {
  background: var(--row-hover);
}
.qs-entry.active {
  background: var(--row-hover);
  color: var(--primary);
}
.qs-ico {
  flex: none;
  display: inline-flex;
  align-items: center;
  justify-content: center;
  width: 18px;
  height: 18px;
  border-radius: 50%;
  background: var(--primary);
  color: #fff;
  font-size: 11.5px;
  font-weight: 700;
}
.qs-entry-text {
  flex: 1;
  min-width: 0;
}
.examples-block {
  margin-top: 6px;
}
.tree-sep {
  height: 1px;
  margin: 8px 6px;
  background: var(--sidebar-border);
}
.tree-row {
  display: flex;
  align-items: center;
  gap: 7px;
  height: 34px;
  padding: 0 6px;
  border-radius: 6px;
  cursor: pointer;
  user-select: none;
  min-width: 0;
}
.tree-row:hover {
  background: var(--row-hover);
}
.caret {
  width: 14px;
  flex: none;
  color: var(--muted);
  font-size: 12px;
}
.tree-name {
  flex: 1;
  font-size: 14px;
}
.tree-actions {
  display: none;
  gap: 4px;
  flex: none;
}
.tree-row:hover .tree-actions {
  display: flex;
}
.mini {
  border: none;
  background: var(--btn-bg);
  border-radius: 4px;
  font-size: 11.5px;
  padding: 2px 6px;
  cursor: pointer;
  color: var(--text-2);
  box-shadow: 0 0 0 1px var(--border);
}
.mini:hover {
  color: var(--primary);
}
.mini.danger:hover {
  color: var(--danger);
}
.tree-empty {
  color: var(--muted);
  font-size: 12.5px;
  padding: 4px 0 4px 22px;
}
.examples-head .tree-name {
  font-weight: 600;
}
.api-row {
  padding-left: 10px;
}
.api-row.active,
.api-row.active:hover {
  background: var(--primary-soft);
}
.api-row.active .tree-name {
  color: var(--primary);
  font-weight: 600;
}
.examples-api {
  padding-left: 22px;
}
.api-row .method {
  flex: none;
  width: 46px;
  font-size: 12px;
}
.main {
  flex: 1;
  min-width: 0;
  min-height: 0;
  display: flex;
  flex-direction: column;
  background: var(--panel);
}
.workbench-body {
  flex: 1;
  min-height: 0;
  display: flex;
  flex-direction: column;
  overflow: hidden;
}
.workbench-pane {
  flex: 1;
  min-height: 0;
  display: flex;
  flex-direction: column;
  overflow: hidden;
}
.welcome {
  height: 100%;
  gap: 12px;
}
.welcome h3 {
  font-size: 19px;
}
.welcome p {
  max-width: 580px;
  margin: 0;
  font-size: 14px;
  line-height: 1.75;
}
.toast {
  position: fixed;
  top: 66px;
  left: 50%;
  transform: translateX(-50%);
  z-index: 200;
  padding: 10px 18px;
  border-radius: 8px;
  background: var(--toast-info);
  color: #fff;
  font-size: 13.5px;
  box-shadow: 0 8px 24px var(--modal-shadow);
  max-width: 70vw;
}
.toast.ok {
  background: var(--toast-ok);
}
.toast.warn {
  background: var(--toast-err);
}
.toast.err {
  background: var(--toast-err);
}
.toast-enter-active,
.toast-leave-active {
  transition: opacity 0.18s, transform 0.18s;
}
.toast-enter-from,
.toast-leave-to {
  opacity: 0;
  transform: translate(-50%, -6px);
}
.boot-mask {
  position: fixed;
  inset: 0;
  z-index: 300;
  background: var(--boot-mask);
  display: flex;
  align-items: center;
  justify-content: center;
  color: var(--text-2);
  font-size: 15px;
}
</style>
