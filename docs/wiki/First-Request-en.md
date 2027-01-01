[中文](<First-Request>) · [English](<First-Request-en>)

# Send your first request

## Layout

- **Left tree**: requests organized by project with unlimited folder nesting; "+ New ▾" at the top of the tree creates requests / folders; the sidebar width is draggable (220–560px, double-click to reset).
- **Center workspace**: an open-tabs bar on top, then the mode bar (Design / Debug / Cases / Load test / Mock), the request row (method + URL + Send) and parameter tabs.
- **Right Xiaoqing Assistant**: a persistent panel, collapsed by default, resizable via the divider; see [Using Xiaoqing Assistant](<AI-Agent-en>).

## Create and edit a request

1. Select the target project, then use "+ New ▾ → New request"; right-click a request to share, copy as cURL / Fetch, copy to another project, move, clone or delete.
2. Pick one of the 7 HTTP methods and fill in the URL; the protocol version (HTTP/1.1 or HTTP/2) can be toggled after the URL.
3. Configure Params, Headers, Cookies (per-line enable + description), Auth (none / Bearer / Basic / API Key / OAuth2) and 9 body types (none / JSON / XML / text / HTML / form-data / urlencoded / GraphQL / binary) as needed.
4. `{{variable}}` placeholders work in URL, Params, Headers, Cookies, Auth, Body and scripts; see [Environments & variables](<Variables-en>).

## Send and inspect the response

- Click "Send" in the top right (shortcut **Ctrl+Enter**); the response pane shows status code, duration, the negotiated HTTP protocol version, size and truncation marks.
- The body supports Pretty (line-numbered), raw text and an HTML preview inside a sandboxed iframe; very large responses fall back to plain text.
- Expand "Actual request" to verify the real URL and headers after variable substitution; the download button next to the status code saves the response as raw bytes to the system download folder (never overwriting existing files).
- Response headers with parsed Set-Cookie, test results and console logs are separate tabs in the response pane.

## Project and folder shared parameters

Projects and folders can define shared Headers, Query, Cookies and auth that child requests inherit when they have no same-named key:

- Priority is **request > subfolder > parent folder > project**; same-named keys override case-sensitively and can be blocked per request with a disabled row of the same name.
- Auth is all-or-nothing: choosing an auth method on the request overrides it, otherwise the nearest shared auth applies.
- The debug panel lists inherited entries with their source; sending, downloads, tests, flows and Agent calls all use the merged effective definition.

## History and recents

- Every request is logged with method, URL, status, duration and size; the History view supports filtering, replay, clearing and automatic trimming by a configurable count.
- The Recent drawer at the top of the navigation rail lists the latest 20 entries; clicking opens the request or replays it as a temporary request.

## Save and delete

- "Save" writes the request into the tree; unsaved tabs show an unsaved dot, and tab right-click offers clone, bulk close and save-all.
- Deleting moves requests to the **trash** (kept 90 days by default) where they can be restored or purged; see [FAQ](<FAQ-en>).
