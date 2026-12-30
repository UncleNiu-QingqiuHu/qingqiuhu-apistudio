<script setup lang="ts">
import { computed, onMounted, ref, watch } from "vue";
import { api } from "../api";
import { errText, useAppStore } from "../stores/app";
import type { AgentConfig, AppSettings } from "../types";
import { copyText } from "../utils";

const store = useAppStore();
const draft = ref<AppSettings>(structuredClone(store.settings));
const saving = ref(false);
const testing = ref(false);
const testResult = ref("");
const testOk = ref(false);

function syncDraft() {
  draft.value = structuredClone(store.settings);
}

onMounted(async () => {
  if (!store.appInfo) {
    try {
      store.appInfo = await api.getAppInfo();
    } catch {
      /* 信息缺失不影响设置编辑 */
    }
  }
  syncDraft();
});

watch(
  () => store.settings,
  () => {
    if (!saving.value) syncDraft();
  },
);

const mcpMain = computed(() => JSON.stringify(store.appInfo?.mcp_example ?? {}, null, 2));
const mcpStandalone = computed(() => JSON.stringify(store.appInfo?.mcp_example_standalone ?? {}, null, 2));

function onAgentInput(field: keyof AgentConfig, e: Event) {
  const el = e.target as HTMLInputElement;
  const n = draft.value.agent;
  if (field === "temperature") n.temperature = Number(el.value) || 0;
  else if (field === "max_steps") n.max_steps = Math.max(1, Math.min(32, Math.round(Number(el.value) || 8)));
  else if (field === "base_url") n.base_url = el.value;
  else if (field === "api_key") n.api_key = el.value;
  else n.model = el.value;
}

async function save() {
  saving.value = true;
  try {
    const payload: AppSettings = {
      ...structuredClone(draft.value),
      // 保留由其它界面维护的运行时字段
      active_env_id: store.settings.active_env_id,
      last_project_id: store.settings.last_project_id,
      global_vars: structuredClone(store.globalVars),
    };
    await store.saveSettings(payload);
    syncDraft();
    store.notify("设置已保存", "ok");
  } catch (e) {
    store.notify(errText(e), "err");
  } finally {
    saving.value = false;
  }
}

async function testAgent() {
  if (testing.value) return;
  testing.value = true;
  testResult.value = "";
  try {
    const msg = await api.testAgentConnection(structuredClone(draft.value.agent));
    testOk.value = true;
    testResult.value = msg || "连接成功";
  } catch (e) {
    testOk.value = false;
    testResult.value = errText(e);
  } finally {
    testing.value = false;
  }
}

async function copy(text: string, label: string) {
  const ok = await copyText(text);
  store.notify(ok ? `已复制 ${label}` : "复制失败", ok ? "ok" : "err");
}
</script>

<template>
  <div class="view">
    <div class="view-head">
      <h3>设置</h3>
      <span class="muted small">请求引擎、AI Agent 与 MCP 服务的全局配置</span>
      <span class="spacer"></span>
      <button class="btn sm" @click="syncDraft">重置为已保存值</button>
      <button class="btn sm primary" :disabled="saving" @click="save">{{ saving ? "保存中…" : "保存设置" }}</button>
    </div>

    <div class="scroll">
      <div class="cols">
        <section class="panel card">
          <div class="card-head">请求引擎</div>
          <div class="card-body">
            <label class="check-row">
              <input v-model="draft.verify_tls" type="checkbox" />
              <span>校验 HTTPS 证书（关闭后可访问自签名证书的测试环境）</span>
            </label>
            <label class="check-row">
              <input v-model="draft.follow_redirects" type="checkbox" />
              <span>自动跟随 3xx 重定向</span>
            </label>
            <div class="form-grid">
              <div class="field">
                <label>请求超时（毫秒）</label>
                <input v-model.number="draft.timeout_ms" class="input" type="number" min="1000" max="600000" step="1000" />
              </div>
              <div class="field">
                <label>历史记录保留条数</label>
                <input v-model.number="draft.history_limit" class="input" type="number" min="20" max="10000" step="10" />
              </div>
              <div class="field">
                <label>Mock 默认端口（1024–65535）</label>
                <input v-model.number="draft.mock_port" class="input" type="number" min="1024" max="65535" />
              </div>
            </div>
            <p class="hint">响应体超过 2 MB 会自动截断并标记，避免大响应拖慢界面或吃满内存。</p>
          </div>
        </section>

        <section class="panel card">
          <div class="card-head">
            AI Agent 模型
            <span class="spacer"></span>
            <button class="btn sm" :disabled="testing" @click="testAgent">{{ testing ? "测试中…" : "测试连接" }}</button>
          </div>
          <div class="card-body">
            <p class="hint">兼容 OpenAI Chat Completions 协议（OpenAI、DeepSeek、通义千问兼容模式、Ollama、vLLM 等均可，填写对应的 Base URL、API Key 与模型名）。</p>
            <div class="field">
              <label>Base URL</label>
              <input :value="draft.agent.base_url" class="input" placeholder="https://api.openai.com/v1" @input="onAgentInput('base_url', $event)" />
            </div>
            <div class="field">
              <label>API Key</label>
              <input :value="draft.agent.api_key" class="input" type="password" placeholder="sk-..." autocomplete="off" @input="onAgentInput('api_key', $event)" />
            </div>
            <div class="form-grid">
              <div class="field">
                <label>模型名称</label>
                <input :value="draft.agent.model" class="input" placeholder="gpt-4o-mini" @input="onAgentInput('model', $event)" />
              </div>
              <div class="field">
                <label>采样温度（0–2）</label>
                <input :value="draft.agent.temperature" class="input" type="number" min="0" max="2" step="0.1" @input="onAgentInput('temperature', $event)" />
              </div>
              <div class="field">
                <label>单轮最大工具调用步数</label>
                <input :value="draft.agent.max_steps" class="input" type="number" min="1" max="32" @input="onAgentInput('max_steps', $event)" />
              </div>
            </div>
            <div v-if="testResult" class="test-result" :class="testOk ? 'ok' : 'err'">{{ testResult }}</div>
          </div>
        </section>

        <section class="panel card">
          <div class="card-head">MCP 服务（stdio，不监听任何 HTTP 端口）</div>
          <div class="card-body">
            <p class="hint">
              本应用把项目、接口、环境、测试集、流程、Mock 与请求发送能力以 MCP 工具的形式开放给其它 Agent（如 Claude Code、Cursor、Cline、Cherry Studio 等）。
              传输方式采用标准输入输出（stdio）上的 JSON-RPC 2.0，不启动 HTTP 监听端口；MCP 客户端会自行拉起进程并与之通信。
              两种入口任选其一：主程序加 <code>--mcp</code> 参数，或直接使用独立的 <code>apistudio-mcp</code> 可执行文件。两者与桌面端共用同一个本地数据库（可用环境变量 <code>APISTUDIO_DB</code> 指定其它库文件）。
            </p>
            <div class="field">
              <label class="row">
                <span>方式一：主程序 <code>--mcp</code> 模式（客户端配置示例）</span>
                <span class="spacer"></span>
                <button class="btn xs" @click="copy(mcpMain, '配置')">复制 JSON</button>
              </label>
              <pre class="code-box">{{ mcpMain }}</pre>
            </div>
            <div class="field">
              <label class="row">
                <span>方式二：独立 <code>apistudio-mcp</code> 程序（客户端配置示例）</span>
                <span class="spacer"></span>
                <button class="btn xs" @click="copy(mcpStandalone, '配置')">复制 JSON</button>
              </label>
              <pre class="code-box">{{ mcpStandalone }}</pre>
            </div>
            <p class="hint">把对应 JSON 合并进 MCP 客户端的 <code>mcpServers</code> 配置后重启客户端即可看到 <code>qingqiuhu-apistudio</code> 服务及其工具。</p>
          </div>
        </section>

        <section class="panel card">
          <div class="card-head">关于与数据位置</div>
          <div class="card-body">
            <div class="kv-line">
              <span class="muted">版本</span>
              <span class="mono">v{{ store.appInfo?.version ?? "0.0.0" }}</span>
              <button class="btn xs" @click="copy(store.appInfo?.version ?? '', '版本号')">复制</button>
            </div>
            <div class="kv-line">
              <span class="muted">MCP 传输方式</span>
              <span class="mono">{{ store.appInfo?.transport ?? "stdio" }}（不监听 HTTP）</span>
            </div>
            <div class="kv-line">
              <span class="muted">数据文件</span>
              <span class="mono selectable" style="flex: 1">{{ store.appInfo?.db_path ?? "—" }}</span>
              <button class="btn xs" @click="copy(store.appInfo?.db_path ?? '', '数据库路径')">复制</button>
            </div>
            <div class="kv-line">
              <span class="muted">数据目录</span>
              <span class="mono selectable" style="flex: 1">{{ store.appInfo?.data_dir ?? "—" }}</span>
              <button class="btn xs" @click="copy(store.appInfo?.data_dir ?? '', '数据目录')">复制</button>
            </div>
            <p class="hint">所有项目、接口、环境、历史、测试、流程与 Mock 规则均保存在这一个 SQLite 文件里（WAL 模式），备份或迁移只需拷贝该文件。</p>
          </div>
        </section>
      </div>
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
.scroll {
  flex: 1;
  min-height: 0;
  overflow: auto;
  padding-right: 2px;
}
.cols {
  display: grid;
  grid-template-columns: repeat(auto-fit, minmax(460px, 1fr));
  gap: 10px;
  align-items: start;
  padding-bottom: 12px;
}
.card {
  background: var(--panel);
  display: flex;
  flex-direction: column;
}
.card-head {
  display: flex;
  align-items: center;
  gap: 6px;
  padding: 9px 12px;
  border-bottom: 1px solid var(--border);
  font-weight: 600;
  font-size: 12.5px;
}
.card-body {
  padding: 12px;
  display: flex;
  flex-direction: column;
  gap: 10px;
}
.check-row {
  display: flex;
  align-items: center;
  gap: 7px;
  font-size: 12.5px;
  cursor: pointer;
}
.form-grid {
  display: grid;
  grid-template-columns: 1fr 1fr;
  gap: 10px;
}
.hint {
  margin: 0;
  font-size: 12px;
  color: var(--muted);
  line-height: 1.65;
}
.hint code,
.code-box {
  font-family: var(--mono);
  font-size: 11.5px;
  background: var(--panel-2);
  border: 1px solid var(--border);
  border-radius: 4px;
  padding: 1px 4px;
}
.code-box {
  margin: 0;
  padding: 10px;
  overflow: auto;
  white-space: pre;
  max-height: 200px;
  background: #fbfcfe;
}
.test-result {
  font-size: 12.5px;
  padding: 7px 10px;
  border-radius: var(--radius);
  word-break: break-word;
}
.test-result.ok {
  background: var(--ok-soft);
  color: var(--ok);
}
.test-result.err {
  background: var(--danger-soft);
  color: var(--danger);
}
.kv-line {
  display: flex;
  align-items: center;
  gap: 8px;
  font-size: 12.5px;
}
.kv-line .muted {
  width: 96px;
  flex: none;
}
.selectable {
  user-select: text;
  word-break: break-all;
}
</style>
