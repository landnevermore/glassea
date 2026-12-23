// Toast-System für Leiste und Seiten: unten rechts, Glas-Optik.
// Eingebettet über den Platzhalter __TOAST_JS__ in ui/chrome.html und CONTENT_JS.
// Shadow DOM hält Seiten-CSS draußen; alle Styles inline (CSP-fest).
(() => {
  const ICONS = {
    info: '<circle cx="12" cy="12" r="10"/><path d="M12 16v-4"/><path d="M12 8h.01"/>',
    success: '<path d="M20 6 9 17l-5-5"/>',
    error: '<circle cx="12" cy="12" r="10"/><path d="m15 9-6 6"/><path d="m9 9 6 6"/>',
    download: '<path d="M12 15V3"/><path d="M21 15v4a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2v-4"/><path d="m7 10 5 5 5-5"/>',
    key: '<path d="M2.586 17.414A2 2 0 0 0 2 18.828V21a1 1 0 0 0 1 1h3a1 1 0 0 0 1-1v-1a1 1 0 0 1 1-1h1a1 1 0 0 0 1-1v-1a1 1 0 0 1 1-1h.172a2 2 0 0 0 1.414-.586l.814-.814a6.5 6.5 0 1 0-4-4z"/>',
  };
  const COLORS = { info: '#60cdff', success: '#69db7c', error: '#ff8787', download: '#60cdff', key: '#ffd43b' };
  let host = null, box = null;
  const ensure = () => {
    if (host && host.isConnected) return;
    host = document.createElement('div');
    host.id = '__profox_toast_host';
    host.setAttribute('role', 'status');
    host.setAttribute('aria-live', 'polite');
    host.setAttribute('aria-atomic', 'true');
    Object.assign(host.style, { position: 'fixed', right: '16px', bottom: '16px',
      zIndex: '2147483647', pointerEvents: 'none' });
    const root = host.attachShadow ? host.attachShadow({ mode: 'open' }) : host;
    box = document.createElement('div');
    Object.assign(box.style, { display: 'flex', flexDirection: 'column', alignItems: 'flex-end', gap: '10px' });
    root.append(box);
    (document.body || document.documentElement).append(host);
  };
  window.__profoxToast = (kind, title, text, timeout) => {
    if (!document.documentElement) return;
    ensure();
    kind = ICONS[kind] ? kind : 'info';
    const dark = !matchMedia('(prefers-color-scheme: light)').matches;
    const reduce = matchMedia('(prefers-reduced-motion: reduce)').matches;
    const el = document.createElement('div');
    // Island-Optik wie Leiste/User Space: 10px Radius, Glas mit Blur, Akzentkante links.
    Object.assign(el.style, { pointerEvents: 'auto', display: 'flex', gap: '12px', alignItems: 'flex-start',
      minWidth: '250px', maxWidth: '400px', padding: '12px 16px 12px 13px', borderRadius: '10px',
      background: dark ? 'rgba(30,30,34,.92)' : 'rgba(249,249,249,.95)',
      color: dark ? 'rgba(255,255,255,.96)' : 'rgba(0,0,0,.8956)',
      border: '1px solid ' + (dark ? 'rgba(255,255,255,.09)' : 'rgba(0,0,0,.07)'),
      borderLeft: '3px solid ' + COLORS[kind],
      boxShadow: '0 12px 32px rgba(0,0,0,.42), inset 0 1px 0 rgba(255,255,255,.05)',
      backdropFilter: 'blur(22px) saturate(1.35)', WebkitBackdropFilter: 'blur(22px) saturate(1.35)',
      cursor: 'pointer', font: '13px "Montserrat","Segoe UI",system-ui,sans-serif',
      opacity: '0', transform: 'translateY(8px)', transition: reduce ? 'none' : 'opacity .18s ease, transform .18s ease' });
    if (kind === 'error') el.setAttribute('role', 'alert');
    const ic = document.createElement('div');
    Object.assign(ic.style, { flex: 'none', display: 'grid', placeItems: 'center', width: '26px', height: '26px',
      borderRadius: '8px', marginTop: '0', color: COLORS[kind],
      background: 'color-mix(in srgb, ' + COLORS[kind] + ' 15%, transparent)' });
    ic.innerHTML = '<svg aria-hidden="true" focusable="false" style="width:15px;height:15px;stroke:currentColor;fill:none;stroke-width:2;stroke-linecap:round;stroke-linejoin:round" viewBox="0 0 24 24">' + ICONS[kind] + '</svg>';
    const mid = document.createElement('div');
    Object.assign(mid.style, { minWidth: '0', display: 'flex', flexDirection: 'column', gap: '3px' });
    if (title) {
      const t = document.createElement('div');
      Object.assign(t.style, { fontWeight: '600', letterSpacing: '.2px', overflowWrap: 'anywhere' });
      t.textContent = title;
      mid.append(t);
    }
    if (text) {
      const x = document.createElement('div');
      Object.assign(x.style, { opacity: '.72', fontSize: '12px', lineHeight: '1.45', overflowWrap: 'anywhere' });
      x.textContent = text;
      mid.append(x);
    }
    el.append(ic, mid);
    let timer = 0;
    const kill = () => {
      clearTimeout(timer);
      el.style.opacity = '0';
      el.style.transform = 'translateY(8px)';
      setTimeout(() => el.remove(), 200);
    };
    el.onclick = kill;
    el.tabIndex = 0;
    el.onkeydown = (e) => {
      if (e.key === 'Escape' || e.key === 'Enter' || e.key === ' ') { e.preventDefault(); kill(); }
    };
    box.append(el);
    // Genau ein Toast: die neue Meldung ersetzt die alte – gleiche Position, nur die Art wechselt.
    for (const old of [...box.children]) if (old !== el) old.remove();
    const arm = () => { clearTimeout(timer); timer = setTimeout(kill, timeout || (kind === 'error' ? 8000 : 5000)); };
    el.onmouseenter = () => { clearTimeout(timer); el.style.borderColor = COLORS[kind]; };
    el.onmouseleave = () => { el.style.borderColor = dark ? 'rgba(255,255,255,.09)' : 'rgba(0,0,0,.07)'; arm(); };
    el.onfocus = () => clearTimeout(timer);
    el.onblur = arm;
    arm();
    requestAnimationFrame(() => { el.style.opacity = '1'; el.style.transform = 'none'; });
  };
})();
