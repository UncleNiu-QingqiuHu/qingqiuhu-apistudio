export async function copyText(text: string): Promise<boolean> {
  try {
    await navigator.clipboard.writeText(text);
    return true;
  } catch {
    try {
      const ta = document.createElement("textarea");
      ta.value = text;
      ta.style.position = "fixed";
      ta.style.opacity = "0";
      document.body.appendChild(ta);
      ta.select();
      const ok = document.execCommand("copy");
      document.body.removeChild(ta);
      return ok;
    } catch {
      return false;
    }
  }
}

export function formatBytes(n: number): string {
  // 全局唯一实现（updater.ts 亦引用）：非有限数与非正数统一回退 0 B，避免 NaN 直接进界面
  if (!Number.isFinite(n) || n <= 0) return "0 B";
  if (n < 1024) return `${n} B`;
  const kb = n / 1024;
  if (kb < 1024) return `${kb.toFixed(1)} KB`;
  const mb = kb / 1024;
  if (mb < 1024) return `${mb.toFixed(1)} MB`;
  return `${(mb / 1024).toFixed(2)} GB`;
}

export function formatJsonText(body: string, kind: string): string {
  if (kind !== "json") return body;
  try {
    return JSON.stringify(JSON.parse(body), null, 2);
  } catch {
    return body;
  }
}

export type JsonTokenType = "" | "key" | "string" | "number" | "boolean" | "null" | "punct";

export interface JsonToken {
  text: string;
  type: JsonTokenType;
}

// 单行 JSON 词法：带冒号的字符串判为键，其余依次匹配字符串 / 数字 / 布尔 / null / 结构符号
const JSON_TOKEN_RE = /("(?:\\.|[^"\\])*")(\s*:)?|(-?\d+(?:\.\d+)?(?:[eE][+-]?\d+)?)|\b(true|false)\b|\b(null)\b|([{}\[\],:])/g;

/** 把一行（已格式化的）JSON 切成带类型的小段，供高亮渲染；不跨行，字符串内的换行在 JSON 中已被转义。 */
export function tokenizeJsonLine(line: string): JsonToken[] {
  const out: JsonToken[] = [];
  let last = 0;
  JSON_TOKEN_RE.lastIndex = 0;
  let m: RegExpExecArray | null;
  while ((m = JSON_TOKEN_RE.exec(line)) !== null) {
    if (m.index > last) out.push({ text: line.slice(last, m.index), type: "" });
    if (m[1] !== undefined) {
      out.push({ text: m[1], type: m[2] !== undefined ? "key" : "string" });
      if (m[2] !== undefined) out.push({ text: m[2], type: "punct" });
    } else if (m[3] !== undefined) {
      out.push({ text: m[3], type: "number" });
    } else if (m[4] !== undefined) {
      out.push({ text: m[4], type: "boolean" });
    } else if (m[5] !== undefined) {
      out.push({ text: m[5], type: "null" });
    } else if (m[6] !== undefined) {
      out.push({ text: m[6], type: "punct" });
    }
    last = m.index + m[0].length;
  }
  if (last < line.length) out.push({ text: line.slice(last), type: "" });
  if (!out.length) out.push({ text: "", type: "" });
  return out;
}

/** 判断响应体是否可按 JSON 高亮：content_kind 为 json 且内容能被解析为合法 JSON。 */
export function isJsonText(body: string, kind?: string): boolean {
  if (kind !== undefined && kind !== "json") return false;
  const s = body.trim();
  if (!s) return false;
  try {
    JSON.parse(s);
    return true;
  } catch {
    return false;
  }
}

export function prettyJson(body: string): string {
  try {
    return JSON.stringify(JSON.parse(body), null, 2);
  } catch {
    return body;
  }
}

/** 深拷贝纯 JSON 数据；JSON 往返可安全处理 Vue 响应式 Proxy（structuredClone 对 Proxy 会抛 DataCloneError）。 */
export function deepClone<T>(value: T): T {
  return JSON.parse(JSON.stringify(value)) as T;
}

export function uid(prefix = "id"): string {
  return `${prefix}_${Date.now().toString(36)}_${Math.random().toString(36).slice(2, 7)}`;
}

export function statusClass(status: number): "ok" | "info" | "err" {
  if (status >= 200 && status < 300) return "ok";
  if (status >= 300 && status < 400) return "info";
  return "err";
}
