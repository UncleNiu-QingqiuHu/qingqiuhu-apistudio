// JSON 高亮公共工具：把已格式化或原始的 JSON 文本转成带 tk-* class 的 HTML 片段，
// 供 Markdown 渲染（助手回复、接口文档、快速了解）与富文本展示复用，统一走 utils.ts 的分词实现。

import { tokenizeJsonLine } from "../utils";

export function escapeHtml(raw: string): string {
  return raw
    .replace(/&/g, "&amp;")
    .replace(/</g, "&lt;")
    .replace(/>/g, "&gt;")
    .replace(/"/g, "&quot;")
    .replace(/'/g, "&#39;");
}

/** 若文本是合法 JSON 则返回格式化后的文本与 true，否则原样返回与 false。 */
export function formatJsonForDisplay(text: string): { text: string; isJson: boolean } {
  const raw = text ?? "";
  try {
    return { text: JSON.stringify(JSON.parse(raw), null, 2), isJson: true };
  } catch {
    return { text: raw, isJson: false };
  }
}

/** 把 JSON 文本按行分词并转义为高亮 HTML；不修改输入文本的换行与缩进。 */
export function jsonHighlightHtml(text: string): string {
  return text
    .split("\n")
    .map((line) =>
      tokenizeJsonLine(line)
        .map((tk) => (tk.type ? `<span class="tk-${tk.type}">${escapeHtml(tk.text)}</span>` : escapeHtml(tk.text)))
        .join(""),
    )
    .join("\n");
}
