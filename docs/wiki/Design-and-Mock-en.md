[中文](<Design-and-Mock>) · [English](<Design-and-Mock-en>)

# Design & local mock

## API design

Organize requests into projects and folders first, saving method, URL, parameters, headers, body and assertions — these definitions become the team's shared API design. The Design mode maintains descriptions, parameters, bodies and assertions in one place; request status (in development / completed / deprecated) is saved with the request to track progress.

Right-click menus on requests and folders also offer bulk actions: folder "Run all" executes every request in the folder tree under the current environment and summarizes pass/fail counts, and folder "Share" merges all requests into one OpenAPI 3.0 document on the clipboard.

## Local mock server

The mock server frees frontend work from waiting on backend delivery: configure local fake data in the Mock view.

- Each rule carries name, method, path, status code, response headers, body and delay; paths match **exactly** or by `/prefix/*` **prefix**.
- After clicking "Start server", rules are served by a local axum server (port ≥ 1024, default 3658) and the latest 200 hit logs appear in the view.
- Every response carries CORS headers with origin-specific rules: requests **without an Origin** get the wildcard `*`; a **loopback origin** (localhost / 127.0.0.1 / [::1]) gets its origin echoed back with credentials allowed; an **external web origin deliberately gets no ACAO** so browsers block cross-origin reads, preventing public web pages from probing the local mock server. Browser CORS preflights short-circuit as 204 and are not counted in hit logs.
- The Mock mode on a request page filters and creates rules by the current request path and can start/stop the server and copy the mock URL.
- Changing the mock port rewrites variables pointing at the old local port; see [Environments & variables](<Variables-en>).

## Learn the loop with example requests

The built-in "Example requests" group points at `{{baseUrl}}`, the built-in mock address: start the mock server, send away, and get fake data with passing assertions — no internet needed — the fastest way to understand the design → mock → debug loop.

While the backend is still being built, frontend develops against mock data; once ready, switch `baseUrl` in the environment from the mock address to the real service and the same definitions and assertions are reused as-is.
