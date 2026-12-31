<script setup lang="ts">
import { computed, onMounted, onUnmounted, ref, watch } from "vue";
import { api } from "../api";
import { t } from "../i18n";
import { errText, useAppStore } from "../stores/app";
import type { RequestSpec } from "../types";
import { copyText } from "../utils";

const props = defineProps<{ open: boolean; spec: RequestSpec }>();
const emit = defineEmits<{ "update:open": [value: boolean] }>();
const store = useAppStore();

const LANG_KEY = "apistudio.codegenLang";
const language = ref("curl");
const code = ref("");
const error = ref("");
const loading = ref(false);

// 语言按常见生态分组，覆盖 Shell / HTTP / JS / Python / Java / Kotlin / C# / PHP / Ruby / Go / Rust / Swift / Dart
const languageGroups = [
  {
    label: "Shell / HTTP",
    items: [
      { value: "curl", label: "cURL" },
      { value: "http", label: "HTTP" },
      { value: "win_shell", label: "PowerShell" },
    ],
  },
  {
    label: "JavaScript",
    items: [
      { value: "fetch", label: "JavaScript - fetch" },
      { value: "axios", label: "JavaScript - axios" },
    ],
  },
  { label: "Python", items: [{ value: "python", label: "Python - requests" }] },
  {
    label: "Java",
    items: [
      { value: "java_http", label: "Java - HttpClient" },
      { value: "java_okhttp", label: "Java - OkHttp" },
    ],
  },
  { label: "Kotlin", items: [{ value: "kotlin", label: "Kotlin - OkHttp" }] },
  { label: "C#", items: [{ value: "csharp", label: "C# - HttpClient" }] },
  { label: "PHP", items: [{ value: "php", label: "PHP - cURL" }] },
  { label: "Ruby", items: [{ value: "ruby", label: "Ruby - Net::HTTP" }] },
  { label: "Go", items: [{ value: "go", label: "Go - net/http" }] },
  { label: "Rust", items: [{ value: "rust", label: "Rust - reqwest" }] },
  { label: "Swift", items: [{ value: "swift", label: "Swift - URLSession" }] },
  { label: "Dart", items: [{ value: "dart", label: "Dart - http" }] },
];
const allLanguageValues = languageGroups.flatMap((g) => g.items.map((i) => i.value));
const currentLabel = computed(() => {
  for (const g of languageGroups) {
    const hit = g.items.find((i) => i.value === language.value);
    if (hit) return hit.label;
  }
  return language.value;
});

function readLang(): string {
  try {
    const saved = localStorage.getItem(LANG_KEY);
    if (saved && allLanguageValues.includes(saved)) return saved;
  } catch {
    /* 本地存储不可用时使用默认语言 */
  }
  return "curl";
}

function rememberLang(value: string) {
  try {
    localStorage.setItem(LANG_KEY, value);
  } catch {
    /* 忽略持久化失败，不影响代码生成 */
  }
}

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
    if (open) {
      language.value = readLang();
      void generate();
    }
  },
);

watch(language, (value) => {
  rememberLang(value);
  if (props.open) void generate();
});

async function copy() {
  const ok = await copyText(code.value);
  store.notify(ok ? t("codegen.copied") : t("common.copyFailed"), ok ? "ok" : "err");
}

function close() {
  emit("update:open", false);
}

function onKeydown(e: KeyboardEvent) {
  if (e.key === "Escape" && props.open) {
    e.stopPropagation();
    close();
  }
}

onMounted(() => document.addEventListener("keydown", onKeydown, true));
onUnmounted(() => document.removeEventListener("keydown", onKeydown, true));
</script>

<template>
  <Teleport to="body">
    <div v-if="open" class="cg-mask" @click.self="close">
      <aside class="cg-drawer" role="dialog" aria-modal="true" :aria-label="t('codegen.title')">
        <div class="cg-head">
          <span class="cg-title">{{ t("codegen.title") }}</span>
          <button type="button" class="cg-x" :title="t('common.close')" :aria-label="t('common.close')" @click="close">
            <svg viewBox="0 0 24 24" width="16" height="16" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" aria-hidden="true">
              <path d="M6 6l12 12M18 6 6 18" />
            </svg>
          </button>
        </div>

        <div class="cg-toolbar">
          <label class="cg-label" for="cg-language">{{ t("codegen.language") }}</label>
          <select id="cg-language" v-model="language" class="select cg-select">
            <optgroup v-for="g in languageGroups" :key="g.label" :label="g.label">
              <option v-for="l in g.items" :key="l.value" :value="l.value">{{ l.label }}</option>
            </optgroup>
          </select>
          <button type="button" class="btn sm" :disabled="loading" @click="generate">
            {{ loading ? t("codegen.regenerate") + "…" : t("codegen.regenerate") }}
          </button>
          <span class="cg-note muted small">{{ t("codegen.varsNote") }}</span>
        </div>

        <div class="cg-body">
          <div v-if="error" class="pill err">{{ error }}</div>
          <pre v-else class="cg-code" :data-lang="language" :aria-label="currentLabel">{{ code }}</pre>
        </div>

        <div class="cg-foot">
          <span class="muted small cg-count">{{ t("codegen.lines", { n: code.split("\n").length }) }}</span>
          <span class="spacer"></span>
          <button type="button" class="btn" :disabled="!code" @click="copy">{{ t("codegen.copy") }}</button>
          <button type="button" class="btn primary" @click="close">{{ t("common.close") }}</button>
        </div>
      </aside>
    </div>
  </Teleport>
</template>

<style scoped>
.cg-mask {
  position: fixed;
  inset: 0;
  z-index: 240;
  display: flex;
  justify-content: flex-end;
  background: var(--modal-mask);
}
.cg-drawer {
  width: 620px;
  max-width: 94vw;
  height: 100%;
  display: flex;
  flex-direction: column;
  min-height: 0;
  background: var(--panel);
  border-left: 1px solid var(--border);
  box-shadow: -14px 0 42px var(--modal-shadow);
  animation: cg-slide-in 0.18s ease-out;
}
@keyframes cg-slide-in {
  from {
    transform: translateX(24px);
    opacity: 0.6;
  }
  to {
    transform: translateX(0);
    opacity: 1;
  }
}
.cg-head {
  flex: none;
  display: flex;
  align-items: center;
  gap: 8px;
  height: 52px;
  padding: 0 14px 0 18px;
  border-bottom: 1px solid var(--border);
}
.cg-title {
  flex: 1;
  font-size: 15px;
  font-weight: 600;
}
.cg-x {
  flex: none;
  width: 28px;
  height: 28px;
  display: inline-flex;
  align-items: center;
  justify-content: center;
  border: none;
  border-radius: 6px;
  background: transparent;
  color: var(--muted);
  cursor: pointer;
}
.cg-x:hover {
  background: var(--ghost-hover);
  color: var(--text);
}
.cg-toolbar {
  flex: none;
  display: flex;
  align-items: center;
  flex-wrap: wrap;
  gap: 8px 10px;
  padding: 12px 18px;
  border-bottom: 1px solid var(--border);
}
.cg-label {
  color: var(--muted);
  font-size: 13px;
}
.cg-select {
  width: 220px;
}
.cg-note {
  flex-basis: 100%;
  line-height: 1.5;
}
.cg-body {
  flex: 1;
  min-height: 0;
  display: flex;
  flex-direction: column;
  gap: 10px;
  padding: 14px 18px;
  overflow: hidden;
}
.cg-code {
  flex: 1;
  min-height: 0;
  margin: 0;
  padding: 14px 16px;
  border-radius: var(--radius);
  background: #0f172a;
  color: #e2e8f0;
  overflow: auto;
  white-space: pre;
  font-family: var(--mono);
  font-size: 13px;
  line-height: 1.65;
  tab-size: 4;
}
.cg-foot {
  flex: none;
  display: flex;
  align-items: center;
  gap: 8px;
  padding: 10px 18px 14px;
  border-top: 1px solid var(--border);
}
.cg-count {
  white-space: nowrap;
}
</style>
