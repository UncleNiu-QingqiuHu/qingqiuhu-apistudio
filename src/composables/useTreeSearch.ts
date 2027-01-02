// 接口树搜索与全局搜索：接口树内按名称/URL/描述与状态过滤，同时跨项目搜索项目、目录与接口，
// 包含防抖、键盘上下选择、命中高亮与目录链定位；独立成 composable 后 App.vue 与侧栏组件共享同一份状态。

import { computed, nextTick, onMounted, onUnmounted, ref, watch, type ComponentPublicInstance, type InjectionKey } from "vue";
import { api } from "../api";
import { t, type MessageKey } from "../i18n";
import { errText, useAppStore } from "../stores/app";
import type {
  ApiDoc,
  Folder,
  GlobalSearchResult,
  SearchApiHit,
  SearchFolderHit,
  SearchProjectHit,
} from "../types";

export function useTreeSearch() {
  const store = useAppStore();

  // 置顶示例接口：目录来自后端的 examples_info，再从对应项目的树快照里取出目录与接口
  const examplesFolder = computed<Folder | null>(() => {
    const ex = store.examples;
    if (!ex) return null;
    const tree = store.trees[ex.project_id];
    const folders = ex.project_id === store.activeProjectId ? store.folders : (tree?.folders ?? []);
    return folders.find((f) => f.id === ex.folder_id) ?? null;
  });
  const examplesApis = computed<ApiDoc[]>(() => {
    const ex = store.examples;
    if (!ex) return [];
    const tree = store.trees[ex.project_id];
    const apis = ex.project_id === store.activeProjectId ? store.apis : (tree?.apis ?? []);
    return apis.filter((a) => a.folder_id === ex.folder_id);
  });
  /** 当前项目的目录清单：示例目录已置顶展示，从项目树里剔除以免重复。 */
  const currentFolders = computed(() => {
    const ex = store.examples;
    return store.folders.filter((f) => !(ex && ex.project_id === store.activeProjectId && f.id === ex.folder_id));
  });
  const rootFolders = computed(() => currentFolders.value.filter((f) => f.parent_id === 0));
  const rootApis = computed(() => store.apis.filter((a) => a.folder_id === 0));

  const searchText = ref("");
  const searchStatus = ref("");
  const SEARCH_STATUSES = ["developing", "done", "modify", "deprecated"] as const;
  const searching = computed(() => searchText.value.trim() !== "" || searchStatus.value !== "");
  const searchFilterOpen = ref(false);
  const searchFilterRef = ref<HTMLElement | null>(null);

  function statusLabel(status: string): string {
    return t(`req.status.${status}` as MessageKey);
  }
  const searchStatusOptions = computed(() => [
    { value: "", label: t("side.searchAll") },
    ...SEARCH_STATUSES.map((s) => ({ value: s as string, label: statusLabel(s) })),
  ]);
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

  function setTopSearchRef(el: Element | ComponentPublicInstance | null) {
    topSearchRef.value = el instanceof HTMLElement ? el : null;
  }

  function setSearchFilterRef(el: Element | ComponentPublicInstance | null) {
    searchFilterRef.value = el instanceof HTMLElement ? el : null;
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

  /** 点外部收起下拉与弹层：捕获阶段判断，避免与冒泡顺序耦合。 */
  function onDocPointerDown(e: PointerEvent) {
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

  onMounted(() => {
    document.addEventListener("pointerdown", onDocPointerDown, true);
    document.addEventListener("scroll", onWindowScrollCapture, true);
    window.addEventListener("resize", onWindowScrollCapture);
  });
  onUnmounted(() => {
    document.removeEventListener("pointerdown", onDocPointerDown, true);
    document.removeEventListener("scroll", onWindowScrollCapture, true);
    window.removeEventListener("resize", onWindowScrollCapture);
    if (searchTimer) window.clearTimeout(searchTimer);
    if (revealTimer) window.clearTimeout(revealTimer);
  });

  return {
    examplesFolder,
    examplesApis,
    currentFolders,
    rootFolders,
    rootApis,
    searchText,
    searchStatus,
    searching,
    searchFilterOpen,
    setSearchFilterRef,
    setTopSearchRef,
    searchStatusOptions,
    statusLabel,
    pickSearchStatus,
    visibleExamples,
    matchedApis,
    visibleFolders,
    visibleRootFolders,
    visibleRootApis,
    searchEmpty,
    globalResult,
    globalLoading,
    globalError,
    activeHitIndex,
    revealFolderIds,
    globalSearching,
    resultsOpen,
    searchPopStyle,
    onSearchFocus,
    onSearchInput,
    flatHits,
    folderHitBase,
    apiHitBase,
    highlightParts,
    revealFolder,
    moveHit,
    openSearchProject,
    openSearchFolder,
    openSearchApi,
    onSearchKeydown,
    clearSearch,
  };
}

export type TreeSearch = ReturnType<typeof useTreeSearch>;
export const treeSearchKey: InjectionKey<TreeSearch> = Symbol("treeSearch");
