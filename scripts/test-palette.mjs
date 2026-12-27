// Testet die reine Kommandopalette-Logik aus ui/palette.js (Fuzzy-Match, Sortierung,
// Gruppen, Highlighting). Aufruf: node scripts/test-palette.mjs
import fs from 'node:fs';
import path from 'node:path';
import vm from 'node:vm';
import { fileURLToPath } from 'node:url';

const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..');
const src = fs.readFileSync(path.join(root, 'ui', 'palette.js'), 'utf8');
vm.runInThisContext(src, { filename: 'ui/palette.js' });
const P = globalThis.ProfoxPalette;
if (!P) {
  console.error('ProfoxPalette nicht aus ui/palette.js exportiert');
  process.exit(2);
}

let failed = 0;
let passed = 0;
const check = (cond, msg) => {
  if (cond) { passed++; return; }
  failed++;
  console.error('FAIL: ' + msg);
};
const ids = (results) => results.map((r) => r.cmd.id);

const cmd = (id, label, extra) => ({ id, label, keywords: '', icon: 'plus', group: 'Test', run: () => {}, ...extra });

// 1. Exakter Treffer vor Präfix vor Wortanfang
{
  const cmds = [
    cmd('word', 'Neuer Tab'),
    cmd('prefix', 'Tab schließen'),
    cmd('exact', 'Tab'),
  ];
  const r = P.searchCommands(cmds, 'tab');
  check(JSON.stringify(ids(r)) === JSON.stringify(['exact', 'prefix', 'word']),
    'exakt > Präfix > Wortanfang, got ' + JSON.stringify(ids(r)));
  check(r[0].rank === 0 && r[1].rank === 1 && r[2].rank === 2,
    'Ränge 0/1/2, got ' + JSON.stringify(r.map((x) => x.rank)));
}

// 2. Präfix vor Subsequenz
{
  const cmds = [
    cmd('sub', 'Netzwerk umschalten'),
    cmd('prefix', 'Neuer Tab'),
  ];
  const r = P.searchCommands(cmds, 'neu');
  check(JSON.stringify(ids(r)) === JSON.stringify(['prefix', 'sub']),
    'Präfix vor Subsequenz, got ' + JSON.stringify(ids(r)));
  check(r[1].rank === 3, 'Subsequenz hat Rang 3, got ' + r[1].rank);
}

// 3. Wortanfang vor Subsequenz
{
  const cmds = [
    cmd('sub', 'Tastaturbelegung'),
    cmd('word', 'Neuer Tab'),
  ];
  const r = P.searchCommands(cmds, 'tab');
  check(JSON.stringify(ids(r)) === JSON.stringify(['word', 'sub']),
    'Wortanfang vor Subsequenz, got ' + JSON.stringify(ids(r)));
}

// 4. Keyword-Match (englisch) und Label schlägt Keyword
{
  const cmds = [
    cmd('kw', 'Etwas ganz anderes', { keywords: 'privat private incognito inprivate' }),
    cmd('label', 'Privatmodus', { keywords: '' }),
  ];
  const kw = P.searchCommands(cmds, 'incognito');
  check(kw.length === 1 && kw[0].cmd.id === 'kw', 'Keyword incognito findet Befehl');
  check(kw[0].rank === 4 && kw[0].keywordMatch === true, 'Keyword-Treffer hat Rang 4');
  const both = P.searchCommands(cmds, 'privat');
  check(JSON.stringify(ids(both)) === JSON.stringify(['label', 'kw']),
    'Label-Treffer vor Keyword-Treffer, got ' + JSON.stringify(ids(both)));
  const phrase = P.searchCommands([
    cmd('zr', 'Zoom zurücksetzen', { keywords: 'zoom reset zurücksetzen 100 normal' }),
  ], 'zoom reset');
  check(phrase.length === 1 && phrase[0].cmd.id === 'zr', 'Keyword-Phrase "zoom reset" matcht');
}

// 5. Leerer Query = Gruppen-Standard (Registry-Reihenfolge, hidden raus, Gruppen in Reihenfolge)
{
  const cmds = [
    cmd('a', 'A', { group: 'Tabs' }),
    cmd('b', 'B', { group: 'System' }),
    cmd('h', 'Hidden', { group: 'System', hidden: true }),
    cmd('c', 'C', { group: 'Tabs' }),
    cmd('d', 'D', { group: 'Ansichten' }),
  ];
  const r = P.searchCommands(cmds, '   ');
  check(JSON.stringify(ids(r)) === JSON.stringify(['a', 'b', 'c', 'd']),
    'leerer Query liefert Registry-Reihenfolge ohne hidden, got ' + JSON.stringify(ids(r)));
  const groups = P.groupResults(r);
  check(JSON.stringify(groups.map((g) => g.group)) === JSON.stringify(['Tabs', 'System', 'Ansichten']),
    'Gruppen in Erstauftreten-Reihenfolge, got ' + JSON.stringify(groups.map((g) => g.group)));
  check(groups[0].items.length === 2 && groups[1].items.length === 1,
    'Gruppen enthalten die richtigen Items');
}

// 6. Highlighting der gematchten Zeichen (Subsequenz "nt" in "Neuer Tab")
{
  const r = P.searchCommands([cmd('x', 'Neuer Tab')], 'nt');
  check(r.length === 1, 'Subsequenz nt matcht Neuer Tab');
  check(JSON.stringify(r[0].labelIndices) === JSON.stringify([0, 6]),
    'Indices [0,6], got ' + JSON.stringify(r[0].labelIndices));
  const segs = P.highlightSegments('Neuer Tab', r[0].labelIndices);
  check(JSON.stringify(segs) === JSON.stringify([
    { text: 'N', hit: true },
    { text: 'euer ', hit: false },
    { text: 'T', hit: true },
    { text: 'ab', hit: false },
  ]), 'highlightSegments, got ' + JSON.stringify(segs));
  const exact = P.highlightSegments('Tab', [0, 1, 2]);
  check(exact.length === 1 && exact[0].hit === true && exact[0].text === 'Tab',
    'exakter Treffer hebt das ganze Label hervor');
}

// 7. Maximal 50 Treffer
{
  const many = [];
  for (let i = 0; i < 80; i++) many.push(cmd('c' + i, 'Befehl ' + i));
  check(P.searchCommands(many, '').length === 50, 'leerer Query auf 50 begrenzt');
  check(P.searchCommands(many, 'befehl').length === 50, 'Suche auf 50 begrenzt');
  check(P.MAX_RESULTS === 50, 'MAX_RESULTS = 50');
  const lim = P.searchCommands(many, 'befehl', { limit: 5 });
  check(lim.length === 5, 'limit-Option wird beachtet');
}

// 8. Kein Treffer, Case-Insensitivity und Umlaute
{
  check(P.searchCommands([cmd('a', 'Neuer Tab')], 'xyzzy').length === 0, 'kein Treffer -> []');
  const r = P.searchCommands([cmd('tr', 'Seite übersetzen (an Dienst senden)')], 'ÜBERSETZEN');
  check(r.length === 1 && r[0].cmd.id === 'tr', 'Groß-/Kleinschreibung + Umlaut');
  const pre = P.searchCommands([cmd('a', 'Neuer Tab')], 'neu');
  check(pre[0].rank === 1 && JSON.stringify(pre[0].labelIndices) === JSON.stringify([0, 1, 2]),
    'Präfix-Indices [0,1,2]');
}

// 9. Sortierung bei gleichem Rang: kürzeres Label zuerst, dann Registry-Reihenfolge
{
  const cmds = [
    cmd('long', 'Tab schließen'),
    cmd('short', 'Tab öffnen'),
    cmd('tieA', 'Tab gehen'),
    cmd('tieB', 'Tab fahren'),
  ];
  const r = P.searchCommands(cmds, 'tab');
  check(JSON.stringify(ids(r)) === JSON.stringify(['tieA', 'short', 'tieB', 'long']),
    'gleicher Rang: Label-Länge dann Registry-Reihenfolge, got ' + JSON.stringify(ids(r)));
}

// 10. keywordMatch akzeptiert Array, groupResults(null), limit 0, Query-Limit 200, hidden
{
  const arr = P.keywordMatch('incognito', ['privat', 'private', 'incognito']);
  check(arr && arr.rank === 4, 'keywordMatch mit Array');
  check(P.groupResults(null).length === 0, 'groupResults(null) -> []');
  check(P.groupResults([null, {}]).length === 0, 'groupResults ignoriert kaputte Einträge');
  check(P.searchCommands([cmd('a', 'Tab')], 'tab', { limit: 0 }).length === 0, 'limit 0 -> []');
  const longQ = '  ' + 'A'.repeat(260);
  check(P.prepareQuery(longQ).length === 200, 'Query wird auf 200 Zeichen gekappt');
  check(P.fuzzyMatch(longQ, 'A'.repeat(200)) !== null, 'gekappter Query matcht');
  const hidden = [cmd('h', 'Tab', { hidden: true }), cmd('v', 'Tab')];
  check(JSON.stringify(ids(P.searchCommands(hidden, 'tab'))) === JSON.stringify(['v']),
    'hidden wird auch bei Suche gefiltert');
  const recent = P.buildRecentResults([
    cmd('h', 'Hidden', { hidden: true }),
    cmd('a', 'A'),
    cmd('b', 'B'),
  ], ['h', 'b', 'unbekannt', 'a']);
  check(JSON.stringify(ids(recent)) === JSON.stringify(['b', 'a']),
    'Recent-Gruppe respektiert hidden/unbekannt und Reihenfolge, got ' + JSON.stringify(ids(recent)));
}

if (failed) {
  console.error(`${failed} Test(s) fehlgeschlagen (${passed} bestanden)`);
  process.exit(1);
}
console.log(`OK: ${passed} Palette-Tests bestanden`);
