<script setup lang="ts">
import { onMounted, ref, watch } from "vue";
import { api } from "../api";
import KvEditor from "../components/KvEditor.vue";
import { t } from "../i18n";
import { deepClone } from "../utils";
import { errText, useAppStore } from "../stores/app";
import type { Environment, KV } from "../types";

const store = useAppStore();
const current = ref<Environment | null>(null);
const globalDraft = ref<KV[]>([]);
const globalDirty = ref(false);
const savingGlobal = ref(false);
const fileInput = ref<HTMLInputElement | null>(null);

function syncGlobal() {
  globalDraft.value = deepClone(store.globalVars);
  globalDirty.value = false;
}

onMounted(async () => {
  try {
    await store.refreshEnvironments();
  } catch (e) {
    store.notify(errText(e), "err");
  }
  syncGlobal();
});

watch(
  () => store.globalVars,
  () => {
    if (!globalDirty.value) syncGlobal();
  },
);

function newEnv() {
  current.value = { id: 0, name: t("env.newName"), vars: [], created_at: "", updated_at: "" };
}

function selectEnv(e: Environment) {
  current.value = deepClone(e);
}

async function saveEnvEnv(): Promise<Environment | null> {
  const cur = current.value;
  if (!cur) return null;
  if (!cur.name.trim()) {
    store.notify(t("env.nameRequired"), "err");
    return null;
  }
  try {
    const saved = await api.saveEnvironment({ ...cur, name: cur.name.trim() });
    current.value = deepClone(saved);
    await store.refreshEnvironments();
    store.notify(t("env.saved"), "ok");
    return saved;
  } catch (e) {
    store.notify(errText(e), "err");
    return null;
  }
}

async function removeEnv(e: Environment) {
  if (store.environments.length <= 1) {
    store.notify(t("env.keepOne"), "err");
    return;
  }
  const ok = await store.askConfirm(t("env.deleteConfirm", { name: e.name }), t("env.deleteTitle"));
  if (!ok) return;
  try {
    await api.deleteEnvironment(e.id);
    if (current.value?.id === e.id) current.value = null;
    await store.refreshEnvironments();
    if (store.activeEnvId === e.id) {
      const first = store.environments[0];
      if (first) await store.selectEnv(first.id);
    }
    store.notify(t("env.deleted"), "ok");
  } catch (err) {
    store.notify(errText(err), "err");
  }
}

async function activate(e: Environment) {
  await store.selectEnv(e.id);
  store.notify(t("env.switched", { name: e.name }), "ok");
}

async function saveGlobal() {
  savingGlobal.value = true;
  try {
    await store.saveSettings({ ...store.settings, global_vars: deepClone(globalDraft.value) });
    globalDirty.value = false;
    store.notify(t("env.globalsSaved"), "ok");
  } catch (e) {
    store.notify(errText(e), "err");
  } finally {
    savingGlobal.value = false;
  }
}

function importVars(e: Event) {
  const input = e.target as HTMLInputElement;
  const file = input.files?.[0];
  if (!file) return;
  void file.text().then((text) => {
    try {
      const parsed = JSON.parse(text) as Record<string, unknown> | KV[];
      if (Array.isArray(parsed)) {
        current.value!.vars = parsed.map((kv) => ({
          key: String(kv.key ?? ""),
          value: String(kv.value ?? ""),
          enabled: kv.enabled !== false,
          description: kv.description ?? "",
        }));
      } else {
        current.value!.vars = Object.entries(parsed).map(([key, value]) => ({
          key,
          value: typeof value === "string" ? value : JSON.stringify(value),
          enabled: true,
          description: "",
        }));
      }
      store.notify(t("env.parsed", { n: current.value!.vars.length }), "ok");
    } catch {
      store.notify(t("env.badJson"), "err");
    }
    input.value = "";
  });
}

function exportVars() {
  const cur = current.value;
  if (!cur) return;
  const obj: Record<string, string> = {};
  for (const kv of cur.vars) if (kv.enabled && kv.key.trim()) obj[kv.key.trim()] = kv.value;
  const text = JSON.stringify(obj, null, 2) + "\n";
  const blob = new Blob([text], { type: "application/json" });
  const a = document.createElement("a");
  a.href = URL.createObjectURL(blob);
  a.download = `${cur.name || "environment"}.json`;
  a.click();
  URL.revokeObjectURL(a.href);
}
</script>

<template>
  <div class="view">
    <div class="view-head">
      <h3>{{ t("env.title") }}</h3>
      <span class="muted small">{{ t("env.subtitle") }}</span>
      <span class="spacer"></span>
      <button class="btn sm primary" @click="newEnv">{{ t("env.new") }}</button>
    </div>

    <div class="grid">
      <section class="pane left">
        <div class="pane-head">{{ t("env.list") }}</div>
        <div class="pane-body">
          <div v-for="e in store.environments" :key="e.id" class="env-item" :class="{ active: current?.id === e.id, current: store.activeEnvId === e.id }" @click="selectEnv(e)">
            <div class="row">
              <span class="ellipsis" style="font-weight: 600">{{ e.name }}</span>
              <span v-if="store.activeEnvId === e.id" class="pill ok">{{ t("env.current") }}</span>
            </div>
            <div class="muted small">{{ t("env.varCount", { n: e.vars.filter((v) => v.enabled && v.key.trim()).length }) }}</div>
            <div class="row" style="margin-top: 4px" @click.stop>
              <button class="btn xs" :disabled="store.activeEnvId === e.id" @click="activate(e)">{{ t("env.setCurrent") }}</button>
              <button class="btn xs danger" @click="removeEnv(e)">{{ t("common.delete") }}</button>
            </div>
          </div>
          <div v-if="!store.environments.length" class="empty">{{ t("env.empty") }}</div>
        </div>
      </section>

      <section class="pane">
        <div class="pane-head">
          {{ t("env.editor") }}
          <span class="spacer"></span>
          <input ref="fileInput" type="file" accept=".json,application/json" style="display: none" @change="importVars" />
          <button class="btn sm" :disabled="!current" @click="fileInput?.click()">{{ t("env.importVars") }}</button>
          <button class="btn sm" :disabled="!current" @click="exportVars">{{ t("env.exportVars") }}</button>
          <button class="btn sm primary" :disabled="!current" @click="saveEnvEnv">{{ t("env.saveEnv") }}</button>
        </div>
        <div class="pane-body pad">
          <div v-if="!current" class="empty">{{ t("env.pick") }}</div>
          <template v-else>
            <div class="field">
              <label>{{ t("env.name") }}</label>
              <input v-model="current.name" class="input" style="width: 320px" :placeholder="t('env.namePh')" />
            </div>
            <div class="field">
              <label>{{ t("env.varsLabel") }}</label>
              <KvEditor v-model:rows="current.vars" :key-placeholder="t('kv.varName')" :value-placeholder="t('kv.varValue')" show-description />
            </div>
          </template>
        </div>
      </section>

      <section class="pane">
        <div class="pane-head">
          {{ t("env.globals") }}
          <span class="spacer"></span>
          <button class="btn sm primary" :disabled="!globalDirty || savingGlobal" @click="saveGlobal">{{ savingGlobal ? t("env.saving") : t("env.saveGlobals") }}</button>
        </div>
        <div class="pane-body pad" @input="globalDirty = true" @change="globalDirty = true">
          <p class="hint">{{ t("env.globalsHint") }}</p>
          <KvEditor v-model:rows="globalDraft" :key-placeholder="t('kv.varName')" :value-placeholder="t('kv.varValue')" show-description />
        </div>
      </section>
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
.grid {
  flex: 1;
  min-height: 0;
  display: grid;
  grid-template-columns: 260px 1fr 1fr;
  gap: 10px;
}
.pane {
  background: var(--panel);
  border: 1px solid var(--border);
  border-radius: var(--radius);
  display: flex;
  flex-direction: column;
  min-height: 0;
}
.pane-head {
  display: flex;
  align-items: center;
  gap: 6px;
  padding: 8px 10px;
  border-bottom: 1px solid var(--border);
  font-weight: 600;
  font-size: 12.5px;
  flex: none;
}
.pane-body {
  flex: 1;
  min-height: 0;
  overflow: auto;
  padding: 6px;
}
.pane-body.pad {
  padding: 10px;
  display: flex;
  flex-direction: column;
  gap: 10px;
}
.env-item {
  padding: 7px 8px;
  border-radius: 5px;
  cursor: pointer;
  border: 1px solid transparent;
}
.env-item:hover {
  background: var(--item-hover);
}
.env-item.active {
  background: var(--primary-soft);
  border-color: var(--primary-border);
}
.env-item.current .ellipsis {
  color: var(--primary);
}
.hint {
  margin: 0;
  font-size: 12px;
  color: var(--muted);
  line-height: 1.6;
}
</style>
