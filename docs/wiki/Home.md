[中文](<Home>) · [English](<Home-en>)

# 青丘湖 ApiStudio Wiki

青丘湖 ApiStudio 是一款本地优先、内置小青助理的 API 调试与协作工作台：请求、脚本、测试与数据存储全部在 Rust 侧完成，界面只由系统 WebView 渲染，全部业务数据以工作区文本文件为唯一事实源保存在本机、SQLite 只作为可重建的本地索引，不依赖任何云端服务。本 Wiki 是面向使用者的官方文档，告诉你怎么装、怎么用、怎么排查问题；开发者相关内容请见仓库 README 与 `docs/` 目录。

## 文档目录

| 章节 | 内容 |
|---|---|
| [安装与首次启动](<Installation>) | 下载安装、便携目录、内置示例、托盘与在线更新 |
| [发送第一个请求](<First-Request>) | 接口树、请求编辑、发送与响应查看、历史记录 |
| [环境变量与变量系统](<Variables>) | 三级变量优先级、动态变量、Cookie 罐 |
| [脚本与断言](<Scripts-and-Assertions>) | `pm.*` 脚本、声明式断言、调试技巧 |
| [设计与本地 Mock](<Design-and-Mock>) | 接口设计、Mock 规则、前后端并行联调 |
| [自动化测试与流程测试](<Testing>) | 测试用例、测试集、流程测试 |
| [Headless CI 回归门禁](<Headless-CI>) | `apistudio-mcp --run` 参数、报告器、退出码与 GitHub Actions 接入 |
| [一键压测](<Load-Testing>) | 并发压测、指标解读、停止与结果汇总 |
| [小青助理使用](<AI-Agent>) | 模型配置、对话式操作、能力边界 |
| [MCP 接入外部客户端](<MCP>) | Claude Code / Cursor / Cline / Cherry Studio 配置、凭据脱敏 |
| [接口文档导出](<API-Documentation>) | Markdown / OpenAPI 3.0 / 静态 HTML |
| [分享与团队协作](<Sharing-and-Collaboration>) | 分享包交接、Git 工作区协作 |
| [数据与凭据安全](<Data-and-Credentials>) | 存储位置、加密口径、备份与迁移 |
| [常见问题 FAQ](<FAQ>) | 安装、数据、凭据、更新的高频问题 |

> English documentation: see [Home-en](<Home-en>).
