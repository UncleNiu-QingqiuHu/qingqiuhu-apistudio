<script setup lang="ts">
import { computed, defineAsyncComponent, onMounted, onUnmounted, provide, ref, watch } from "vue";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";
import { api } from "./api";
import { t, toggleLocale, locale } from "./i18n";
import { errText, useAppStore } from "./stores/app";
import { theme, toggleTheme } from "./theme";
import { downloadPercent, initUpdater, updateStatus } from "./updater";
import type { HistoryItem, UpdatePhase, ViewKey } from "./types";
import RequestTab from "./components/RequestTab.vue";
import RequestTabs from "./components/RequestTabs.vue";
import ApiContextMenu from "./components/ApiContextMenu.vue";
import FolderContextMenu from "./components/FolderContextMenu.vue";
import RecentDrawer from "./components/RecentDrawer.vue";
import AppSidebar from "./components/AppSidebar.vue";
import GlobalSearchBox from "./components/GlobalSearchBox.vue";
import ExportDialog from "./dialogs/ExportDialog.vue";
import SharedParamsDialog from "./dialogs/SharedParamsDialog.vue";
import ProjectEditDialog from "./dialogs/ProjectEditDialog.vue";
import ImportDialog from "./dialogs/ImportDialog.vue";
import { paneLayoutKey, usePaneLayout } from "./composables/usePaneLayout";
import { treeSearchKey, useTreeSearch } from "./composables/useTreeSearch";
import { useWorkspaceSync } from "./composables/useWorkspaceSync";

// 视图与小青助理改为异步组件：各自产出独立 chunk，减小主包体积并让首屏只解析工作台
const AiPanel = defineAsyncComponent(() => import("./components/AiPanel.vue"));
const AboutView = defineAsyncComponent(() => import("./views/AboutView.vue"));
const ShareView = defineAsyncComponent(() => import("./views/ShareView.vue"));
const WorkspaceView = defineAsyncComponent(() => import("./views/WorkspaceView.vue"));
const DocsView = defineAsyncComponent(() => import("./views/DocsView.vue"));
const EnvironmentsView = defineAsyncComponent(() => import("./views/EnvironmentsView.vue"));
const FlowsView = defineAsyncComponent(() => import("./views/FlowsView.vue"));
const HistoryView = defineAsyncComponent(() => import("./views/HistoryView.vue"));
const LicenseView = defineAsyncComponent(() => import("./views/LicenseView.vue"));
const MockView = defineAsyncComponent(() => import("./views/MockView.vue"));
const QuickStartView = defineAsyncComponent(() => import("./views/QuickStartView.vue"));
const SettingsView = defineAsyncComponent(() => import("./views/SettingsView.vue"));
const TestsView = defineAsyncComponent(() => import("./views/TestsView.vue"));
const TrashView = defineAsyncComponent(() => import("./views/TrashView.vue"));

const store = useAppStore();
// 搜索与布局状态由 App 统一创建并注入：顶栏搜索框与侧栏树共享同一份搜索条件，侧栏与右栏共享拖拽宽度
const search = useTreeSearch();
provide(treeSearchKey, search);
const layout = usePaneLayout();
provide(paneLayoutKey, layout);
const { railCollapsed, aiOpen, aiWidth, aiDragging, toggleRail, toggleAi, startAiResize, resetAiWidth } = layout;
const { syncLabel, syncTone } = useWorkspaceSync();

const importOpen = ref(false);
const exportOpen = ref(false);
const booted = ref(false);
// 关闭窗口询问弹窗：由 Rust 侧拦截关闭请求后推送 app:close-requested 触发
const closeDialog = ref(false);
const closeRemember = ref(true);
let unlistenClose: UnlistenFn | null = null;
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

const currentViewLabel = computed(() => {
  if (store.currentView === "quickstart") return t("quick.title");
  const item = [...NAV, ...FOOT_NAV].find((n) => n.key === store.currentView);
  return item ? t(item.labelKey) : "";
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
});

onUnmounted(() => {
  unlistenClose?.();
});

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

async function chooseClose(action: "tray" | "exit") {
  try {
    await api.closeDecision(action, closeRemember.value);
    closeDialog.value = false;
  } catch (err) {
    store.notify(errText(err), "err");
  }
}

function switchView(key: ViewKey) {
  store.goto(key);
}

async function onEnvChange(e: Event) {
  const id = Number((e.target as HTMLSelectElement).value);
  await store.selectEnv(id);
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

    <AppSidebar @open-import="importOpen = true" />

    <div class="work">
      <header class="topbar">
        <div class="top-ctl">
          <div class="top-ctl-inner">
          <GlobalSearchBox />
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

.search-filter-btn[aria-expanded="true"] .search-caret {
  transform: rotate(180deg);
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
