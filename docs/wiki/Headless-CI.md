[中文](<Headless-CI>) · [English](<Headless-CI-en>)

# Headless CI 回归门禁

`apistudio-mcp`（或主程序 `--mcp` 之外的命令行模式）提供三个无界面入口，让测试集、流程与工作区校验进入持续集成：运行期间对工作区**严格只读**（不写文件、不落索引、凭据只进内存），执行结束还会核对工作区 Git 状态未发生变化。

## 三个入口

```bash
apistudio-mcp --check-workspace <工作区目录>     # 校验工作区引用一致性
apistudio-mcp --list <工作区目录> [--reporter json]   # 列出可运行的用例集 / 流程 / 用例
apistudio-mcp --run <工作区目录> (--suite | --flow | --case) <名称|uid> [选项...]   # 无界面执行
```

`--check-workspace` 退出码：0 校验通过；1 存在非法文件或悬空引用；2 不是工作区或校验环境初始化失败。

## `--run` 参数表

| 参数 | 说明 |
|---|---|
| `--suite` / `--flow` / `--case` `<名称\|uid\|数字id>` | 运行目标，三者**互斥**只能选一个 |
| `--env` `<名称\|uid>` | 指定执行环境；不指定时用用例各自绑定的环境——**建议显式指定**，否则依赖仓库内环境的用例可能取不到变量 |
| `--secrets` `<路径\|->` | 凭据覆盖 JSON；`-` 表示从标准输入读取（推荐，避免凭据落盘） |
| `--var` `k=v` | 运行期变量覆盖 / 追加，可重复，仅作用于 `--env` 指定的环境 |
| `--reporter` `console,json,junit,html` | 报告器，逗号分隔可多选，默认 console |
| `--out` `<目录>` | 报告落盘目录，默认 `apistudio-report/`；产物为 `junit.xml`、`report.json`、`report.html` |
| `--fail-fast` | 出现失败立即停止 |
| `--timeout` `<毫秒>` | 覆盖请求超时 |
| `--concurrency` `<n>` | 用例并发数（流程始终串行） |
| `--quiet` | 精简控制台输出（只打印失败与汇总） |

## 凭据三层注入（优先级从高到低）

1. **`--secrets` 文件或标准输入**：JSON 格式，值是对象时按环境名作用域（`"*"` 为全局），扁平键值按认证字段名（`bearer_token` 等）覆盖；
2. **环境变量注入**：`APISTUDIO_SECRET_<环境名>_<键名>`（名称中的非字母数字字符统一换成 `_`，字母数字转大写）；
3. **本机加密覆盖**：读取桌面端的加密凭据库；CI 容器里通常没有，跳过该层。

缺失的凭据会让进程以退出码 4 失败并列出清单；所有凭据值只进内存，报告出口统一脱敏，永远不会出现在任何输出里。

## 退出码

| 退出码 | 含义 |
|---|---|
| 0 | 全部通过 |
| 1 | 存在断言失败 |
| 2 | 工作区损坏、非法文件或悬空引用 |
| 3 | 参数错误（目标不存在、环境不存在、选项互斥等） |
| 4 | 凭据缺失或凭据覆盖不可用 |
| 5 | 执行错误（网络不可达、超时、脚本沙箱异常） |

## GitHub Actions 示例

```yaml
- name: API regression gate
  env:
    APISTUDIO_SECRET_CI_TOKEN: ${{ secrets.API_TOKEN }}
  run: |
    apistudio-mcp --run ./api-workspace \
      --suite 回归测试集 --env ci \
      --reporter junit,html --out apistudio-report
- name: Upload report
  if: always()
  uses: actions/upload-artifact@v4
  with:
    name: apistudio-report
    path: apistudio-report/
```

要点：`--env ci` 显式指定环境，避免变量取不到；`--reporter junit` 的 `junit.xml` 可被 GitHub Actions 等测试报告面板直接消费，`if: always()` 保证失败时报告仍然上传；`APISTUDIO_SECRET_CI_TOKEN` 对应 ci 环境里的密钥变量 `TOKEN`，来自仓库 Secret，不落任何文件。

本仓库自己的 CI 就在用 `--run` 跑一个冒烟工作区自证链路；工作区校验可单独用 `--check-workspace` 挂在合并前。
