import { createPinia, setActivePinia } from "pinia";
import { beforeEach, describe, expect, it, vi } from "vitest";

// 阻断真实 Tauri invoke：本文件只测纯函数与 store 的对话框生命周期，不发任何后端命令
vi.mock("../api", () => ({ api: new Proxy({}, { get: () => vi.fn() }) }));

import { cloneShared, emptyAuth, emptyShared, emptySpec, errText, normalizeAgentBase, pickSpec, useAppStore } from "../stores/app";

describe("纯函数", () => {
  it("normalizeAgentBase 去除首尾空白与结尾斜杠", () => {
    expect(normalizeAgentBase("  http://localhost:11434/  ")).toBe("http://localhost:11434");
    expect(normalizeAgentBase("http://x.com///")).toBe("http://x.com");
    expect(normalizeAgentBase("")).toBe("");
  });

  it("emptyShared / emptyAuth 返回默认结构与禁用态", () => {
    const shared = emptyShared();
    expect(shared).toEqual({ headers: [], query: [], cookies: [], auth: emptyAuth() });
    expect(emptyAuth().auth_type).toBe("none");
  });

  it("cloneShared 深拷贝切断引用", () => {
    const src = emptyShared();
    src.headers.push({ key: "X", value: "1", enabled: true });
    const out = cloneShared(src);
    expect(out.headers).toHaveLength(1);
    out.headers[0].value = "2";
    expect(src.headers[0].value).toBe("1");
  });

  it("emptySpec 覆盖所有请求体类型槽位", () => {
    const spec = emptySpec();
    expect(spec.method).toBe("GET");
    expect(spec.body_type).toBeDefined();
    expect(spec.headers).toEqual([]);
  });

  it("pickSpec 从接口文档剥离服务端字段", () => {
    const doc = { ...emptySpec(), id: 7, name: "登录", project_id: 1, folder_id: 2 } as never;
    const spec = pickSpec(doc);
    expect("id" in spec).toBe(false);
    expect("name" in spec).toBe(false);
    expect(spec.method).toBe("GET");
  });

  it("errText 提取 Error message 并兜底序列化", () => {
    expect(errText(new Error("boom"))).toBe("boom");
    expect(errText("plain")).toBe("plain");
    expect(errText(42)).toBe("42");
    expect(errText(null)).toBe("null");
    expect(errText({ a: 1 })).toBe('{"a":1}');
  });
});

describe("对话框生命周期（B5 回归）", () => {
  beforeEach(() => {
    setActivePinia(createPinia());
  });

  it("askConfirm 未决时叠加 askText，前一个 Promise 以 null 落地而非永久挂起", async () => {
    const store = useAppStore();
    let settled: boolean | "pending" = "pending";
    const first = store.askConfirm("确认删除？").then((v) => {
      settled = v;
      return v;
    });
    const second = store.askText("重命名", "输入新名称", "demo");
    expect(store.dialog.open).toBe(true);
    expect(store.dialog.kind).toBe("prompt");
    // 第一个对话框被覆盖后应立即以 null（取消）落地
    await Promise.race([first, new Promise((r) => setTimeout(r, 20))]);
    expect(settled).toBe(false);
    store.resolveDialog("hello");
    await expect(second).resolves.toBe("hello");
    expect(store.dialog.open).toBe(false);
  });

  it("正常单对话框路径不受影响", async () => {
    const store = useAppStore();
    const p = store.askConfirm("确认？");
    expect(store.dialog.kind).toBe("confirm");
    store.resolveDialog("yes");
    await expect(p).resolves.toBe(true);
  });
});
