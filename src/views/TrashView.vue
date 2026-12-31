<script setup lang="ts">
import { onMounted, ref, watch } from "vue";
import { api } from "../api";
import { t } from "../i18n";
import { errText, useAppStore } from "../stores/app";
import type { TrashItem } from "../types";

const store = useAppStore();
const items = ref<TrashItem[]>([]);
const loading = ref(false);
const busy = ref<number | null>(null);
const clearing = ref(false);
// 与后端 TRASH_RETENTION_DAYS 保持一致，仅用于界面提示
const RETENTION_DAYS = 90;

async function load() {
  if (!store.activeProjectId) {
    items.value = [];
    return;
  }
  loading.value = true;
  try {
    items.value = await api.listTrash(store.activeProjectId);
  } catch (e) {
    store.notify(errText(e), "err");
  } finally {
    loading.value = false;
  }
}

onMounted(load);
watch(() => store.activeProjectId, load);

function formatTime(value: string): string {
  return value ? value.replace("T", " ").slice(0, 19) : "";
}

async function restore(item: TrashItem) {
  if (busy.value !== null) return;
  busy.value = item.id;
  try {
    await api.restoreApi(item.id);
    store.notify(t("trash.restored", { name: item.name }), "ok");
    await Promise.all([load(), store.reloadTree()]);
  } catch (e) {
    store.notify(errText(e), "err");
  } finally {
    busy.value = null;
  }
}

async function purge(item: TrashItem) {
  if (busy.value !== null) return;
  const ok = await store.askConfirm(t("trash.confirmPurge", { name: item.name }));
  if (!ok) return;
  busy.value = item.id;
  try {
    await api.purgeApi(item.id);
    store.notify(t("trash.purged", { name: item.name }), "warn");
    await load();
  } catch (e) {
    store.notify(errText(e), "err");
  } finally {
    busy.value = null;
  }
}

async function clearAll() {
  if (clearing.value || !items.value.length) return;
  const ok = await store.askConfirm(t("trash.confirmEmpty", { n: items.value.length }));
  if (!ok) return;
  clearing.value = true;
  try {
    const n = await api.emptyTrash(store.activeProjectId);
    store.notify(t("trash.cleared", { n }), "warn");
    await load();
  } catch (e) {
    store.notify(errText(e), "err");
  } finally {
    clearing.value = false;
  }
}
</script>

<template>
  <div class="view">
    <div class="view-head">
      <h3>{{ t("trash.title") }}</h3>
      <span class="muted small">{{ t("trash.subtitle", { days: RETENTION_DAYS }) }}</span>
      <span class="spacer"></span>
      <button class="btn sm" :disabled="loading" @click="load">{{ t("common.refresh") }}</button>
      <button class="btn sm danger" :disabled="clearing || !items.length" @click="clearAll">{{ t("trash.clear") }}</button>
    </div>
    <section class="panel body">
      <div v-if="!store.activeProjectId" class="empty">{{ t("trash.needProject") }}</div>
      <div v-else-if="!items.length" class="empty">{{ t("trash.empty") }}</div>
      <table v-else class="tbl">
        <thead>
          <tr>
            <th style="width: 78px">{{ t("trash.col.method") }}</th>
            <th style="width: 180px">{{ t("trash.col.name") }}</th>
            <th>{{ t("trash.col.url") }}</th>
            <th style="width: 140px">{{ t("trash.col.folder") }}</th>
            <th style="width: 150px">{{ t("trash.col.deletedAt") }}</th>
            <th style="width: 96px">{{ t("trash.col.remaining") }}</th>
            <th style="width: 180px">{{ t("trash.col.action") }}</th>
          </tr>
        </thead>
        <tbody>
          <tr v-for="it in items" :key="it.id">
            <td><span class="method" :class="`m-${it.method}`">{{ it.method }}</span></td>
            <td class="ellipsis" style="max-width: 180px" :title="it.name">{{ it.name || "—" }}</td>
            <td class="mono ellipsis small" style="max-width: 420px" :title="it.url">{{ it.url }}</td>
            <td class="ellipsis" style="max-width: 140px" :title="it.folder_name || t('trash.rootFolder')">
              {{ it.folder_name || t("trash.rootFolder") }}
            </td>
            <td class="mono small muted">{{ formatTime(it.deleted_at) }}</td>
            <td>
              <span class="pill" :class="it.remaining_days <= 7 ? 'warn' : ''">
                {{ it.remaining_days > 0 ? t("trash.remainingDays", { n: it.remaining_days }) : t("trash.expiring") }}
              </span>
            </td>
            <td class="actions">
              <button class="btn xs" :disabled="busy === it.id" @click="restore(it)">
                {{ busy === it.id ? t("trash.restoring") : t("trash.restore") }}
              </button>
              <button class="btn xs danger" :disabled="busy === it.id" @click="purge(it)">{{ t("trash.purge") }}</button>
            </td>
          </tr>
        </tbody>
      </table>
    </section>
  </div>
</template>

<style scoped>
.body {
  flex: 1;
  min-height: 0;
  overflow: auto;
  background: var(--panel);
}
.body .tbl td,
.body .tbl th {
  padding: 9px 12px;
}
.actions {
  white-space: nowrap;
}
.actions .btn + .btn {
  margin-left: 6px;
}
</style>
