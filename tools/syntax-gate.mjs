// Syntax-level gate: fail if built panel JS uses syntax or APIs Chromium 80 cannot handle.
import { readdirSync, readFileSync } from 'node:fs';
import { join } from 'node:path';

const dir = process.argv[2] ?? 'dist';
const banned = [
  [/\?\?=|\|\|=|&&=/, 'logical assignment (Chrome 85)'],
  [/static\s*\{/, 'class static block (Chrome 94)'],
  [/\.at\(-?\d/, 'Array.prototype.at (Chrome 92)'],
  [/\bstructuredClone\(/, 'structuredClone (Chrome 98)']
];
function walk(d) {
  return readdirSync(d, { withFileTypes: true }).flatMap((e) => (e.isDirectory() ? walk(join(d, e.name)) : [join(d, e.name)]));
}
let bad = 0;
for (const f of walk(dir).filter((f) => f.endsWith('.js'))) {
  const src = readFileSync(f, 'utf8');
  for (const [re, name] of banned) if (re.test(src)) { console.error(`${f}: ${name}`); bad++; }
}
if (bad) process.exit(1);
console.log('syntax gate ok');

