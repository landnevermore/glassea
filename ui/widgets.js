// Gemeinsames Widget-System für Startseite und User Space.
// Ein Widget = { id, label, icon, modes: ['start'|'uspace', ...], defaultSize, min,
//                configFields(), custom?, render(item) }.
// Jede Seite registriert ihre eigenen Widgets; generische hier definierte laufen an beiden Orten.
window.GWidgets = (() => {
  const reg = new Map();
  const define = (def) => { reg.set(def.id, def); return def; };
  const get = (id) => reg.get(id);
  const list = (mode) => [...reg.values()].filter((d) => !mode || (d.modes || ['start']).includes(mode));
  const render = (id, item) => { const d = reg.get(id); return d ? d.render(item) : null; };
  return { define, get, list, render };
})();

// Eigene Optik der geteilten Widgets (unabhängig von den Seiten-Styles).
(() => {
  if (document.getElementById('__gw_style')) return;
  const st = document.createElement('style');
  st.id = '__gw_style';
  st.textContent = `
  .gw { position: relative; display: flex; flex-direction: column; gap: 6px; padding: 12px 14px;
    min-height: 72px; border-radius: 10px; border: 1px solid var(--stroke);
    background: color-mix(in srgb, var(--bg) 60%, var(--layer)); color: var(--text);
    font: inherit; overflow: hidden; }
  .gw-lbl { display: flex; gap: 8px; align-items: baseline; min-width: 0; font-size: 11px;
    font-weight: 700; letter-spacing: 2px; text-transform: uppercase; color: var(--faint); }
  .gw-clock { font-size: clamp(24px, 3vw, 44px); font-weight: 700; line-height: 1;
    font-variant-numeric: tabular-nums; }
  .gw-date { color: var(--muted); font-size: 12px; }
  .gw-note { margin: 0; color: var(--muted); font-size: 13px; line-height: 1.4; }
  .gw-list { display: flex; flex-direction: column; gap: 2px; min-height: 0; overflow: hidden; }
  .gw-row { display: flex; align-items: center; gap: 8px; min-width: 0; padding: 3px 6px;
    margin-left: -6px; border-radius: 8px; text-decoration: none; color: var(--text); font-size: 13px; }
  .gw-row:hover { background: var(--surface-2); }
  .gw-row span { min-width: 0; white-space: nowrap; overflow: hidden; text-overflow: ellipsis; }
  .gw-empty { color: var(--faint); font-size: 12px; margin: 0; }
  `;
  document.head.append(st);
})();

// Generische Widgets: nur vom Kontext (item.config) abhängig, an beiden Orten nutzbar.
(() => {
  const mk = (tag, cls, text) => {
    const e = document.createElement(tag);
    if (cls) e.className = cls;
    if (text != null) e.textContent = text;
    return e;
  };
  const island = (title, body) => {
    const w = mk('div', 'gw');
    w.append(mk('div', 'gw-lbl', title), body);
    return w;
  };
  const title = (item, fallback) => (item.config && item.config.title) || fallback;
  const parseLinks = (v) => {
    if (Array.isArray(v)) return v.filter((l) => l && l.url);
    return String(v || '').split('\n').map((s) => s.trim()).filter(Boolean).map((s) => {
      const [a, b] = s.split('|').map((p) => p.trim());
      return b ? { title: a, url: b } : { title: s, url: s };
    }).filter((l) => l.url);
  };

  GWidgets.define({ id: 'clock', label: 'Uhr', icon: 'clock', modes: ['start', 'uspace'],
    defaultSize: { w: 4, h: 1 }, min: { w: 2, h: 1 }, configFields: () => [], custom: true,
    render: (item) => {
      const box = mk('div');
      const t = mk('div', 'gw-clock'), d = mk('div', 'gw-date');
      box.append(t, d);
      const paint = () => {
        const now = new Date();
        t.textContent = now.toLocaleTimeString('de-DE', { hour: '2-digit', minute: '2-digit' });
        d.textContent = now.toLocaleDateString('de-DE', { weekday: 'long', day: 'numeric', month: 'long' });
      };
      paint();
      const iv = setInterval(() => { if (!document.contains(box)) { clearInterval(iv); return; } paint(); }, 30000);
      return island(title(item, 'Uhr'), box);
    } });

  GWidgets.define({ id: 'note', label: 'Notiz', icon: 'file', modes: ['start', 'uspace'],
    defaultSize: { w: 4, h: 2 }, min: { w: 2, h: 1 }, configFields: () => ['text'], custom: true,
    render: (item) => island(title(item, 'Notiz'),
      mk('p', 'gw-note', (item.config && item.config.text) || 'Notiz…')) });

  GWidgets.define({ id: 'links', label: 'Links', icon: 'link', modes: ['start', 'uspace'],
    defaultSize: { w: 4, h: 2 }, min: { w: 2, h: 1 }, configFields: () => ['links'], custom: true,
    render: (item) => {
      const list = mk('div', 'gw-list');
      const links = parseLinks(item.config && item.config.links);
      if (!links.length) list.append(mk('p', 'gw-empty', 'Noch keine Links'));
      for (const l of links.slice(0, 8)) {
        const a = mk('a', 'gw-row');
        // Nur echte Web-URLs verlinken – Konfig-Text kann javascript: enthalten.
        if (/^https?:\/\//i.test(l.url)) a.href = l.url;
        a.dataset.f = '';
        a.append(mk('span', '', l.title || l.url));
        list.append(a);
      }
      return island(title(item, 'Links'), list);
    } });
})();
