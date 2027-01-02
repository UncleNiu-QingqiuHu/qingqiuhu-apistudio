<script setup lang="ts">
import { ref, watch } from "vue";
import { renderMarkdownHtml } from "../utils/markdownHtml";

// 安全 Markdown 视图：动态加载 marked 渲染，原始 HTML 全部转义，链接限制协议；
// 用于小青助理回复与接口文档的 Markdown 预览，避免在主包里静态引入渲染库。
const props = defineProps<{ source: string }>();

const html = ref("");
let seq = 0;

watch(
  () => props.source,
  async (src) => {
    const id = ++seq;
    if (!src) {
      html.value = "";
      return;
    }
    try {
      const out = await renderMarkdownHtml(src);
      if (id === seq) html.value = out;
    } catch {
      if (id === seq) html.value = "";
    }
  },
  { immediate: true },
);
</script>

<template>
  <div class="md-view" v-html="html"></div>
</template>
