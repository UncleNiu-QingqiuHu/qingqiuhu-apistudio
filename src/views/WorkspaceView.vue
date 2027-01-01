<script setup lang="ts">
import { computed, onMounted, onUnmounted, ref } from "vue";
import { api } from "../api";
import { t } from "../i18n";
import { errText, useAppStore } from "../stores/app";
import type {
  ChangedFile,
  CommitEntry,
  IndexSummary,
  SyncOutcome,
  VerifyReport,
  Workspace,
  WorkspaceStatus,
} from "../types";

const store = useAppStore();

// 工作区列表与当前选中
const workspaces = ref<Workspace[]>([]);
const selectedId = ref(0);
const listBusy = ref(false);

// 当前工作区状态与 Git 信息
const status = ref<WorkspaceStatus | null>(null);
const statusBusy = ref(false);
const conflicts = ref<string[]>([]);
const log = ref<CommitEntry[]>([]);
const logBusy = ref(false);

// 操作态与提示
const busy = ref("");
const syncMessage = ref("");
const pullNeedsMerge = ref(false);
const pushError = ref("");
const diffPath = ref("");
const diffText = ref("");
const diffError = ref("");
const diffBusy = ref(false);
const commitMessage = ref("");
const commitError = ref("");
const restorePath = ref("");
const verifyReport = ref<VerifyReport | null>(null);
const reindexSummary = ref<IndexSummary | null>(null);
const externalNotice = ref(false);
const reloadBusy = ref(false);

// 新建 / 附加 / 克隆的小表单
type FormKind = "" | "init" | "add" | "clone";
const formKind = ref<FormKind>("");
const initPath = ref("");
const initName = ref("");
const addPath = ref("");
const cloneUrl = ref("");
const clonePath = ref("");

const selected = computed(() => workspaces.value.find((w) => w.id === selectedId.value) ?? null);
const collabOn = computed(() => {
  const st = status.value;
  if (st && st.workspace_id === selectedId.value) return st.collab;
  return !!selected.value?.collab;
});
const files = computed<ChangedFile[]>(() =>
  status.value && status.value.workspace_id === selectedId.value ? status.value.files : [],
);
const merging = computed(
  () => !!status.value && status.value.workspace_id === selectedId.value && status.value.merging,
);
const conflictSet = computed(() => new Set(conflicts.value));
const aheadBehind = computed(() => {
  const st = status.value;
  if (!st || st.workspace_id !== selectedId.value) return "";
  if (st.ahead || st.behind) return t("workspace.aheadBehind", { ahead: st.ahead, behind: st.behind });
  return t("workspace.clean");
});

function formatTime(value: string): string {
  if (!value) return "";
  const m = value.match(/^(\d{4})-(\d{2})-(\d{2})[T ](\d{2}):(\d{2})/);
  if (m) return `${m[1]}-${m[2]}-${m[3]} ${m[4]}:${m[5]}`;
  const d = new Date(value);
  if (Number.isNaN(d.getTime())) return value;
  const pad = (n: number) => String(n).padStart(2, "0");
  return `${d.getFullYear()}-${pad(d.getMonth() + 1)}-${pad(d.getDate())} ${pad(d.getHours())}:${pad(d.getMinutes())}`;
}

function shortHash(hash: string): string {
  return hash ? hash.slice(0, 8) : "";
}

function isConflicted(path: string): boolean {
  return conflictSet.value.has(path);
}

function fileTone(f: ChangedFile): string {
  if (f.conflicted || isConflicted(f.path)) return "err";
  const s = (f.status || "").trim().toUpperCase();
  if (s.includes("U")) return "err";
  if (s.includes("?")) return "ok";
  if (s.startsWith("A")) return "ok";
  if (s.includes("D")) return "warn";
  return "info";
}

function toggleForm(kind: FormKind) {
  formKind.value = formKind.value === kind ? "" : kind;
}

/** 重新拉取全部项目与接口树、环境，保持当前项目不变。 */
async function reloadAppData() {
  try {
    await store.reloadProjects();
    await Promise.all([store.reloadTree(), store.refreshEnvironments()]);
    await store.syncActiveEnv();
    if (!store.environments.length) store.notify(t("workspace.noEnvHint"), "warn");
  } catch (e) {
    store.notify(errText(e), "err");
  }
}

async function refreshStatus() {
  const id = selectedId.value;
  if (!id) return;
  statusBusy.value = true;
  try {
    const st = await api.workspaceStatus(id);
    if (id === selectedId.value) status.value = st;
  } catch (e) {
    store.notify(errText(e), "err");
  } finally {
    statusBusy.value = false;
  }
}

async function loadConflicts() {
  const id = selectedId.value;
  if (!id) return;
  try {
    const list = await api.workspaceConflicts(id);
    if (id === selectedId.value) conflicts.value = list;
  } catch (e) {
    store.notify(errText(e), "err");
  }
}

async function loadLog() {
  const id = selectedId.value;
  if (!id) return;
  logBusy.value = true;
  try {
    const list = await api.workspaceLog(id, 50);
    if (id === selectedId.value) log.value = list;
  } catch (e) {
    store.notify(errText(e), "err");
  } finally {
    logBusy.value = false;
  }
}

/** 清空与当前选中工作区绑定的临时结果，用于切换工作区或整体重载。 */
function resetSelectedState() {
  diffPath.value = "";
  diffText.value = "";
  diffError.value = "";
  syncMessage.value = "";
  pullNeedsMerge.value = false;
  pushError.value = "";
  commitError.value = "";
  verifyReport.value = null;
  reindexSummary.value = null;
  externalNotice.value = false;
  conflicts.value = [];
  log.value = [];
  status.value = null;
}

async function loadSelected() {
  resetSelectedState();
  if (!selectedId.value) return;
  await refreshStatus();
  if (collabOn.value) {
    await Promise.all([loadConflicts(), loadLog()]);
  }
}

async function loadWorkspaces(preferId?: number) {
  listBusy.value = true;
  try {
    const list = await api.workspaceList();
    workspaces.value = list;
    if (preferId && list.some((w) => w.id === preferId)) selectedId.value = preferId;
    else if (!list.some((w) => w.id === selectedId.value)) selectedId.value = list[0]?.id ?? 0;
  } catch (e) {
    store.notify(errText(e), "err");
  } finally {
    listBusy.value = false;
  }
  await loadSelected();
}

async function selectWorkspace(id: number) {
  if (id === selectedId.value) return;
  if (busy.value || listBusy.value || reloadBusy.value) return;
  selectedId.value = id;
  await loadSelected();
}

/** 刷新状态：同步工作区列表（协作态可能被外部改变）、状态、冲突与历史，不清空校验与索引结果。 */
async function doRefresh() {
  if (busy.value) return;
  busy.value = "refresh";
  try {
    const list = await api.workspaceList();
    workspaces.value = list;
    if (!list.some((w) => w.id === selectedId.value)) {
      selectedId.value = list[0]?.id ?? 0;
      resetSelectedState();
    }
    await refreshStatus();
    if (collabOn.value) await Promise.all([loadConflicts(), loadLog()]);
  } catch (e) {
    store.notify(errText(e), "err");
  } finally {
    busy.value = "";
  }
}

async function doInit() {
  const path = initPath.value.trim();
  const name = initName.value.trim();
  if (!path) {
    store.notify(t("workspace.needPath"), "err");
    return;
  }
  if (busy.value) return;
  busy.value = "init";
  try {
    const w = await api.workspaceInit(path, name);
    store.notify(t("workspace.created", { name: w.name }), "ok");
    formKind.value = "";
    initPath.value = "";
    initName.value = "";
    await loadWorkspaces(w.id);
  } catch (e) {
    store.notify(errText(e), "err");
  } finally {
    busy.value = "";
  }
}

async function doAdd() {
  const path = addPath.value.trim();
  if (!path) {
    store.notify(t("workspace.needPath"), "err");
    return;
  }
  if (busy.value) return;
  busy.value = "add";
  try {
    const w = await api.workspaceAdd(path);
    store.notify(t("workspace.added", { name: w.name }), "ok");
    formKind.value = "";
    addPath.value = "";
    await loadWorkspaces(w.id);
    await reloadAppData();
  } catch (e) {
    store.notify(errText(e), "err");
  } finally {
    busy.value = "";
  }
}

async function doClone() {
  const url = cloneUrl.value.trim();
  const path = clonePath.value.trim();
  if (!url) {
    store.notify(t("workspace.needUrl"), "err");
    return;
  }
  if (!path) {
    store.notify(t("workspace.needPath"), "err");
    return;
  }
  if (busy.value) return;
  busy.value = "clone";
  try {
    const w = await api.workspaceClone(url, path);
    store.notify(t("workspace.cloned", { name: w.name }), "ok");
    formKind.value = "";
    cloneUrl.value = "";
    clonePath.value = "";
    await loadWorkspaces(w.id);
    await reloadAppData();
  } catch (e) {
    store.notify(errText(e), "err");
  } finally {
    busy.value = "";
  }
}

async function doEnableCollab() {
  const ws = selected.value;
  if (!ws || busy.value) return;
  const ok = await store.askConfirm(
    t("workspace.enableConfirm", { name: ws.name, path: ws.path }),
    t("workspace.enableCollab"),
  );
  if (!ok) return;
  busy.value = "enable";
  try {
    const w = await api.workspaceEnableCollab(ws.id);
    store.notify(t("workspace.enabled", { name: w.name }), "ok");
    await loadWorkspaces(w.id);
  } catch (e) {
    store.notify(errText(e), "err");
  } finally {
    busy.value = "";
  }
}

async function doReindex() {
  const id = selectedId.value;
  if (!id || busy.value) return;
  busy.value = "reindex";
  try {
    reindexSummary.value = await api.workspaceReindex(id);
    store.notify(t("workspace.reindexed"), "ok");
    await reloadAppData();
    await refreshStatus();
  } catch (e) {
    store.notify(errText(e), "err");
  } finally {
    busy.value = "";
  }
}

async function doVerify() {
  const id = selectedId.value;
  if (!id || busy.value) return;
  busy.value = "verify";
  try {
    const report = await api.workspaceVerify(id);
    verifyReport.value = report;
    const clean = report.format_ok && !report.dangling.length && !report.invalid_files.length;
    store.notify(clean ? t("workspace.verifyClean") : t("workspace.verifyFound"), clean ? "ok" : "warn");
  } catch (e) {
    store.notify(errText(e), "err");
  } finally {
    busy.value = "";
  }
}

/** 统一处理拉取 / 合并结果：给出中文提示并按结果刷新状态、冲突与索引数据。 */
async function afterOutcome(res: SyncOutcome, kind: "pull" | "merge") {
  const msg = (res.message || "").trim();
  pullNeedsMerge.value = res.outcome === "merge_required" && kind === "pull";
  let text = "";
  let level: "ok" | "info" | "warn" | "err" = "info";
  switch (res.outcome) {
    case "up_to_date":
      text = t("workspace.outcomeUpToDate");
      level = "ok";
      break;
    case "fast_forward":
      text = msg || t("workspace.outcomeFastForward");
      level = "ok";
      break;
    case "merge_required":
      text = msg || t("workspace.outcomeMergeRequired");
      level = "warn";
      break;
    case "merged":
      text = msg || t("workspace.outcomeMerged");
      level = "ok";
      break;
    case "conflict":
      text = msg || t("workspace.outcomeConflict");
      level = "err";
      break;
    default:
      text = msg || t("workspace.syncDone");
      level = "info";
  }
  syncMessage.value = text;
  store.notify(text, level);
  await refreshStatus();
  if (res.outcome === "fast_forward" || res.outcome === "merged") {
    await reloadAppData();
    if (collabOn.value) await Promise.all([loadConflicts(), loadLog()]);
  } else if (res.outcome === "conflict") {
    await loadConflicts();
  }
}

async function doPull() {
  const id = selectedId.value;
  if (!id || busy.value) return;
  busy.value = "pull";
  syncMessage.value = "";
  pullNeedsMerge.value = false;
  try {
    const res = await api.workspacePull(id);
    await afterOutcome(res, "pull");
  } catch (e) {
    syncMessage.value = errText(e);
    store.notify(syncMessage.value, "err");
  } finally {
    busy.value = "";
  }
}

async function doMerge() {
  const id = selectedId.value;
  if (!id || busy.value) return;
  busy.value = "merge";
  pullNeedsMerge.value = false;
  try {
    const res = await api.workspaceMerge(id);
    await afterOutcome(res, "merge");
  } catch (e) {
    syncMessage.value = errText(e);
    store.notify(syncMessage.value, "err");
  } finally {
    busy.value = "";
  }
}

async function doAbortMerge() {
  const id = selectedId.value;
  if (!id || busy.value) return;
  const ok = await store.askConfirm(t("workspace.abortConfirm"), t("workspace.abortMerge"));
  if (!ok) return;
  busy.value = "abort";
  try {
    await api.workspaceAbortMerge(id);
    store.notify(t("workspace.aborted"), "warn");
    syncMessage.value = "";
    pullNeedsMerge.value = false;
    await refreshStatus();
    await loadConflicts();
  } catch (e) {
    store.notify(errText(e), "err");
  } finally {
    busy.value = "";
  }
}

async function doPush() {
  const id = selectedId.value;
  if (!id || busy.value) return;
  busy.value = "push";
  pushError.value = "";
  try {
    const out = await api.workspacePush(id);
    store.notify(out.trim() || t("workspace.pushed"), "ok");
    await refreshStatus();
  } catch (e) {
    pushError.value = errText(e);
    store.notify(pushError.value, "err");
  } finally {
    busy.value = "";
  }
}

async function showDiff(path: string) {
  const id = selectedId.value;
  if (!id || diffBusy.value) return;
  diffBusy.value = true;
  diffPath.value = path;
  diffText.value = "";
  diffError.value = "";
  try {
    diffText.value = await api.workspaceDiff(id, path);
  } catch (e) {
    diffError.value = errText(e);
    store.notify(diffError.value, "err");
  } finally {
    diffBusy.value = false;
  }
}

function closeDiff() {
  diffPath.value = "";
  diffText.value = "";
  diffError.value = "";
}

async function resolveFile(path: string, side: "ours" | "theirs" | "staged") {
  const id = selectedId.value;
  if (!id || busy.value) return;
  busy.value = `resolve:${path}:${side}`;
  try {
    await api.workspaceResolve(id, path, side);
    store.notify(t("workspace.resolved", { path }), "ok");
    if (diffPath.value === path) closeDiff();
    await Promise.all([refreshStatus(), loadConflicts()]);
  } catch (e) {
    store.notify(errText(e), "err");
  } finally {
    busy.value = "";
  }
}

async function doCommit() {
  const id = selectedId.value;
  const message = commitMessage.value.trim();
  if (!id || !message || busy.value) return;
  busy.value = "commit";
  commitError.value = "";
  try {
    await api.workspaceCommit(id, message);
    commitMessage.value = "";
    store.notify(t("workspace.committed"), "ok");
    await Promise.all([refreshStatus(), loadLog()]);
  } catch (e) {
    commitError.value = errText(e);
    store.notify(commitError.value, "err");
  } finally {
    busy.value = "";
  }
}

async function doRestore() {
  const id = selectedId.value;
  const path = restorePath.value.trim();
  if (!id || busy.value) return;
  if (!path) {
    store.notify(t("workspace.needPath"), "err");
    return;
  }
  const ok = await store.askConfirm(t("workspace.restoreConfirm", { path }), t("workspace.restore"));
  if (!ok) return;
  busy.value = "restore";
  try {
    await api.workspaceRestoreFile(id, path);
    store.notify(t("workspace.restored", { path }), "ok");
    await reloadAppData();
    await refreshStatus();
    if (collabOn.value) await Promise.all([loadConflicts(), loadLog()]);
  } catch (e) {
    store.notify(errText(e), "err");
  } finally {
    busy.value = "";
  }
}

// ---------- 外部变化探测与重载 ----------

/** 是否存在未保存编辑的标签页（RequestTabState.dirty 由 store 维护）。 */
function hasDirtyTab(): boolean {
  return store.tabs.some((tab) => tab.dirty);
}

/** 重建当前工作区索引并刷新界面数据。 */
async function doReload() {
  const id = selectedId.value;
  if (!id || reloadBusy.value) return;
  reloadBusy.value = true;
  try {
    reindexSummary.value = await api.workspaceReindex(id);
    externalNotice.value = false;
    await reloadAppData();
    await refreshStatus();
    if (collabOn.value) await Promise.all([loadConflicts(), loadLog()]);
    store.notify(t("workspace.reloaded"), "ok");
  } catch (e) {
    store.notify(errText(e), "err");
  } finally {
    reloadBusy.value = false;
  }
}

async function onReloadClick() {
  if (hasDirtyTab()) {
    const ok = await store.askConfirm(t("workspace.reloadDirtyConfirm"), t("workspace.reload"));
    if (!ok) return;
  }
  await doReload();
}

let pollTimer: number | null = null;
let polling = false;

async function checkExternal() {
  const id = selectedId.value;
  const ws = selected.value;
  if (!id || !ws || polling || busy.value || reloadBusy.value) return;
  if (!ws.collab && !collabOn.value) return;
  polling = true;
  try {
    const changed = await api.workspacePoll(id);
    if (!changed || id !== selectedId.value) return;
    if (hasDirtyTab()) {
      // 有未保存编辑：只挂顶部提示条，不自动重建也不做任何自动保存回写，
      // 由用户保存或放弃后自行点击重载。
      externalNotice.value = true;
      return;
    }
    await doReload();
  } catch {
    /* 后台轮询失败保持静默，避免每 30 秒弹出一次错误提示 */
  } finally {
    polling = false;
  }
}

function onWindowFocus() {
  void checkExternal();
}

onMounted(() => {
  void loadWorkspaces();
  pollTimer = window.setInterval(() => {
    void checkExternal();
  }, 30_000);
  window.addEventListener("focus", onWindowFocus);
});

onUnmounted(() => {
  if (pollTimer !== null) {
    window.clearInterval(pollTimer);
    pollTimer = null;
  }
  window.removeEventListener("focus", onWindowFocus);
});
</script>

<template>
  <div class="view">
    <div class="view-head">
      <h3>{{ t("workspace.title") }}</h3>
      <span class="muted small">{{ t("workspace.subtitle") }}</span>
      <span class="spacer"></span>
      <button class="btn sm" :disabled="listBusy" @click="doRefresh">{{ t("common.refresh") }}</button>
    </div>

    <div class="collab-scroll">
      <div v-if="externalNotice" class="ws-banner">
        <span class="ws-banner-text">{{ t("workspace.externalDirty") }}</span>
        <span class="spacer"></span>
        <button class="btn xs primary" :disabled="reloadBusy" @click="onReloadClick">
          {{ reloadBusy ? t("workspace.reloading") : t("workspace.reload") }}
        </button>
      </div>

      <div class="ws-layout">
        <!-- 左：工作区列表与新建入口 -->
        <section class="panel collab-card ws-side">
          <div class="collab-card-head">
            <span>{{ t("workspace.listTitle") }}</span>
            <span class="pill">{{ workspaces.length }}</span>
          </div>
          <div class="collab-card-body">
            <div class="row wrap">
              <button class="btn sm primary" @click="toggleForm('init')">{{ t("workspace.new") }}</button>
              <button class="btn sm" @click="toggleForm('add')">{{ t("workspace.attach") }}</button>
              <button class="btn sm" @click="toggleForm('clone')">{{ t("workspace.clone") }}</button>
            </div>

            <div v-if="formKind === 'init'" class="ws-form">
              <div class="field">
                <label>{{ t("workspace.path") }}</label>
                <input v-model="initPath" class="input mono" :placeholder="t('workspace.initPathPh')" />
              </div>
              <div class="field">
                <label>{{ t("workspace.name") }}</label>
                <input v-model="initName" class="input" :placeholder="t('workspace.initNamePh')" />
              </div>
              <div class="row">
                <button class="btn sm primary" :disabled="busy === 'init'" @click="doInit">
                  {{ busy === "init" ? t("workspace.working") : t("workspace.createBtn") }}
                </button>
                <button class="btn sm" @click="formKind = ''">{{ t("common.cancel") }}</button>
              </div>
            </div>

            <div v-else-if="formKind === 'add'" class="ws-form">
              <div class="field">
                <label>{{ t("workspace.path") }}</label>
                <input v-model="addPath" class="input mono" :placeholder="t('workspace.attachPathPh')" />
              </div>
              <div class="row">
                <button class="btn sm primary" :disabled="busy === 'add'" @click="doAdd">
                  {{ busy === "add" ? t("workspace.working") : t("workspace.attachBtn") }}
                </button>
                <button class="btn sm" @click="formKind = ''">{{ t("common.cancel") }}</button>
              </div>
            </div>

            <div v-else-if="formKind === 'clone'" class="ws-form">
              <div class="field">
                <label>{{ t("workspace.cloneUrl") }}</label>
                <input v-model="cloneUrl" class="input mono" :placeholder="t('workspace.cloneUrlPh')" />
              </div>
              <div class="field">
                <label>{{ t("workspace.clonePath") }}</label>
                <input v-model="clonePath" class="input mono" :placeholder="t('workspace.clonePathPh')" />
              </div>
              <div class="row">
                <button class="btn sm primary" :disabled="busy === 'clone'" @click="doClone">
                  {{ busy === "clone" ? t("workspace.working") : t("workspace.cloneBtn") }}
                </button>
                <button class="btn sm" @click="formKind = ''">{{ t("common.cancel") }}</button>
              </div>
            </div>

            <div v-if="!workspaces.length" class="empty ws-empty">
              {{ listBusy ? t("workspace.loading") : t("workspace.empty") }}
            </div>
            <div v-else class="ws-list">
              <button
                v-for="w in workspaces"
                :key="w.id"
                type="button"
                class="ws-item"
                :class="{ active: w.id === selectedId }"
                :title="w.path"
                @click="selectWorkspace(w.id)"
              >
                <span class="ws-item-name ellipsis">{{ w.name }}</span>
                <span class="ws-item-path ellipsis mono">{{ w.path }}</span>
                <span class="ws-item-badges">
                  <span class="pill" :class="w.collab ? 'ok' : ''">
                    {{ w.collab ? t("workspace.collabOn") : t("workspace.collabOff") }}
                  </span>
                </span>
              </button>
            </div>
          </div>
        </section>

        <!-- 右：工作区详情 -->
        <section class="panel collab-card ws-main">
          <div v-if="!selected" class="collab-card-body">
            <div class="empty ws-empty">{{ t("workspace.noSelection") }}</div>
          </div>
          <template v-else>
            <div class="collab-card-head">
              <span class="ellipsis" :title="selected.name">{{ selected.name }}</span>
              <span class="pill" :class="collabOn ? 'ok' : ''">
                {{ collabOn ? t("workspace.collabOn") : t("workspace.collabOff") }}
              </span>
              <span class="spacer"></span>
              <button
                v-if="!collabOn"
                class="btn xs primary"
                :title="t('workspace.enableDesc')"
                :disabled="busy === 'enable'"
                @click="doEnableCollab"
              >
                {{ busy === "enable" ? t("workspace.working") : t("workspace.enableCollab") }}
              </button>
              <button class="btn xs" :disabled="listBusy || !!busy" @click="doRefresh">
                {{ t("workspace.refreshStatus") }}
              </button>
              <button class="btn xs" :disabled="busy === 'reindex'" @click="doReindex">
                {{ busy === "reindex" ? t("workspace.working") : t("workspace.reindex") }}
              </button>
              <button class="btn xs" :disabled="busy === 'verify'" @click="doVerify">
                {{ busy === "verify" ? t("workspace.working") : t("workspace.verify") }}
              </button>
            </div>

            <div class="collab-card-body">
              <div class="ws-meta">
                <div class="ws-meta-row">
                  <span class="ws-meta-key">{{ t("workspace.path") }}</span>
                  <span class="mono small ellipsis" :title="selected.path">{{ selected.path }}</span>
                </div>
                <div class="ws-meta-row">
                  <span class="ws-meta-key">{{ t("workspace.branch") }}</span>
                  <span class="mono small">{{ status?.branch || selected.branch || "—" }}</span>
                </div>
                <div class="ws-meta-row">
                  <span class="ws-meta-key">{{ t("workspace.remote") }}</span>
                  <span class="mono small ellipsis" :title="selected.remote_url">{{ selected.remote_url || "—" }}</span>
                </div>
              </div>

              <div v-if="reindexSummary" class="about-alert ok" style="margin-top: 0">
                {{
                  t("workspace.reindexSummary", {
                    projects: reindexSummary.projects,
                    folders: reindexSummary.folders,
                    apis: reindexSummary.apis,
                    environments: reindexSummary.environments,
                    mock_rules: reindexSummary.mock_rules,
                    test_cases: reindexSummary.test_cases,
                    test_suites: reindexSummary.test_suites,
                    flows: reindexSummary.flows,
                  })
                }}
                <span v-if="reindexSummary.skipped_files.length">
                  {{ t("workspace.skippedFiles", { n: reindexSummary.skipped_files.length, files: reindexSummary.skipped_files.join("、") }) }}
                </span>
              </div>

              <div v-if="verifyReport" class="ws-verify">
                <div v-if="!verifyReport.format_ok" class="about-alert error" style="margin-top: 0">
                  {{ t("workspace.formatTooNew") }}
                </div>
                <div
                  v-if="!verifyReport.dangling.length && !verifyReport.invalid_files.length"
                  class="about-alert ok"
                  style="margin-top: 0"
                >
                  {{ t("workspace.verifyClean") }}
                </div>
                <template v-else>
                  <div v-if="verifyReport.dangling.length" class="ws-verify-block">
                    <div class="ws-sub-title ws-pad">
                      {{ t("workspace.danglingTitle", { n: verifyReport.dangling.length }) }}
                    </div>
                    <table class="tbl">
                      <thead>
                        <tr>
                          <th style="width: 38%">{{ t("workspace.colFile") }}</th>
                          <th style="width: 120px">{{ t("workspace.colKind") }}</th>
                          <th>{{ t("workspace.colDetail") }}</th>
                        </tr>
                      </thead>
                      <tbody>
                        <tr v-for="(d, i) in verifyReport.dangling" :key="i">
                          <td class="mono small ellipsis" :title="d.file">{{ d.file }}</td>
                          <td class="small">{{ d.kind || "—" }}</td>
                          <td class="small ellipsis" :title="d.detail">{{ d.detail || "—" }}</td>
                        </tr>
                      </tbody>
                    </table>
                  </div>
                  <div v-if="verifyReport.invalid_files.length" class="ws-verify-block">
                    <div class="ws-sub-title ws-pad">
                      {{ t("workspace.invalidTitle", { n: verifyReport.invalid_files.length }) }}
                    </div>
                    <div v-for="f in verifyReport.invalid_files" :key="f" class="mono small ws-invalid">
                      {{ f }}
                    </div>
                  </div>
                </template>
              </div>

              <!-- 未启用协作：启用按钮已移至卡片标题栏，这里保留说明文字 -->
              <div v-if="!collabOn" class="ws-enable">
                <p class="hint">{{ t("workspace.enableDesc") }}</p>
              </div>

              <!-- 已启用协作 -->
              <template v-else>
                <div class="ws-sync-row">
                  <button class="btn sm primary" :disabled="busy === 'pull'" @click="doPull">
                    {{ busy === "pull" ? t("workspace.working") : t("workspace.pull") }}
                  </button>
                  <button v-if="pullNeedsMerge" class="btn sm" :disabled="busy === 'merge'" @click="doMerge">
                    {{ busy === "merge" ? t("workspace.working") : t("workspace.pullMerge") }}
                  </button>
                  <button class="btn sm" :disabled="busy === 'push' || merging" @click="doPush">
                    {{ busy === "push" ? t("workspace.working") : t("workspace.push") }}
                  </button>
                  <button v-if="merging" class="btn sm danger" :disabled="busy === 'abort'" @click="doAbortMerge">
                    {{ busy === "abort" ? t("workspace.working") : t("workspace.abortMerge") }}
                  </button>
                  <span class="spacer"></span>
                  <span class="pill" :class="merging ? 'warn' : ''">
                    {{ merging ? t("workspace.merging") : aheadBehind }}
                  </span>
                </div>

                <div v-if="syncMessage" class="about-alert info" style="margin-top: 0">{{ syncMessage }}</div>

                <div v-if="pushError" class="ws-error">
                  <div class="ws-sub-title">{{ t("workspace.pushFailed") }}</div>
                  <pre class="mono small ws-pre ws-pre-err">{{ pushError }}</pre>
                </div>

                <div v-if="merging" class="about-alert info" style="margin-top: 0">
                  {{ t("workspace.mergingHint") }}
                </div>

                <!-- 变更与冲突 -->
                <div class="ws-section-head">
                  <span class="ws-sub-title">{{ t("workspace.changesTitle", { n: files.length }) }}</span>
                  <span v-if="conflicts.length" class="pill err">
                    {{ t("workspace.conflictCount", { n: conflicts.length }) }}
                  </span>
                  <span class="spacer"></span>
                  <button class="btn xs" :disabled="statusBusy" @click="doRefresh">{{ t("common.refresh") }}</button>
                </div>

                <div v-if="!files.length" class="empty ws-empty-sm">{{ t("workspace.noChanges") }}</div>
                <div v-else class="ws-files">
                  <div v-for="f in files" :key="f.path" class="ws-file">
                    <div class="ws-file-row">
                      <span class="pill" :class="fileTone(f)">{{ f.status || "?" }}</span>
                      <span class="mono small ellipsis ws-file-path" :title="f.path">{{ f.path }}</span>
                      <span v-if="f.conflicted || isConflicted(f.path)" class="pill err">
                        {{ t("workspace.conflict") }}
                      </span>
                      <span class="spacer"></span>
                      <button class="btn xs" :disabled="diffBusy && diffPath === f.path" @click="showDiff(f.path)">
                        {{ t("workspace.viewDiff") }}
                      </button>
                    </div>
                    <div v-if="f.conflicted || isConflicted(f.path)" class="ws-file-actions">
                      <button class="btn xs" :disabled="!!busy" @click="resolveFile(f.path, 'ours')">
                        {{ t("workspace.takeOurs") }}
                      </button>
                      <button class="btn xs" :disabled="!!busy" @click="resolveFile(f.path, 'theirs')">
                        {{ t("workspace.takeTheirs") }}
                      </button>
                      <button class="btn xs" :disabled="!!busy" @click="resolveFile(f.path, 'staged')">
                        {{ t("workspace.markResolved") }}
                      </button>
                    </div>
                  </div>
                </div>

                <div v-if="diffPath" class="ws-diff">
                  <div class="ws-section-head">
                    <span class="ws-sub-title">{{ t("workspace.diffTitle") }}</span>
                    <span class="mono small ellipsis" :title="diffPath">{{ diffPath }}</span>
                    <span class="spacer"></span>
                    <button class="btn xs" @click="closeDiff">{{ t("common.close") }}</button>
                  </div>
                  <div v-if="diffError" class="about-alert error" style="margin-top: 0">{{ diffError }}</div>
                  <pre v-else-if="diffText" class="mono small ws-pre ws-diff-pre">{{ diffText }}</pre>
                  <div v-else class="hint">{{ diffBusy ? t("workspace.loading") : t("workspace.diffEmpty") }}</div>
                </div>

                <!-- 提交 -->
                <div class="ws-section-head">
                  <span class="ws-sub-title">{{ t("workspace.commitTitle") }}</span>
                </div>
                <div class="field">
                  <textarea
                    v-model="commitMessage"
                    class="textarea"
                    rows="3"
                    :placeholder="t('workspace.commitPlaceholder')"
                    :disabled="merging"
                  ></textarea>
                </div>
                <div class="row">
                  <button
                    class="btn sm primary"
                    :disabled="!commitMessage.trim() || !!busy || merging"
                    @click="doCommit"
                  >
                    {{ busy === "commit" ? t("workspace.committing") : t("workspace.commit") }}
                  </button>
                  <span v-if="merging" class="hint">{{ t("workspace.commitBlocked") }}</span>
                </div>
                <div v-if="commitError" class="ws-error">
                  <div class="ws-sub-title">{{ t("workspace.commitFailed") }}</div>
                  <pre class="mono small ws-pre ws-pre-err">{{ commitError }}</pre>
                </div>

                <!-- 历史 -->
                <div class="ws-section-head">
                  <span class="ws-sub-title">{{ t("workspace.historyTitle") }}</span>
                  <span class="spacer"></span>
                  <button class="btn xs" :disabled="logBusy" @click="loadLog">{{ t("common.refresh") }}</button>
                </div>
                <div v-if="!log.length" class="empty ws-empty-sm">{{ t("workspace.historyEmpty") }}</div>
                <div v-else class="ws-log">
                  <table class="tbl">
                    <thead>
                      <tr>
                        <th style="width: 92px">{{ t("workspace.colHash") }}</th>
                        <th style="width: 130px">{{ t("workspace.colAuthor") }}</th>
                        <th style="width: 150px">{{ t("workspace.colTime") }}</th>
                        <th>{{ t("workspace.colMessage") }}</th>
                      </tr>
                    </thead>
                    <tbody>
                      <tr v-for="c in log" :key="c.hash">
                        <td class="mono small muted" :title="c.hash">{{ shortHash(c.hash) }}</td>
                        <td class="ellipsis small" style="max-width: 130px" :title="c.author">{{ c.author || "—" }}</td>
                        <td class="mono small muted">{{ formatTime(c.date) }}</td>
                        <td class="small ellipsis" style="max-width: 420px" :title="c.message">{{ c.message || "—" }}</td>
                      </tr>
                    </tbody>
                  </table>
                </div>

                <!-- 从历史恢复 -->
                <div class="ws-section-head">
                  <span class="ws-sub-title">{{ t("workspace.restoreTitle") }}</span>
                </div>
                <p class="hint">{{ t("workspace.restoreDesc") }}</p>
                <div class="row">
                  <input v-model="restorePath" class="input mono" :placeholder="t('workspace.restorePh')" />
                  <button class="btn sm" :disabled="!restorePath.trim() || !!busy" @click="doRestore">
                    {{ busy === "restore" ? t("workspace.working") : t("workspace.restore") }}
                  </button>
                </div>
              </template>
            </div>
          </template>
        </section>
      </div>
    </div>
  </div>
</template>

<style scoped>
.ws-banner {
  display: flex;
  align-items: center;
  gap: 8px;
  padding: 9px 12px;
  border-radius: 7px;
  background: var(--warn-soft);
  color: var(--warn-text);
  font-size: 13.5px;
  line-height: 1.5;
}
.ws-banner-text {
  min-width: 0;
}
.ws-layout {
  /* 单列布局：工作区列表与详情纵向堆叠，宽度随内容区伸缩 */
  display: grid;
  grid-template-columns: minmax(0, 1fr);
  gap: 14px;
  align-items: start;
}
.ws-side,
.ws-main {
  min-width: 0;
}
.ws-list {
  display: flex;
  flex-direction: column;
  gap: 4px;
}
.ws-item {
  display: flex;
  flex-direction: column;
  align-items: flex-start;
  gap: 3px;
  width: 100%;
  padding: 8px 10px;
  border: 1px solid transparent;
  border-radius: 7px;
  background: transparent;
  color: var(--text);
  font: inherit;
  text-align: left;
  cursor: pointer;
}
.ws-item:hover {
  background: var(--row-hover);
}
.ws-item.active {
  background: var(--primary-soft);
  border-color: var(--primary-border);
}
.ws-item-name {
  max-width: 100%;
  font-size: 13.5px;
  font-weight: 600;
}
.ws-item-path {
  max-width: 100%;
  font-size: 11.5px;
  color: var(--muted);
}
.ws-item-badges {
  display: flex;
  gap: 6px;
  margin-top: 2px;
}
.ws-form {
  display: flex;
  flex-direction: column;
  gap: 8px;
  padding: 10px;
  border: 1px solid var(--border);
  border-radius: 7px;
  background: var(--bg);
}
.ws-empty {
  padding: 18px 8px;
}
.ws-empty-sm {
  padding: 12px 8px;
  border: 1px dashed var(--border);
  border-radius: 7px;
}
.ws-meta {
  display: flex;
  flex-direction: column;
  gap: 6px;
}
.ws-meta-row {
  display: flex;
  align-items: baseline;
  gap: 10px;
  min-width: 0;
}
.ws-meta-key {
  flex: none;
  width: 76px;
  color: var(--muted);
  font-size: 12.5px;
}
.ws-meta-row > span:last-child {
  flex: 1;
  min-width: 0;
}
.ws-verify {
  display: flex;
  flex-direction: column;
  gap: 8px;
}
.ws-verify-block {
  display: flex;
  flex-direction: column;
  border: 1px solid var(--border);
  border-radius: 7px;
  overflow: auto;
  max-height: 240px;
}
.ws-verify-block .tbl th,
.ws-verify-block .tbl td {
  padding: 7px 10px;
}
.ws-pad {
  padding: 8px 10px;
}
.ws-invalid {
  padding: 4px 10px;
  color: var(--danger-text);
  word-break: break-all;
}
.ws-enable {
  display: flex;
  flex-direction: column;
  gap: 8px;
}
.ws-sync-row,
.ws-section-head {
  display: flex;
  align-items: center;
  gap: 8px;
  min-width: 0;
}
.ws-section-head {
  margin-top: 4px;
}
.ws-sub-title {
  font-size: 13px;
  font-weight: 600;
  color: var(--text-2);
  flex: none;
}
.ws-error {
  display: flex;
  flex-direction: column;
  gap: 6px;
}
.ws-pre {
  margin: 0;
  padding: 10px 12px;
  border: 1px solid var(--border);
  border-radius: 7px;
  background: var(--code-bg);
  line-height: 1.6;
  overflow: auto;
  max-height: 280px;
  white-space: pre-wrap;
  word-break: break-word;
}
.ws-pre-err {
  background: var(--danger-soft);
  border-color: var(--danger-border);
  color: var(--danger-text);
}
.ws-files {
  display: flex;
  flex-direction: column;
  border: 1px solid var(--border);
  border-radius: 7px;
  overflow: auto;
  max-height: 320px;
}
.ws-file {
  display: flex;
  flex-direction: column;
  gap: 6px;
  padding: 7px 10px;
  border-bottom: 1px solid var(--table-row-border);
  min-width: 0;
}
.ws-file:last-child {
  border-bottom: none;
}
.ws-file-row {
  display: flex;
  align-items: center;
  gap: 8px;
  min-width: 0;
}
.ws-file-path {
  flex: 1;
  min-width: 0;
}
.ws-file-actions {
  display: flex;
  align-items: center;
  gap: 6px;
  flex-wrap: wrap;
  padding-left: 2px;
}
.ws-diff {
  display: flex;
  flex-direction: column;
  gap: 6px;
  min-width: 0;
}
.ws-diff-pre {
  max-height: 360px;
}
.ws-log {
  border: 1px solid var(--border);
  border-radius: 7px;
  overflow: auto;
  max-height: 320px;
}
</style>
