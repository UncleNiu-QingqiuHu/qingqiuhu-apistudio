#!/usr/bin/env node
// Wiki 源文档校验：docs/wiki/ 下所有 [[页面]] 与 (<页面>) 链接必须指向存在的页面，
// 并拦截已判定过期的表述（两代数据模型并存、CORS 方向写反等），防止再次漂移。
import { readdirSync, readFileSync, existsSync } from 'node:fs';
import { join, dirname } from 'node:path';
import { fileURLToPath } from 'node:url';

const wikiDir = join(dirname(fileURLToPath(import.meta.url)), '..', 'docs', 'wiki');
const files = readdirSync(wikiDir).filter((f) => f.endsWith('.md'));

// 过期表述黑名单：每条都是这次审出并已修正的说法，回归即失败。
// 片段取自旧句的"无条件断言"部分，避免误伤带「默认工作区」限定的新表述。
const FORBIDDEN = [
  { re: /所有业务数据(均)?保?存在?本机.{0,6}SQLite|保存在本机的 SQLite 文件里|stays in a local SQLite file/, why: '旧数据模型：SQLite 不是事实源' },
  { re: /全部业务数据落在一个 SQLite|lives in a single SQLite/, why: '旧数据模型：SQLite 不是事实源' },
  { re: /同一个 SQLite 文件|read and write the same SQLite file/, why: '旧数据模型：应为「共用同一数据目录」' },
  { re: /主库|main database/, why: '旧数据模型标记词：SQLite 应称「索引库 / index database」' },
  { re: /因此把软件文件夹整体拷走即可携带全部数据|把软件文件夹整体拷走即可携带全部数据，适合|carries all your data with it|carries all data with it\./, why: '旧备份口径：未限定「默认工作区」' },
  { re: /带 ?`?Origin`? 时回显来源并允许凭据，否则为/, why: 'CORS 方向写反：仅回环来源回显 Origin' },
  { re: /echoing `?Origin`? with credentials( allowed)? when present/, why: 'CORS 方向写反：仅回环来源回显 Origin' },
];

const problems = [];
for (const file of files) {
  const text = readFileSync(join(wikiDir, file), 'utf8');
  for (const { re, why } of FORBIDDEN) {
    if (re.test(text)) problems.push(`${file}: 禁用词「${re}」— ${why}`);
  }
  // 坏链检查：[[Page]] / [[Page|label]] 与 (<Page>) 两种内部链接形式
  const targets = new Set();
  for (const m of text.matchAll(/\[\[([^\]|#]+)(?:\|[^\]]*)?\]\]/g)) targets.add(m[1].trim());
  for (const m of text.matchAll(/\(<([^>]+)>\)/g)) targets.add(m[1].trim());
  for (const t of targets) {
    if (/^(https?:)?\/\//i.test(t)) continue;
    if (!existsSync(join(wikiDir, `${t}.md`))) problems.push(`${file}: 坏链「${t}」（无 ${t}.md）`);
  }
}

if (problems.length) {
  console.error(`wiki 校验失败（${problems.length} 处）：`);
  for (const p of problems) console.error(`  - ${p}`);
  process.exit(1);
}
console.log(`wiki 校验通过：${files.length} 个文件，链接与禁用词检查无问题`);
