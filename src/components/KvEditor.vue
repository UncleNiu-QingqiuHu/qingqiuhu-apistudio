<script setup lang="ts">
import type { KV } from "../types";

const props = defineProps<{ rows: KV[] }>();
const emit = defineEmits<{ "update:rows": [rows: KV[]] }>();

function update(i: number, patch: Partial<KV>) {
  emit(
    "update:rows",
    props.rows.map((r, idx) => (idx === i ? { ...r, ...patch } : r)),
  );
}

function remove(i: number) {
  emit(
    "update:rows",
    props.rows.filter((_, idx) => idx !== i),
  );
}

function add() {
  emit("update:rows", [...props.rows, { key: "", value: "", enabled: true }]);
}

function onCheck(i: number, e: Event) {
  update(i, { enabled: (e.target as HTMLInputElement).checked });
}

function onInput(i: number, field: "key" | "value", e: Event) {
  update(i, { [field]: (e.target as HTMLInputElement).value });
}
</script>

<template>
  <div class="kv">
    <div class="kv-row kv-head">
      <span></span>
      <span>Key</span>
      <span>Value</span>
      <span></span>
    </div>
    <div v-for="(r, i) in rows" :key="i" class="kv-row">
      <input type="checkbox" :checked="r.enabled" @change="onCheck(i, $event)" />
      <input :value="r.key" placeholder="key" @input="onInput(i, 'key', $event)" />
      <input :value="r.value" placeholder="value" @input="onInput(i, 'value', $event)" />
      <button class="icon-btn" title="删除" @click="remove(i)">×</button>
    </div>
    <button class="add-row" @click="add">+ 添加一行</button>
  </div>
</template>
