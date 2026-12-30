<script setup lang="ts">
import { computed, onMounted, ref } from "vue";
import { t, toggleLocale, locale } from "./i18n";
import { errText, useAppStore } from "./stores/app";
import { theme, toggleTheme } from "./theme";
import type { ApiDoc, ViewKey } from "./types";
import FolderNode from "./components/FolderNode.vue";
import RequestTab from "./components/RequestTab.vue";
import ExportDialog from "./dialogs/ExportDialog.vue";
import ImportDialog from "./dialogs/ImportDialog.vue";
import AgentView from "./views/AgentView.vue";
import EnvironmentsView from "./views/EnvironmentsView.vue";
import FlowsView from "./views/FlowsView.vue";
import HistoryView from "./views/HistoryView.vue";
import MockView from "./views/MockView.vue";
import SettingsView from "./views/SettingsView.vue";
import TestsView from "./views/TestsView.vue";

const store = useAppStore();
const importOpen = ref(false);
const exportOpen = ref(false);
const booted = ref(false);

const NAV: { key: ViewKey; labelKey: Parameters<typeof t>[0]; icon: string }[] = [
  { key: "workbench", labelKey: "nav.workbench", icon: "⚡" },
  { key: "tests", labelKey: "nav.tests", icon: "✓" },
  { key: "flows", labelKey: "nav.flows", icon: "⇉" },
  { key: "mock", labelKey: "nav.mock", icon: "◍" },
  { key: "history", labelKey: "nav.history", icon: "◷" },
  { key: "agent", labelKey: "nav.agent", icon: "✦" },
  { key: "environments", labelKey: "nav.environments", icon: "⚙" },
  { key: "settings", labelKey: "nav.settings", icon: "☰" },
];

const rootFolders = computed(() => store.folders.filter((f) => f.parent_id === 0));
const rootApis = computed(() => store.apis.filter((a) => a.folder_id === 0));
const version = computed(() => store.appInfo?.version ?? "0.0.0");
const themeTitle = computed(() =>
  t("top.toggleThemeTitle", { theme: theme.value === "dark" ? t("top.themeDark") : t("top.themeLight") }),
);

onMounted(async () => {
  await store.bootstrap();
  booted.value = true;
});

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

async function renameCurrentProject() {
  const p = store.activeProject;
  if (!p) return;
  const name = await store.askText(t("app.renameProjectTitle"), t("app.renameProjectPrompt"), p.name);
  if (!name || !name.trim()) return;
  try {
    await store.renameProject(p.id, name.trim());
  } catch (err) {
    store.notify(errText(err), "err");
  }
}

async function deleteCurrentProject() {
  if (!store.activeProject) return;
  try {
    await store.deleteProject(store.activeProject.id);
  } catch (err) {
    store.notify(errText(err), "err");
  }
}

async function newRootFolder() {
  const name = await store.askText(t("app.newFolderTitle"), t("app.newFolderPrompt"), t("app.newFolderDefault"));
  if (!name || !name.trim()) return;
  try {
    await store.createFolder(0, name.trim());
  } catch (err) {
    store.notify(errText(err), "err");
  }
}

function newRootApi() {
  store.createTab({ folderId: 0 });
}

function openApiRow(apiDoc: ApiDoc) {
  store.openApi(apiDoc);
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
    <header class="topbar">
      <div class="brand">
        <img class="logo" src="/logo.svg" alt="青丘湖 API Studio" />
        <span class="brand-name">青丘湖 API Studio</span>
        <span class="pill info">v{{ version }}</span>
      </div>
      <div class="top-ctl">
        <div class="top-ctl-inner">
        <select class="select proj-select" :value="store.activeProjectId" :title="t('top.projectPrefix', { name: store.activeProject?.name ?? '' })" @change="onProjectChange">
          <option v-if="!store.projects.length" :value="0">{{ t("top.noProject") }}</option>
          <option v-for="p in store.projects" :key="p.id" :value="p.id">{{ t("top.projectPrefix", { name: p.name }) }}</option>
        </select>
        <button class="btn sm" :title="t('top.newProject')" @click="newProject">+ {{ t("top.newProjectBtn") }}</button>
        <button class="btn sm" :title="t('top.renameProject')" :disabled="!store.activeProject" @click="renameCurrentProject">{{ t("top.rename") }}</button>
        <button class="btn sm danger" :title="t('top.deleteProject')" :disabled="!store.activeProject" @click="deleteCurrentProject">{{ t("common.delete") }}</button>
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
        <button class="btn sm icon-toggle" :title="themeTitle" :aria-label="themeTitle" @click="toggleTheme">
          <span>{{ theme === "dark" ? "☀" : "☾" }}</span>
        </button>
        <button class="btn sm lang-toggle" :title="t('top.langTitle')" :aria-label="t('top.langTitle')" @click="toggleLocale">
          {{ locale === "en" ? "中" : "EN" }}
        </button>
      </div>
    </header>

    <div class="body">
      <nav class="rail">
        <button
          v-for="n in NAV"
          :key="n.key"
          class="rail-item"
          :class="{ active: store.currentView === n.key }"
          :title="t(n.labelKey)"
          @click="switchView(n.key)"
        >
          <span class="rail-icon">{{ n.icon }}</span>
          <span class="rail-label">{{ t(n.labelKey) }}</span>
        </button>
      </nav>

      <aside class="sidebar">
        <div class="side-head">
          <span class="ellipsis side-title" :title="store.activeProject?.name ?? t('side.noProject')">
            {{ store.activeProject?.name ?? t("side.noProject") }}
          </span>
          <button class="btn xs" :title="t('side.newApiTitle')" :disabled="!store.activeProject" @click="newRootApi">+ {{ t("side.btnApi") }}</button>
          <button class="btn xs" :title="t('side.newFolderTitle')" :disabled="!store.activeProject" @click="newRootFolder">+ {{ t("side.btnFolder") }}</button>
        </div>
        <div class="side-scroll">
          <template v-if="store.activeProject">
            <FolderNode v-for="f in rootFolders" :key="f.id" :folder="f" :depth="0" />
            <div v-for="api in rootApis" :key="api.id" class="root-api" @click="openApiRow(api)">
              <span class="method" :class="`m-${api.method}`">{{ api.method }}</span>
              <span class="ellipsis api-name" :title="api.url">{{ api.name }}</span>
              <button class="mini-danger" :title="t('side.deleteApiTitle')" @click.stop="store.deleteApi(api)">×</button>
            </div>
            <div v-if="!rootFolders.length && !rootApis.length" class="empty side-empty">
              <span>{{ t("side.projectEmpty") }}</span>
              <button class="btn sm" @click="newRootApi">{{ t("side.firstApi") }}</button>
            </div>
          </template>
          <div v-else class="empty side-empty">
            <span>{{ t("side.noProjects") }}</span>
            <button class="btn sm primary" @click="newProject">{{ t("top.newProject") }}</button>
          </div>
        </div>
        <div class="side-foot">
          <span class="muted small">{{ t("side.foot", { apis: store.apis.length, folders: store.folders.length }) }}</span>
        </div>
      </aside>

      <main class="main">
        <template v-if="store.currentView === 'workbench'">
          <div class="tabbar">
            <div class="tabbar-scroll">
              <div
                v-for="tk in store.tabs"
                :key="tk.key"
                class="ttab"
                :class="{ active: tk.key === store.activeTabKey }"
                :title="tk.name"
                @click="store.activeTabKey = tk.key"
                @auxclick.middle.prevent="store.closeTabGuarded(tk.key)"
              >
                <span class="method" :class="`m-${tk.spec.method}`">{{ tk.spec.method }}</span>
                <span class="ttab-name ellipsis">{{ tk.name }}</span>
                <span v-if="tk.dirty" class="dot" :title="t('tab.unsavedTitle')"></span>
                <span class="ttab-close" :title="t('tab.closeTitle')" @click.stop="store.closeTabGuarded(tk.key)">×</span>
              </div>
            </div>
            <button class="btn ghost sm" :title="t('tab.newRequest')" @click="quickStart">+ {{ t("tab.newRequest") }}</button>
          </div>
          <div class="workbench-body">
            <RequestTab v-if="store.activeTab" :key="store.activeTab.key" :tab="store.activeTab" />
            <div v-else class="empty welcome">
              <h3>{{ t("welcome.title") }}</h3>
              <p>{{ t("welcome.desc") }}</p>
              <div class="row">
                <button class="btn primary" @click="quickStart">{{ t("app.newRequest") }}</button>
                <button class="btn" @click="importOpen = true">{{ t("welcome.import") }}</button>
              </div>
            </div>
          </div>
        </template>
        <TestsView v-else-if="store.currentView === 'tests'" />
        <FlowsView v-else-if="store.currentView === 'flows'" />
        <MockView v-else-if="store.currentView === 'mock'" />
        <HistoryView v-else-if="store.currentView === 'history'" />
        <AgentView v-else-if="store.currentView === 'agent'" />
        <EnvironmentsView v-else-if="store.currentView === 'environments'" />
        <SettingsView v-else />
      </main>
    </div>

    <ImportDialog v-model:open="importOpen" @imported="onImported" />
    <ExportDialog v-model:open="exportOpen" :project-id="store.activeProjectId" :project-name="store.activeProject?.name ?? ''" />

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

    <div v-if="!booted && !store.toast" class="boot-mask">{{ t("boot.loading") }}</div>
  </div>
</template>

<style scoped>
.shell {
  display: flex;
  flex-direction: column;
  height: 100%;
  background: var(--bg);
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
.brand {
  display: flex;
  align-items: center;
  gap: 9px;
  flex: none;
}
.logo {
  width: 30px;
  height: 30px;
  border-radius: 7px;
  display: block;
  flex: none;
}
.brand-name {
  font-weight: 700;
  font-size: 16px;
  letter-spacing: 0.01em;
  white-space: nowrap;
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
  margin-left: auto;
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
.proj-select {
  width: 200px;
}
.env-top {
  width: 160px;
}
@media (max-width: 1380px) {
  .brand-name {
    display: none;
  }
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
.rail {
  width: 92px;
  flex: none;
  background: var(--rail-bg);
  border-right: 1px solid var(--rail-border);
  display: flex;
  flex-direction: column;
  padding: 10px 6px;
  gap: 4px;
  overflow-y: auto;
  transition: background 0.15s, border-color 0.15s;
}
.rail-item {
  display: flex;
  flex-direction: column;
  align-items: center;
  gap: 4px;
  padding: 10px 0 9px;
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
.sidebar {
  width: 304px;
  flex: none;
  background: var(--sidebar-bg);
  border-right: 1px solid var(--sidebar-border);
  display: flex;
  flex-direction: column;
  min-height: 0;
  transition: background 0.15s, border-color 0.15s;
}
.side-head {
  display: flex;
  align-items: center;
  gap: 6px;
  height: 52px;
  padding: 0 10px 0 14px;
  border-bottom: 1px solid var(--sidebar-border);
  flex: none;
}
.side-title {
  flex: 1;
  font-weight: 650;
  font-size: 14px;
}
.side-scroll {
  flex: 1;
  overflow: auto;
  padding: 8px 6px;
  min-height: 0;
}
.side-foot {
  padding: 8px 14px;
  border-top: 1px solid var(--sidebar-border);
  flex: none;
}
.side-empty {
  padding: 30px 12px;
}
.root-api {
  display: flex;
  align-items: center;
  gap: 8px;
  height: 34px;
  padding: 0 8px 0 10px;
  border-radius: 6px;
  cursor: pointer;
}
.root-api:hover {
  background: var(--row-hover);
}
.root-api .method {
  width: 48px;
  flex: none;
  font-size: 12px;
}
.api-name {
  flex: 1;
  font-size: 13.5px;
}
.mini-danger {
  display: none;
  border: none;
  background: transparent;
  color: var(--muted);
  cursor: pointer;
  border-radius: 4px;
  font-size: 15px;
  line-height: 1;
  padding: 2px 6px;
}
.root-api:hover .mini-danger {
  display: inline-block;
}
.mini-danger:hover {
  color: var(--danger);
  background: var(--danger-soft);
}
.main {
  flex: 1;
  min-width: 0;
  min-height: 0;
  display: flex;
  flex-direction: column;
  background: var(--panel);
}
.tabbar {
  height: 42px;
  flex: none;
  display: flex;
  align-items: center;
  gap: 6px;
  padding: 0 8px 0 0;
  background: var(--tabbar-bg);
  border-bottom: 1px solid var(--border);
}
.tabbar-scroll {
  flex: 1;
  min-width: 0;
  display: flex;
  align-items: stretch;
  overflow-x: auto;
  overflow-y: hidden;
}
.ttab {
  display: flex;
  align-items: center;
  gap: 6px;
  padding: 0 10px 0 12px;
  border-right: 1px solid var(--border);
  background: transparent;
  cursor: pointer;
  font-size: 13.5px;
  color: var(--text-2);
  max-width: 240px;
  flex: none;
  user-select: none;
}
.ttab:hover {
  background: var(--ttab-hover);
}
.ttab.active {
  background: var(--panel);
  color: var(--text);
  font-weight: 600;
  box-shadow: inset 0 2px 0 var(--primary);
}
.ttab .method {
  font-size: 11.5px;
}
.ttab-name {
  max-width: 150px;
}
.dot {
  width: 7px;
  height: 7px;
  border-radius: 50%;
  background: var(--warn);
  flex: none;
}
.ttab-close {
  color: var(--muted);
  padding: 0 3px;
  border-radius: 4px;
  font-size: 15px;
  line-height: 1;
}
.ttab-close:hover {
  color: var(--danger);
  background: var(--danger-soft);
}
.workbench-body {
  flex: 1;
  min-height: 0;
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
  background: var(--toast-bg);
  color: #fff;
  font-size: 13.5px;
  box-shadow: 0 8px 24px var(--modal-shadow);
  max-width: 70vw;
}
.toast.ok {
  background: var(--toast-ok);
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
