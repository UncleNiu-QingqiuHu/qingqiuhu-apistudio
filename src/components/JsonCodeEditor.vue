<script setup lang="ts">
import { computed, nextTick, ref, watch } from "vue";
import { tokenizeJsonLine, type JsonToken } from "../utils";

// JSON 正文编辑器：透明文字的 textarea 叠在着色镜像层上方，输入、选区、光标与原生撤销保持不变，
// 换行与滚动由两层同步，保证高亮文字与光标位置始终重合。
const props = withDefaults(defineProps<{ modelValue: string; placeholder?: string; rows?: number; readonly?: boolean }>(), {
  rows: 9,
});
const emit = defineEmits<{ (e: "update:modelValue", value: string): void }>();

const input = ref<HTMLTextAreaElement | null>(null);
const mirror = ref<HTMLElement | null>(null);

/** 按行切分并着色；行数超过 2000 行时退化为纯文本，避免每次输入都做大量正则切分。 */
const lines = computed<JsonToken[][]>(() => {
  const all = props.modelValue.split("\n");
  if (all.length > 2000) return all.map((line) => [{ text: line, type: "" as JsonToken["type"] }]);
  return all.map(tokenizeJsonLine);
});

function onInput(e: Event) {
  emit("update:modelValue", (e.target as HTMLTextAreaElement).value);
  void nextTick(syncScroll);
}

/** 把 textarea 的滚动偏移同步给镜像层，长内容上下左右滚动时高亮仍与文字对齐。 */
function syncScroll() {
  const ta = input.value;
  const pre = mirror.value;
  if (!ta || !pre) return;
  pre.scrollTop = ta.scrollTop;
  pre.scrollLeft = ta.scrollLeft;
}

watch(
  () => props.modelValue,
  () => {
    void nextTick(syncScroll);
  },
);
</script>

<template>
  <div class="jce">
    <pre ref="mirror" class="jce-mirror" aria-hidden="true"><template v-for="(tokens, i) in lines" :key="i"><span v-for="(tk, j) in tokens" :key="j" :class="tk.type ? `tk-${tk.type}` : undefined">{{ tk.text }}</span>{{ i < lines.length - 1 ? "\n" : "" }}</template></pre>
    <textarea
      ref="input"
      class="jce-input"
      :value="modelValue"
      :placeholder="placeholder"
      :rows="rows"
      :readonly="readonly"
      wrap="off"
      spellcheck="false"
      autocapitalize="off"
      autocomplete="off"
      @input="onInput"
      @scroll="syncScroll"
    ></textarea>
  </div>
</template>

<style scoped>
.jce {
  position: relative;
  width: 100%;
  min-height: 190px;
  border: 1px solid var(--border);
  border-radius: var(--radius);
  background: var(--code-bg);
  transition: border-color 0.12s, background-color 0.12s;
}
.jce:focus-within {
  border-color: var(--primary);
  background: var(--input-bg);
}
.jce-mirror,
.jce-input {
  font-family: var(--mono);
  font-size: 13.5px;
  line-height: 1.6;
  padding: 10px 12px;
  letter-spacing: normal;
  tab-size: 2;
  white-space: pre;
}
.jce-mirror {
  position: absolute;
  inset: 0;
  margin: 0;
  overflow: hidden;
  pointer-events: none;
  color: var(--text);
}
.jce-input {
  display: block;
  width: 100%;
  min-height: 190px;
  margin: 0;
  border: 0;
  border-radius: inherit;
  outline: none;
  resize: vertical;
  overflow: auto;
  background: transparent;
  color: transparent;
  caret-color: var(--text);
}
.jce-input::placeholder {
  color: var(--muted);
}
.jce-input::selection {
  background: var(--primary-soft);
}
</style>
