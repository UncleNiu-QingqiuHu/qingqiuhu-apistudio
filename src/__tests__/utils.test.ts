import { describe, expect, it } from "vitest";

import { deepClone, formatBytes, isJsonText, statusClass, tokenizeJsonLine, uid } from "../utils";

describe("formatBytes", () => {
  it("非有限数与非正数统一回退 0 B", () => {
    expect(formatBytes(NaN)).toBe("0 B");
    expect(formatBytes(Infinity)).toBe("0 B");
    expect(formatBytes(-5)).toBe("0 B");
    expect(formatBytes(0)).toBe("0 B");
  });

  it("字节与两级单位", () => {
    expect(formatBytes(512)).toBe("512 B");
    expect(formatBytes(1024)).toBe("1.0 KB");
    expect(formatBytes(1536)).toBe("1.5 KB");
    expect(formatBytes(1024 * 1024)).toBe("1.0 MB");
    expect(formatBytes(1024 * 1024 * 1024)).toBe("1.00 GB");
  });
});

describe("tokenizeJsonLine", () => {
  it("带冒号的字符串判为键，其余为字符串", () => {
    const tokens = tokenizeJsonLine('"name": "value"');
    expect(tokens.map((t) => t.type)).toEqual(["key", "punct", "", "string"]);
    expect(tokens[0].text).toBe('"name"');
  });

  it("数字、布尔、null 与结构符号分类正确", () => {
    const tokens = tokenizeJsonLine('{"n": -1.5e3, "b": true, "x": null}');
    const types = tokens.filter((t) => t.type).map((t) => [t.text, t.type]);
    expect(types).toContainEqual(["-1.5e3", "number"]);
    expect(types).toContainEqual(["true", "boolean"]);
    expect(types).toContainEqual(["null", "null"]);
    expect(types).toContainEqual(["{", "punct"]);
  });

  it("字符串内的转义引号不被误切", () => {
    const tokens = tokenizeJsonLine('"a\\"b"');
    expect(tokens).toHaveLength(1);
    expect(tokens[0].type).toBe("string");
    expect(tokens[0].text).toBe('"a\\"b"');
  });

  it("空白与无法识别片段归入空类型", () => {
    const tokens = tokenizeJsonLine('  {"k" : 1}');
    expect(tokens[0].text).toBe("  ");
    expect(tokens[0].type).toBe("");
  });

  it("空行返回单个空 token", () => {
    expect(tokenizeJsonLine("")).toEqual([{ text: "", type: "" }]);
  });
});

describe("isJsonText", () => {
  it("kind 非 json 直接否决", () => {
    expect(isJsonText('{"a":1}', "text")).toBe(false);
  });

  it("合法 JSON 判真，非法判假", () => {
    expect(isJsonText('{"a": [1, 2]}')).toBe(true);
    expect(isJsonText("  {\"a\":1}  ")).toBe(true);
    expect(isJsonText("{a:1}")).toBe(false);
    expect(isJsonText("")).toBe(false);
  });
});

describe("deepClone", () => {
  it("JSON 往返切断引用", () => {
    const src = { a: [1, { b: "x" }] as [number, { b: string }] };
    const out = deepClone(src);
    expect(out).toEqual(src);
    expect(out.a).not.toBe(src.a);
    out.a[1].b = "y";
    expect(src.a[1].b).toBe("x");
  });

  it("函数属性在 JSON 往返中被整体丢弃（既定语义）", () => {
    expect(deepClone({ a: undefined, b: () => 1 })).toEqual({});
  });
});

describe("statusClass", () => {
  it("2xx ok / 3xx info / 其余 err", () => {
    expect(statusClass(200)).toBe("ok");
    expect(statusClass(299)).toBe("ok");
    expect(statusClass(302)).toBe("info");
    expect(statusClass(404)).toBe("err");
    expect(statusClass(500)).toBe("err");
  });
});

describe("uid", () => {
  it("带前缀且同批不重复", () => {
    const a = uid("tab");
    const b = uid("tab");
    expect(a.startsWith("tab_")).toBe(true);
    expect(a).not.toBe(b);
  });
});
