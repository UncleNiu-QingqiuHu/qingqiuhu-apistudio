# 青丘湖 ApiStudio

**简体中文** | [English](README.md)

[![License](https://img.shields.io/badge/license-MIT-blue.svg)](LICENSE)
[![Version](https://img.shields.io/badge/version-0.6.9-blue.svg)](CHANGELOG.md)
[![Platform](https://img.shields.io/badge/platform-Windows%20%7C%20macOS%20%7C%20Linux-lightgrey.svg)](#快速开始)
[![Tauri](https://img.shields.io/badge/Tauri-2.x-24C8DB.svg)](https://tauri.app)
[![Vue](https://img.shields.io/badge/Vue-3.5-42b883.svg)](https://vuejs.org)

青丘湖 ApiStudio 是一款本地优先的 API 调试与协作工作台，内置助手「小青助理」：它兼容 OpenAI Chat Completions 协议，通过同一套 20 个工具在对话中创建与修改接口、发送请求、管理环境与 Mock、运行测试与流程、生成代码并解析 cURL，相同的一套工具也通过仅走 stdio 的 MCP 服务开放给 Claude Code、Cursor 等外部 AI 客户端。请求链路、脚本沙箱、测试执行与存储全部位于 Rust 侧，界面只由系统 WebView 渲染，数据完全保存在本机。

## 核心能力

- **小青助理**：兼容 OpenAI Chat Completions 协议（OpenAI、DeepSeek、通义千问兼容模式、Ollama、vLLM 等），支持多段会话历史、Markdown 回复与实时工具调用记录，写入类工具默认需要确认，详见 [小青助理](https://github.com/UncleNiu-QingqiuHu/qingqiuhu-apistudio/wiki/AI-Agent)。
- **MCP 服务**：JSON-RPC 2.0 over stdio，与助手共用同一套工具，可供外部 AI 客户端接入，工具输出默认对凭据脱敏，详见 [MCP 接入](https://github.com/UncleNiu-QingqiuHu/qingqiuhu-apistudio/wiki/MCP)。
- **接口编辑**：支持 7 种 HTTP 方法、HTTP/1.1 与 HTTP/2、Params / Headers / Cookies / 认证（Bearer、Basic、API Key、OAuth2）与 9 种请求体，项目和目录可配置统一参数并按层级继承。
- **脚本、断言与变量**：兼容 Postman 风格的 `pm.*` 预执行与后执行脚本，声明式断言覆盖状态码、耗时、响应体、JSONPath 与响应头，变量支持全局 / 环境 / 运行时三级优先级与动态变量。
- **测试、流程与压测**：测试用例与测试集输出逐条断言结果，多步骤流程支持变量提取，Rust 侧并发压测（并发 1–200、最多 10,000 个请求）汇总 QPS、分位耗时与状态码分布。
- **本地 Mock**：基于 axum 的本地 HTTP 服务，支持精确匹配与 `/prefix/*` 前缀匹配，可配置状态码、响应头、响应体与延迟，保留命中日志并按来源处理 CORS，修改端口时自动改指匹配的环境变量。
- **接口文档与代码生成**：按项目生成 Markdown、OpenAPI 3.0 与单文件静态 HTML，支持实时预览与中英文文档切换；支持 cURL 解析，以及 16 种语言与格式的示例代码生成。
- **协作**：以 Git 仓库为通道的工作区（状态、差异、提交、拉取、推送、冲突解决与历史恢复）与带校验和的分享包，凭据剥离到本地加密覆盖文件、不写入仓库文件。
- **桌面与本地优先**：浅色 / 深色主题、中英文界面、系统托盘与关闭行为偏好、带签名的在线更新；工作区文本文件是唯一事实源，SQLite 仅作可重建的本地索引。

## 快速开始

**安装**：前往 [GitHub Releases](https://github.com/UncleNiu-QingqiuHu/qingqiuhu-apistudio/releases) 下载对应平台的安装包（Windows 为 NSIS 安装器）；数据默认位于可执行文件同级的 `Data` 目录，程序目录不可写时回退到用户数据目录，只使用默认工作区时复制 `Data` 即可迁移或备份。

**从源码运行**：需要 Rust 1.85+（edition 2024，开发环境为 1.95）、Node 22、pnpm 10，Windows 还需 WebView2 Runtime：

```bash
pnpm install
pnpm tauri dev      # 桌面开发模式
pnpm dev:mock       # 浏览器内预览：http://localhost:1420/mock.html
pnpm build          # 前端类型检查与构建
pnpm tauri build    # 打包安装包
```

**启用小青助理**：在「设置 → 小青助理模型」中填入兼容 OpenAI Chat Completions 协议的 Base URL、API Key 与模型名，测试连接通过后展开右侧助手面板即可使用；外部客户端请按 [MCP 服务](#mcp-服务) 配置。

**首次启动**：创建默认项目并在接口树顶部置顶「示例接口」分组，包含 6 个指向内置 Mock 的示例接口与配套 Mock 规则，启动 Mock 服务后即可直接发送并验证断言，详见 [安装与首次启动](https://github.com/UncleNiu-QingqiuHu/qingqiuhu-apistudio/wiki/Installation)。

## 界面预览

| 视图 | 浅色主题 | 深色主题 |
|---|---|---|
| 小青助理 | ![小青助理，浅色](docs/screenshots/ai-agent-light.png) | ![小青助理，深色](docs/screenshots/ai-agent-dark.png) |
| 接口调试与响应查看 | ![接口调试，浅色](docs/screenshots/debug-light.png) | ![接口调试，深色](docs/screenshots/debug-dark.png) |
| 自动化测试与用例结果 | ![自动化测试，浅色](docs/screenshots/tests-light.png) | ![自动化测试，深色](docs/screenshots/tests-dark.png) |
| 接口文档（Markdown / OpenAPI 3.0 / 静态 HTML） | ![接口文档，浅色](docs/screenshots/docs-light.png) | ![接口文档，深色](docs/screenshots/docs-dark.png) |
| 本地 Mock 服务 | ![本地 Mock 服务，浅色](docs/screenshots/mock-light.png) | ![本地 Mock 服务，深色](docs/screenshots/mock-dark.png) |
| 协作与 Git 工作区 | ![协作，浅色](docs/screenshots/collab-light.png) | ![协作，深色](docs/screenshots/collab-dark.png) |

## MCP 服务

提供两种等价入口，任选其一：

1. 主程序加 `--mcp` 参数：`qingqiuhu-apistudio.exe --mcp`
2. 独立二进制：`apistudio-mcp.exe`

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

两者与桌面端共用数据目录，诊断日志只写 stderr、stdout 只输出 JSON-RPC 帧；应用内「设置 → MCP 服务」会按当前可执行文件路径生成可直接复制的配置，独立二进制的接法与完整工具清单见 [MCP 接入](https://github.com/UncleNiu-QingqiuHu/qingqiuhu-apistudio/wiki/MCP)。

## 数据与凭据

- **数据目录**：可执行文件同级的 `Data/`（或用户数据目录回退位置）下存放 `workspace/`（工作区文本文件，唯一事实源）、`qingqiuhu-apistudio.db`（GUI 与 MCP 共用的可重建 SQLite 索引）、`update.json`、`window.json`、`logs/`（保留 14 天）以及保存凭据的 `local-secrets/` 与 `keystore/`，环境变量 `APISTUDIO_DB` 可重定向索引库。
- **凭据保护**：认证字段、标记为密钥的环境变量与小青助理的 API Key 使用 XChaCha20-Poly1305 加密，主密钥由 Windows DPAPI、macOS 钥匙串或 Linux 0600 文件保护；MCP 与助手的工具输出默认对凭据脱敏，只有在设置中显式开启后才返回明文。
- 完整存储布局与加密范围见 [数据与凭据安全](https://github.com/UncleNiu-QingqiuHu/qingqiuhu-apistudio/wiki/Data-and-Credentials)。

## 技术栈

前端为 Vue 3.5、Pinia、Vite 8 与 TypeScript 6，后端为 Tauri 2、tokio、reqwest（rustls）、rusqlite、`boa_engine` 与 axum；版本号以 `package.json` 为唯一来源，修改后执行 `pnpm version:sync` 同步。

## 开发

```bash
pnpm build                                  # 前端类型检查与构建
pnpm test                                   # 前端单元测试（vitest）
pnpm dev:mock                               # 基于 src/dev/ mock 后端的浏览器内预览
cd src-tauri && cargo test --workspace --locked
cargo clippy --workspace --all-targets --locked -- -D warnings
```

`src/` 为 Vue 前端，`src-tauri/` 为 Rust 后端，`src-tauri/crates/` 为代码签名与密钥存储两个子 crate，`docs/` 存放发版说明与 GitHub Wiki 源文档，`scripts/` 存放版本同步与发布辅助脚本；前端走查基于 dev mock 后端，Rust 单元测试覆盖变量、断言、脚本沙箱、HTTP 执行、Mock 与 CORS、压测统计、导入导出、MCP 协议方法、SQLite 迁移与凭据保护。

## 文档

- [Wiki](https://github.com/UncleNiu-QingqiuHu/qingqiuhu-apistudio/wiki/Home) —— 使用指南：安装、发送第一个请求、变量、脚本与断言、Mock、自动化测试、小青助理、MCP、接口文档、协作、数据安全与 FAQ。
- [CHANGELOG.md](CHANGELOG.md) —— 版本更新记录。
- [docs/cicd-release.md](docs/cicd-release.md) —— CI/CD 流水线、Secrets、发版 SOP 与回滚。

## 贡献与反馈

问题反馈与功能建议请提交到 [GitHub Issues](https://github.com/UncleNiu-QingqiuHu/qingqiuhu-apistudio/issues)。参与代码改动请基于独立分支，提交前确保 `pnpm build`、`cargo clippy --workspace --all-targets -- -D warnings` 与 `cargo test --workspace` 通过，提交信息沿用 `feat:` / `fix:` / `chore:` 风格。

## 许可

基于 [MIT License](LICENSE) 发布；应用图标使用 [theSVG](https://github.com/glincker/thesvg) 集合（MIT）中的 Iconify `thesvg:new-api` 图形，由 `scripts/gen-icons.py` 生成。
