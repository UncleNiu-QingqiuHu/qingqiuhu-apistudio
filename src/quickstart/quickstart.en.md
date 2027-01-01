# Quick tour of Qingqiuhu ApiStudio

Qingqiuhu ApiStudio is a local-first API debugging and collaboration workbench with a built-in Xiaoqing Assistant: requests, scripts, tests and storage all run on the Rust side, Xiaoqing Assistant on the right can create requests, send calls, run tests and tidy up docs from a conversation, and all data stays in the local `Data` folder (workspace text files are the single source of truth and SQLite is only a rebuildable local index).

## What is Qingqiuhu ApiStudio?

Built with Rust + Tauri 2 and Vue 3, Qingqiuhu ApiStudio brings request editing, environments, scripts and assertions, automated tests, flow tests, a local mock server, API docs and team collaboration into one desktop app; the left sidebar lists requests by project, the middle shows request editing and responses, the right side hosts a collapsible Xiaoqing Assistant, and all business data lives in the `Data` folder next to the executable (the `qingqiuhu-apistudio.db` SQLite file is a rebuildable WAL-mode index and runtime logs are written to daily files under `Data/logs`) with no cloud service involved.

- Request editing covers 7 HTTP methods plus Params, Headers, Cookies, Auth (none / Bearer / Basic / API Key / OAuth2) and 9 body types, with `{{variable}}` placeholders and pre-request / post-response scripts.
- The built-in Xiaoqing Assistant speaks the OpenAI Chat Completions protocol and points to DeepSeek (`https://api.deepseek.com`) by default: fill in a DeepSeek API key in Settings, click Refresh models and pick a model from the dropdown; OpenAI, Qwen compatible mode, Ollama, vLLM and others work by changing the Base URL, and Xiaoqing Assistant shares the same 20 tools with the stdio-only MCP server; full user documentation lives on the GitHub Wiki: https://github.com/UncleNiu-QingqiuHu/qingqiuhu-apistudio/wiki .
- Deleting a request moves it to the trash for 90 days instead of erasing it immediately, and it can be restored or purged from Trash in the right side of the status bar.

## Send a request quickly

1. Click any existing request in the tree on the left, or select the target project and use "+ New ▾ → New request" at the top of the tree to create one.
2. Pick a method and fill in the URL; URL, Params, Headers and Body all accept environment placeholders such as `{{baseUrl}}` and `{{token}}`.
3. Switch environments from the top bar dropdown, or manage environment and global variables in the Variables view; variables with the same name resolve as global < environment < runtime.
4. Click "Send" in the top right (shortcut Ctrl+Enter); the response area shows the status code, duration, size and the formatted body.
5. Click "Save" to keep the request in the tree; recent requests show up in the Recent drawer at the top of the navigation rail and in History.

## Design & mock

Start by organising requests into projects and folders in the left tree, saving method, URL, parameters, headers, body and assertions so the definitions become the team's shared API design; then wire up local fake data in the Mock view so frontend work no longer waits on backend deliveries.

- A mock rule carries name, method, path, status code, response headers, response body and delay; paths match exactly or by prefix such as `/prefix/*`.
- After clicking "Start server", rules are served by a local axum server (port ≥ 1024, default 3658) and the latest 200 hit logs appear in the Mock view.
- The pinned "Example requests" group points at `{{baseUrl}}`, the built-in mock address, so its requests run and pass their assertions without internet access once the mock server is started.
- Changing the mock port in Settings automatically retargets environment and global variables that pointed at the old local port while keeping the path and query string.

## Debugging

Assertions, scripts and the response viewer are the core of debugging: encode reproducible checks into each request so every later change can be verified in one run instead of eyeballing the response.

- Pre-request and post-response scripts support Postman-style `pm.*` including `pm.variables`, `pm.environment`, `pm.globals`, `pm.request`, `pm.response`, `pm.test`, `pm.expect` and `console.log`, which is handy for signing, extracting response fields and writing them back to environment variables.
- Declarative assertions cover status code, duration, response body, JSONPath and response headers, and their results appear live in the Test results tab.
- The response area switches between Pretty, raw text and an HTML preview, shows response headers and parsed cookies, and lets you inspect the actual request sent after variable substitution.
- When tracking an issue, replay a call from Recent or History and read the script output in the Console tab.

## One-click load testing

Switch to Load Test in the mode bar at the top of the request page, set concurrency (1–1000) and total requests (1–100000) and click Start: the panel fires concurrent requests using the current request definition, shows live progress, and reports success rate, QPS, total time, average latency and P50 / P95 / P99 / max latency, together with status-code distribution, latency buckets and error samples.

- Load-test traffic is not written to request history and does not write back environment variables, so regular debugging records and variable values stay clean.
- You can click Stop at any time; statistics are still computed from the samples already completed.
- To validate response content, switch to Cases and turn the current assertions into repeatable test cases.

## Automated tests

The Automated tests view manages test cases and test suites: a test case binds one request, one environment and optional assertion overrides, runs on its own and reports each assertion result; a test suite groups multiple cases, runs them in a batch and reports pass status, duration and failure reasons case by case.

The Flow tests view chains multiple requests into one business flow; each step can override assertions and extract variables by JSONPath, header, status code or full body for later steps to reference via `{{variable}}`, which suits login → query → create → delete style scenarios with dependencies.

Suites and flows can also run headless in continuous integration: `apistudio-mcp --run <workspace> --suite <name>` reports the outcome through exit codes (0 pass, 1 assertion failure, 2 broken workspace, 3 bad arguments, 4 missing credentials, 5 execution error) so GitHub Actions and similar CI systems can gate merges; this repository's own `.github/workflows/ci.yml` dogfoods `--run` against a smoke workspace.

## API docs

The Docs view generates three formats per project on the fly: Markdown, OpenAPI 3.0 JSON and standalone static HTML. The docs cover the table of contents, request groups, parameter tables, request bodies, auth, assertions and scripts; sensitive values such as auth headers are masked automatically while template variables like `{{token}}` are kept as-is.

- Markdown fits code repositories and wikis, while OpenAPI 3.0 can be consumed directly by any tool that supports the specification.
- HTML is a single file with inline styles, readable by colleagues in any browser.
- "Copy all" and "Export file" are both available; exported files land under `exports/` in the data folder and can be revealed in the file manager or opened from the export folder.

## How to share and collaborate?

There are two ways to hand a project to teammates or external partners.

Sharing covers one-off hand-offs to people without repository access: in the Share view click "Generate share package" to pack the project's folders, requests, mock rules, test cases and suites, flows and workspace environments into a JSON file with an FNV-1a checksum, where auth fields and environment variables marked secret stay empty; the recipient picks a target workspace in the Share view and clicks "Import as new project", which generates fresh uids for every entity and remaps test-case and flow references without touching any existing project or creating a Git commit.

Collaborating covers continuous sync inside a team: in the Collaborate view create, attach or clone a workspace directory, which is itself a Git repository, and the JSON files laid out in a mirror tree are the single source of truth while SQLite only serves as a local index; a workspace without Git is non-collaborative so deleted requests go to the trash, while enabling collaboration via `git init` makes deletion remove files directly and rely on Git history for rollback; once enabled you can inspect changes and conflicts, commit with a message, pull with fast-forward only and merge explicitly when diverged, push, resolve conflicts file by file and restore files from history, while credentials never enter repository files and stay in a local overlay under the application data directory, and commits scan the staging area for credentials and verify dangling references first.

## Best practices

- Manage `baseUrl`, `token` and tenant identifiers with environment variables, keep development and production values in separate environments, and never hard-code domains, secrets or accounts in requests.
- Group requests by project and folder and name them by action plus object, such as "List users" or "Create order", so docs generation and search stay readable.
- Add assertions to critical requests and include them in test suites, turning integration know-how into repeatable regression checks instead of chat logs; hook the suites into a CI gate with `apistudio-mcp --run` so regressions are blocked before merging.
- Let Xiaoqing Assistant handle repetitive work: adding descriptions and assertions in bulk, importing requests from OpenAPI, summarising failing cases; integrate external tools through the MCP server into Claude Code, Cursor and similar clients.
- For team collaboration export a share package or OpenAPI document before merging and always review the preview and checksum; deleted requests stay in the trash for 90 days and can be restored from Trash in the status bar.
