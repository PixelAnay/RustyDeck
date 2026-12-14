// Compares the @JavascriptInterface methods in the Android Bridge with the bridge definition
// in web/packages/sdk/src/bridge.ts. Run: node tools/check-bridge.mjs
// Passes with a notice while the TypeScript definition does not exist yet.
import { existsSync, readFileSync } from 'node:fs';
import { dirname, join } from 'node:path';
import { fileURLToPath } from 'node:url';

const root = join(dirname(fileURLToPath(import.meta.url)), '..');
const ktPath = join(root, 'android/app/src/main/java/com/projectfuel/rustydeck/Bridge.kt');
const tsPath = join(root, 'web/packages/sdk/src/bridge.ts');

/** Kotlin: names of functions annotated with @JavascriptInterface (annotation may share the line or precede it). */
export function kotlinMethods(src) {
  const names = new Set();
  const re = /@JavascriptInterface\s+(?:@\w+\s+)*(?:public\s+)?fun\s+(\w+)\s*\(/g;
  for (const m of src.matchAll(re)) names.add(m[1]);
  return names;
}

/** TypeScript: string entries of the exported BRIDGE_METHODS and TRANSPORT_METHODS lists (one name per line). */
export function tsMethods(src) {
  const names = new Set();
  for (const list of ['BRIDGE_METHODS', 'TRANSPORT_METHODS']) {
    const m = src.match(new RegExp(`export const ${list}\\s*=\\s*\\[([\\s\\S]*?)\\]`));
    if (!m) throw new Error(`check-bridge: ${list} not found in bridge.ts`);
    for (const s of m[1].matchAll(/'(\w+)'/g)) names.add(s[1]);
  }
  return names;
}

function main() {
  if (!existsSync(ktPath)) {
    console.error(`check-bridge: missing ${ktPath}`);
    process.exit(1);
  }
  const kt = kotlinMethods(readFileSync(ktPath, 'utf8'));
  if (!existsSync(tsPath)) {
    console.log(`check-bridge: ${tsPath} does not exist yet, skipping. Kotlin exposes ${kt.size} methods.`);
    return;
  }
  const ts = tsMethods(readFileSync(tsPath, 'utf8'));
  const onlyKt = [...kt].filter((n) => !ts.has(n)).sort();
  const onlyTs = [...ts].filter((n) => !kt.has(n)).sort();
  if (onlyKt.length || onlyTs.length) {
    if (onlyKt.length) console.error(`In Bridge.kt but not in bridge.ts: ${onlyKt.join(', ')}`);
    if (onlyTs.length) console.error(`In bridge.ts but not in Bridge.kt: ${onlyTs.join(', ')}`);
    process.exit(1);
  }
  console.log(`check-bridge: ok, ${kt.size} methods match.`);
}

if (process.argv[1] && fileURLToPath(import.meta.url) === process.argv[1]) main();

