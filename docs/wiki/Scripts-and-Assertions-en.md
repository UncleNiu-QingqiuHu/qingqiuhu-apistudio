[中文](<Scripts-and-Assertions>) · [English](<Scripts-and-Assertions-en>)

# Scripts & assertions

The core idea of debugging: encode reproducible checks into each request so every later change can be verified in one run instead of eyeballing responses.

## Pre-request / post-response scripts

Each request can carry a pre-request script (runs before sending) and a post-response script (runs after the response), with Postman-style `pm.*` syntax:

| API | Purpose |
|---|---|
| `pm.variables` / `pm.environment` / `pm.globals` | Read/write the three variable levels (`.get(key)` / `.set(key, value)`) |
| `pm.request` | Access the outgoing request definition |
| `pm.response` | Access the response: status, headers, body, duration |
| `pm.test(name, fn)` | Define a test with chained `pm.expect` assertions |
| `console.log(...)` | Output to the Console tab in the response pane |

Typical patterns: compute a signature in the pre-request script and write it to a header; extract fields via `pm.response.json()` in the post-response script and store them as environment variables (e.g. a login token) for later requests.

Scripts run in a pure-Rust sandbox (boa_engine) on the Rust side — no embedded V8/Node — with loop limits and isolation protections.

## Declarative assertions

The Assertions tab offers code-free checks covering:

- Status code (equals / range)
- Duration (under X ms)
- Response body (contains / equals / JSONPath comparison)
- Response headers (exists / equals)

Results appear live in the Test results tab of the response pane.

## Debugging tips

- Use "Actual request" to verify the real URL and headers after substitution when a `{{variable}}` seems not to resolve.
- Replay from Recent or History to reproduce issues and read script logs in the Console tab.
- Once key checks become assertions, promote them into test cases for [automated testing](<Testing>) regression.
