<script setup lang="ts">
import { computed, ref } from "vue";
import { useAppStore } from "../stores/app";
import type { KV, RequestTabState } from "../types";
import CodeGenDialog from "../dialogs/CodeGenDialog.vue";
import AssertEditor from "./AssertEditor.vue";
import AuthEditor from "./AuthEditor.vue";
import KvEditor from "./KvEditor.vue";
import MethodSelect from "./MethodSelect.vue";
import ResponsePane from "./ResponsePane.vue";

const props = defineProps<{ tab: RequestTabState }>();
const store = useAppStore();
const codegenOpen = ref(false);

const paramCount = computed(() => countEnabled(props.tab.spec.query));
const headerCount = computed(() => countEnabled(props.tab.spec.headers));
const cookieCount = computed(() => countEnabled(props.tab.spec.cookies));
const assertionCount = computed(() => props.tab.spec.assertions.filter((a) => a.enabled).length);

function countEnabled(rows: KV[]): number {
  return rows.filter((r) => r.enabled && r.key.trim()).length;
}

const bodyPlaceholder = computed(() => {
  switch (props.tab.spec.body_type) {
    case "json":
      return '{\n  "name": "{{name}}"\n}';
    case "graphql":
      return '{\n  "query": "query { me { id name } }",\n  "variables": {}\n}';
    case "xml":
      return "<root><name>{{name}}</name></root>";
    case "binary":
      return "本地文件绝对路径（文件不存在时按原始文本发送）";
    default:
      return "请求体内容，支持 {{变量}}";
  }
});

function mark() {
  store.touch(props.tab);
}

function send() {
  void store.sendTab(props.tab);
}

function save() {
  void store.saveTab(props.tab);
}

function onEnvChange(e: Event) {
  void store.selectEnv(Number((e.target as HTMLSelectElement).value));
}

function onKeydown(e: KeyboardEvent) {
  if ((e.ctrlKey || e.metaKey) && e.key === "Enter") {
    e.preventDefault();
    e.stopPropagation();
    send();
  }
}
</script>

<template>
  <div class="rt" @keydown="onKeydown">
    <div class="rt-head" @input="mark" @change="mark">
      <div class="row">
        <input v-model="tab.name" class="input name-input" placeholder="接口名称" />
        <select class="select env-select" :value="store.activeEnvId" title="当前环境" @change="onEnvChange">
          <option v-for="e in store.environments" :key="e.id" :value="e.id">环境：{{ e.name }}</option>
        </select>
        <span v-if="tab.dirty" class="pill warn">未保存</span>
        <span v-if="tab.api_id" class="muted small">#{{ tab.api_id }}</span>
        <span class="spacer"></span>
        <button class="btn" title="根据当前请求生成各语言调用代码" @click="codegenOpen = true">生成代码</button>
        <button class="btn" @click="save">保存</button>
        <button class="btn primary" :disabled="tab.sending" @click="send">{{ tab.sending ? "发送中…" : "发送" }}</button>
      </div>
      <div class="row url-row">
        <MethodSelect v-model="tab.spec.method" />
        <input
          v-model="tab.spec.url"
          class="input url-input mono"
          placeholder="请输入请求 URL，如 https://api.example.com/users，支持 {{变量}}"
        />
      </div>
    </div>

    <div class="tabs rt-tabs">
      <span class="tab" :class="{ active: tab.reqTab === 'params' }" @click="tab.reqTab = 'params'">
        Params <em v-if="paramCount">{{ paramCount }}</em>
      </span>
      <span class="tab" :class="{ active: tab.reqTab === 'headers' }" @click="tab.reqTab = 'headers'">
        Headers <em v-if="headerCount">{{ headerCount }}</em>
      </span>
      <span class="tab" :class="{ active: tab.reqTab === 'cookies' }" @click="tab.reqTab = 'cookies'">
        Cookies <em v-if="cookieCount">{{ cookieCount }}</em>
      </span>
      <span class="tab" :class="{ active: tab.reqTab === 'auth' }" @click="tab.reqTab = 'auth'">
        Auth <em v-if="tab.spec.auth.auth_type !== 'none'">●</em>
      </span>
      <span class="tab" :class="{ active: tab.reqTab === 'body' }" @click="tab.reqTab = 'body'">
        Body <em v-if="tab.spec.body_type !== 'none'">●</em>
      </span>
      <span class="tab" :class="{ active: tab.reqTab === 'pre' }" @click="tab.reqTab = 'pre'">
        预执行脚本 <em v-if="tab.spec.pre_script.trim()">●</em>
      </span>
      <span class="tab" :class="{ active: tab.reqTab === 'post' }" @click="tab.reqTab = 'post'">
        后执行脚本 <em v-if="tab.spec.post_script.trim()">●</em>
      </span>
      <span class="tab" :class="{ active: tab.reqTab === 'assertions' }" @click="tab.reqTab = 'assertions'">
        断言 <em v-if="assertionCount">{{ assertionCount }}</em>
      </span>
    </div>

    <div class="rt-req" @input="mark" @change="mark">
      <div v-if="tab.reqTab === 'params'">
        <p class="hint">查询参数会拼接到 URL 的 ? 之后（URL 里已有的查询串会保留），键和值都支持 &#123;&#123;变量&#125;&#125;。</p>
        <KvEditor v-model:rows="tab.spec.query" key-placeholder="参数名" value-placeholder="参数值" show-description />
      </div>

      <div v-else-if="tab.reqTab === 'headers'">
        <p class="hint">请求头键值支持 &#123;&#123;变量&#125;&#125;；Content-Type 未手动指定时会按 Body 类型自动补全。</p>
        <KvEditor v-model:rows="tab.spec.headers" key-placeholder="Header 名称" value-placeholder="Header 值" show-description />
      </div>

      <div v-else-if="tab.reqTab === 'cookies'">
        <p class="hint">启用的 Cookie 会合并为一条 <code>Cookie: k=v; k2=v2</code> 请求头发送。</p>
        <KvEditor v-model:rows="tab.spec.cookies" key-placeholder="Cookie 名" value-placeholder="Cookie 值" show-description />
      </div>

      <div v-else-if="tab.reqTab === 'auth'">
        <AuthEditor v-model="tab.spec.auth" />
      </div>

      <div v-else-if="tab.reqTab === 'body'">
        <div class="row" style="margin-bottom: 8px">
          <label class="muted small">Body 类型</label>
          <select v-model="tab.spec.body_type" class="select" style="width: 250px">
            <option value="none">none（无请求体）</option>
            <option value="json">application/json</option>
            <option value="xml">application/xml</option>
            <option value="text">text/plain</option>
            <option value="html">text/html</option>
            <option value="form_data">multipart/form-data</option>
            <option value="urlencoded">application/x-www-form-urlencoded</option>
            <option value="graphql">GraphQL（JSON 体）</option>
            <option value="binary">binary（文件或原始字节）</option>
          </select>
        </div>
        <p v-if="tab.spec.body_type === 'none'" class="hint">该请求不携带请求体。选择其他类型可编辑请求内容。</p>
        <template v-else-if="tab.spec.body_type === 'form_data'">
          <p class="hint">multipart 表单字段；字段值以 <code>@</code> 开头时按本地文件路径上传，如 <code>@C:\data\a.png</code>。</p>
          <KvEditor v-model:rows="tab.spec.form_data" key-placeholder="字段名" value-placeholder="字段值（@路径 上传文件）" show-description />
        </template>
        <template v-else-if="tab.spec.body_type === 'urlencoded'">
          <p class="hint">按 application/x-www-form-urlencoded 编码后发送。</p>
          <KvEditor v-model:rows="tab.spec.urlencoded" key-placeholder="字段名" value-placeholder="字段值" show-description />
        </template>
        <template v-else>
          <textarea v-model="tab.spec.body" class="code-area" rows="9" :placeholder="bodyPlaceholder"></textarea>
          <p v-if="tab.spec.body_type === 'binary'" class="hint">填写本地文件绝对路径时发送文件字节；否则按原始文本发送。</p>
        </template>
      </div>

      <div v-else-if="tab.reqTab === 'pre'">
        <p class="hint">
          预执行脚本在请求发出前运行（JS 语法），可修改变量、请求头与 URL。可用 API：<code>pm.variables/environment/globals.get/set</code>、<code>pm.request.headers.upsert/add/remove</code>、<code>pm.request.url</code>、<code>console.log</code>。
        </p>
        <textarea
          v-model="tab.spec.pre_script"
          class="code-area"
          rows="10"
          placeholder="// 示例：给所有请求带上动态 token&#10;const token = pm.environment.get('token');&#10;pm.request.headers.upsert('Authorization', 'Bearer ' + token);&#10;console.log('pre script done');"
        ></textarea>
      </div>

      <div v-else-if="tab.reqTab === 'post'">
        <p class="hint">
          后执行脚本在收到响应后运行，可用于提取变量、写测试。可用 API：<code>pm.response.json()/text()/code/status/responseTime/headers.get()</code>、<code>pm.test(name, fn)</code>、<code>pm.expect(...).to.equal/include/be.above/have.property/...</code>、<code>pm.environment.set</code>。
        </p>
        <textarea
          v-model="tab.spec.post_script"
          class="code-area"
          rows="10"
          placeholder="// 示例：断言并保存 token&#10;pm.test('状态码 200', function () { pm.response.to.have.status(200); });&#10;pm.test('code 为 0', function () { pm.expect(pm.response.json().code).to.equal(0); });&#10;pm.environment.set('token', pm.response.json().data.token);"
        ></textarea>
      </div>

      <div v-else>
        <p class="hint">
          断言在请求返回后自动执行，适合做状态码、耗时、JSONPath 字段、响应头的基础校验；更复杂的逻辑请写在后执行脚本的 <code>pm.test</code> 里。
        </p>
        <AssertEditor v-model="tab.spec.assertions" />
      </div>
    </div>

    <div class="rt-resp">
      <ResponsePane :tab="tab" />
    </div>

    <CodeGenDialog v-model:open="codegenOpen" :spec="tab.spec" />
  </div>
</template>

<style scoped>
.rt {
  display: flex;
  flex-direction: column;
  height: 100%;
  min-height: 0;
  background: var(--panel);
}
.rt-head {
  padding: 8px 12px;
  display: flex;
  flex-direction: column;
  gap: 8px;
  border-bottom: 1px solid var(--border);
  flex: none;
}
.name-input {
  width: 220px;
  font-weight: 600;
}
.env-select {
  width: 170px;
}
.url-row {
  gap: 6px;
}
.url-input {
  flex: 1;
  height: 32px;
  font-size: 13px;
}
.rt-tabs {
  padding: 0 8px;
  flex: none;
}
.rt-tabs em {
  font-style: normal;
  color: var(--primary);
  font-size: 11px;
  margin-left: 2px;
}
.rt-req {
  margin: 10px 12px;
  padding: 10px 12px;
  border: 1px solid var(--border);
  border-radius: var(--radius);
  background: var(--panel-2);
  flex: 0 1 auto;
  max-height: 40%;
  overflow: auto;
  min-height: 120px;
}
.rt-resp {
  flex: 1;
  min-height: 0;
  border-top: 1px solid var(--border);
  display: flex;
  flex-direction: column;
}
.hint {
  margin: 0 0 8px;
  font-size: 12px;
  color: var(--muted);
  line-height: 1.6;
}
.hint code {
  background: #eef1f5;
  padding: 1px 4px;
  border-radius: 3px;
  color: #334155;
}
</style>
