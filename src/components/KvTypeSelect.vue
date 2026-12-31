<script setup lang="ts">
import { computed, nextTick, onBeforeUnmount, ref } from "vue";
import { t } from "../i18n";
import { DEFAULT_KV_TYPE, KV_TYPES, type KvType } from "../types";

const props = defineProps<{ modelValue?: string; disabled?: boolean }>();
const emit = defineEmits<{ "update:modelValue": [value: KvType] }>();

const open = ref(false);
const trigger = ref<HTMLButtonElement | null>(null);
const menu = ref<HTMLElement | null>(null);
const menuStyle = ref<Record<string, string>>({});

const current = computed<KvType>(() =>
  (KV_TYPES as readonly string[]).includes(props.modelValue ?? "") ? (props.modelValue as KvType) : DEFAULT_KV_TYPE,
);

/** 菜单用 fixed 定位挂到 body，跟随触发按钮重新计算位置；下方空间不足时自动向上翻转。 */
function place() {
  const el = trigger.value;
  const m = menu.value;
  if (!el || !m) return;
  const r = el.getBoundingClientRect();
  const mw = m.offsetWidth || 136;
  const mh = m.offsetHeight || 250;
  const pad = 8;
  const left = Math.min(Math.max(pad, r.left), Math.max(pad, window.innerWidth - mw - pad));
  const below = window.innerHeight - r.bottom - pad;
  const above = r.top - pad;
  const up = below < mh && above > below;
  const top = up ? Math.max(pad, r.top - mh - 4) : Math.max(pad, Math.min(r.bottom + 4, window.innerHeight - mh - pad));
  menuStyle.value = { left: `${Math.round(left)}px`, top: `${Math.round(top)}px` };
}

function onDocPointerDown(e: PointerEvent) {
  const target = e.target as Node | null;
  if (!target) return;
  if (menu.value?.contains(target) || trigger.value?.contains(target)) return;
  close(false);
}

function onDocKey(e: KeyboardEvent) {
  if (e.key === "Escape") {
    e.preventDefault();
    e.stopPropagation();
    close(true);
  } else if (e.key === "Tab") {
    close(false);
  }
}

function bind() {
  window.addEventListener("pointerdown", onDocPointerDown, true);
  window.addEventListener("keydown", onDocKey, true);
  window.addEventListener("scroll", place, true);
  window.addEventListener("resize", place);
}

function unbind() {
  window.removeEventListener("pointerdown", onDocPointerDown, true);
  window.removeEventListener("keydown", onDocKey, true);
  window.removeEventListener("scroll", place, true);
  window.removeEventListener("resize", place);
}

async function openMenu() {
  if (props.disabled || open.value) return;
  open.value = true;
  menuStyle.value = { left: "-9999px", top: "0px" };
  bind();
  await nextTick();
  place();
  menu.value?.querySelector<HTMLButtonElement>('.kv-type-opt[aria-selected="true"]')?.focus({ preventScroll: true });
}

function close(refocus: boolean) {
  if (!open.value) return;
  open.value = false;
  unbind();
  if (refocus) trigger.value?.focus({ preventScroll: true });
}

function toggle() {
  if (open.value) close(false);
  else void openMenu();
}

function choose(type: KvType) {
  emit("update:modelValue", type);
  close(true);
}

function onMenuKey(e: KeyboardEvent) {
  const items = Array.from(menu.value?.querySelectorAll<HTMLButtonElement>(".kv-type-opt") ?? []);
  if (!items.length) return;
  const idx = items.indexOf(document.activeElement as HTMLButtonElement);
  if (e.key === "ArrowDown" || e.key === "ArrowUp") {
    e.preventDefault();
    const next = e.key === "ArrowDown" ? (idx + 1) % items.length : (idx - 1 + items.length) % items.length;
    items[next]?.focus();
  } else if (e.key === "Home") {
    e.preventDefault();
    items[0]?.focus();
  } else if (e.key === "End") {
    e.preventDefault();
    items[items.length - 1]?.focus();
  }
}

onBeforeUnmount(() => close(false));
</script>

<template>
  <button
    ref="trigger"
    type="button"
    class="kv-type-btn"
    :class="`kv-t-${current}`"
    :title="t('kv.typeTitle')"
    :aria-label="`${t('kv.type')}: ${current}`"
    aria-haspopup="listbox"
    :aria-expanded="open"
    :disabled="disabled"
    @click="toggle"
    @keydown.down.prevent="openMenu"
    @keydown.up.prevent="openMenu"
  >
    <span class="kv-type-label">{{ current }}</span>
    <svg class="kv-type-caret" viewBox="0 0 12 12" width="10" height="10" fill="none" stroke="currentColor" stroke-width="1.6" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
      <path d="M2.5 4.5 6 8l3.5-3.5" />
    </svg>
  </button>
  <Teleport to="body">
    <div
      v-if="open"
      ref="menu"
      class="kv-type-menu"
      role="listbox"
      :aria-label="t('kv.typeTitle')"
      :style="menuStyle"
      @keydown="onMenuKey"
    >
      <button
        v-for="tp in KV_TYPES"
        :key="tp"
        type="button"
        class="kv-type-opt"
        :class="[`kv-t-${tp}`, { selected: tp === current }]"
        role="option"
        :aria-selected="tp === current"
        @click="choose(tp)"
      >
        {{ tp }}
      </button>
    </div>
  </Teleport>
</template>
