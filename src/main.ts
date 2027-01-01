import { createPinia } from "pinia";
import { createApp } from "vue";
import App from "./App.vue";
import { setLocale, locale } from "./i18n";
import "./styles.css";
import { applyTheme } from "./theme";
import { logEvent } from "./api";

applyTheme();
setLocale(locale.value);

// 前端未捕获异常与 Promise 拒绝统一落日志，便于故障排查
window.addEventListener("error", (e) => {
  logEvent("error", "frontend", `${e.message} @ ${e.filename || "unknown"}:${e.lineno || 0}`);
});
window.addEventListener("unhandledrejection", (e) => {
  const reason = e.reason;
  const text = reason instanceof Error ? reason.message : typeof reason === "string" ? reason : JSON.stringify(reason);
  logEvent("error", "frontend", `unhandledrejection: ${text}`);
});

createApp(App).use(createPinia()).mount("#app");
logEvent("info", "frontend", `界面已启动`);
