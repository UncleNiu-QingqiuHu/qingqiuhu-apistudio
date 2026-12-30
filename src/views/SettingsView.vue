<script setup lang="ts">
import { computed, onMounted, ref, watch } from "vue";
import { api } from "../api";
import { locale, setLocale, t } from "../i18n";
import { errText, useAppStore } from "../stores/app";
import { setTheme, theme } from "../theme";
import type { AgentConfig, AppSettings } from "../types";
import { copyText, deepClone } from "../utils";

const store = useAppStore();
const draft = ref<AppSettings>(deepClone(store.settings));
const saving = ref(false);
const testing = ref(false);
const testResult = ref("");
const testOk = ref(false);

function syncDraft() {
  draft.value = deepClone(store.settings);
}

onMounted(async () => {
  if (!store.appInfo) {
    try {
      store.appInfo = await api.getAppInfo();
    } catch {
      /* 信息缺失不影响设置编辑 */
    }
  }
  syncDraft();
});

watch(
  () => store.settings,
  () => {
    if (!saving.value) syncDraft();
  },
);

const mcpMain = computed(() => JSON.stringify(store.appInfo?.mcp_example ?? {}, null, 2));
const mcpStandalone = computed(() => JSON.stringify(store.appInfo?.mcp_example_standalone ?? {}, null, 2));

function onAgentInput(field: keyof AgentConfig, e: Event) {
  const el = e.target as HTMLInputElement;
  const n = draft.value.agent;
  if (field === "temperature") n.temperature = Number(el.value) || 0;
  else if (field === "max_steps") n.max_steps = Math.max(1, Math.min(32, Math.round(Number(el.value) || 8)));
  else if (field === "base_url") n.base_url = el.value;
  else if (field === "api_key") n.api_key = el.value;
  else n.model = el.value;
}

async function save() {
  saving.value = true;
  try {
    const payload: AppSettings = {
      ...deepClone(draft.value),
      // 保留由其它界面维护的运行时字段
      active_env_id: store.settings.active_env_id,
      last_project_id: store.settings.last_project_id,
      global_vars: deepClone(store.globalVars),
    };
    await store.saveSettings(payload);
    syncDraft();
    store.notify(t("settings.saved"), "ok");
  } catch (e) {
    store.notify(errText(e), "err");
  } finally {
    saving.value = false;
  }
}

async function testAgent() {
  if (testing.value) return;
  testing.value = true;
  testResult.value = "";
  try {
    const msg = await api.testAgentConnection(deepClone(draft.value.agent));
    testOk.value = true;
    testResult.value = msg || t("settings.connected");
  } catch (e) {
    testOk.value = false;
    testResult.value = errText(e);
  } finally {
    testing.value = false;
  }
}

async function copy(text: string, label: string) {
  const ok = await copyText(text);
  store.notify(ok ? t("common.copyLabel", { label }) : t("common.copyFailed"), ok ? "ok" : "err");
}
</script>

<template>
  <div class="view">
    <div class="view-head">
      <h3>{{ t("settings.title") }}</h3>
      <span class="muted small">{{ t("settings.subtitle") }}</span>
      <span class="spacer"></span>
      <button class="btn sm" @click="syncDraft">{{ t("settings.reset") }}</button>
      <button class="btn sm primary" :disabled="saving" @click="save">{{ saving ? t("settings.saving") : t("settings.save") }}</button>
    </div>

    <div class="scroll">
      <div class="cols">
        <section class="panel card">
          <div class="card-head">{{ t("settings.appearance") }}</div>
          <div class="card-body">
            <div class="form-grid">
              <div class="field">
                <label>{{ t("settings.theme") }}</label>
                <div class="seg-picker">
                  <button :class="{ on: theme === 'light' }" @click="setTheme('light')">☀ {{ t("settings.themeLight") }}</button>
                  <button :class="{ on: theme === 'dark' }" @click="setTheme('dark')">☾ {{ t("settings.themeDark") }}</button>
                </div>
              </div>
              <div class="field">
                <label>{{ t("settings.language") }}</label>
                <div class="seg-picker">
                  <button :class="{ on: locale === 'zh' }" @click="setLocale('zh')">{{ t("settings.langZh") }}</button>
                  <button :class="{ on: locale === 'en' }" @click="setLocale('en')">{{ t("settings.langEn") }}</button>
                </div>
              </div>
            </div>
            <p class="hint">{{ t("settings.themeHint") }}</p>
          </div>
        </section>

        <section class="panel card">
          <div class="card-head">{{ t("settings.engine") }}</div>
          <div class="card-body">
            <label class="check-row">
              <input v-model="draft.verify_tls" type="checkbox" />
              <span>{{ t("settings.verifyTls") }}</span>
            </label>
            <label class="check-row">
              <input v-model="draft.follow_redirects" type="checkbox" />
              <span>{{ t("settings.followRedirects") }}</span>
            </label>
            <div class="form-grid">
              <div class="field">
                <label>{{ t("settings.timeout") }}</label>
                <input v-model.number="draft.timeout_ms" class="input" type="number" min="1000" max="600000" step="1000" />
              </div>
              <div class="field">
                <label>{{ t("settings.historyLimit") }}</label>
                <input v-model.number="draft.history_limit" class="input" type="number" min="20" max="10000" step="10" />
              </div>
              <div class="field">
                <label>{{ t("settings.mockPort") }}</label>
                <input v-model.number="draft.mock_port" class="input" type="number" min="1024" max="65535" />
              </div>
            </div>
            <p class="hint">{{ t("settings.engineHint") }}</p>
          </div>
        </section>

        <section class="panel card">
          <div class="card-head">
            {{ t("settings.agentTitle") }}
            <span class="spacer"></span>
            <button class="btn sm" :disabled="testing" @click="testAgent">{{ testing ? t("settings.testing") : t("settings.test") }}</button>
          </div>
          <div class="card-body">
            <p class="hint">{{ t("settings.agentHint") }}</p>
            <div class="field">
              <label>{{ t("settings.baseUrl") }}</label>
              <input :value="draft.agent.base_url" class="input" placeholder="https://api.openai.com/v1" @input="onAgentInput('base_url', $event)" />
            </div>
            <div class="field">
              <label>{{ t("settings.apiKey") }}</label>
              <input :value="draft.agent.api_key" class="input" type="password" placeholder="sk-..." autocomplete="off" @input="onAgentInput('api_key', $event)" />
            </div>
            <div class="form-grid">
              <div class="field">
                <label>{{ t("settings.model") }}</label>
                <input :value="draft.agent.model" class="input" placeholder="gpt-4o-mini" @input="onAgentInput('model', $event)" />
              </div>
              <div class="field">
                <label>{{ t("settings.temperature") }}</label>
                <input :value="draft.agent.temperature" class="input" type="number" min="0" max="2" step="0.1" @input="onAgentInput('temperature', $event)" />
              </div>
              <div class="field">
                <label>{{ t("settings.maxSteps") }}</label>
                <input :value="draft.agent.max_steps" class="input" type="number" min="1" max="32" @input="onAgentInput('max_steps', $event)" />
              </div>
            </div>
            <div v-if="testResult" class="test-result" :class="testOk ? 'ok' : 'err'">{{ testResult }}</div>
          </div>
        </section>

        <section class="panel card">
          <div class="card-head">{{ t("settings.mcpTitle") }}</div>
          <div class="card-body">
            <p class="hint">{{ t("settings.mcpHint") }}</p>
            <div class="field">
              <label class="row">
                <span>{{ t("settings.way1") }}</span>
                <span class="spacer"></span>
                <button class="btn xs" @click="copy(mcpMain, t('settings.copyConfig'))">{{ t("settings.copyJson") }}</button>
              </label>
              <pre class="code-box">{{ mcpMain }}</pre>
            </div>
            <div class="field">
              <label class="row">
                <span>{{ t("settings.way2") }}</span>
                <span class="spacer"></span>
                <button class="btn xs" @click="copy(mcpStandalone, t('settings.copyConfig'))">{{ t("settings.copyJson") }}</button>
              </label>
              <pre class="code-box">{{ mcpStandalone }}</pre>
            </div>
            <p class="hint">{{ t("settings.mcpHint2") }}</p>
          </div>
        </section>

        <section class="panel card">
          <div class="card-head">{{ t("settings.about") }}</div>
          <div class="card-body">
            <div class="kv-line">
              <span class="muted">{{ t("settings.version") }}</span>
              <span class="mono">v{{ store.appInfo?.version ?? "0.0.0" }}</span>
              <button class="btn xs" @click="copy(store.appInfo?.version ?? '', t('settings.copyVersion'))">{{ t("common.copy") }}</button>
            </div>
            <div class="kv-line">
              <span class="muted">{{ t("settings.transport") }}</span>
              <span class="mono">{{ t("settings.transportValue", { v: store.appInfo?.transport ?? "stdio" }) }}</span>
            </div>
            <div class="kv-line">
              <span class="muted">{{ t("settings.dbFile") }}</span>
              <span class="mono selectable" style="flex: 1">{{ store.appInfo?.db_path ?? "—" }}</span>
              <button class="btn xs" @click="copy(store.appInfo?.db_path ?? '', t('settings.copyDbPath'))">{{ t("common.copy") }}</button>
            </div>
            <div class="kv-line">
              <span class="muted">{{ t("settings.dataDir") }}</span>
              <span class="mono selectable" style="flex: 1">{{ store.appInfo?.data_dir ?? "—" }}</span>
              <button class="btn xs" @click="copy(store.appInfo?.data_dir ?? '', t('settings.copyDataDir'))">{{ t("common.copy") }}</button>
            </div>
            <p class="hint">{{ t("settings.aboutHint") }}</p>
          </div>
        </section>
      </div>
    </div>
  </div>
</template>

<style scoped>
.view {
  flex: 1;
  min-height: 0;
  display: flex;
  flex-direction: column;
  padding: 12px 14px;
  gap: 10px;
  overflow: hidden;
  background: var(--bg);
}
.view-head {
  display: flex;
  align-items: center;
  gap: 8px;
  flex: none;
}
.view-head h3 {
  font-size: 15px;
}
.scroll {
  flex: 1;
  min-height: 0;
  overflow: auto;
  padding-right: 2px;
}
.cols {
  display: grid;
  grid-template-columns: repeat(auto-fit, minmax(460px, 1fr));
  gap: 10px;
  align-items: start;
  padding-bottom: 12px;
}
.card {
  background: var(--panel);
  display: flex;
  flex-direction: column;
}
.card-head {
  display: flex;
  align-items: center;
  gap: 6px;
  padding: 9px 12px;
  border-bottom: 1px solid var(--border);
  font-weight: 600;
  font-size: 12.5px;
}
.card-body {
  padding: 12px;
  display: flex;
  flex-direction: column;
  gap: 10px;
}
.check-row {
  display: flex;
  align-items: center;
  gap: 7px;
  font-size: 12.5px;
  cursor: pointer;
}
.form-grid {
  display: grid;
  grid-template-columns: 1fr 1fr;
  gap: 10px;
}
.seg-picker {
  display: inline-flex;
  border: 1px solid var(--border-strong);
  border-radius: var(--radius);
  overflow: hidden;
  width: fit-content;
}
.seg-picker button {
  border: none;
  background: var(--seg-bg);
  color: var(--text);
  padding: 5px 12px;
  cursor: pointer;
  font-size: 12.5px;
}
.seg-picker button + button {
  border-left: 1px solid var(--border-strong);
}
.seg-picker button.on {
  background: var(--primary-soft);
  color: var(--primary);
  font-weight: 600;
}
.hint {
  margin: 0;
  font-size: 12px;
  color: var(--muted);
  line-height: 1.65;
}
.hint code,
.code-box {
  font-family: var(--mono);
  font-size: 11.5px;
  background: var(--panel-2);
  border: 1px solid var(--border);
  border-radius: 4px;
  padding: 1px 4px;
}
.code-box {
  margin: 0;
  padding: 10px;
  overflow: auto;
  white-space: pre;
  max-height: 200px;
  background: var(--code-bg);
}
.test-result {
  font-size: 12.5px;
  padding: 7px 10px;
  border-radius: var(--radius);
  word-break: break-word;
}
.test-result.ok {
  background: var(--ok-soft);
  color: var(--ok);
}
.test-result.err {
  background: var(--danger-soft);
  color: var(--danger);
}
.kv-line {
  display: flex;
  align-items: center;
  gap: 8px;
  font-size: 12.5px;
}
.kv-line .muted {
  width: 96px;
  flex: none;
}
.selectable {
  user-select: text;
  word-break: break-all;
}
</style>
