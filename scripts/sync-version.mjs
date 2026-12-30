// 以 package.json 的 version 为唯一来源，同步 Cargo.toml、tauri.conf.json 与 Cargo.lock。
// 用法：pnpm version:sync
import { readFileSync, writeFileSync, existsSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";

const root = join(dirname(fileURLToPath(import.meta.url)), "..");
const pkgPath = join(root, "package.json");
const pkg = JSON.parse(readFileSync(pkgPath, "utf8"));
const version = String(pkg.version || "").trim();
if (!/^\d+\.\d+\.\d+$/.test(version)) {
  console.error(`[version:sync] package.json 中的 version 非法：${version}`);
  process.exit(1);
}

function replaceOnce(file, regex, replacement, label) {
  if (!existsSync(file)) {
    console.warn(`[version:sync] 跳过不存在的文件：${file}`);
    return;
  }
  const text = readFileSync(file, "utf8");
  if (!regex.test(text)) {
    console.warn(`[version:sync] ${label} 未匹配到版本字段：${file}`);
    return;
  }
  writeFileSync(file, text.replace(regex, replacement), "utf8");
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
  conf.version = version;
  writeFileSync(tauriConf, JSON.stringify(conf, null, 2) + "\n", "utf8");
  console.log(`[version:sync] tauri.conf.json version -> ${version}`);
}

// Cargo.lock 中本包条目（若已生成）
const cargoLock = join(root, "src-tauri", "Cargo.lock");
if (existsSync(cargoLock)) {
  const lock = readFileSync(cargoLock, "utf8");
  const re = new RegExp(`(name = "qingqiuhu-apistudio"\\nversion = ")[^"]+(")`);
  if (re.test(lock)) {
    writeFileSync(cargoLock, lock.replace(re, `$1${version}$2`), "utf8");
    console.log(`[version:sync] Cargo.lock qingqiuhu-apistudio -> ${version}`);
  }
}

console.log(`[version:sync] 完成，当前版本 v${version}`);
