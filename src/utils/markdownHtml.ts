// 面向助手回复与接口文档的 Markdown 渲染：按需加载 marked，转义所有原始 HTML，
// 限制链接协议，并对 ```json 代码块套用 tokenizeJsonLine 高亮，避免代码撑破界面或注入脚本。

import type { Marked } from "marked";
import { escapeHtml, formatJsonForDisplay, jsonHighlightHtml } from "./highlight";

let instance: Marked | null = null;
let pending: Promise<Marked> | null = null;

function loadMarked(): Promise<Marked> {
  if (instance) return Promise.resolve(instance);
  if (!pending) {
    pending = import("marked").then(({ Marked, Renderer }) => {
      const md = new Marked({ gfm: true, breaks: false });
      const renderer = new Renderer();
      // 原始 HTML 一律按文本转义，模型或文档里的标签不会被当 HTML 执行
      renderer.html = ({ text }) => escapeHtml(text);
      renderer.link = function ({ href, title, tokens }) {
        const raw = href ?? "";
        const safe = /^(https?:\/\/|mailto:|#|\/)/i.test(raw) ? raw : "#";
        const titleAttr = title ? ` title="${escapeHtml(title)}"` : "";
        return `<a href="${escapeHtml(safe)}"${titleAttr} target="_blank" rel="noopener noreferrer">${this.parser.parseInline(tokens)}</a>`;
      };
      renderer.image = function ({ href, title, text }) {
        const raw = href ?? "";
        if (!/^https?:\/\//i.test(raw)) return escapeHtml(text || "");
        const titleAttr = title ? ` title="${escapeHtml(title)}"` : "";
        return `<img src="${escapeHtml(raw)}" alt="${escapeHtml(text || "")}"${titleAttr} loading="lazy" />`;
      };
      renderer.code = ({ text, lang }) => {
        const language = (lang ?? "").trim().split(/\s+/)[0]?.toLowerCase() ?? "";
        if (language === "json" || language === "jsonc") {
          const formatted = formatJsonForDisplay(text);
          if (formatted.isJson) {
            return `<pre><code class="language-json">${jsonHighlightHtml(formatted.text)}</code></pre>`;
          }
        }
        const cls = language ? ` class="language-${escapeHtml(language)}"` : "";
        return `<pre><code${cls}>${escapeHtml(text)}</code></pre>`;
      };
      md.setOptions({ renderer });
      instance = md;
      return md;
    });
  }
  return pending;
}

export async function renderMarkdownHtml(src: string): Promise<string> {
  if (!src) return "";
  const md = await loadMarked();
  return md.parse(src, { async: false }) as string;
}
