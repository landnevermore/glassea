// Testet die reine Shortcut-/Gesten-Logik aus ui/shortcuts.js gegen scripts/shortcuts-cases.json
// (dieselbe Fall-Tabelle nutzt der Rust-Test in src/shortcuts.rs).
// Aufruf: node scripts/test-shortcuts.mjs
import fs from 'node:fs';
import path from 'node:path';
import vm from 'node:vm';
import { fileURLToPath } from 'node:url';

const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..');
const src = fs.readFileSync(path.join(root, 'ui', 'shortcuts.js'), 'utf8');
vm.runInThisContext(src, { filename: 'ui/shortcuts.js' });
const S = globalThis.ProfoxShortcuts;
if (!S) {
  console.error('ProfoxShortcuts nicht aus ui/shortcuts.js exportiert');
  process.exit(2);
}
const cases = JSON.parse(fs.readFileSync(path.join(root, 'scripts', 'shortcuts-cases.json'), 'utf8'));

let failed = 0;
let passed = 0;
const check = (cond, msg) => {
  if (cond) { passed++; return; }
  failed++;
  console.error('FAIL: ' + msg);
};

for (const [event, want] of cases.events) {
  const got = S.comboFromEvent(event);
  check(got === want, `comboFromEvent(${JSON.stringify(event)}) = ${JSON.stringify(got)}, want ${JSON.stringify(want)}`);
}

// Roundtrip-Parität: jedes Event-Ergebnis muss in Rust canonically bleiben; die JS-Seite
// prüft, dass die Combo stabil durch die eigene Normalisierung läuft (siehe Rust-Test).
for (const [event, want] of cases.events) {
  if (!want) continue;
  const idem = S.comboFromEvent({ key: want.split('+').pop(), ctrlKey: want.includes('Ctrl'),
    altKey: want.includes('Alt'), shiftKey: want.includes('Shift') });
  check(idem === want || want === 'Ctrl+=', `Roundtrip ${JSON.stringify(want)} -> ${JSON.stringify(idem)}`);
}

// AltGraph (z. B. @ auf deutscher Tastatur) wird nicht als Ctrl+Alt gewertet.
check(S.comboFromEvent({ key: '@', ctrlKey: true, altKey: true,
  getModifierState: (k) => k === 'AltGraph' }) === '', 'AltGraph-Event wird ignoriert');
check(S.comboFromEvent({ key: 'r', ctrlKey: true, altKey: true,
  getModifierState: () => false }) === 'Ctrl+Alt+R', 'echtes Ctrl+Alt+R bleibt gültig');

for (const combo of cases.blocked) {
  check(S.comboBlocked(combo) === true, `comboBlocked(${JSON.stringify(combo)}) soll true sein`);
}
for (const combo of cases.blockedOk) {
  check(S.comboBlocked(combo) === false, `comboBlocked(${JSON.stringify(combo)}) soll false sein`);
}
for (const combo of cases.reserved) {
  check(S.isBrowserReserved(combo) === true, `isBrowserReserved(${JSON.stringify(combo)}) soll true sein`);
}
for (const combo of cases.reservedOk) {
  check(S.isBrowserReserved(combo) === false, `isBrowserReserved(${JSON.stringify(combo)}) soll false sein`);
}

// Textfelder in Seiten: Browser-Aktionen dürfen greifen, Reader/Split/Unbekanntes nicht.
check(S.ignoreInField('tab.new', true) === false, 'Browser-Aktion in Textfeld erlaubt');
check(S.ignoreInField('nav.reader', true) === true, 'Reader in Textfeld ignoriert');
check(S.ignoreInField('tab.split', true) === true, 'Split in Textfeld ignoriert');
check(S.ignoreInField('custom.unknown', true) === true, 'unbekannte Aktion in Textfeld ignoriert');
check(S.ignoreInField('nav.reader', false) === false, 'Reader außerhalb Textfeld erlaubt');

for (const g of cases.gestures) {
  const got = S.gestureDirection(g.points);
  check(JSON.stringify(got) === JSON.stringify(g.want),
    `gestureDirection(${JSON.stringify(g.points)}) = ${JSON.stringify(got)}, want ${JSON.stringify(g.want)}`);
}
// gestureMinMove kommt aus dem Payload (Parameter), Default bleibt 16.
check(S.gestureDirection([[100, 100], [106, 100]], 5).join(',') === 'right', 'gestureMinMove=5 löst kleinere Bewegung aus');
check(S.gestureDirection([[100, 100], [106, 100]]).length === 0, 'Default gestureMinMove=16 ignoriert 6px');

const actions = [
  { id: 'tab.new', combo: 'Ctrl+T' },
  { id: 'tab.close', combo: 'Ctrl+W' },
  { id: 'dup.close', combo: 'Ctrl+T' },
  { id: 'nav.reload', combo: 'F5' },
];
const conflicts = S.findConflicts(actions);
check(conflicts.length === 1 && conflicts[0].combo === 'Ctrl+T' &&
  JSON.stringify(conflicts[0].ids) === JSON.stringify(['tab.new', 'dup.close']),
  'findConflicts findet doppelte Kombination in Tabellenreihenfolge');

const cfg = { actions };
check(S.actionFor(cfg, { key: 't', ctrlKey: true }) === 'tab.new', 'actionFor Ctrl+T -> tab.new (erster gewinnt)');
check(S.actionFor(cfg, { key: 'F5' }) === 'nav.reload', 'actionFor F5 -> nav.reload');
check(S.actionFor(cfg, { key: 'w', ctrlKey: true }) === 'tab.close', 'actionFor Ctrl+W -> tab.close');
check(S.actionFor(cfg, { key: 't' }) === '', 'actionFor ohne Modifier -> leer');
check(S.actionFor(cfg, { key: 'Control', ctrlKey: true }) === '', 'actionFor Modifier-only -> leer');

const gestures = { left: 'nav.back', right: 'nav.forward', up: 'tab.new', down: 'tab.close' };
check(S.gestureAction(gestures, ['left']) === 'nav.back', 'Geste links -> nav.back');
check(S.gestureAction(gestures, ['down', 'up']) === '', 'Sequenz hat in v1 keine Aktion');
check(S.gestureAction(gestures, ['up']) === 'tab.new', 'Geste hoch -> tab.new');
check(S.gestureAction(gestures, []) === '', 'leere Sequenz -> keine Aktion');
check(S.gestureAction({ left: '' }, ['left']) === '', 'deaktivierte Geste -> keine Aktion');

if (failed) {
  console.error(`${failed} von ${passed + failed} Fällen fehlgeschlagen`);
  process.exit(1);
}
console.log(`OK: ${passed} Shortcut-/Gesten-Fälle bestanden`);
