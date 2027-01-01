// CI 冒烟 HTTP 服务：`apistudio-mcp --run` dogfood 步骤的请求目标，
// 对所有路径返回 200 与固定 JSON 体，进程由 CI 步骤以后台方式拉起并在结束时回收。
import http from "node:http";

const port = Number(process.env.CI_SMOKE_PORT || 8099);

http
  .createServer((_req, res) => {
    res.writeHead(200, { "Content-Type": "application/json" });
    res.end(JSON.stringify({ ok: true, data: { id: 1 } }));
  })
  .listen(port, "127.0.0.1", () => {
    console.log(`ci smoke server listening on http://127.0.0.1:${port}`);
  });
