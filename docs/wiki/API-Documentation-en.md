[中文](<API-Documentation>) · [English](<API-Documentation-en>)

# API documentation export

The Docs view generates three documentation formats for the current project on the fly, no setup required:

| Format | Best for |
|---|---|
| **Markdown** | Pasting into repos, knowledge bases or Markdown platforms like this Wiki; rendered in-app |
| **OpenAPI 3.0 JSON** | Feeding any OpenAPI-aware tool or platform (gateways, mock services, SDK generators) |
| **Standalone HTML** | A single file with inline styles — send it to a colleague, open in any browser, no internet needed |

## Language and quality

- The toolbar carries a Chinese / English switch (defaults to the UI language); English docs translate headings, table headers and auth/assertion descriptions, emit `lang="en"` in the standalone HTML and append `-en` to exported file names.
- Rendering goes through one structured document model: the table of contents lists each endpoint once (method + name) without duplicating the name, an overview table summarises method / name / path / description, parameter tables include cookies, and every endpoint ships a copy-ready cURL sample (`{{baseUrl}}` resolved to the base URL, secrets masked as above).
- The standalone HTML uses a sidebar TOC plus endpoint cards with print styles; JSON in OpenAPI previews and Markdown code fences is token-highlighted.

## What's included

Table of contents, endpoint overview, request groups, parameter tables, bodies, auth, assertions, scripts and cURL samples; the OpenAPI output includes `paths` / `parameters` / `requestBody` / `securitySchemes` / `responses` plus `x-assertions` extensions.

## Masking rules

Sensitive values such as **auth headers are masked automatically**, while template variables like `{{token}}` are kept as-is — documents are safe to share externally without leaking real secrets.

## Copy and export

- "Copy all" copies the current format to the clipboard.
- "Export file" writes into `exports/` under the data folder, which can be revealed in the file manager.

To hand over an entire project, a share package from the Share view is a better fit; see [Sharing & collaboration](<Sharing-and-Collaboration-en>).
