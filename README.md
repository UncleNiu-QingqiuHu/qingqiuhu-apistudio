# 青丘湖 API

Rust + Tauri 2 的轻量接口调试工具，对标 ApiPost / Postman 的本地版 MVP。

## 为什么重写

ApiPost 是 Electron 壳：内置 Chromium + Node.js，长时间运行后渲染进程只涨不跌。
本项目的核心取舍是把请求链路全部放到 Rust 侧，WebView 只负责界面：

- 请求由 `reqwest`（rustls，不依赖 OpenSSL）在 Rust 侧发出，不经过 JS 堆；
- 响应体流式读取，超过 2MB 只计数不落内存，前端拿到的是截断后的安全副本；
- 存储走本地 SQLite（WAL），接口、环境变量落盘，重启不丢。

## 已实现（MVP）

| 能力 | 说明 |
|---|---|
| 接口管理 | 新建 / 编辑 / 保存 / 删除，列表按最近更新排序 |
| 请求构造 | method、URL、query、headers（可逐行启停）、body（none / json / text） |
| 环境变量 | `{{key}}` 占位符，作用于 URL、query、headers、body；单张 `default` 环境表 |
| 响应查看 | 状态码 / 耗时 / 大小 / 截断标记 / 响应头 / JSON 自动格式化 |
| 持久化 | SQLite：`apis`、`envs` 两张表 |

## 技术栈

- 后端：Rust（edition 2024）+ Tauri 2.13 + reqwest 0.12 + rusqlite（bundled）+ chrono
- 前端：Vue 3.5（`<script setup lang="ts">`）+ TypeScript + Vite（无 UI 库、无状态管理库）

## 运行

```bash
pnpm install
pnpm tauri dev        # 开发
pnpm tauri build      # 打包
```

## 测试

```bash
cd src-tauri && cargo test
```

覆盖：变量替换只对启用的项生效；本地起 TCP 服务打真实 HTTP 请求，校验 query 拼接与 header 变量替换。

## 目录

```
src/                    Vue 3 前端
  main.ts               入口（createApp）
  App.vue               主界面
  components/KvEditor.vue  Key/Value 行编辑器（v-model:rows）
  types.ts              与 Rust serde 结构对齐的类型
  App.css               深色主题样式
src-tauri/src/
  lib.rs                状态初始化（SQLite 连接 + reqwest Client）与命令注册
  commands.rs           #[tauri::command]：list/save/delete_api、get/save_env、send_request
  http.rs               请求发送、变量替换、流式读响应、2MB 截断
  db.rs                 SQLite 表结构与 CRUD
  model.rs              前后端共享的数据结构
```

## 下一步

1. 脚本引擎：`rquickjs` 嵌入 QuickJS，提供 `pm.*` 风格的预/后执行脚本与断言
2. 请求历史：落盘 + 索引 + 条数上限
3. Mock 服务：Rust 侧起 `axum` 本地服务
4. 自动化测试集：批量跑接口 + 断言 + HTML 报告
5. 多环境切换、从 OpenAPI / curl 导入
6. WebSocket、gRPC（后续按需）
