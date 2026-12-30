<script setup lang="ts">
import { ref, watch } from "vue";
import { api } from "../api";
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
  store.notify(ok ? "导出内容已复制" : "复制失败", ok ? "ok" : "err");
}

function close() {
  emit("update:open", false);
}
</script>

<template>
  <div v-if="open" class="modal-mask" @click.self="close">
    <div class="modal wide">
      <div class="modal-head">导出项目「{{ projectName }}」</div>
      <div class="modal-body">
        <div class="row">
          <label class="muted">格式</label>
          <select v-model="format" class="select" style="width: 220px">
            <option value="apistudio">Apistudio JSON（可再导入本工具）</option>
            <option value="postman">Postman Collection v2.1</option>
          </select>
          <span class="spacer"></span>
          <button class="btn sm" :disabled="busy" @click="load">重新生成</button>
        </div>
        <div v-if="error" class="pill err">{{ error }}</div>
        <textarea v-else v-model="content" class="textarea" rows="14" readonly></textarea>
      </div>
      <div class="modal-foot">
        <button class="btn" :disabled="!content" @click="copy">复制全部</button>
        <button class="btn primary" @click="close">关闭</button>
      </div>
    </div>
  </div>
</template>
