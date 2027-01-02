# CI/CD 自动发版说明（GitHub Actions）

> 状态：流水线、发布脚本与签名材料已落盘（2026-12-31），已完成首个自动发版 `v0.6.0`，运行证据见第 8 节
> 关联文件：`.github/workflows/ci.yml`、`.github/workflows/release.yml`、`.github/workflows/warm-release-cache.yml`、`scripts/ci/release.mjs`、`scripts/sign-release.ps1`、`scripts/sync-version.mjs`、`src-tauri/crates/qqhu-codesign`、`src-tauri/crates/qqhu-secret`、`assets/QingqiuhuCodeSignRootCA.cer`

## 1. 流水线结构

`ci.yml` 在拉取请求、推送 `main` 与手工触发时运行，其中 `frontend` 任务在 Ubuntu 上执行 `pnpm install --frozen-lockfile`、`node scripts/sync-version.mjs --check` 与 `pnpm build`（含 `vue-tsc` 类型检查），`rust` 任务在 `windows-latest`、`ubuntu-24.04`、`macos-15-intel` 三平台矩阵上先安装 Linux 的 `libwebkit2gtk-4.1-dev` 等系统依赖，再执行 `cargo test --workspace --locked --manifest-path src-tauri/Cargo.toml` 运行主程序与 `qqhu-codesign`、`qqhu-secret` 两个工作区成员的全量测试；Rust 任务不再安装 Node / pnpm 或构建前端产物（`cargo test` 走 dev 档、未启用 `custom-protocol`，Tauri 使用 `devUrl` 不读取 `frontendDist`），并通过 `CARGO_PROFILE_DEV_DEBUG=0` 关闭测试档调试信息以缩短编译与缓存体积，所有第三方 Action 均按提交 SHA 锁定，对 `src-tauri -> target` 的 Cargo 构建产物做缓存并只在 `main` 上保存（PR 运行只读恢复）。`warm-release-cache.yml` 在推送 `main` 且 `src-tauri/Cargo.lock`、`src-tauri/Cargo.toml`、子 crate 的 `Cargo.toml` 或该工作流自身变化时（以及手工触发时）运行，用与 `release.yml` 相同的四平台矩阵、`shared-key: release-<platform>` 与 `pnpm tauri build --no-bundle`（Windows 追加 `qqhu-codesign` 签名 CLI）在默认分支预热 release 缓存；由于 GitHub 缓存规则允许 tag 运行恢复默认分支保存的条目，`release.yml` 的 rust-cache 设为 `save-if: false` 只读不写，新 tag 的依赖编译因此由约 9 分钟降到 1 分钟量级，且同一把缓存键只占用一份仓库额度。`src-tauri/Cargo.toml` 的 release profile 采用 `lto = "thin"` 与 `codegen-units = 16`（替代 `lto = true`、`codegen-units = 1`），以主程序与 `apistudio-mcp` 体积约增 16% 的代价把主 crate 的 LTO 链接耗时从十余分钟压到数分钟，`crate-type` 收敛为 `rlib`（桌面端 `tauri build` 以 `--bins` 只链接 rlib，移动端目标需恢复 `staticlib`/`cdylib`）。

`release.yml` 由推送 `v*` 语义化标签触发，先由 `verify` 任务调用 `scripts/ci/release.mjs check` 校验标签版本与 `src-tauri/Cargo.toml`、`src-tauri/Cargo.lock`、`package.json`、`src-tauri/tauri.conf.json` 四处版本号以及 `CHANGELOG.md` 条目完全一致，任何一处不一致立即失败且不进入构建；随后 `build` 任务在四个平台并行构建，其中 `windows-latest` 产出 `windows-x86_64`，`ubuntu-24.04` 产出 `linux-x86_64`，`macos-latest`（Apple Silicon）产出 `darwin-aarch64`，`macos-15-intel` 产出 `darwin-x86_64`，每个平台构建完成后由 `release.mjs stage` 把产物复制为 ASCII 资产名（`qingqiuhu-apistudio_<版本>_<架构>…`）并写出该平台的清单片段；四个平台全部成功后 `publish` 任务合并清单片段生成 `latest.json`、从 `CHANGELOG.md` 抽取本版本发布说明、复制根证书资产，并创建或更新带 `latest` 标记的 GitHub Release，最后调用 `release.mjs verify` 在线校验 `releases/latest/download/latest.json` 版本、四个平台键与各资产下载地址均可达。

与 `qingqiuhu-linkforge` 的差异：本项目没有根 `Cargo.toml`，主程序包位于 `src-tauri/Cargo.toml`，本次在其中新增 `[workspace]` 并把 `crates/qqhu-codesign` 与 `crates/qqhu-secret` 作为成员加入，因此 Cargo 目标目录为 `src-tauri/target`，`release.mjs stage` 与 `sign-release.ps1` 的产物路径均按 `src-tauri/target/release` 与 `src-tauri/target/release/bundle` 适配；`productName` 与可执行文件名本身为 ASCII 的 `qingqiuhu-apistudio`，资产名规范化后与 Tauri 原始文件名保持一致。

## 2. 各平台构建与签名边界

Windows 任务先用 `cargo build --manifest-path src-tauri\Cargo.toml -p qqhu-codesign --bin qqhu-codesign --release --locked` 构建签名 CLI，再从 Secret 解码代码签名 PFX 并导入运行器临时证书库，随后调用 `scripts/sign-release.ps1 -Build -Bundle -VerifyUninstaller` 按「构建 `--no-bundle` → 写 NSIS bundle 标记 → 签载荷 → 打包 NSIS（`--no-binary-patching`）→ 签安装包 → 重签更新器 `.sig` → 实装校验卸载器签名」顺序完成构建与 Authenticode 签名：打包阶段脚本通过 `--config` 传入临时 JSON 文件注入 `bundle.windows.signCommand` 指向 `qqhu-codesign` 快捷模式（临时文件在打包后删除，避免 PowerShell 向 pnpm 传内联 JSON 时剥掉引号导致 Tauri 解析失败；快捷模式从 `QQHU_CODESIGN_STORE` / `QQHU_CODESIGN_ID` / `QQHU_CODESIGN_TSA` 读取参数），使 Tauri 生成的 NSIS 模板在 `!uninstfinalize` 编译期回调中把卸载器 `uninstall.exe` 与安装包、NSIS 插件一并签名，随后把安装包静默安装到临时目录并用 `qqhu-codesign verify` 校验 `uninstall.exe`，再静默卸载清理；构建结束后用 `qqhu-codesign verify` 校验主程序与 NSIS 安装包，失败即终止；`qqhu-codesign verify` 在 Windows 上额外调用 WinVerifyTrust，未部署根证书的托管运行器会给出 `untrusted`（不属于失败），密码学与内嵌证书链校验通过即退出码为 0。

macOS 任务在 `TAURI_SIGNING_PRIVATE_KEY` 与 `TAURI_SIGNING_PRIVATE_KEY_PASSWORD` 注入下先校验运行器架构（`darwin-aarch64` 必须是 `arm64`、`darwin-x86_64` 必须是 `x86_64`），再执行 `pnpm tauri build --ci --config '{"bundle":{"macOS":{"signingIdentity":"-"}}}'`，以 ad-hoc 签名产出 `.app`、`.app.tar.gz`、`.dmg` 与更新 `.sig`；由于 Tauri 会把同一 Cargo 包内的全部 `[[bin]]` 复制进 `.app/Contents/MacOS` 并按 `Cargo.toml` 的 `[[bin]]` 声明顺序逐个 `codesign`，`src-tauri/Cargo.toml` 中 `apistudio-mcp` 的 `[[bin]]` 必须声明在主程序 `qingqiuhu-apistudio` 之前，否则主程序先签时会因 sidecar 尚未签名而报 `code object is not signed at all / In subcomponent: apistudio-mcp`；DMG 打包脚本在托管运行器上偶发 `hdiutil: couldn't eject ... Resource busy`，步骤内对 `pnpm tauri build` 最多重试 3 次并在重试前强制卸载 `bundle/dmg` 下残留的挂载卷，已编译产物直接复用；因没有 Apple Developer ID 与公证凭据，macOS 产物未做 Apple 公证、首次打开需用户在 Finder 中右键打开。`darwin-aarch64` 使用的 `macos-latest`（arm64）在高峰期排队超过 15 分钟会被 GitHub 取消，遇到时在 Actions 页面对该运行选择 `Re-run failed jobs` 即可（已成功的平台任务不会重跑）。

Linux 任务安装 Tauri 打包依赖后执行 `pnpm tauri build --ci --bundles appimage deb`，产出 `.AppImage`、`.AppImage.sig` 与 `.deb`，Linux 侧没有 Authenticode 等价代码签名，更新完整性由 minisign 更新签名覆盖；代码签名时间戳默认依次尝试 DigiCert 与 Sectigo，`qqhu-codesign` 的 TSA token 校验支持 SHA-256 / SHA-384 / SHA-512 三种摘要并为 HTTP 客户端启用 `system-proxy`，本机网络受代理限制时可用 `-Tsa "https://timestamp.sectigo.com"` 覆盖；四个平台的更新签名都使用同一把 minisign 密钥，`latest.json` 的 `signature` 字段嵌入对应平台 `.sig` 文件内容，下载地址指向该平台规范化后的 ASCII 资产名。

## 3. GitHub Secrets 清单

以下四项仓库 Secret 配置在 `UncleNiu-QingqiuHu/qingqiuhu-apistudio` 的 `Settings → Secrets and variables → Actions` 中（也可用 `gh secret set` 或 GitHub API 写入）：

| Secret 名称 | 内容 | 本机来源 |
|---|---|---|
| `TAURI_SIGNING_PRIVATE_KEY` | minisign 更新私钥全文（单行 base64，无引号无多余空行） | `.keys/updater-v2.key` |
| `TAURI_SIGNING_PRIVATE_KEY_PASSWORD` | 对应更新私钥口令 | `.keys/updater-v2.key.pass` |
| `QQHU_CODESIGN_PFX_BASE64` | 代码签名身份 PFX 的 Base64 单行文本 | `.keys/codesign-ci.pfx` 做 Base64 编码 |
| `QQHU_CODESIGN_PFX_PASSWORD` | 上述 PFX 的导出密码 | `.keys/codesign-ci.pfx.pass` |

配对自检方法：用与 Secret 完全相同的 `TAURI_SIGNING_PRIVATE_KEY` 与 `TAURI_SIGNING_PRIVATE_KEY_PASSWORD` 执行 `tauri signer sign` 探针，正确口令必须退出码 0、错误口令必须非 0；把 `QQHU_CODESIGN_PFX_BASE64` 解码回文件并以相同口令执行 `qqhu-codesign cert import --store <临时库>`，列出的身份指纹必须与 `Qingqiuhu Digital Signature` 一致。`.keys/` 已被 `.gitignore` 排除，私钥、PFX 与口令存入密码管理器后应删除明文口令文件。

## 4. 更新密钥轮换与代码签名材料

本轮已生成带口令的新更新密钥 `.keys/updater-v2.key`（口令 `.keys/updater-v2.key.pass`）并替换 `src-tauri/tauri.conf.json` 的 `plugins.updater.pubkey`，旧的无口令联调密钥 `.keys/updater.key` 停止使用；由于仓库此前没有任何 GitHub Release，轮换不影响任何存量客户端，`v0.6.0` 是首个由新密钥签名的版本。

代码签名复用青丘湖统一的自签根 CA `Qingqiuhu Digital Signature Root CA`（指纹 `37:C0:CB:AF:4E:DE:E7:37:F4:D2:E1:48:DA:64:C3:09:14:4B:80:BF:BD:49:23:06:76:B1:61:94:F1:10:CA:D1`）与叶证书 `Qingqiuhu Digital Signature`（指纹 `C8:59:6D:BC:65:D5:51:9F:1B:2F:14:AC:43:65:00:1D:2B:1E:23:86:71:7A:CE:D7:E5:F3:0A:CB:2E:58:0D:22`，有效期至 2028-12-28），根证书资产 `assets/QingqiuhuCodeSignRootCA.cer`（SHA-256 `37c0cbaf4edee737f4d2e148da64c309144b80bfbd49230676b16194f110cad1`）随每个 Release 分发，与 `qingqiuhu-linkforge` 使用同一份域名内 GPO 信任根，不需要重新分发根证书；叶证书到期前用 `qqhu-codesign cert issue` 就地换发并重新导出 PFX 更新两个代码签名 Secret 即可。

## 5. 发版操作步骤

1. 修改代码后只改 `package.json` 的 `version`，执行 `pnpm version:sync` 同步 `src-tauri/Cargo.toml`、`src-tauri/tauri.conf.json` 与 `src-tauri/Cargo.lock`，并用 `pnpm version:sync --check` 确认四处一致；在 `CHANGELOG.md` 顶部新增 `## [<版本>] - <日期>` 段落（`release.mjs check` 以 `^## \[<版本>\]` 匹配，`notes` 取该标题到下一个 `## [` 之间的内容作为发布说明）。
2. 提交并推送 `main`：`git add -A && git commit -m "release: v0.6.0" && git push origin main`，推送后 `ci.yml` 自动在 Ubuntu 前端与三平台 Rust 上运行，等待全绿。
3. 打标签并推送：`git tag -a v0.6.0 -m "v0.6.0" && git push origin v0.6.0`；标签必须打在包含当前工作流的提交上，同名标签已存在且需要重触发时先删除远端与本地标签再重建。
4. 观察 `release.yml`：预期任务顺序为 `校验发布版本` → 四个 `构建 <platform>` → `汇总清单并发布 GitHub Release`，任一构建失败则整个流程失败且不会创建 Release，修复后重推标签即可；`publish` 对已存在 Release 使用 `gh release upload --clobber` 覆盖并刷新 `latest`。
5. 发布后核验三项：`node scripts/ci/release.mjs verify --url "https://github.com/UncleNiu-QingqiuHu/qingqiuhu-apistudio/releases/latest/download/latest.json" --version 0.6.0`、`gh release view v0.6.0 --json isLatest,assets,url` 与 `curl -sL "https://github.com/UncleNiu-QingqiuHu/qingqiuhu-apistudio/releases/latest/download/latest.json" | head -40`。

## 6. 回滚与应急

构建阶段失败、尚未产生 Release 时，修复后删除并重建同名标签重推即可，或在该运行的 Actions 页面选择 `Re-run failed jobs`；已发布版本存在严重缺陷时执行 `gh release edit vX.Y.Z --prerelease` 把该版本移出 `latest`，GitHub 的 `releases/latest` 会回退到上一个正式 Release，但已安装更高版本的客户端不会自动降级（Tauri 更新器只升不降），需通知用户手工重装上一版本；替换单个资产时用 `gh release upload vX.Y.Z <新资产> --clobber` 后重新执行 `release.mjs verify`，注意 `latest.json` 中的 `signature` 必须与同批资产匹配；彻底撤下用 `gh release delete vX.Y.Z --yes --cleanup-tag`。更新密钥或口令疑似泄露时立即按第 4 节生成新密钥、替换 `pubkey` 与两个更新签名 Secret 并升版本发布，旧客户端因内置旧公钥需要手工重装一次；代码签名 PFX 或口令泄露时重新导出 PFX 并更新两个代码签名 Secret，若签名身份本身泄露需重建叶证书（必要时重建根 CA 并重新通过 GPO 分发根证书）。

## 7. 本地预验证

```bash
node scripts/ci/release.mjs check --tag v0.6.0          # 期望四处一致 + CHANGELOG 为是，退出码 0
node scripts/ci/release.mjs check --tag v0.7.0          # 期望退出码 1
node scripts/ci/release.mjs notes --version 0.6.0 | head -6
pnpm version:sync --check
node --check scripts/ci/release.mjs && pnpm dlx js-yaml .github/workflows/ci.yml > /dev/null && pnpm dlx js-yaml .github/workflows/release.yml > /dev/null && pnpm dlx js-yaml .github/workflows/warm-release-cache.yml > /dev/null
pwsh -NoProfile -File scripts\sign-release.ps1 -StoreDir <临时证书库> -IdentityId <身份id> -Build -Bundle
```

## 8. 首次运行验证记录

### 8.1 CI（三平台全绿）

| 项 | 值 |
|---|---|
| 运行 | run `52901657761`（`ci.yml` run #3，提交 `4adb172`，推送 `main` 触发） |
| 结果 | 4 个任务全部 success，开始 2026-12-31T04:29:52Z，结束 2026-12-31T04:35:07Z |
| 测试计数 | 每平台 98 个测试全部通过：主程序 63 + `qqhu-codesign` 33 + `qqhu-secret` 2 |

### 8.2 自动发版（`v0.6.0`，Release 工作流）

| 项 | 值 |
|---|---|
| 运行 | run `52901674974`（`release.yml` run #3，标签 `v0.6.0` 指向 `4adb172`） |
| 结果 | 6 个任务全部 success，开始 2026-12-31T04:30:00Z，结束 2026-12-31T04:59:23Z |
| Release | `https://github.com/UncleNiu-QingqiuHu/qingqiuhu-apistudio/releases/tag/v0.6.0`，draft=false、prerelease=false、isLatest=true，published 2026-12-31T04:59:17Z |
| 任务耗时 | verify 04:30:02–04:30:08；windows-x86_64 04:30:10–04:38:07；linux-x86_64 04:30:10–04:35:57；darwin-aarch64 04:30:10–04:37:23；darwin-x86_64 04:30:11–04:58:37；publish 04:58:39–04:59:22（均为 UTC） |
| 在线校验 | publish 末尾 `release.mjs verify` 通过；本机复跑 `node scripts/ci/release.mjs verify --url "https://github.com/UncleNiu-QingqiuHu/qingqiuhu-apistudio/releases/latest/download/latest.json" --version 0.6.0` 四平台均 HTTP 200 |

实际 Release 资产（13 个）：

| 资产 | 大小（字节） |
|---|---|
| `latest.json` | 34342 |
| `qingqiuhu-apistudio_0.6.0_x64-setup.exe` | 10495232 |
| `qingqiuhu-apistudio_0.6.0_x64-setup.exe.sig` | 452 |
| `qingqiuhu-apistudio_0.6.0_aarch64.app.tar.gz` | 14639762 |
| `qingqiuhu-apistudio_0.6.0_aarch64.app.tar.gz.sig` | 440 |
| `qingqiuhu-apistudio_0.6.0_aarch64.dmg` | 14741497 |
| `qingqiuhu-apistudio_0.6.0_x86_64.app.tar.gz` | 16245723 |
| `qingqiuhu-apistudio_0.6.0_x86_64.app.tar.gz.sig` | 440 |
| `qingqiuhu-apistudio_0.6.0_x86_64.dmg` | 16477359 |
| `qingqiuhu-apistudio_0.6.0_amd64.AppImage` | 94165496 |
| `qingqiuhu-apistudio_0.6.0_amd64.AppImage.sig` | 452 |
| `qingqiuhu-apistudio_0.6.0_amd64.deb` | 16842212 |
| `QingqiuhuCodeSignRootCA.cer` | 953 |

### 8.3 签名与清单核验

- Windows 构建日志：载荷 3 个可执行文件（`apistudio-mcp.exe`、`qingqiuhu-apistudio.exe`、`qqhu-codesign.exe`）签名并附加时间戳成功、安装包 1 个签名成功，发布前 `qqhu-codesign verify` 对主程序与安装包均通过。
- 从 Release 下载 `qingqiuhu-apistudio_0.6.0_x64-setup.exe`（10495232 字节，SHA-256 `66b7a6f9f519c9c2f4ea79cdf6ab4ca63a1b6a8de4b0bfb3661d2d8dc8a02782`）与同名 `.sig`：`.sig` 全文与 `latest.json` 的 `platforms["windows-x86_64"].signature` 完全一致，本机 `qqhu-codesign verify` 返回 `[valid]`（Windows 信任校验通过，签名者 `CN=Qingqiuhu Digital Signature`，指纹 `C8:59:6D:…:58:0D:22`，时间戳 2026-12-31T04:38:01Z）。
- 线上 `latest.json`：version=0.6.0、pub_date=2026-12-31T04:58:52Z、notes 15216 字符（CHANGELOG 的 0.6.0 段落），四平台键齐全，签名长度分别为 452 / 440 / 440 / 452 字符。
- 本地预验证：`pnpm build` 通过、`cargo test --workspace --locked` 98 个测试全过，`scripts/sign-release.ps1` 在本机完成一次真实签名构建并产出 `[valid]` 的主程序与安装包。

### 8.4 失败的几轮与修复

- 首次 CI（run `52894043530`，提交 `01227ad`）4 个任务一次全绿。
- release run #1（`52895490462`，标签指向 `01227ad`）暴露两个问题：`darwin-aarch64` 在 `macos-latest`（arm64）排队 15 分钟未分配运行器被 GitHub 取消；`darwin-x86_64`（`macos-15-intel`）在打包阶段 `codesign` 失败，原因是 Tauri 按 `Cargo.toml` 的 `[[bin]]` 顺序先签主程序、此时 sidecar `apistudio-mcp` 尚未签名，报 `code object is not signed at all / In subcomponent: apistudio-mcp`；修复为把 `apistudio-mcp` 的 `[[bin]]` 移到主程序之前，并在 macOS 步骤加入运行器架构校验（提交 `256c1aa`）。
- release run #2（`52899129033`，标签指向 `256c1aa`）中 `darwin-aarch64`、Windows、Linux 均成功，`darwin-x86_64` 签名通过但在 DMG 打包阶段偶发 `hdiutil: couldn't eject "disk4" - Resource busy` 失败；修复为 macOS 步骤对 `pnpm tauri build` 最多重试 3 次并在重试前强制卸载 `bundle/dmg` 下残留挂载卷（提交 `4adb172`）。
- release run #3（`52901674974`，标签指向 `4adb172`）四平台构建、签名、清单合并、Release 发布与在线校验全部成功；本轮 `darwin-x86_64` 的 DMG 首次即成功，重试逻辑未触发。
