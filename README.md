# Qingqiuhu ApiStudio

[简体中文](README.zh-CN.md) | **English**

[![License](https://img.shields.io/badge/license-MIT-blue.svg)](LICENSE)
[![Version](https://img.shields.io/badge/version-0.6.8-blue.svg)](CHANGELOG.md)
[![Platform](https://img.shields.io/badge/platform-Windows%20%7C%20macOS%20%7C%20Linux-lightgrey.svg)](#quick-start)
[![Tauri](https://img.shields.io/badge/Tauri-2.x-24C8DB.svg)](https://tauri.app)
[![Vue](https://img.shields.io/badge/Vue-3.5-42b883.svg)](https://vuejs.org)

Qingqiuhu ApiStudio is a local-first API debugging and collaboration workbench driven by a built-in Xiaoqing Assistant: the assistant speaks the OpenAI Chat Completions protocol and uses the same 20 tools to create and edit requests, send calls, manage environments and mocks, run test suites and flows, generate code and parse cURL right from a conversation, while a stdio-only MCP server exposes the very same toolset to external AI clients such as Claude Code and Cursor; on top of that it covers projects / folders / request tree, request editing, environments, scripts and assertions, automated tests, flow tests, local mock, API docs, local file-based collaboration, history and import / export, with the request pipeline, script sandbox, test execution and SQLite storage all running in Rust, only the UI rendered by the system WebView, and every byte of data kept on the local machine.

## Table of contents

- [Screenshots](#screenshots)
- [Why build our own](#why-build-our-own)
- [Features](#features)
- [Quick start](#quick-start)
- [MCP server](#mcp-server)
- [Data storage](#data-storage)
- [Tech stack](#tech-stack)
- [Project layout](#project-layout)
- [Development & build](#development--build)
- [Tests](#tests)
- [Releasing & online update](#releasing--online-update)
- [Contributing](#contributing)
- [License](#license)

## Screenshots

| Xiaoqing Assistant side panel | Debugging and response viewer |
|---|---|
| ![AI Agent side panel](docs/screenshots/ai-agent.png) | ![Debugging and response viewer](docs/screenshots/debug.png) |
| **Automated tests and case run results** | **API docs (Markdown / OpenAPI 3.0 / static HTML)** |
| ![Automated tests](docs/screenshots/tests.png) | ![API docs](docs/screenshots/docs.png) |
| **Local mock server** | **Collaboration and change log** |
| ![Mock server](docs/screenshots/mock.png) | ![Collaboration and change log](docs/screenshots/collab.png) |

## Why build our own

Traditional Electron-shell clients bundle Chromium + Node.js, and their renderer memory only grows during long sessions; this project moves the request pipeline, script sandbox, test execution and storage entirely to the Rust side, leaving the WebView as a pure UI layer:

- HTTP requests are sent by `reqwest` (rustls + ring, no OpenSSL / cmake dependency) + Tokio, never touching the JS heap;
- Response bodies are streamed; anything beyond 2 MB is counted and truncated, so the frontend always receives a safe copy;
- The script sandbox uses pure-Rust `boa_engine` with no embedded V8 / Node, and Agent tool calls and test runs execute on the Rust side as well;
- All business data lives in plain-text workspace files as the single source of truth (the default workspace sits under `workspace/` in the data folder), while SQLite (WAL mode) serves only as a rebuildable local index shared by the GUI and the MCP process, with no cloud service involved.

## Features

### Xiaoqing Assistant & automation

- **API Agent**: OpenAI Chat Completions-compatible (OpenAI, DeepSeek, Qwen compatible mode, Ollama, vLLM, etc.), driving real operations through a tool-calling loop and emitting tool calls, tool results and per-turn assistant text as live events (not token-level streaming, and model internal reasoning is not shown); the toolset covers querying and editing projects and the request tree, sending requests, environments, running test suites and flows, history search, code generation, OpenAPI import, cURL parsing and mock start / stop, the Agent only sees what is in the local database and its requests go through the active environment and variables, while write tools (creating, updating or deleting requests, environments and projects, importing OpenAPI and starting / stopping the mock server) ask for confirmation in the panel by default and can be switched off in Settings; the panel is docked on the right and collapsed by default, resizable with a draggable divider while keeping the conversation, live event log and input draft across collapse and expand.
- **MCP server**: JSON-RPC 2.0 over stdio only (no HTTP port listening), sharing the same 20 tools with the API Agent and implementing `initialize`, `ping`, `tools/list`, `tools/call`, `resources/list` and `prompts/list`; it plugs directly into Claude Code, Cursor, Cline, Cherry Studio and other clients, see [MCP server](#mcp-server).

### API debugging

- **Quick tour doc**: a built-in "Quick tour of Qingqiuhu ApiStudio" Markdown guide is pinned at the top of the request tree, covering what Qingqiuhu ApiStudio is, sending a request quickly, design & mock, debugging, one-click load testing, automated tests, API docs, inviting collaborators and best practices; the table of contents on the left is generated from the section headings, jumps to the matching section on click and follows the UI language.
- **Projects & request tree**: the active project is switched from the project dropdown in the top bar, and the tree on the left shows only that project's folders and requests with unlimited folder depth; the sidebar width can be dragged freely via the divider on its right edge (220–560 px, double-click to reset) and persisted; create / rename / delete ask for confirmation, the currently opened request is highlighted with a light-blue background in the tree, and a single `+ New ▾` dropdown at the top of the tree offers New request / New folder.
- **Example requests**: on first launch (a newly created database) or when upgrading an old database, an "Example requests" group is pinned at the top of the tree (right below the quick tour entry) with six example requests pointing at the built-in mock (user list, user detail, create user, update user, delete user, current user) and six matching mock rules, so they run and pass their assertions once the mock server is started; every example request can be deleted (it goes to the trash and can be restored there), and once all are deleted the group keeps an empty hint and nothing is recreated on restart.
- **API context menu**: right-clicking a request in the tree (including the pinned example group and project root requests) opens a menu with Share (copy the request's OpenAPI 3.0 snippet with `servers` resolved from the active environment), Copy as cURL, Copy as Fetch, Copy to another project (choose target project and folder to create a copy), Move to (choose target project and folder and update any open tab accordingly), Copy (copy the resolved URL), Clone (create a "copy" in the same folder and open it) and Delete (confirm and move to trash); the menu closes on Esc or outside click and stays inside the viewport.
- **Folder context menu**: right-clicking a folder in the request tree opens a menu with a New submenu (HTTP creates a request, GraphQL creates a POST request with a GraphQL body, Folder creates a subfolder), Paste API / text (paste a cURL command or http(s) URL, parse and save it into the folder and open it), Run all (run every request in the folder and its subfolders in order in the active environment, summarising successes and failures without writing history), Share (merge all requests in the folder into one OpenAPI 3.0 document on the clipboard), Copy to another project (recursively copy folders, subfolders and requests), Move to (reparent within the project or move across projects, carrying subfolders and requests and updating open tabs while mock rules, test cases and history stay in the original project), Copy (create a "{name} copy" sibling with subfolders and requests recursively copied), Edit (rename) and Delete (confirm, then move the folder, its subfolders and requests to trash).
- **Request editor**: 7 HTTP methods, URL (followed by an HTTP/1.1 vs HTTP/2 protocol switch saved with the request; the response area shows the negotiated version), Params, Headers, Cookies (per-row enable toggle + description), Auth (none / Bearer / Basic / API Key / OAuth2) and 9 body types (none / JSON / XML / text / HTML / form-data / urlencoded / GraphQL / binary), with pre-request script, post-response script and assertions.
- **Project / folder shared params**: projects and folders can carry shared Headers, Query, Cookies and Auth (a project is renamed, configured and deleted from the top bar Edit dialog, a folder via right-click Shared params…, both sharing a four-tab Header / Query / Cookie / Auth editor); requests inherit them unless they define the same key or auth, Headers / Query / Cookies follow request > subfolder > parent folder > project with same-key overrides and a same-key disabled row blocking inheritance; Auth is a single setting where the request's own auth type wins, otherwise the nearest configured shared auth is inherited; the request editor lists inherited entries with their source and shows the inherited auth on the Auth tab, and sending, downloading, tests, flows and Agent calls all use the merged effective request.
- **Request workspace layout**: a tab bar of open requests on top (method badge, name, unsaved dot, close and new buttons, with middle-click close, wheel horizontal scrolling, auto-scroll to the active tab and a right-click menu to clone the current tab, close the current / all / other tabs, force-close tabs or save all tabs), followed by a mode bar (Design / Debug / Cases / Load Test / Mock, an API status dropdown and inline rename), the method + URL row with Send / Save, parameter tabs (Header / Query / Body / Auth / Cookie / Pre-request / Post-response / Assertions), the field editor and the response area; the response tab row shows status code, duration, size and test statistics on the right, the beautified view renders line numbers and falls back to plain text for huge responses; API status (Developing / Done / Deprecated) is persisted in the `apis.status` column (schema v5, old databases get the column added and backfilled as Developing), and Design mode maintains description, parameters, body and assertions in one place.
- **Response viewer**: status code, duration, negotiated HTTP protocol version, size, truncation marker and the actual request sent, with a green download button to the left of the status code that streams the response file as raw bytes into the system Downloads folder (binary-safe, filename inferred automatically, existing files never overwritten), plus Pretty, raw text, HTML preview in a sandboxed iframe, response header table, Set-Cookie parsing, test results and console logs.
- **Variables**: precedence global < environment < runtime; `{{key}}` works in URL, Params, Headers, Cookies, Auth, Body and scripts; built-in dynamic variables `{{$timestamp}}`, `{{$isoTimestamp}}`, `{{$randomInt}}`, `{{$uuid}}` and `{{$randomString}}`.
- **Cookie jar**: `Set-Cookie` headers from responses are stored automatically per project and sent back on later requests to the same host and path unless an explicit Cookie header or Cookies tab entry is present; the Settings page shows the count and clears the jar in one click, and cookies live in memory for the current session only.
- **Scripts & assertions**: Postman-compatible `pm.*` (`pm.variables / environment / globals`, `pm.request.*`, `pm.response.*`, `pm.test`, `pm.expect` chain assertions and `console.log`), while declarative assertions cover status code, duration, response body, JSONPath and response headers.
- **History & recent**: every request records method, URL, status, duration and size; the History view supports filtering, replay, clearing and auto-trimming to the configured limit; the Recent drawer at the top of the navigation rail lists the last 20 entries with method, name, URL, status, duration and time, and opens the matching request or replays it as a temporary request.
- **Trash**: deleting a request soft-deletes it into the trash for 90 days by default, and expired entries are cleaned automatically on startup and when opening the trash (clearing test-case references); deleting a folder moves its requests into the trash as well; the Trash view supports restore (falling back to the project root when the original folder is gone), permanent delete and empty trash, the last two requiring confirmation.

### Tests, flows & mock

- **Automated tests**: test cases bind a request, an environment and assertion overrides and can run individually; test suites batch-run multiple cases with per-case reports.
- **API cases**: the Cases mode on a request page lists test cases bound to the current request, creates a case from the current assertions in one click and runs cases with status code, duration and per-assertion results, guiding unsaved requests to be saved first.
- **Load test**: the Load Test mode sends concurrent requests from the Rust side using the current request definition (concurrency 1–200, total requests 1–10000, bypassing UI IPC while still including scripts, assertions and client overhead), shows live progress and reports success rate, QPS, total time, average / P50 / P95 / P99 / max latency, status-code distribution, latency buckets and error samples; load-test traffic is never saved to history or written back to environment variables, and can be stopped at any time with statistics computed from completed samples.
- **Flow tests**: chain requests across steps with per-step assertion overrides, and extract variables from responses by JSONPath, header, status code or full body for later steps to reference.
- **Mock server**: a local axum HTTP server (port ≥ 1024) matching on method + path exactly or `/prefix/*` by prefix, with configurable status code, headers, body and delay, keeping the latest 200 hit logs; when the mock port is changed in Settings, any environment or global variable pointing at `http://127.0.0.1:<old port>` or `http://localhost:<old port>` is retargeted to the new port while keeping the path and query string.; the Mock mode on a request page filters and creates rules for the current request path and starts / stops the service and copies the mock URL directly; every response carries CORS headers with origin-specific rules: no `Origin` gets `*`, a loopback origin (localhost / 127.0.0.1 / [::1]) gets its origin echoed back with credentials allowed, and an external web origin deliberately gets no `ACAO` so the browser blocks cross-origin reads; browser preflight requests are answered with 204 without being written to the hit log.

### Docs & collaboration

- **API docs**: generate Markdown, OpenAPI 3.0 JSON and standalone static HTML per project with live preview; Markdown is shown as a rendered document view (headings, lists, tables, code blocks) in the app, OpenAPI includes `paths` / `parameters` / `requestBody` / `securitySchemes` / `responses` plus `x-assertions` extensions, and HTML is a single file with inline styles ready to share; copy-all and export to `exports/` under the data folder are supported, sensitive auth values are masked while template variables are kept as-is.
- **Sharing and Git-workspace collaboration**: project data lives as text JSON files in a workspace directory as the single source of truth with SQLite serving as a rebuildable local index; the Share view keeps FNV-1a-checksummed share-package export and "import as new project" (auth fields always empty, imports always create a new project and remap test-case and flow references) with the old merge removed, while the Collaborate view uses a Git repository as its channel and supports creating, attaching and cloning workspaces plus status and diffs, commit, fast-forward-only pull with an explicit merge when diverged, push, per-file conflict resolution, history and restore, and workspace verification once collaboration is enabled; credentials are stripped into an encrypted local overlay (`.secret` ciphertext) under the application data directory and never written to repository files, and commits scan the staging area for credentials and dangling references; deleting a request in a non-collaborative workspace goes to the trash while in a collaborative workspace it removes the file and relies on Git history; the change log is retired in favor of Git commits.
- **Import & export**: import auto-detects apistudio, Postman v2.1, OpenAPI 3 and Swagger 2 (including `$ref`, `allOf` and sample body generation), creates a new project and reports a warning summary; export supports the native `apistudio` JSON and Postman Collection v2.1.
- **cURL & code generation**: parse `curl` commands into requests, or generate sample code for the current request in 16 languages / formats inside a right-side drawer (cURL, HTTP, PowerShell, JavaScript fetch / axios, Python requests, Java HttpClient / OkHttp, Kotlin OkHttp, C# HttpClient, PHP cURL, Ruby Net::HTTP, Go net/http, Rust reqwest, Swift URLSession, Dart http), grouped by ecosystem, remembering the last choice and substituting current environment variables.

### Desktop experience

- **Appearance & language**: light / dark themes driven by CSS variables across the whole UI, following the system `prefers-color-scheme` on first launch; the Chinese / English interface covers every view, component, dialog and notice, switchable from the top bar or Settings and syncing `<html lang>`.
- **System tray & close behavior**: the window close button follows a persisted preference, defaulting to asking each time (minimize to tray / exit directly / cancel, with a remember-my-choice checkbox); once Minimize is chosen, every close hides directly to the tray; left-click restores and focuses the main window, right-click offers Show main window and Exit, and the preference lives in `window.json` in the data folder and can be changed under Settings → Window & tray.
- **Online update**: built on the official `tauri-plugin-updater`, first check 8 seconds after launch and every 6 hours afterwards; new versions are downloaded in the background by default and verified with minisign, then parked in Ready until the user confirms install & restart, with auto-check / auto-download switches, manual check, retry, download progress and release notes.
- **About & License**: the status bar exposes About and License entries; About shows the logo, version, platform, author contacts, data folder, copyright notice and the online update card, while License shows the compile-time embedded MIT text with one-click copy.

## Quick start

### Download & install

Download the installer for your platform (NSIS installer on Windows) from [GitHub Releases](https://github.com/UncleNiu-QingqiuHu/qingqiuhu-apistudio/releases) and run it; data lives in the `Data` folder next to the executable by default, so copying the whole application folder (or just the `Data` folder) carries everything with it when only the default workspace is in use.

### Run from source

Rust 1.85+ (edition 2024, developed on 1.95), Node 22 and pnpm 10 are required, and Windows additionally needs the WebView2 Runtime (usually preinstalled on Windows 10/11):

```bash
pnpm install
pnpm tauri dev          # development mode (real Tauri runtime)
pnpm dev:mock           # in-browser verification: open http://localhost:1420/mock.html
pnpm build              # type-check and build the frontend only (vue-tsc --noEmit && vite build)
pnpm tauri build        # package the installer
```

For Rust checks and unit tests run `cd src-tauri && cargo check && cargo test`. See [Development & build](#development--build) for details.

### Enable Xiaoqing Assistant

Fill in a Base URL, API key and model name compatible with the OpenAI Chat Completions protocol under Settings → Xiaoqing Assistant model (OpenAI, DeepSeek, Qwen compatible mode, Ollama, vLLM, etc.), click Test connection to confirm it works, then expand the Xiaoqing Assistant panel on the right to create and edit requests, send calls, run tests and flows from the conversation, with the composer's model dropdown listing only real models fetched from the provider's /models endpoint after clicking Refresh models in Settings, the thinking-effort (low / medium / high / max, default medium) dropdown saving to settings, a 300K / 600K / 900K context window selector (default 600K), a circular paper-plane send button and a drag handle on top of the composer to resize it; to let external AI clients drive it instead, configure the stdio entry as described in [MCP server](#mcp-server).

### First launch & built-in examples

The first launch (a newly created database) creates a Default Project and pins an "Example requests" group at the top of the tree with six example requests (user list, user detail, create user, update user, delete user, current user) plus six matching mock rules, and the default environment comes with `baseUrl=http://127.0.0.1:3658` and `token=demo-token`; a database upgraded from an older version without the examples marker gets its examples seeded once together with those two environment variables, examples are written only once so they are not re-added after the user deletes them and existing projects never receive extra business data. Once the built-in mock server is started the example requests run and pass their assertions without internet access.

## MCP server

MCP offers two equivalent entry points, pick either:

1. Main executable with the `--mcp` flag: `qingqiuhu-apistudio.exe --mcp`
2. Standalone binary: `apistudio-mcp.exe`

Both share the same data folder with the desktop app: workspace files are the single source of truth and `qingqiuhu-apistudio.db` is a rebuildable local index (by default in the `Data` folder next to the executable, falling back to the `Data` subfolder of the user data folder when the program folder is not writable), and the `APISTUDIO_DB` environment variable can point to another index database. Protocol version negotiation supports `2025-11-25`, `2025-06-18`, `2025-03-26` and `2024-11-05`; diagnostic logs go to stderr only and stdout carries JSON-RPC frames only.

Client configuration example (the `mcpServers` field in Claude Code / Cursor / Cline / Cherry Studio, etc.):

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

Or use the standalone executable:

```json
{
  "mcpServers": {
    "qingqiuhu-apistudio": {
      "command": "C:\\path\\to\\apistudio-mcp.exe"
    }
  }
}
```

The in-app Settings → MCP server page generates a ready-to-copy configuration JSON based on the current executable path.

**Credentials are masked at the MCP boundary by default**: tool results pass through a shared redactor that replaces the five auth fields (`bearer_token`, `basic_username`, `basic_password`, `api_key_value`, `oauth2_token`), `secret=true` environment variables, key/value rows whose key name hits a sensitive keyword (`authorization`, `token`, `password`, `secret`, `api_key`, `apikey`, `cookie`) and sensitive query values in URLs with `******`; `generate_code` emits `{{variable}}` placeholders instead of resolving real credentials. Only after the user explicitly enables "Allow MCP to read plaintext credentials" in Settings → Credential protection (off by default) do read-class tools (`get_api`, `list_environments`, `parse_curl`, `generate_code` with `resolve_secrets=true`) return plaintext; execution and write tools never echo credentials regardless of the switch.

The 20 available tools are: `list_projects`, `create_project`, `list_tree`, `get_api`, `create_api`, `update_api`, `delete_api`, `send_request`, `list_environments`, `upsert_environment`, `run_test_suite`, `run_flow`, `list_history`, `search_apis`, `generate_code`, `import_openapi`, `parse_curl`, `mock_status`, `mock_start` and `mock_stop`.

## Data storage

- The data model: plain-text workspace files are the single source of truth (the default workspace sits under `workspace/` in the data folder), while the index database `qingqiuhu-apistudio.db` (SQLite, WAL mode) sits alongside `update.json` (online update preferences) and `window.json` (close-behavior preference) in the `Data` folder next to the executable, and runtime logs are written to daily files under `Data/logs/` (kept for 14 days); if you only use the default workspace, copying the whole `Data` folder migrates or backs up everything, and Git workspaces attached or cloned to other paths must be backed up separately;
- When the program folder is not writable (for example installed under Program Files, inside a macOS `.app` bundle or on a read-only mount), the app falls back to the `Data` subfolder under the system user data folder automatically and the About page shows the current mode;
- On the first launch with the `Data` layout, if `Data` has no database yet while the legacy executable folder or the legacy user data folder does, the database, `workspace/`, `local-secrets/`, `keystore/` and the two preference files are copied over while the original folder is kept untouched, and the About page shows a notice;
- The `APISTUDIO_DB` environment variable can point the database elsewhere (tests and multiple instances), and both the GUI and the MCP process follow the same rule;
- Multi-statement writes (deleting a project / folder / request / environment / test case, history insertion and trimming, environment merging, etc.) run inside a `BEGIN IMMEDIATE` transaction and roll back as a whole on any failure; when the GUI and MCP processes contend for the lock, writes retry up to 6 times with exponential backoff starting at 25 ms, with a 15-second `busy_timeout`.

### Credential protection (what is encrypted)

- **Encrypted scope**: the five `AuthConfig` fields (`bearer_token`, `basic_username`, `basic_password`, `api_key_value`, `oauth2_token`) on requests plus project / folder shared params, environment variables marked as secret (`secret=true`), and the Xiaoqing Assistant model API key (`settings.agent.api_key`, always blank inside `meta.settings`; its ciphertext lives in `local-secrets/_global/<scope uid>.secret`). Everything else stays plaintext by design, including unmarked environment variables, Header / Query / Cookie / Body key-value rows (even with token-like names), global variables, mock rules, ordinary query parameters in history URLs and scripts / descriptions.
- **Single ciphertext copy**: credential ciphertext lives only in `<data dir>/local-secrets/<workspace id>/<entity uid>.secret` and the global settings scope `local-secrets/_global/<scope uid>.secret` (model API key); SQLite index columns (`apis.spec`, `environments.vars`, `projects.shared`, `folders.shared`) and workspace files store only stripped definitions, and the Rust read layer decrypts and hydrates them in memory. Plaintext index rows disappear with the schema v8 rebuild, while legacy plaintext `local-secrets/*.json` files and plaintext shared auth in old project / folder files are migrated into `.secret` ciphertext at startup or on reindex and rewritten in stripped form.
- **Ciphertext format**: `enc:v1:<base64url(nonce||ciphertext||tag)>` using XChaCha20-Poly1305 with a random 24-byte nonce per write and AAD binding workspace uid + entity uid + field name, so ciphertext copied to another entity fails to decrypt; decryption failures raise an explicit error naming the entity and field instead of silently falling back to empty or plaintext.
- **Master key**: one 32-byte random key per data directory under `<data dir>/keystore/`, protected by DPAPI on Windows (current user, `master.key.dpapi`), the macOS keychain (item name scoped by a hash of the data directory path), or a 0600 file on Linux (isolating only other OS accounts, stated plainly in the UI). A missing or corrupt master key never triggers silent regeneration: the app refuses and asks you to clear workspace credentials and re-enter them; moving to another machine or user profile requires re-entering credentials. If the model API key cannot be decrypted the app still starts, shows a red warning in Settings and keeps the existing ciphertext untouched rather than falling back to plaintext; legacy databases (schema 7/8) automatically migrate their plaintext model API key into the encrypted overlay when rebuilt.
- **Settings → Credential protection**: shows the current master-key backend and readiness, the default-off "Allow MCP to read plaintext credentials" switch, Clear workspace credentials (which also removes the global encrypted override of the model API key) and Rebuild master key (only allowed while no encrypted credentials exist).

## Tech stack

- **Frontend**: Vue 3.5 (`<script setup lang="ts">`), Pinia 4, Vite 8, TypeScript 6, vue-tsc 3, `@tauri-apps/api` 2
- **Backend**: Tauri 2, tokio 1, reqwest 0.13 (`rustls-no-provider` + `rustls 0.23 ring`), rusqlite 0.44 (bundled), boa_engine 0.22, axum 0.8, serde / serde_json, chrono, uuid, base64, urlencoding, regex
- **Toolchain**: Rust 1.85+ (edition 2024), Node 22, pnpm 10
- The version in `package.json` is the single source of truth; after changing it run `pnpm version:sync` to sync `Cargo.toml`, `tauri.conf.json` and `Cargo.lock`

## Project layout

```
docs/screenshots/           Screenshots used by the README preview (1600×1000)
docs/cicd-release.md        CI/CD release notes (pipeline, secrets, release SOP and rollback)
.github/workflows/          ci.yml (three-OS tests, clippy and version check) and release.yml (four-platform release on v* tags)
assets/                     Code-signing root certificate QingqiuhuCodeSignRootCA.cer distributed with each Release
scripts/                    Version sync sync-version.mjs, release helper scripts/ci/release.mjs, Windows signed build sign-release.ps1, icon generator gen-icons.py
src/                        Vue 3 frontend
  App.vue                   App shell: top bar, navigation, request tree and global dialogs
  api.ts / types.ts         Typed wrappers for Tauri commands and model types
  i18n/                     Chinese / English dictionaries split by domain (common / request / agent / settings / ...) and language switching
  theme.ts / styles.css     Light / dark theme state and global styles
  updater.ts                Online update state, event subscription and progress
  utils/markdown.ts         Lightweight Markdown renderer for the quick tour doc
  quickstart/               Built-in quick tour docs (quickstart.zh.md / quickstart.en.md)
  stores/app.ts             Pinia state (projects and per-project trees, environments, settings, etc.)
  components/               Shared components (KvEditor / MethodSelect / AuthEditor / AssertEditor /
                            ResponsePane / RequestTab / FolderNode / AiPanel / UpdaterCard)
  dialogs/                  Dialogs (CodeGenDialog / ImportDialog / ExportDialog)
  views/                    Views (quick tour, docs, share, collaboration, tests, flows, mock, history,
                            environments, trash, settings, about, license)
  dev/                      Dev-only mock backend loaded only by mock.html
mock.html                   In-browser preview entry for pnpm dev:mock
src-tauri/src/              Rust backend
  model.rs                  Domain models and defaults
  db.rs                     SQLite schema, CRUD, trash and legacy migration
  vault.rs                  Credential vault: encrypted overlay I/O, legacy migration, strip and hydrate
  redact.rs                 MCP / Agent output redaction and history URL masking
  variables.rs / script.rs / assert.rs   Variables, script sandbox (child-process isolation) and assertions
  http.rs / runner.rs       Request execution (with per-project cookie jar) and test / flow runners
  mock.rs / docs.rs / collab.rs / cookies.rs / perf.rs
                            Local mock (with CORS), docs generation, file-based collaboration, project cookie jar and Rust-side load test
  convert.rs / tools.rs / agent.rs / mcp.rs
                            cURL parsing and code generation, Agent / MCP tools, model loop and stdio server
  runtime.rs / commands.rs / tray.rs / updater.rs / about.rs
                            Runtime and data folder, Tauri commands, tray, online update and About info
  bin/apistudio_mcp.rs      Standalone MCP binary
  lib.rs / main.rs          Library entry and main program entry
  crates/qqhu-codesign/     Pure-Rust Authenticode / RFC 3161 code-signing library and qqhu-codesign CLI
  crates/qqhu-secret/       Master-key storage (DPAPI / Keychain / 0600 file) and XChaCha20-Poly1305 crypto
```

## Development & build

```bash
pnpm install                                # install frontend dependencies
pnpm tauri dev                              # development mode (real Tauri runtime)
pnpm dev:mock                               # in-browser verification: open http://localhost:1420/mock.html
pnpm build                                  # frontend type-check and build (vue-tsc --noEmit && vite build)
pnpm tauri build                            # package the installer
cd src-tauri && cargo check && cargo test   # Rust checks and unit tests
```

- `pnpm dev:mock` serves the dev-only mock backend in `src/dev/` so every view can be verified in a regular browser without starting Tauri, and the `pnpm build` output contains no mock code.
- Views call Tauri commands through `src/api.ts`; commands are defined in `src-tauri/src/commands.rs`, and the GUI and MCP share the `Core` runtime in `src-tauri/src/runtime.rs`.
- App icons and installer artwork: `public/logo.svg` plus the PNG, ICO, ICNS, `Square*Logo.png` and `StoreLogo.png` sets and the NSIS / WiX images under `src-tauri/icons/` are all generated by `python scripts/gen-icons.py` (requires Pillow, not a runtime dependency); after replacing the icons, run `touch src-tauri/build.rs` (or `cargo clean -p qingqiuhu-apistudio`) before packaging so Cargo recompiles the Windows resources, otherwise the main executable keeps the old icon (the NSIS installer reads `icon.ico` directly and is unaffected).

## Tests

- **Frontend walkthrough**: using the dev mock backend from `pnpm dev:mock`, Playwright (Chromium) verifies every view's buttons, tabs, dialogs, error branches and theme / language switching, and checks for horizontal overflow at 1360×760 and 1600×1000.
- **Rust unit tests**: cover variable substitution and dynamic variables, assertions and JSONPath, the script sandbox (`pm.*`, loop limit and child-process isolation), HTTP execution (local one-shot TCP server verifying variables / auth / cookie / query / assertions, form + Basic, 2 MB truncation, invalid URLs, cookie jar round-trips and per-project isolation), mock matching and CORS preflight, Rust-side load-test statistics, Agent write-tool approval, cURL parsing, import/export round-trips, MCP protocol methods, SQLite migration and trash, online update preferences and status serialization, and close-behavior enums; CI additionally runs `cargo clippy --workspace --all-targets -- -D warnings` on the Ubuntu job.

## Releasing & online update

- Automated releases: pushes to `main` and pull requests run `.github/workflows/ci.yml` (version consistency check, frontend type-check and build, Rust clippy on Ubuntu and the full workspace test suite on Windows / Ubuntu / macOS Intel), while pushing a `v*` tag runs `.github/workflows/release.yml` (the `verify` job checks the tag, the four version locations and the CHANGELOG entry; `build` builds all four platforms in parallel, completing Authenticode signing and update signing on Windows; `publish` merges `latest.json` and creates or updates the GitHub Release marked `latest`, then verifies the signatures and assets of all four platforms online); the full pipeline, secrets list, release SOP and rollback steps live in [docs/cicd-release.md](docs/cicd-release.md);
- Update manifest URL: `https://github.com/UncleNiu-QingqiuHu/qingqiuhu-apistudio/releases/latest/download/latest.json`, overridable with `APISTUDIO_UPDATE_ENDPOINT` for internal mirrors or canary builds;
- Signature verification: `plugins.updater.pubkey` in `src-tauri/tauri.conf.json` embeds the minisign public key, and `requireSignedVersion` requires the manifest version to match the trusted version recorded in the package signature, so a mismatched signature or incomplete download never reaches the installable state;
- Update signing key and code-signing assets: the update signing key is the password-protected `.keys/updater-v2.key` (password in `.keys/updater-v2.key.pass`) and the Windows code-signing PFX is `.keys/codesign-ci.pfx` (password in `.keys/codesign-ci.pfx.pass`); both are excluded by `.gitignore` and must never be committed, and CI injects them through the four repository secrets `TAURI_SIGNING_PRIVATE_KEY`, `TAURI_SIGNING_PRIVATE_KEY_PASSWORD`, `QQHU_CODESIGN_PFX_BASE64` and `QQHU_CODESIGN_PFX_PASSWORD`; losing the key or password means installed users can no longer receive updates, so keep an offline backup in a password manager;
- Code signing: the Windows main executable, NSIS installer and the NSIS uninstaller (`uninstall.exe`, signed at compile time through Tauri's `!uninstfinalize` hook) are signed with the in-repo `qqhu-codesign` and the self-signed root CA `Qingqiuhu Digital Signature Root CA`; the root certificate `assets/QingqiuhuCodeSignRootCA.cer` ships with every Release asset, and only after domain machines deploy it to "Trusted Root Certification Authorities" via GPO will UAC and Explorer show a trusted publisher, otherwise Windows reports an unknown publisher;
- Installation: on Windows the NSIS installer overwrites in `passive` mode and takes over after the process exits; on macOS / Linux the app restarts automatically after installation;
- Release steps: bump the version only in `package.json` and run `pnpm version:sync` (syncing `src-tauri/Cargo.toml`, `src-tauri/tauri.conf.json` and `src-tauri/Cargo.lock`), add a `## [<version>] - <date>` section at the top of `CHANGELOG.md`, commit and push to `main`, wait for CI to go green, then run `git tag -a v<version> -m "v<version>" && git push origin v<version>`; the Release workflow completes the four-platform build, signing, manifest merge and publish without any local packaging or upload;
- Local pre-flight: `node scripts/ci/release.mjs check --tag v<version>` verifies version consistency before tagging, and `scripts/sign-release.ps1` rehearses the complete Windows signed build locally (pass `-VerifyUninstaller` to silently install the bundle into a temp folder and verify the generated `uninstall.exe` signature) (`--no-bundle` build → write NSIS bundle marker → sign payload → package with `--no-binary-patching` → sign installer → recompute the update `.sig`).

## Contributing

- Report bugs and suggest features via [GitHub Issues](https://github.com/UncleNiu-QingqiuHu/qingqiuhu-apistudio/issues), including reproduction steps, OS version and logs where possible;
- To contribute, fork the repo and work on a separate branch, make sure `pnpm build`, `cargo clippy --workspace --all-targets -- -D warnings` and `cargo test --workspace` pass before submitting, and follow the repository's `feat:` / `fix:` / `chore:` commit style.

## License

Released under the MIT License; see [LICENSE](LICENSE) in the repository root for the full text, or view and copy it from the License page inside the app.
The app icon uses the Iconify `thesvg:new-api` glyph ([theSVG](https://github.com/glincker/thesvg) collection, MIT License) on the same teal gradient rounded tile as qingqiuhu-linkforge, generated by `scripts/gen-icons.py` in this repository.
