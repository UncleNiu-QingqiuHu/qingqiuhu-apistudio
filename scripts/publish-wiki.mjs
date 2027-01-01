#!/usr/bin/env node
// 把 docs/wiki/ 发布到 GitHub wiki 仓库（wiki 是产物，不是第二份手稿）：
// 覆盖同名 .md，默认不删除远端多出的页面（--prune 显式删除），有变更时提交并推送。
// 工作副本去向：优先 WIKI_REPO_DIR 指定的既有目录；其次仓库旁的 qingqiuhu-apistudio.wiki/；
// 两者都不可用时自动 clone 到系统临时目录，推送完成后即删除（wiki 目录因此可删可不留）。
import { readdirSync, readFileSync, existsSync, copyFileSync, unlinkSync, mkdtempSync, rmSync } from 'node:fs';
import { join, dirname } from 'node:path';
import { tmpdir } from 'node:os';
import { execSync } from 'node:child_process';
import { fileURLToPath } from 'node:url';

const repoRoot = join(dirname(fileURLToPath(import.meta.url)), '..');
const srcDir = join(repoRoot, 'docs', 'wiki');
const defaultDir = join(repoRoot, '..', 'qingqiuhu-apistudio.wiki');
const prune = process.argv.includes('--prune');
const WIKI_REMOTE = 'qingqiuhu-apistudio.wiki.git';

// 校验某目录是否为本项目 wiki 仓库的有效工作副本
const isWikiCopy = (dir) => {
  try {
    if (!existsSync(join(dir, '.git'))) return false;
    const remote = execSync(`git -C "${dir}" remote get-url origin`, { encoding: 'utf8' }).trim();
    return remote.endsWith(WIKI_REMOTE);
  } catch {
    return false;
  }
};

let destDir = process.env.WIKI_REPO_DIR || defaultDir;
let tempCopy = null; // 临时 clone 路径，发布结束（无论成败）后删除
if (!isWikiCopy(destDir)) {
  const origin = execSync(`git -C "${repoRoot}" remote get-url origin`, { encoding: 'utf8' }).trim();
  const wikiUrl = origin.replace(/\.git$/, '') + '.wiki.git';
  if (!wikiUrl.endsWith(WIKI_REMOTE)) {
    console.error(`无法从主仓库 origin 推导 wiki 地址: ${origin}`);
    process.exit(1);
  }
  destDir = mkdtempSync(join(tmpdir(), 'apistudio-wiki-'));
  tempCopy = destDir;
  console.log(`未找到可用 wiki 工作副本，临时 clone: ${wikiUrl}`);
  execSync(`git -c core.autocrlf=false clone "${wikiUrl}" "${destDir}"`, { stdio: 'inherit' });
}

// 从主仓库继承提交身份（临时 clone 没有局部配置）
let identityArgs = '';
try {
  const name = execSync(`git -C "${repoRoot}" config user.name`, { encoding: 'utf8' }).trim();
  const email = execSync(`git -C "${repoRoot}" config user.email`, { encoding: 'utf8' }).trim();
  identityArgs = `-c user.name="${name}" -c user.email="${email}"`;
} catch {
  console.error('未找到 git 提交身份（主仓库与全局均未配置 user.name/email）');
  if (tempCopy) rmSync(tempCopy, { recursive: true, force: true });
  process.exit(1);
}

try {
  const src = readdirSync(srcDir).filter((f) => f.endsWith('.md'));
  for (const f of src) copyFileSync(join(srcDir, f), join(destDir, f));

  const dest = new Set(readdirSync(destDir).filter((f) => f.endsWith('.md')));
  const extra = [...dest].filter((f) => !src.includes(f));
  if (prune && extra.length) {
    for (const f of extra) unlinkSync(join(destDir, f));
    console.log(`已删除远端多出的页面: ${extra.join(', ')}`);
  } else if (extra.length) {
    console.warn(`远端多出的页面（--prune 可删除）: ${extra.join(', ')}`);
  }

  // 以暂存区实际差异为准：status 可能因 CRLF 归一化误报，add 后真实差异才会浮现
  execSync(`git -C "${destDir}" add -A`, { stdio: 'inherit' });
  const staged = execSync(`git -C "${destDir}" diff --cached --name-only`, { encoding: 'utf8' }).trim();
  if (!staged) {
    console.log('wiki 无实质变更，跳过提交');
  } else {
    console.log(`变更页面: ${staged.split('\n').join(', ')}`);
    execSync(`git -C "${destDir}" ${identityArgs} commit -m "publish: sync wiki from docs/wiki @ ${new Date().toISOString().slice(0, 10)}"`, { stdio: 'inherit' });
    execSync(`git -C "${destDir}" push origin master`, { stdio: 'inherit' });
    console.log(`已发布 ${src.length} 个页面: https://github.com/UncleNiu-QingqiuHu/qingqiuhu-apistudio/wiki`);
  }
} finally {
  if (tempCopy) {
    rmSync(tempCopy, { recursive: true, force: true });
    console.log('临时工作副本已清理');
  }
}
