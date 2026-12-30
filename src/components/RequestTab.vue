<script setup lang="ts">
import { computed, ref } from "vue";
import { t } from "../i18n";
import { useAppStore } from "../stores/app";
import type { KV, RequestTabState } from "../types";
import CodeGenDialog from "../dialogs/CodeGenDialog.vue";
import AssertEditor from "./AssertEditor.vue";
import AuthEditor from "./AuthEditor.vue";
import KvEditor from "./KvEditor.vue";
import MethodSelect from "./MethodSelect.vue";
import ResponsePane from "./ResponsePane.vue";

const props = defineProps<{ tab: RequestTabState }>();
const store = useAppStore();
const codegenOpen = ref(false);

const paramCount = computed(() => countEnabled(props.tab.spec.query));
const headerCount = computed(() => countEnabled(props.tab.spec.headers));
const cookieCount = computed(() => countEnabled(props.tab.spec.cookies));
const assertionCount = computed(() => props.tab.spec.assertions.filter((a) => a.enabled).length);

function countEnabled(rows: KV[]): number {
  return rows.filter((r) => r.enabled && r.key.trim()).length;
}

const bodyPlaceholder = computed(() => {
  switch (props.tab.spec.body_type) {
    case "json":
      return '{\n  "name": "{{name}}"\n}';
    case "graphql":
      return '{\n  "query": "query { me { id name } }",\n  "variables": {}\n}';
    case "xml":
      return "<root><name>{{name}}</name></root>";
    case "binary":
      return t("req.bodyPh.binary");
    default:
      return t("req.bodyPh.default");
  }
});

function mark() {
  store.touch(props.tab);
}

function send() {
  void store.sendTab(props.tab);
}

function save() {
  void store.saveTab(props.tab);
}

function onEnvChange(e: Event) {
  void store.selectEnv(Number((e.target as HTMLSelectElement).value));
}

function onKeydown(e: KeyboardEvent) {
  if ((e.ctrlKey || e.metaKey) && e.key === "Enter") {
    e.preventDefault();
    e.stopPropagation();
    send();
  }
}
</script>

<template>
  <div class="rt" @keydown="onKeydown">
    <div class="rt-head" @input="mark" @change="mark">
      <div class="row">
        <input v-model="tab.name" class="input name-input" :placeholder="t('req.namePh')" />
        <select class="select env-select" :value="store.activeEnvId" :title="t('req.envTitle')" @change="onEnvChange">
          <option v-for="e in store.environments" :key="e.id" :value="e.id">{{ t("top.envPrefix", { name: e.name }) }}</option>
        </select>
        <span v-if="tab.dirty" class="pill warn">{{ t("req.unsaved") }}</span>
        <span v-if="tab.api_id" class="muted small">#{{ tab.api_id }}</span>
        <span class="spacer"></span>
        <button class="btn" :title="t('req.codegenTitle')" @click="codegenOpen = true">{{ t("req.codegen") }}</button>
        <button class="btn" @click="save">{{ t("req.save") }}</button>
        <button class="btn primary" :disabled="tab.sending" @click="send">{{ tab.sending ? t("req.sending") : t("req.send") }}</button>
      </div>
      <div class="row url-row">
        <MethodSelect v-model="tab.spec.method" />
        <input
          v-model="tab.spec.url"
          class="input url-input mono"
          :placeholder="t('req.urlPh')"
        />
      </div>
    </div>

    <div class="tabs rt-tabs">
      <button type="button" class="tab" :class="{ active: tab.reqTab === 'params' }" @click="tab.reqTab = 'params'">
        {{ t("req.tab.params") }} <em v-if="paramCount">{{ paramCount }}</em>
      </button>
      <button type="button" class="tab" :class="{ active: tab.reqTab === 'headers' }" @click="tab.reqTab = 'headers'">
        {{ t("req.tab.headers") }} <em v-if="headerCount">{{ headerCount }}</em>
      </button>
      <button type="button" class="tab" :class="{ active: tab.reqTab === 'cookies' }" @click="tab.reqTab = 'cookies'">
        {{ t("req.tab.cookies") }} <em v-if="cookieCount">{{ cookieCount }}</em>
      </button>
      <button type="button" class="tab" :class="{ active: tab.reqTab === 'auth' }" @click="tab.reqTab = 'auth'">
        {{ t("req.tab.auth") }} <em v-if="tab.spec.auth.auth_type !== 'none'">●</em>
      </button>
      <button type="button" class="tab" :class="{ active: tab.reqTab === 'body' }" @click="tab.reqTab = 'body'">
        {{ t("req.tab.body") }} <em v-if="tab.spec.body_type !== 'none'">●</em>
      </button>
      <button type="button" class="tab" :class="{ active: tab.reqTab === 'pre' }" @click="tab.reqTab = 'pre'">
        {{ t("req.tab.pre") }} <em v-if="tab.spec.pre_script.trim()">●</em>
      </button>
      <button type="button" class="tab" :class="{ active: tab.reqTab === 'post' }" @click="tab.reqTab = 'post'">
        {{ t("req.tab.post") }} <em v-if="tab.spec.post_script.trim()">●</em>
      </button>
      <button type="button" class="tab" :class="{ active: tab.reqTab === 'assertions' }" @click="tab.reqTab = 'assertions'">
        {{ t("req.tab.assertions") }} <em v-if="assertionCount">{{ assertionCount }}</em>
      </button>
    </div>

    <div class="rt-req" @input="mark" @change="mark">
      <div v-if="tab.reqTab === 'params'">
        <p class="hint">{{ t("req.paramsHint") }}</p>
        <KvEditor v-model:rows="tab.spec.query" :key-placeholder="t('kv.paramName')" :value-placeholder="t('kv.paramValue')" show-description />
      </div>

      <div v-else-if="tab.reqTab === 'headers'">
        <p class="hint">{{ t("req.headersHint") }}</p>
        <KvEditor v-model:rows="tab.spec.headers" :key-placeholder="t('kv.headerName')" :value-placeholder="t('kv.headerValue')" show-description />
      </div>

      <div v-else-if="tab.reqTab === 'cookies'">
        <p class="hint">{{ t("req.cookiesHint") }}</p>
        <KvEditor v-model:rows="tab.spec.cookies" :key-placeholder="t('kv.cookieName')" :value-placeholder="t('kv.cookieValue')" show-description />
      </div>

      <div v-else-if="tab.reqTab === 'auth'">
        <AuthEditor v-model="tab.spec.auth" />
      </div>

      <div v-else-if="tab.reqTab === 'body'">
        <div class="row" style="margin-bottom: 10px">
          <label class="muted small">{{ t("req.bodyType") }}</label>
          <select v-model="tab.spec.body_type" class="select" style="width: 280px">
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
        <p v-if="tab.spec.body_type === 'none'" class="hint">{{ t("req.bodyNoneHint") }}</p>
        <template v-else-if="tab.spec.body_type === 'form_data'">
          <p class="hint">{{ t("req.formHint") }}</p>
          <KvEditor v-model:rows="tab.spec.form_data" :key-placeholder="t('kv.fieldName')" :value-placeholder="t('kv.formValuePh')" show-description />
        </template>
        <template v-else-if="tab.spec.body_type === 'urlencoded'">
          <p class="hint">{{ t("req.urlencodedHint") }}</p>
          <KvEditor v-model:rows="tab.spec.urlencoded" :key-placeholder="t('kv.fieldName')" :value-placeholder="t('kv.fieldValue')" show-description />
        </template>
        <template v-else>
          <textarea v-model="tab.spec.body" class="code-area" rows="9" :placeholder="bodyPlaceholder"></textarea>
          <p v-if="tab.spec.body_type === 'binary'" class="hint">{{ t("req.binaryHint") }}</p>
        </template>
      </div>

      <div v-else-if="tab.reqTab === 'pre'">
        <p class="hint">{{ t("req.preHint") }}</p>
        <textarea v-model="tab.spec.pre_script" class="code-area" rows="10" :placeholder="t('req.prePh')"></textarea>
      </div>

      <div v-else-if="tab.reqTab === 'post'">
        <p class="hint">{{ t("req.postHint") }}</p>
        <textarea v-model="tab.spec.post_script" class="code-area" rows="10" :placeholder="t('req.postPh')"></textarea>
      </div>

      <div v-else>
        <p class="hint">{{ t("req.assertHint") }}</p>
        <AssertEditor v-model="tab.spec.assertions" />
      </div>
    </div>

    <div class="rt-resp">
      <ResponsePane :tab="tab" />
    </div>

    <CodeGenDialog v-model:open="codegenOpen" :spec="tab.spec" />
  </div>
</template>

<style scoped>
.rt {
  display: flex;
  flex-direction: column;
  height: 100%;
  min-height: 0;
  background: var(--panel);
}
.rt-head {
  padding: 12px 16px;
  display: flex;
  flex-direction: column;
  gap: 10px;
  border-bottom: 1px solid var(--border);
  flex: none;
}
.rt-head .row {
  gap: 10px;
  flex-wrap: wrap;
}
.name-input {
  flex: 1 1 180px;
  width: auto;
  max-width: 280px;
  font-weight: 600;
}
.env-select {
  width: 180px;
  flex: none;
}
.url-row {
  gap: 8px;
  flex-wrap: nowrap !important;
}
.url-input {
  flex: 1;
  height: 38px;
  font-size: 14px;
  min-width: 0;
}
.rt-tabs {
  padding: 0 10px 0 12px;
}
.rt-tabs em {
  font-style: normal;
  color: var(--primary);
  font-size: 12.5px;
  margin-left: 3px;
}
.rt-req {
  margin: 12px 16px;
  padding: 12px 14px;
  border: 1px solid var(--border);
  border-radius: 8px;
  background: var(--panel-2);
  flex: 0 1 auto;
  max-height: 40%;
  overflow: auto;
  min-height: 140px;
}
.rt-resp {
  flex: 1;
  min-height: 0;
  border-top: 1px solid var(--border);
  display: flex;
  flex-direction: column;
}
.hint {
  margin: 0 0 10px;
  font-size: 13px;
  color: var(--muted);
  line-height: 1.7;
}
.hint code {
  background: var(--inline-code-bg);
  padding: 1px 5px;
  border-radius: 4px;
  color: var(--inline-code-text);
  font-size: 12.5px;
}
</style>
