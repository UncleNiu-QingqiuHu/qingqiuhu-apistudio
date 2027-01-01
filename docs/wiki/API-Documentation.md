[中文](<API-Documentation>) · [English](<API-Documentation-en>)

# 接口文档导出

「文档」视图按当前项目实时生成三种格式的接口文档，无需额外配置：

| 格式 | 适用场景 |
|---|---|
| **Markdown** | 贴进代码仓库、知识库或本 Wiki 这类 Markdown 平台；界面内直接以渲染后的文档视图展示 |
| **OpenAPI 3.0 JSON** | 交给支持 OpenAPI 规范的工具与平台继续消费（网关、Mock 平台、SDK 生成器等） |
| **自包含静态 HTML** | 单文件内联样式，发给同事后浏览器打开即可阅读，无需联网 |

## 文档内容

包含目录、接口分组、参数表、请求体、认证、断言与脚本；OpenAPI 输出含 `paths` / `parameters` / `requestBody` / `securitySchemes` / `responses` 与 `x-assertions` 等扩展。

## 脱敏规则

认证头等**敏感值自动脱敏**，而 `{{token}}` 这类模板变量按原样保留——文档可以放心对外发，不会被真实密钥泄露。

## 复制与导出

- 「复制全文」把当前格式整体复制到剪贴板。
- 「导出文件」写入数据目录下的 `exports/`，可在文件管理器中定位或打开导出目录。

需要把整个项目交给别人时，用「分享」视图的分享包更合适，见 [分享与团队协作](<Sharing-and-Collaboration>)。
