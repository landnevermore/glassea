// Kommandopalette (Quick Commands): reine Match-, Sortier-, Gruppen- und Highlight-Logik.
// Kein DOM – eingebunden in ui/chrome.html über __PALETTE_JS__, getestet per scripts/test-palette.mjs.
(function (root) {
  'use strict';

  const MAX_RESULTS = 50;
  const MAX_QUERY = 200;

  const normalize = (value) => String(value == null ? '' : value).toLocaleLowerCase('de-DE');
  const prepareQuery = (value) => normalize(value).trim().slice(0, MAX_QUERY);

  const isWordChar = (ch) => /[\p{L}\p{N}_]/u.test(ch || '');

  const range = (start, length) => {
    const out = [];
    for (let i = 0; i < length; i++) out.push(start + i);
    return out;
  };

  /**
   * Matcht bereits normalisierten Query q gegen text:
   * exakt (0) > Präfix (1) > Wortanfang (2) > Subsequenz (3).
   * Liefert null ohne Treffer, sonst { rank, start, indices }.
   */
  function fuzzyMatchPrepared(q, text) {
    const t = normalize(text);
    if (!q) return { rank: 0, start: 0, indices: [] };
    if (!t) return null;
    if (t === q) return { rank: 0, start: 0, indices: range(0, t.length) };
    if (t.startsWith(q)) return { rank: 1, start: 0, indices: range(0, q.length) };
    for (let idx = t.indexOf(q); idx >= 0; idx = t.indexOf(q, idx + 1)) {
      if (idx === 0 || !isWordChar(t[idx - 1])) {
        return { rank: 2, start: idx, indices: range(idx, q.length) };
      }
    }
    const indices = [];
    let pos = 0;
    for (const ch of q) {
      const idx = t.indexOf(ch, pos);
      if (idx < 0) return null;
      indices.push(idx);
      pos = idx + 1;
    }
    return { rank: 3, start: indices[0], indices };
  }

  function fuzzyMatch(query, text) {
    return fuzzyMatchPrepared(prepareQuery(query), text);
  }

  /**
   * Keyword-Treffer (deutsch+englisch) für bereits normalisierten Query q:
   * einzelne Keywords und die volle Keyword-Zeile. Zählt immer als Rang 4 – nach jedem Label-Treffer.
   */
  function keywordMatchPrepared(q, keywords) {
    if (!q) return { rank: 0, start: 0, keywordRank: 0 };
    const list = Array.isArray(keywords)
      ? keywords
      : String(keywords == null ? '' : keywords).split(/[\s,;|]+/).filter(Boolean);
    let best = null;
    const consider = (m) => {
      if (!m) return;
      if (!best || m.rank < best.rank || (m.rank === best.rank && m.start < best.start)) {
        best = { rank: m.rank, start: m.start };
      }
    };
    for (const kw of list) consider(fuzzyMatchPrepared(q, kw));
    const joined = list.join(' ');
    if (joined) consider(fuzzyMatchPrepared(q, joined));
    if (!best) return null;
    return { rank: 4, start: best.start, keywordRank: best.rank };
  }

  function keywordMatch(query, keywords) {
    return keywordMatchPrepared(prepareQuery(query), keywords);
  }

  /**
   * Sucht Befehle über Label + Keywords.
   * Leerer Query = Registry-Reihenfolge (Gruppen-Standard), max. limit (Default 50).
   */
  function searchCommands(commands, query, options) {
    const list = Array.isArray(commands) ? commands : [];
    const limit = options && Number.isFinite(options.limit) ? Math.max(0, options.limit) : MAX_RESULTS;
    const q = prepareQuery(query);
    const usable = list.filter((cmd) => cmd && !cmd.hidden);
    if (!q) {
      return usable.slice(0, limit).map((cmd, order) => ({
        cmd, rank: 0, start: 0, labelIndices: [], keywordMatch: false, order,
      }));
    }
    const out = [];
    usable.forEach((cmd, order) => {
      const labelMatch = fuzzyMatchPrepared(q, cmd.label || '');
      if (labelMatch) {
        out.push({
          cmd, rank: labelMatch.rank, start: labelMatch.start,
          labelIndices: labelMatch.indices, keywordMatch: false, order,
        });
        return;
      }
      const kw = keywordMatchPrepared(q, cmd.keywords);
      if (kw) {
        out.push({
          cmd, rank: 4, start: kw.start || 0,
          labelIndices: [], keywordMatch: true, order,
        });
      }
    });
    out.sort((a, b) =>
      a.rank - b.rank ||
      a.start - b.start ||
      (a.cmd.label || '').length - (b.cmd.label || '').length ||
      a.order - b.order);
    return out.slice(0, limit);
  }

  /** Gruppiert Treffer nach cmd.group; Reihenfolge = erstes Auftreten. */
  function groupResults(results) {
    const groups = [];
    const byName = new Map();
    for (const r of results || []) {
      if (!r || !r.cmd) continue;
      const name = r.cmd.group || 'Allgemein';
      let g = byName.get(name);
      if (!g) {
        g = { group: name, items: [] };
        byName.set(name, g);
        groups.push(g);
      }
      g.items.push(r);
    }
    return groups;
  }

  /** Zuletzt-verwendet-Gruppe: bekannte, nicht versteckte Kommandos in Recent-Reihenfolge. */
  function buildRecentResults(commands, recentIds) {
    const list = Array.isArray(commands) ? commands : [];
    const out = [];
    for (const id of recentIds || []) {
      const cmd = list.find((c) => c && c.id === id);
      if (cmd && !cmd.hidden) out.push({ cmd, rank: 0, start: 0, labelIndices: [], keywordMatch: false });
    }
    return out;
  }

  /** Zerlegt ein Label in zusammenhängende { text, hit }-Segmente (für sicheres Highlighting). */
  function highlightSegments(label, indices) {
    const text = String(label == null ? '' : label);
    const set = new Set();
    for (const i of indices || []) {
      if (Number.isInteger(i) && i >= 0 && i < text.length) set.add(i);
    }
    const out = [];
    for (let i = 0; i < text.length; i++) {
      const hit = set.has(i);
      const last = out[out.length - 1];
      if (last && last.hit === hit) last.text += text[i];
      else out.push({ text: text[i], hit });
    }
    return out;
  }

  root.ProfoxPalette = {
    MAX_RESULTS,
    MAX_QUERY,
    normalize,
    prepareQuery,
    fuzzyMatch,
    keywordMatch,
    searchCommands,
    groupResults,
    buildRecentResults,
    highlightSegments,
  };
})(typeof globalThis !== 'undefined' ? globalThis : this);
