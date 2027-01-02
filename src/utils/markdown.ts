// 轻量 Markdown 渲染器（供内置「快速了解」文档等受信任的本地 Markdown 使用）。
//
// 支持：标题（# ~ ####，生成锚点 id 与目录项）、段落、无序 / 有序列表、围栏代码块、引用、分割线、
// 行内代码、加粗、链接（仅页内锚点与 http(s)，外链自动带 noopener）；
// ```json 围栏块按 tokenizeJsonLine 着色；渲染前统一做 HTML 转义，再套用受控标签，因此不会把文档里的尖括号或脚本当 HTML 执行。

import { formatJsonForDisplay, jsonHighlightHtml } from "./highlight";

export interface MarkdownHeading {
  id: string;
  text: string;
  level: number;
}

export interface MarkdownResult {
  html: string;
  headings: MarkdownHeading[];
}

function escapeHtml(raw: string): string {
  return raw
    .replace(/&/g, "&amp;")
    .replace(/</g, "&lt;")
    .replace(/>/g, "&gt;")
    .replace(/"/g, "&quot;")
    .replace(/'/g, "&#39;");
}

function slugify(text: string, used: Map<string, number>): string {
  const base =
    text
      .toLowerCase()
      .replace(/[^\p{L}\p{N}\s_-]/gu, "")
      .trim()
      .replace(/\s+/g, "-") || "section";
  const n = used.get(base) ?? 0;
  used.set(base, n + 1);
  return n === 0 ? base : `${base}-${n}`;
}

function renderInline(text: string): string {
  const codes: string[] = [];
  let out = escapeHtml(text).replace(/`([^`]+)`/g, (_m, code: string) => {
    codes.push(`<code>${code}</code>`);
    return `\u0000${codes.length - 1}\u0000`;
  });
  out = out.replace(/\[([^\]]+)\]\(([^)\s]+)\)/g, (_m, label: string, url: string) => {
    if (!url.startsWith("#") && !/^https?:\/\//.test(url)) return label;
    const external = /^https?:\/\//.test(url);
    const attrs = external ? ' target="_blank" rel="noreferrer noopener"' : "";
    return `<a href="${url}"${attrs}>${label}</a>`;
  });
  out = out.replace(/\*\*([^*]+)\*\*/g, "<strong>$1</strong>");
  out = out.replace(/\u0000(\d+)\u0000/g, (_m, i: string) => codes[Number(i)] ?? "");
  return out;
}

const LIS_RE = /^\s*(?:[-*]|\d+\.)\s+/;

export function renderMarkdown(md: string): MarkdownResult {
  const lines = md.replace(/\r\n?/g, "\n").split("\n");
  const html: string[] = [];
  const headings: MarkdownHeading[] = [];
  const used = new Map<string, number>();
  let i = 0;

  while (i < lines.length) {
    const line = lines[i];
    if (!line.trim()) {
      i++;
      continue;
    }

    if (/^```/.test(line.trim())) {
      const lang = line.trim().slice(3).trim().split(/\s+/)[0]?.toLowerCase() ?? "";
      const buf: string[] = [];
      i++;
      while (i < lines.length && !/^```\s*$/.test(lines[i].trim())) {
        buf.push(lines[i]);
        i++;
      }
      if (i < lines.length) i++;
      const code = buf.join("\n");
      if (lang === "json" || lang === "jsonc") {
        const formatted = formatJsonForDisplay(code);
        if (formatted.isJson) {
          html.push(`<pre><code class="language-json">${jsonHighlightHtml(formatted.text)}</code></pre>`);
          continue;
        }
      }
      html.push(`<pre><code${lang ? ` class="language-${escapeHtml(lang)}"` : ""}>${escapeHtml(code)}</code></pre>`);
      continue;
    }

    const heading = line.match(/^(#{1,4})\s+(.*)$/);
    if (heading) {
      const level = heading[1].length;
      const text = heading[2].trim();
      const id = slugify(text, used);
      headings.push({ id, text, level });
      html.push(`<h${level} id="${id}">${renderInline(text)}</h${level}>`);
      i++;
      continue;
    }

    if (/^-{3,}\s*$/.test(line.trim())) {
      html.push("<hr />");
      i++;
      continue;
    }

    if (/^>\s?/.test(line)) {
      const buf: string[] = [];
      while (i < lines.length && /^>\s?/.test(lines[i])) {
        buf.push(lines[i].replace(/^>\s?/, "").trim());
        i++;
      }
      html.push(`<blockquote>${renderInline(buf.join(" "))}</blockquote>`);
      continue;
    }

    if (/^\s*[-*]\s+/.test(line)) {
      const items: string[] = [];
      while (i < lines.length && /^\s*[-*]\s+/.test(lines[i])) {
        items.push(lines[i].replace(/^\s*[-*]\s+/, ""));
        i++;
      }
      html.push(`<ul>${items.map((it) => `<li>${renderInline(it)}</li>`).join("")}</ul>`);
      continue;
    }

    if (/^\s*\d+\.\s+/.test(line)) {
      const items: string[] = [];
      while (i < lines.length && /^\s*\d+\.\s+/.test(lines[i])) {
        items.push(lines[i].replace(/^\s*\d+\.\s+/, ""));
        i++;
      }
      html.push(`<ol>${items.map((it) => `<li>${renderInline(it)}</li>`).join("")}</ol>`);
      continue;
    }

    const para: string[] = [];
    while (
      i < lines.length &&
      lines[i].trim() &&
      !/^(#{1,4}\s|```|>\s?|-{3,}\s*$)/.test(lines[i].trim()) &&
      !LIS_RE.test(lines[i])
    ) {
      para.push(lines[i].trim());
      i++;
    }
    if (para.length) {
      html.push(`<p>${renderInline(para.join(" "))}</p>`);
    } else {
      html.push(`<p>${renderInline(line.trim())}</p>`);
      i++;
    }
  }

  return { html: html.join("\n"), headings };
}
