[中文](<AI-Agent>) · [English](<AI-Agent-en>)

# Using Xiaoqing Assistant

## What it is

The persistent Xiaoqing Assistant panel on the right lets you drive real operations through **conversation**: via a tool-calling loop it directly creates and edits requests, sends calls, manages environments and mocks, runs suites and flows, generates client code and parses cURL — it acts on your local data, it does not just advise. Tool calls, tool results and per-turn assistant text stream back live.

The Agent sees only what is in the local database, and its requests go through the current environment and variable substitution like any other call.

## Model setup

Under Settings → Xiaoqing Assistant model, fill in any service that speaks the **OpenAI Chat Completions protocol**:

1. Enter Base URL, API key and model name. Defaults to DeepSeek (`https://api.deepseek.com`); OpenAI, Qwen compatible mode, Ollama, vLLM and others work by changing the Base URL.
2. Click "Test connection" to confirm.
3. Click "Refresh models" to fetch the real model list from the provider (`/models`); the model dropdown in the dialog only lists models fetched here.
4. Thinking effort (low / medium / high / max, default medium) toggles directly; context window can be 300K / 600K / 900K (default 600K).

The model API key is encrypted like any other credential; see [Data & credential security](<Data-and-Credentials-en>).

## Typical usage

- **Bulk polish**: have the Agent add descriptions and assertions across many requests.
- **Import / migrate**: paste an OpenAPI document or a cURL command and let the Agent build the requests.
- **Failure triage**: hand a failing suite to the Agent to summarize why.
- **Scaffolding**: say "create a list-orders request with pagination params and a status assertion" and it is done.

## Boundaries and safety

- Agent write operations are approval-gated; your data is never changed without confirmation.
- Credentials in MCP / Agent output are masked by default: auth fields, `secret=true` environment values and sensitive-key values all print as `******`.
- Model-internal reasoning is never shown; the event stream only echoes tool calls and results.
