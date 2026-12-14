// Bundle size gate. Fails when the built panel is over the budget.
// Usage: node tools/check-bundle-size.mjs <dist dir> <budget.json>
// Budget keys (bytes, gzip unless noted): entryJs, totalJs, totalCss, largestChunk, fontsRaw (woff2, not gzipped), totalRaw.
import { readdirSync, readFileSync, statSync } from 'node:fs';
import { join, relative } from 'node:path';
import { gzipSync } from 'node:zlib';

const dist = process.argv[2] ?? 'dist';
const budgetFile = process.argv[3] ?? 'bundle-budget.json';

function walk(d) {
  return readdirSync(d, { withFileTypes: true }).flatMap((e) => (e.isDirectory() ? walk(join(d, e.name)) : [join(d, e.name)]));
}

const budget = JSON.parse(readFileSync(budgetFile, 'utf8'));
const files = walk(dist).map((f) => {
  const raw = readFileSync(f);
  const rel = relative(dist, f).replace(/\\/g, '/');
  const ext = rel.slice(rel.lastIndexOf('.') + 1);
  return { rel, ext, raw: raw.length, gz: ['js', 'css', 'html', 'svg'].includes(ext) ? gzipSync(raw, { level: 9 }).length : raw.length };
});

const html = readFileSync(join(dist, 'index.html'), 'utf8');
const entryRel = /<script[^>]+src="\.?\/?([^"]+\.js)"/.exec(html)?.[1];
const js = files.filter((f) => f.ext === 'js');
const css = files.filter((f) => f.ext === 'css');
const fonts = files.filter((f) => f.ext === 'woff2');
const sum = (a, k) => a.reduce((n, f) => n + f[k], 0);

const measured = {
  entryJs: files.find((f) => f.rel === entryRel)?.gz ?? 0,
  totalJs: sum(js, 'gz'),
  totalCss: sum(css, 'gz'),
  largestChunk: Math.max(0, ...js.map((f) => f.gz)),
  fontsRaw: sum(fonts, 'raw'),
  totalRaw: sum(files, 'raw')
};

const kb = (n) => `${(n / 1024).toFixed(1)} KB`;
console.log('file'.padEnd(46), 'raw'.padStart(10), 'gzip'.padStart(10));
for (const f of files.sort((a, b) => b.gz - a.gz)) console.log(f.rel.padEnd(46), kb(f.raw).padStart(10), kb(f.gz).padStart(10));
console.log('');
let failed = 0;
for (const [key, value] of Object.entries(measured)) {
  const limit = budget[key];
  const over = typeof limit === 'number' && value > limit;
  if (over) failed++;
  console.log(`${over ? 'FAIL' : 'ok  '} ${key.padEnd(13)} ${kb(value).padStart(10)}${typeof limit === 'number' ? `  (budget ${kb(limit)})` : '  (no budget)'}`);
}
if (!entryRel) {
  console.error('FAIL could not find the entry script in index.html');
  failed++;
}
if (failed) process.exit(1);
console.log('bundle size ok');