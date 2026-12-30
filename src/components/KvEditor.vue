<script setup lang="ts">
import { t } from "../i18n";
import type { KV } from "../types";

const props = withDefaults(
  defineProps<{
    rows: KV[];
    keyPlaceholder?: string;
    valuePlaceholder?: string;
    showDescription?: boolean;
  }>(),
  { keyPlaceholder: "Key", valuePlaceholder: "Value", showDescription: false },
);
const emit = defineEmits<{ "update:rows": [rows: KV[]] }>();

function patch(i: number, p: Partial<KV>) {
  emit(
    "update:rows",
    props.rows.map((r, idx) => (idx === i ? { ...r, ...p } : r)),
  );
}

function remove(i: number) {
  emit(
    "update:rows",
    props.rows.filter((_, idx) => idx !== i),
  );
}

function add() {
  emit("update:rows", [...props.rows, { key: "", value: "", enabled: true, description: "" }]);
}

function onCheck(i: number, e: Event) {
  patch(i, { enabled: (e.target as HTMLInputElement).checked });
}

function onField(i: number, field: "key" | "value" | "description", e: Event) {
  const value = (e.target as HTMLInputElement).value;
  emit(
    "update:rows",
    props.rows.map((r, idx) => {
      if (idx !== i) return r;
      if (field === "key") return { ...r, key: value };
      if (field === "value") return { ...r, value };
      return { ...r, description: value };
    }),
  );
}
</script>

<template>
  <div class="kv">
    <div class="kv-row" :class="{ 'with-desc': showDescription, 'kv-head': true }">
      <span></span>
      <span>{{ keyPlaceholder }}</span>
      <span>{{ valuePlaceholder }}</span>
      <span v-if="showDescription">{{ t("kv.description") }}</span>
      <span></span>
    </div>
    <div v-for="(r, i) in rows" :key="i" class="kv-row" :class="{ 'with-desc': showDescription }">
      <input type="checkbox" :checked="r.enabled" @change="onCheck(i, $event)" />
      <input :value="r.key" :placeholder="keyPlaceholder" @input="onField(i, 'key', $event)" />
      <input :value="r.value" :placeholder="valuePlaceholder" @input="onField(i, 'value', $event)" />
      <input v-if="showDescription" :value="r.description ?? ''" :placeholder="t('kv.descPlaceholder')" @input="onField(i, 'description', $event)" />
      <button class="icon-btn" :title="t('kv.deleteRowTitle')" @click="remove(i)">×</button>
    </div>
    <div>
      <button class="btn sm" @click="add">{{ t("kv.addRow") }}</button>
    </div>
  </div>
</template>
