// 全局 store 的纯函数与类型：默认设置、错误文本提取、请求定义空模板与从接口文档提取草稿、
// 小青助理模型列表的本地缓存；与响应式状态无关，拆出后 app.ts 只保留状态编排。

import { deepClone } from "../utils";
import type { AgentConfig, ApiDoc, AppSettings, RequestSpec, SharedParams } from "../types";

export const AGENT_MODELS_KEY = "apistudio.agentModels";

export interface AgentModelCache {
  base: string;
  models: string[];
}

/** 单个项目的接口树快照：置顶示例分组跨项目取数时使用。 */
export interface ProjectTree {
  folders: import("../types").Folder[];
  apis: ApiDoc[];
}

export function normalizeAgentBase(url: string): string {
  return url.trim().replace(/\/+$/, "");
}

// 模型列表按 Base URL 缓存：用户在某端点刷新过模型后，对话框的模型下拉只列这些真实模型
export function loadAgentModelCache(): AgentModelCache {
  try {
    const raw = JSON.parse(localStorage.getItem(AGENT_MODELS_KEY) || "null") as Partial<AgentModelCache> | null;
    if (raw && typeof raw.base === "string" && Array.isArray(raw.models)) {
      return {
        base: normalizeAgentBase(raw.base),
        models: raw.models.filter((m): m is string => typeof m === "string" && !!m.trim()),
      };
    }
  } catch {
    /* 本地缓存损坏时按空列表处理 */
  }
  return { base: "", models: [] };
}

export function defaultSettings(): AppSettings {
  return {
    verify_tls: true,
    follow_redirects: true,
    timeout_ms: 60000,
    history_limit: 500,
    active_env_id: 0,
    last_project_id: 0,
    global_vars: [],
    agent: {
      base_url: "https://api.deepseek.com",
      api_key: "",
      model: "deepseek-flash",
      max_steps: 8,
      reasoning_effort: "medium",
      context_tokens: 600000,
      confirm_writes: true,
    } satisfies AgentConfig,
    mock_port: 3658,
    mcp_expose_secrets: false,
    settings_warning: "",
  };
}

export function errText(e: unknown): string {
  if (typeof e === "string") return e;
  if (e instanceof Error) return e.message;
  try {
    return JSON.stringify(e);
  } catch {
    return String(e);
  }
}

export function emptyShared(): SharedParams {
  return { headers: [], query: [], cookies: [], auth: emptyAuth() };
}

export function emptyAuth() {
  return {
    auth_type: "none",
    bearer_token: "",
    basic_username: "",
    basic_password: "",
    api_key_name: "",
    api_key_value: "",
    api_key_in: "header",
    oauth2_token: "",
    oauth2_header_prefix: "Bearer",
    oauth2_add_to: "header",
    oauth2_query_name: "",
  };
}

/** 深拷贝统一参数并把缺失的认证补成默认 No Auth，避免编辑草稿直接改到 store 中的原对象。 */
export function cloneShared(shared?: SharedParams): SharedParams {
  const s = shared ?? emptyShared();
  return {
    headers: deepClone(s.headers ?? []),
    query: deepClone(s.query ?? []),
    cookies: deepClone(s.cookies ?? []),
    auth: deepClone(s.auth ?? emptyAuth()),
  };
}

export function emptySpec(): RequestSpec {
  return {
    method: "GET",
    url: "",
    http_version: "http1.1",
    query: [],
    headers: [],
    cookies: [],
    auth: emptyAuth(),
    body_type: "none",
    body: "",
    form_data: [],
    urlencoded: [],
    pre_script: "",
    post_script: "",
    assertions: [],
  };
}

export function pickSpec(apiDoc: ApiDoc): RequestSpec {
  return {
    method: apiDoc.method || "GET",
    url: apiDoc.url || "",
    http_version: apiDoc.http_version || "http1.1",
    query: deepClone(apiDoc.query ?? []),
    headers: deepClone(apiDoc.headers ?? []),
    cookies: deepClone(apiDoc.cookies ?? []),
    auth: { ...emptyAuth(), ...(apiDoc.auth ?? {}) },
    body_type: apiDoc.body_type || "none",
    body: apiDoc.body ?? "",
    form_data: deepClone(apiDoc.form_data ?? []),
    urlencoded: deepClone(apiDoc.urlencoded ?? []),
    pre_script: apiDoc.pre_script ?? "",
    post_script: apiDoc.post_script ?? "",
    assertions: deepClone(apiDoc.assertions ?? []),
  };
}
