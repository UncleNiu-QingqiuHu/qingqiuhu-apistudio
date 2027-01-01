// 以 package.json 的 version 为唯一来源，同步 Cargo.toml、tauri.conf.json 与 Cargo.lock。
// 用法：pnpm version:sync            把 package.json 的版本号写入其余文件
//       pnpm version:sync --check    只校验四处版本号是否一致，不一致时以非零退出（CI 使用）
import { readFileSync, writeFileSync, existsSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";

const checkOnly = process.argv.includes("--check");
const root = join(dirname(fileURLToPath(import.meta.url)), "..");
const pkgPath = join(root, "package.json");
const pkg = JSON.parse(readFileSync(pkgPath, "utf8"));
const version = String(pkg.version || "").trim();
if (!/^\d+\.\d+\.\d+$/.test(version)) {
  console.error(`[version:sync] package.json 中的 version 非法：${version}`);
  process.exit(1);
}

const mismatches = [];

function replaceOnce(file, regex, replacement, label) {
  if (!existsSync(file)) {
    console.warn(`[version:sync] 跳过不存在的文件：${file}`);
    return;
  }
  const text = readFileSync(file, "utf8");
  if (!regex.test(text)) {
    console.warn(`[version:sync] ${label} 未匹配到版本字段：${file}`);
    if (checkOnly) mismatches.push(label);
    return;
  }
  const next = text.replace(regex, replacement);
  if (checkOnly) {
    const same = next === text;
    console.log(`[version:sync] ${label}: ${same ? `已为 ${version}` : "与 package.json 不一致"}`);
    if (!same) mismatches.push(label);
    return;
  }
  writeFileSync(file, next, "utf8");
  console.log(`[version:sync] ${label} -> ${version}`);
}

const cargoToml = join(root, "src-tauri", "Cargo.toml");
replaceOnce(
  cargoToml,
  /(\[package\][\s\S]*?^version\s*=\s*")[^"]+(")/m,
  `$1${version}$2`,
  "Cargo.toml [package].version",
);

const tauriConf = join(root, "src-tauri", "tauri.conf.json");
if (existsSync(tauriConf)) {
  const conf = JSON.parse(readFileSync(tauriConf, "utf8"));
  if (checkOnly) {
    const same = conf.version === version;
    console.log(`[version:sync] tauri.conf.json version: ${same ? `已为 ${version}` : `当前 ${conf.version}，与 package.json 不一致`}`);
    if (!same) mismatches.push("tauri.conf.json version");
  } else {
    conf.version = version;
    writeFileSync(tauriConf, JSON.stringify(conf, null, 2) + "\n", "utf8");
    console.log(`[version:sync] tauri.conf.json version -> ${version}`);
  }
}

// README 版本徽章（中英文两份），防止发版后徽章与实际版本漂移
for (const readme of ["README.md", "README.zh-CN.md"]) {
  replaceOnce(
    join(root, readme),
    /(img\.shields\.io\/badge\/version-)\d+\.\d+\.\d+(-blue)/,
    `$1${version}$2`,
    `${readme} 版本徽章`,
  );
}

// Cargo.lock 中本包条目（若已生成）
const cargoLock = join(root, "src-tauri", "Cargo.lock");
if (existsSync(cargoLock)) {
  const lock = readFileSync(cargoLock, "utf8");
  const re = new RegExp(`(name = "qingqiuhu-apistudio"\\nversion = ")[^"]+(")`);
  if (re.test(lock)) {
    const next = lock.replace(re, `$1${version}$2`);
    if (checkOnly) {
      const same = next === lock;
      console.log(`[version:sync] Cargo.lock qingqiuhu-apistudio: ${same ? `已为 ${version}` : "与 package.json 不一致"}`);
      if (!same) mismatches.push("Cargo.lock qingqiuhu-apistudio");
    } else {
      writeFileSync(cargoLock, next, "utf8");
      console.log(`[version:sync] Cargo.lock qingqiuhu-apistudio -> ${version}`);
    }
  } else {
    console.warn(`[version:sync] Cargo.lock 未找到 qingqiuhu-apistudio 条目：${cargoLock}`);
  }
}

if (checkOnly) {
  if (mismatches.length > 0) {
    console.error(`[version:sync] 校验失败：${mismatches.join("、")} 与 package.json (${version}) 不一致，请执行 pnpm version:sync`);
    process.exit(1);
  }
  console.log(`[version:sync] 校验通过，各处版本号均为 v${version}`);
  process.exit(0);
}

console.log(`[version:sync] 完成，当前版本 v${version}`);
