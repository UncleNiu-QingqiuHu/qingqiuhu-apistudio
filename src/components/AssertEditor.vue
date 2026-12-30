<script setup lang="ts">
import { computed } from "vue";
import { t } from "../i18n";
import type { Assertion } from "../types";

const props = defineProps<{ modelValue: Assertion[] }>();
const emit = defineEmits<{ "update:modelValue": [value: Assertion[]] }>();

const sources = computed<{ value: string; label: string }[]>(() => [
  { value: "status_code", label: t("assert.src.status_code") },
  { value: "response_time", label: t("assert.src.response_time") },
  { value: "jsonpath", label: t("assert.src.jsonpath") },
  { value: "body", label: t("assert.src.body") },
  { value: "header", label: t("assert.src.header") },
]);
const operators = computed<{ value: string; label: string }[]>(() => [
  { value: "eq", label: t("assert.op.eq") },
  { value: "neq", label: t("assert.op.neq") },
  { value: "contains", label: t("assert.op.contains") },
  { value: "not_contains", label: t("assert.op.not_contains") },
  { value: "regex", label: t("assert.op.regex") },
  { value: "gt", label: t("assert.op.gt") },
  { value: "lt", label: t("assert.op.lt") },
  { value: "gte", label: t("assert.op.gte") },
  { value: "lte", label: t("assert.op.lte") },
  { value: "exists", label: t("assert.op.exists") },
  { value: "not_exists", label: t("assert.op.not_exists") },
  { value: "is_json", label: t("assert.op.is_json") },
]);

function placeholderFor(a: Assertion): string {
  if (a.source === "jsonpath") return t("assert.targetPhJson");
  if (a.source === "header") return t("assert.targetPhHeader");
  return t("assert.targetPhNone");
}

function needsTarget(source: string): boolean {
  return source === "jsonpath" || source === "header";
}
function needsValue(operator: string): boolean {
  return operator !== "exists" && operator !== "not_exists" && operator !== "is_json";
}

function update(i: number, patch: Partial<Assertion>) {
  emit(
    "update:modelValue",
    props.modelValue.map((a, idx) => (idx === i ? { ...a, ...patch } : a)),
  );
}
function addRow() {
  emit("update:modelValue", [
    ...props.modelValue,
    { name: "", source: "status_code", target: "", operator: "eq", value: "200", enabled: true },
  ]);
}
function removeRow(i: number) {
  emit(
    "update:modelValue",
    props.modelValue.filter((_, idx) => idx !== i),
  );
}
function onText(i: number, field: "name" | "target" | "value", e: Event) {
  const value = (e.target as HTMLInputElement).value;
  if (field === "name") update(i, { name: value });
  else if (field === "target") update(i, { target: value });
  else update(i, { value });
}
function onSelect(i: number, field: "source" | "operator", e: Event) {
  const value = (e.target as HTMLSelectElement).value;
  if (field === "source") update(i, { source: value });
  else update(i, { operator: value });
}
function onCheck(i: number, e: Event) {
  update(i, { enabled: (e.target as HTMLInputElement).checked });
}
</script>

<template>
  <div class="assert-editor">
    <div v-if="props.modelValue.length === 0" class="empty" style="padding: 18px">
      {{ t("assert.empty") }}
    </div>
    <div v-for="(a, i) in props.modelValue" :key="i" class="assert-row">
      <input type="checkbox" :checked="a.enabled" :title="t('assert.enableTitle')" @change="onCheck(i, $event)" />
      <select class="select c-src" :value="a.source" :title="t('assert.sourceTitle')" @change="onSelect(i, 'source', $event)">
        <option v-for="s in sources" :key="s.value" :value="s.value">{{ s.label }}</option>
      </select>
      <input
        class="input c-target"
        :value="a.target"
        :disabled="!needsTarget(a.source)"
        :placeholder="placeholderFor(a)"
        @input="onText(i, 'target', $event)"
      />
      <select class="select c-op" :value="a.operator" :title="t('assert.operatorTitle')" @change="onSelect(i, 'operator', $event)">
        <option v-for="o in operators" :key="o.value" :value="o.value">{{ o.label }}</option>
      </select>
      <input
        class="input c-val"
        :value="a.value"
        :disabled="!needsValue(a.operator)"
        :placeholder="needsValue(a.operator) ? t('assert.valuePh') : t('assert.targetPhNone')"
        @input="onText(i, 'value', $event)"
      />
      <input class="input c-name" :value="a.name" :placeholder="t('assert.namePh')" @input="onText(i, 'name', $event)" />
      <button class="btn xs danger" :title="t('assert.deleteTitle')" @click="removeRow(i)">{{ t("assert.deleteBtn") }}</button>
    </div>
    <div>
      <button class="btn sm" @click="addRow">{{ t("assert.add") }}</button>
    </div>
  </div>
</template>

<style scoped>
.assert-editor {
  display: flex;
  flex-direction: column;
  gap: 8px;
}
.assert-row {
  display: flex;
  flex-wrap: wrap;
  gap: 6px;
  align-items: center;
  padding: 8px;
  border: 1px solid var(--border);
  border-radius: 6px;
  background: var(--panel);
}
.assert-row > input[type="checkbox"] {
  flex: none;
  margin-right: 2px;
}
.assert-row .select,
.assert-row .input {
  width: auto;
}
.assert-row .c-src {
  flex: 0 1 136px;
  min-width: 104px;
}
.assert-row .c-target {
  flex: 1.2 1 150px;
  min-width: 120px;
}
.assert-row .c-op {
  flex: 0 1 150px;
  min-width: 104px;
}
.assert-row .c-val {
  flex: 1 1 120px;
  min-width: 100px;
}
.assert-row .c-name {
  flex: 1 1 110px;
  min-width: 100px;
}
</style>
