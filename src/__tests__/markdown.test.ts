import { describe, expect, it } from "vitest";

import { renderMarkdown } from "../utils/markdown";

describe("renderMarkdown XSS 安全", () => {
  it("script 标签被转义而非执行", () => {
    const { html } = renderMarkdown('<script>alert(1)</script>');
    expect(html).not.toContain("<script>");
    expect(html).toContain("&lt;script&gt;");
  });

  it("img onerror 属性整体转义", () => {
    const { html } = renderMarkdown('<img src=x onerror=alert(1)>');
    expect(html).not.toContain("<img");
    expect(html).toContain("&lt;img src=x onerror=alert(1)&gt;");
  });

  it("javascript: 链接被拒绝，只保留文本", () => {
    const { html } = renderMarkdown("[点我](javascript:alert(1))");
    expect(html).not.toContain("<a href");
    expect(html).not.toContain("javascript:");
    expect(html).toContain("点我");
  });

  it("事件注入进链接 label 也已被前置转义", () => {
    const { html } = renderMarkdown('[a"><script>x</script>](https://example.com)');
    // label 在进入链接替换前已转义，script 不会以标签形式出现
    expect(html).not.toContain("<script>");
    expect(html).toContain("<a href=\"https://example.com\"");
  });

  it("代码块内容全部转义", () => {
    const { html } = renderMarkdown("```\n<script>alert(1)</script>\n```");
    expect(html).toContain("<pre><code>");
    expect(html).not.toContain("<script>");
    expect(html).toContain("&lt;script&gt;");
  });
});

describe("renderMarkdown 链接策略", () => {
  it("外链自动带 noreferrer noopener 与新窗口", () => {
    const { html } = renderMarkdown("[官网](https://example.com)");
    expect(html).toContain('<a href="https://example.com" target="_blank" rel="noreferrer noopener">');
  });

  it("页内锚点不带新窗口属性", () => {
    const { html } = renderMarkdown("[跳转](#section-1)");
    expect(html).toContain('<a href="#section-1">');
    expect(html).not.toContain("noopener");
  });

  it("非 http(s) 非锚点的伪协议仅保留文本", () => {
    const { html } = renderMarkdown("[x](data:text/html,hi)");
    expect(html).not.toContain("<a href");
    expect(html).toContain("x");
  });
});

describe("renderMarkdown 结构", () => {
  it("标题生成锚点并输出目录，重复标题去重", () => {
    const { html, headings } = renderMarkdown("# 安装\n\n## 安装\n\n正文");
    expect(headings).toHaveLength(2);
    expect(headings[0].id).toBe("安装");
    expect(headings[1].id).toBe("安装-1");
    expect(html).toContain('<h1 id="安装">');
    expect(html).toContain('<h2 id="安装-1">');
  });

  it("有序与无序列表", () => {
    const { html } = renderMarkdown("- 甲\n- 乙\n\n1. 一\n2. 二");
    expect(html).toContain("<ul><li>甲</li><li>乙</li></ul>");
    expect(html).toContain("<ol><li>一</li><li>二</li></ol>");
  });

  it("行内代码与加粗并存时互不污染", () => {
    const { html } = renderMarkdown("**加粗** 与 `code`");
    expect(html).toContain("<strong>加粗</strong>");
    expect(html).toContain("<code>code</code>");
  });

  it("引用与分割线", () => {
    const { html } = renderMarkdown("> 引用一\n> 引用二\n\n---");
    expect(html).toContain("<blockquote>引用一 引用二</blockquote>");
    expect(html).toContain("<hr />");
  });
});
