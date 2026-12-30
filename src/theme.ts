import { ref } from "vue";

export type Theme = "light" | "dark";

const STORAGE_KEY = "apistudio.theme";

function initialTheme(): Theme {
  try {
    const saved = localStorage.getItem(STORAGE_KEY);
    if (saved === "light" || saved === "dark") return saved;
    return window.matchMedia?.("(prefers-color-scheme: dark)").matches ? "dark" : "light";
  } catch {
    return "light";
  }
}

export const theme = ref<Theme>(initialTheme());

export function applyTheme() {
  const root = document.documentElement;
  root.dataset.theme = theme.value;
  root.style.colorScheme = theme.value;
  try {
    localStorage.setItem(STORAGE_KEY, theme.value);
  } catch {
    /* 无法持久化时仅当前会话生效 */
  }
}

export function setTheme(next: Theme) {
  theme.value = next;
  applyTheme();
}

export function toggleTheme() {
  setTheme(theme.value === "dark" ? "light" : "dark");
}
