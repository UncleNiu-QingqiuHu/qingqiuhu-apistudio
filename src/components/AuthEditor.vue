<script setup lang="ts">
import { t } from "../i18n";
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
      <label class="muted" style="width: 120px">{{ t("auth.method") }}</label>
      <select class="select" style="width: 280px" :value="props.modelValue.auth_type" @change="onSelect('auth_type', $event)">
        <option value="none">{{ t("auth.optNone") }}</option>
        <option value="bearer">{{ t("auth.optBearer") }}</option>
        <option value="basic">{{ t("auth.optBasic") }}</option>
        <option value="apikey">{{ t("auth.optApikey") }}</option>
        <option value="oauth2">{{ t("auth.optOAuth2") }}</option>
      </select>
    </div>

    <template v-if="props.modelValue.auth_type === 'bearer'">
      <div class="row">
        <label class="muted" style="width: 120px">{{ t("auth.token") }}</label>
        <input class="input auth-input" :value="props.modelValue.bearer_token" :placeholder="t('auth.varSupport')" @input="onInput('bearer_token', $event)" />
      </div>
      <p class="hint">{{ t("auth.bearerHint") }}</p>
    </template>

    <template v-else-if="props.modelValue.auth_type === 'basic'">
      <div class="row">
        <label class="muted" style="width: 120px">{{ t("auth.username") }}</label>
        <input class="input auth-input" :value="props.modelValue.basic_username" @input="onInput('basic_username', $event)" />
      </div>
      <div class="row">
        <label class="muted" style="width: 120px">{{ t("auth.password") }}</label>
        <input class="input auth-input" type="password" :value="props.modelValue.basic_password" @input="onInput('basic_password', $event)" />
      </div>
      <p class="hint">{{ t("auth.basicHint") }}</p>
    </template>

    <template v-else-if="props.modelValue.auth_type === 'apikey'">
      <div class="row">
        <label class="muted" style="width: 120px">{{ t("auth.keyName") }}</label>
        <input class="input auth-input" :value="props.modelValue.api_key_name" :placeholder="t('auth.keyNamePh')" @input="onInput('api_key_name', $event)" />
      </div>
      <div class="row">
        <label class="muted" style="width: 120px">{{ t("auth.keyValue") }}</label>
        <input class="input auth-input" :value="props.modelValue.api_key_value" :placeholder="t('auth.varSupport')" @input="onInput('api_key_value', $event)" />
      </div>
      <div class="row">
        <label class="muted" style="width: 120px">{{ t("auth.addTo") }}</label>
        <select class="select" style="width: 280px" :value="props.modelValue.api_key_in" @change="onSelect('api_key_in', $event)">
          <option value="header">{{ t("auth.addToHeader") }}</option>
          <option value="query">{{ t("auth.addToQuery") }}</option>
        </select>
      </div>
    </template>

    <template v-else-if="props.modelValue.auth_type === 'oauth2'">
      <div class="row">
        <label class="muted" style="width: 120px">{{ t("auth.accessToken") }}</label>
        <input class="input auth-input" :value="props.modelValue.oauth2_token" :placeholder="t('auth.varSupport')" @input="onInput('oauth2_token', $event)" />
      </div>
      <div class="row">
        <label class="muted" style="width: 120px">{{ t("auth.addTo") }}</label>
        <select class="select" style="width: 280px" :value="props.modelValue.oauth2_add_to" @change="onSelect('oauth2_add_to', $event)">
          <option value="header">{{ t("auth.addToHeader") }}</option>
          <option value="query">{{ t("auth.addToQuery") }}</option>
        </select>
      </div>
      <template v-if="props.modelValue.oauth2_add_to === 'header'">
        <div class="row">
          <label class="muted" style="width: 120px">{{ t("auth.headerPrefix") }}</label>
          <input class="input auth-input" :value="props.modelValue.oauth2_header_prefix" placeholder="Bearer" @input="onInput('oauth2_header_prefix', $event)" />
        </div>
      </template>
      <template v-else>
        <div class="row">
          <label class="muted" style="width: 120px">{{ t("auth.paramName") }}</label>
          <input class="input auth-input" :value="props.modelValue.oauth2_query_name" placeholder="access_token" @input="onInput('oauth2_query_name', $event)" />
        </div>
      </template>
      <p class="hint">{{ t("auth.oauthHint") }}</p>
    </template>

    <p v-else class="hint">{{ t("auth.noneHint") }}</p>
  </div>
</template>

<style scoped>
.auth {
  display: flex;
  flex-direction: column;
  gap: 12px;
  padding: 6px 0;
}
.auth .row > label {
  flex: none;
}
/* 文本框与下拉框统一宽度，保证各行左对齐 */
.auth-input {
  flex: 0 0 280px;
  width: 280px;
}
.hint {
  margin: 0;
  color: var(--muted);
  font-size: 13px;
  line-height: 1.7;
}
</style>
