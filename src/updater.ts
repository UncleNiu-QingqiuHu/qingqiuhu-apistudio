// 在线更新状态：模块级单例，顶栏提示与「关于」页卡片共享同一份快照。
import { listen } from "@tauri-apps/api/event";
import { isTauri } from "@tauri-apps/api/core";
import { ref } from "vue";
import { api } from "./api";
import type { UpdateStatus } from "./types";

export const updateStatus = ref<UpdateStatus>({
  phase: "idle",
  current_version: "",
  version: null,
  notes: null,
  published_at: null,
  downloaded: 0,
  total: null,
  last_check: null,
  next_check: null,
  error: null,
});

let started = false;

/** 首次拉取快照并订阅 update-status 事件；非 Tauri 环境直接跳过。 */
export function initUpdater() {
  if (started) return;
  started = true;
  if (!isTauri()) return;
  void api
    .updateStatus()
    .then((s) => {
      updateStatus.value = s;
    })
    .catch(() => undefined);
  void listen<UpdateStatus>("update-status", (e) => {
    updateStatus.value = e.payload;
  }).catch(() => undefined);
}

/** 字节数转可读文本，保留两级单位。 */
export function formatBytes(bytes: number): string {
  if (!Number.isFinite(bytes) || bytes <= 0) return "0 B";
  if (bytes < 1024) return `${bytes} B`;
  const kb = bytes / 1024;
  if (kb < 1024) return `${kb.toFixed(1)} KB`;
  const mb = kb / 1024;
  if (mb < 1024) return `${mb.toFixed(1)} MB`;
  return `${(mb / 1024).toFixed(2)} GB`;
}

/** 下载百分比；总长度未知时返回 null，由界面改用不确定进度展示。 */
export function downloadPercent(status: UpdateStatus): number | null {
  if (!status.total || status.total <= 0) return null;
  return Math.min(100, Math.max(0, Math.round((status.downloaded / status.total) * 100)));
}
