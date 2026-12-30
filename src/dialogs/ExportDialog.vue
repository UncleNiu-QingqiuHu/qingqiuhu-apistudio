<script setup lang="ts">
import { ref, watch } from "vue";
import { api } from "../api";
import { t } from "../i18n";
import { errText, useAppStore } from "../stores/app";
import { copyText } from "../utils";

const props = defineProps<{ open: boolean; projectId: number; projectName: string }>();
const emit = defineEmits<{ "update:open": [value: boolean] }>();
const store = useAppStore();

const format = ref("apistudio");
const content = ref("");
const error = ref("");
const busy = ref(false);

async function load() {
  if (!props.projectId) {
    content.value = "";
    return;
  }
  busy.value = true;
  error.value = "";
  try {
    content.value = await api.exportProject(props.projectId, format.value);
  } catch (e) {
    error.value = errText(e);
    content.value = "";
  } finally {
    busy.value = false;
  }
}

watch(
  () => props.open,
  (open) => {
    if (open) void load();
  },
);
watch(format, () => {
  if (props.open) void load();
});

async function copy() {
  const ok = await copyText(content.value);
  store.notify(ok ? t("export.copied") : t("common.copyFailed"), ok ? "ok" : "err");
}

function close() {
  emit("update:open", false);
}
</script>

<template>
  <div v-if="open" class="modal-mask" @click.self="close">
    <div class="modal wide">
      <div class="modal-head">{{ t("export.title", { name: projectName }) }}</div>
      <div class="modal-body">
        <div class="row">
          <label class="muted">{{ t("export.format") }}</label>
          <select v-model="format" class="select" style="width: 220px">
            <option value="apistudio">{{ t("export.apistudio") }}</option>
            <option value="postman">Postman Collection v2.1</option>
          </select>
          <span class="spacer"></span>
          <button class="btn sm" :disabled="busy" @click="load">{{ t("export.regenerate") }}</button>
        </div>
        <div v-if="error" class="pill err">{{ error }}</div>
        <textarea v-else v-model="content" class="textarea" rows="14" readonly></textarea>
      </div>
      <div class="modal-foot">
        <button class="btn" :disabled="!content" @click="copy">{{ t("export.copyAll") }}</button>
        <button class="btn primary" @click="close">{{ t("common.close") }}</button>
      </div>
    </div>
  </div>
</template>
