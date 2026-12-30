<script setup lang="ts">
import { computed, onMounted, ref } from "vue";
import { errText, useAppStore } from "./stores/app";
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

const NAV: { key: ViewKey; label: string; icon: string }[] = [
  { key: "workbench", label: "接口调试", icon: "⚡" },
  { key: "tests", label: "自动化测试", icon: "✓" },
  { key: "flows", label: "流程测试", icon: "⇉" },
  { key: "mock", label: "Mock 服务", icon: "◍" },
  { key: "history", label: "历史记录", icon: "◷" },
  { key: "agent", label: "AI Agent", icon: "✦" },
  { key: "environments", label: "环境变量", icon: "⚙" },
  { key: "settings", label: "设置", icon: "☰" },
];

const rootFolders = computed(() => store.folders.filter((f) => f.parent_id === 0));
const rootApis = computed(() => store.apis.filter((a) => a.folder_id === 0));
const version = computed(() => store.appInfo?.version ?? "0.0.0");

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
  const name = await store.askText("新建项目", "请输入项目名称", "新项目");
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
  const name = await store.askText("重命名项目", "请输入新的项目名称", p.name);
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
  const name = await store.askText("新建目录", "请输入目录名称", "新建目录");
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
    store.notify("导入完成，已切换到新项目", "ok");
  });
}

function quickStart() {
  store.createTab({ name: "新建请求" });
}
</script>

<template>
  <div class="shell">
    <header class="topbar">
      <div class="brand">
        <span class="logo">青</span>
        <span class="brand-name">青丘湖 API Studio</span>
        <span class="pill info">v{{ version }}</span>
      </div>
      <div class="spacer"></div>
      <div class="row top-ctl">
        <select class="select proj-select" :value="store.activeProjectId" title="当前项目" @change="onProjectChange">
          <option v-if="!store.projects.length" :value="0">暂无项目</option>
          <option v-for="p in store.projects" :key="p.id" :value="p.id">项目：{{ p.name }}</option>
        </select>
        <button class="btn sm" title="新建项目" @click="newProject">+ 项目</button>
        <button class="btn sm" title="重命名当前项目" :disabled="!store.activeProject" @click="renameCurrentProject">改名</button>
        <button class="btn sm danger" title="删除当前项目" :disabled="!store.activeProject" @click="deleteCurrentProject">删除</button>
        <span class="divider"></span>
        <select class="select env-top" :value="store.activeEnvId" title="当前环境" @change="onEnvChange">
          <option v-if="!store.environments.length" :value="0">暂无环境</option>
          <option v-for="e in store.environments" :key="e.id" :value="e.id">环境：{{ e.name }}</option>
        </select>
        <span class="pill" :class="store.mockStatus.running ? 'ok' : ''" title="本地 Mock 服务状态">
          Mock {{ store.mockStatus.running ? `:${store.mockStatus.port}` : "未启动" }}
        </span>
        <span class="divider"></span>
        <button class="btn sm" @click="importOpen = true">导入</button>
        <button class="btn sm" :disabled="!store.activeProject" @click="exportOpen = true">导出</button>
      </div>
    </header>

    <div class="body">
      <nav class="rail">
        <button
          v-for="n in NAV"
          :key="n.key"
          class="rail-item"
          :class="{ active: store.currentView === n.key }"
          :title="n.label"
          @click="switchView(n.key)"
        >
          <span class="rail-icon">{{ n.icon }}</span>
          <span class="rail-label">{{ n.label }}</span>
        </button>
      </nav>

      <aside class="sidebar">
        <div class="side-head">
          <span class="ellipsis side-title" :title="store.activeProject?.name ?? '未选择项目'">
            {{ store.activeProject?.name ?? "未选择项目" }}
          </span>
          <button class="btn xs" title="新建接口" :disabled="!store.activeProject" @click="newRootApi">+ 接口</button>
          <button class="btn xs" title="新建目录" :disabled="!store.activeProject" @click="newRootFolder">+ 目录</button>
        </div>
        <div class="side-scroll">
          <template v-if="store.activeProject">
            <FolderNode v-for="f in rootFolders" :key="f.id" :folder="f" :depth="0" />
            <div v-for="api in rootApis" :key="api.id" class="root-api" @click="openApiRow(api)">
              <span class="method" :class="`m-${api.method}`">{{ api.method }}</span>
              <span class="ellipsis api-name" :title="api.url">{{ api.name }}</span>
              <button class="mini-danger" title="删除接口" @click.stop="store.deleteApi(api)">×</button>
            </div>
            <div v-if="!rootFolders.length && !rootApis.length" class="empty side-empty">
              <span>项目为空</span>
              <button class="btn sm" @click="newRootApi">新建第一个接口</button>
            </div>
          </template>
          <div v-else class="empty side-empty">
            <span>还没有项目</span>
            <button class="btn sm primary" @click="newProject">新建项目</button>
          </div>
        </div>
        <div class="side-foot">
          <span class="muted small">接口 {{ store.apis.length }} 个 · 目录 {{ store.folders.length }} 个</span>
        </div>
      </aside>

      <main class="main">
        <template v-if="store.currentView === 'workbench'">
          <div class="tabbar">
            <div class="tabbar-scroll">
              <div
                v-for="t in store.tabs"
                :key="t.key"
                class="ttab"
                :class="{ active: t.key === store.activeTabKey }"
                :title="t.name"
                @click="store.activeTabKey = t.key"
                @auxclick.middle.prevent="store.closeTabGuarded(t.key)"
              >
                <span class="method" :class="`m-${t.spec.method}`">{{ t.spec.method }}</span>
                <span class="ttab-name ellipsis">{{ t.name }}</span>
                <span v-if="t.dirty" class="dot" title="未保存"></span>
                <span class="ttab-close" title="关闭标签页" @click.stop="store.closeTabGuarded(t.key)">×</span>
              </div>
            </div>
            <button class="btn ghost sm" title="新建请求" @click="quickStart">+ 新建请求</button>
          </div>
          <div class="workbench-body">
            <RequestTab v-if="store.activeTab" :key="store.activeTab.key" :tab="store.activeTab" />
            <div v-else class="empty welcome">
              <h3>开始调试接口</h3>
              <p>从左侧选择已保存的接口，或直接新建一个请求；支持环境变量、预/后执行脚本、断言、代码生成与本地 Mock。</p>
              <div class="row">
                <button class="btn primary" @click="quickStart">新建请求</button>
                <button class="btn" @click="importOpen = true">导入 Postman / OpenAPI</button>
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
          <button class="btn" @click="store.resolveDialog(null)">取消</button>
          <button
            class="btn"
            :class="store.dialog.kind === 'confirm' ? 'danger' : 'primary'"
            @click="store.resolveDialog(store.dialog.kind === 'confirm' ? 'yes' : store.dialog.value)"
          >
            {{ store.dialog.kind === "confirm" ? "确认" : "确定" }}
          </button>
        </div>
      </div>
    </div>

    <div v-if="!booted && !store.toast" class="boot-mask">正在加载本地数据…</div>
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
  height: 44px;
  flex: none;
  display: flex;
  align-items: center;
  gap: 10px;
  padding: 0 12px;
  background: var(--panel);
  border-bottom: 1px solid var(--border);
}
.brand {
  display: flex;
  align-items: center;
  gap: 8px;
}
.logo {
  width: 24px;
  height: 24px;
  border-radius: 6px;
  background: linear-gradient(135deg, #2563eb, #7c3aed);
  color: #fff;
  font-weight: 700;
  font-size: 13px;
  display: inline-flex;
  align-items: center;
  justify-content: center;
}
.brand-name {
  font-weight: 700;
  font-size: 14px;
  letter-spacing: 0.01em;
}
.top-ctl {
  gap: 6px;
}
.proj-select {
  width: 190px;
}
.env-top {
  width: 160px;
}
.divider {
  width: 1px;
  height: 20px;
  background: var(--border);
  margin: 0 2px;
}
.body {
  flex: 1;
  min-height: 0;
  display: flex;
}
.rail {
  width: 76px;
  flex: none;
  background: #1e293b;
  display: flex;
  flex-direction: column;
  padding: 8px 4px;
  gap: 2px;
  overflow-y: auto;
}
.rail-item {
  display: flex;
  flex-direction: column;
  align-items: center;
  gap: 2px;
  padding: 8px 0 7px;
  border: none;
  border-radius: 6px;
  background: transparent;
  color: #94a3b8;
  cursor: pointer;
  font-size: 11.5px;
}
.rail-item:hover {
  background: rgba(255, 255, 255, 0.08);
  color: #e2e8f0;
}
.rail-item.active {
  background: var(--primary);
  color: #fff;
}
.rail-icon {
  font-size: 15px;
  line-height: 1;
}
.rail-label {
  white-space: nowrap;
}
.sidebar {
  width: 272px;
  flex: none;
  background: var(--panel);
  border-right: 1px solid var(--border);
  display: flex;
  flex-direction: column;
  min-height: 0;
}
.side-head {
  display: flex;
  align-items: center;
  gap: 4px;
  padding: 8px 8px 6px 10px;
  border-bottom: 1px solid var(--border);
}
.side-title {
  flex: 1;
  font-weight: 600;
  font-size: 12.5px;
}
.side-scroll {
  flex: 1;
  overflow: auto;
  padding: 6px 4px;
  min-height: 0;
}
.side-foot {
  padding: 6px 10px;
  border-top: 1px solid var(--border);
  flex: none;
}
.side-empty {
  padding: 26px 10px;
}
.root-api {
  display: flex;
  align-items: center;
  gap: 6px;
  height: 27px;
  padding: 0 6px 0 8px;
  border-radius: 4px;
  cursor: pointer;
}
.root-api:hover {
  background: #edf1f7;
}
.root-api .method {
  width: 42px;
  flex: none;
  font-size: 10.5px;
}
.api-name {
  flex: 1;
  font-size: 12.5px;
}
.mini-danger {
  display: none;
  border: none;
  background: transparent;
  color: var(--muted);
  cursor: pointer;
  border-radius: 3px;
  font-size: 13px;
  line-height: 1;
  padding: 2px 4px;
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
  height: 34px;
  flex: none;
  display: flex;
  align-items: center;
  gap: 4px;
  padding: 0 6px 0 0;
  background: #f5f7fa;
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
  gap: 5px;
  padding: 0 8px 0 10px;
  border-right: 1px solid var(--border);
  background: transparent;
  cursor: pointer;
  font-size: 12.5px;
  color: var(--text-2);
  max-width: 200px;
  flex: none;
  user-select: none;
}
.ttab:hover {
  background: #eef1f6;
}
.ttab.active {
  background: var(--panel);
  color: var(--text);
  font-weight: 600;
  box-shadow: inset 0 2px 0 var(--primary);
}
.ttab .method {
  font-size: 10px;
}
.ttab-name {
  max-width: 110px;
}
.dot {
  width: 6px;
  height: 6px;
  border-radius: 50%;
  background: var(--warn);
  flex: none;
}
.ttab-close {
  color: var(--muted);
  padding: 0 2px;
  border-radius: 3px;
  font-size: 13px;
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
  gap: 10px;
}
.welcome h3 {
  font-size: 16px;
}
.welcome p {
  max-width: 520px;
  margin: 0;
  line-height: 1.7;
}
.toast {
  position: fixed;
  top: 54px;
  left: 50%;
  transform: translateX(-50%);
  z-index: 200;
  padding: 8px 16px;
  border-radius: 6px;
  background: #1e293b;
  color: #fff;
  font-size: 12.5px;
  box-shadow: 0 8px 24px rgba(15, 23, 42, 0.28);
  max-width: 70vw;
}
.toast.ok {
  background: #166534;
}
.toast.err {
  background: #b91c1c;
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
  background: rgba(238, 241, 245, 0.86);
  display: flex;
  align-items: center;
  justify-content: center;
  color: var(--text-2);
}
</style>
