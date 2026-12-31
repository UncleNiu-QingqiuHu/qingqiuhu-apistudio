<script setup lang="ts">
import { computed, onMounted, onUnmounted, ref, watch } from "vue";
import { api } from "../api";
import { t } from "../i18n";
import { cloneShared, errText, useAppStore } from "../stores/app";
import type { SharedParams } from "../types";
import SharedParamsEditor from "../components/SharedParamsEditor.vue";

const store = useAppStore();
const dialog = computed(() => store.sharedDialog);
const draft = ref<SharedParams>(cloneShared());
const saving = ref(false);

const title = computed(() => {
  const d = dialog.value;
  if (!d) return "";
  return d.kind === "project" ? t("shared.projectTitle", { name: d.name }) : t("shared.folderTitle", { name: d.name });
});
const hint = computed(() => (dialog.value?.kind === "project" ? t("shared.projectHint") : t("shared.folderHint")));

watch(
  dialog,
  (d) => {
    if (!d) return;
    draft.value = cloneShared(d.shared);
  },
  { immediate: true },
);

function close() {
  if (saving.value) return;
  store.closeSharedDialog();
}

async function save() {
  const d = dialog.value;
  if (!d || saving.value) return;
  saving.value = true;
  try {
    const payload = cloneShared(draft.value);
    if (d.kind === "project") {
      const updated = await api.setProjectShared(d.id, payload);
      store.applyProjectShared(updated);
    } else {
      const updated = await api.setFolderShared(d.id, payload);
      store.applyFolderShared(updated);
    }
    store.notify(t("shared.saved"), "ok");
    store.sharedDialog = null;
  } catch (e) {
    store.notify(errText(e), "err");
  } finally {
    saving.value = false;
  }
}

function onKeydown(e: KeyboardEvent) {
  if (e.key === "Escape" && dialog.value) {
    e.stopPropagation();
    close();
  }
}

onMounted(() => window.addEventListener("keydown", onKeydown));
onUnmounted(() => window.removeEventListener("keydown", onKeydown));
</script>

<template>
  <Teleport to="body">
    <div v-if="dialog" class="modal-mask" @click.self="close">
      <div class="modal shared-modal" role="dialog" aria-modal="true" :aria-label="title">
        <div class="modal-head">
          <span class="ellipsis">{{ title }}</span>
        </div>
        <div class="modal-body">
          <p class="hint">{{ hint }}</p>
          <SharedParamsEditor v-if="dialog" :shared="draft" />
        </div>
        <div class="modal-foot">
          <button class="btn" type="button" :disabled="saving" @click="close">{{ t("common.cancel") }}</button>
          <button class="btn primary" type="button" :disabled="saving" @click="save">
            {{ saving ? t("settings.saving") : t("shared.save") }}
          </button>
        </div>
      </div>
    </div>
  </Teleport>
</template>

<style scoped>
.shared-modal {
  width: 680px;
}
</style>
