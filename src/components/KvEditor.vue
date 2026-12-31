<script setup lang="ts">
import { nextTick, ref } from "vue";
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
const root = ref<HTMLElement | null>(null);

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

async function add() {
  emit("update:rows", [...props.rows, { key: "", value: "", enabled: true, description: "" }]);
  await nextTick();
  const rows = root.value?.querySelectorAll<HTMLElement>(".kv-row:not(.kv-head)");
  const last = rows?.[rows.length - 1];
  last?.querySelector<HTMLInputElement>('input:not([type="checkbox"])')?.focus();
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
  <div ref="root" class="kv">
    <div class="kv-row" :class="{ 'with-desc': showDescription, 'kv-head': true }">
      <span></span>
      <span>{{ keyPlaceholder }}</span>
      <span>{{ valuePlaceholder }}</span>
      <span v-if="showDescription">{{ t("kv.description") }}</span>
      <button type="button" class="kv-add" :title="t('kv.addRow')" :aria-label="t('kv.addRow')" @click="add">
        <svg viewBox="0 0 24 24" width="14" height="14" fill="none" stroke="currentColor" stroke-width="2.4" stroke-linecap="round" aria-hidden="true">
          <path d="M12 5v14M5 12h14" />
        </svg>
      </button>
    </div>
    <div v-for="(r, i) in rows" :key="i" class="kv-row" :class="{ 'with-desc': showDescription }">
      <input type="checkbox" :checked="r.enabled" @change="onCheck(i, $event)" />
      <input :value="r.key" :aria-label="keyPlaceholder" @input="onField(i, 'key', $event)" />
      <input :value="r.value" :aria-label="valuePlaceholder" @input="onField(i, 'value', $event)" />
      <input v-if="showDescription" :value="r.description ?? ''" :aria-label="t('kv.description')" @input="onField(i, 'description', $event)" />
      <button type="button" class="icon-btn" :title="t('kv.deleteRowTitle')" :aria-label="t('kv.deleteRowTitle')" @click="remove(i)">×</button>
    </div>
  </div>
</template>
