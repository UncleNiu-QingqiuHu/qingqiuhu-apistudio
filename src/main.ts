import { createPinia } from "pinia";
import { createApp } from "vue";
import App from "./App.vue";
import { setLocale, locale } from "./i18n";
import "./styles.css";
import { applyTheme } from "./theme";

applyTheme();
setLocale(locale.value);

createApp(App).use(createPinia()).mount("#app");
