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

// Generische Widgets: nur vom Kontext (item.config) abhängig, an beiden Orten nutzbar.
(() => {
  const mk = (tag, cls, text) => {
    const e = document.createElement(tag);
    if (cls) e.className = cls;
    if (text != null) e.textContent = text;
    return e;
  };
  const island = (title, body) => {
    const w = mk('div', 'widget small');
    w.append(mk('div', 'lbl', title), body);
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
      const box = mk('div', 'clockw');
      const t = mk('div', 'clockw-t'), d = mk('div', 'clockw-d');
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
      mk('p', 'notew', (item.config && item.config.text) || 'Notiz…')) });

  GWidgets.define({ id: 'links', label: 'Links', icon: 'link', modes: ['start', 'uspace'],
    defaultSize: { w: 4, h: 2 }, min: { w: 2, h: 1 }, configFields: () => ['links'], custom: true,
    render: (item) => {
      const list = mk('div', 'qlist');
      const links = parseLinks(item.config && item.config.links);
      if (!links.length) list.append(mk('p', 'empty', 'Noch keine Links'));
      for (const l of links.slice(0, 8)) {
        const a = mk('a', 'qrow');
        a.href = l.url;
        a.dataset.f = '';
        a.append(mk('span', 'qtitle', l.title || l.url));
        list.append(a);
      }
      return island(title(item, 'Links'), list);
    } });
})();
