<script setup lang="ts">
const props = defineProps<{ modelValue: string }>();
const emit = defineEmits<{ "update:modelValue": [value: string] }>();

const methods = ["GET", "POST", "PUT", "DELETE", "PATCH", "HEAD", "OPTIONS"];

function onChange(e: Event) {
  emit("update:modelValue", (e.target as HTMLSelectElement).value);
}
</script>

<template>
  <select class="select method-select" :class="`m-${props.modelValue}`" :value="props.modelValue" @change="onChange">
    <option v-for="m in methods" :key="m" :value="m">{{ m }}</option>
    <option v-if="!methods.includes(props.modelValue)" :value="props.modelValue">{{ props.modelValue }}</option>
  </select>
</template>

<style scoped>
.method-select {
  width: 96px;
  font-family: var(--mono);
  font-weight: 700;
  font-size: 12.5px;
  flex: none;
}
</style>
