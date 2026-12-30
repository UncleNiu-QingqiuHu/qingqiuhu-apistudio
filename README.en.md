# Qingqiuhu ApiStudio (qingqiuhu-apistudio)

[简体中文](README.md) | **English**

A local API debugging and collaboration workbench built with Rust + Tauri 2 + Vue 3. It replicates ApiPost's core workflow 1:1 (projects / folders / request tree, request editing, environments, scripts and assertions, automated tests, flow tests, mock server, history, import/export and code generation), and additionally ships a built-in **API Agent** and an **MCP server (stdio only, no HTTP port listening)**.

## Why build our own

ApiPost is an Electron shell with a bundled Chromium + Node.js, and its renderer memory only grows during long sessions. This project moves the request pipeline, script sandbox and storage entirely to the Rust side, leaving the WebView as a pure UI layer:

- HTTP requests are sent by `reqwest 0.13` (rustls + ring, no OpenSSL / cmake dependency) + Tokio, never touching the JS heap;
- Response bodies are streamed; anything beyond 2 MB is counted and truncated, so the frontend always receives a safe copy;
- The script sandbox uses pure-Rust `boa_engine 0.22`, with no embedded V8 / Node;
- All business data lives in a single SQLite file (WAL), shared by the GUI and the MCP server.

## Feature overview

| Module | Capabilities |
|---|---|
| Projects & request tree | Multiple projects, unlimited folder depth, stable ordering that does not drift; create / rename / delete with confirmation before deletion; a single \"+ New ▾\" dropdown at the top of the tree offers New request / New folder |
| Built-in examples | On first launch (a newly created database), six example requests (user list, user detail, create user, update user, delete user, current user) plus six matching mock rules are written under "Default project → 示例接口", and the default environment gets `baseUrl=http://127.0.0.1:3658` and `token=demo-token`; all examples target the built-in mock server, so they run and pass their assertions without internet access once the mock server is started, and are not re-added after the user deletes them; when the mock port is changed in Settings, any environment or global variable pointing at `http://127.0.0.1:<old port>` or `http://localhost:<old port>` is retargeted to the new port automatically |
| API docs | The Docs view generates Markdown, OpenAPI 3.0 JSON and standalone static HTML per project: Markdown covers TOC, folder groups, parameter tables, request bodies, auth, assertions and scripts; OpenAPI 3 covers `paths` / `parameters` / `requestBody` / `securitySchemes` / `responses` plus `x-assertions` extensions; HTML is a single file with inline styles that you can send to colleagues directly; supports copy-all and exporting to `exports/` under the data folder with reveal-in-folder and open-folder actions; sensitive auth headers are masked while template variables such as `{{token}}` are kept as-is |
| Team collaboration (local file-based) | The Collab view works without a server: export a share package with metadata (exporter, time, app version, FNV-1a checksum) covering the project, folders, requests, mock rules, test cases / suites, flows and the active or case-referenced environments, then copy it or save it as a file; importing first previews new / conflict / same items and the checksum, rejects packages whose checksum does not match, and lets you resolve conflicts by skipping (keep local), overwriting local or keeping both (package items get an "(imported)" suffix); merging remaps request, environment and test-case references automatically and records one merge entry; the change log automatically records local create, update, delete and merge operations on requests, folders, environments, mock rules, test cases / suites and flows, with the actor taken from the system user name (override with `APISTUDIO_ACTOR`) |
| Navigation & layout | The left main navigation bar (Requests / Docs / Collab / Tests / Flows / Mock / History / Variables) can be collapsed and expanded: the toggle sits at the bottom of the bar, collapsing shrinks it to 56px showing icons only with name tooltips, and the state is persisted in `localStorage`; a 36px status bar at the bottom of the main area matches the height of the request-tree footer ("N requests · M folders"), showing the current view and project name on the left and Trash / Settings / About / License entries on the right with the active one highlighted; the right AI panel is collapsed by default and resizable |
| Request editor | 7 HTTP methods; URL, Params, Headers, Cookies (per-row enable toggle + description), Auth (none / Bearer / Basic / API Key / OAuth2), 9 body types (none / json / xml / text / html / form-data / urlencoded / GraphQL / binary), pre-request script, post-response script, assertions |
| Recent menu | A Recent button at the top of the left navigation rail (above Requests) opens a popover listing the last 12 request history entries (method badge, name and URL); clicking an entry opens the matching request or opens it as a temporary request, and the header offers View all history to jump to the History view; clicking outside closes the popover |
| Trash | A trash entry (trash-can icon) sits to the left of Settings in the bottom status bar; deleted requests are soft-deleted into the trash and kept for 90 days by default, with entries older than 90 days cleaned up automatically on startup and when opening the trash (clearing test-case references); deleting a folder moves its requests into the trash as well; the Trash view lists method, name, URL, original folder, deleted time and remaining days, and supports restore (falls back to the project root when the original folder is gone and refreshes the tree), permanent delete and empty trash, with confirmation for the last two |
| Variables | Precedence: global < environment < runtime; `{{key}}` works in URL, Params, Headers, Cookies, Auth, Body and scripts; built-in `{{$timestamp}}`, `{{$isoTimestamp}}`, `{{$randomInt}}`, `{{$uuid}}`, `{{$randomString}}` |
| Scripts & assertions | Postman / ApiPost-compatible `pm.*` (`pm.variables / environment / globals`, `pm.request.*`, `pm.response.*`, `pm.test`, `pm.expect` chain assertions, `console.log`); declarative assertions cover status code, duration, response body, JSONPath and response headers |
| Response viewer | Status code / duration / size / truncation marker / actual request sent; Pretty, raw text, HTML preview (sandboxed iframe), response header table, Set-Cookie parsing, test results, console logs |
| Automated tests | Test cases (bound to a request + environment + assertion overrides, runnable individually) and test suites (batch-run multiple cases with per-case reports) |
| Flow tests | Chain requests across multiple steps, step-level assertion overrides, extract variables from responses (JSONPath / header / status code / full body) for later steps to reference via `{{variable}}` |
| Mock server | Local axum HTTP server (port ≥ 1024), exact match on method + path or `/prefix/*` prefix match, configurable status code, headers, body and delay, keeps the latest 200 hit logs |
| History | Records every request automatically (method, URL, status, duration, size), supports filtering, replay and clearing, auto-trimmed to the configured limit |
| Import & export | Export to the native `apistudio` JSON format or Postman Collection v2.1; import auto-detects apistudio / Postman v2.1 / OpenAPI 3 / Swagger 2 (including `$ref`, `allOf` and sample body generation), creates a new project and reports a warning summary |
| cURL parsing & code generation | Parse `curl` commands into requests; generate curl / fetch / axios / Python requests / Rust reqwest / Go code for the current request (with current environment variables substituted) |
| API Agent | OpenAI Chat Completions-compatible (OpenAI, DeepSeek, Qwen compatible mode, Ollama, vLLM, etc.), tool-calling loop with live event stream (`assistant_text` / `tool_call` / `tool_result` / `assistant`); docked in a right-side panel collapsed by default, expandable with a draggable divider (320–680px, width persisted in `localStorage`), keeping the conversation state across collapse / expand |
| MCP server | JSON-RPC 2.0 over stdio (newline-delimited, supports batches and notifications), implements `initialize`, `ping`, `tools/list`, `tools/call`, `resources/list`, `prompts/list`; shares the same 20 tools with the Agent |
| Appearance & language | Light / dark themes fully driven by CSS variables; the top workspace, left navigation rail and sidebar all follow the theme (light: rail `#f4f6fa`, sidebar white; dark: `#0b0f15` and `#131820`); one-click toggle in the top bar plus the Appearance card in Settings; first launch follows the system `prefers-color-scheme`, choice persisted in `localStorage`; Chinese / English UI covers all views, components, dialogs and store notices via ~550 entries in `src/i18n.ts`, switchable from the top bar EN / 中 button or the Settings card, syncing `<html lang>` and persisted |
| Layout | Root font size 14px, buttons / inputs uniformly 34px tall at 13.5px, tabs 14px; the left navigation rail (92px, 56px when collapsed) and sidebar (304px) span the full window height, the 54px top bar covers only the main area, and the version appears in the window title bar ("青丘湖 ApiStudio vX.Y.Z"), there is no tab bar above the main area; view grids use `minmax()` flexible columns and wrap at narrow widths; the Environments view has an environment list on the left and environment editing / global variables stacked on the right; main window defaults to 1600×1000, minimum 1360×760, centered on launch |
| Brand icon | `public/logo.svg` follows a unified 512×512 icon language: 112px rounded gradient plate, top-left highlight, bottom-right glow and subject shadow, keeping the twin-arc enclosure and central four-point star, deep-blue gradient plate with cyan-blue / pink-purple arcs; used as the page favicon and top-bar logo, and derives the full Windows / macOS icon set under `src-tauri/icons` via `pnpm tauri icon` |
| About & License | The bottom status bar exposes About and License entries: About shows the logo, version, platform, author contacts (clickable email / website / community / repository), data folder (one-click open), copyright notice and the online update card; License shows the compile-time embedded MIT license text with one-click copy |
| Close behavior & system tray | The window close button follows a persisted preference: default Ask pops up a choice dialog (minimize to tray / exit directly / cancel, with a remember-my-choice checkbox); once Minimize is chosen, every close hides directly to the tray; left-click the tray icon restores and focuses the main window, right-click menu offers Show main window and Exit; the preference is stored in `window.json` in the data folder and can be changed anytime under Settings → Window & tray |
| Online update | Built on the official `tauri-plugin-updater`: first check 8 seconds after launch, then every 6 hours; new versions are downloaded in the background by default and verified with minisign, then parked in Ready until the user confirms install & restart; supports auto-check / auto-download switches (stored in `update.json` in the data folder), manual check, retry download, download progress and release notes; the top bar shows a notice pill when an update is available / downloading / ready, jumping to the About page |

## MCP server (stdio, no HTTP port)

MCP offers two equivalent entry points, pick either:

1. Main executable with the `--mcp` flag: `qingqiuhu-apistudio.exe --mcp`
2. Standalone binary: `apistudio-mcp.exe`

Both read and write the same SQLite file as the desktop app (by default `qingqiuhu-apistudio.db` next to the executable, falling back to the user data folder when the program folder is not writable), and the `APISTUDIO_DB` environment variable can point to another database file. Protocol version negotiation supports `2025-11-25`, `2025-06-18`, `2025-03-26`, `2024-11-05`. Diagnostic logs go to stderr only; stdout carries JSON-RPC frames only.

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

MCP tool list: `list_projects`, `create_project`, `list_tree`, `get_api`, `create_api`, `update_api`, `delete_api`, `send_request`, `list_environments`, `upsert_environment`, `run_test_suite`, `run_flow`, `list_history`, `search_apis`, `generate_code`, `import_openapi`, `parse_curl`, `mock_status`, `mock_start`, `mock_stop`.

## Data storage

- The data folder lives next to the application executable by default: the main database `qingqiuhu-apistudio.db` (SQLite, WAL mode) sits alongside `update.json` (online update preferences) and `window.json` (close-behavior preference), so copying the whole folder migrates or backs up everything;
- When the program folder is not writable (for example installed under Program Files, inside a macOS `.app` bundle or on a read-only mount), the app falls back to the system user data folder automatically; the About page shows the current mode;
- On the first launch in program-folder mode, if the program folder has no database yet while the legacy user data folder does, the database and the two preference files are copied over, the original folder is kept untouched, and the About page shows a notice;
- The `APISTUDIO_DB` environment variable can point to another database file (tests and multiple instances); both the GUI and the MCP process follow the same rule;
- Multi-statement writes such as deleting a project / folder, deleting a request / environment / test case, inserting and trimming history, and merging environment variables run inside a `BEGIN IMMEDIATE` transaction and roll back as a whole on any failure; when the GUI and MCP processes contend for the lock, writes retry up to 6 times with exponential backoff starting at 25 ms, with a 15-second `busy_timeout`.

## Online update

Online update is orchestrated on the Rust side by `src-tauri/src/updater.rs`; the frontend only displays status on the About page and asks for confirmation:

- Update manifest URL: `https://github.com/UncleNiu-QingqiuHu/qingqiuhu-apistudio/releases/latest/download/latest.json` (override with the `APISTUDIO_UPDATE_ENDPOINT` environment variable for internal mirrors or canary builds);
- Signature verification: `plugins.updater.pubkey` in `src-tauri/tauri.conf.json` embeds the minisign public key, and `requireSignedVersion` requires the manifest version to match the trusted version recorded in the package signature; a mismatched signature or incomplete download never reaches the installable state;
- Signing key: stored locally at `.keys/updater.key` (ignored by `.gitignore`, never commit it); inject it into the build environment via `TAURI_SIGNING_PRIVATE_KEY` (and optional `TAURI_SIGNING_PRIVATE_KEY_PASSWORD`). Losing the private key means installed users can no longer receive updates, so back it up in a password manager / CI secret;
- Installation: on Windows the NSIS installer overwrites in `passive` mode and takes over after the process exits; on macOS / Linux the app restarts itself after installation;
- Release flow: bump the `package.json` version and run `pnpm version:sync`, set `TAURI_SIGNING_PRIVATE_KEY` and run `pnpm tauri build` to produce the installer and `.sig`, then run `pwsh scripts/make-update-manifest.ps1 -Notes "<release notes>"` to generate `latest.json`, and upload the installer (renamed to the ASCII asset name printed by the script when the file name contains non-ASCII characters), the `.sig` and `latest.json` together to the `v<version>` GitHub Release (do not mark it as prerelease, otherwise `releases/latest` will not point to it).

## Tech stack & versions

- Toolchain: Rust 1.95 (edition 2024, MSRV 1.85), Node 22, pnpm 10
- Backend: `tauri 2`, `reqwest 0.13` (`rustls-no-provider` + `rustls 0.23 ring`), `rusqlite 0.44` (bundled), `tokio 1`, `boa_engine 0.22`, `axum 0.8`, `serde` / `serde_json`, `chrono 0.4`, `uuid 1`, `base64 0.23`, `urlencoding 2`, `regex 1`
- Frontend: `vue 3.5.48` (`<script setup lang="ts">`), `pinia 4.1.1`, `vite 8.4.6`, `@vitejs/plugin-vue 6.1.2`, `typescript 6.0.3`, `vue-tsc 3.4.5`, `@tauri-apps/api 2.13.0`, `@tauri-apps/cli 2.13.1`
- The version number in `package.json` is the single source of truth; after changing it run `pnpm version:sync` to sync `Cargo.toml`, `tauri.conf.json` and `Cargo.lock`

## Project layout

```
src/                     Vue 3 frontend
  App.vue                Top bar, navigation, collection tree and global dialogs
  api.ts                 Typed wrappers for all Tauri commands
  types.ts               Types mirroring the Rust models one-to-one
  i18n.ts                Chinese / English dictionary with t() and locale switching
  theme.ts               Light / dark theme state, application and persistence
  styles.css             Global styles and light / dark CSS variable palettes
  stores/app.ts          Pinia state (projects, environments, tabs, settings)
  updater.ts             Online update status singleton, event subscription, download progress and byte formatting
  components/            KvEditor / MethodSelect / AuthEditor / AssertEditor / ResponsePane / RequestTab / FolderNode / AiPanel / UpdaterCard
  dialogs/               CodeGenDialog / ImportDialog / ExportDialog
  views/                 TestsView / FlowsView / MockView / HistoryView / EnvironmentsView / SettingsView / AboutView / LicenseView
  dev/                   Dev-only mock backend (mockBackend.ts / mockBoot.ts), loaded only by mock.html
mock.html                Dev entry for running the frontend in a regular browser with pnpm dev:mock
src-tauri/src/           Rust backend
  model.rs               Domain models and defaults
  db.rs                  SQLite schema v2, CRUD and legacy data migration
  variables.rs           Variable merging, placeholder substitution and dynamic variables
  script.rs              boa_engine sandbox and pm.* prelude
  assert.rs              Declarative assertions, JSONPath and extraction
  http.rs                Request building and execution, streaming reads and 2 MB truncation
  runner.rs              Test case / test suite / flow runner
  mock.rs                Local axum mock server
  convert.rs             cURL parsing, code generation, import and export
  tools.rs               20 tools shared by the Agent and MCP
  agent.rs               OpenAI-compatible tool-calling loop
  mcp.rs                 MCP stdio JSON-RPC server
  runtime.rs             Core runtime, data folder and settings
  about.rs               About metadata and the compile-time embedded license text
  tray.rs                Close-behavior preference (ask / tray / exit), system tray icon and window close interception
  updater.rs             Online update state machine, background scheduler, check / download / install and event broadcasting
  commands.rs            Tauri commands
  lib.rs / main.rs / bin/apistudio_mcp.rs
```

## Development & build

```bash
pnpm install
pnpm tauri dev          # Development mode (real Tauri runtime)
pnpm dev:mock           # In-browser verification: open http://localhost:1420/mock.html using the dev-only mock backend
pnpm build              # Type-check and build the frontend only (vue-tsc --noEmit && vite build); output contains no mock code
cd src-tauri && cargo check && cargo test
pnpm tauri build        # Package the installer
```

## Tests

- Frontend automated walkthrough: using the dev mock backend from `pnpm dev:mock`, Playwright (Chromium) verifies every view (including the About / License pages and the right-side AI panel expand / collapse) across buttons, tabs, dialogs, error branches and theme / language switching, and checks for horizontal overflow at 1360×760 and 1600×1000.
- Rust unit tests cover: variable substitution and dynamic variables, assertions and JSONPath, the script sandbox (pm.* behavior), HTTP execution (local one-shot TCP server verifying variables / auth / cookie / query / assertions, form + Basic, 2 MB truncation, invalid URLs), mock matching, cURL parsing, import/export round-trips, MCP `initialize` / `tools/list` / `tools/call` / unknown methods, as well as About / License metadata, online update preferences, phase and status serialization, and close-behavior enum parsing / serialization.

## License

Released under the MIT License. See `LICENSE` in the repository root for the full text, or view and copy it from the License page inside the app.
