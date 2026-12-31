<script setup lang="ts">
import { computed, ref } from "vue";
import { t } from "../i18n";
import { errText, useAppStore } from "../stores/app";
import type { ApiDoc, Folder } from "../types";

// 目录节点：folders / apis 由上层按当前项目传入（置顶示例接口也从同一套清单里渲染）
const props = defineProps<{
  folder: Folder;
  depth: number;
  projectId: number;
  folders: Folder[];
  apis: ApiDoc[];
}>();
const store = useAppStore();
const collapsed = ref(false);

const childFolders = computed(() => props.folders.filter((f) => f.parent_id === props.folder.id));
const folderApis = computed(() => props.apis.filter((a) => a.folder_id === props.folder.id));

async function addSubFolder() {
  const name = await store.askText(t("folder.newTitle"), t("folder.newPrompt"), t("folder.newDefault"));
  if (!name || !name.trim()) return;
  try {
    await store.createFolder(props.projectId, props.folder.id, name.trim());
    collapsed.value = false;
  } catch (e) {
    store.notify(errText(e), "err");
  }
}

async function rename() {
  const name = await store.askText(t("folder.renameTitle"), t("folder.renamePrompt"), props.folder.name);
  if (!name || !name.trim()) return;
  try {
    await store.renameFolder(props.folder, name.trim());
  } catch (e) {
    store.notify(errText(e), "err");
  }
}

async function remove() {
  try {
    await store.deleteFolder(props.folder);
  } catch (e) {
    store.notify(errText(e), "err");
  }
}

async function newApi() {
  // 在非当前项目的目录里新建接口时先切到该项目，保证顶部项目、环境与保存位置一致
  if (props.projectId !== store.activeProjectId) {
    try {
      await store.selectProject(props.projectId);
    } catch (e) {
      store.notify(errText(e), "err");
      return;
    }
  }
  store.createTab({ folderId: props.folder.id });
}

function openApi(apiDoc: ApiDoc) {
  void store.openApi(apiDoc);
}

function removeApi(apiDoc: ApiDoc) {
  void store.deleteApi(apiDoc);
}

const apiPad = computed(() => `${props.depth * 14 + 16}px`);
</script>

<template>
  <div class="folder-node">
    <div class="tree-row" :style="{ paddingLeft: `${props.depth * 14}px` }" @click="collapsed = !collapsed">
      <span class="caret">{{ collapsed ? "▸" : "▾" }}</span>
      <span class="tree-name ellipsis" :title="folder.name">{{ folder.name }}</span>
      <span class="tree-actions" @click.stop>
        <button class="mini" :title="t('node.addApiTitle')" @click="newApi">{{ t("node.btnApi") }}</button>
        <button class="mini" :title="t('node.addFolderTitle')" @click="addSubFolder">{{ t("node.btnFolder") }}</button>
        <button class="mini" :title="t('node.renameTitle')" @click="rename">{{ t("node.btnRename") }}</button>
        <button class="mini danger" :title="t('node.deleteTitle')" @click="remove">{{ t("node.btnDelete") }}</button>
      </span>
    </div>
    <div v-show="!collapsed">
      <FolderNode
        v-for="f in childFolders"
        :key="f.id"
        :folder="f"
        :depth="props.depth + 1"
        :project-id="props.projectId"
        :folders="props.folders"
        :apis="props.apis"
      />
      <div
        v-for="api in folderApis"
        :key="api.id"
        class="tree-row api-row"
        :class="{ active: store.activeTab?.api_id === api.id }"
        :style="{ paddingLeft: apiPad }"
        @click="openApi(api)"
      >
        <span class="method" :class="`m-${api.method}`">{{ api.method }}</span>
        <span class="tree-name ellipsis" :title="api.url">{{ api.name }}</span>
        <span class="tree-actions" @click.stop>
          <button class="mini danger" :title="t('node.deleteApiTitle')" @click="removeApi(api)">{{ t("node.btnDelete") }}</button>
        </span>
      </div>
      <div v-if="!childFolders.length && !folderApis.length" class="tree-empty" :style="{ paddingLeft: `${props.depth * 14 + 20}px` }">
        {{ t("node.empty") }}
      </div>
    </div>
  </div>
</template>

<style scoped>
.tree-row {
  display: flex;
  align-items: center;
  gap: 7px;
  height: 34px;
  padding: 0 6px 0 6px;
  border-radius: 6px;
  cursor: pointer;
  user-select: none;
  min-width: 0;
}
.tree-row:hover {
  background: var(--row-hover);
}
.caret {
  width: 14px;
  color: var(--muted);
  font-size: 12px;
  flex: none;
}
.tree-name {
  flex: 1;
  font-size: 14px;
}
.tree-actions {
  display: none;
  gap: 4px;
  flex: none;
}
.tree-row:hover .tree-actions {
  display: flex;
}
.mini {
  border: none;
  background: var(--btn-bg);
  border-radius: 4px;
  font-size: 11.5px;
  padding: 2px 6px;
  cursor: pointer;
  color: var(--text-2);
  box-shadow: 0 0 0 1px var(--border);
}
.mini:hover {
  color: var(--primary);
}
.mini.danger:hover {
  color: var(--danger);
}
.api-row.active,
.api-row.active:hover {
  background: var(--primary-soft);
}
.api-row.active .tree-name {
  color: var(--primary);
  font-weight: 600;
}
.api-row .method {
  width: 46px;
  flex: none;
  font-size: 12px;
}
.tree-empty {
  color: var(--muted);
  font-size: 12.5px;
  padding: 4px 0;
}
</style>
