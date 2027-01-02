# Qingqiuhu ApiStudio

[简体中文](README.zh-CN.md) | **English**

[![License](https://img.shields.io/badge/license-MIT-blue.svg)](LICENSE)
[![Version](https://img.shields.io/badge/version-0.6.9-blue.svg)](CHANGELOG.md)
[![Platform](https://img.shields.io/badge/platform-Windows%20%7C%20macOS%20%7C%20Linux-lightgrey.svg)](#quick-start)
[![Tauri](https://img.shields.io/badge/Tauri-2.x-24C8DB.svg)](https://tauri.app)
[![Vue](https://img.shields.io/badge/Vue-3.5-42b883.svg)](https://vuejs.org)

Qingqiuhu ApiStudio is a local-first API debugging and collaboration workbench with a built-in assistant, **Xiaoqing Assistant**. It speaks the OpenAI Chat Completions protocol and drives the app through 20 tools to create and edit requests, send calls, manage environments and mocks, run tests and flows, generate code and parse cURL from a conversation; the same 20 tools are exposed to Claude Code, Cursor and other AI clients through a stdio-only MCP server. The request pipeline, script sandbox, test runner and storage all run in Rust, the UI is rendered by the system WebView, and every byte of data stays on your machine.

## Highlights

- **Xiaoqing Assistant** — OpenAI-compatible chat (OpenAI, DeepSeek, Qwen-compatible endpoints, Ollama, vLLM and others) with multi-session history, Markdown replies and a live tool-call trace; write tools ask for confirmation by default. See [AI Agent](https://github.com/UncleNiu-QingqiuHu/qingqiuhu-apistudio/wiki/AI-Agent-en).
- **MCP server** — JSON-RPC 2.0 over stdio only, sharing the same toolset with external AI clients; tool output is masked for credentials by default. See [MCP](https://github.com/UncleNiu-QingqiuHu/qingqiuhu-apistudio/wiki/MCP-en).
- **Request editor** — 7 HTTP methods, HTTP/1.1 and HTTP/2, params, headers, cookies, auth (Bearer, Basic, API key, OAuth2) and 9 body types, plus project- and folder-level shared params with documented inheritance.
- **Scripts, assertions and variables** — Postman-style `pm.*` pre-request and post-response scripts, declarative assertions (status, duration, body, JSONPath, headers), global / environment / runtime variable precedence and dynamic variables.
- **Tests, flows and load test** — reusable test cases and suites with per-assertion reports, multi-step flows with variable extraction, and a Rust-side load tester (1–200 concurrent, up to 10,000 requests) reporting QPS, percentiles and status distribution.
- **Local mock** — axum HTTP server with exact or `/prefix/*` matching, configurable status, headers, body and delay, hit log and origin-aware CORS; changing the port retargets matching environment variables.
- **API docs and code generation** — Markdown, OpenAPI 3.0 and standalone HTML per project with live preview and a Chinese / English generator switch; cURL import and sample code in 16 languages and formats.
- **Collaboration** — Git-backed workspaces (status, diff, commit, pull, push, conflict resolution, history restore) and checksummed share packages; credentials are stripped into an encrypted local overlay and never written to repository files.
- **Desktop and local-first** — light / dark themes, Chinese / English UI, tray and close-behaviour preferences, and signed online updates; plain-text workspace files are the single source of truth with SQLite as a rebuildable local index.

## Quick start

**Install** — download the installer for your platform from [GitHub Releases](https://github.com/UncleNiu-QingqiuHu/qingqiuhu-apistudio/releases) (NSIS on Windows). Data lives in the `Data` folder next to the executable, or in the user data folder when the program folder is read-only, so copying `Data` carries the default workspace with it.

**Run from source** — requires Rust 1.85+ (edition 2024, developed on 1.95), Node 22, pnpm 10 and the WebView2 Runtime on Windows:

```bash
pnpm install
pnpm tauri dev      # desktop development
pnpm dev:mock       # browser preview at http://localhost:1420/mock.html
pnpm build          # type-check and build the frontend
pnpm tauri build    # package the installer
```

**Enable Xiaoqing Assistant** — open Settings → Xiaoqing Assistant model, fill in a Chat Completions-compatible Base URL, API key and model, test the connection, then expand the assistant panel on the right. For external clients use the [MCP server](#mcp-server) instead.

**First launch** — creates a default project with an "Example requests" group: six requests aimed at the built-in mock plus matching mock rules, ready to run once the mock server is started. More in [Installation](https://github.com/UncleNiu-QingqiuHu/qingqiuhu-apistudio/wiki/Installation-en).

## Screenshots

| View | Light | Dark |
|---|---|---|
| Xiaoqing Assistant | ![Xiaoqing Assistant, light](docs/screenshots/ai-agent-light.png) | ![Xiaoqing Assistant, dark](docs/screenshots/ai-agent-dark.png) |
| Debugging and response viewer | ![Debugging and response viewer, light](docs/screenshots/debug-light.png) | ![Debugging and response viewer, dark](docs/screenshots/debug-dark.png) |
| Automated tests and case results | ![Automated tests, light](docs/screenshots/tests-light.png) | ![Automated tests, dark](docs/screenshots/tests-dark.png) |
| API docs (Markdown / OpenAPI 3.0 / HTML) | ![API docs, light](docs/screenshots/docs-light.png) | ![API docs, dark](docs/screenshots/docs-dark.png) |
| Local mock server | ![Local mock server, light](docs/screenshots/mock-light.png) | ![Local mock server, dark](docs/screenshots/mock-dark.png) |
| Collaboration and Git workspace | ![Collaboration, light](docs/screenshots/collab-light.png) | ![Collaboration, dark](docs/screenshots/collab-dark.png) |

## MCP server

Two equivalent entry points, pick either:

1. Main executable with `--mcp`: `qingqiuhu-apistudio.exe --mcp`
2. Standalone binary: `apistudio-mcp.exe`

```json
{
  "mcpServers": {
    "qingqiuhu-apistudio": {
      "command": "C:\\path\\to\\qingqiuhu-apistudio.exe",
      "args": ["--mcp"]
    }
  }
}
```

Both share the data folder with the desktop app, keep logs on stderr and emit only JSON-RPC frames on stdout. Settings → MCP server generates a ready-to-copy configuration for the current executable; see [MCP](https://github.com/UncleNiu-QingqiuHu/qingqiuhu-apistudio/wiki/MCP-en) for the standalone entry and the full tool list.

## Data and credentials

- **Data folder** — `Data/` next to the executable (or the user data folder fallback) holds `workspace/` (text JSON source of truth), `qingqiuhu-apistudio.db` (rebuildable SQLite index shared by the GUI and MCP), `update.json`, `window.json`, `logs/` (14 days) and `local-secrets/` + `keystore/` for credentials; `APISTUDIO_DB` can redirect the index database.
- **Credential protection** — auth fields, secret environment variables and the assistant API key are encrypted with XChaCha20-Poly1305, and the master key is protected by DPAPI on Windows, the macOS keychain, or a 0600 file on Linux; MCP and assistant output mask credentials unless plaintext access is explicitly enabled.
- Full storage layout and encryption scope: [Data and Credentials](https://github.com/UncleNiu-QingqiuHu/qingqiuhu-apistudio/wiki/Data-and-Credentials-en).

## Tech stack

Vue 3.5, Pinia, Vite 8 and TypeScript 6 on the front end; Tauri 2, tokio, reqwest (rustls), rusqlite, `boa_engine` and axum on the Rust side. The version in `package.json` is the single source of truth — run `pnpm version:sync` after changing it.

## Development

```bash
pnpm build                                  # frontend type-check and build
pnpm test                                   # frontend unit tests (vitest)
pnpm dev:mock                               # in-browser preview backed by src/dev/ mock backend
cd src-tauri && cargo test --workspace --locked
cargo clippy --workspace --all-targets --locked -- -D warnings
```

`src/` holds the Vue app, `src-tauri/` the Rust backend, `src-tauri/crates/` the code-signing and secret-storage crates, `docs/` the release notes and GitHub Wiki sources, and `scripts/` version sync and release helpers. Frontend walkthroughs run against the dev mock backend; Rust unit tests cover variables, assertions, the script sandbox, HTTP execution, mock and CORS, load-test statistics, import / export, MCP methods, SQLite migrations and credentials.

## Documentation

- [Wiki](https://github.com/UncleNiu-QingqiuHu/qingqiuhu-apistudio/wiki/Home-en) — user guide: installation, first request, variables, scripts, mock, testing, AI assistant, MCP, docs, collaboration, data security and FAQ.
- [CHANGELOG.md](CHANGELOG.md) — release history.
- [docs/cicd-release.md](docs/cicd-release.md) — CI/CD pipeline, secrets, release SOP and rollback.

## Contributing

Report bugs and feature requests through [GitHub Issues](https://github.com/UncleNiu-QingqiuHu/qingqiuhu-apistudio/issues). For code changes, work on a separate branch and make sure `pnpm build`, `cargo clippy --workspace --all-targets -- -D warnings` and `cargo test --workspace` pass; commits follow the `feat:` / `fix:` / `chore:` convention.

## License

Released under the [MIT License](LICENSE). The app icon uses the Iconify `thesvg:new-api` glyph from the [theSVG](https://github.com/glincker/thesvg) collection (MIT) and is generated by `scripts/gen-icons.py`.
