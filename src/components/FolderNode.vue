<script setup lang="ts">
import { computed, ref } from "vue";
import { t } from "../i18n";
import { useAppStore } from "../stores/app";
import type { ApiDoc, Folder } from "../types";

// 目录节点：folders / apis 由上层按当前项目传入（置顶示例接口也从同一套清单里渲染）
const props = defineProps<{
  folder: Folder;
  depth: number;
  projectId: number;
  folders: Folder[];
  apis: ApiDoc[];
  /** 搜索过滤时强制展开目录，保证命中项可见 */
  forceExpand?: boolean;
  /** 全局搜索结果定位目录时的展开链（根到目标），链上的目录强制展开并高亮末项 */
  revealIds?: number[];
}>();
const store = useAppStore();
const collapsed = ref(false);

const childFolders = computed(() => props.folders.filter((f) => f.parent_id === props.folder.id));
/** 定位链包含当前目录时保持展开；末项即搜索命中的目录，加高亮描边 */
const revealOpen = computed(() => !!props.revealIds?.includes(props.folder.id));
const revealHit = computed(() => {
  const ids = props.revealIds;
  return !!ids?.length && ids[ids.length - 1] === props.folder.id;
});
const folderApis = computed(() => props.apis.filter((a) => a.folder_id === props.folder.id));

function openFolderMenu(e: MouseEvent) {
  store.openFolderMenu(props.folder, e.clientX, e.clientY);
}

/** 行尾「…」按钮打开菜单：以按钮左下角为锚点，保证菜单紧贴触发按钮。 */
function openFolderMenuAt(e: MouseEvent) {
  const r = (e.currentTarget as HTMLElement).getBoundingClientRect();
  store.openFolderMenu(props.folder, Math.round(r.left), Math.round(r.bottom + 4));
}

function openApi(apiDoc: ApiDoc) {
  void store.openApi(apiDoc);
}

function openApiMenu(apiDoc: ApiDoc, e: MouseEvent) {
  store.openApiMenu(apiDoc, e.clientX, e.clientY);
}

function openApiMenuAt(apiDoc: ApiDoc, e: MouseEvent) {
  const r = (e.currentTarget as HTMLElement).getBoundingClientRect();
  store.openApiMenu(apiDoc, Math.round(r.left), Math.round(r.bottom + 4));
}

const apiPad = computed(() => `${props.depth * 14 + 16}px`);

/** 把目录颜色（#rgb / #rrggbb）转成低透明度背景，浅色与深色主题下都能看清文字。 */
const folderTint = computed(() => {
  const raw = (props.folder.color || "").trim();
  const m = /^#([0-9a-f]{3}|[0-9a-f]{6})$/i.exec(raw);
  if (!m) return "";
  const hex = m[1].length === 3 ? m[1].split("").map((c) => c + c).join("") : m[1];
  const r = parseInt(hex.slice(0, 2), 16);
  const g = parseInt(hex.slice(2, 4), 16);
  const b = parseInt(hex.slice(4, 6), 16);
  return `rgba(${r}, ${g}, ${b}, 0.18)`;
});
</script>

<template>
  <div class="folder-node">
    <div
      class="tree-row folder-row"
      :class="{ 'reveal-hit': revealHit, 'has-color': !!folderTint }"
      :style="{ paddingLeft: `${props.depth * 14}px`, '--folder-bg': folderTint, '--folder-tint': folder.color || 'inherit' }"
      @click="collapsed = !collapsed"
      @contextmenu.prevent.stop="openFolderMenu"
    >
      <span class="caret">{{ collapsed ? "▸" : "▾" }}</span>
      <span class="tree-name ellipsis" :title="folder.name">{{ folder.name }}</span>
      <span class="tree-actions" @click.stop>
        <button
          type="button"
          class="row-more"
          :title="t('node.moreActions')"
          :aria-label="t('node.moreActions')"
          @click="openFolderMenuAt"
        >
          <svg viewBox="0 0 24 24" width="15" height="15" fill="currentColor" aria-hidden="true">
            <circle cx="5" cy="12" r="1.6" />
            <circle cx="12" cy="12" r="1.6" />
            <circle cx="19" cy="12" r="1.6" />
          </svg>
        </button>
      </span>
    </div>
    <div v-show="!collapsed || forceExpand || revealOpen">
      <FolderNode
        v-for="f in childFolders"
        :key="f.id"
        :folder="f"
        :depth="props.depth + 1"
        :project-id="props.projectId"
        :folders="props.folders"
        :apis="props.apis"
        :reveal-ids="props.revealIds"
      />
      <div
        v-for="api in folderApis"
        :key="api.id"
        class="tree-row api-row"
        :class="{ active: store.activeTab?.api_id === api.id }"
        :style="{ paddingLeft: apiPad }"
        @click="openApi(api)"
        @contextmenu.prevent.stop="openApiMenu(api, $event)"
      >
        <span class="method" :class="`m-${api.method}`">{{ api.method }}</span>
        <span class="tree-name ellipsis" :title="api.url">{{ api.name }}</span>
        <span class="tree-actions" @click.stop>
          <button
            type="button"
            class="row-more"
            :title="t('node.moreActions')"
            :aria-label="t('node.moreActions')"
            @click="openApiMenuAt(api, $event)"
          >
            <svg viewBox="0 0 24 24" width="15" height="15" fill="currentColor" aria-hidden="true">
              <circle cx="5" cy="12" r="1.6" />
              <circle cx="12" cy="12" r="1.6" />
              <circle cx="19" cy="12" r="1.6" />
            </svg>
          </button>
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
.folder-row.reveal-hit {
  background: var(--primary-soft);
  box-shadow: inset 2px 0 0 var(--primary);
}
.folder-row.has-color {
  background: var(--folder-bg);
}
.folder-row.has-color:hover {
  background: var(--folder-bg);
  box-shadow: inset 2px 0 0 var(--folder-tint);
}
.folder-row.has-color .caret {
  color: var(--folder-tint);
}
.folder-row.has-color.reveal-hit {
  background: var(--primary-soft);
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
