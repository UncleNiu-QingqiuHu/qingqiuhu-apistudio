<script setup lang="ts">
import { nextTick, ref } from "vue";
import { t } from "../i18n";
import { DEFAULT_KV_TYPE, KV_TYPES, type KV, type KvType } from "../types";
import KvTypeSelect from "./KvTypeSelect.vue";

const props = withDefaults(
  defineProps<{
    rows: KV[];
    keyPlaceholder?: string;
    valuePlaceholder?: string;
    showDescription?: boolean;
    /** 在参数名输入框后显示数据类型选择（用于接口 Header / Query / Cookie / 表单字段） */
    showType?: boolean;
    /** 在参数值前显示密钥勾选（仅环境变量使用）：勾选后值不写入仓库文件，只存本机覆盖 */
    showSecret?: boolean;
  }>(),
  { keyPlaceholder: "Key", valuePlaceholder: "Value", showDescription: false, showType: false, showSecret: false },
);
const emit = defineEmits<{ "update:rows": [rows: KV[]] }>();
const root = ref<HTMLElement | null>(null);

function rowType(r: KV): KvType {
  return (KV_TYPES as readonly string[]).includes(r.type ?? "") ? (r.type as KvType) : DEFAULT_KV_TYPE;
}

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
  const row: KV = { key: "", value: "", enabled: true, description: "" };
  if (props.showType) row.type = DEFAULT_KV_TYPE;
  emit("update:rows", [...props.rows, row]);
  await nextTick();
  const rows = root.value?.querySelectorAll<HTMLElement>(".kv-row:not(.kv-head)");
  const last = rows?.[rows.length - 1];
  last?.querySelector<HTMLInputElement>('input:not([type="checkbox"])')?.focus();
}

function onCheck(i: number, e: Event) {
  patch(i, { enabled: (e.target as HTMLInputElement).checked });
}

function onSecret(i: number, e: Event) {
  patch(i, { secret: (e.target as HTMLInputElement).checked });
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
    <div class="kv-row" :class="{ 'with-desc': showDescription, 'with-type': showType, 'with-secret': showSecret, 'kv-head': true }">
      <span></span>
      <span>{{ keyPlaceholder }}</span>
      <span v-if="showType">{{ t("kv.type") }}</span>
      <span v-if="showSecret" :title="t('kv.secretHint')">{{ t("kv.secret") }}</span>
      <span>{{ valuePlaceholder }}</span>
      <span v-if="showDescription">{{ t("kv.description") }}</span>
      <button type="button" class="kv-add" :title="t('kv.addRow')" :aria-label="t('kv.addRow')" @click="add">
        <svg viewBox="0 0 24 24" width="14" height="14" fill="none" stroke="currentColor" stroke-width="2.4" stroke-linecap="round" aria-hidden="true">
          <path d="M12 5v14M5 12h14" />
        </svg>
      </button>
    </div>
    <div v-for="(r, i) in rows" :key="i" class="kv-row" :class="{ 'with-desc': showDescription, 'with-type': showType, 'with-secret': showSecret }">
      <input type="checkbox" :checked="r.enabled" @change="onCheck(i, $event)" />
      <input :value="r.key" :aria-label="keyPlaceholder" @input="onField(i, 'key', $event)" />
      <KvTypeSelect v-if="showType" :model-value="rowType(r)" @update:model-value="patch(i, { type: $event })" />
      <input v-if="showSecret" type="checkbox" :checked="!!r.secret" :title="t('kv.secretHint')" :aria-label="t('kv.secret')" @change="onSecret(i, $event)" />
      <input :value="r.value" :aria-label="valuePlaceholder" @input="onField(i, 'value', $event)" />
      <input v-if="showDescription" :value="r.description ?? ''" :aria-label="t('kv.description')" @input="onField(i, 'description', $event)" />
      <button type="button" class="icon-btn" :title="t('kv.deleteRowTitle')" :aria-label="t('kv.deleteRowTitle')" @click="remove(i)">×</button>
    </div>
  </div>
</template>
