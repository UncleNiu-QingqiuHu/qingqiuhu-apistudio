<script setup lang="ts">
import { computed, onMounted, ref } from "vue";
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
      <h3>请求历史</h3>
      <span class="muted small">保留最近 {{ store.settings.history_limit }} 条请求记录，点击「打开」可回到工作台重放</span>
      <span class="spacer"></span>
      <input v-model="keyword" class="input search" placeholder="按名称、方法或 URL 过滤" />
      <button class="btn sm" :disabled="loading" @click="refresh">刷新</button>
      <button class="btn sm danger" :disabled="!store.history.length" @click="store.clearHistory">清空历史</button>
    </div>
    <section class="panel body">
      <div v-if="!filtered.length" class="empty">
        {{ store.history.length ? "没有匹配的历史记录" : "暂无请求历史，发送一次请求后这里会出现记录" }}
      </div>
      <table v-else class="tbl">
        <thead>
          <tr>
            <th style="width: 150px">时间</th>
            <th style="width: 78px">方法</th>
            <th style="width: 180px">名称</th>
            <th>URL</th>
            <th style="width: 70px">状态</th>
            <th style="width: 80px">耗时</th>
            <th style="width: 82px">大小</th>
            <th style="width: 70px">操作</th>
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
              <button class="btn xs" :disabled="opening === h.id" @click="open(h)">{{ opening === h.id ? "…" : "打开" }}</button>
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
