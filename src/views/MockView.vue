<script setup lang="ts">
import { onMounted, onUnmounted, ref, watch } from "vue";
import { api } from "../api";
import KvEditor from "../components/KvEditor.vue";
import { errText, useAppStore } from "../stores/app";
import type { MockRule } from "../types";
import { copyText } from "../utils";

const store = useAppStore();
const rules = ref<MockRule[]>([]);
const current = ref<MockRule | null>(null);
const port = ref(store.settings.mock_port || 3658);
const busy = ref(false);
let timer: number | undefined;

const METHODS = ["ANY", "GET", "POST", "PUT", "DELETE", "PATCH", "HEAD", "OPTIONS"];

function emptyRule(): MockRule {
  return {
    id: 0,
    project_id: store.activeProjectId,
    name: "新建规则",
    method: "GET",
    path: "/api/hello",
    status_code: 200,
    headers: [{ key: "Content-Type", value: "application/json", enabled: true, description: "" }],
    body: '{\n  "code": 0,\n  "message": "ok"\n}',
    delay_ms: 0,
    enabled: true,
    created_at: "",
    updated_at: "",
  };
}

async function load() {
  if (!store.activeProjectId) {
    rules.value = [];
    return;
  }
  try {
    rules.value = await api.listMockRules(store.activeProjectId);
    if (current.value && !rules.value.some((r) => r.id === current.value?.id)) current.value = null;
  } catch (e) {
    store.notify(errText(e), "err");
  }
}

async function refreshStatus() {
  try {
    store.mockStatus = await api.mockStatus();
    if (store.mockStatus.running) port.value = store.mockStatus.port;
  } catch {
    /* 状态轮询失败不打扰用户 */
  }
}

onMounted(async () => {
  await load();
  await refreshStatus();
  timer = window.setInterval(refreshStatus, 2500);
});
onUnmounted(() => {
  if (timer) window.clearInterval(timer);
});
watch(
  () => store.activeProjectId,
  () => {
    current.value = null;
    void load();
  },
);

function newRule() {
  if (!store.activeProjectId) {
    store.notify("请先选择项目", "err");
    return;
  }
  current.value = emptyRule();
}

function selectRule(r: MockRule) {
  current.value = structuredClone(r);
}

async function saveRule(): Promise<MockRule | null> {
  const cur = current.value;
  if (!cur) return null;
  if (!cur.path.trim()) {
    store.notify("匹配路径不能为空", "err");
    return null;
  }
  try {
    const payload: MockRule = {
      ...cur,
      project_id: cur.project_id || store.activeProjectId,
      name: cur.name.trim() || cur.path.trim(),
      path: cur.path.trim().startsWith("/") ? cur.path.trim() : `/${cur.path.trim()}`,
    };
    const saved = await api.saveMockRule(payload);
    current.value = structuredClone(saved);
    await load();
    await refreshStatus();
    store.notify("Mock 规则已保存", "ok");
    return saved;
  } catch (e) {
    store.notify(errText(e), "err");
    return null;
  }
}

async function removeRule(r: MockRule) {
  const ok = await store.askConfirm(`确认删除 Mock 规则「${r.name}」？`, "删除规则");
  if (!ok) return;
  try {
    await api.deleteMockRule(r.id);
    if (current.value?.id === r.id) current.value = null;
    await load();
    await refreshStatus();
    store.notify("规则已删除", "ok");
  } catch (e) {
    store.notify(errText(e), "err");
  }
}

async function start() {
  if (busy.value) return;
  busy.value = true;
  try {
    store.mockStatus = await api.mockStart(port.value);
    store.notify(`Mock 服务已启动：${store.mockStatus.url}`, "ok");
  } catch (e) {
    store.notify(errText(e), "err");
  } finally {
    busy.value = false;
  }
}

async function stop() {
  if (busy.value) return;
  busy.value = true;
  try {
    store.mockStatus = await api.mockStop();
    store.notify("Mock 服务已停止", "ok");
  } catch (e) {
    store.notify(errText(e), "err");
  } finally {
    busy.value = false;
  }
}

async function copyUrl() {
  const ok = await copyText(store.mockStatus.url);
  store.notify(ok ? "已复制 Mock 地址" : "复制失败", ok ? "ok" : "err");
}

function formatTime(iso: string): string {
  return iso ? iso.replace("T", " ").slice(11, 19) : "";
}
</script>

<template>
  <div class="view">
    <div class="view-head">
      <h3>Mock 服务</h3>
      <span class="muted small">在本地起一个轻量 HTTP 服务，按规则返回预设响应，便于前后端联调</span>
      <span class="spacer"></span>
      <button class="btn sm" :disabled="!store.activeProjectId" @click="newRule">+ 新建规则</button>
    </div>

    <section class="panel status-bar">
      <span class="pill" :class="store.mockStatus.running ? 'ok' : ''">
        {{ store.mockStatus.running ? "运行中" : "未启动" }}
      </span>
      <label class="row small">
        <span class="muted">端口</span>
        <input v-model.number="port" class="input port-input" type="number" min="1024" max="65535" :disabled="store.mockStatus.running" />
      </label>
      <button v-if="!store.mockStatus.running" class="btn sm primary" :disabled="busy" @click="start">启动服务</button>
      <button v-else class="btn sm danger" :disabled="busy" @click="stop">停止服务</button>
      <template v-if="store.mockStatus.running">
        <code class="mock-url">http://127.0.0.1:{{ store.mockStatus.port }}{{ current?.path || "/api/hello" }}</code>
        <button class="btn sm" @click="copyUrl">复制地址</button>
      </template>
      <span class="spacer"></span>
      <span class="muted small">当前项目规则 {{ rules.length }} 条 · 匹配：精确路径或 <code>/prefix/*</code> 前缀，方法支持 ANY</span>
    </section>

    <div class="grid">
      <section class="pane rules">
        <div class="pane-head">规则列表</div>
        <div class="pane-body">
          <div v-if="!rules.length" class="empty">暂无 Mock 规则</div>
          <div v-for="r in rules" :key="r.id" class="rule-item" :class="{ active: current?.id === r.id }" @click="selectRule(r)">
            <span class="method" :class="`m-${r.method === 'ANY' ? 'GET' : r.method}`">{{ r.method }}</span>
            <span class="mono ellipsis rule-path" :title="r.path">{{ r.path }}</span>
            <span class="pill" :class="r.enabled ? 'ok' : ''">{{ r.status_code }}</span>
            <button class="btn xs danger" @click.stop="removeRule(r)">删</button>
          </div>
        </div>
      </section>

      <section class="pane editor">
        <div class="pane-head">
          规则编辑
          <span class="spacer"></span>
          <button class="btn sm primary" :disabled="!current" @click="saveRule">保存规则</button>
        </div>
        <div class="pane-body pad">
          <div v-if="!current" class="empty">从左侧选择规则，或点击「+ 新建规则」</div>
          <template v-else>
            <div class="form-grid">
              <div class="field">
                <label>规则名称</label>
                <input v-model="current.name" class="input" placeholder="规则名称" />
              </div>
              <div class="field">
                <label>匹配方法</label>
                <select v-model="current.method" class="select">
                  <option v-for="m in METHODS" :key="m" :value="m">{{ m }}</option>
                </select>
              </div>
              <div class="field">
                <label>匹配路径（支持 <code>/api/*</code> 前缀）</label>
                <input v-model="current.path" class="input mono" placeholder="/api/users" />
              </div>
              <div class="field">
                <label>响应状态码</label>
                <input v-model.number="current.status_code" class="input" type="number" min="100" max="599" />
              </div>
              <div class="field">
                <label>延迟响应（毫秒）</label>
                <input v-model.number="current.delay_ms" class="input" type="number" min="0" max="60000" />
              </div>
              <div class="field">
                <label>是否启用</label>
                <label class="row" style="height: 28px">
                  <input v-model="current.enabled" type="checkbox" />
                  <span class="small">启用该规则</span>
                </label>
              </div>
            </div>
            <div class="field">
              <label>响应头</label>
              <KvEditor v-model:rows="current.headers" key-placeholder="Header 名称" value-placeholder="Header 值" />
            </div>
            <div class="field">
              <label>响应体</label>
              <textarea v-model="current.body" class="code-area" rows="8" placeholder='{"code":0}'></textarea>
            </div>
          </template>
        </div>
      </section>

      <section class="pane logs">
        <div class="pane-head">
          命中日志
          <span class="spacer"></span>
          <span class="muted small">最近 {{ store.mockStatus.logs.length }} 条</span>
        </div>
        <div class="pane-body">
          <div v-if="!store.mockStatus.logs.length" class="empty">暂无请求</div>
          <table v-else class="tbl">
            <thead>
              <tr>
                <th>时间</th>
                <th>方法</th>
                <th>路径</th>
                <th>命中规则</th>
                <th>状态</th>
              </tr>
            </thead>
            <tbody>
              <tr v-for="(h, i) in store.mockStatus.logs" :key="i">
                <td class="mono small">{{ formatTime(h.time) }}</td>
                <td class="method">{{ h.method }}</td>
                <td class="mono small ellipsis" style="max-width: 240px" :title="h.path">{{ h.path }}</td>
                <td>
                  <span v-if="h.matched" class="pill ok ellipsis" style="max-width: 120px">{{ h.rule_name }}</span>
                  <span v-else class="pill err">未命中</span>
                </td>
                <td class="mono">{{ h.status }}</td>
              </tr>
            </tbody>
          </table>
        </div>
      </section>
    </div>
  </div>
</template>

<style scoped>
.view {
  flex: 1;
  min-height: 0;
  display: flex;
  flex-direction: column;
  padding: 12px 14px;
  gap: 10px;
  overflow: hidden;
  background: var(--bg);
}
.view-head {
  display: flex;
  align-items: center;
  gap: 8px;
  flex: none;
}
.view-head h3 {
  font-size: 15px;
}
.status-bar {
  display: flex;
  align-items: center;
  gap: 10px;
  padding: 8px 12px;
  flex-wrap: wrap;
  flex: none;
}
.port-input {
  width: 90px;
}
.mock-url {
  background: var(--panel-2);
  border: 1px solid var(--border);
  border-radius: 4px;
  padding: 3px 8px;
  font-size: 12px;
}
.grid {
  flex: 1;
  min-height: 0;
  display: grid;
  grid-template-columns: 300px 1fr 360px;
  gap: 10px;
}
.pane {
  background: var(--panel);
  border: 1px solid var(--border);
  border-radius: var(--radius);
  display: flex;
  flex-direction: column;
  min-height: 0;
}
.pane-head {
  display: flex;
  align-items: center;
  gap: 6px;
  padding: 8px 10px;
  border-bottom: 1px solid var(--border);
  font-weight: 600;
  font-size: 12.5px;
  flex: none;
}
.pane-body {
  flex: 1;
  min-height: 0;
  overflow: auto;
  padding: 6px;
}
.pane-body.pad {
  padding: 10px;
  display: flex;
  flex-direction: column;
  gap: 10px;
}
.rule-item {
  display: flex;
  align-items: center;
  gap: 6px;
  padding: 6px 8px;
  border-radius: 5px;
  cursor: pointer;
  border: 1px solid transparent;
}
.rule-item:hover {
  background: #f3f6fa;
}
.rule-item.active {
  background: var(--primary-soft);
  border-color: #c7d8fb;
}
.rule-item .method {
  width: 44px;
  flex: none;
  font-size: 10.5px;
}
.rule-path {
  flex: 1;
  font-size: 12px;
}
.form-grid {
  display: grid;
  grid-template-columns: 1fr 1fr;
  gap: 10px;
}
.logs .tbl td,
.logs .tbl th {
  padding: 5px 6px;
}
</style>
