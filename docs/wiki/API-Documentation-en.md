[中文](<API-Documentation>) · [English](<API-Documentation-en>)

# API documentation export

The Docs view generates three documentation formats for the current project on the fly, no setup required:

| Format | Best for |
|---|---|
| **Markdown** | Pasting into repos, knowledge bases or Markdown platforms like this Wiki; rendered in-app |
| **OpenAPI 3.0 JSON** | Feeding any OpenAPI-aware tool or platform (gateways, mock services, SDK generators) |
| **Standalone HTML** | A single file with inline styles — send it to a colleague, open in any browser, no internet needed |

## What's included

Table of contents, request groups, parameter tables, bodies, auth, assertions and scripts; the OpenAPI output includes `paths` / `parameters` / `requestBody` / `securitySchemes` / `responses` plus `x-assertions` extensions.

## Masking rules

Sensitive values such as **auth headers are masked automatically**, while template variables like `{{token}}` are kept as-is — documents are safe to share externally without leaking real secrets.

## Copy and export

- "Copy all" copies the current format to the clipboard.
- "Export file" writes into `exports/` under the data folder, which can be revealed in the file manager.

To hand over an entire project, a share package from the Share view is a better fit; see [Sharing & collaboration](<Sharing-and-Collaboration-en>).
