// 开发期入口：先安装内存态后端 Mock（见 mockBackend.ts），再加载真正的应用入口。
import { installMockBackend } from "./mockBackend";

installMockBackend();
await import("../main");
