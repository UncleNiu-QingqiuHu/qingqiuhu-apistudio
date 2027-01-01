import { ref } from "vue";

export type Locale = "zh" | "en";

const STORAGE_KEY = "apistudio.locale";

function initialLocale(): Locale {
  try {
    return localStorage.getItem(STORAGE_KEY) === "en" ? "en" : "zh";
  } catch {
    return "zh";
  }
}

export const locale = ref<Locale>(initialLocale());
import common from "./common";
import request from "./request";
import agent from "./agent";
import settings from "./settings";
import testing from "./testing";
import mock from "./mock";
import docs from "./docs";
import collab from "./collab";
import io from "./io";
import menus from "./menus";

const zh = {
  ...common.zh,
  ...request.zh,
  ...agent.zh,
  ...settings.zh,
  ...testing.zh,
  ...mock.zh,
  ...docs.zh,
  ...collab.zh,
  ...io.zh,
  ...menus.zh,
} as const;

export type MessageKey = keyof typeof zh;

const en: Record<MessageKey, string> = {
  ...common.en,
  ...request.en,
  ...agent.en,
  ...settings.en,
  ...testing.en,
  ...mock.en,
  ...docs.en,
  ...collab.en,
  ...io.en,
  ...menus.en,
};


export function t(key: MessageKey, params?: Record<string, string | number>): string {
  let text: string = locale.value === "en" ? en[key] : zh[key];
  if (!text) text = zh[key] ?? key;
  if (params) {
    for (const [name, value] of Object.entries(params)) {
      text = text.replaceAll(`{${name}}`, String(value));
    }
  }
  return text;
}

export function setLocale(next: Locale) {
  locale.value = next;
  try {
    localStorage.setItem(STORAGE_KEY, next);
  } catch {
    /* 无法持久化时仅当前会话生效 */
  }
  document.documentElement.lang = next === "en" ? "en" : "zh-CN";
}

export function toggleLocale() {
  setLocale(locale.value === "en" ? "zh" : "en");
}
