// Paritätstest: führt den JS-@match-Matcher aus src/userscripts.rs
// (JS_MATCH_FN) gegen dieselbe Fall-Tabelle wie der Rust-Test aus.
// Aufruf: node scripts/test-userscripts-match.mjs
import fs from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';

const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..');
const rustSrc = fs.readFileSync(path.join(root, 'src', 'userscripts.rs'), 'utf8');
const m = rustSrc.match(/const JS_MATCH_FN: &str = r##"([\s\S]*?)"##;/);
if (!m) {
  console.error('JS_MATCH_FN nicht in src/userscripts.rs gefunden');
  process.exit(2);
}
const match = eval('(' + m[1] + ')');
const cases = JSON.parse(fs.readFileSync(path.join(root, 'scripts', 'userscripts-match-cases.json'), 'utf8'));
let failed = 0;
for (const [pattern, url, want] of cases) {
  const got = match(pattern, url);
  if (got !== want) {
    failed++;
    console.error(`MISMATCH pattern=${JSON.stringify(pattern)} url=${JSON.stringify(url)} got=${got} want=${want}`);
  }
}
if (failed) {
  console.error(`${failed} von ${cases.length} Fällen fehlgeschlagen`);
  process.exit(1);
}
console.log(`OK: ${cases.length} Match-Fälle stimmen überein`);
