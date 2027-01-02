<script setup lang="ts">
import { computed, onMounted, ref, watch } from "vue";
import { api } from "../api";
import JsonView from "../components/JsonView.vue";
import { locale, setLocale, t } from "../i18n";
import { errText, normalizeAgentBase, useAppStore } from "../stores/app";
import { setTheme, theme } from "../theme";
import type { AgentConfig, AppSettings, CloseAction, SecretStatus } from "../types";
import { copyText, deepClone } from "../utils";

const store = useAppStore();
const draft = ref<AppSettings>(deepClone(store.settings));
const saving = ref(false);
const testing = ref(false);
const testResult = ref("");
const testOk = ref(false);
const closeAction = ref<CloseAction>("ask");
const closeSaving = ref(false);
// 凭据保护：主密钥保护载体与主密钥状态、清凭据 / 重建主密钥的进行中标记
const secretStatus = ref<SecretStatus | null>(null);
const secretError = ref("");
const clearingSecrets = ref(false);
const resettingKeystore = ref(false);
// Cookie 罐：当前项目会话内已保存的 Cookie 条数
const cookieCount = ref(0);
const clearingCookies = ref(false);

async function openFolder(kind: "data" | "logs") {
  try {
    await api.openAppFolder(kind);
  } catch (e) {
    store.notify(errText(e), "err");
  }
}

async function refreshCookies() {
  try {
    cookieCount.value = (await api.cookieList(store.activeProjectId)).length;
  } catch {
    cookieCount.value = 0;
  }
}

async function clearCookies() {
  if (clearingCookies.value) return;
  const ok = await store.askConfirm(t("settings.cookieClear"), t("settings.cookieTitle"));
  if (!ok) return;
  clearingCookies.value = true;
  try {
    await api.cookieClear(store.activeProjectId);
    store.notify(t("settings.cookieCleared"), "ok");
  } catch (e) {
    store.notify(errText(e), "err");
  } finally {
    clearingCookies.value = false;
    await refreshCookies();
  }
}

async function refreshSecretStatus() {
  try {
    secretStatus.value = await api.secretStatus();
    secretError.value = "";
  } catch (e) {
    secretStatus.value = null;
    secretError.value = errText(e);
  }
}

async function clearWorkspaceSecrets() {
  if (clearingSecrets.value) return;
  const ok = await store.askConfirm(t("settings.clearWorkspaceSecretsConfirm"), t("settings.secretTitle"));
  if (!ok) return;
  clearingSecrets.value = true;
  try {
    const n = await api.clearWorkspaceSecrets();
    store.notify(t("settings.clearWorkspaceSecretsDone", { n }), "ok");
  } catch (e) {
    store.notify(errText(e), "err");
  } finally {
    clearingSecrets.value = false;
    await refreshSecretStatus();
  }
}

async function resetKeystore() {
  if (resettingKeystore.value) return;
  resettingKeystore.value = true;
  try {
    await api.resetKeystore();
    store.notify(t("settings.resetKeystoreDone"), "ok");
  } catch (e) {
    store.notify(errText(e), "err");
  } finally {
    resettingKeystore.value = false;
    await refreshSecretStatus();
  }
}

function syncDraft() {
  draft.value = deepClone(store.settings);
}

onMounted(async () => {
  try {
    closeAction.value = await api.closeActionGet();
  } catch {
    /* 读取失败时保持默认「每次询问」 */
  }
  if (!store.appInfo) {
    try {
      store.appInfo = await api.getAppInfo();
    } catch {
      /* 信息缺失不影响设置编辑 */
    }
  }
  syncDraft();
  await refreshSecretStatus();
  await refreshCookies();
});

watch(
  () => store.settings,
  () => {
    if (!saving.value) syncDraft();
  },
);

const CONTEXT_OPTIONS = [300000, 600000, 900000];
const fetchingModels = ref(false);
// 模型候选只来自用户刷新得到的真实模型列表，且按当前草稿里的 Base URL 匹配缓存
const modelOptions = computed(() => {
  const base = normalizeAgentBase(draft.value.agent.base_url || "");
  return base && base === store.agentModelCache.base ? store.agentModelCache.models : [];
});
const currentContext = computed(() => {
  const v = draft.value.agent.context_tokens;
  return CONTEXT_OPTIONS.includes(v) ? v : 600000;
});

function pickContext(value: number) {
  draft.value.agent.context_tokens = value;
}

async function refreshModels() {
  if (fetchingModels.value) return;
  if (!draft.value.agent.base_url.trim()) {
    store.notify(t("settings.needBaseUrl"), "warn");
    return;
  }
  fetchingModels.value = true;
  try {
    const list = await api.listAgentModels(deepClone(draft.value.agent));
    store.setAgentModels(draft.value.agent.base_url, list);
    if (!draft.value.agent.model.trim() && list.length) draft.value.agent.model = list[0];
    store.notify(t("settings.modelsFetched", { n: list.length }), "ok");
  } catch (e) {
    store.notify(errText(e), "err");
  } finally {
    fetchingModels.value = false;
  }
}

const mcpMain = computed(() => JSON.stringify(store.appInfo?.mcp_example ?? {}, null, 2));
const mcpStandalone = computed(() => JSON.stringify(store.appInfo?.mcp_example_standalone ?? {}, null, 2));

function onAgentInput(field: keyof AgentConfig, e: Event) {
  const el = e.target as HTMLInputElement;
  const n = draft.value.agent;
  if (field === "max_steps") n.max_steps = Math.max(1, Math.min(32, Math.round(Number(el.value) || 8)));
  else if (field === "base_url") n.base_url = el.value;
  else if (field === "api_key") n.api_key = el.value;
  else n.model = el.value;
}

/** 从刷新得到的模型下拉里选定模型并填入输入框。 */
function pickModel(e: Event) {
  const v = (e.target as HTMLSelectElement).value;
  if (v) draft.value.agent.model = v;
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
    await refreshSecretStatus();
  } catch (e) {
    store.notify(errText(e), "err");
  } finally {
    saving.value = false;
  }
}

async function setCloseAction(action: CloseAction) {
  if (closeSaving.value || closeAction.value === action) return;
  closeSaving.value = true;
  try {
    closeAction.value = await api.closeActionSet(action);
    store.notify(t("settings.closeActionSaved"), "ok");
  } catch (e) {
    store.notify(errText(e), "err");
  } finally {
    closeSaving.value = false;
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
  <div class="view settings-view">
    <div class="view-head">
      <h3>{{ t("settings.title") }}</h3>
      <span class="muted small">{{ t("settings.subtitle") }}</span>
      <span class="spacer"></span>
      <button class="btn sm" @click="syncDraft">{{ t("settings.reset") }}</button>
      <button class="btn sm primary" :disabled="saving" @click="save">{{ saving ? t("settings.saving") : t("settings.save") }}</button>
    </div>

    <div class="scroll">
      <div class="cols">
        <div class="col">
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
              <div class="check-list">
                <label class="check-row">
                  <input v-model="draft.verify_tls" type="checkbox" />
                  <span>{{ t("settings.verifyTls") }}</span>
                </label>
                <label class="check-row">
                  <input v-model="draft.follow_redirects" type="checkbox" />
                  <span>{{ t("settings.followRedirects") }}</span>
                </label>
              </div>
              <div class="form-grid three">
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
            <div class="card-head">{{ t("settings.windowTitle") }}</div>
            <div class="card-body">
              <div class="field">
                <label>{{ t("settings.closeAction") }}</label>
                <div class="seg-picker">
                  <button :class="{ on: closeAction === 'ask' }" :disabled="closeSaving" @click="setCloseAction('ask')">{{ t("settings.closeAsk") }}</button>
                  <button :class="{ on: closeAction === 'tray' }" :disabled="closeSaving" @click="setCloseAction('tray')">{{ t("settings.closeTray") }}</button>
                  <button :class="{ on: closeAction === 'exit' }" :disabled="closeSaving" @click="setCloseAction('exit')">{{ t("settings.closeExit") }}</button>
                </div>
              </div>
              <p class="hint">{{ t("settings.closeHint") }}</p>
            </div>
          </section>
        </div>

        <div class="col">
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
                <input :value="draft.agent.base_url" class="input" placeholder="https://api.deepseek.com" @input="onAgentInput('base_url', $event)" />
              </div>
              <div class="field">
                <label>{{ t("settings.apiKey") }}</label>
                <input :value="draft.agent.api_key" class="input" type="password" placeholder="sk-..." autocomplete="off" @input="onAgentInput('api_key', $event)" />
              </div>
              <div class="field">
                <div class="model-label">
                  <label>{{ t("settings.model") }}</label>
                  <button class="btn xs" type="button" :disabled="fetchingModels" @click="refreshModels">
                    {{ fetchingModels ? t("settings.refreshing") : t("settings.refreshModels") }}
                  </button>
                </div>
                <!-- 模型只保留下拉：刷新前显示当前值，刷新后列出服务商返回的真实模型；WebView2 下 datalist 不可靠，故用原生 select -->
                <select class="select model-select" :value="draft.agent.model" @change="pickModel($event)">
                  <option v-if="!modelOptions.length" :value="draft.agent.model">{{ draft.agent.model || t("settings.pickModel") }}</option>
                  <option v-for="m in modelOptions" :key="m" :value="m">{{ m }}</option>
                  <option v-if="modelOptions.length && draft.agent.model && !modelOptions.includes(draft.agent.model)" :value="draft.agent.model">{{ draft.agent.model }}</option>
                </select>
                <p class="field-hint">{{ t("settings.modelHint") }}</p>
              </div>
              <div class="form-grid">
                <div class="field">
                  <label>{{ t("settings.contextWindow") }}</label>
                  <div class="seg-picker">
                    <button
                      v-for="n in CONTEXT_OPTIONS"
                      :key="n"
                      type="button"
                      :class="{ on: currentContext === n }"
                      @click="pickContext(n)"
                    >
                      {{ n / 1000 }}K
                    </button>
                  </div>
                </div>
                <div class="field">
                  <label>{{ t("settings.maxSteps") }}</label>
                  <input :value="draft.agent.max_steps" class="input" type="number" min="1" max="32" @input="onAgentInput('max_steps', $event)" />
                </div>
              </div>
              <label class="secret-switch-row">
                <span class="secret-switch-text">
                  <span class="secret-switch-title">{{ t("settings.agentConfirmTitle") }}</span>
                  <span class="field-hint">{{ t("settings.agentConfirmHint") }}</span>
                </span>
                <input v-model="draft.agent.confirm_writes" class="secret-switch" type="checkbox" />
              </label>
              <div v-if="testResult" class="test-result" :class="testOk ? 'ok' : 'err'">{{ testResult }}</div>
            </div>
          </section>

          <section class="panel card">
            <div class="card-head">{{ t("settings.secretTitle") }}</div>
            <div class="card-body">
              <div class="kv-line">
                <span class="muted">{{ t("settings.secretBackend") }}</span>
                <span class="secret-backend">{{ secretStatus?.backend || "—" }}</span>
                <span class="spacer"></span>
                <span
                  v-if="secretError"
                  class="secret-state err"
                  :title="secretError"
                >{{ secretError }}</span>
                <span
                  v-else-if="secretStatus"
                  class="secret-state"
                  :class="secretStatus.key_ready ? 'ok' : 'warn'"
                >{{ secretStatus.key_ready ? t("settings.secretKeyReady") : t("settings.secretKeyMissing") }}</span>
                <span v-else class="secret-state warn">{{ t("settings.secretUnknown") }}</span>
              </div>
              <p v-if="store.settings.settings_warning" class="hint secret-warning">{{ store.settings.settings_warning }}</p>
              <p class="hint">{{ t("settings.secretHint") }}</p>
              <label class="secret-switch-row">
                <span class="secret-switch-text">
                  <span class="secret-switch-title">{{ t("settings.mcpExposeTitle") }}</span>
                  <span class="field-hint">{{ t("settings.mcpExposeHint") }}</span>
                </span>
                <input v-model="draft.mcp_expose_secrets" class="secret-switch" type="checkbox" />
              </label>
              <div class="row wrap">
                <button class="btn sm danger" :disabled="clearingSecrets" @click="clearWorkspaceSecrets">
                  {{ t("settings.clearWorkspaceSecrets") }}
                </button>
                <button class="btn sm" :disabled="resettingKeystore" @click="resetKeystore">
                  {{ t("settings.resetKeystore") }}
                </button>
              </div>
            </div>
          </section>

          <section class="panel card">
            <div class="card-head">{{ t("settings.cookieTitle") }}</div>
            <div class="card-body">
              <p class="hint">{{ t("settings.cookieHint") }}</p>
              <div class="kv-line">
                <span class="muted">{{ t("settings.cookieCount", { n: cookieCount }) }}</span>
                <span class="spacer"></span>
                <button class="btn sm danger" :disabled="clearingCookies || !cookieCount" @click="clearCookies">
                  {{ t("settings.cookieClear") }}
                </button>
              </div>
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
              <div class="kv-block">
                <div class="kv-block-head">
                  <span class="muted">{{ t("settings.dbFile") }}</span>
                  <button class="btn xs" @click="copy(store.appInfo?.db_path ?? '', t('settings.copyDbPath'))">{{ t("common.copy") }}</button>
                </div>
                <div class="mono selectable kv-path">{{ store.appInfo?.db_path ?? "—" }}</div>
              </div>
              <div class="kv-block">
                <div class="kv-block-head">
                  <span class="muted">{{ t("settings.dataDir") }}</span>
                  <button class="btn xs" @click="copy(store.appInfo?.data_dir ?? '', t('settings.copyDataDir'))">{{ t("common.copy") }}</button>
                </div>
                <div class="mono selectable kv-path">{{ store.appInfo?.data_dir ?? "—" }}</div>
              </div>
              <div class="kv-block">
                <div class="kv-block-head">
                  <span class="muted">{{ t("settings.logDir") }}</span>
                  <span class="row">
                    <button class="btn xs" @click="openFolder('logs')">{{ t("settings.openLogDir") }}</button>
                    <button class="btn xs" @click="copy(store.appInfo?.log_dir ?? '', t('settings.copyLogDir'))">{{ t("common.copy") }}</button>
                  </span>
                </div>
                <div class="mono selectable kv-path">{{ store.appInfo?.log_dir ?? "—" }}</div>
              </div>
              <p class="hint">{{ t("settings.aboutHint") }}</p>
            </div>
          </section>
        </div>
      </div>

      <section class="panel card">
        <div class="card-head">{{ t("settings.mcpTitle") }}</div>
        <div class="card-body">
          <p class="hint">{{ t("settings.mcpHint") }}</p>
          <div class="mcp-grid">
            <div class="field">
              <div class="mcp-label">
                <span>{{ t("settings.way1") }}</span>
                <button class="btn xs" @click="copy(mcpMain, t('settings.copyConfig'))">{{ t("settings.copyJson") }}</button>
              </div>
              <JsonView :text="mcpMain" class="code-box" />
            </div>
            <div class="field">
              <div class="mcp-label">
                <span>{{ t("settings.way2") }}</span>
                <button class="btn xs" @click="copy(mcpStandalone, t('settings.copyConfig'))">{{ t("settings.copyJson") }}</button>
              </div>
              <JsonView :text="mcpStandalone" class="code-box" />
            </div>
          </div>
          <p class="hint">{{ t("settings.mcpHint2") }}</p>
        </div>
      </section>
    </div>
  </div>
</template>

<style scoped>
.scroll {
  flex: 1;
  min-height: 0;
  overflow: auto;
  display: flex;
  flex-direction: column;
  gap: 14px;
  padding: 0 4px 16px 0;
}
.cols {
  display: grid;
  /* 自适应单列：所有设置卡片纵向堆叠，宽度跟随内容区伸缩 */
  grid-template-columns: minmax(0, 1fr);
  gap: 14px;
  align-items: start;
}
.col {
  display: flex;
  flex-direction: column;
  gap: 14px;
  min-width: 0;
}
.card {
  background: var(--panel);
  border-radius: 10px;
  /* 作为容器查询主体，卡片自身变窄时内部栅格随之降列 */
  container-type: inline-size;
}
.card-head {
  display: flex;
  align-items: center;
  gap: 8px;
  padding: 11px 16px;
  border-bottom: 1px solid var(--border);
  font-weight: 600;
  font-size: 14px;
}
.card-body {
  padding: 16px;
  display: flex;
  flex-direction: column;
  gap: 14px;
}
.form-grid.three {
  grid-template-columns: repeat(3, minmax(0, 1fr));
  gap: 12px;
}
@container (max-width: 359px) {
  .form-grid.three {
    grid-template-columns: repeat(2, minmax(0, 1fr));
  }
}
@container (max-width: 239px) {
  .form-grid.three {
    grid-template-columns: 1fr;
  }
}
/* 三列时标签统一占两行高度，避免单行 / 折行标签导致输入框高低错落 */
.form-grid.three .field > label {
  display: flex;
  align-items: flex-start;
  min-height: 34px;
  line-height: 1.3;
}
.check-list {
  display: flex;
  flex-direction: column;
  gap: 10px;
  padding: 11px 12px;
  border: 1px solid var(--border);
  border-radius: 8px;
  background: var(--panel-2);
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
  padding: 7px 14px;
  cursor: pointer;
  font-size: 13.5px;
}
.seg-picker button + button {
  border-left: 1px solid var(--border-strong);
}
.seg-picker button.on {
  background: var(--primary-soft);
  color: var(--primary);
  font-weight: 600;
}
.model-label {
  display: flex;
  align-items: center;
  gap: 8px;
}
/* 刷新模型后的原生下拉：占满与输入框同宽，保持对齐 */
.model-select {
  width: 100%;
}
.model-label > label {
  flex: 1;
  font-size: 13px;
  color: var(--text-2);
}
.field-hint {
  margin: 0;
  font-size: 12px;
  line-height: 1.6;
  color: var(--muted);
}
.hint code {
  font-family: var(--mono);
  font-size: 12.5px;
  background: var(--panel-2);
  border: 1px solid var(--border);
  border-radius: 4px;
  padding: 1px 5px;
}
.mcp-grid {
  display: grid;
  grid-template-columns: repeat(2, minmax(0, 1fr));
  gap: 14px;
  align-items: stretch;
}
@container (max-width: 660px) {
  .mcp-grid {
    grid-template-columns: 1fr;
  }
}
.mcp-grid .field {
  min-width: 0;
}
.mcp-grid .code-box {
  flex: 1;
}
.mcp-label {
  display: flex;
  align-items: center;
  gap: 8px;
  font-size: 13px;
  color: var(--text-2);
}
.mcp-label > span {
  flex: 1;
  min-width: 0;
}
.code-box {
  margin: 0;
  padding: 11px 13px;
  overflow: auto;
  white-space: pre-wrap;
  overflow-wrap: anywhere;
  max-height: 240px;
  background: var(--code-bg);
  border: 1px solid var(--border);
  border-radius: 8px;
  font-family: var(--mono);
  font-size: 12.5px;
  line-height: 1.6;
}
.test-result {
  font-size: 13.5px;
  padding: 9px 12px;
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
  gap: 10px;
  font-size: 13.5px;
}
.kv-line .muted {
  width: 110px;
  flex: none;
}
.kv-block {
  display: flex;
  flex-direction: column;
  gap: 6px;
}
.kv-block-head {
  display: flex;
  align-items: center;
  gap: 8px;
}
.kv-block-head .muted {
  flex: 1;
  font-size: 13px;
}
.kv-path {
  padding: 9px 11px;
  border: 1px solid var(--border);
  border-radius: 8px;
  background: var(--panel-2);
  font-size: 12.5px;
  line-height: 1.6;
}
.selectable {
  user-select: text;
  word-break: break-all;
}
.secret-warning {
  color: var(--danger);
}
.secret-backend {
  min-width: 0;
  overflow-wrap: anywhere;
  font-size: 13.5px;
}
.secret-state {
  flex: none;
  font-size: 12px;
  padding: 1px 8px;
  border-radius: 999px;
  border: 1px solid var(--border);
}
.secret-state.ok {
  color: var(--ok);
  background: var(--ok-soft);
}
.secret-state.warn {
  color: var(--muted);
  background: var(--panel-2);
}
.secret-state.err {
  max-width: 55%;
  color: var(--danger);
  background: var(--danger-soft);
  border-color: var(--danger-border);
  border-radius: var(--radius);
  overflow-wrap: anywhere;
  white-space: normal;
}
.secret-switch-row {
  display: flex;
  align-items: flex-start;
  gap: 12px;
  cursor: pointer;
}
.secret-switch-text {
  flex: 1;
  min-width: 0;
  display: flex;
  flex-direction: column;
  gap: 4px;
}
.secret-switch-title {
  font-size: 13.5px;
}
/* 开关控件：用原生 checkbox 绘制，颜色沿用主题变量 */
.secret-switch {
  appearance: none;
  flex: none;
  position: relative;
  width: 38px;
  height: 22px;
  margin: 1px 0 0;
  border-radius: 999px;
  border: 1px solid var(--border-strong);
  background: var(--panel-2);
  cursor: pointer;
  transition: background 0.15s, border-color 0.15s;
}
.secret-switch::after {
  content: "";
  position: absolute;
  top: 2px;
  left: 2px;
  width: 16px;
  height: 16px;
  border-radius: 50%;
  background: var(--text-2);
  transition: transform 0.15s, background 0.15s;
}
.secret-switch:checked {
  background: var(--primary);
  border-color: var(--primary);
}
.secret-switch:checked::after {
  transform: translateX(16px);
  background: #fff;
}
.secret-switch:focus-visible {
  outline: 2px solid var(--primary);
  outline-offset: 2px;
}
</style>
