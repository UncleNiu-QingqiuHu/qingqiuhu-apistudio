<script setup lang="ts">
import { onMounted, ref } from "vue";
import { api } from "../api";
import { t } from "../i18n";
import { errText, useAppStore } from "../stores/app";
import { copyText } from "../utils";

const store = useAppStore();
const text = ref("");
const error = ref("");

onMounted(async () => {
  try {
    text.value = await api.licenseText();
  } catch (e) {
    error.value = errText(e);
  }
});

async function copyAll() {
  if (!text.value) return;
  if (await copyText(text.value)) store.notify(t("license.copied"), "ok");
  else store.notify(t("common.copyFailed"), "err");
}
</script>

<template>
  <div class="view">
    <div class="view-head">
      <h3>{{ t("license.title") }}</h3>
    </div>

    <div v-if="error" class="about-alert error">{{ error }}</div>
    <div v-else class="about-scroll">
      <div class="about-stack">
        <section class="about-card">
          <div class="about-card-head">
            <span class="about-card-title">MIT License</span>
            <!-- 复制按钮放在卡片头部右侧：与下方许可文本框（license-pre）右缘对齐 -->
            <button class="btn sm" type="button" :disabled="!text" @click="copyAll">{{ t("license.copyAll") }}</button>
          </div>
          <p class="about-copy dim" style="margin-bottom: 12px">{{ t("license.desc") }}</p>
          <pre class="license-pre">{{ text || t("license.loading") }}</pre>
        </section>
      </div>
    </div>
  </div>
</template>
