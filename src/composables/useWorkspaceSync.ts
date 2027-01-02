// 工作区同步状态：状态栏展示当前项目所属协作工作区的分支 / 变更 / 领先落后情况，30 秒轮询一次。

import { computed, onMounted, onUnmounted, ref, watch } from "vue";
import { api } from "../api";
import { t } from "../i18n";
import { useAppStore } from "../stores/app";
import type { WorkspaceStatus } from "../types";

export function useWorkspaceSync() {
  const store = useAppStore();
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
  });
  onUnmounted(() => {
    if (syncTimer) window.clearInterval(syncTimer);
  });

  return { workspaceSync, refreshWorkspaceSync, syncLabel, syncTone };
}
