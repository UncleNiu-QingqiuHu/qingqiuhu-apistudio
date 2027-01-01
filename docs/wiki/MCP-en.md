[中文](<MCP>) · [English](<MCP-en>)

# MCP for external clients

## What it is

The MCP server exposes the same 20 tools as **JSON-RPC 2.0 over stdio** (stdio only, no HTTP ports) to external AI clients — Claude Code, Cursor, Cline, Cherry Studio and more. Once connected, asking Cursor to "call the list-users endpoint" operates on the very same project, environment variables and data as the desktop app.

## Two entry points (pick either)

1. The main binary with `--mcp`: `qingqiuhu-apistudio.exe --mcp`
2. The standalone binary: `apistudio-mcp.exe`

Both share **the same data folder** with the desktop app: workspace files are the single source of truth and `qingqiuhu-apistudio.db` is only a rebuildable local index (inside the `Data` subfolder next to the executable by default, falling back to the `Data` subfolder of the user-data directory when the program folder is read-only; the environment variable `APISTUDIO_DB` can point elsewhere). The in-app Settings → MCP page generates a ready-to-paste config JSON for the current executable path.

## Client configuration

The universal `mcpServers` snippet for Claude Code / Cursor / Cline / Cherry Studio:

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

or with the standalone binary:

```json
{
  "mcpServers": {
    "qingqiuhu-apistudio": {
      "command": "C:\\path\\to\\apistudio-mcp.exe"
    }
  }
}
```

## The 20 available tools

`list_projects`, `create_project`, `list_tree`, `get_api`, `create_api`, `update_api`, `delete_api`, `send_request`, `list_environments`, `upsert_environment`, `run_test_suite`, `run_flow`, `list_history`, `search_apis`, `generate_code`, `import_openapi`, `parse_curl`, `mock_status`, `mock_start`, `mock_stop`

Covering project and tree CRUD, request sending, environments, suite and flow runs, history search, code generation, OpenAPI import, cURL parsing and mock start/stop.

## Credential protection

- **Masked by default**: tool output passes a redaction layer — the five auth fields, `secret=true` environment values, values whose keys hit sensitive words (authorization / token / password / secret / api_key / cookie etc.) and sensitive query parameters all print as `******`; `generate_code` emits `{{variable}}` placeholders instead of real credentials.
- **Opt-in plaintext**: only after enabling "Allow MCP to read plaintext credentials" under Settings → Credential protection (off by default) do read tools (`get_api`, `list_environments`, `parse_curl`, and `generate_code` with `resolve_secrets=true`) return plaintext; **execution and write tools never echo credentials under any circumstances**.

## CI usage

The same binary also runs suites headlessly via `--run <workspace> --suite <name>`; see [Automated & flow tests](<Testing-en>).
