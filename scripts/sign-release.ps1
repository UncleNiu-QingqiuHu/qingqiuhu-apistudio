#Requires -Version 7.0
<#
.SYNOPSIS
    青丘湖 ApiStudio Windows 发布签名脚本：按「构建 → 写 bundle 标记 → 签载荷 → 打包（不改写二进制） → 签安装包 → 刷新更新签名」顺序执行。

.DESCRIPTION
    1. 可选：先构建应用但不产出安装包（pnpm tauri build --no-bundle）。
    2. 为主程序写入 NSIS bundle 类型标记（__TAURI_BUNDLE_TYPE_VAR_UNK → __TAURI_BUNDLE_TYPE_VAR_NSS）。
       Tauri 打包阶段原本会就地改写这段标记，若发生在签名之后会让 Authenticode 签名立即失效，
       因此这里在签名前写入，并在打包阶段用 --no-binary-patching 禁止再次改写。
    3. 对载荷目录（默认 src-tauri\target\release）下的自有 exe / dll 批量签名（自动跳过第三方已签文件）。
    4. 可选：打包 NSIS 安装包（pnpm tauri bundle --bundles nsis --no-binary-patching）。
       打包时通过 --config 传入临时 JSON 文件注入 bundle.windows.signCommand（qqhu-codesign 快捷模式），
       让 Tauri 生成的 NSIS 脚本带 !uninstfinalize，在 makensis 编译期把卸载器 uninstall.exe 一并签名；
       这里必须走文件而不是内联 JSON 字符串，PowerShell 向 pnpm 传参时会剥掉 JSON 的双引号导致解析失败。
    5. 对生成的当前版本安装包签名。
    6. 安装包内容变化后重新生成 Tauri updater 的 .sig，保证在线更新清单与实际安装包一致。
    7. 可选 -VerifyUninstaller：静默安装到临时目录，校验卸载器签名后再静默卸载并清理。

    签名身份从证书库读取（CI 中为运行器临时证书库，用 -StoreDir 指定）；
    私钥以随机口令加密存储，不落在仓库。

.EXAMPLE
    $env:TAURI_SIGNING_PRIVATE_KEY_PASSWORD = "<口令>"
    pwsh scripts\sign-release.ps1 -StoreDir "$env:TEMP\codesign-store" -IdentityId e52296bebace -Build -Bundle
#>
param(
    [Parameter(Mandatory = $true)][string]$StoreDir,
    [Parameter(Mandatory = $true)][string]$IdentityId,
    [string]$PayloadDir = "src-tauri\target\release",
    [string]$InstallerDir = "src-tauri\target\release\bundle\nsis",
    [string]$Tsa = "http://timestamp.digicert.com,http://timestamp.sectigo.com",
    [string]$UpdaterKeyPath = ".keys\updater-v2.key",
    [switch]$Build,
    [switch]$Bundle,
    [switch]$AllowNoTimestamp,
    [switch]$VerifyUninstaller
)

$ErrorActionPreference = "Stop"
$repo = Split-Path -Parent $PSScriptRoot
Set-Location $repo

# 在线更新产物签名：tauri bundle 阶段需要 TAURI_SIGNING_PRIVATE_KEY，未显式设置时读取本地密钥文件
if ([string]::IsNullOrWhiteSpace($env:TAURI_SIGNING_PRIVATE_KEY)) {
    $keyCandidate = if ([System.IO.Path]::IsPathRooted($UpdaterKeyPath)) { $UpdaterKeyPath } else { Join-Path $repo $UpdaterKeyPath }
    if (-not (Test-Path $keyCandidate)) {
        throw "未设置 TAURI_SIGNING_PRIVATE_KEY，且未找到更新签名私钥：$keyCandidate；请先执行 pnpm tauri signer generate -w .keys\updater-v2.key 生成密钥。"
    }
    $env:TAURI_SIGNING_PRIVATE_KEY = (Resolve-Path $keyCandidate).Path
    Write-Host "==> 使用更新签名私钥：$keyCandidate" -ForegroundColor DarkGray
}

function Find-Cli {
    $candidates = @(
        (Join-Path $repo "src-tauri\target\release\qqhu-codesign.exe"),
        (Join-Path $repo "src-tauri\target\debug\qqhu-codesign.exe")
    )
    foreach ($c in $candidates) {
        if (Test-Path $c) {
            # 复制到临时目录运行：CLI 直接运行时自身镜像被占用，签载荷阶段替换 src-tauri\target\release\qqhu-codesign.exe 会报 os error 5
            $shim = Join-Path ([System.IO.Path]::GetTempPath()) "qqhu-codesign-run-$PID.exe"
            Copy-Item -LiteralPath $c -Destination $shim -Force
            Write-Host "==> 使用签名 CLI 临时副本：$shim（来源 $c）" -ForegroundColor DarkGray
            return $shim
        }
    }
    throw "未找到 qqhu-codesign.exe，请先执行：cargo build --manifest-path src-tauri\Cargo.toml -p qqhu-codesign --bin qqhu-codesign --release"
}

function Set-BundleTypeMarker {
    param([Parameter(Mandatory = $true)][string]$FilePath)
    $unk = "__TAURI_BUNDLE_TYPE_VAR_UNK"
    $nss = "__TAURI_BUNDLE_TYPE_VAR_NSS"
    $bytes = [System.IO.File]::ReadAllBytes($FilePath)
    # Latin1 按字节一一映射，字符下标与字节偏移一致，可安全用于二进制搜索
    $latin1 = [System.Text.Encoding]::Latin1
    $text = $latin1.GetString($bytes)
    if ($text.IndexOf($nss, [System.StringComparison]::Ordinal) -ge 0) {
        Write-Host "==> 已含 NSIS bundle 标记：$FilePath" -ForegroundColor DarkGray
        return
    }
    $unkIdx = $text.IndexOf($unk, [System.StringComparison]::Ordinal)
    if ($unkIdx -lt 0) {
        Write-Host "==> 无 bundle 类型占位串，跳过：$FilePath" -ForegroundColor DarkGray
        return
    }
    $second = $text.IndexOf($unk, $unkIdx + 1, [System.StringComparison]::Ordinal)
    if ($second -ge 0) {
        throw "存在多处 bundle 类型占位串，无法安全写入标记：$FilePath"
    }
    $nssBytes = $latin1.GetBytes($nss)
    [System.Array]::Copy($nssBytes, 0, $bytes, $unkIdx, $nssBytes.Length)
    [System.IO.File]::WriteAllBytes($FilePath, $bytes)
    Write-Host "==> 已写入 NSIS bundle 标记：$FilePath" -ForegroundColor DarkGray
}

$cli = Find-Cli
$tsaArgs = @()
if (-not $AllowNoTimestamp) {
    foreach ($u in ($Tsa -split ",")) {
        if ($u.Trim()) { $tsaArgs += @("--tsa", $u.Trim()) }
    }
} else {
    $tsaArgs += "--no-timestamp"
}

# 1. 构建应用（不打包，先拿到可直接签名的载荷）
if ($Build) {
    Write-Host "==> 构建应用（不产出安装包）" -ForegroundColor Cyan
    pnpm tauri build --no-bundle
    if ($LASTEXITCODE -ne 0) { throw "tauri build --no-bundle 失败" }
}

# 2. 写 bundle 标记：必须在签名前完成，否则打包阶段改写会让签名失效
Write-Host "==> 写入 bundle 标记：$PayloadDir" -ForegroundColor Cyan
Get-ChildItem -LiteralPath $PayloadDir -Filter "*.exe" -File | ForEach-Object {
    Set-BundleTypeMarker -FilePath $_.FullName
}

# 3. 签载荷：自家 exe / dll，第三方已签默认跳过
Write-Host "==> 签载荷：$PayloadDir" -ForegroundColor Cyan
& $cli sign --store $StoreDir --cert $IdentityId @tsaArgs --skip-third-party $PayloadDir
if ($LASTEXITCODE -ne 0) { throw "载荷签名失败" }

# 4. 打包（--no-binary-patching：保留已签名载荷，禁止打包阶段重写 bundle 标记）
if ($Bundle) {
    Write-Host "==> 打包 NSIS 安装包（含卸载器签名）" -ForegroundColor Cyan
    # 通过 signCommand 把签名命令交给 Tauri：模板里的 !uninstfinalize 会在编译期调用它签名卸载器，
    # 同时 Tauri 也会用同一命令签名安装包与 NSIS 插件；qqhu-codesign 快捷模式从环境变量读取证书库与身份。
    $signSpec = @{ cmd = $cli; args = @("%1") }
    $bundleConfig = @{ bundle = @{ windows = @{ signCommand = $signSpec } } } | ConvertTo-Json -Depth 8 -Compress
    # PowerShell 7 将内联 JSON 传给 pnpm 时会剥掉双引号，tauri 解析报 "key must be a string"，
    # 因此落成临时 JSON 文件再用 --config 文件路径传入，彻底绕开命令行引号转义。
    $bundleConfigFile = Join-Path ([System.IO.Path]::GetTempPath()) "apistudio-bundle-sign-$PID.json"
    [System.IO.File]::WriteAllText($bundleConfigFile, $bundleConfig, [System.Text.UTF8Encoding]::new($false))
    $tsaList = if ($AllowNoTimestamp) { "" } else { (($Tsa -split ",") | ForEach-Object { $_.Trim() } | Where-Object { $_ }) -join "," }
    $savedEnv = @{
        Store = $env:QQHU_CODESIGN_STORE
        Id = $env:QQHU_CODESIGN_ID
        Tsa = $env:QQHU_CODESIGN_TSA
        NoTs = $env:QQHU_CODESIGN_NO_TIMESTAMP
    }
    $env:QQHU_CODESIGN_STORE = (Resolve-Path -LiteralPath $StoreDir).Path
    $env:QQHU_CODESIGN_ID = $IdentityId
    if ($tsaList) { $env:QQHU_CODESIGN_TSA = $tsaList } else { Remove-Item Env:QQHU_CODESIGN_TSA -ErrorAction SilentlyContinue }
    if ($AllowNoTimestamp) { $env:QQHU_CODESIGN_NO_TIMESTAMP = "1" } else { Remove-Item Env:QQHU_CODESIGN_NO_TIMESTAMP -ErrorAction SilentlyContinue }
    try {
        Write-Host "==> 注入 signCommand 配置：$bundleConfigFile" -ForegroundColor DarkGray
        pnpm tauri bundle --bundles nsis --no-binary-patching --config $bundleConfigFile
        if ($LASTEXITCODE -ne 0) { throw "tauri bundle 失败" }
    } finally {
        Remove-Item -LiteralPath $bundleConfigFile -Force -ErrorAction SilentlyContinue
        if ($savedEnv.Store) { $env:QQHU_CODESIGN_STORE = $savedEnv.Store } else { Remove-Item Env:QQHU_CODESIGN_STORE -ErrorAction SilentlyContinue }
        if ($savedEnv.Id) { $env:QQHU_CODESIGN_ID = $savedEnv.Id } else { Remove-Item Env:QQHU_CODESIGN_ID -ErrorAction SilentlyContinue }
        if ($savedEnv.Tsa) { $env:QQHU_CODESIGN_TSA = $savedEnv.Tsa } else { Remove-Item Env:QQHU_CODESIGN_TSA -ErrorAction SilentlyContinue }
        if ($savedEnv.NoTs) { $env:QQHU_CODESIGN_NO_TIMESTAMP = $savedEnv.NoTs } else { Remove-Item Env:QQHU_CODESIGN_NO_TIMESTAMP -ErrorAction SilentlyContinue }
    }
}

# 5. 签安装包（仅当前版本，避免误改历史版本产物）
$version = (Get-Content (Join-Path $repo "src-tauri\tauri.conf.json") -Raw | ConvertFrom-Json).version
$installers = @()
if (Test-Path $InstallerDir) {
    $installers = @(Get-ChildItem -LiteralPath $InstallerDir -Filter "*_${version}_x64-setup.exe" -File)
}
if ($installers.Count -gt 0) {
    Write-Host "==> 签安装包：$InstallerDir" -ForegroundColor Cyan
    foreach ($installer in $installers) {
        & $cli sign --store $StoreDir --cert $IdentityId @tsaArgs $installer.FullName
        if ($LASTEXITCODE -ne 0) { throw "安装包签名失败：$($installer.FullName)" }
    }
    # 6. 安装包经 Authenticode 重签后内容已变，必须重算 Tauri updater 的 .sig
    # signer sign 读取 TAURI_SIGNING_PRIVATE_KEY 时按密钥内容解析，密钥为文件路径时改用 TAURI_SIGNING_PRIVATE_KEY_PATH
    Write-Host "==> 刷新 Tauri 更新签名" -ForegroundColor Cyan
    $keyValue = $env:TAURI_SIGNING_PRIVATE_KEY
    $useKeyPath = $false
    $isKeyFile = $false
    if ($keyValue) {
        try { $isKeyFile = [System.IO.File]::Exists($keyValue) } catch { $isKeyFile = $false }
    }
    if ($isKeyFile) {
        $env:TAURI_SIGNING_PRIVATE_KEY_PATH = (Resolve-Path -LiteralPath $keyValue).Path
        Remove-Item Env:TAURI_SIGNING_PRIVATE_KEY -ErrorAction SilentlyContinue
        $useKeyPath = $true
    }
    try {
        foreach ($installer in $installers) {
            pnpm tauri signer sign --app-version $version $installer.FullName
            if ($LASTEXITCODE -ne 0) { throw "更新签名失败：$($installer.FullName)" }
        }
    } finally {
        if ($useKeyPath) {
            $env:TAURI_SIGNING_PRIVATE_KEY = $keyValue
            Remove-Item Env:TAURI_SIGNING_PRIVATE_KEY_PATH -ErrorAction SilentlyContinue
        }
    }
} elseif ($Bundle) {
    throw "未找到当前版本安装包：$InstallerDir\*_${version}_x64-setup.exe"
}

# 7. 可选：实装校验卸载器签名（静默安装到临时目录，验签后静默卸载）
if ($VerifyUninstaller) {
    if (-not $installers -or $installers.Count -eq 0) { throw "未找到当前版本安装包，无法校验卸载器签名" }
    $probeDir = Join-Path ([System.IO.Path]::GetTempPath()) "apistudio-uninstaller-check-$PID"
    if (Test-Path -LiteralPath $probeDir) { Remove-Item -LiteralPath $probeDir -Recurse -Force }
    Write-Host "==> 校验卸载器签名：静默安装到 $probeDir" -ForegroundColor Cyan
    $proc = Start-Process -FilePath $installers[0].FullName -ArgumentList @("/S", "/D=$probeDir") -Wait -PassThru
    if ($proc.ExitCode -ne 0) { throw "静默安装失败，退出码 $($proc.ExitCode)" }
    $uninstaller = Join-Path $probeDir "uninstall.exe"
    if (-not (Test-Path -LiteralPath $uninstaller)) { throw "安装后未找到卸载器：$uninstaller" }
    & $cli verify $uninstaller
    if ($LASTEXITCODE -ne 0) { throw "卸载器 Authenticode 验签失败：$uninstaller" }
    $unproc = Start-Process -FilePath $uninstaller -ArgumentList "/S" -Wait -PassThru
    if ($unproc.ExitCode -ne 0) { throw "静默卸载失败，退出码 $($unproc.ExitCode)" }
    Start-Sleep -Seconds 2
    Remove-Item -LiteralPath $probeDir -Recurse -Force -ErrorAction SilentlyContinue
}

Write-Host "全部完成。" -ForegroundColor Green
