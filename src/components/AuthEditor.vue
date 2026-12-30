<script setup lang="ts">
import type { AuthConfig } from "../types";

const props = defineProps<{ modelValue: AuthConfig }>();
const emit = defineEmits<{ "update:modelValue": [value: AuthConfig] }>();

function update(patch: Partial<AuthConfig>) {
  emit("update:modelValue", { ...props.modelValue, ...patch });
}

function onSelect(field: "auth_type" | "api_key_in" | "oauth2_add_to", e: Event) {
  const value = (e.target as HTMLSelectElement).value;
  if (field === "auth_type") update({ auth_type: value });
  else if (field === "api_key_in") update({ api_key_in: value });
  else update({ oauth2_add_to: value });
}

function onInput(field: keyof AuthConfig, e: Event) {
  const value = (e.target as HTMLInputElement).value;
  update({ [field]: value } as unknown as Partial<AuthConfig>);
}
</script>

<template>
  <div class="auth">
    <div class="row">
      <label class="muted" style="width: 110px">认证方式</label>
      <select class="select" style="width: 240px" :value="props.modelValue.auth_type" @change="onSelect('auth_type', $event)">
        <option value="none">No Auth（无认证）</option>
        <option value="bearer">Bearer Token</option>
        <option value="basic">Basic Auth（用户名 / 密码）</option>
        <option value="apikey">API Key</option>
        <option value="oauth2">OAuth 2.0（直接填 Access Token）</option>
      </select>
    </div>

    <template v-if="props.modelValue.auth_type === 'bearer'">
      <div class="row">
        <label class="muted" style="width: 110px">Token</label>
        <input class="input" :value="props.modelValue.bearer_token" placeholder="支持 {{变量}}" @input="onInput('bearer_token', $event)" />
      </div>
      <p class="hint">发送时自动添加请求头 <code>Authorization: Bearer &lt;Token&gt;</code>。</p>
    </template>

    <template v-else-if="props.modelValue.auth_type === 'basic'">
      <div class="row">
        <label class="muted" style="width: 110px">用户名</label>
        <input class="input" :value="props.modelValue.basic_username" @input="onInput('basic_username', $event)" />
      </div>
      <div class="row">
        <label class="muted" style="width: 110px">密码</label>
        <input class="input" type="password" :value="props.modelValue.basic_password" @input="onInput('basic_password', $event)" />
      </div>
      <p class="hint">发送时按 <code>Basic base64(username:password)</code> 写入 Authorization 头。</p>
    </template>

    <template v-else-if="props.modelValue.auth_type === 'apikey'">
      <div class="row">
        <label class="muted" style="width: 110px">Key 名称</label>
        <input class="input" :value="props.modelValue.api_key_name" placeholder="如 X-API-Key" @input="onInput('api_key_name', $event)" />
      </div>
      <div class="row">
        <label class="muted" style="width: 110px">Key 值</label>
        <input class="input" :value="props.modelValue.api_key_value" placeholder="支持 {{变量}}" @input="onInput('api_key_value', $event)" />
      </div>
      <div class="row">
        <label class="muted" style="width: 110px">添加到</label>
        <select class="select" style="width: 240px" :value="props.modelValue.api_key_in" @change="onSelect('api_key_in', $event)">
          <option value="header">Header（请求头）</option>
          <option value="query">Query（URL 查询参数）</option>
        </select>
      </div>
    </template>

    <template v-else-if="props.modelValue.auth_type === 'oauth2'">
      <div class="row">
        <label class="muted" style="width: 110px">Access Token</label>
        <input class="input" :value="props.modelValue.oauth2_token" placeholder="支持 {{变量}}" @input="onInput('oauth2_token', $event)" />
      </div>
      <div class="row">
        <label class="muted" style="width: 110px">添加到</label>
        <select class="select" style="width: 240px" :value="props.modelValue.oauth2_add_to" @change="onSelect('oauth2_add_to', $event)">
          <option value="header">Header（请求头）</option>
          <option value="query">Query（URL 查询参数）</option>
        </select>
      </div>
      <template v-if="props.modelValue.oauth2_add_to === 'header'">
        <div class="row">
          <label class="muted" style="width: 110px">Header 前缀</label>
          <input class="input" style="width: 240px" :value="props.modelValue.oauth2_header_prefix" placeholder="Bearer" @input="onInput('oauth2_header_prefix', $event)" />
        </div>
      </template>
      <template v-else>
        <div class="row">
          <label class="muted" style="width: 110px">参数名</label>
          <input class="input" style="width: 240px" :value="props.modelValue.oauth2_query_name" placeholder="access_token" @input="onInput('oauth2_query_name', $event)" />
        </div>
      </template>
      <p class="hint">本工具为本地调试工具，OAuth2 采用直接填写 Access Token 的简化方式，令牌刷新可放在预执行脚本里处理。</p>
    </template>

    <p v-else class="hint">不添加任何认证信息。</p>
  </div>
</template>

<style scoped>
.auth {
  display: flex;
  flex-direction: column;
  gap: 8px;
  padding: 4px 0;
}
.hint {
  margin: 0;
  color: var(--muted);
  font-size: 12px;
}
</style>
