// 仅开发期使用的 Tauri 后端 Mock（不是生产代码）。
//
// 用途：在浏览器里通过 `pnpm dev:mock` 打开 /mock.html 时，先注入 window.__TAURI_INTERNALS__，
// 用有状态的内存数据模拟 src-tauri 注册的全部 43 个命令，从而在不启动 Rust 壳的情况下
// 逐页、逐个按钮验证界面行为。生产构建只以 index.html 为入口，不会打包本文件。

import type {
  AboutInfo,
  AgentMessage,
  AgentReply,
  AgentToolTrace,
  ApiDoc,
  AppInfo,
  AppSettings,
  Assertion,
  CloseAction,
  Environment,
  ExamplesInfo,
  ExecuteOutcome,
  Flow,
  FlowReport,
  FlowStepResult,
  Folder,
  HistoryItem,
  ImportSummary,
  KV,
  MockRule,
  MockStatus,
  Project,
  AuthConfig,
  RequestSpec,
  SharedParams,
  SuiteReport,
  TestCase,
  TestCaseResult,
  TestResult,
  TestSuite,
  TrashItem,
  UpdateConfig,
  UpdateStatus,
  Workspace,
} from "../types";

type Args = Record<string, any>;

let seq = 1000;
const nextId = () => ++seq;
const nowIso = () => new Date().toISOString().slice(0, 19);

function isoAt(minutesAgo: number): string {
  return new Date(Date.now() - minutesAgo * 60_000).toISOString().slice(0, 19);
}

function kv(key: string, value: string, enabled = true, description = ""): KV {
  return { key, value, enabled, description };
}

function emptyAuth(): AuthConfig {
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

function emptyShared(): SharedParams {
  return { headers: [], query: [], cookies: [], auth: emptyAuth() };
}

function authConfigured(a: AuthConfig | undefined): boolean {
  const kind = (a?.auth_type ?? "").trim().toLowerCase();
  return !!kind && kind !== "none";
}

type SharedKind = "headers" | "query" | "cookies";

// 与 Rust inherit 模块同规则：低优先级在前按 Key 合并，同名启用行覆盖、同名禁用行屏蔽继承
function mergeSharedLayers(chain: SharedParams[], kind: SharedKind, own: KV[]): KV[] {
  const ci = kind !== "query";
  const same = (a: string, b: string) => (ci ? a.toLowerCase() === b.toLowerCase() : a === b);
  const out: KV[] = [];
  const apply = (layer: KV[]) => {
    for (const item of layer) {
      const key = item.key.trim();
      if (!key) continue;
      const pos = out.findIndex((r) => same(r.key.trim(), key));
      if (pos >= 0) {
        if (item.enabled) out[pos] = { ...item, key: out[pos].key, value: item.value, enabled: true, description: item.description ?? "" };
        else out.splice(pos, 1);
      } else if (item.enabled) {
        out.push({ ...item, key, value: item.value, enabled: true, description: item.description ?? "" });
      }
    }
  };
  for (const layer of chain) apply(layer[kind]);
  apply(own);
  return out;
}

function mockEffectiveSpec(s: MockState, projectId: number, folderId: number, spec: RequestSpec): RequestSpec {
  const chain: SharedParams[] = [];
  const proj = s.projects.find((p) => p.id === projectId);
  if (proj?.shared) chain.push(proj.shared);
  const folders: SharedParams[] = [];
  let fid = folderId;
  for (let depth = 0; depth < 32 && fid > 0; depth++) {
    const f = s.folders.find((x) => x.id === fid);
    if (!f) break;
    if (f.shared) folders.push(f.shared);
    fid = f.parent_id;
  }
  folders.reverse();
  chain.push(...folders);
  if (!chain.length) return spec;
  // 认证与 Rust inherit::pick_auth 同规则：接口自身已配置则用接口的，否则就近取链上第一层已配置的统一认证
  let auth = spec.auth;
  if (!authConfigured(auth)) {
    for (let i = chain.length - 1; i >= 0; i--) {
      const cand = chain[i].auth;
      if (authConfigured(cand)) {
        auth = JSON.parse(JSON.stringify(cand)) as AuthConfig;
        break;
      }
    }
  }
  return {
    ...spec,
    headers: mergeSharedLayers(chain, "headers", spec.headers),
    query: mergeSharedLayers(chain, "query", spec.query),
    cookies: mergeSharedLayers(chain, "cookies", spec.cookies),
    auth,
  };
}

// ---------------------------------------------------------------- 初始数据

function defaultSettings(): AppSettings {
  return {
    verify_tls: true,
    follow_redirects: true,
    timeout_ms: 60000,
    history_limit: 500,
    active_env_id: 1,
    last_project_id: 1,
    global_vars: [kv("baseUrl", "https://api.example.com", true), kv("token", "demo-token", true)],
    agent: {
      base_url: "https://api.openai.com/v1",
      api_key: "",
      model: "gpt-4o-mini",
      max_steps: 8,
      reasoning_effort: "medium",
      context_tokens: 600000,
      confirm_writes: true,
    },
    mock_port: 3658,
    mcp_expose_secrets: false,
    settings_warning: "",
  };
}

function emptySpec(): RequestSpec {
  return {
    method: "GET",
    url: "",
    http_version: "http1.1",
    query: [],
    headers: [],
    cookies: [],
    auth: {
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
    },
    body_type: "none",
    body: "",
    form_data: [],
    urlencoded: [],
    pre_script: "",
    post_script: "",
    assertions: [],
  };
}

function seed() {
  const t0 = isoAt(300);
  const projects: Project[] = [
    { id: 1, name: "默认项目", description: "首次启动时自动创建，内置一组可直接运行的示例接口", shared: emptyShared(), created_at: t0, updated_at: t0 },
    { id: 2, name: "项目一", description: "演示多项目分层的第二个项目", shared: emptyShared(), created_at: t0, updated_at: isoAt(180) },
  ];
  const folders: Folder[] = [
    { id: 10, project_id: 1, parent_id: 0, name: "示例接口", sort_order: 0, shared: emptyShared(), created_at: t0, updated_at: t0 },
    { id: 11, project_id: 1, parent_id: 0, name: "用户中心", sort_order: 1, shared: emptyShared(), created_at: t0, updated_at: t0 },
    { id: 12, project_id: 1, parent_id: 11, name: "认证", sort_order: 0, shared: emptyShared(), created_at: t0, updated_at: t0 },
    { id: 21, project_id: 2, parent_id: 0, name: "订单管理", sort_order: 0, shared: emptyShared(), created_at: t0, updated_at: t0 },
  ];
  const examples: ExamplesInfo = { project_id: 1, folder_id: 10 };
  const api = (over: Partial<ApiDoc>): ApiDoc => ({
    ...emptySpec(),
    id: nextId(),
    project_id: 1,
    folder_id: 0,
    name: "未命名接口",
    description: "",
    status: "developing",
    sort_order: 0,
    created_at: t0,
    updated_at: t0,
    ...over,
  });
  const exampleDesc = "内置示例：启动 Mock 服务（默认端口 3658）后可直接发送，演示环境变量、断言与增删改查。";
  const apis: ApiDoc[] = [
    api({
      id: nextId(),
      folder_id: 12,
      name: "获取用户信息",
      method: "GET",
      url: "{{baseUrl}}/users/1",
      headers: [kv("Accept", "application/json", true)],
      assertions: [{ name: "状态码 200", source: "status_code", target: "", operator: "eq", value: "200", enabled: true }],
    }),
    api({
      id: nextId(),
      folder_id: 11,
      name: "创建用户",
      method: "POST",
      url: "{{baseUrl}}/users",
      body_type: "json",
      body: '{\n  "name": "张三",\n  "role": "admin"\n}',
      headers: [kv("Content-Type", "application/json", true)],
    }),
    api({ id: nextId(), name: "健康检查", method: "GET", url: "{{baseUrl}}/health" }),
    // 置顶「示例接口」分组下的 6 个示例接口（与桌面端首次建库种子一致）
    api({ folder_id: 10, name: "用户列表", description: exampleDesc, method: "GET", url: "{{baseUrl}}/api/users", sort_order: 0 }),
    api({ folder_id: 10, name: "用户详情", description: exampleDesc, method: "GET", url: "{{baseUrl}}/api/users/1", sort_order: 1 }),
    api({ folder_id: 10, name: "创建用户", description: exampleDesc, method: "POST", url: "{{baseUrl}}/api/users", body_type: "json", body: '{"name":"牛叔","role":"admin"}', sort_order: 2 }),
    api({ folder_id: 10, name: "更新用户", description: exampleDesc, method: "PUT", url: "{{baseUrl}}/api/users/1", body_type: "json", body: '{"name":"牛叔","role":"reviewer"}', sort_order: 3 }),
    api({ folder_id: 10, name: "删除用户", description: exampleDesc, method: "DELETE", url: "{{baseUrl}}/api/users/1", sort_order: 4 }),
    api({ folder_id: 10, name: "当前登录用户", description: exampleDesc, method: "GET", url: "{{baseUrl}}/api/me", headers: [kv("Authorization", "Bearer {{token}}", true)], sort_order: 5 }),
    // 第二个项目「项目一」下的接口
    api({ project_id: 2, folder_id: 21, name: "查询订单列表", method: "GET", url: "{{baseUrl}}/orders?page=1", sort_order: 0 }),
    api({ project_id: 2, folder_id: 21, name: "创建订单", method: "POST", url: "{{baseUrl}}/orders", body_type: "json", body: '{"sku":"A-001","count":1}', sort_order: 1 }),
    api({ project_id: 2, folder_id: 0, name: "订单服务健康检查", method: "GET", url: "{{baseUrl}}/orders/health", sort_order: 2 }),
  ];
  const environments: Environment[] = [
    {
      id: 1,
      name: "开发环境",
      vars: [kv("baseUrl", "https://dev.api.example.com", true), kv("userId", "1", true)],
      created_at: t0,
      updated_at: t0,
    },
    {
      id: 2,
      name: "生产环境",
      vars: [kv("baseUrl", "https://api.example.com", true), kv("userId", "1001", true)],
      created_at: t0,
      updated_at: t0,
    },
  ];
  const settings = defaultSettings();
  const history: HistoryItem[] = [
    {
      id: nextId(),
      project_id: 1,
      api_id: apis[2].id,
      name: "健康检查",
      method: "GET",
      url: "{{baseUrl}}/health",
      status: 200,
      duration_ms: 18,
      size_bytes: 96,
      created_at: "2026-12-30 23:52:10",
    },
    {
      id: nextId(),
      project_id: 1,
      api_id: apis[0].id,
      name: "获取用户信息",
      method: "GET",
      url: "{{baseUrl}}/users/1",
      status: 200,
      duration_ms: 42,
      size_bytes: 512,
      created_at: "2026-12-30 23:48:31",
    },
  ];
  const cases: TestCase[] = [
    {
      id: nextId(),
      project_id: 1,
      name: "获取用户信息返回 200",
      api_id: apis[0].id,
      env_id: 1,
      assertions: [{ name: "状态码 200", source: "status_code", target: "", operator: "eq", value: "200", enabled: true }],
      enabled: true,
      created_at: t0,
      updated_at: t0,
    },
  ];
  const suites: TestSuite[] = [{ id: nextId(), project_id: 1, name: "冒烟测试集", case_ids: [cases[0].id], created_at: t0, updated_at: t0 }];
  const flows: Flow[] = [
    {
      id: nextId(),
      project_id: 1,
      name: "登录后查用户",
      description: "两步串联示例",
      steps: [
        {
          id: "s1",
          name: "登录",
          api_id: apis[1].id,
          enabled: true,
          extract: [],
          assertions: [{ name: "状态码 200", source: "status_code", target: "", operator: "eq", value: "200", enabled: true }],
        },
        {
          id: "s2",
          name: "查询",
          api_id: apis[0].id,
          enabled: true,
          extract: [{ var_name: "uid", source: "jsonpath", expression: "$.id" }],
          assertions: [],
        },
      ],
      created_at: t0,
      updated_at: t0,
    },
  ];
  const mockRules: MockRule[] = [
    {
      id: nextId(),
      project_id: 1,
      name: "hello",
      method: "GET",
      path: "/api/hello",
      status_code: 200,
      headers: [kv("Content-Type", "application/json", true)],
      body: '{\n  "code": 0,\n  "message": "ok"\n}',
      delay_ms: 0,
      enabled: true,
      created_at: t0,
      updated_at: t0,
    },
  ];
  const mockStatus: MockStatus = { running: false, port: 3658, url: "", rule_count: mockRules.length, logs: [] };
  return { projects, folders, apis, examples, environments, settings, history, cases, suites, flows, mockRules, mockStatus };
}

// ---------------------------------------------------------------- 假请求执行

function evalAssertion(a: Assertion, status: number, body: string, headers: KV[]): TestResult {
  if (!a.enabled) return { name: a.name || "未命名断言", passed: true, message: "已跳过（未启用）" };
  const name = a.name || `${a.source} ${a.operator} ${a.value}`;
  let actual = "";
  let pass = false;
  if (a.source === "status_code") {
    actual = String(status);
    pass = a.operator === "eq" ? actual === a.value.trim() : a.operator === "neq" ? actual !== a.value.trim() : actual.includes(a.value.trim());
  } else if (a.source === "body") {
    actual = body;
    pass = a.operator === "contains" ? body.includes(a.value) : a.operator === "not_contains" ? !body.includes(a.value) : body === a.value;
  } else if (a.source === "header") {
    const h = headers.find((x) => x.key.toLowerCase() === (a.target || "").toLowerCase());
    actual = h?.value ?? "";
    pass = a.operator === "exists" ? !!h : actual === a.value;
  } else if (a.source === "jsonpath") {
    const key = (a.target || "").replace(/^\$\./, "");
    try {
      const obj = JSON.parse(body) as Record<string, unknown>;
      actual = String(obj[key] ?? "");
    } catch {
      actual = "";
    }
    pass = actual === a.value;
  } else {
    pass = true;
    actual = "n/a";
  }
  return { name, passed: pass, message: pass ? `断言通过（实际值 ${actual.slice(0, 60)}）` : `期望 ${a.value}，实际 ${actual.slice(0, 60)}`, expected: a.value, actual };
}

// 与 Rust http.rs 一致，把认证配置展开为实际发送的请求头 / 查询参数，仅用于 mock 中的「实际请求」回显
function applyMockAuth(spec: RequestSpec, url: string, headers: KV[]): string {
  const auth = spec.auth;
  if (!auth || !auth.auth_type || auth.auth_type === "none") return url;
  const addQuery = (name: string, value: string) => {
    const sep = url.includes("?") ? "&" : "?";
    url = `${url}${sep}${encodeURIComponent(name)}=${encodeURIComponent(value)}`;
  };
  if (auth.auth_type === "bearer") {
    headers.push(kv("Authorization", `Bearer ${auth.bearer_token}`));
  } else if (auth.auth_type === "basic") {
    headers.push(kv("Authorization", `Basic ${btoa(`${auth.basic_username}:${auth.basic_password}`)}`));
  } else if (auth.auth_type === "apikey") {
    if (auth.api_key_in === "query") addQuery(auth.api_key_name, auth.api_key_value);
    else headers.push(kv(auth.api_key_name, auth.api_key_value));
  } else if (auth.auth_type === "oauth2") {
    if (auth.oauth2_add_to === "query") addQuery(auth.oauth2_query_name || "access_token", auth.oauth2_token);
    else headers.push(kv("Authorization", `${auth.oauth2_header_prefix || "Bearer"} ${auth.oauth2_token}`.trim()));
  }
  return url;
}

function fakeOutcome(spec: RequestSpec, projectId: number, host: MockState): ExecuteOutcome {
  if (!spec.url.trim()) throw "请求 URL 不能为空";
  if (spec.url.includes("{{") && spec.url.includes("missing_var")) throw "存在未解析的变量：{{missing_var}}";
  const method = spec.method.toUpperCase();
  const id = nextId();
  const baseUrl = spec.url.replace(/\{\{\s*baseUrl\s*\}\}/g, "https://dev.api.example.com");
  const execHeaders: KV[] = spec.headers.map((h) => ({ ...h }));
  const execUrl = applyMockAuth(spec, baseUrl, execHeaders);
  const bodyObj = { code: 0, message: "ok", id, method, echo: spec.body.slice(0, 200) };
  const body = JSON.stringify(bodyObj, null, 2);
  const status = 200;
  const headers: KV[] = [
    kv("content-type", "application/json; charset=utf-8"),
    kv("x-mock-server", "apistudio-dev-mock"),
    kv("set-cookie", "sid=abc123; Path=/; HttpOnly"),
  ];
  const tests = spec.assertions.map((a) => evalAssertion(a, status, body, headers));
  const logs = ["[pre] 请求准备完成", `[post] 响应状态 ${status}`];
  if (spec.post_script.includes("throw")) {
    return {
      request: { method, url: execUrl, headers: execHeaders, body_preview: spec.body.slice(0, 500) },
      response: {
        status,
        status_text: "OK",
        headers,
        body,
        duration_ms: 12,
        size_bytes: body.length,
        truncated: false,
        content_kind: "json",
        http_version: spec.http_version === "http2" ? "HTTP/2" : "HTTP/1.1",
      },
      tests,
      logs,
      script_error: "Error: 后执行脚本抛出异常（mock）",
      env_updates: [],
      env_removals: [],
      variable_updates: [],
      global_updates: [],
      global_removals: [],
    };
  }
  const url = execUrl;
  host.history.unshift({
    id: nextId(),
    project_id: projectId,
    api_id: null,
    name: `${method} 请求`,
    method,
    url,
    status,
    duration_ms: 12 + (id % 20),
    size_bytes: body.length,
    created_at: nowIso(),
  });
  host.history = host.history.slice(0, host.settings.history_limit);
  return {
    request: { method, url, headers: execHeaders, body_preview: spec.body.slice(0, 500) },
    response: {
      status,
      status_text: "OK",
      headers,
      body,
      duration_ms: 12 + (id % 20),
      size_bytes: body.length,
      truncated: false,
      content_kind: "json",
      http_version: spec.http_version === "http2" ? "HTTP/2" : "HTTP/1.1",
    },
    tests,
    logs,
    env_updates: [],
    env_removals: [],
    variable_updates: [],
    global_updates: [],
    global_removals: [],
  };
}

function fakeCaseResult(c: TestCase, state: MockState): TestCaseResult {
  const api = state.apis.find((a) => a.id === c.api_id);
  if (!api) {
    return {
      case_id: c.id,
      name: c.name,
      api_id: c.api_id,
      api_name: "",
      method: "",
      url: "",
      passed: false,
      status: 0,
      duration_ms: 0,
      size_bytes: 0,
      results: [],
      error: "用例未绑定有效接口",
      body_preview: "",
    };
  }
  let outcome: ExecuteOutcome;
  try {
    outcome = fakeOutcome(api, api.project_id, state);
  } catch (e) {
    return {
      case_id: c.id,
      name: c.name,
      api_id: api.id,
      api_name: api.name,
      method: api.method,
      url: api.url,
      passed: false,
      status: 0,
      duration_ms: 0,
      size_bytes: 0,
      results: [],
      error: String(e),
      body_preview: "",
    };
  }
  const results = [...outcome.tests, ...c.assertions.map((a) => evalAssertion(a, outcome.response.status, outcome.response.body, outcome.response.headers))];
  const passed = results.every((r) => r.passed);
  return {
    case_id: c.id,
    name: c.name,
    api_id: api.id,
    api_name: api.name,
    method: api.method,
    url: api.url,
    passed,
    status: outcome.response.status,
    duration_ms: outcome.response.duration_ms,
    size_bytes: outcome.response.size_bytes,
    results,
    body_preview: outcome.response.body,
  };
}

function fakeFlowReport(f: Flow, state: MockState): FlowReport {
  const env = state.environments.find((e) => e.id === state.settings.active_env_id);
  const steps: FlowStepResult[] = [];
  let passed = 0;
  let failed = 0;
  for (const s of f.steps) {
    if (!s.enabled) continue;
    const api = state.apis.find((a) => a.id === s.api_id);
    if (!api) {
      failed++;
      steps.push({ step_id: s.id, name: s.name, api_id: s.api_id, api_name: "", method: "", url: "", passed: false, status: 0, duration_ms: 0, results: [], error: "步骤未绑定有效接口", extracted: [], body_preview: "" });
      continue;
    }
    const outcome = fakeOutcome(api, api.project_id, state);
    const results: TestResult[] = s.assertions.map((a) => evalAssertion(a, outcome.response.status, outcome.response.body, outcome.response.headers));
    const ok = results.every((r) => r.passed);
    if (ok) passed++;
    else failed++;
    const extracted: KV[] = s.extract
      .filter((r) => r.var_name.trim())
      .map((r) => ({ key: r.var_name, value: r.source === "jsonpath" ? "1000" : r.source === "status" ? String(outcome.response.status) : "extracted", enabled: true }));
    steps.push({
      step_id: s.id,
      name: s.name || api.name,
      api_id: api.id,
      api_name: api.name,
      method: api.method,
      url: api.url,
      passed: ok,
      status: outcome.response.status,
      duration_ms: outcome.response.duration_ms,
      results,
      extracted,
      body_preview: outcome.response.body,
    });
  }
  return {
    flow_id: f.id,
    flow_name: f.name,
    project_id: f.project_id,
    env_name: env?.name ?? "",
    total: passed + failed,
    passed,
    failed,
    duration_ms: 40,
    started_at: nowIso(),
    steps,
  };
}

// ---------------------------------------------------------------- 代码生成与 cURL

function generateFakeCode(spec: RequestSpec, language: string): string {
  const method = spec.method.toUpperCase();
  const url = spec.url || "https://api.example.com/";
  const headers = spec.headers.filter((h) => h.enabled && h.key.trim());
  const body = spec.body;
  switch (language) {
    case "curl":
      return [
        `curl -X ${method} '${url}' \\`,
        ...headers.map((h) => `  -H '${h.key}: ${h.value}' \\`),
        ...(body ? [`  -d '${body.replace(/'/g, "'\\''")}'`] : []),
      ].join("\n");
    case "fetch":
      return `const res = await fetch(${JSON.stringify(url)}, {\n  method: ${JSON.stringify(method)},\n  headers: ${JSON.stringify(Object.fromEntries(headers.map((h) => [h.key, h.value])))},${body ? `\n  body: ${JSON.stringify(body)},` : ""}\n});\nconst data = await res.json();`;
    case "axios":
      return `import axios from "axios";\n\nconst { data } = await axios.${method.toLowerCase()}(${JSON.stringify(url)}, ${body ? JSON.stringify(body) : "undefined"}, {\n  headers: ${JSON.stringify(Object.fromEntries(headers.map((h) => [h.key, h.value])))}\n});`;
    case "python":
      return `import requests\n\nresp = requests.${method.toLowerCase()}(${JSON.stringify(url)}, headers=${JSON.stringify(Object.fromEntries(headers.map((h) => [h.key, h.value])))})${body ? `\n# body: ${body.slice(0, 80)}` : ""}\nprint(resp.status_code, resp.text)`;
    case "rust":
      return `let client = reqwest::Client::new();\nlet resp = client.${method.toLowerCase()}(${JSON.stringify(url)})${body ? `.body(r#"${body}"#)` : ""}\n    .send()\n    .await?;`;
    case "go":
      return `req, _ := http.NewRequest("${method}", ${JSON.stringify(url)}, nil)\n// headers: ${headers.length}`;
    case "http": {
      let host = "api.example.com";
      let path = "/";
      try {
        const u = new URL(url);
        host = u.host;
        path = `${u.pathname}${u.search}`;
      } catch {
        /* 非法 URL 按默认主机展示 */
      }
      return [`${method} ${path} HTTP/1.1`, `Host: ${host}`, ...headers.map((h) => `${h.key}: ${h.value}`), ...(body ? [`Content-Length: ${body.length}`, "", body] : [])].join("\n");
    }
    case "java_http":
      return `import java.net.URI;\nimport java.net.http.HttpClient;\nimport java.net.http.HttpRequest;\nimport java.net.http.HttpResponse;\n\npublic class Main {\n    public static void main(String[] args) throws Exception {\n        HttpClient client = HttpClient.newHttpClient();\n        HttpRequest request = HttpRequest.newBuilder()\n                .uri(URI.create(${JSON.stringify(url)}))\n${headers.map((h) => `                .header(${JSON.stringify(h.key)}, ${JSON.stringify(h.value)})\n`).join("")}                .method(${JSON.stringify(method)}, HttpRequest.BodyPublishers.${body ? `ofString(${JSON.stringify(body)})` : "noBody()"})\n                .build();\n        HttpResponse<String> response = client.send(request, HttpResponse.BodyHandlers.ofString());\n        System.out.println(response.statusCode());\n        System.out.println(response.body());\n    }\n}`;
    case "java_okhttp":
      return `import okhttp3.*;\n\npublic class Main {\n    public static void main(String[] args) throws Exception {\n        OkHttpClient client = new OkHttpClient();\n        Request request = new Request.Builder()\n                .url(${JSON.stringify(url)})\n${headers.map((h) => `                .header(${JSON.stringify(h.key)}, ${JSON.stringify(h.value)})\n`).join("")}                .${body ? `method(${JSON.stringify(method)}, RequestBody.create(${JSON.stringify(body)}, null))` : method === "GET" ? "get()" : `method(${JSON.stringify(method)}, RequestBody.create(new byte[0], null))`}\n                .build();\n        try (Response response = client.newCall(request).execute()) {\n            System.out.println(response.code());\n            System.out.println(response.body() != null ? response.body().string() : "");\n        }\n    }\n}`;
    case "kotlin":
      return `val client = OkHttpClient()\nval request = Request.Builder()\n    .url(${JSON.stringify(url)})\n${headers.map((h) => `    .header(${JSON.stringify(h.key)}, ${JSON.stringify(h.value)})\n`).join("")}${body ? `    .method(${JSON.stringify(method)}, ${JSON.stringify(body)}.toRequestBody("application/json".toMediaType()))\n` : method === "GET" ? "    .get()\n" : `    .method(${JSON.stringify(method)}, ByteArray(0).toRequestBody(null))\n`}    .build()\nclient.newCall(request).execute().use { response ->\n    println(response.code)\n    println(response.body?.string())\n}`;
    case "csharp":
      return `using var client = new HttpClient();\nvar request = new HttpRequestMessage(HttpMethod.Parse(${JSON.stringify(method)}), ${JSON.stringify(url)});\n${body ? `request.Content = new StringContent(${JSON.stringify(body)}, Encoding.UTF8);\n` : ""}${headers.map((h) => `request.Headers.TryAddWithoutValidation(${JSON.stringify(h.key)}, ${JSON.stringify(h.value)});\n`).join("")}var response = await client.SendAsync(request);\nConsole.WriteLine((int)response.StatusCode);\nConsole.WriteLine(await response.Content.ReadAsStringAsync());`;
    case "php":
      return `<?php\n$ch = curl_init();\ncurl_setopt_array($ch, [\n    CURLOPT_URL => ${JSON.stringify(url)},\n    CURLOPT_CUSTOMREQUEST => '${method}',\n${headers.length ? `    CURLOPT_HTTPHEADER => [\n${headers.map((h) => `        '${h.key}: ${h.value}',\n`).join("")}    ],\n` : ""}${body ? `    CURLOPT_POSTFIELDS => '${body}',\n` : ""}    CURLOPT_RETURNTRANSFER => true,\n]);\necho curl_exec($ch);\ncurl_close($ch);`;
    case "ruby":
      return `require "net/http"\nrequire "uri"\n\nuri = URI(${JSON.stringify(url)})\nrequest = Net::HTTP::${method === "POST" ? "Post" : method === "PUT" ? "Put" : method === "DELETE" ? "Delete" : method === "PATCH" ? "Patch" : "Get"}.new(uri)\n${headers.map((h) => `request[${JSON.stringify(h.key)}] = ${JSON.stringify(h.value)}\n`).join("")}${body ? `request.body = ${JSON.stringify(body)}\n` : ""}response = Net::HTTP.start(uri.hostname, uri.port, use_ssl: uri.scheme == "https") { |http| http.request(request) }\nputs response.code\nputs response.body`;
    case "swift":
      return `var request = URLRequest(url: URL(string: ${JSON.stringify(url)})!)\nrequest.httpMethod = ${JSON.stringify(method)}\n${headers.map((h) => `request.setValue(${JSON.stringify(h.value)}, forHTTPHeaderField: ${JSON.stringify(h.key)})\n`).join("")}${body ? `request.httpBody = ${JSON.stringify(body)}.data(using: .utf8)\n` : ""}let task = URLSession.shared.dataTask(with: request) { data, response, error in\n    if let data = data, let text = String(data: data, encoding: .utf8) { print(text) }\n}\ntask.resume()`;
    case "dart":
      return `import 'package:http/http.dart' as http;\n\nFuture<void> main() async {\n  final response = await http.${method.toLowerCase()}(\n    Uri.parse(${JSON.stringify(url)}),\n${headers.length ? `    headers: {\n${headers.map((h) => `      ${JSON.stringify(h.key)}: ${JSON.stringify(h.value)},\n`).join("")}    },\n` : ""}${body ? `    body: ${JSON.stringify(body)},\n` : ""}  );\n  print(response.statusCode);\n  print(response.body);\n}`;
    case "win_shell":
      return `$headers = @{\n${headers.map((h) => `    '${h.key}' = '${h.value}'\n`).join("")}}\n$response = Invoke-RestMethod -Method '${method}' -Uri '${url}' -Headers $headers${body ? ` -Body '${body}'` : ""}\n$response | ConvertTo-Json -Depth 10`;
    default:
      return `req, _ := http.NewRequest("${method}", ${JSON.stringify(url)}, nil)\n// headers: ${headers.length}`;
  }
}

function parseFakeCurl(command: string): RequestSpec {
  const spec = emptySpec();
  const text = command.trim();
  if (!text.toLowerCase().startsWith("curl")) throw "命令必须以 curl 开头";
  const urlMatch = text.match(/curl\s+(?:-X\s+\w+\s+)?['"]?(https?:\/\/[^\s'"]+)['"]?/);
  spec.url = urlMatch?.[1] ?? "";
  const methodMatch = text.match(/-X\s+([A-Z]+)/);
  spec.method = methodMatch?.[1] ?? (/--data|-d\s/.test(text) ? "POST" : "GET");
  for (const m of text.matchAll(/-H\s+['"]([^:'"]+):\s*([^'"]*)['"]/g)) {
    spec.headers.push(kv(m[1].trim(), m[2].trim(), true));
  }
  const dataMatch = text.match(/(?:-d|--data)\s+['"]([^'"]+)['"]/);
  if (dataMatch) {
    spec.body = dataMatch[1];
    spec.body_type = "json";
  }
  return spec;
}

// ---------------------------------------------------------------- 状态容器

interface MockState {
  projects: Project[];
  folders: Folder[];
  apis: ApiDoc[];
  examples: ExamplesInfo | null;
  environments: Environment[];
  settings: AppSettings;
  history: HistoryItem[];
  cases: TestCase[];
  suites: TestSuite[];
  flows: Flow[];
  mockRules: MockRule[];
  mockStatus: MockStatus;
}

let state: MockState = { ...seed() };
let handlers = new Map<string, (event: { event: string; id: number; payload: unknown }) => void>();
let updateConfig: UpdateConfig = { auto_check: true, auto_download: true };
let closeAction: CloseAction = "ask";
const MOCK_TRASH_SEED: TrashItem[] = [
  {
    id: 9001,
    project_id: 1,
    folder_id: 12,
    folder_name: "认证",
    name: "旧版登录接口",
    method: "POST",
    url: "{{baseUrl}}/auth/legacy-login",
    deleted_at: "2026-12-20 10:12:00",
    remaining_days: 80,
  },
];
let mockTrash: TrashItem[] = MOCK_TRASH_SEED.map((x) => ({ ...x }));
const MOCK_WORKSPACE_SEED: Workspace[] = [
  {
    id: 1,
    uid: "ws-mock-0001",
    name: "示例工作区",
    path: "C:\\Apps\\qingqiuhu-apistudio\\workspace",
    remote_url: "https://example.com/apistudio-workspace.git",
    branch: "main",
    active_env_uid: "env-mock-0001",
    collab: true,
    last_index_at: "2026-12-30 23:00:00",
    created_at: "2026-12-01 09:00:00",
  },
];
let mockWorkspaces: Workspace[] = MOCK_WORKSPACE_SEED.map((w) => ({ ...w }));
let mockWorkspaceSeq = 1;
const mockUpdateStatus = (): UpdateStatus => ({
  phase: "up_to_date",
  current_version: "0.5.0-dev",
  version: null,
  notes: null,
  published_at: null,
  downloaded: 0,
  total: null,
  last_check: new Date().toISOString(),
  next_check: null,
  error: null,
});

function resetState() {
  state = { ...seed() };
  mockTrash = MOCK_TRASH_SEED.map((x) => ({ ...x }));
  mockWorkspaces = MOCK_WORKSPACE_SEED.map((w) => ({ ...w }));
  mockWorkspaceSeq = 1;
  handlers = new Map();
}

function eventOf(args: Args): string | null {
  const eventName = String(args.event ?? "");
  const handlerId = args.handler;
  if (!eventName || handlerId === undefined) return null;
  return `${eventName}:${handlerId}`;
}

function emit(eventName: string, payload: unknown) {
  for (const [key, fn] of handlers) {
    if (key.startsWith(`${eventName}:`)) fn({ event: eventName, id: 1, payload });
  }
}

// ---------------------------------------------------------------- 命令分发

async function handle(cmd: string, args: Args): Promise<unknown> {
  const s = state;
  switch (cmd) {
    // ---- 事件插件
    case "plugin:event|listen": {
      const key = eventOf(args);
      if (key) handlers.set(key, callbackMap.get(args.handler as number) ?? (() => {}));
      return 1;
    }
    case "plugin:event|unlisten": {
      // 同一事件可能有多个监听（agent:event、update-status），退订时只移除该事件的全部处理器
      const prefix = `${String(args.event ?? "")}:`;
      for (const key of [...handlers.keys()]) {
        if (key.startsWith(prefix)) handlers.delete(key);
      }
      return null;
    }

    // ---- 信息与设置
    case "get_app_info": {
      const info: AppInfo = {
        version: "0.4.0-dev",
        db_path: "C:\\Users\\mock\\AppData\\Roaming\\com.qingqiuhu.apistudio\\qingqiuhu-apistudio.db",
        data_dir: "C:\\Users\\mock\\AppData\\Roaming\\com.qingqiuhu.apistudio",
        log_dir: "C:\\Users\\mock\\AppData\\Roaming\\com.qingqiuhu.apistudio\\logs",
        transport: "stdio",
        mock_port: 3658,
        mcp_example: { mcpServers: { "qingqiuhu-apistudio": { command: "qingqiuhu-apistudio.exe", args: ["--mcp"] } } },
        mcp_example_standalone: { mcpServers: { "qingqiuhu-apistudio": { command: "apistudio-mcp.exe" } } },
      };
      return info;
    }
    case "get_settings":
      return JSON.parse(JSON.stringify(s.settings));
    case "save_settings": {
      const next = args.settings as AppSettings;
      s.settings = { ...s.settings, ...next };
      return JSON.parse(JSON.stringify(s.settings));
    }
    case "secret_status":
      return { backend: "浏览器预览（无系统密钥）", key_ready: false };
    case "clear_workspace_secrets":
      return 0;
    case "reset_keystore":
      return null;
    case "test_agent_connection": {
      const cfg = args.cfg as AppSettings["agent"];
      if (!cfg.base_url.trim()) throw "Base URL 不能为空";
      if (cfg.base_url.includes("invalid")) throw "连接失败：无法解析域名（mock）";
      return `连接成功（mock）：${cfg.base_url}，模型 ${cfg.model}`;
    }
    case "list_agent_models": {
      const cfg = args.cfg as AppSettings["agent"];
      if (!cfg.base_url.trim()) throw "请先填写 Base URL";
      if (!cfg.api_key.trim() && !/localhost|127\.0\.0\.1/.test(cfg.base_url)) throw "请先填写 API Key";
      if (cfg.base_url.includes("invalid")) throw "获取模型列表失败：无法解析域名（mock）";
      return ["deepseek-chat", "deepseek-reasoner", "glm-4.6", "kimi-k2", "qwen3-max"];
    }

    // ---- 项目 / 目录 / 接口
    case "examples_info": {
      const ex = s.examples;
      if (!ex) return null;
      const alive = s.projects.some((p) => p.id === ex.project_id) && s.folders.some((f) => f.id === ex.folder_id);
      return alive ? JSON.parse(JSON.stringify(ex)) : null;
    }
    case "list_projects":
      return JSON.parse(JSON.stringify(s.projects));
    case "save_project": {
      const p = args.project as Project;
      if (!p.name?.trim()) throw "项目名称不能为空";
      if (p.id) {
        const idx = s.projects.findIndex((x) => x.id === p.id);
        if (idx < 0) throw "项目不存在";
        s.projects[idx] = { ...s.projects[idx], ...p, updated_at: nowIso() };
        return JSON.parse(JSON.stringify(s.projects[idx]));
      }
      const created: Project = { ...p, id: nextId(), created_at: nowIso(), updated_at: nowIso() };
      s.projects.push(created);
      return JSON.parse(JSON.stringify(created));
    }
    case "delete_project": {
      const id = Number(args.id);
      s.projects = s.projects.filter((p) => p.id !== id);
      const folderIds = s.folders.filter((f) => f.project_id === id).map((f) => f.id);
      s.folders = s.folders.filter((f) => f.project_id !== id);
      s.apis = s.apis.filter((a) => a.project_id !== id);
      s.mockRules = s.mockRules.filter((r) => r.project_id !== id);
      s.cases = s.cases.filter((c) => c.project_id !== id);
      s.suites = s.suites.filter((c) => c.project_id !== id);
      s.flows = s.flows.filter((c) => c.project_id !== id);
      if (s.examples?.project_id === id) s.examples = null;
      void folderIds;
      return null;
    }
    case "list_folders":
      return JSON.parse(JSON.stringify(s.folders.filter((f) => f.project_id === Number(args.project_id))));
    case "save_folder": {
      const f = args.folder as Folder;
      if (!f.name?.trim()) throw "目录名称不能为空";
      if (f.id) {
        const idx = s.folders.findIndex((x) => x.id === f.id);
        if (idx < 0) throw "目录不存在";
        s.folders[idx] = { ...s.folders[idx], ...f, updated_at: nowIso() };
        return JSON.parse(JSON.stringify(s.folders[idx]));
      }
      const created: Folder = { ...f, id: nextId(), created_at: nowIso(), updated_at: nowIso() };
      s.folders.push(created);
      return JSON.parse(JSON.stringify(created));
    }
    case "set_project_shared": {
      const id = Number(args.id);
      const project = s.projects.find((x) => x.id === id);
      if (!project) throw "项目不存在";
      project.shared = JSON.parse(JSON.stringify(args.shared));
      project.updated_at = nowIso();
      return JSON.parse(JSON.stringify(project));
    }
    case "set_folder_shared": {
      const id = Number(args.id);
      const folder = s.folders.find((x) => x.id === id);
      if (!folder) throw "目录不存在";
      folder.shared = JSON.parse(JSON.stringify(args.shared));
      folder.updated_at = nowIso();
      return JSON.parse(JSON.stringify(folder));
    }
    case "move_folder": {
      const id = Number(args.id);
      const pid = Number(args.project_id);
      const parentId = Number(args.parent_id);
      const root = s.folders.find((f) => f.id === id);
      if (!root) throw "目录不存在";
      const ids = [id];
      for (let i = 0; i < ids.length; i++) for (const f of s.folders) if (f.parent_id === ids[i]) ids.push(f.id);
      if (parentId && ids.includes(parentId)) throw "不能把目录移动到其自身或子目录下";
      root.parent_id = parentId;
      for (const f of s.folders) if (ids.includes(f.id)) f.project_id = pid;
      for (const a of s.apis) if (ids.includes(a.folder_id)) a.project_id = pid;
      return null;
    }
    case "delete_folder": {
      const root = Number(args.id);
      const ids = [root];
      for (let i = 0; i < ids.length; i++) for (const f of s.folders) if (f.parent_id === ids[i]) ids.push(f.id);
      for (const a of s.apis.filter((x) => ids.includes(x.folder_id))) {
        mockTrash.unshift({
          id: a.id,
          project_id: a.project_id,
          folder_id: a.folder_id,
          folder_name: "",
          name: a.name,
          method: a.method,
          url: a.url,
          deleted_at: nowIso().replace("T", " ").slice(0, 19),
          remaining_days: 90,
        });
      }
      s.folders = s.folders.filter((f) => !ids.includes(f.id));
      s.apis = s.apis.filter((a) => !ids.includes(a.folder_id));
      if (s.examples && ids.includes(s.examples.folder_id)) s.examples = null;
      return null;
    }
    case "list_apis":
      return JSON.parse(JSON.stringify(s.apis.filter((a) => a.project_id === Number(args.project_id))));
    case "global_search": {
      // 浏览器预览版简化实现：在内存项目 / 目录 / 接口上做多关键字包含匹配
      const kw = String(args.keyword ?? "").trim().toLowerCase();
      const status = String(args.status ?? "");
      const empty = { projects: [], folders: [], apis: [], totals: { projects: 0, folders: 0, apis: 0 } };
      if (!kw) return empty;
      const tokens = kw.split(/\s+/).filter(Boolean);
      const hit = (hay: string) => tokens.every((tk) => hay.toLowerCase().includes(tk));
      const folderPath = (id: number) => {
        const names: string[] = [];
        let cur = id ? s.folders.find((f) => f.id === id) : undefined;
        for (let depth = 0; cur && depth < 32; depth += 1) {
          names.unshift(cur.name);
          const pid = cur.parent_id;
          cur = pid ? s.folders.find((f) => f.id === pid) : undefined;
        }
        return names.join(" / ");
      };
      const ancestorIds = (parentId: number) => {
        const ids: number[] = [];
        let cur = parentId ? s.folders.find((f) => f.id === parentId) : undefined;
        for (let depth = 0; cur && depth < 32; depth += 1) {
          ids.unshift(cur.id);
          const pid = cur.parent_id;
          cur = pid ? s.folders.find((f) => f.id === pid) : undefined;
        }
        return ids;
      };
      const projectName = (id: number) => s.projects.find((p) => p.id === id)?.name ?? "";
      const projects = s.projects.filter((p) => hit(`${p.name} ${p.description}`));
      const folders = s.folders
        .map((f) => ({ f, path: folderPath(f.id) }))
        .filter(({ path }) => hit(path))
        .map(({ f, path }) => ({
          id: f.id,
          project_id: f.project_id,
          project_name: projectName(f.project_id),
          parent_id: f.parent_id,
          name: f.name,
          path,
          ancestor_ids: ancestorIds(f.parent_id),
        }));
      const apis = s.apis
        .filter((a) => !status || a.status === status)
        .map((a) => ({ a, pname: projectName(a.project_id), fpath: folderPath(a.folder_id) }))
        .filter(({ a, pname, fpath }) => hit(`${a.name} ${a.url} ${a.description} ${a.method} ${pname} ${fpath}`))
        .map(({ a, pname, fpath }) => ({
          id: a.id,
          project_id: a.project_id,
          project_name: pname,
          folder_id: a.folder_id,
          folder_path: fpath,
          name: a.name,
          method: (a.method || "GET").toUpperCase(),
          url: a.url,
          description: a.description,
          status: a.status,
        }));
      return {
        projects: projects.map((p) => ({ id: p.id, name: p.name, description: p.description, updated_at: p.updated_at })),
        folders,
        apis,
        totals: { projects: projects.length, folders: folders.length, apis: apis.length },
      };
    }
    case "get_api":
      return JSON.parse(JSON.stringify(s.apis.find((a) => a.id === Number(args.id)) ?? null));
    case "save_api": {
      const a = args.api as ApiDoc;
      if (!a.url?.trim()) throw "接口 URL 不能为空";
      const clean: ApiDoc = { ...a, name: a.name?.trim() || "未命名接口", status: a.status?.trim() || "developing" };
      if (clean.id) {
        const idx = s.apis.findIndex((x) => x.id === clean.id);
        if (idx < 0) throw "接口不存在";
        s.apis[idx] = { ...s.apis[idx], ...clean, updated_at: nowIso() };
        return JSON.parse(JSON.stringify(s.apis[idx]));
      }
      const created: ApiDoc = { ...clean, id: nextId(), created_at: nowIso(), updated_at: nowIso() };
      s.apis.push(created);
      return JSON.parse(JSON.stringify(created));
    }
    case "delete_api": {
      const id = Number(args.id);
      const idx = s.apis.findIndex((a) => a.id === id);
      if (idx >= 0) {
        const [a] = s.apis.splice(idx, 1);
        mockTrash.unshift({
          id: a.id,
          project_id: a.project_id,
          folder_id: a.folder_id,
          folder_name: s.folders.find((f) => f.id === a.folder_id)?.name ?? "",
          name: a.name,
          method: a.method,
          url: a.url,
          deleted_at: nowIso().replace("T", " ").slice(0, 19),
          remaining_days: 90,
        });
      }
      return null;
    }
    case "list_trash": {
      const pid = Number(args.project_id);
      return JSON.parse(JSON.stringify(mockTrash.filter((t) => !pid || t.project_id === pid)));
    }
    case "restore_api": {
      const id = Number(args.id);
      const idx = mockTrash.findIndex((t) => t.id === id);
      if (idx >= 0) {
        const [t] = mockTrash.splice(idx, 1);
        const folderOk = s.folders.some((f) => f.id === t.folder_id);
        s.apis.push({
          ...emptySpec(),
          id: t.id,
          project_id: t.project_id,
          folder_id: folderOk ? t.folder_id : 0,
          name: t.name,
          status: "developing",
          method: t.method,
          url: t.url,
          created_at: nowIso(),
          updated_at: nowIso(),
        } as ApiDoc);
      }
      return null;
    }
    case "purge_api": {
      mockTrash = mockTrash.filter((t) => t.id !== Number(args.id));
      return null;
    }
    case "empty_trash": {
      const pid = Number(args.project_id);
      const before = mockTrash.length;
      mockTrash = mockTrash.filter((t) => pid !== 0 && t.project_id !== pid);
      return before - mockTrash.length;
    }

    // ---- 环境
    case "list_environments":
      return JSON.parse(JSON.stringify(s.environments));
    case "save_environment": {
      const e = args.env as Environment;
      if (!e.name?.trim()) throw "环境名称不能为空";
      if (e.id) {
        const idx = s.environments.findIndex((x) => x.id === e.id);
        if (idx < 0) throw "环境不存在";
        s.environments[idx] = { ...s.environments[idx], ...e, updated_at: nowIso() };
        return JSON.parse(JSON.stringify(s.environments[idx]));
      }
      const created: Environment = { ...e, id: nextId(), created_at: nowIso(), updated_at: nowIso() };
      s.environments.push(created);
      return JSON.parse(JSON.stringify(created));
    }
    case "delete_environment": {
      if (s.environments.length <= 1) throw "至少保留一个环境";
      s.environments = s.environments.filter((e) => e.id !== Number(args.id));
      return null;
    }

    // ---- 请求与历史
    case "send_request": {
      const payload = args.payload as { api_id: number | null; project_id: number; spec: RequestSpec; env_id: number; save_history?: boolean };
      void payload.save_history;
      const api = payload.api_id ? s.apis.find((a) => a.id === payload.api_id) : undefined;
      const spec = mockEffectiveSpec(s, api?.project_id ?? payload.project_id, api?.folder_id ?? 0, payload.spec);
      return fakeOutcome(spec, payload.project_id, s);
    }
    case "download_response": {
      const payload = args.payload as { api_id?: number | null; project_id: number; spec: RequestSpec };
      const api = payload.api_id ? s.apis.find((a) => a.id === payload.api_id) : undefined;
      const eff = mockEffectiveSpec(s, api?.project_id ?? Number(payload.project_id ?? 1), api?.folder_id ?? 0, payload.spec);
      const out = fakeOutcome(eff, Number(payload.project_id ?? 1), s);
      const name = "mock-download.json";
      return {
        path: `C:\\Users\\mock\\Downloads\\${name}`,
        file_name: name,
        size_bytes: out.response.size_bytes,
        status: out.response.status,
        url: out.request.url,
        http_version: out.response.http_version,
      };
    }
    case "list_history": {
      const limit = args.limit ? Number(args.limit) : 200;
      return JSON.parse(JSON.stringify(s.history.slice(0, limit)));
    }
    case "clear_history":
      s.history = [];
      return null;

    // ---- 自动化测试
    case "list_test_cases":
      return JSON.parse(JSON.stringify(s.cases.filter((c) => c.project_id === Number(args.project_id))));
    case "save_test_case": {
      const c = args.case as TestCase;
      if (!c.name?.trim()) throw "用例名称不能为空";
      if (c.id) {
        const idx = s.cases.findIndex((x) => x.id === c.id);
        if (idx < 0) throw "用例不存在";
        s.cases[idx] = { ...s.cases[idx], ...c, updated_at: nowIso() };
        return JSON.parse(JSON.stringify(s.cases[idx]));
      }
      const created: TestCase = { ...c, id: nextId(), created_at: nowIso(), updated_at: nowIso() };
      s.cases.push(created);
      return JSON.parse(JSON.stringify(created));
    }
    case "delete_test_case": {
      s.cases = s.cases.filter((c) => c.id !== Number(args.id));
      s.suites.forEach((x) => (x.case_ids = x.case_ids.filter((id) => id !== Number(args.id))));
      return null;
    }
    case "list_test_suites":
      return JSON.parse(JSON.stringify(s.suites.filter((c) => c.project_id === Number(args.project_id))));
    case "save_test_suite": {
      const c = args.suite as TestSuite;
      if (!c.name?.trim()) throw "测试集名称不能为空";
      if (c.id) {
        const idx = s.suites.findIndex((x) => x.id === c.id);
        if (idx < 0) throw "测试集不存在";
        s.suites[idx] = { ...s.suites[idx], ...c, updated_at: nowIso() };
        return JSON.parse(JSON.stringify(s.suites[idx]));
      }
      const created: TestSuite = { ...c, id: nextId(), created_at: nowIso(), updated_at: nowIso() };
      s.suites.push(created);
      return JSON.parse(JSON.stringify(created));
    }
    case "delete_test_suite":
      s.suites = s.suites.filter((c) => c.id !== Number(args.id));
      return null;
    case "run_test_case": {
      const c = s.cases.find((x) => x.id === Number(args.case_id));
      if (!c) throw "测试用例不存在";
      return fakeCaseResult(c, s);
    }
    case "run_test_suite": {
      const suite = s.suites.find((x) => x.id === Number(args.suite_id));
      if (!suite) throw "测试集不存在";
      const env = s.environments.find((e) => e.id === s.settings.active_env_id);
      const results = suite.case_ids
        .map((id) => s.cases.find((c) => c.id === id))
        .filter((c): c is TestCase => !!c && c.enabled)
        .map((c) => fakeCaseResult(c, s));
      const passed = results.filter((r) => r.passed).length;
      const report: SuiteReport = {
        suite_id: suite.id,
        suite_name: suite.name,
        project_id: suite.project_id,
        env_name: env?.name ?? "",
        total: results.length,
        passed,
        failed: results.length - passed,
        duration_ms: results.reduce((a, b) => a + b.duration_ms, 0),
        started_at: nowIso(),
        cases: results,
      };
      return report;
    }

    // ---- 流程测试
    case "list_flows":
      return JSON.parse(JSON.stringify(s.flows.filter((c) => c.project_id === Number(args.project_id))));
    case "save_flow": {
      const f = args.flow as Flow;
      if (!f.name?.trim()) throw "流程名称不能为空";
      if (f.id) {
        const idx = s.flows.findIndex((x) => x.id === f.id);
        if (idx < 0) throw "流程不存在";
        s.flows[idx] = { ...s.flows[idx], ...f, updated_at: nowIso() };
        return JSON.parse(JSON.stringify(s.flows[idx]));
      }
      const created: Flow = { ...f, id: nextId(), created_at: nowIso(), updated_at: nowIso() };
      s.flows.push(created);
      return JSON.parse(JSON.stringify(created));
    }
    case "delete_flow":
      s.flows = s.flows.filter((c) => c.id !== Number(args.id));
      return null;
    case "run_flow": {
      const f = s.flows.find((x) => x.id === Number(args.flow_id));
      if (!f) throw "流程不存在";
      return fakeFlowReport(f, s);
    }

    // ---- Mock
    case "list_mock_rules":
      return JSON.parse(JSON.stringify(s.mockRules.filter((r) => r.project_id === Number(args.project_id))));
    case "save_mock_rule": {
      const r = args.rule as MockRule;
      if (!r.path?.trim()) throw "路径不能为空";
      if (r.id) {
        const idx = s.mockRules.findIndex((x) => x.id === r.id);
        if (idx < 0) throw "规则不存在";
        s.mockRules[idx] = { ...s.mockRules[idx], ...r, updated_at: nowIso() };
        s.mockStatus.rule_count = s.mockRules.length;
        return JSON.parse(JSON.stringify(s.mockRules[idx]));
      }
      const created: MockRule = { ...r, id: nextId(), created_at: nowIso(), updated_at: nowIso() };
      s.mockRules.push(created);
      s.mockStatus.rule_count = s.mockRules.length;
      return JSON.parse(JSON.stringify(created));
    }
    case "delete_mock_rule": {
      s.mockRules = s.mockRules.filter((r) => r.id !== Number(args.id));
      s.mockStatus.rule_count = s.mockRules.filter((r) => r.enabled).length;
      return null;
    }
    case "mock_status":
      return JSON.parse(JSON.stringify(s.mockStatus));
    case "mock_start": {
      const port = Number(args.port ?? s.settings.mock_port ?? 3658);
      if (!(port >= 1024 && port <= 65535)) throw "端口必须在 1024-65535 之间";
      s.mockStatus = {
        running: true,
        port,
        url: `http://127.0.0.1:${port}`,
        rule_count: s.mockRules.filter((r) => r.enabled).length,
        logs: s.mockStatus.logs,
      };
      return JSON.parse(JSON.stringify(s.mockStatus));
    }
    case "mock_stop": {
      s.mockStatus = { ...s.mockStatus, running: false, url: "" };
      return JSON.parse(JSON.stringify(s.mockStatus));
    }

    // ---- 导入导出 / 代码生成
    case "import_collection": {
      const content = String(args.content ?? "");
      const format = String(args.format ?? "auto");
      let parsed: Args;
      try {
        parsed = JSON.parse(content) as Args;
      } catch {
        throw "内容不是合法 JSON";
      }
      if (format === "auto" && !parsed.openapi && !parsed.swagger && parsed.format !== "qingqiuhu-apistudio" && !parsed.item) {
        throw "无法识别导入格式，请确认是 Apistudio 导出、Postman Collection v2.1 或 OpenAPI/Swagger JSON";
      }
      const pid = nextId();
      const project: Project = { id: pid, name: parsed.info?.name || `导入项目 ${pid}`, description: "", created_at: nowIso(), updated_at: nowIso() };
      s.projects.push(project);
      let apiCount = 0;
      let folderCount = 0;
      const pushDoc = (over: Partial<ApiDoc>) => {
        s.apis.push({ ...emptySpec(), status: "developing", id: nextId(), project_id: pid, folder_id: 0, name: "未命名接口", description: "", sort_order: 0, created_at: nowIso(), updated_at: nowIso(), ...over });
        apiCount++;
      };
      if (parsed.format === "qingqiuhu-apistudio" && Array.isArray(parsed.apis)) {
        for (const a of parsed.apis as ApiDoc[]) {
          pushDoc({ ...a, id: nextId(), project_id: pid, folder_id: 0 });
        }
        folderCount = Array.isArray(parsed.folders) ? parsed.folders.length : 0;
      } else if (Array.isArray(parsed.item)) {
        for (const item of parsed.item as Args[]) {
          pushDoc({ ...(item.request ? { method: String(item.request.method ?? "GET").toUpperCase(), url: String(item.request.url?.raw ?? item.request.url ?? "") } : {}), name: String(item.name ?? "未命名接口") });
        }
      } else {
        const paths = (parsed.paths ?? {}) as Args;
        for (const p of Object.keys(paths)) {
          for (const m of Object.keys(paths[p] as Args)) {
            pushDoc({ name: `${m.toUpperCase()} ${p}`, method: m.toUpperCase(), url: p });
          }
        }
      }
      const summary: ImportSummary = { format: format === "auto" ? "apistudio" : format, project_id: pid, api_count: apiCount, folder_count: folderCount, env_count: 0, warnings: [] };
      return summary;
    }
    case "export_project": {
      const id = Number(args.project_id);
      const project = s.projects.find((p) => p.id === id);
      if (!project) throw "项目不存在";
      const apis = s.apis.filter((a) => a.project_id === id);
      if (args.format === "postman") {
        return JSON.stringify(
          {
            info: { name: project.name, schema: "https://schema.getpostman.com/json/collection/v2.1.0/collection.json" },
            item: apis.map((a) => ({ name: a.name, request: { method: a.method, url: { raw: a.url }, body: a.body ? { mode: "raw", raw: a.body } : undefined } })),
          },
          null,
          2,
        );
      }
      return JSON.stringify({ format: "qingqiuhu-apistudio", version: "0.4.0-dev", project, folders: s.folders.filter((f) => f.project_id === id), apis }, null, 2);
    }
    case "generate_code": {
      return generateFakeCode(args.spec as RequestSpec, String(args.language));
    }
    case "parse_curl": {
      return parseFakeCurl(String(args.command ?? ""));
    }

    // ---- API Agent
    case "agent_chat": {
      const messages = (args.messages ?? []) as AgentMessage[];
      const last = messages[messages.length - 1]?.content ?? "";
      if (!s.settings.agent.api_key) throw "尚未配置 Agent API Key，请先在设置页填写";
      const steps: AgentToolTrace[] = [];
      emit("agent:event", { type: "tool_call", name: "list_projects", arguments: { keyword: "" } });
      await new Promise((r) => setTimeout(r, 150));
      steps.push({ name: "list_projects", arguments: {}, result: JSON.stringify(s.projects.map((p) => p.name)), ok: true });
      emit("agent:event", { type: "tool_result", name: "list_projects", ok: true, result: "ok" });
      emit("agent:event", { type: "assistant_text", content: "已查询项目列表（mock 回复）。" });
      const reply: AgentReply = {
        content: `已收到你的请求：「${last.slice(0, 60)}」。当前为 dev mock 回复，共 ${s.projects.length} 个项目、${s.apis.length} 个接口。`,
        steps,
        model: s.settings.agent.model,
      };
      return reply;
    }
    // ---- Cookie 罐 / 压测 / Agent 写操作审批（浏览器预览使用简化实现）
    case "cookie_list":
      return [];
    case "cookie_clear":
      return null;
    case "agent_approve_tool":
      return true;
    case "perf_run": {
      const payload = (args.payload ?? {}) as { total?: number };
      const total = Math.max(1, Math.floor(Number(payload.total) || 1));
      const buckets = [0, 0, 0, 0, 0, 0];
      buckets[1] = total;
      return {
        total,
        success: total,
        failed: 0,
        elapsed_ms: 500,
        qps: total / 0.5,
        avg_ms: 120,
        p50_ms: 110,
        p95_ms: 180,
        p99_ms: 220,
        max_ms: 250,
        statuses: [{ status: 200, count: total }],
        buckets,
        errors: [],
      };
    }
    case "perf_stop":
      return false;
    // ---- 关于 / 许可 / 在线更新
    case "about_info": {
      const info: AboutInfo = {
        name: "青丘湖 ApiStudio",
        name_en: "qingqiuhu-apistudio",
        version: "0.5.0-dev",
        platform_display: "Windows · x86_64",
        author: "Mr. Z",
        email: "bob@qingqiuhu.com",
        qq: "40061980",
        qq_group: "292621190",
        website: "https://www.qingqiuhu.com",
        repository: "https://github.com/UncleNiu-QingqiuHu/qingqiuhu-apistudio",
        wiki: "https://github.com/UncleNiu-QingqiuHu/qingqiuhu-apistudio/wiki",
        community: "https://www.pheks.com/community/",
        copyright: "Copyright © 2025-2026 Mr. Z",
        license: "MIT License",
        data_root: "C:////Apps////qingqiuhu-apistudio////Data",
        db_path: "C:////Apps////qingqiuhu-apistudio////Data////qingqiuhu-apistudio.db",
        data_mode: "软件同目录 Data 目录（便携模式）",
        data_migrated: [],
        data_migrated_from: "",
      };
      return info;
    }
    case "license_text":
      return "MIT License\n\nCopyright (c) 2025-2026 Mr. Z\n\nPermission is hereby granted, free of charge, to any person obtaining a copy of this software and associated documentation files (the \"Software\"), to deal in the Software without restriction, including without limitation the rights to use, copy, modify, merge, publish, distribute, sublicense, and/or sell copies of the Software, subject to the condition that the above copyright notice and this permission notice shall be included in all copies or substantial portions of the Software.\n\nTHE SOFTWARE IS PROVIDED \"AS IS\", WITHOUT WARRANTY OF ANY KIND.";
    case "update_status":
      return mockUpdateStatus();
    case "update_config_get":
      return { ...updateConfig };
    case "update_config_set": {
      updateConfig = { ...(args.config as UpdateConfig) };
      return { ...updateConfig };
    }
    case "update_check":
      return mockUpdateStatus();
    case "update_download":
      return mockUpdateStatus();
    case "update_install":
      return null;

    // ---- 关闭行为与系统托盘
    case "close_action_get":
      return closeAction;
    case "close_action_set":
      closeAction = args.action as CloseAction;
      return closeAction;
    case "close_decision":
      if (args.remember) closeAction = args.action as CloseAction;
      return null;

    // ---- 接口文档
    case "generate_docs": {
      const fmt = String(args.format ?? "markdown");
      const project = state.projects.find((p) => p.id === state.settings.last_project_id) ?? state.projects[0];
      const name = project?.name ?? "示例项目";
      const apis = state.apis;
      if (fmt === "openapi") {
        const paths: Record<string, Record<string, unknown>> = {};
        for (const a of apis) {
          const path = a.url.replace(/^\{\{[^}]+\}\}/, "").replace(/^https?:\/\/[^/]+/, "") || "/";
          const method = (a.method || "GET").toLowerCase();
          paths[path] = { ...(paths[path] ?? {}), [method]: { summary: a.name, responses: { "200": { description: "预期响应" } } } };
        }
        return JSON.stringify({ openapi: "3.0.3", info: { title: name, version: "1.0.0" }, paths }, null, 2);
      }
      if (fmt === "html") {
        const rows = apis
          .map((a) => `<section class="api"><span class="method m-${a.method}">${a.method}</span><b>${a.name}</b><code class="api-url">${a.method} ${a.url}</code></section>`)
          .join("");
        return `<!doctype html><html lang="zh-CN"><head><meta charset="utf-8" /><title>${name} · API 文档</title><style>body{font-family:sans-serif;padding:24px;background:#f6f8fb;color:#1f2937}.api{background:#fff;border:1px solid #e5e7eb;border-radius:10px;padding:14px 18px;margin-bottom:12px}.method{display:inline-block;padding:2px 8px;border-radius:6px;color:#fff;background:#2563eb;font-size:12px;margin-right:8px}.api-url{display:block;margin-top:8px;background:#f3f4f6;border-radius:6px;padding:6px 10px;font-size:13px}</style></head><body><h1>${name}</h1><p>生成工具：青丘湖 ApiStudio v0.5.0-dev</p>${rows}</body></html>`;
      }
      const lines = [`# ${name}`, "", `- 接口数量：${apis.length} 个`, ""];
      for (const a of apis) {
        lines.push(`## ${a.method} ${a.name}`, "", `\`${a.method} ${a.url}\``, "");
        if (a.description) lines.push(a.description, "");
        const query = (a.query ?? []).filter((q) => q.enabled && q.key);
        if (query.length) {
          lines.push("| 位置 | 名称 | 示例值 | 说明 |", "|---|---|---|---|");
          for (const q of query) lines.push(`| Query | \`${q.key}\` | \`${q.value}\` | ${q.description || "—"} |`);
          lines.push("");
        }
      }
      return lines.join("\n");
    }
    case "export_docs_file":
    case "export_share_file": {
      const slug = cmd === "export_docs_file" ? String(args.format ?? "markdown") : "share";
      const ext = slug === "openapi" ? "openapi.json" : slug === "markdown" ? "md" : slug === "share" ? "json" : "html";
      const dir = "C:\\Apps\\qingqiuhu-apistudio\\exports";
      const fileName = `示例项目-${slug}-20261230-231500.${ext}`;
      return { path: `${dir}\\${fileName}`, dir, file_name: fileName };
    }

    // ---- 协作
    case "export_share": {
      const body = {
        format: "qingqiuhu-apistudio-share",
        version: 1,
        exported_at: new Date().toISOString().replace("T", " ").slice(0, 19),
        exported_by: "mock-user",
        app_version: "0.5.0-dev",
        project: { name: state.projects[0]?.name ?? "示例项目", description: state.projects[0]?.description ?? "" },
        folders: state.folders,
        apis: state.apis,
        environments: state.environments,
        mock_rules: state.mockRules,
        test_cases: state.cases,
        test_suites: state.suites,
        flows: state.flows,
      };
      return JSON.stringify({ ...body, checksum: "fnv1a:mock" }, null, 2);
    }
    case "import_share_project": {
      const content = String(args.content ?? "").trim();
      if (!content) throw "分享包内容为空";
      if (!mockWorkspaces.some((w) => w.id === Number(args.workspace_id))) throw "目标工作区不存在";
      const p: Project = {
        id: nextId(),
        name: "导入的项目",
        description: "由分享包导入的新项目",
        shared: emptyShared(),
        created_at: nowIso().replace("T", " "),
        updated_at: nowIso().replace("T", " "),
      };
      state.projects.push(p);
      return { ...p };
    }

    // ---- 协作（Git 工作区）
    case "workspace_list":
      return mockWorkspaces.map((w) => ({ ...w }));
    case "workspace_init":
    case "workspace_add":
    case "workspace_clone": {
      const path = String(args.path ?? "").trim();
      if (!path) throw "请填写目录路径";
      if (mockWorkspaces.some((w) => w.path === path)) throw "该目录已登记为工作区";
      const fallback = path.split(/[\\/]/).filter(Boolean).pop() ?? "工作区";
      mockWorkspaceSeq += 1;
      const w: Workspace = {
        id: mockWorkspaceSeq,
        uid: `ws-mock-${mockWorkspaceSeq}`,
        name: cmd === "workspace_init" ? String(args.name ?? "").trim() || fallback : fallback,
        path,
        remote_url: cmd === "workspace_clone" ? String(args.url ?? "") : "",
        branch: cmd === "workspace_clone" ? "main" : "",
        active_env_uid: "",
        collab: cmd === "workspace_clone",
        last_index_at: "",
        created_at: nowIso().replace("T", " "),
      };
      mockWorkspaces.push(w);
      return { ...w };
    }
    case "workspace_remove": {
      const id = Number(args.id);
      mockWorkspaces = mockWorkspaces.filter((w) => w.id !== id);
      return null;
    }
    case "workspace_enable_collab": {
      const w = mockWorkspaces.find((x) => x.id === Number(args.id));
      if (!w) throw "工作区不存在";
      w.collab = true;
      w.branch = w.branch || "main";
      w.last_index_at = nowIso().replace("T", " ");
      return { ...w };
    }
    case "workspace_status": {
      const w = mockWorkspaces.find((x) => x.id === Number(args.id));
      if (!w) throw "工作区不存在";
      return {
        workspace_id: w.id,
        collab: w.collab,
        branch: w.branch,
        ahead: 0,
        behind: 0,
        merging: false,
        files: [],
      };
    }
    case "workspace_diff":
      return "";
    case "workspace_commit":
      return "";
    case "workspace_pull":
    case "workspace_merge":
      return { outcome: "up_to_date", message: "", conflicts: [] };
    case "workspace_abort_merge":
    case "workspace_resolve":
    case "workspace_restore_file":
      return null;
    case "workspace_push":
      return "";
    case "workspace_conflicts":
      return [];
    case "workspace_log":
      return [];
    case "workspace_reindex":
      return {
        projects: state.projects.length,
        folders: state.folders.length,
        apis: state.apis.length,
        environments: state.environments.length,
        mock_rules: state.mockRules.length,
        test_cases: state.cases.length,
        test_suites: state.suites.length,
        flows: state.flows.length,
        skipped_files: [],
      };
    case "workspace_poll":
      return false;
    case "workspace_verify":
      return { dangling: [], invalid_files: [], format_ok: true };

    default:
      throw `未实现的 mock 命令：${cmd}`;
  }
}

// ---------------------------------------------------------------- 注册到 window

const callbackMap = new Map<number, (event: { event: string; id: number; payload: unknown }) => void>();
let callbackSeq = 1;

export function installMockBackend(): void {
  const w = window as unknown as { __TAURI_INTERNALS__?: Record<string, unknown>; isTauri?: boolean };
  // @tauri-apps/api 的 isTauri() 读取 globalThis.isTauri，mock 模式下视为桌面环境，便于预览关于页与更新卡片
  w.isTauri = true;
  w.__TAURI_INTERNALS__ = {
    invoke: (cmd: string, args: Args = {}) => handle(cmd, args ?? {}),
    transformCallback: (callback: (event: { event: string; id: number; payload: unknown }) => void) => {
      const id = callbackSeq++;
      callbackMap.set(id, callback);
      return id;
    },
    unregisterCallback: (id: number) => {
      callbackMap.delete(id);
    },
    convertFileSrc: (path: string) => path,
    metadata: { currentWindow: { label: "main" }, currentWebview: { label: "main", windowLabel: "main" } },
  };
  // @tauri-apps/api 的 unlisten 会先调用该内部钩子，mock 中无需额外清理
  (window as unknown as { __TAURI_EVENT_PLUGIN_INTERNALS__?: Record<string, unknown> }).__TAURI_EVENT_PLUGIN_INTERNALS__ = {
    unregisterListener: () => {},
  };
  resetState();
}
