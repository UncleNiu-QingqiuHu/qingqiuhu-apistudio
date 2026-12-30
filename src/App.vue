<script setup lang="ts">
import { computed, onMounted, ref, watch } from "vue";
import { invoke } from "@tauri-apps/api/core";
import KvEditor from "./components/KvEditor.vue";
import type { ApiDoc, HttpResponsePayload, KV } from "./types";

const METHODS = ["GET", "POST", "PUT", "PATCH", "DELETE", "HEAD", "OPTIONS"];
const TABS = [
  { key: "params", label: "参数" },
  { key: "headers", label: "请求头" },
  { key: "body", label: "请求体" },
] as const;
const KEY_TOKEN = "{{key}}";

const blankApi = (): ApiDoc => ({
  id: 0,
  name: "",
  method: "GET",
  url: "",
  headers: [],
  query: [],
  body: "",
  body_type: "none",
  updated_at: "",
});

function errorText(e: unknown): string {
  return typeof e === "string"
    ? e
    : e instanceof Error
      ? e.message
      : JSON.stringify(e);
}

function formatBytes(n: number): string {
  if (n < 1024) return `${n} B`;
  if (n < 1024 * 1024) return `${(n / 1024).toFixed(1)} KB`;
  return `${(n / 1024 / 1024).toFixed(2)} MB`;
}

function statusClass(status: number): string {
  if (status < 300) return "st-ok";
  if (status < 400) return "st-warn";
  return "st-err";
}

const apis = ref<ApiDoc[]>([]);
const current = ref<ApiDoc>(blankApi());
const tab = ref<"params" | "headers" | "body">("params");
const env = ref<KV[]>([]);
const envOpen = ref(false);
const envDirty = ref(false);
const resp = ref<HttpResponsePayload | null>(null);
const respTab = ref<"body" | "headers">("body");
const sending = ref(false);
const error = ref("");
const notice = ref("");

const envCount = computed(() => env.value.filter((v) => v.key.trim()).length);
const envLabel = computed(() =>
  envCount.value > 0 ? `环境变量 (${envCount.value})` : "环境变量",
);

const bodyPlaceholder = computed(() =>
  current.value.body_type === "json"
    ? '{"name": "demo"}'
    : "请求体，支持 {{变量}}",
);

const prettyBody = computed(() => {
  const r = resp.value;
  if (!r) return "";
  const ct =
    r.headers
      .find((h) => h.key.toLowerCase() === "content-type")
      ?.value.toLowerCase() ?? "";
  if (ct.includes("json")) {
    try {
      return JSON.stringify(JSON.parse(r.body), null, 2);
    } catch {
      return r.body;
    }
  }
  return r.body;
});

let noticeTimer: number | undefined;
watch(notice, (value) => {
  if (!value) return;
  window.clearTimeout(noticeTimer);
  noticeTimer = window.setTimeout(() => {
    notice.value = "";
  }, 2000);
});

onMounted(async () => {
  try {
    const [list, vars] = await Promise.all([
      invoke<ApiDoc[]>("list_apis"),
      invoke<KV[]>("get_env"),
    ]);
    apis.value = list;
    env.value = vars;
  } catch (e) {
    error.value = errorText(e);
  }
});

async function refresh() {
  apis.value = await invoke<ApiDoc[]>("list_apis");
}

function newApi() {
  current.value = blankApi();
  resp.value = null;
  error.value = "";
}

function selectApi(a: ApiDoc) {
  current.value = { ...a, headers: [...a.headers], query: [...a.query] };
  resp.value = null;
  error.value = "";
}

async function send() {
  if (!current.value.url.trim()) {
    error.value = "先填 URL";
    return;
  }
  sending.value = true;
  error.value = "";
  notice.value = "";
  resp.value = null;
  try {
    const r = await invoke<HttpResponsePayload>("send_request", {
      req: { ...current.value, vars: env.value },
    });
    resp.value = r;
    respTab.value = "body";
  } catch (e) {
    error.value = errorText(e);
  } finally {
    sending.value = false;
  }
}

async function save() {
  try {
    current.value = await invoke<ApiDoc>("save_api", { api: current.value });
    await refresh();
    error.value = "";
    notice.value = "已保存";
  } catch (e) {
    error.value = errorText(e);
  }
}

async function remove(id: number) {
  try {
    await invoke("delete_api", { id });
    await refresh();
    if (current.value.id === id) {
      current.value = blankApi();
      resp.value = null;
    }
  } catch (e) {
    error.value = errorText(e);
  }
}

function onEnvChange(rows: KV[]) {
  env.value = rows;
  envDirty.value = true;
}

async function saveEnv() {
  try {
    await invoke("save_env", { vars: env.value });
    envDirty.value = false;
    envOpen.value = false;
    notice.value = "环境变量已保存";
  } catch (e) {
    error.value = errorText(e);
  }
}
</script>

<template>
  <div class="app">
    <header class="topbar">
      <span class="brand">青丘湖 API</span>
      <span class="brand-sub">Rust · Tauri 2 · Vue 3</span>
      <div class="spacer"></div>
      <span v-if="notice" class="notice">{{ notice }}</span>
      <button class="ghost" @click="envOpen = true">{{ envLabel }}</button>
    </header>

    <div class="body">
      <aside class="sidebar">
        <div class="side-head">
          <span>接口</span>
          <button class="ghost" @click="newApi">+ 新建</button>
        </div>
        <div class="api-list">
          <div v-if="apis.length === 0" class="empty">还没有保存的接口</div>
          <div
            v-for="a in apis"
            :key="a.id"
            :class="['api-item', { active: a.id === current.id }]"
            @click="selectApi(a)"
          >
            <span :class="['method', `m-${a.method}`]">{{ a.method }}</span>
            <span class="api-name">{{ a.name }}</span>
            <button class="icon-btn" title="删除" @click.stop="remove(a.id)">×</button>
          </div>
        </div>
      </aside>

      <main class="main">
        <div class="req-bar">
          <select class="method-select" v-model="current.method">
            <option v-for="m in METHODS" :key="m" :value="m">{{ m }}</option>
          </select>
          <input
            class="url-input"
            placeholder="https://api.example.com/users/{{id}}"
            v-model="current.url"
            @keydown.enter="send"
          />
          <button class="primary" :disabled="sending" @click="send">
            {{ sending ? "发送中…" : "发送" }}
          </button>
          <button class="ghost" @click="save">保存</button>
        </div>

        <div class="name-bar">
          <input placeholder="接口名称" v-model="current.name" />
        </div>

        <div class="tabs">
          <button
            v-for="t in TABS"
            :key="t.key"
            :class="['tab', { active: tab === t.key }]"
            @click="tab = t.key"
          >
            {{ t.label }}
          </button>
        </div>

        <div class="panel">
          <KvEditor v-if="tab === 'params'" v-model:rows="current.query" />
          <KvEditor v-else-if="tab === 'headers'" v-model:rows="current.headers" />
          <div v-else class="body-pane">
            <select class="body-type" v-model="current.body_type">
              <option value="none">none</option>
              <option value="json">json</option>
              <option value="text">text</option>
            </select>
            <textarea
              class="body-editor"
              :disabled="current.body_type === 'none'"
              :placeholder="bodyPlaceholder"
              v-model="current.body"
            ></textarea>
          </div>
        </div>

        <div class="resp">
          <div v-if="error" class="resp-error">{{ error }}</div>
          <div v-else-if="!resp" class="resp-empty">发送请求后在这里查看响应</div>
          <template v-else>
            <div class="resp-meta">
              <span :class="['status', statusClass(resp.status)]">
                {{ resp.status }} {{ resp.status_text }}
              </span>
              <span>{{ resp.duration_ms }} ms</span>
              <span>{{ formatBytes(resp.size_bytes) }}</span>
              <span v-if="resp.truncated" class="truncated">已截断，仅显示前 2MB</span>
              <div class="spacer"></div>
              <button
                :class="['tab', { active: respTab === 'body' }]"
                @click="respTab = 'body'"
              >
                响应体
              </button>
              <button
                :class="['tab', { active: respTab === 'headers' }]"
                @click="respTab = 'headers'"
              >
                响应头 ({{ resp.headers.length }})
              </button>
            </div>
            <pre v-if="respTab === 'body'" class="resp-body">{{ prettyBody }}</pre>
            <div v-else class="resp-headers">
              <div v-for="(h, i) in resp.headers" :key="i">
                <span class="hk">{{ h.key }}</span>
                <span class="hv">{{ h.value }}</span>
              </div>
            </div>
          </template>
        </div>
      </main>
    </div>

    <div v-if="envOpen" class="modal-mask" @click.self="envOpen = false">
      <div class="modal">
        <div class="modal-head">
          <span>环境变量</span>
          <span class="hint">在 URL / Header / Body 用 {{ KEY_TOKEN }} 引用</span>
        </div>
        <KvEditor :rows="env" @update:rows="onEnvChange" />
        <div class="modal-foot">
          <button class="ghost" @click="envOpen = false">关闭</button>
          <button class="primary" :disabled="!envDirty" @click="saveEnv">保存变量</button>
        </div>
      </div>
    </div>
  </div>
</template>
