<script setup lang="ts">
import { computed, ref } from "vue";
import { t } from "../i18n";
import { emptyAuth } from "../stores/app";
import type { AuthConfig, KV, SharedParams } from "../types";
import KvEditor from "./KvEditor.vue";
import AuthEditor from "./AuthEditor.vue";

type TabKey = "headers" | "query" | "cookies" | "auth";
const TABS: { key: TabKey; labelKey: "shared.headers" | "shared.query" | "shared.cookies" | "shared.auth" }[] = [
  { key: "headers", labelKey: "shared.headers" },
  { key: "query", labelKey: "shared.query" },
  { key: "cookies", labelKey: "shared.cookies" },
  { key: "auth", labelKey: "shared.auth" },
];

// shared 由父组件持有草稿对象，这里直接读写其字段，保证父级拿到的始终是最新配置
const props = defineProps<{ shared: SharedParams }>();
const emit = defineEmits<{ change: [] }>();

function authConfigured(a: AuthConfig | undefined): boolean {
  const kind = (a?.auth_type ?? "").trim().toLowerCase();
  return !!kind && kind !== "none";
}

const auth = computed<AuthConfig>(() => props.shared.auth ?? emptyAuth());

const tab = ref<TabKey>(initialTab());

function initialTab(): TabKey {
  for (const k of ["headers", "query", "cookies"] as const) {
    if (props.shared[k].some((r) => r.key.trim())) return k;
  }
  return authConfigured(props.shared.auth) ? "auth" : "headers";
}

function countOf(key: TabKey): number {
  if (key === "auth") return authConfigured(auth.value) ? 1 : 0;
  return props.shared[key].filter((r) => r.enabled && r.key.trim()).length;
}

function setRows(key: "headers" | "query" | "cookies", rows: KV[]) {
  props.shared[key] = rows;
  emit("change");
}

function setAuth(value: AuthConfig) {
  props.shared.auth = value;
  emit("change");
}
</script>

<template>
  <div class="shared-editor-root">
    <div class="tabs shared-tabs" role="tablist">
      <button
        v-for="item in TABS"
        :key="item.key"
        type="button"
        class="tab"
        role="tab"
        :aria-selected="tab === item.key"
        :class="{ active: tab === item.key }"
        @click="tab = item.key"
      >
        {{ t(item.labelKey) }} <em v-if="countOf(item.key)">{{ countOf(item.key) }}</em>
      </button>
    </div>
    <div class="shared-editor">
      <KvEditor
        v-if="tab === 'headers'"
        :rows="shared.headers"
        :key-placeholder="t('kv.headerName')"
        :value-placeholder="t('kv.headerValue')"
        show-description
        show-type
        @update:rows="(rows: KV[]) => setRows('headers', rows)"
      />
      <KvEditor
        v-else-if="tab === 'query'"
        :rows="shared.query"
        :key-placeholder="t('kv.paramName')"
        :value-placeholder="t('kv.paramValue')"
        show-description
        show-type
        @update:rows="(rows: KV[]) => setRows('query', rows)"
      />
      <KvEditor
        v-else-if="tab === 'cookies'"
        :rows="shared.cookies"
        :key-placeholder="t('kv.cookieName')"
        :value-placeholder="t('kv.cookieValue')"
        show-description
        show-type
        @update:rows="(rows: KV[]) => setRows('cookies', rows)"
      />
      <AuthEditor v-else :model-value="auth" @update:model-value="setAuth" />
    </div>
    <p class="hint">{{ tab === "auth" ? t("shared.authHint") : t("shared.mergeHint") }}</p>
  </div>
</template>

<style scoped>
.shared-editor-root {
  display: flex;
  flex-direction: column;
  min-height: 0;
}
.shared-tabs {
  flex: none;
  padding: 0;
  border-bottom: 1px solid var(--border);
}
.shared-tabs em {
  font-style: normal;
  color: var(--primary);
  font-size: 12.5px;
  margin-left: 3px;
}
.shared-editor {
  min-height: 230px;
  max-height: 46vh;
  overflow: auto;
}
.hint {
  margin: 10px 0 0;
  font-size: 12.5px;
  line-height: 1.7;
  color: var(--muted);
}
</style>
