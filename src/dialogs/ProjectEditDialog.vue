<script setup lang="ts">
import { computed, nextTick, onMounted, onUnmounted, ref, watch } from "vue";
import { t } from "../i18n";
import { cloneShared, errText, useAppStore } from "../stores/app";
import type { SharedParams } from "../types";
import SharedParamsEditor from "../components/SharedParamsEditor.vue";

const store = useAppStore();
const dialog = computed(() => store.projectEdit);
const name = ref("");
const draft = ref<SharedParams>(cloneShared());
const saving = ref(false);
const nameInput = ref<HTMLInputElement | null>(null);

watch(
  dialog,
  (d) => {
    if (!d) return;
    name.value = d.name;
    draft.value = cloneShared(d.shared);
    void nextTick(() => nameInput.value?.select());
  },
  { immediate: true },
);

const canSave = computed(() => !!name.value.trim() && !saving.value);

function close() {
  if (saving.value) return;
  store.closeProjectEdit();
}

async function save() {
  const d = dialog.value;
  if (!d || !canSave.value) return;
  saving.value = true;
  try {
    await store.saveProjectEdit(d.id, name.value.trim(), cloneShared(draft.value));
    store.notify(t("projectEdit.saved"), "ok");
    store.closeProjectEdit();
  } catch (e) {
    store.notify(errText(e), "err");
  } finally {
    saving.value = false;
  }
}

// 删除沿用原有二次确认流程：先关掉编辑弹窗，避免与确认弹窗叠在一起
async function removeProject() {
  const d = dialog.value;
  if (!d || saving.value) return;
  store.closeProjectEdit();
  try {
    await store.deleteProject(d.id);
  } catch (e) {
    store.notify(errText(e), "err");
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
      <div class="modal project-edit-modal" role="dialog" aria-modal="true" :aria-label="t('projectEdit.title')">
        <div class="modal-head">
          <span class="ellipsis">{{ t("projectEdit.title") }}</span>
        </div>
        <div class="modal-body">
          <div class="field">
            <label for="projectEditName">{{ t("projectEdit.name") }}</label>
            <input
              id="projectEditName"
              ref="nameInput"
              v-model="name"
              class="input"
              type="text"
              :placeholder="t('projectEdit.namePh')"
              @keydown.enter.prevent="save"
            />
          </div>
          <div class="shared-section">
            <div class="section-title">{{ t("projectEdit.shared") }}</div>
            <p class="hint">{{ t("projectEdit.sharedHint") }}</p>
            <SharedParamsEditor v-if="dialog" :shared="draft" />
          </div>
        </div>
        <div class="modal-foot project-edit-foot">
          <button class="btn danger" type="button" :disabled="saving" @click="removeProject">
            {{ t("projectEdit.delete") }}
          </button>
          <span class="spacer"></span>
          <button class="btn" type="button" :disabled="saving" @click="close">{{ t("common.cancel") }}</button>
          <button class="btn primary" type="button" :disabled="!canSave" @click="save">
            {{ saving ? t("settings.saving") : t("projectEdit.save") }}
          </button>
        </div>
      </div>
    </div>
  </Teleport>
</template>

<style scoped>
.project-edit-modal {
  width: 680px;
}
.project-edit-modal .modal-body {
  display: flex;
  flex-direction: column;
  gap: 16px;
  overflow: auto;
}
.shared-section {
  display: flex;
  flex-direction: column;
  gap: 8px;
  min-height: 0;
}
.section-title {
  font-size: 13.5px;
  font-weight: 600;
}
.hint {
  margin: 0;
}
.project-edit-foot {
  align-items: center;
}
.project-edit-foot .spacer {
  flex: 1;
}
</style>
