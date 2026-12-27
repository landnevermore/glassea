// Reine Shortcut- und Gesten-Logik, geteilt von Leiste (ui/chrome.html) und Seiten (CONTENT_JS).
// Tabelle/Defaults/Overrides kommen als JSON aus src/shortcuts.rs.
(function (root) {
  'use strict';
  const MIN_MOVE = 16; // Default-Mindestbewegung, erst danach beginnt eine Geste (Payload: gestureMinMove)
  const SEG = 48; // Mindestlänge eines Richtungssegments
  const MAX_SEGMENTS = 3;
  const FKEY = /^F([1-9]|1[0-9]|2[0-4])$/;
  const NAMED = {
    Space: 1, Escape: 1, Enter: 1, Tab: 1, Backspace: 1, Delete: 1, Insert: 1,
    Home: 1, End: 1, PageUp: 1, PageDown: 1,
    ArrowUp: 1, ArrowDown: 1, ArrowLeft: 1, ArrowRight: 1,
  };
  const MODIFIER_KEYS = { Control: 1, Alt: 1, Shift: 1, Meta: 1, OS: 1 };
  // Identische Einzelzeichen-Allowlist wie shortcuts::normalize_key in src/shortcuts.rs:
  // ASCII-Grafikzeichen (inkl. Shift-Symbole wie '!'), deutsche Umlaute; '+' wird zu '='.
  const UMLAUT = { 'ä': 'Ä', 'ö': 'Ö', 'ü': 'Ü', 'ß': 'ß', 'Ä': 'Ä', 'Ö': 'Ö', 'Ü': 'Ü' };
  const singleChar = (ch) => {
    if (ch === ' ') return 'Space';
    if (ch === '+') return '=';
    if (/[a-z]/i.test(ch)) return ch.toUpperCase();
    if (/[\x21-\x7e]/.test(ch)) return ch;
    return UMLAUT[ch] || '';
  };

  // Tastatur-Event -> kanonische Kombination ("Ctrl+Shift+T", "F5", "Ctrl+=").
  // Gleiche Normalisierung wie shortcuts::canonical_combo in Rust.
  const comboFromEvent = (e) => {
    if (!e) return '';
    // AltGr meldet Windows als Alt+Ctrl – ist aber Textzeichen-Eingabe, kein Shortcut.
    if (e.getModifierState && e.getModifierState('AltGraph')) return '';
    if (e.metaKey) return ''; // Win/Meta wird nicht als Shortcut-Modifier unterstützt (Rust lehnt Meta ab)
    const raw = String(e.key || '');
    if (!raw || MODIFIER_KEYS[raw]) return '';
    let key;
    const shift = !!e.shiftKey;
    if (raw.length === 1) {
      key = singleChar(raw);
      if (!key) return '';
    } else {
      key = raw;
      if (!NAMED[key] && !FKEY.test(key)) return '';
    }
    if (!e.ctrlKey && !e.altKey && !shift && !FKEY.test(key)) return '';
    const parts = [];
    if (e.ctrlKey) parts.push('Ctrl');
    if (e.altKey) parts.push('Alt');
    if (shift) parts.push('Shift');
    parts.push(key);
    return parts.join('+');
  };

  // Kombination -> Aktions-ID. Bei Dopplung gewinnt der erste Eintrag (Editor warnt).
  const buildMap = (actions) => {
    const map = {};
    for (const a of actions || []) {
      if (!a || !a.id || !a.combo) continue;
      if (!Object.prototype.hasOwnProperty.call(map, a.combo)) map[a.combo] = a.id;
    }
    return map;
  };

  const mapCache = new WeakMap();
  const actionFor = (cfg, e) => {
    if (!cfg || !Array.isArray(cfg.actions)) return '';
    const combo = comboFromEvent(e);
    if (!combo) return '';
    let map = mapCache.get(cfg);
    if (!map) { map = buildMap(cfg.actions); mapCache.set(cfg, map); }
    return map[combo] || '';
  };

  // Doppelt belegte Kombinationen in Tabellenreihenfolge der ersten Belegung.
  const findConflicts = (actions) => {
    const groups = [];
    for (const a of actions || []) {
      if (!a || !a.combo || !a.id) continue;
      let g = groups.find((x) => x.combo === a.combo);
      if (!g) { g = { combo: a.combo, ids: [] }; groups.push(g); }
      g.ids.push(a.id);
    }
    return groups.filter((g) => g.ids.length > 1);
  };

  // Bearbeitungs-/Systemkombinationen: werden nicht belegbar (Rust lehnt sie ebenfalls ab).
  const BLOCKED_COMBOS = {
    'Ctrl+C': 1, 'Ctrl+V': 1, 'Ctrl+X': 1, 'Ctrl+A': 1, 'Ctrl+Y': 1,
    'Alt+F4': 1, 'F12': 1, 'Shift+Tab': 1,
  };
  // Browserreservierte Kombinationen: erlaubt, aber der Editor kennzeichnet sie.
  const BROWSER_RESERVED = { 'F5': 1, 'F11': 1, 'Ctrl+W': 1 };

  const comboBlocked = (combo) => {
    const c = String(combo || '');
    if (!c) return false;
    if (BLOCKED_COMBOS[c]) return true;
    const parts = c.split('+');
    const key = parts[parts.length - 1] || '';
    // Shift-only (außer F-Tasten) ist Text-Selektion/Großschreibung, kein Browser-Shortcut.
    return parts.includes('Shift') && !parts.includes('Ctrl') && !parts.includes('Alt') && !FKEY.test(key);
  };
  const isBrowserReserved = (combo) => !!BROWSER_RESERVED[String(combo || '')];

  // Browser-Ebene Aktionen, die auch in Textfeldern der Seite greifen dürfen.
  // Alles andere (Reader, Split, Lesezeichen-Undo, künftige Aktionen) bleibt in Eingabefeldern der Seite.
  const BROWSER_ACTIONS = {
    'tab.new': 1, 'tab.close': 1, 'tab.reopen': 1, 'tab.search': 1, 'tab.split': 0,
    'tab.private': 1, 'nav.address': 1, 'nav.find': 1, 'nav.print': 1, 'nav.reader': 0,
    'nav.passwords': 1, 'nav.commandcenter': 1, 'nav.reload': 1, 'nav.reloadAlt': 1,
    'view.zoomin': 1, 'view.zoominAlt': 1, 'view.zoomout': 1, 'view.zoomreset': 1, 'view.fullscreen': 1,
    'view.screenshot': 1, 'bookmarks.undo': 0,
  };
  const isBrowserAction = (id) => !!BROWSER_ACTIONS[id];
  const ignoreInField = (id, inField) => !!inField && !isBrowserAction(id);

  // Mausbewegung -> höchstens 3 Richtungssegmente ("left", "right", "up", "down").
  // Keine Richtung bei Bewegung unter minMove oder wenn der Zeiger wieder am Start endet.
  const gestureDirection = (points, minMove) => {
    if (!Array.isArray(points) || points.length < 2) return [];
    const min = typeof minMove === 'number' && minMove >= 0 ? minMove : MIN_MOVE;
    const first = points[0];
    const far = (p) => Math.sqrt((p[0] - first[0]) ** 2 + (p[1] - first[1]) ** 2) >= min;
    if (!points.some(far)) return [];
    const out = [];
    let anchor = first;
    for (let i = 1; i < points.length; i++) {
      const p = points[i];
      const dx = p[0] - anchor[0], dy = p[1] - anchor[1];
      if (Math.max(Math.abs(dx), Math.abs(dy)) < SEG) continue;
      const dir = Math.abs(dx) >= Math.abs(dy)
        ? (dx > 0 ? 'right' : 'left')
        : (dy > 0 ? 'down' : 'up');
      if (out[out.length - 1] !== dir) out.push(dir);
      anchor = p;
      if (out.length >= MAX_SEGMENTS) break;
    }
    if (!out.length) {
      const last = points[points.length - 1];
      const dx = last[0] - first[0], dy = last[1] - first[1];
      if (Math.sqrt(dx * dx + dy * dy) < min) return [];
      out.push(Math.abs(dx) >= Math.abs(dy)
        ? (dx > 0 ? 'right' : 'left')
        : (dy > 0 ? 'down' : 'up'));
    }
    return out;
  };

  // v1: nur Einzelrichtungen haben Aktionen; Sequenzen bleiben absichtlich ohne Aktion.
  const gestureAction = (gestures, seq) => {
    if (!gestures || !Array.isArray(seq) || seq.length !== 1) return '';
    const v = gestures[seq[0]];
    return typeof v === 'string' ? v : '';
  };

  root.ProfoxShortcuts = {
    MIN_MOVE, SEG, MAX_SEGMENTS,
    comboFromEvent, buildMap, actionFor, findConflicts, comboBlocked, isBrowserReserved,
    isBrowserAction, ignoreInField, gestureDirection, gestureAction,
  };
})(typeof window !== 'undefined' ? window : globalThis);
