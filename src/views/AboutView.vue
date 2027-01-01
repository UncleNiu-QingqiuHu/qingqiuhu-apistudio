<script setup lang="ts">
import { onMounted, ref } from "vue";
import { isTauri } from "@tauri-apps/api/core";
import { openUrl } from "@tauri-apps/plugin-opener";
import { api } from "../api";
import { t } from "../i18n";
import { errText, useAppStore } from "../stores/app";
import { copyText } from "../utils";
import type { AboutInfo } from "../types";
import UpdaterCard from "../components/UpdaterCard.vue";

const store = useAppStore();
const info = ref<AboutInfo | null>(null);
const error = ref("");

onMounted(async () => {
  try {
    info.value = await api.aboutInfo();
  } catch (e) {
    error.value = errText(e);
  }
});

async function open(url: string) {
  if (!isTauri()) {
    if (await copyText(url)) store.notify(t("about.copiedUrl"), "ok");
    return;
  }
  try {
    await openUrl(url);
  } catch {
    if (await copyText(url)) store.notify(t("about.copiedUrl"), "ok");
  }
}

async function openDataDir() {
  if (!info.value) return;
  if (!isTauri()) {
    if (await copyText(info.value.data_root)) store.notify(t("about.copiedUrl"), "ok");
    return;
  }
  try {
    // 由 Rust 侧按白名单解析数据目录并调用系统文件管理器，避免前端 open_path 受 ACL 路径作用域限制
    await api.openAppFolder("data");
  } catch (e) {
    store.notify(t("about.openFailed", { err: errText(e) }), "err");
  }
}
</script>

<template>
  <div class="view">
    <div class="view-head">
      <h3>{{ t("about.title") }}</h3>
      <span v-if="info" class="pill info">v{{ info.version }}</span>
    </div>

    <div v-if="error" class="about-alert error">{{ error }}</div>
    <div v-else-if="!info" class="empty">{{ t("about.loading") }}</div>
    <div v-else class="about-scroll">
      <div class="about-stack">
        <section class="about-card about-hero">
          <img class="about-logo" src="/logo.svg" alt="" aria-hidden="true" />
          <div class="about-hero-text">
            <div class="about-name">{{ info.name }}</div>
            <div class="about-sub">{{ info.name_en }} · v{{ info.version }}</div>
          </div>
          <div class="about-meta">
            <span class="pill">{{ info.platform_display }}</span>
            <span class="pill info">{{ info.license }}</span>
          </div>
        </section>

        <UpdaterCard />

        <section class="about-card">
          <div class="about-card-head">
            <span class="about-card-title">{{ t("about.sectionAuthor") }}</span>
          </div>
          <div class="about-kv">
            <div class="about-row about-row-pair">
              <div class="about-pair">
                <span class="about-k">{{ t("about.author") }}</span>
                <span class="about-v">{{ info.author }}</span>
              </div>
              <div class="about-pair">
                <span class="about-k">{{ t("about.email") }}</span>
                <button class="about-link" type="button" :title="t('about.clickOpen')" @click="open(`mailto:${info.email}`)">{{ info.email }}</button>
              </div>
            </div>
            <div class="about-row about-row-pair">
              <div class="about-pair">
                <span class="about-k">{{ t("about.qq") }}</span>
                <span class="about-v">{{ info.qq }}</span>
              </div>
              <div class="about-pair">
                <span class="about-k">{{ t("about.qqGroup") }}</span>
                <span class="about-v">{{ info.qq_group }}</span>
              </div>
            </div>
            <div class="about-row">
              <span class="about-k">{{ t("about.website") }}</span>
              <button class="about-link" type="button" :title="t('about.clickOpen')" @click="open(info.website)">{{ info.website }}</button>
            </div>
            <div class="about-row">
              <span class="about-k">{{ t("about.community") }}</span>
              <button class="about-link" type="button" :title="t('about.clickOpen')" @click="open(info.community)">{{ info.community }}</button>
            </div>
            <div class="about-row">
              <span class="about-k">{{ t("about.repository") }}</span>
              <button class="about-link" type="button" :title="t('about.clickOpen')" @click="open(info.repository)">{{ info.repository }}</button>
            </div>
            <div class="about-row">
              <span class="about-k">{{ t("about.wiki") }}</span>
              <button class="about-link" type="button" :title="t('about.clickOpen')" @click="open(info.wiki)">{{ info.wiki }}</button>
            </div>
          </div>
        </section>

        <section class="about-card">
          <div class="about-card-head">
            <span class="about-card-title">{{ t("about.sectionData") }}</span>
            <button class="btn sm" type="button" @click="openDataDir">{{ t("about.openDataDir") }}</button>
          </div>
          <div v-if="info.data_migrated.length" class="about-alert info" style="margin-top: 0; margin-bottom: 12px">
            {{ t("about.migrated", { files: info.data_migrated.join("、"), from: info.data_migrated_from }) }}
          </div>
          <div class="about-kv">
            <div class="about-row">
              <span class="about-k">{{ t("about.dataMode") }}</span>
              <span class="about-v">{{ info.data_mode }}</span>
            </div>
            <div class="about-row">
              <span class="about-k">{{ t("about.dataLocation") }}</span>
              <span class="about-v">{{ info.data_root }}</span>
            </div>
            <div class="about-row">
              <span class="about-k">{{ t("about.dbFile") }}</span>
              <span class="about-v">{{ info.db_path }}</span>
            </div>
          </div>
          <p class="about-copy dim" style="margin-top: 10px">{{ t("about.dataCopy") }}</p>
        </section>

        <section class="about-card">
          <div class="about-card-head">
            <span class="about-card-title">{{ t("about.sectionCopyright") }}</span>
          </div>
          <p class="about-copy">{{ info.copyright }}</p>
          <p class="about-copy dim">{{ t("about.licenseCopy", { license: info.license }) }}</p>
        </section>
      </div>
    </div>
  </div>
</template>
