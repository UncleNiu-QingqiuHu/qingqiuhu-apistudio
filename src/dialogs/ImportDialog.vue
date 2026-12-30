<script setup lang="ts">
import { ref, watch } from "vue";
import { api } from "../api";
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
    error.value = "请粘贴内容或选择文件";
    return;
  }
  busy.value = true;
  error.value = "";
  try {
    const summary = await api.importCollection(store.activeProjectId, format.value, content.value);
    const warnings = summary.warnings.length ? `；提示：${summary.warnings.join("；")}` : "";
    store.notify(`导入完成：接口 ${summary.api_count} 个、目录 ${summary.folder_count} 个、环境 ${summary.env_count} 个${warnings}`, "ok");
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
      <div class="modal-head">导入集合（导入会新建一个项目，不影响现有数据）</div>
      <div class="modal-body">
        <div class="row wrap">
          <label class="muted">格式</label>
          <select v-model="format" class="select" style="width: 180px">
            <option value="auto">自动识别</option>
            <option value="postman">Postman Collection v2.1</option>
            <option value="openapi">OpenAPI 3 / Swagger 2 (JSON)</option>
            <option value="apistudio">Apistudio 导出 JSON</option>
          </select>
          <label class="btn sm">
            选择 JSON 文件
            <input type="file" accept=".json,application/json" style="display: none" @change="onFile" />
          </label>
          <span class="muted small">也支持直接粘贴到下方</span>
        </div>
        <textarea v-model="content" class="textarea" rows="12" placeholder="粘贴 Postman Collection / OpenAPI / Apistudio 导出的 JSON 内容"></textarea>
        <div v-if="error" class="pill err">{{ error }}</div>
      </div>
      <div class="modal-foot">
        <button class="btn" @click="close">取消</button>
        <button class="btn primary" :disabled="busy" @click="submit">{{ busy ? "导入中…" : "开始导入" }}</button>
      </div>
    </div>
  </div>
</template>
