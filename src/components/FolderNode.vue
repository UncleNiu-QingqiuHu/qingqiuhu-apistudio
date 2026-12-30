<script setup lang="ts">
import { computed, ref } from "vue";
import { errText, useAppStore } from "../stores/app";
import type { Folder } from "../types";

const props = defineProps<{ folder: Folder; depth: number }>();
const store = useAppStore();
const collapsed = ref(false);

const childFolders = computed(() => store.folders.filter((f) => f.parent_id === props.folder.id));
const folderApis = computed(() => store.apis.filter((a) => a.folder_id === props.folder.id));

async function addSubFolder() {
  const name = await store.askText("新建子目录", "请输入子目录名称", "新建目录");
  if (!name || !name.trim()) return;
  try {
    await store.createFolder(props.folder.id, name.trim());
    collapsed.value = false;
  } catch (e) {
    store.notify(errText(e), "err");
  }
}

async function rename() {
  const name = await store.askText("重命名目录", "请输入新的目录名称", props.folder.name);
  if (!name || !name.trim()) return;
  try {
    await store.renameFolder(props.folder, name.trim());
  } catch (e) {
    store.notify(errText(e), "err");
  }
}

async function remove() {
  try {
    await store.deleteFolder(props.folder.id);
  } catch (e) {
    store.notify(errText(e), "err");
  }
}

function newApi() {
  store.createTab({ folderId: props.folder.id });
}
</script>

<template>
  <div class="folder-node">
    <div class="tree-row" :style="{ paddingLeft: `${props.depth * 12}px` }" @click="collapsed = !collapsed">
      <span class="caret">{{ collapsed ? "▸" : "▾" }}</span>
      <span class="tree-name ellipsis" :title="folder.name">{{ folder.name }}</span>
      <span class="tree-actions" @click.stop>
        <button class="mini" title="在此目录新建接口" @click="newApi">+接口</button>
        <button class="mini" title="新建子目录" @click="addSubFolder">+目录</button>
        <button class="mini" title="重命名" @click="rename">改</button>
        <button class="mini danger" title="删除目录（含其中接口）" @click="remove">删</button>
      </span>
    </div>
    <div v-show="!collapsed">
      <FolderNode v-for="f in childFolders" :key="f.id" :folder="f" :depth="props.depth + 1" />
      <div v-for="api in folderApis" :key="api.id" class="tree-row api-row" @click="store.openApi(api)">
        <span class="method" :class="`m-${api.method}`">{{ api.method }}</span>
        <span class="tree-name ellipsis" :title="api.url">{{ api.name }}</span>
        <span class="tree-actions" @click.stop>
          <button class="mini danger" title="删除接口" @click="store.deleteApi(api)">删</button>
        </span>
      </div>
      <div v-if="!childFolders.length && !folderApis.length" class="tree-empty" :style="{ paddingLeft: `${props.depth * 12 + 18}px` }">
        空目录
      </div>
    </div>
  </div>
</template>

<style scoped>
.tree-row {
  display: flex;
  align-items: center;
  gap: 5px;
  height: 27px;
  padding: 0 6px 0 4px;
  border-radius: 4px;
  cursor: pointer;
  user-select: none;
}
.tree-row:hover {
  background: #edf1f7;
}
.caret {
  width: 12px;
  color: var(--muted);
  font-size: 10px;
  flex: none;
}
.tree-name {
  flex: 1;
  font-size: 12.5px;
}
.tree-actions {
  display: none;
  gap: 2px;
  flex: none;
}
.tree-row:hover .tree-actions {
  display: flex;
}
.mini {
  border: none;
  background: #fff;
  border-radius: 3px;
  font-size: 10.5px;
  padding: 1px 4px;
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
.api-row {
  padding-left: 20px;
}
.api-row .method {
  width: 42px;
  flex: none;
  font-size: 10.5px;
}
.tree-empty {
  color: var(--muted);
  font-size: 11.5px;
  padding: 3px 0;
}
</style>
