<script setup lang="ts">
import { ref, watch } from "vue";
import { api } from "../api";
import { t } from "../i18n";
import { errText, useAppStore } from "../stores/app";

const props = defineProps<{ open: boolean }>();
const emit = defineEmits<{ "update:open": [value: boolean]; imported: [projectId: number] }>();
const store = useAppStore();

const format = ref("auto");
const content = ref("");
const busy = ref(false);
const error = ref("");

watch(
  () => props.open,
  (open) => {
    if (open) {
      format.value = "auto";
      content.value = "";
      error.value = "";
    }
  },
);

async function onFile(e: Event) {
  const input = e.target as HTMLInputElement;
  const file = input.files?.[0];
  if (!file) return;
  content.value = await file.text();
  if (file.name.endsWith(".json")) format.value = "auto";
  input.value = "";
}

async function submit() {
  if (!content.value.trim()) {
    error.value = t("import.needContent");
    return;
  }
  busy.value = true;
  error.value = "";
  try {
    const summary = await api.importCollection(store.activeProjectId, format.value, content.value);
    const warnings = summary.warnings.length ? t("import.warnSuffix", { warnings: summary.warnings.join("; ") }) : "";
    store.notify(t("import.done", { apis: summary.api_count, folders: summary.folder_count, envs: summary.env_count }) + warnings, "ok");
    emit("imported", summary.project_id);
    emit("update:open", false);
  } catch (e) {
    error.value = errText(e);
  } finally {
    busy.value = false;
  }
}

function close() {
  emit("update:open", false);
}
</script>

<template>
  <div v-if="open" class="modal-mask" @click.self="close">
    <div class="modal wide">
      <div class="modal-head">{{ t("import.title") }}</div>
      <div class="modal-body">
        <div class="row wrap">
          <label class="muted">{{ t("import.format") }}</label>
          <select v-model="format" class="select" style="width: 180px">
            <option value="auto">{{ t("import.auto") }}</option>
            <option value="postman">Postman Collection v2.1</option>
            <option value="openapi">OpenAPI 3 / Swagger 2 (JSON)</option>
            <option value="apistudio">{{ t("import.apistudio") }}</option>
          </select>
          <label class="btn sm">
            {{ t("import.pickFile") }}
            <input type="file" accept=".json,application/json" style="display: none" @change="onFile" />
          </label>
          <span class="muted small">{{ t("import.pasteNote") }}</span>
        </div>
        <textarea v-model="content" class="textarea" rows="12" :placeholder="t('import.contentPh')"></textarea>
        <div v-if="error" class="pill err">{{ error }}</div>
      </div>
      <div class="modal-foot">
        <button class="btn" @click="close">{{ t("common.cancel") }}</button>
        <button class="btn primary" :disabled="busy" @click="submit">{{ busy ? t("import.busy") : t("import.submit") }}</button>
      </div>
    </div>
  </div>
</template>
