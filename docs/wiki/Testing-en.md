[中文](<Testing>) · [English](<Testing-en>)

# Automated & flow tests

## Test cases

The Automated tests view manages test cases and suites:

- A test case binds one request, one environment and optional assertion overrides, runs on its own and reports each assertion result.
- The Cases mode on a request page filters cases for that request and can turn the current assertions into a **new case in one click**; unsaved requests are prompted to save first.

## Test suites

A suite groups multiple cases for batch execution and reports pass status, duration and failure reasons case by case — a natural regression checklist before releases.

## Flow tests

The Flow tests view chains multiple requests into one business flow for scenarios like login → query → create → delete with step dependencies:

- Each step can override assertions.
- Steps can extract variables from the response by **JSONPath, header, status code or full body** for later steps to reference via `{{variable}}` — e.g. capture a login token and inject it into subsequent Authorization headers.

## Headless CI gating

Suites, flows and single cases all run headless through the standalone MCP binary `apistudio-mcp`: `--run` supports `--env` to select an environment, `--reporter junit/html/json` to write report files, and `--secrets` / `--var` to inject credentials and variables, with exit codes 0–5 signaling pass, assertion failure and their causes — ready to hook into GitHub Actions as a merge gate. For the full option table, reporter details, credential injection and a copy-paste pipeline snippet, see **[Headless CI gating](<Headless-CI-en>)**.
