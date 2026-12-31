<script setup lang="ts">
import { computed, ref } from "vue";
import { t, type MessageKey } from "../i18n";
import { useAppStore } from "../stores/app";
import type { KV, RequestTabState } from "../types";
import AssertEditor from "./AssertEditor.vue";
import JsonCodeEditor from "./JsonCodeEditor.vue";
import KvEditor from "./KvEditor.vue";

const props = defineProps<{ tab: RequestTabState }>();
const store = useAppStore();

const STATUSES = ["developing", "done", "modify", "deprecated"] as const;
type DesignTab = "headers" | "query" | "body" | "assertions";
const designTab = ref<DesignTab>("headers");

function countEnabled(rows: KV[]): number {
  return rows.filter((r) => r.enabled && r.key.trim()).length;
}
const headerCount = computed(() => countEnabled(props.tab.spec.headers));
const queryCount = computed(() => countEnabled(props.tab.spec.query));
const assertionCount = computed(() => props.tab.spec.assertions.filter((a) => a.enabled).length);

function mark() {
  store.touch(props.tab);
}

function statusLabel(value: string): string {
  return t(`req.status.${value}` as MessageKey);
}
</script>

<template>
  <div class="dp" @input="mark" @change="mark">
    <section class="dp-card">
      <div class="dp-card-head">{{ t("design.basic") }}</div>
      <div class="dp-card-body">
        <div class="dp-grid">
          <div class="field">
            <label>{{ t("design.name") }}</label>
            <input v-model="tab.name" class="input" :placeholder="t('req.namePh')" />
          </div>
          <div class="field">
            <label>{{ t("design.status") }}</label>
            <select v-model="tab.status" class="select">
              <option v-for="s in STATUSES" :key="s" :value="s">{{ statusLabel(s) }}</option>
              <option v-if="!STATUSES.includes(tab.status as (typeof STATUSES)[number])" :value="tab.status">
                {{ statusLabel(tab.status) }}
              </option>
            </select>
          </div>
          <div class="field dp-full">
            <label>{{ t("design.desc") }}</label>
            <textarea v-model="tab.description" class="textarea" rows="3" :placeholder="t('design.descPh')"></textarea>
          </div>
        </div>
        <div class="dp-foot">
          <span v-if="tab.api_id" class="muted small mono">#{{ tab.api_id }}</span>
          <span class="muted small">{{ t("design.saveHint") }}</span>
        </div>
      </div>
    </section>

    <section class="dp-card">
      <div class="dp-card-head">
        <span>{{ t("design.request") }}</span>
        <span class="method" :class="`m-${tab.spec.method}`">{{ tab.spec.method }}</span>
        <span class="dp-url mono ellipsis" :title="tab.spec.url">{{ tab.spec.url || "—" }}</span>
      </div>
      <div class="tabs dp-tabs" role="tablist">
        <button type="button" class="tab" role="tab" :aria-selected="designTab === 'headers'" :class="{ active: designTab === 'headers' }" @click="designTab = 'headers'">
          {{ t("req.tab.headers") }} <em v-if="headerCount">{{ headerCount }}</em>
        </button>
        <button type="button" class="tab" role="tab" :aria-selected="designTab === 'query'" :class="{ active: designTab === 'query' }" @click="designTab = 'query'">
          {{ t("req.tab.params") }} <em v-if="queryCount">{{ queryCount }}</em>
        </button>
        <button type="button" class="tab" role="tab" :aria-selected="designTab === 'body'" :class="{ active: designTab === 'body' }" @click="designTab = 'body'">
          {{ t("req.tab.body") }} <em v-if="tab.spec.body_type !== 'none'">●</em>
        </button>
        <button
          type="button"
          class="tab"
          role="tab"
          :aria-selected="designTab === 'assertions'"
          :class="{ active: designTab === 'assertions' }"
          @click="designTab = 'assertions'"
        >
          {{ t("req.tab.assertions") }} <em v-if="assertionCount">{{ assertionCount }}</em>
        </button>
      </div>
      <div class="dp-card-body dp-pane">
        <template v-if="designTab === 'headers'">
          <KvEditor
            v-model:rows="tab.spec.headers"
            :key-placeholder="t('kv.headerName')"
            :value-placeholder="t('kv.headerValue')"
            show-description
            show-type
          />
        </template>
        <template v-else-if="designTab === 'query'">
          <KvEditor
            v-model:rows="tab.spec.query"
            :key-placeholder="t('kv.paramName')"
            :value-placeholder="t('kv.paramValue')"
            show-description
            show-type
          />
        </template>
        <template v-else-if="designTab === 'body'">
          <div class="row dp-body-row">
            <label class="muted small">{{ t("design.bodyType") }}</label>
            <select v-model="tab.spec.body_type" class="select dp-body-type">
              <option value="none">{{ t("req.body.none") }}</option>
              <option value="json">application/json</option>
              <option value="xml">application/xml</option>
              <option value="text">text/plain</option>
              <option value="html">text/html</option>
              <option value="form_data">multipart/form-data</option>
              <option value="urlencoded">application/x-www-form-urlencoded</option>
              <option value="graphql">{{ t("req.body.graphql") }}</option>
              <option value="binary">{{ t("req.body.binary") }}</option>
            </select>
          </div>
          <p v-if="tab.spec.body_type === 'none'" class="hint">{{ t("design.bodyNone") }}</p>
          <template v-else-if="tab.spec.body_type === 'form_data'">
            <KvEditor v-model:rows="tab.spec.form_data" :key-placeholder="t('kv.fieldName')" :value-placeholder="t('kv.formValuePh')" show-description show-type />
          </template>
          <template v-else-if="tab.spec.body_type === 'urlencoded'">
            <KvEditor v-model:rows="tab.spec.urlencoded" :key-placeholder="t('kv.fieldName')" :value-placeholder="t('kv.fieldValue')" show-description show-type />
          </template>
          <JsonCodeEditor
            v-else-if="tab.spec.body_type === 'json' || tab.spec.body_type === 'graphql'"
            v-model="tab.spec.body"
            :placeholder="t('req.bodyPh.default')"
            :rows="8"
          />
          <textarea v-else v-model="tab.spec.body" class="code-area dp-body-area" rows="8" :placeholder="t('req.bodyPh.default')"></textarea>
        </template>
        <template v-else>
          <AssertEditor v-model="tab.spec.assertions" />
        </template>
      </div>
    </section>
  </div>
</template>

<style scoped>
.dp {
  flex: 1;
  min-height: 0;
  overflow: auto;
  padding: 14px 16px 20px;
  display: flex;
  flex-direction: column;
  gap: 14px;
  background: var(--panel);
}
.dp-card {
  border: 1px solid var(--border);
  border-radius: 8px;
  background: var(--panel);
  flex: none;
}
.dp-card-head {
  display: flex;
  align-items: center;
  gap: 10px;
  padding: 11px 14px;
  border-bottom: 1px solid var(--border);
  font-weight: 600;
  font-size: 14px;
  min-width: 0;
}
.dp-card-body {
  padding: 14px;
  display: flex;
  flex-direction: column;
  gap: 10px;
}
.dp-grid {
  display: grid;
  grid-template-columns: minmax(0, 1.4fr) minmax(0, 1fr);
  gap: 14px;
}
.dp-full {
  grid-column: 1 / -1;
}
.dp-foot {
  display: flex;
  align-items: center;
  gap: 10px;
  flex-wrap: wrap;
}
.dp-url {
  flex: 1;
  min-width: 0;
  font-size: 12.5px;
  font-weight: 400;
  color: var(--text-2);
}
.dp-tabs {
  padding: 0 10px 0 12px;
  flex: none;
}
.dp-tabs em {
  font-style: normal;
  color: var(--primary);
  font-size: 12.5px;
  margin-left: 3px;
}
.dp-pane {
  min-height: 210px;
}
.dp-body-row {
  gap: 10px;
}
.dp-body-type {
  width: 280px;
}
.dp-body-area {
  min-height: 150px;
}
</style>
