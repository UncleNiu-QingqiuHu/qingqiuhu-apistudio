<script setup lang="ts">
import type { Assertion } from "../types";

const props = defineProps<{ modelValue: Assertion[] }>();
const emit = defineEmits<{ "update:modelValue": [value: Assertion[]] }>();

const sources = [
  { value: "status_code", label: "状态码" },
  { value: "response_time", label: "响应耗时(ms)" },
  { value: "jsonpath", label: "JSONPath" },
  { value: "body", label: "响应体文本" },
  { value: "header", label: "响应头" },
];
const operators = [
  { value: "eq", label: "等于 eq" },
  { value: "neq", label: "不等于 neq" },
  { value: "contains", label: "包含 contains" },
  { value: "not_contains", label: "不包含 not_contains" },
  { value: "regex", label: "正则匹配 regex" },
  { value: "gt", label: "大于 gt" },
  { value: "lt", label: "小于 lt" },
  { value: "gte", label: "大于等于 gte" },
  { value: "lte", label: "小于等于 lte" },
  { value: "exists", label: "存在 exists" },
  { value: "not_exists", label: "不存在 not_exists" },
  { value: "is_json", label: "是合法 JSON" },
];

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
      暂无断言。断言会在每次请求（以及自动化测试、流程测试）后自动执行，决定用例是否通过。
    </div>
    <div v-for="(a, i) in props.modelValue" :key="i" class="assert-row">
      <input type="checkbox" :checked="a.enabled" title="启用" @change="onCheck(i, $event)" />
      <select class="select" :value="a.source" title="断言来源" @change="onSelect(i, 'source', $event)">
        <option v-for="s in sources" :key="s.value" :value="s.value">{{ s.label }}</option>
      </select>
      <input
        class="input"
        :value="a.target"
        :disabled="!needsTarget(a.source)"
        :placeholder="a.source === 'jsonpath' ? '$.data.id' : a.source === 'header' ? '响应头名称，如 Content-Type' : '无需填写'"
        @input="onText(i, 'target', $event)"
      />
      <select class="select" :value="a.operator" title="比较方式" @change="onSelect(i, 'operator', $event)">
        <option v-for="o in operators" :key="o.value" :value="o.value">{{ o.label }}</option>
      </select>
      <input
        class="input"
        :value="a.value"
        :disabled="!needsValue(a.operator)"
        :placeholder="needsValue(a.operator) ? '期望值' : '无需填写'"
        @input="onText(i, 'value', $event)"
      />
      <input class="input" :value="a.name" placeholder="断言名称（可选）" @input="onText(i, 'name', $event)" />
      <button class="btn xs danger" title="删除断言" @click="removeRow(i)">删除</button>
    </div>
    <div>
      <button class="btn sm" @click="addRow">+ 添加断言</button>
    </div>
  </div>
</template>

<style scoped>
.assert-editor {
  display: flex;
  flex-direction: column;
  gap: 6px;
}
.assert-row {
  display: grid;
  grid-template-columns: 20px 130px 1.1fr 150px 1fr 1fr 46px;
  gap: 5px;
  align-items: center;
}
</style>
