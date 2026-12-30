<script setup lang="ts">
import { computed, onMounted, ref } from "vue";
import { t } from "../i18n";
import { errText, useAppStore } from "../stores/app";
import type { HistoryItem } from "../types";
import { statusClass } from "../utils";

const store = useAppStore();
const keyword = ref("");
const loading = ref(false);
const opening = ref<number | null>(null);

const filtered = computed<HistoryItem[]>(() => {
  const kw = keyword.value.trim().toLowerCase();
  if (!kw) return store.history;
  return store.history.filter(
    (h) => h.name.toLowerCase().includes(kw) || h.url.toLowerCase().includes(kw) || h.method.toLowerCase().includes(kw),
  );
});

async function refresh() {
  loading.value = true;
  try {
    await store.loadHistory();
  } finally {
    loading.value = false;
  }
}

onMounted(refresh);

async function open(item: HistoryItem) {
  opening.value = item.id;
  try {
    await store.openHistoryItem(item);
  } catch (e) {
    store.notify(errText(e), "err");
  } finally {
    opening.value = null;
  }
}

function formatTime(iso: string): string {
  return iso ? iso.replace("T", " ").slice(0, 19) : "";
}
</script>

<template>
  <div class="view">
    <div class="view-head">
      <h3>{{ t("history.title") }}</h3>
      <span class="muted small">{{ t("history.subtitle", { n: store.settings.history_limit }) }}</span>
      <span class="spacer"></span>
      <input v-model="keyword" class="input search" :placeholder="t('history.searchPh')" />
      <button class="btn sm" :disabled="loading" @click="refresh">{{ t("common.refresh") }}</button>
      <button class="btn sm danger" :disabled="!store.history.length" @click="store.clearHistory">{{ t("history.clear") }}</button>
    </div>
    <section class="panel body">
      <div v-if="!filtered.length" class="empty">
        {{ store.history.length ? t("history.emptyFiltered") : t("history.empty") }}
      </div>
      <table v-else class="tbl">
        <thead>
          <tr>
            <th style="width: 150px">{{ t("history.col.time") }}</th>
            <th style="width: 78px">{{ t("history.col.method") }}</th>
            <th style="width: 180px">{{ t("history.col.name") }}</th>
            <th>{{ t("history.col.url") }}</th>
            <th style="width: 70px">{{ t("history.col.status") }}</th>
            <th style="width: 80px">{{ t("history.col.duration") }}</th>
            <th style="width: 82px">{{ t("history.col.size") }}</th>
            <th style="width: 70px">{{ t("history.col.action") }}</th>
          </tr>
        </thead>
        <tbody>
          <tr v-for="h in filtered" :key="h.id">
            <td class="mono small muted">{{ formatTime(h.created_at) }}</td>
            <td><span class="method" :class="`m-${h.method}`">{{ h.method }}</span></td>
            <td class="ellipsis" style="max-width: 180px" :title="h.name">{{ h.name || "—" }}</td>
            <td class="mono ellipsis small" style="max-width: 420px" :title="h.url">{{ h.url }}</td>
            <td><span class="pill" :class="statusClass(h.status)">{{ h.status || "ERR" }}</span></td>
            <td class="small">{{ h.duration_ms }} ms</td>
            <td class="small">{{ h.size_bytes }} B</td>
            <td>
              <button class="btn xs" :disabled="opening === h.id" @click="open(h)">{{ opening === h.id ? t("history.opening") : t("history.open") }}</button>
            </td>
          </tr>
        </tbody>
      </table>
    </section>
  </div>
</template>

<style scoped>
.view {
  flex: 1;
  min-height: 0;
  display: flex;
  flex-direction: column;
  padding: 12px 14px;
  gap: 10px;
  overflow: hidden;
  background: var(--bg);
}
.view-head {
  display: flex;
  align-items: center;
  gap: 8px;
  flex: none;
}
.view-head h3 {
  font-size: 15px;
}
.search {
  width: 260px;
}
.body {
  flex: 1;
  min-height: 0;
  overflow: auto;
  background: var(--panel);
}
.body .tbl td,
.body .tbl th {
  padding: 7px 10px;
}
</style>
