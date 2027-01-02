<script setup lang="ts">
import { inject } from "vue";
import { t } from "../i18n";
import { useAppStore } from "../stores/app";
import { treeSearchKey } from "../composables/useTreeSearch";

const store = useAppStore();
const search = inject(treeSearchKey);
if (!search) throw new Error("GlobalSearchBox 必须挂载在 App 内部（缺少搜索状态注入）");
const {
  searchText,
  searchStatus,
  searchFilterOpen,
  searchStatusOptions,
  statusLabel,
  pickSearchStatus,
  setSearchFilterRef,
  setTopSearchRef,
  onSearchFocus,
  onSearchInput,
  onSearchKeydown,
  clearSearch,
  globalSearching,
  resultsOpen,
  searchPopStyle,
  globalError,
  globalResult,
  globalLoading,
  flatHits,
  folderHitBase,
  apiHitBase,
  highlightParts,
  activeHitIndex,
  openSearchProject,
  openSearchFolder,
  openSearchApi,
} = search;
</script>

<template>
          <div :ref="setTopSearchRef" class="top-search">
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
          <div :ref="setSearchFilterRef" class="search-filter">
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
</template>

<style scoped>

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

.search-caret {
  flex: none;
  color: var(--muted);
  transition: transform 0.12s;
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
</style>
