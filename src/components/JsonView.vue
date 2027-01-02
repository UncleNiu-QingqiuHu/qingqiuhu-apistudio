<script setup lang="ts">
import { computed } from "vue";
import { formatJsonForDisplay, jsonHighlightHtml } from "../utils/highlight";

// 只读 JSON 高亮展示：合法 JSON 自动格式化并按 token 着色，超过 3000 行或非 JSON 时退化为纯文本 pre。
// 根节点就是 <pre>，父组件的 pre 样式与类属性会直接落在根节点上，便于在各处替换原 <pre>。
const props = withDefaults(defineProps<{ text: string; format?: boolean }>(), { format: true });

const MAX_LINES = 3000;

const view = computed<{ html: string; plain: string | null }>(() => {
  const raw = props.text ?? "";
  const formatted = props.format ? formatJsonForDisplay(raw) : { text: raw, isJson: false };
  const lines = formatted.text.split("\n");
  if (lines.length > MAX_LINES) return { html: "", plain: formatted.text };
  return { html: jsonHighlightHtml(formatted.text), plain: null };
});
</script>

<template>
  <pre class="json-view"><template v-if="view.plain !== null">{{ view.plain }}</template><span v-else v-html="view.html"></span></pre>
</template>
