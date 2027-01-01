[中文](<Variables>) · [English](<Variables-en>)

# Environments & variables

## Three-level precedence

Variables resolve as **global < environment < runtime**: runtime variables override environment variables, which override globals.

- **Globals**: baseline variables shared everywhere, maintained in the Variables view.
- **Environments**: switched from the top-bar dropdown; each project may define several environments (dev / prod, etc.) with different values — keep `baseUrl`, `token` and tenant identifiers in environments rather than hard-coded in requests.
- **Runtime**: written by pre-request / post-response scripts (e.g. extracting a token from a response) and valid within the current request chain.

## Placeholders

`{{key}}` works in URL, Params, Headers, Cookies, Auth and Body; scripts read values via `pm.variables.get('key')` and friends.

Built-in dynamic variables:

| Variable | Meaning |
|---|---|
| `{{$timestamp}}` | Current Unix timestamp (seconds) |
| `{{$isoTimestamp}}` | Current ISO 8601 time |
| `{{$randomInt}}` | Random integer |
| `{{$uuid}}` | Random UUID |
| `{{$randomString}}` | Random string |

## Secret flag

Environment values can be flagged as secret: flagged values go into encrypted storage, never appear in exports or share packages, and are masked as `******` in MCP / Agent output; see [Data & credential security](<Data-and-Credentials-en>).

## Cookie jar

- `Set-Cookie` values from responses are stored automatically and **isolated per project**; when no explicit Cookie header or tab is present, cookies are replayed to later requests on the same domain and path — handy after login flows.
- The jar lives in session memory only, **never on disk**; the Settings page shows the count and offers one-click clearing.

## Mock port linkage

Changing the mock port in Settings automatically retargets environment and global variables pointing at `http://127.0.0.1:<old port>` or `http://localhost:<old port>`, preserving the path and query string — no manual edits needed.
