<script setup lang="ts">
import { ref, watch } from "vue";
import { api } from "../api";
import { errText, useAppStore } from "../stores/app";
import type { RequestSpec } from "../types";
import { copyText } from "../utils";

const props = defineProps<{ open: boolean; spec: RequestSpec }>();
const emit = defineEmits<{ "update:open": [value: boolean] }>();
const store = useAppStore();

const language = ref("curl");
const code = ref("");
const error = ref("");
const loading = ref(false);

const languages = [
  { value: "curl", label: "cURL" },
  { value: "fetch", label: "JavaScript - fetch" },
  { value: "axios", label: "JavaScript - axios" },
  { value: "python", label: "Python - requests" },
  { value: "rust", label: "Rust - reqwest" },
  { value: "go", label: "Go - net/http" },
];

async function generate() {
  loading.value = true;
  error.value = "";
  try {
    // 使用当前环境 + 全局变量的合并结果替换 {{变量}}，生成可直接运行的代码
    code.value = await api.generateCode(props.spec, store.mergedVars, language.value);
  } catch (e) {
    error.value = errText(e);
    code.value = "";
  } finally {
    loading.value = false;
  }
}

watch(
  () => props.open,
  (open) => {
    if (open) void generate();
  },
);

watch(language, () => {
  if (props.open) void generate();
});

async function copy() {
  const ok = await copyText(code.value);
  store.notify(ok ? "代码已复制" : "复制失败", ok ? "ok" : "err");
}

function close() {
  emit("update:open", false);
}
</script>

<template>
  <div v-if="open" class="modal-mask" @click.self="close">
    <div class="modal wide">
      <div class="modal-head">生成代码</div>
      <div class="modal-body">
        <div class="row">
          <label class="muted" style="width: 70px">语言</label>
          <select v-model="language" class="select" style="width: 240px">
            <option v-for="l in languages" :key="l.value" :value="l.value">{{ l.label }}</option>
          </select>
          <span class="muted small">已按当前环境变量替换 &#123;&#123;变量&#125;&#125;</span>
          <span class="spacer"></span>
          <button class="btn sm" :disabled="loading" @click="generate">重新生成</button>
        </div>
        <div v-if="error" class="pill err">{{ error }}</div>
        <pre v-else class="code-box">{{ code }}</pre>
      </div>
      <div class="modal-foot">
        <button class="btn" @click="copy">复制代码</button>
        <button class="btn primary" @click="close">关闭</button>
      </div>
    </div>
  </div>
</template>

<style scoped>
.code-box {
  background: #0f172a;
  color: #e2e8f0;
  border-radius: var(--radius);
  padding: 12px 14px;
  max-height: 52vh;
  overflow: auto;
  white-space: pre;
  font-size: 12px;
  line-height: 1.6;
}
</style>
