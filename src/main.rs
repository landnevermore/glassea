// Glassea: minimal browser shell over the system WebView2 runtime (no bundled engine).
#![windows_subsystem = "windows"]
mod bookmarks;
mod credentials;
mod downloads;
mod extensions;
mod firefox;
mod pwa;
mod torrents;
mod updater;

use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use tao::dpi::{PhysicalPosition, PhysicalSize, Position, Size};
use tao::event::{ElementState, Event, MouseButton, WindowEvent};
use tao::event_loop::{ControlFlow, EventLoopBuilder, EventLoopProxy, EventLoopWindowTarget};
use tao::window::{Window, WindowBuilder};
use wry::{
    NewWindowResponse, PageLoadEvent, Rect, WebContext, WebView, WebViewBuilder,
    WebViewBuilderExtWindows, WebViewExtWindows,
};

const CHROME_H: f64 = 76.0; // Tab-Zeile (36) + Such-Zeile (40)
const SHADOW_PAD: f64 = 8.0; // transparente Zone unter der Leiste, damit Schatten nicht abgeschnitten werden
const APP_CONTROLS_W: f64 = 152.0; // rechte Zone der App-Titelleiste: User-Space-Button + Fenster-Buttons
const CHROME_HTML: &str = include_str!("../ui/chrome.html");
const TOAST_JS: &str = include_str!("../ui/toast.js");
const DND_JS: &str = include_str!("../ui/dnd.js");
const WIDGETS_JS: &str = include_str!("../ui/widgets.js");
const THEME_CSS: &str = include_str!("../ui/theme.css");
const HISTORY_MAX: usize = 500; // gespeicherte Verlaufseinträge (profox-data/history.json)
const HISTORY_PUSH: usize = 100; // an die User Space gesendete Einträge
const CRED_UNLOCK_SECS: u64 = 300; // PIN-Entsperrung gilt 5 Minuten

// In jede Content-Seite injiziert: weiches Einblenden + Tastatur-Shortcuts -> IPC an die Shell.
// window-Capture: läuft vor allen Seiten-Handlern (Seiten fangen z. B. Ctrl+K selbst ab).
const CONTENT_JS: &str = r#"
// Toast-System (unten rechts) – geteilt mit ui/chrome.html.
__TOAST_JS__
// Weiches Einblenden: Theme-Fläche über der Seite, blendet nach dem ersten Paint aus,
// damit Laden/Navigation nicht als hartes Aufblitzen sichtbar wird.
(() => {
  const apply = () => {
    if (!document.documentElement) { setTimeout(apply, 0); return; }
    const v = document.createElement('div');
    Object.assign(v.style, {
      position: 'fixed', inset: '0', zIndex: '2147483647', pointerEvents: 'none',
      background: '__BG__', opacity: '1', transition: 'opacity .12s ease',
    });
    document.documentElement.appendChild(v);
    const hide = () => { v.style.opacity = '0'; setTimeout(() => v.remove(), 140); };
    const paint = () => requestAnimationFrame(hide);
    if (document.readyState === 'interactive' || document.readyState === 'complete') paint();
    else document.addEventListener('DOMContentLoaded', paint, { once: true });
    setTimeout(hide, 700); // Fallback, falls die Seite nie fertig lädt
  };
  apply();
})();

window.addEventListener('keydown', (e) => {
  if (!window.ipc) return;
  if (e.key === 'F11') { e.preventDefault(); e.stopImmediatePropagation(); window.ipc.postMessage('fullscreen'); return; }
  if (e.key === 'F5' || (e.ctrlKey && e.key.toLowerCase() === 'r')) {
    e.preventDefault(); e.stopImmediatePropagation(); window.ipc.postMessage('reload'); return;
  }
  if (!e.ctrlKey) return;
  const k = e.key.toLowerCase();
  let m = null;
  if (k === 'l') m = 'focusurl';
  else if (k === 'k') m = 'commandcenter';
  else if (k === 't') m = 'newtab';
  else if (k === 'w') m = 'closetab';
  else if (k === 'p' && e.shiftKey) m = 'credpanel';
  if (m) { e.preventDefault(); e.stopImmediatePropagation(); window.ipc.postMessage(m); }
}, true);

// Lesezeichen-Shelf: Maus am unteren Rand melden. Rust entscheidet, ob diese Fläche
// wirklich am Fensterboden liegt (in Split-View liegt die obere Fläche an der Trennlinie).
let __shelfHot = 0;
addEventListener('mousemove', (e) => {
  const now = Date.now();
  if (now - __shelfHot < 500 || e.clientY < innerHeight - 8) return;
  __shelfHot = now;
  try { window.ipc && window.ipc.postMessage('shelfhot'); } catch (_) {}
}, { passive: true });

// Split-Griff: Akzentlinie mit Punkten am Rand der Fläche, ein-/ausgeblendet von Rust
// (die Trennlinie selbst ist ein natives Fensterstück, hier wird nur daneben gezeichnet).
window.__glasseaSplit = (side, on, color) => {
  let el = document.getElementById('__glassea_split');
  if (!el) {
    el = document.createElement('div');
    el.id = '__glassea_split';
    el.setAttribute('aria-hidden', 'true');
    document.documentElement.appendChild(el);
  }
  if (!on) { el.style.display = 'none'; return; }
  const vertical = side === 'left' || side === 'right';
  Object.assign(el.style, {
    position: 'fixed', zIndex: '2147483646', pointerEvents: 'none', display: 'block',
    background: color || '#60cdff', borderRadius: '3px', boxShadow: '0 0 10px rgba(0,0,0,.45)',
    backgroundImage: 'repeating-linear-gradient(' + (vertical ? '0deg' : '90deg') +
      ', rgba(255,255,255,.85) 0 3px, transparent 3px 9px)',
    top: vertical ? '0' : side === 'bottom' ? 'auto' : '0',
    bottom: vertical ? '0' : side === 'bottom' ? '0' : 'auto',
    left: vertical ? (side === 'right' ? 'auto' : '0') : '0',
    right: vertical ? (side === 'right' ? '0' : 'auto') : '0',
    width: vertical ? '5px' : 'auto',
    height: vertical ? 'auto' : '5px',
  });
};

// Oberste sichtbare Seitenfarbe an die Leiste melden: sie setzt die Seite oben fort.
const topColor = () => {
  // Was berührt die oberste Kante? Erste deckende Hintergrundfarbe des Elements dort.
  for (const x of [4, innerWidth / 2, innerWidth - 4]) {
    let el = document.elementFromPoint(x, 1);
    while (el) {
      const c = getComputedStyle(el).backgroundColor;
      if (c && c !== 'transparent' && c !== 'rgba(0, 0, 0, 0)') return c;
      el = el.parentElement;
    }
  }
  return getComputedStyle(document.body || document.documentElement).backgroundColor;
};
const probe = () => {
  const c = topColor();
  const m = c.match(/rgba?\(([^)]+)\)/);
  if (!m) return;
  const p = m[1].split(',').map(Number);
  // Nichts Deckendes gefunden (alpha 0) -> weißer Seitenhintergrund, nicht schwarz.
  const rgb = p.length > 3 && p[3] === 0 ? [255, 255, 255] : p;
  const a = rgb.length > 3 ? rgb[3] : 1;
  // Alpha behalten: die Startseite ist zu 74 % deckend über Mica – ohne Alpha wirkt die Leiste zu dunkel.
  const col = a < 1
    ? 'rgba(' + rgb[0] + ',' + rgb[1] + ',' + rgb[2] + ',' + a + ')'
    : 'rgb(' + rgb[0] + ',' + rgb[1] + ',' + rgb[2] + ')';
  const key = col;
  const now = Date.now();
  // Nur bei echter Änderung melden, aber alle 2 s trotzdem wiederholen
  // (eine verlorene Erstmeldung darf die Leiste nicht dauerhaft einfrieren).
  if (key === probe.last && now - (probe.lastAt || 0) < 2000) return;
  probe.last = key; probe.lastAt = now;
  const light = 0.2126*rgb[0] + 0.7152*rgb[1] + 0.0722*rgb[2] > 140;
  if (window.ipc) window.ipc.postMessage('pagebg ' + (light ? 1 : 0) + ' ' + col);
};
// Späte Farbwechsel (SPA-Routen, Theme-Umschalter, nachgeladene Header) nachziehen.
let probeTimer = 0;
const reprobe = () => { clearTimeout(probeTimer); probeTimer = setTimeout(probe, 120); };
// documentElement existiert beim Init-Script noch nicht immer -> nachziehen.
const watch = () => {
  if (!document.documentElement) { setTimeout(watch, 0); return; }
  new MutationObserver(reprobe).observe(document.documentElement, { attributes: true, subtree: true, attributeFilter: ['style', 'class'], childList: true });
  document.addEventListener('visibilitychange', () => { if (!document.hidden) reprobe(); });
  window.addEventListener('pageshow', reprobe);
  window.addEventListener('resize', reprobe);
  document.addEventListener('scroll', reprobe, { passive: true, capture: true });
  if (document.readyState === 'complete') probe();
  else window.addEventListener('load', probe, { once: true });
};
watch();

// Chrome-Web-Store: das Design des Store-Buttons durch unseren Install-Button ersetzen.
(() => {
  let mine = null;
  const tick = () => {
    if (location.hostname !== 'chromewebstore.google.com') return;
    const m = location.pathname.match(/\/([a-p]{32})(?:\/|$)/);
    const id = m ? m[1] : '';
    if (!id) { if (mine) { mine.remove(); mine = null; } return; }
    if (mine && mine.isConnected) return;
    // Store-Button finden - auch in Shadow Roots (Web Components).
    const collect = (root, out) => {
      for (const el of root.querySelectorAll('button, a, [role="button"], cr-button')) out.push(el);
      for (const el of root.querySelectorAll('*')) if (el.shadowRoot) collect(el.shadowRoot, out);
      return out;
    };
    let target = null;
    for (const el of collect(document, [])) {
      if (el.id === '__profox_extbtn') continue;
      const t = ((el.textContent || '') + ' ' + (el.getAttribute('aria-label') || '')).trim();
      if (/hinzuf|add to chrome|nicht verf|not available|installieren/i.test(t)) { target = el; break; }
    }
    const b = document.createElement('button');
    mine = b;
    b.id = '__profox_extbtn';
    b.type = 'button';
    if (target) target.replaceWith(b);
    Object.assign(b.style, { padding: '12px 20px', borderRadius: '10px', border: '1px solid #60cdff',
      background: '#1c1b22', color: '#fff', font: '600 14px "Montserrat","Segoe UI",sans-serif',
      cursor: 'pointer', boxShadow: '0 8px 24px rgba(0,0,0,.45)' });
    if (!target) Object.assign(b.style, { position: 'fixed', right: '20px', bottom: '20px', zIndex: '2147483646' });
    b.textContent = 'In Glassea installieren';
    b.onclick = () => {
      if (window.ipc) window.ipc.postMessage('extinstall ' + id);
      b.textContent = 'Wird installiert…';
    };
    if (!target) document.body.append(b);
  };
  setInterval(tick, 1000);
})();

// Login-Feld erkannt -> Shell zeigt das Autofill-Menü über dem Feld.
// __profoxPwEl merkt sich das Feld, damit das Füllen exakt dorthin schreibt.
const loginProbe = () => {
  if (window.__profoxNoProbe) return;
  let el = document.activeElement;
  if (!(el && el.matches && el.matches('input[type=password]') && el.getClientRects().length > 0)) {
    el = [...document.querySelectorAll('input[type=password]')].find((e) => e.getClientRects().length > 0);
  }
  if (!el) return;
  window.__profoxPwEl = el;
  if (window.ipc) window.ipc.postMessage('loginform');
};
// Nur bei Fokus anbieten (kein ungefragtes Menü beim Laden);
// SPAs bauen Login-Formulare erst später -> focusin deckt das ab.
document.addEventListener('focusin', (e) => {
  if (e.target.matches && e.target.matches('input[type=password]')) loginProbe();
}, true);

// PWA-Manifest erkennen: die Shell zeigt dann "Als App installieren" im Kontextmenü.
const manifestProbe = () => {
  if (window.__profoxManifest) return;
  const link = document.querySelector('link[rel~="manifest"]');
  if (!link || !link.href) return;
  fetch(link.href, { credentials: 'include' })
    .then((r) => (r.ok ? r.json() : null))
    .then((m) => {
      if (!m || typeof m !== 'object') return;
      window.__profoxManifest = { url: link.href, manifest: m };
      if (window.ipc) window.ipc.postMessage('pwamanifest ' + JSON.stringify(window.__profoxManifest));
    })
    .catch(() => {});
};
if (document.readyState === 'complete') manifestProbe();
else window.addEventListener('load', manifestProbe, { once: true });

// App-Modus-Bridge: die Shell ruft __glasseaSetTitlebar mit der Titelzonen-Geometrie auf.
// Die App darf ihre Titelleiste selbst zeichnen (window-controls-overlay-Ersatz).
(() => {
  const ipc = (m) => window.ipc && window.ipc.postMessage(m);
  let geom = { x: 0, y: 0, width: 0, height: 0, visible: true };
  window.glassea = {
    isApp: false,
    // Meldung an den Nutzer als Toast in der Leiste (unten rechts).
    notify(text) { ipc('toast ' + String(text || '').slice(0, 200)); },
    setTitlebar(cfg) { if (window.__glasseaApp) ipc('apptitlebar ' + JSON.stringify(cfg || {})); },
    window(action) { if (window.__glasseaApp) ipc('appwin ' + action); },
    exitApp() { if (window.__glasseaApp) ipc('appexit'); },
    setTitle(t) { if (window.__glasseaApp) ipc('apptitle ' + String(t || '')); },
    openTab(u) { if (window.__glasseaApp) ipc('appopenurl ' + String(u || '')); },
    openExternal(u) { if (window.__glasseaApp) ipc('appexternal ' + String(u || '')); },
  };
  window.__glasseaSetTitlebar = (g) => {
    if (!g) return;
    geom = g;
    window.__glasseaApp = true;
    window.glassea.isApp = true;
    // Init-Script läuft vor dem Parsen -> documentElement kann noch fehlen.
    const applyVars = () => {
      if (!document.documentElement) { setTimeout(applyVars, 0); return; }
      const s = document.documentElement.style;
      s.setProperty('--titlebar-area-x', (g.x || 0) + 'px');
      s.setProperty('--titlebar-area-y', (g.y || 0) + 'px');
      s.setProperty('--titlebar-area-width', Math.max(0, g.width || 0) + 'px');
      s.setProperty('--titlebar-area-height', (g.height || 0) + 'px');
      if (g.color) s.setProperty('--titlebar-area-color', g.color);
    };
    applyVars();
    if (!navigator.windowControlsOverlay) {
      const listeners = new Set();
      const ov = {
        visible: !!g.visible,
        getTitlebarAreaRect: () => new DOMRect(geom.x || 0, geom.y || 0, Math.max(0, geom.width || 0), geom.height || 0),
        addEventListener(t, f) { if (t === 'geometrychange' && f) listeners.add(f); },
        removeEventListener(t, f) { if (t === 'geometrychange') listeners.delete(f); },
        ongeometrychange: null,
        dispatchEvent(e) {
          if (e.type !== 'geometrychange') return true;
          if (ov.ongeometrychange) { try { ov.ongeometrychange(e); } catch (_) {} }
          listeners.forEach((f) => { try { f(e); } catch (_) {} });
          return true;
        },
      };
      Object.defineProperty(navigator, 'windowControlsOverlay', { value: ov, configurable: true });
      window.__glasseaOverlay = ov;
    }
    const ov = window.__glasseaOverlay;
    if (ov) { ov.visible = !!g.visible; ov.dispatchEvent(new Event('geometrychange')); }
  };
  if (window.__glasseaBoot) window.__glasseaSetTitlebar(window.__glasseaBoot);
})();

// Lesezeichen-Shelf: Maus am unteren Rand öffnet die Leisten-Ansicht.
let lastShelf = 0;
document.addEventListener('mousemove', (e) => {
  if (!window.ipc) return;
  const now = Date.now();
  if (now - lastShelf < 500) return;
  if (e.clientY > window.innerHeight - 8) { lastShelf = now; window.ipc.postMessage('shelfopen'); }
}, { passive: true });

// Kino-Modus: in Fullscreen blendet die Chrome-Leiste aus; Maus an der Oberkante holt sie zurück.
let lastTop = 0;
document.addEventListener('mousemove', (e) => {
  if (!window.ipc) return;
  const now = Date.now();
  if (now - lastTop < 250) return;
  if (e.clientY < 90) { lastTop = now; window.ipc.postMessage('topmouse'); }
  else if (e.clientY > 160) { lastTop = now; window.ipc.postMessage('leavetop'); }
}, { passive: true });

// Eigenes Kontextmenü statt des WebView2-Standardmenüs (rechts: gleiche Optik wie Leiste).
(() => {
  let menu = null, prevFocus = null;
  const close = () => {
    if (menu) { menu.remove(); menu = null; }
    if (prevFocus) { if (prevFocus.isConnected && prevFocus.focus) prevFocus.focus(); prevFocus = null; }
  };
  const copyText = (t) => {
    const ta = document.createElement('textarea');
    ta.value = t;
    Object.assign(ta.style, { position: 'fixed', opacity: '0', left: '-9999px' });
    document.body.append(ta);
    ta.select();
    try { document.execCommand('copy'); } catch (e) {}
    ta.remove();
  };
  document.addEventListener('contextmenu', (ev) => {
    ev.preventDefault();
    close();
    prevFocus = document.activeElement;
    const dark = !matchMedia('(prefers-color-scheme: light)').matches;
    const box = document.createElement('div');
    box.setAttribute('role', 'menu');
    Object.assign(box.style, { position: 'fixed', zIndex: '2147483647', minWidth: '260px',
      maxHeight: (innerHeight - 16) + 'px', overflowY: 'auto',
      padding: '8px', borderRadius: '10px',
      background: dark ? 'rgba(30,30,32,.97)' : 'rgba(250,250,250,.98)',
      color: dark ? '#fff' : 'rgba(0,0,0,.9)',
      border: '1px solid ' + (dark ? 'rgba(255,255,255,.1)' : 'rgba(0,0,0,.08)'),
      boxShadow: '0 12px 32px rgba(0,0,0,.45)',
      font: '14px "Montserrat","Segoe UI",system-ui,sans-serif' });
    // Icon + Farbcode pro Eintrag (Lucide-Pfade, gleiche Optik wie die Leiste).
    const ICO = {
      external: '<path d="M15 3h6v6"/><path d="M10 14 21 3"/><path d="M18 13v6a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2V8a2 2 0 0 1 2-2h6"/>',
      link: '<path d="M10 13a5 5 0 0 0 7.54.54l3-3a5 5 0 0 0-7.07-7.07l-1.72 1.71"/><path d="M14 11a5 5 0 0 0-7.54-.54l-3 3a5 5 0 0 0 7.07 7.07l1.71-1.71"/>',
      copy: '<rect width="14" height="14" x="8" y="8" rx="2" ry="2"/><path d="M4 16c-1.1 0-2-.9-2-2V4c0-1.1.9-2 2-2h10c1.1 0 2 .9 2 2"/>',
      cut: '<circle cx="6" cy="6" r="3"/><path d="M8.12 8.12 12 12"/><path d="M20 4 8.12 15.88"/><circle cx="6" cy="18" r="3"/><path d="M14.8 14.8 20 20"/>',
      paste: '<rect width="8" height="4" x="8" y="2" rx="1" ry="1"/><path d="M16 4h2a2 2 0 0 1 2 2v14a2 2 0 0 1-2 2H6a2 2 0 0 1-2-2V6a2 2 0 0 1 2-2h2"/>',
      select: '<polyline points="4 7 4 4 20 4 20 7"/><line x1="9" x2="15" y1="20" y2="20"/><line x1="12" x2="12" y1="4" y2="20"/>',
      left: '<path d="m12 19-7-7 7-7"/><path d="M19 12H5"/>',
      right: '<path d="M5 12h14"/><path d="m12 5 7 7-7 7"/>',
      reload: '<path d="M21 12a9 9 0 1 1-9-9c2.52 0 4.93 1 6.74 2.74L21 8"/><path d="M21 3v5h-5"/>',
      bookmark: '<path d="M19 21l-7-4-7 4V5a2 2 0 0 1 2-2h10a2 2 0 0 1 2 2v16z"/>',
      command: '<path d="M15 6v12a3 3 0 1 0 3-3H6a3 3 0 1 0 3 3V6a3 3 0 1 0-3 3h12a3 3 0 1 0-3-3"/>',
    };
    const NAV = '#6cc4ff', EDIT = '#b197fc', COPY = 'rgba(160,160,160,.95)', MARK = '#ffd43b', CMD = '#69db7c';
    const META = {
      'Link im neuen Tab öffnen': ['external', NAV],
      'Link öffnen': ['link', NAV],
      'Link-Adresse kopieren': ['copy', COPY],
      'Bild im neuen Tab öffnen': ['external', NAV],
      'Bild-Adresse kopieren': ['copy', COPY],
      'Kopieren': ['copy', COPY],
      'Ausschneiden': ['cut', EDIT],
      'Einfügen': ['paste', EDIT],
      'Alles auswählen': ['select', EDIT],
      'Zurück': ['left', NAV],
      'Vorwärts': ['right', NAV],
      'Neu laden': ['reload', NAV],
      'Seite als Lesezeichen': ['bookmark', MARK],
      'User Space': ['command', CMD],
    };
    const item = (label, fn) => {
      const meta = META[label] || ['copy', COPY];
      const b = document.createElement('button');
      b.setAttribute('role', 'menuitem');
      Object.assign(b.style, { display: 'flex', alignItems: 'center', gap: '12px', width: '100%',
        textAlign: 'left', border: '0', background: 'none', color: 'inherit', padding: '10px 14px',
        borderRadius: '8px', font: 'inherit', cursor: 'pointer' });
      const ic = document.createElement('span');
      ic.style.cssText = 'display:inline-flex;flex:none;color:' + meta[1];
      ic.innerHTML = '<svg style="width:17px;height:17px;stroke:currentColor;fill:none;stroke-width:2;stroke-linecap:round;stroke-linejoin:round" viewBox="0 0 24 24">' + (ICO[meta[0]] || '') + '</svg>';
      const tx = document.createElement('span');
      tx.textContent = label;
      b.append(ic, tx);
      b.onmouseenter = () => b.style.background = 'rgba(127,127,127,.18)';
      b.onmouseleave = () => b.style.background = 'none';
      b.onclick = () => { close(); fn(); };
      box.append(b);
    };
    const sep = () => box.append(Object.assign(document.createElement('div'),
      { style: 'height:1px;margin:4px 8px;background:rgba(127,127,127,.25)' }));
    const a = ev.target.closest('a[href]');
    const img = ev.target.closest('img');
    const ed = ev.target.closest('input, textarea, [contenteditable]');
    const sel = String(window.getSelection());
    if (a && a.href) {
      item('Link im neuen Tab öffnen', () => window.ipc && window.ipc.postMessage('opennewtab ' + a.href));
      item('Link öffnen', () => { location.href = a.href; });
      item('Link-Adresse kopieren', () => copyText(a.href));
      sep();
    }
    if (img && img.src) {
      item('Bild im neuen Tab öffnen', () => window.ipc && window.ipc.postMessage('opennewtab ' + img.src));
      item('Bild-Adresse kopieren', () => copyText(img.src));
      sep();
    }
    if (sel) { item('Kopieren', () => copyText(sel)); sep(); }
    if (ed) {
      item('Ausschneiden', () => document.execCommand('cut'));
      item('Kopieren', () => document.execCommand('copy'));
      item('Einfügen', () => {
        ed.focus();
        // Clipboard-API verweigert oft -> execCommand('paste') als Fallback.
        const fallback = () => { try { document.execCommand('paste'); } catch (e) {} };
        if (navigator.clipboard && navigator.clipboard.readText) {
          navigator.clipboard.readText()
            .then((t) => document.execCommand('insertText', false, t))
            .catch(fallback);
        } else {
          fallback();
        }
      });
      item('Alles auswählen', () => { ed.focus(); if (ed.select) ed.select(); });
      sep();
    }
    item('Zurück', () => history.back());
    item('Vorwärts', () => history.forward());
    item('Neu laden', () => window.ipc && window.ipc.postMessage('reload'));
    sep();
    item('Seite als Lesezeichen', () => window.ipc && window.ipc.postMessage('bookmarktoggle'));
    // Jede http(s)-Seite ist installierbar – mit Manifest oder als Ersatz-App.
    if (location.protocol === 'http:' || location.protocol === 'https:') {
      item('Als App installieren', () => window.ipc && window.ipc.postMessage('installpwa'));
    }
    item('User Space', () => window.ipc && window.ipc.postMessage('commandcenter'));
    document.documentElement.append(box);
    const r = box.getBoundingClientRect();
    box.style.left = Math.max(4, Math.min(ev.clientX, innerWidth - r.width - 8)) + 'px';
    box.style.top = Math.max(4, Math.min(ev.clientY, innerHeight - r.height - 8)) + 'px';
    menu = box;
    const first = box.querySelector('button');
    if (first) first.focus();
  }, true);
  document.addEventListener('mousedown', (e) => { if (menu && !menu.contains(e.target)) close(); }, true);
  document.addEventListener('keydown', (e) => {
    if (!menu) return;
    if (e.key === 'Escape') { e.preventDefault(); close(); return; }
    if (e.key !== 'ArrowDown' && e.key !== 'ArrowUp' && e.key !== 'Home' && e.key !== 'End') return;
    const bs = [...menu.querySelectorAll('button')];
    if (!bs.length) return;
    e.preventDefault();
    const i = bs.indexOf(document.activeElement);
    const next = e.key === 'Home' ? 0
      : e.key === 'End' ? bs.length - 1
      : e.key === 'ArrowDown' ? (i + 1) % bs.length
      : i <= 0 ? bs.length - 1 : i - 1;
    bs[next].focus();
  }, true);
})();

// Alt halten = User Space "peek" (loslassen schließt wieder).
let altTimer = null, altPeeked = false;
window.addEventListener('keydown', (e) => {
  if (!window.ipc) return;
  if (e.key === 'Alt' && !e.repeat) {
    altTimer = setTimeout(() => { altTimer = null; altPeeked = true; window.ipc.postMessage('uspacepeek'); }, 250);
  } else if (altTimer) {
    clearTimeout(altTimer); altTimer = null;
  }
}, true);
window.addEventListener('keyup', (e) => {
  if (e.key !== 'Alt' || !window.ipc) return;
  if (altTimer) { clearTimeout(altTimer); altTimer = null; }
  else if (altPeeked) { altPeeked = false; window.ipc.postMessage('uspacepeekend'); }
}, true);
"#;

const EXT_README: &str = r#"Chrome-/Edge-Extensions laden
================================
1. Extension als .crx herunterladen und hierher legen - wird beim Start
   automatisch entpackt. Oder direkt einen unpacked Ordner (mit manifest.json)
   als Unterordner ablegen: profox-data\extensions\<name>\manifest.json
2. Glassea neu starten.

Firefox-Extensions (.xpi):
- Werden ebenfalls automatisch entpackt (Gecko-Manifest-Keys entfernt), aber
  Firefox-Add-ons nutzen browser.*-APIs und oft Manifest V2. In der
  Chromium-Engine laufen sie nur, wenn sie kompatibel sind - sonst ignoriert.

Hinweise:
- Nur Chromium-kompatible Extensions (Chrome/Edge). Firefox-Add-ons (.xpi) gehen NICHT.
- Nötig: WebView2 Runtime 120+ (mit aktuellem Edge vorhanden).
"#;

enum UserEvent {
    Chrome(String),
    /// IPC der Chrome-Leiste eines Nebenfensters: (Fenster-ID, Nachricht).
    ChromeAt(u64, String),
    Content(u64, String),
    Title(u64, String),
    Favicon(u64, String),
    Loaded(u64, String),
    NavigateNewTab(String),
    FirefoxImport(Option<firefox::FirefoxData>, Vec<credentials::Login>, String, Option<bookmarks::Store>),
    WebSuggest(u64, String, Vec<String>),
    Downloads,
    /// Fertiger/fehlgeschlagener Download: (ID, Name, "done" | "failed").
    DownloadDone(u32, String, &'static str),
    CredBreach(usize, u32),
    /// Update-Prüfung: Ok((version, notes)) = heruntergeladen, Err("") = aktuell, Err(text) = Fehler.
    Update(Result<(String, String), String>),
    /// PIN-Prüfung/-Einrichtung im Thread: Ok(true) = entsperrt, Ok(false) = falsche PIN, Err = Meldung.
    Pin(Result<bool, String>),
    /// Chromium-/CSV-Import im Thread (Datei-I/O, DPAPI, AES).
    CredImport(Result<Vec<credentials::Login>, String>),
    /// Sofort-Update im Thread: true = neue exe läuft, alte Instanz kann beenden.
    UpdateInstalled(bool),
    /// Tab-Drop außerhalb: wird nach dem IPC-Callback im Event-Loop verarbeitet (Reentrancy).
    TabDrop(u64, i32, i32),
    /// Chrome-Web-Store-Installation im Thread: Ok(Meldung) oder Err(Fehler).
    ExtDone(Result<String, String>),
    /// Seite hat Fullscreen angefordert/verlassen (Video-Fullscreen).
    PageFullscreen(u64, bool),
}

/// Passwort-Aktion, die erst nach der PIN-Eingabe laufen darf.
#[derive(Clone)]
enum CredAction {
    Panel,
    OpenView,
    Page,
    Fill(usize),
    Reveal(usize),
    Copy(usize),
    Import(PathBuf),
    Csv(String),
}

struct TabGroup {
    id: u64,
    name: String,
    color: String,
    collapsed: bool,
}

/// Art einer internen Seite: das HTML wird beim Reload neu gebaut statt pro Tab kopiert zu halten.
#[derive(Clone, Copy, PartialEq)]
enum Internal {
    Creds,
}

struct Tab {
    id: u64,
    webview: WebView,
    url: String,
    title: String,
    favicon: String, // echtes Seiten-Icon von WebView2 (leer = keins gemeldet)
    is_start: bool,
    internal: Option<Internal>, // interne Seite (Passwort-Panel) – Reload baut sie neu
    light: bool,             // Seitenhintergrund hell? -> Leistentexte auf dunkel schalten
    bg: String,              // oberste Seitenfarbe, wird als Leisten-Hintergrund fortgesetzt
    group: Option<u64>,      // Tab-Gruppe (Anzeige in der Tab-Leiste)
    manifest: Option<pwa::Manifest>, // zuletzt von der Seite gemeldetes Manifest
    app: Option<pwa::App>,  // läuft als installierte Web-App (App-Modus)
    tb: pwa::Titlebar,      // von der App gesetzte Titelleisten-Optionen
}

/// Ein Nebenfenster (Tab-Tear-off): eigene Chrome-Leiste und Tab-Leiste, aber
/// derselbe WebContext – ein WebView2-Environment für den ganzen Prozess.
/// Feldreihenfolge = Drop-Reihenfolge: Webviews müssen vor dem Window-HWND sterben.
struct SubWindow {
    id: u64, // stabile Fenster-ID für tabmerge
    chrome: WebView,
    tabs: Vec<Tab>,
    active: u64,
    tabs_dirty: bool,
    uspace: bool, // Chrome deckt das ganze Fenster (Kontextmenü der Leiste braucht Platz)
    bar_menu: bool,
    last_layout: (u32, u32, f64),
    window: Window,
}

impl SubWindow {
    fn size(&self) -> (u32, u32, f64) {
        let s = self.window.inner_size();
        (s.width, s.height, self.window.scale_factor())
    }

    /// Gleiche Geometrie wie Browser::layout – ohne App-Modus/User-Space-Daten des Hauptfensters.
    fn layout(&self) {
        let (w, h, scale) = self.size();
        let bar = (CHROME_H * scale) as u32;
        let fullscreen = self.window.fullscreen().is_some();
        let ch = if self.uspace || self.bar_menu { h } else { bar + (SHADOW_PAD * scale) as u32 };
        let _ = self.chrome.set_bounds(Rect {
            position: Position::Physical(PhysicalPosition::new(0, 0)),
            size: Size::Physical(PhysicalSize::new(w, ch)),
        });
        let _ = self.chrome.set_visible(true);
        // Fullscreen: Seite full-bleed, Leiste liegt darüber.
        let top = if fullscreen { 0 } else { bar };
        let content_h = h.saturating_sub(top);
        for t in &self.tabs {
            if t.id == self.active {
                let _ = t.webview.set_bounds(Rect {
                    position: Position::Physical(PhysicalPosition::new(0, top as i32)),
                    size: Size::Physical(PhysicalSize::new(w, content_h)),
                });
            }
            let _ = t.webview.set_visible(t.id == self.active);
        }
        self.raise_chrome();
    }

    fn raise_chrome(&self) {
        raise_chrome_webview(&self.chrome);
    }

    fn push_tabs(&mut self) {
        self.tabs_dirty = true;
    }

    fn flush_tabs(&mut self, groups: &str) {
        if !self.tabs_dirty {
            return;
        }
        self.tabs_dirty = false;
        let list = self.tabs.iter().map(|t| tab_json(t, "")).collect::<Vec<_>>().join(",");
        let _ = self.chrome.evaluate_script(&format!(
            "window.profox && profox.setTabs([{list}], {}, {}, [{groups}]);",
            self.active, CHROME_H
        ));
    }
}

/// Tab als JSON für die Tab-Leiste (chrome.html: setTabs).
fn tab_json(t: &Tab, split: &str) -> String {
    format!(
        "{{\"id\":{},\"title\":{},\"url\":{},\"icon\":{},\"light\":{},\"bg\":{},\"gid\":{},\"split\":{}}}",
        t.id,
        js_str(&t.title),
        js_str(&t.url),
        js_str(&t.favicon),
        t.light,
        js_str(&t.bg),
        t.group.map(|g| g.to_string()).unwrap_or_else(|| "null".into()),
        js_str(split)
    )
}

/// Chrome-Leiste über die Seiten-Webviews legen (Content-Webviews entstehen später im Z-Order).
fn raise_chrome_webview(chrome: &WebView) {
    #[cfg(windows)]
    {
        use wry::WebViewExtWindows;
        let controller = chrome.controller();
        let mut hwnd = Default::default();
        if unsafe { controller.ParentWindow(&mut hwnd) }.is_ok() {
            win_raise(hwnd.0 as isize);
        }
    }
    #[cfg(not(windows))]
    let _ = chrome;
}

/// Mausposition in physischen Bildschirm-Pixeln (Basis für WindowFromPoint).
#[cfg(windows)]
fn cursor_pos() -> Option<(i32, i32)> {
    #[repr(C)]
    struct Point {
        x: i32,
        y: i32,
    }
    #[link(name = "user32")]
    unsafe extern "system" {
        fn GetCursorPos(p: *mut Point) -> i32;
    }
    let mut p = Point { x: 0, y: 0 };
    (unsafe { GetCursorPos(&mut p) } != 0).then_some((p.x, p.y))
}
#[cfg(not(windows))]
fn cursor_pos() -> Option<(i32, i32)> {
    None
}

/// Split-Verhältnis aus dem Profil (Zahl oder String, 15–85 %).
fn split_pos_from(profile: &serde_json::Value) -> f64 {
    let v = profile.get("settings").and_then(|s| s.get("splitpos"));
    let n = v
        .and_then(|v| v.as_f64().or_else(|| v.as_str().and_then(|s| s.parse::<f64>().ok())))
        .unwrap_or(0.5);
    n.clamp(0.15, 0.85)
}

/// Split-Seite aus der Cursorposition im Fenster (fensterlokal, physische Pixel):
/// nur innerhalb einer 20%-Zone am Rand, sonst None. Oben zählt erst unter der Leiste.
fn snap_side_at(lx: i32, ly: i32, w: i32, h: i32, bar: i32) -> Option<&'static str> {
    if w <= 0 || h <= bar || lx < 0 || ly < bar || lx >= w || ly >= h {
        return None;
    }
    let zone = 0.2;
    let cands = [
        ("left", lx as f64 / w as f64),
        ("right", (w - lx) as f64 / w as f64),
        ("top", (ly - bar) as f64 / (h - bar) as f64),
        ("bottom", (h - ly) as f64 / (h - bar) as f64),
    ];
    cands
        .into_iter()
        .filter(|(_, dist)| *dist < zone)
        .min_by(|a, b| a.1.partial_cmp(&b.1).unwrap())
        .map(|(side, _)| side)
}

/// Top-Level-HWND unter einem Bildschirmpunkt: Webview-Kinder bis zum Wurzelfenster hochlaufen.
#[cfg(windows)]
fn root_window_at(x: i32, y: i32) -> Option<isize> {
    #[repr(C)]
    struct Point {
        x: i32,
        y: i32,
    }
    #[link(name = "user32")]
    unsafe extern "system" {
        fn WindowFromPoint(p: Point) -> isize;
        fn GetAncestor(hwnd: isize, flags: u32) -> isize;
    }
    const GA_ROOT: u32 = 2;
    let hwnd = unsafe { WindowFromPoint(Point { x, y }) };
    if hwnd == 0 {
        return None;
    }
    let root = unsafe { GetAncestor(hwnd, GA_ROOT) };
    Some(if root == 0 { hwnd } else { root })
}
#[cfg(not(windows))]
fn root_window_at(_x: i32, _y: i32) -> Option<isize> {
    None
}

struct Browser {
    window: Window,
    chrome: WebView,
    ctx: WebContext,
    proxy: EventLoopProxy<UserEvent>,
    tabs: Vec<Tab>,
    /// Zusätzliche Fenster (Tab-Tear-off). Das Hauptfenster bleibt oben; jedes
    /// Nebenfenster hat eigene Chrome-Leiste + Tabs, aber dieselbe WebContext.
    windows: Vec<SubWindow>,
    next_window: u64,
    groups: Vec<TabGroup>,
    next_group: u64,
    active: u64,
    next_id: u64,
    start_html: String,
    start_cfg: serde_json::Value, // Einstellungen der Startseite (profox-data/start.json)
    profile: serde_json::Value,   // Shell-Profil: Name + Avatar (profox-data/profile.json)
    update: updater::State,      // Hintergrund-Update: gefundene Version, Fehler
    update_manual: bool,         // letzte Prüfung kam vom „Jetzt prüfen“-Button
    pending_notes: Option<String>, // Changelog nach einem Update, einmal als Toast
    ff: Option<firefox::FirefoxData>, // zuletzt importierte Firefox-Daten (Verlauf/beliebt)
    ff_note: String,             // Hinweis des letzten Imports (Startseite zeigt ihn)
    downloads: Arc<Mutex<downloads::Downloads>>,
    torrents: torrents::Torrents,
    last_dl_push: Option<Instant>,
    creds: Vec<credentials::Login>,
    cred_path: PathBuf,
    bm: bookmarks::Store,
    bm_path: PathBuf,
    pwa: pwa::Store,         // installierte Web-Apps (profox-data/pwa.json)
    bm_undo: Option<Vec<bookmarks::Entry>>,
    history: Vec<(String, String)>, // eigener Verlauf + Firefox-Import, neueste zuerst
    history_path: PathBuf,
    extensions: Vec<serde_json::Value>, // einmal beim Start gelesen (Änderungen brauchen Neustart)
    import_browsers: Vec<(&'static str, PathBuf)>, // chromium_roots() einmal gecacht
    pin_busy: bool,              // PIN-Prüfung läuft gerade im Thread
    accent: String,
    peek: bool,
    /// Splitscreen im Hauptfenster: (zweiter Tab, Seite: left|right|top|bottom).
    split: Option<(u64, String)>,
    split_pos: f64,      // Trennlinie 0..1 (von links/oben)
    split_drag: bool,    // Trennlinie wird gerade gezogen
    split_hover: bool,   // Cursor auf der Trennlinie (Akzent-Griff sichtbar)
    split_cursor: (f64, f64), // letzte Cursorposition (Physisch, Fenster-lokal)
    chrome_shown: bool,
    uspace: bool,            // User-Space-Panel offen -> Chrome-Webview deckt das ganze Fenster
    bar_menu: bool,          // Kontextmenü der Lesezeichenleiste offen -> Leiste expandiert
    uspace_view: Option<String>, // Sub-View, die nach dem Re-Render wieder geöffnet wird
    cred_unlock: Option<Instant>, // letzte PIN-Bestätigung (gilt 5 Minuten)
    cred_pending: Option<CredAction>, // Aktion, die auf die Entsperrung wartet
    suggest_sel: i32,
    suggest_geom: (f64, f64), // (left, width) der Adressleiste in CSS-px
    suggest_query: String,
    web_sugg_gen: u64,
    sugg: Vec<(String, String, &'static str)>, // (Titel, URL, Art)
    tabs_dirty: bool, // Tab-Leiste neu schieben – gesammelt, einmal pro Event-Loop-Runde
    star_cache: Option<(String, bool)>, // Stern-Zustand je aktiver URL statt Baum-Walk je Titel-Event
    last_layout: (u32, u32, f64), // zuletzt gelayoutete Größe + Skalierung (Resize-Events kommen im Rudel)
    last_maximized: bool, // Maximiert-Zustand – Caption-Stile nur bei Wechsel neu setzen
}

/// Hintergrund einer Seiten-Webview (RGBA für WebView2 + CSS-Farbe fürs Ausblenden).
fn page_bg() -> ((u8, u8, u8, u8), &'static str) {
    if dark_mode() { ((32, 32, 32, 255), "#202020") } else { ((243, 243, 243, 255), "#f3f3f3") }
}

/// Liest einen Registry-Wert (REG_DWORD als Hex-String) über `reg query`.
fn reg_value(key: &str, name: &str) -> Option<String> {
    let out = crate::hidden(std::process::Command::new("reg")).args(["query", key, "/v", name]).output().ok()?;
    let text = String::from_utf8_lossy(&out.stdout);
    text.lines()
        .find(|l| l.contains(name))
        .and_then(|l| l.split_whitespace().last().map(|s| s.to_string()))
}

fn dark_mode() -> bool {
    // reg query spawnt reg.exe (~20-50 ms) und wird pro Navigation abgefragt - einmal cachen.
    static DARK: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *DARK.get_or_init(|| {
        reg_value(
            r"HKCU\Software\Microsoft\Windows\CurrentVersion\Themes\Personalize",
            "AppsUseLightTheme",
        )
        .map(|v| v != "0x1")
        .unwrap_or(true)
    })
}

/// Windows-Akzentfarbe: Explorer-Accent (ABGR) bevorzugt, sonst DWM-Tint (ARGB).
fn accent_color() -> Option<String> {
    if let Some(v) = reg_value(
        r"HKCU\Software\Microsoft\Windows\CurrentVersion\Explorer\Accent",
        "AccentColorMenu",
    ) {
        if let Ok(n) = u32::from_str_radix(v.trim_start_matches("0x"), 16) {
            // 0xAABBGGRR
            return Some(format!("#{:02x}{:02x}{:02x}", n & 0xff, (n >> 8) & 0xff, (n >> 16) & 0xff));
        }
    }
    let v = reg_value(r"HKCU\Software\Microsoft\Windows\DWM", "ColorizationColor")?;
    let n = u32::from_str_radix(v.trim_start_matches("0x"), 16).ok()?;
    Some(format!("#{:02x}{:02x}{:02x}", (n >> 16) & 0xff, (n >> 8) & 0xff, n & 0xff))
}


/// Maus-Capture für das Ziehen der Split-Trennlinie (hält Events beim Hauptfenster).
#[cfg(windows)]
fn mouse_capture(window: &Window, on: bool) {
    use tao::platform::windows::WindowExtWindows;
    #[link(name = "user32")]
    unsafe extern "system" {
        fn SetCapture(hwnd: isize) -> isize;
        fn ReleaseCapture() -> i32;
    }
    let hwnd = window.hwnd();
    unsafe {
        if on {
            SetCapture(hwnd);
        } else {
            ReleaseCapture();
        }
    }
}
#[cfg(not(windows))]
fn mouse_capture(_window: &Window, _on: bool) {}

/// Setzt ein DWM-Window-Attribut (u32-Wert) über dwmapi.
#[cfg(windows)]
fn dwm_set(hwnd: isize, attr: u32, value: u32) -> i32 {
    #[link(name = "dwmapi")]
    unsafe extern "system" {
        fn DwmSetWindowAttribute(hwnd: isize, attr: u32, value: *const core::ffi::c_void, size: u32) -> i32;
    }
    unsafe { DwmSetWindowAttribute(hwnd, attr, &value as *const u32 as _, 4) }
}

/// Entfernt Caption-Stile, damit DWM keine eigenen Fenster-Buttons über unsere Chrome-Leiste malt.
/// Startet Glassea neu (z. B. damit eine installierte Extension aktiv wird).
fn restart_app() {
    let Ok(exe) = std::env::current_exe() else { return };
    // Kurz verzögert, damit das alte Fenster (WebView2-Profil) zuerst freigibt.
    let cmd = format!("timeout /t 2 /nobreak >nul & start \"\" \"{}\"", exe.display());
    let _ = crate::hidden(std::process::Command::new("cmd")).args(["/C", &cmd]).spawn();
}
/// Startet den nativen Fenster-Move direkt im Maus-Event (zuverlässiger als der IPC-Umweg).
#[cfg(windows)]
fn start_window_drag(window: &Window) {
    use tao::platform::windows::WindowExtWindows;
    #[link(name = "user32")]
    unsafe extern "system" {
        fn ReleaseCapture() -> i32;
        fn SendMessageW(hwnd: isize, msg: u32, wparam: usize, lparam: isize) -> isize;
    }
    const WM_NCLBUTTONDOWN: u32 = 0xA1;
    const HTCAPTION: usize = 2;
    unsafe {
        ReleaseCapture();
        SendMessageW(window.hwnd() as isize, WM_NCLBUTTONDOWN, HTCAPTION, 0);
    }
}
#[cfg(not(windows))]
fn start_window_drag(window: &Window) {
    let _ = window.drag_window();
}

#[cfg(windows)]
fn strip_caption_styles(window: &Window) {
    use tao::platform::windows::WindowExtWindows;
    #[link(name = "user32")]
    unsafe extern "system" {
        fn GetWindowLongPtrW(hwnd: isize, index: i32) -> isize;
        fn SetWindowLongPtrW(hwnd: isize, index: i32, value: isize) -> isize;
        fn SetWindowPos(hwnd: isize, after: isize, x: i32, y: i32, cx: i32, cy: i32, flags: u32) -> i32;
    }
    const GWL_STYLE: i32 = -16;
    const WS_SYSMENU: isize = 0x0008_0000;
    const WS_MINIMIZEBOX: isize = 0x0002_0000;
    const WS_MAXIMIZEBOX: isize = 0x0001_0000;
    // SWP_NOSIZE | SWP_NOMOVE | SWP_NOZORDER | SWP_NOACTIVATE | SWP_FRAMECHANGED
    const FLAGS: u32 = 0x1 | 0x2 | 0x4 | 0x10 | 0x20;
    let hwnd = window.hwnd();
    unsafe {
        let style = GetWindowLongPtrW(hwnd, GWL_STYLE);
        SetWindowLongPtrW(
            hwnd,
            GWL_STYLE,
            style & !(WS_SYSMENU | WS_MINIMIZEBOX | WS_MAXIMIZEBOX),
        );
        SetWindowPos(hwnd, 0, 0, 0, 0, 0, FLAGS);
    }
}

/// "#rrggbb" -> Win32-COLORREF (0x00BBGGRR).
fn colorref(hex: &str) -> u32 {
    let n = u32::from_str_radix(hex.trim_start_matches('#'), 16).unwrap_or(0);
    let (r, g, b) = ((n >> 16) & 0xff, (n >> 8) & 0xff, n & 0xff);
    (b << 16) | (g << 8) | r
}

/// Windows-11-Mica hinter dem Fenster; sichtbar durch die transparente Chrome-Webview.
fn apply_backdrop(window: &Window, accent: &str) {
    #[cfg(windows)]
    {
        use tao::platform::windows::WindowExtWindows;
        let hwnd = window.hwnd();
        let dark: u32 = if dark_mode() { 1 } else { 0 };
        dwm_set(hwnd, 20, dark); // DWMWA_USE_IMMERSIVE_DARK_MODE
        dwm_set(hwnd, 38, 2); // DWMWA_SYSTEMBACKDROP_TYPE = DWMSBT_MAINWINDOW (Mica)
        dwm_set(hwnd, 33, 2); // DWMWA_WINDOW_CORNER_PREFERENCE = DWMWCP_ROUND
        dwm_set(hwnd, 34, colorref(accent)); // DWMWA_BORDER_COLOR: Fenster-Taint in Akzentfarbe
    }
    #[cfg(not(windows))]
    let _ = (window, accent);
}

/// Färbt die Welle des Logos in der Akzentfarbe um – Hintergrund und Glas bleiben.
fn tint_icon(rgba: &[u8], accent: &str) -> Vec<u8> {
    let hex = accent.trim_start_matches('#');
    let (ar, ag, ab) = if hex.len() >= 6 {
        (
            u8::from_str_radix(&hex[0..2], 16).unwrap_or(0x60),
            u8::from_str_radix(&hex[2..4], 16).unwrap_or(0xcd),
            u8::from_str_radix(&hex[4..6], 16).unwrap_or(0xff),
        )
    } else {
        (0x60, 0xcd, 0xff)
    };
    let a_lum = (0.2126 * ar as f32 + 0.7152 * ag as f32 + 0.0722 * ab as f32).max(1.0);
    let mut out = rgba.to_vec();
    for p in out.chunks_exact_mut(4) {
        if p[3] == 0 {
            continue;
        }
        let (r, g, b) = (p[0] as f32, p[1] as f32, p[2] as f32);
        let mx = r.max(g).max(b);
        let mn = r.min(g).min(b);
        // Nur gesättigte, helle Wellen-Pixel; dunkler Hintergrund und Glas-Highlight bleiben.
        if mx - mn > 50.0 && mx > 80.0 {
            let lum = 0.2126 * r + 0.7152 * g + 0.0722 * b;
            let k = (lum / a_lum).clamp(0.35, 1.35);
            p[0] = (ar as f32 * k).min(255.0) as u8;
            p[1] = (ag as f32 * k).min(255.0) as u8;
            p[2] = (ab as f32 * k).min(255.0) as u8;
        }
    }
    out
}

/// HIBP k-Anonymity: nur die ersten 5 SHA-1-Zeichen gehen raus, der Abgleich ist lokal.
fn breach_count(pass: &str) -> Option<u32> {
    use sha1::{Digest, Sha1};
    let digest = Sha1::digest(pass.as_bytes());
    let hash: String = digest.iter().map(|b| format!("{b:02X}")).collect();
    let (prefix, suffix) = hash.split_at(5);
    let body = ureq::get(&format!("https://api.pwnedpasswords.com/range/{prefix}"))
        .call()
        .ok()?
        .into_string()
        .ok()?;
    breach_hits(&body, suffix)
}

/// Antwortzeilen "SUFFIX:COUNT" durchsuchen (separat testbar).
fn breach_hits(body: &str, suffix: &str) -> Option<u32> {
    body.lines().find_map(|l| {
        let (s, n) = l.split_once(':')?;
        if s.trim() == suffix { n.trim().parse().ok() } else { None }
    })
}

/// Startet einen Kindprozess ohne aufblitzendes Konsolenfenster.
pub(crate) fn hidden(mut cmd: std::process::Command) -> std::process::Command {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    cmd
}

fn data_dir() -> PathBuf {
    // Ordnername bewusst "profox-data": bestehende Profile (Lesezeichen, Passwörter,
    // Cookies) bleiben beim Umbenennen des Produkts erhalten.
    std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(|d| d.join("profox-data")))
        .unwrap_or_else(|| PathBuf::from("profox-data"))
}

/// Installierte Extensions (Unterordner von profox-data\extensions) mit Manifest-Daten.
fn extensions_list() -> Vec<serde_json::Value> {
    let mut out: Vec<serde_json::Value> = std::fs::read_dir(data_dir().join("extensions"))
        .into_iter()
        .flatten()
        .flatten()
        .filter(|e| e.path().is_dir())
        .map(|e| {
            let folder = e.file_name().to_string_lossy().into_owned();
            let (name, description, version, mv) = extensions::describe(&e.path())
                .unwrap_or_else(|| (folder.clone(), String::new(), "?".into(), 0));
            serde_json::json!({ "name": name, "description": description, "version": version,
                "mv": mv, "folder": folder, "icon": extensions::icon_data_url(&e.path()).unwrap_or_default() })
        })
        .collect();
    out.sort_by_key(|v| v["name"].as_str().unwrap_or("").to_lowercase());
    out
}

/// Chrome-Web-Store-IDs: genau 32 Zeichen, nur a-p.
fn ext_id_ok(id: &str) -> bool {
    id.len() == 32 && id.bytes().all(|b| (b'a'..=b'p').contains(&b))
}

/// Lädt eine Extension aus dem Chrome Web Store als CRX und entpackt sie nach
/// profox-data\extensions\<name>. Ordner werden ersetzt (Update = Neuinstallation).
fn ext_install(id: &str) -> Result<String, String> {
    use std::io::Read;
    let url = format!(
        "https://clients2.google.com/service/update2/crx?response=redirect&prodversion=131.0&acceptformat=crx3&x=id%3D{id}%26uc"
    );
    let resp = ureq::get(&url)
        .set("User-Agent", "Glassea")
        .call()
        .map_err(|e| format!("Download fehlgeschlagen: {e}"))?;
    let mut bytes = Vec::new();
    resp.into_reader()
        .read_to_end(&mut bytes)
        .map_err(|e| format!("Download fehlgeschlagen: {e}"))?;
    let offset = crx_payload_offset(&bytes).ok_or("Kein gültiges CRX-Paket")?;
    let mut archive = zip::ZipArchive::new(std::io::Cursor::new(&bytes[offset..]))
        .map_err(|e| format!("ZIP-Fehler: {e}"))?;
    let manifest: serde_json::Value = {
        let mut f = archive.by_name("manifest.json").map_err(|_| "manifest.json fehlt")?;
        let mut raw = String::new();
        f.read_to_string(&mut raw).map_err(|e| format!("manifest.json: {e}"))?;
        serde_json::from_str(&raw).map_err(|e| format!("manifest.json: {e}"))?
    };
    let name = extensions::msg_name(
        manifest["name"].as_str().unwrap_or(id),
        manifest["default_locale"].as_str().unwrap_or("en"),
        |loc| {
            let mut f = archive.by_name(&format!("_locales/{loc}/messages.json")).ok()?;
            let mut s = String::new();
            std::io::Read::read_to_string(&mut f, &mut s).ok()?;
            Some(s)
        },
    );
    let version = manifest["version"].as_str().unwrap_or("?");
    let folder = extensions::folder_name(&name).unwrap_or_else(|| id.to_string());
    let target = data_dir().join("extensions").join(&folder);
    if target.exists() {
        std::fs::remove_dir_all(&target).map_err(|e| format!("Ordner ersetzen: {e}"))?;
    }
    if let Err(e) = archive.extract(&target) {
        // Kein halb entpackter Ordner zurücklassen: WebView2 verweigert das Laden dann komplett.
        let _ = std::fs::remove_dir_all(&target);
        return Err(format!("Entpacken: {e}"));
    }
    Ok(format!("{name} {version} installiert – Neustart aktiviert sie."))
}

/// Anfang des ZIP-Payloads im CRX-Container (Cr24, Version, Header-Länge).
fn crx_payload_offset(b: &[u8]) -> Option<usize> {
    if b.get(..4)? != b"Cr24" {
        return None;
    }
    let u32_at = |i: usize| -> Option<u32> { Some(u32::from_le_bytes(b.get(i..i + 4)?.try_into().ok()?)) };
    match u32_at(4)? {
        // CRX2: 16 Byte Basis + Public-Key + Signatur.
        2 => Some(16 + u32_at(8)? as usize + u32_at(12)? as usize),
        // CRX3: 12 Byte Basis + Protobuf-Header.
        3 => Some(12 + u32_at(8)? as usize),
        _ => None,
    }
}

fn js_str(s: &str) -> String {
    let mut out = String::from("\"");
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

/// Chrome-Leisten-HTML mit eingesetzten Assets (Theme, Toast, DnD, Widgets).
fn chrome_html() -> String {
    CHROME_HTML
        .replace("__THEME__", THEME_CSS)
        .replace("__TOAST_JS__", TOAST_JS)
        .replace("__DND__", DND_JS)
        .replace("__WIDGETS__", WIDGETS_JS)
}

/// Origin (Scheme + Host + Port) einer URL, kleingeschrieben und normalisiert.
/// Leer, wenn die URL keinen Origin hat (about:, data:, kaputt).
fn origin_of(url: &str) -> String {
    let Some((scheme, rest)) = url.trim().split_once("://") else { return String::new() };
    let scheme = scheme.to_ascii_lowercase();
    let auth = rest.split(['/', '?', '#']).next().unwrap_or("").rsplit('@').next().unwrap_or("");
    let auth = auth.to_ascii_lowercase();
    let (host, port) = match auth.strip_prefix('[') {
        Some(v6) => match v6.split_once(']') {
            Some((h, p)) => (format!("[{h}]"), p.trim_start_matches(':')),
            None => (auth.clone(), ""),
        },
        None => match auth.rsplit_once(':') {
            Some((h, p)) if !p.is_empty() && p.chars().all(|c| c.is_ascii_digit()) => {
                (h.to_string(), p)
            }
            _ => (auth.clone(), ""),
        },
    };
    let host = host.strip_prefix("www.").unwrap_or(&host).to_string();
    if host.is_empty() {
        return String::new();
    }
    let port = match (scheme.as_str(), port) { ("https", "443") | ("http", "80") => "", _ => port };
    if port.is_empty() { format!("{scheme}://{host}") } else { format!("{scheme}://{host}:{port}") }
}

fn url_encode(s: &str) -> String {
    let mut o = String::new();
    for b in s.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => o.push(b as char),
            _ => o.push_str(&format!("%{b:02X}")),
        }
    }
    o
}

/// Verlauf nur für echte Web-Seiten (keine Start-/Intern-Seiten mit about:blank).
fn history_url_ok(url: &str) -> bool {
    url.starts_with("http://") || url.starts_with("https://")
}

/// Eintrag vorn einfügen, je URL einmal, auf HISTORY_MAX gekappt. true = Liste geändert.
/// Ein Reload derselben Seite ändert nichts (kein Schreiben auf Platte).
fn history_insert(history: &mut Vec<(String, String)>, title: &str, url: &str) -> bool {
    if !history_url_ok(url) {
        return false;
    }
    let title = if title.is_empty() { url } else { title };
    if history.first().map(|(t, u)| t == title && u == url).unwrap_or(false) {
        return false;
    }
    history.retain(|(_, u)| u != url);
    history.insert(0, (title.to_string(), url.to_string()));
    history.truncate(HISTORY_MAX);
    true
}

fn flatten_bm(items: &[bookmarks::Entry], out: &mut Vec<(String, String, &'static str)>) {
    for e in items {
        match e {
            bookmarks::Entry::Bookmark { title, url, .. } => {
                out.push((title.clone(), url.clone(), "bookmark"))
            }
            bookmarks::Entry::Folder { items, .. } => flatten_bm(items, out),
        }
    }
}

/// Wie flatten_bm, aber nur geliehen – für die Vorschlagsliste pro Tastendruck (keine Klone).
fn flatten_bm_ref<'a>(items: &'a [bookmarks::Entry], out: &mut Vec<(&'a str, &'a str, &'static str)>) {
    for e in items {
        match e {
            bookmarks::Entry::Bookmark { title, url, .. } => out.push((title, url, "bookmark")),
            bookmarks::Entry::Folder { items, .. } => flatten_bm_ref(items, out),
        }
    }
}

#[cfg(windows)]
fn win_raise(hwnd: isize) {
    #[link(name = "user32")]
    unsafe extern "system" {
        fn SetWindowPos(hwnd: isize, after: isize, x: i32, y: i32, cx: i32, cy: i32, flags: u32) -> i32;
    }
    // HWND_TOP, SWP_NOSIZE | SWP_NOMOVE | SWP_NOACTIVATE
    unsafe { SetWindowPos(hwnd, 0, 0, 0, 0, 0, 0x1 | 0x2 | 0x10) };
}

fn build_tab(
    window: &Window,
    ctx: &mut WebContext,
    id: u64,
    proxy: &EventLoopProxy<UserEvent>,
    downloads: &Arc<Mutex<downloads::Downloads>>,
    start_html: &str,
    boot_js: &str,
    extensions: bool,
) -> wry::Result<Tab> {
    let ipc_p = proxy.clone();
    let title_p = proxy.clone();
    let load_p = proxy.clone();
    let nav_p = proxy.clone();
    // Seitenfläche vor dem ersten Paint in Theme-Farbe statt WebView2-Weiß/Schwarz.
    let (bg_rgba, bg_css) = page_bg();
    let builder = WebViewBuilder::new_with_web_context(ctx)
        .with_background_color(bg_rgba)
        .with_default_context_menus(false)
        .with_initialization_script(format!(
            "{boot_js}\n{}",
            CONTENT_JS.replace("__BG__", bg_css).replace("__TOAST_JS__", TOAST_JS)
        ))
        .with_ipc_handler(move |req| {
            let _ = ipc_p.send_event(UserEvent::Content(id, req.body().clone()));
        })
        .with_document_title_changed_handler(move |t| {
            let _ = title_p.send_event(UserEvent::Title(id, t));
        })
        .with_on_page_load_handler(move |ev, url| {
            if matches!(ev, PageLoadEvent::Finished) {
                let _ = load_p.send_event(UserEvent::Loaded(id, url));
            }
        })
        .with_new_window_req_handler(move |url, _features| {
            // target=_blank / Mittelklick auf Link: öffnet im neuen Tab statt im aktuellen.
            let _ = nav_p.send_event(UserEvent::NavigateNewTab(url));
            NewWindowResponse::Deny
        });
    // Interne Seiten mit Passwörtern (Login-Manager) laufen ohne Extensions.
    // Der Extensions-Pfad muss auch hier gesetzt sein, sonst laufen Content-Scripts
    // (z. B. Adblocker) in normalen Tabs gar nicht.
    let builder = if extensions {
        builder
            .with_browser_extensions_enabled(true)
            .with_extensions_path(data_dir().join("extensions"))
    } else {
        builder
    };
    let webview = builder.with_html(start_html).build_as_child(window)?;
    downloads::attach(&webview, Arc::clone(downloads), proxy.clone());
    attach_favicon(&webview, id, proxy.clone());
    attach_fullscreen(&webview, id, proxy.clone());
    Ok(Tab { id, webview, url: String::new(), title: "Neuer Tab".into(), favicon: String::new(), is_start: false, internal: None, light: false, bg: String::new(), group: None, manifest: None, app: None, tb: pwa::Titlebar::default() })
}

/// Meldet das von WebView2 erkannte Seiten-Icon (auch `<link rel=icon>`, SVG, data:) an die Tab-Leiste.
fn attach_favicon(webview: &WebView, id: u64, proxy: EventLoopProxy<UserEvent>) {
    use webview2_com::Microsoft::Web::WebView2::Win32::ICoreWebView2_15;
    use webview2_com::{FaviconChangedEventHandler, take_pwstr};
    use windows_core::Interface;
    // Ältere WebView2-Runtimes (vor 1.0.1518) kennen die Schnittstelle nicht -> Leiste fällt auf /favicon.ico zurück.
    let Ok(core) = webview.webview().cast::<ICoreWebView2_15>() else { return };
    let handler = FaviconChangedEventHandler::create(Box::new(move |sender, _| {
        let mut pw = Default::default();
        if let Some(s) = sender.and_then(|s| s.cast::<ICoreWebView2_15>().ok()) {
            unsafe { s.FaviconUri(&mut pw)? };
        }
        let _ = proxy.send_event(UserEvent::Favicon(id, take_pwstr(pw)));
        Ok(())
    }));
    let mut token = Default::default();
    unsafe { core.add_FaviconChanged(&handler, &mut token) }.ok();
}

/// Meldet Seiten-Fullscreen (z. B. YouTube-Video) an die Shell, damit Leiste und Taskleiste weichen.
fn attach_fullscreen(webview: &WebView, id: u64, proxy: EventLoopProxy<UserEvent>) {
    use webview2_com::ContainsFullScreenElementChangedEventHandler;
    let core = webview.webview();
    let handler = ContainsFullScreenElementChangedEventHandler::create(Box::new(move |sender, _| {
        let mut fs = Default::default();
        let ok = sender.map(|s| unsafe { s.ContainsFullScreenElement(&mut fs).is_ok() }).unwrap_or(false);
        let _ = proxy.send_event(UserEvent::PageFullscreen(id, ok && fs.as_bool()));
        Ok(())
    }));
    let mut token = Default::default();
    unsafe { core.add_ContainsFullScreenElementChanged(&handler, &mut token) }.ok();
}

impl Browser {
    fn size(&self) -> (u32, u32, f64) {
        let size = self.window.inner_size();
        (size.width, size.height, self.window.scale_factor())
    }

    fn layout(&self) {
        let (w, h, scale) = self.size();
        let bar = (CHROME_H * scale) as u32;
        let fullscreen = self.window.fullscreen().is_some();
        // User Space/Kontextmenü offen: Chrome-Webview deckt das ganze Fenster, das Panel rendert darin.
        // Sonst: Leistenhöhe + transparente Schatten-Zone unten.
        let expanded = self.uspace || self.bar_menu;
        // App-Modus: aktiver Tab ist eine installierte Web-App -> Leiste wird zur Titelleiste.
        let app = self
            .tabs
            .iter()
            .find(|t| t.id == self.active)
            .and_then(|t| t.app.as_ref().map(|a| (a.clone(), t.tb.clone())));
        let overlay = app.as_ref().map(|(a, tb)| tb.overlay.unwrap_or(a.overlay())).unwrap_or(false);
        let tb_h = app.as_ref().map(|(_, tb)| tb.height).unwrap_or(32.0);
        let ch = if expanded {
            h
        } else if app.is_some() {
            (tb_h * scale) as u32
        } else {
            bar + (SHADOW_PAD * scale) as u32
        };
        let _ = self.chrome.set_bounds(Rect {
            position: Position::Physical(PhysicalPosition::new(0, 0)),
            size: Size::Physical(PhysicalSize::new(w, ch)),
        });
        let _ = self.chrome.set_visible(expanded || !fullscreen || self.chrome_shown || app.is_some());
        // Im Fenstermodus beginnt der Inhalt unter der Leiste, damit Seitenkopf klickbar
        // bleibt; nur im Fullscreen läuft die Seite full-bleed hinter der Peek-Leiste.
        // Im App-Modus mit eigenem Titlebar-Overlay ebenfalls ab y=0 (App zeichnet selbst).
        let top = if fullscreen || (app.is_some() && overlay) {
            0
        } else if app.is_some() {
            ch
        } else {
            bar
        };
        let content_h = h.saturating_sub(top);
        // Splitscreen: aktiver Tab plus ein zweiter Tab, nebeneinander oder übereinander.
        // Ungültige Paare (Tab geschlossen/aktiv) werden hier nur ignoriert.
        let split = self
            .split
            .clone()
            .filter(|(sec, _)| *sec != self.active && self.tabs.iter().any(|t| t.id == *sec));
        let pane = |x: u32, y: u32, pw: u32, ph: u32| Rect {
            position: Position::Physical(PhysicalPosition::new(x as i32, y as i32)),
            size: Size::Physical(PhysicalSize::new(pw, ph)),
        };
        let gap = (10.0 * scale) as u32; // sichtbare Trennlinie zwischen den beiden Flächen (auch Greifzone)
        let pos = self.split_pos.clamp(0.15, 0.85);
        let mid_w = (w as f64 * pos) as u32;
        let mid_h = (content_h as f64 * pos) as u32;
        let (primary, secondary) = match split.as_ref().map(|(_, s)| s.as_str()) {
            None => (
                pane(0, top, w, content_h),
                pane(0, top, 0, 0),
            ),
            Some("left") => (
                pane(mid_w + gap, top, w - mid_w - gap, content_h),
                pane(0, top, mid_w.saturating_sub(gap), content_h),
            ),
            Some("top") => (
                pane(0, top + mid_h + gap, w, content_h - mid_h - gap),
                pane(0, top, w, mid_h.saturating_sub(gap)),
            ),
            Some("bottom") => (
                pane(0, top, w, mid_h.saturating_sub(gap)),
                pane(0, top + mid_h + gap, w, content_h - mid_h - gap),
            ),
            // "right" ist der Standard, wenn keine gültige Seite gesetzt ist.
            _ => (
                pane(0, top, mid_w.saturating_sub(gap), content_h),
                pane(mid_w + gap, top, w - mid_w - gap, content_h),
            ),
        };
        for t in &self.tabs {
            let bounds = if t.id == self.active {
                Some(primary.clone())
            } else if split.as_ref().map(|(sec, _)| *sec == t.id).unwrap_or(false) {
                Some(secondary.clone())
            } else {
                None
            };
            match bounds {
                Some(r) => {
                    let _ = t.webview.set_bounds(r);
                    let _ = t.webview.set_visible(true);
                }
                None => {
                    let _ = t.webview.set_visible(false);
                }
            }
        }
        // Content-Webviews werden nach der Chrome-Webview erzeugt und liegen im
        // Z-Order darüber -> Chrome-Leiste nach jedem Layout wieder nach oben.
        self.raise_chrome();
        match &app {
            Some((a, tb)) => {
                let background = tb.background.clone().unwrap_or_else(|| {
                    for c in [&a.theme_color, &a.background_color] {
                        if !c.is_empty() {
                            return c.clone();
                        }
                    }
                    "#202020".to_string()
                });
                let data = serde_json::json!({
                    "name": a.name,
                    "icon": a.icon,
                    "background": background,
                    "color": tb.color.clone().unwrap_or_default(),
                    "overlay": overlay,
                    "height": tb.height,
                });
                let _ = self.chrome.evaluate_script(&format!("profox.setAppMode({data});"));
                // Geometrie der Titelzone an die App: Window-Controls bleiben rechts.
                let w_css = w as f64 / scale;
                let geom = serde_json::json!({
                    "x": 0,
                    "y": 0,
                    "width": (w_css - APP_CONTROLS_W).max(0.0),
                    "height": tb.height,
                    "visible": overlay,
                    "color": tb.color.clone().unwrap_or_default(),
                });
                if let Some(t) = self.tabs.iter().find(|t| t.id == self.active) {
                    let _ = t
                        .webview
                        .evaluate_script(&format!("window.__glasseaSetTitlebar && window.__glasseaSetTitlebar({geom});"));
                }
            }
            None => {
                let _ = self.chrome.evaluate_script("profox.setAppMode(null);");
            }
        }
    }

    /// Tab-Leiste neu schieben: nur merken. Titel/Favicon/pagebg feuern pro Seite mehrfach,
    /// der Event-Loop schiebt die gesammelten Änderungen einmal pro Runde (flush_tabs).
    fn push_tabs(&mut self) {
        self.tabs_dirty = true;
        // Jede Änderung kann einen Tab eines Nebenfensters betreffen: dessen Leiste mitziehen
        // (flush ist billig, solange nichts dirty ist).
        for w in &mut self.windows {
            w.tabs_dirty = true;
        }
    }

    fn groups_json(&self) -> String {
        self.groups
            .iter()
            .map(|g| {
                format!(
                    "{{\"id\":{},\"name\":{},\"color\":{},\"collapsed\":{}}}",
                    g.id,
                    js_str(&g.name),
                    js_str(&g.color),
                    g.collapsed
                )
            })
            .collect::<Vec<_>>()
            .join(",")
    }

    fn flush_tabs(&mut self) {
        if !self.tabs_dirty {
            return;
        }
        self.tabs_dirty = false;
        let list = self
            .tabs
            .iter()
            .map(|t| {
                let side = match &self.split {
                    Some((sec, side)) if *sec == t.id => side.as_str(),
                    Some(_) if t.id == self.active => "primary",
                    _ => "",
                };
                tab_json(t, side)
            })
            .collect::<Vec<_>>()
            .join(",");
        let groups = self.groups_json();
        let _ = self.chrome.evaluate_script(&format!(
            "window.profox && profox.setTabs([{list}], {}, {}, [{groups}]);",
            self.active,
            CHROME_H
        ));
        self.push_star();
    }

    /// Tab-Leisten der Nebenfenster aktualisieren (einmal pro Event-Loop-Runde).
    fn flush_windows(&mut self) {
        if self.windows.is_empty() {
            return;
        }
        let groups = self.groups_json();
        for w in &mut self.windows {
            w.flush_tabs(&groups);
        }
    }

    fn focus_active(&self) {
        if let Some(t) = self.tabs.iter().find(|t| t.id == self.active) {
            let _ = t.webview.focus();
        }
    }

    fn new_tab(&mut self) {
        self.window.set_visible(true);
        let html = self.start_html.clone();
        self.new_tab_html(html, true);
    }

    fn new_tab_html(&mut self, html: String, is_start: bool) {
        self.new_tab_html_ext(html, is_start, true);
    }

    /// Wie new_tab_html, aber ohne Extensions für interne Seiten mit sensiblen Daten.
    fn new_tab_html_ext(&mut self, html: String, is_start: bool, extensions: bool) {
        let id = self.next_id;
        self.next_id += 1;
        let tab = {
            let Self { window, ctx, proxy, downloads, .. } = self;
            build_tab(window, ctx, id, proxy, downloads, &html, "", extensions)
                .ok()
                .map(|mut t| {
                    t.is_start = is_start;
                    if !is_start {
                        // new_tab_html_ext(false) wird nur für interne Seiten (Passwort-Panel) genutzt:
                        // nur die Art merken, das HTML entsteht beim Reload neu.
                        t.internal = Some(Internal::Creds);
                    }
                    t
                })
        };
        if let Some(tab) = tab {
            // Startseite: durchsichtige Webview über dem Mica-Hintergrund (siehe show_start).
            if is_start {
                let _ = tab.webview.set_background_color((0, 0, 0, 0));
            }
            self.tabs.push(tab);
            self.active = id;
            self.clear_split();
        }
        self.layout();
        self.raise_chrome();
        self.push_tabs();
        self.focus_active();
    }

    /// Installierte Web-App in einem App-Tab öffnen.
    fn open_app(&mut self, id: &str) {
        let Some(app) = self.pwa.get(id).cloned() else { return };
        self.close_user_space();
        let tab_id = self.next_id;
        self.next_id += 1;
        // Frühes Init-Script: navigator.windowControlsOverlay + CSS-Variablen stehen
        // der App schon vor ihrem ersten Script zur Verfügung (echtes WCO liefert das auch).
        let (w, _, scale) = self.size();
        let geom = serde_json::json!({
            "x": 0,
            "y": 0,
            "width": (w as f64 / scale - APP_CONTROLS_W).max(0.0),
            "height": pwa::Titlebar::default().height,
            "visible": app.overlay(),
            "color": "",
        });
        let boot = format!("window.__glasseaBoot = {geom};");
        let built = {
            let Self { window, ctx, proxy, downloads, .. } = self;
            build_tab(window, ctx, tab_id, proxy, downloads, "", &boot, true).ok()
        };
        let Some(mut tab) = built else { return };
        tab.app = Some(app.clone());
        tab.title = app.name.clone();
        tab.url = app.start_url.clone();
        let _ = tab.webview.load_url(&app.start_url);
        self.tabs.push(tab);
        self.active = tab_id;
        self.layout();
        self.raise_chrome();
        self.push_tabs();
        self.focus_active();
    }

    /// App-Modus des aktiven Tabs beenden – der Tab bleibt als normaler Browser-Tab.
    fn exit_app(&mut self) {
        if let Some(t) = self.tabs.iter_mut().find(|t| t.id == self.active) {
            t.app = None;
            t.tb = pwa::Titlebar::default();
        }
        self.layout();
        self.raise_chrome();
        self.push_tabs();
    }

    /// Erkanntes Manifest als App installieren und die Apps-Ansicht zeigen.
    /// Ohne Manifest wird ein Ersatz-Manifest aus Titel, URL, Favicon und Seitenfarbe gebaut.
    fn install_pwa(&mut self, tab_id: u64) {
        let Some((manifest, url, title, favicon, bg)) = self
            .tabs
            .iter()
            .find(|t| t.id == tab_id)
            .map(|t| (t.manifest.clone(), t.url.clone(), t.title.clone(), t.favicon.clone(), t.bg.clone()))
        else {
            return;
        };
        let Some(m) = manifest.or_else(|| pwa::Manifest::fallback(&url, &title, &favicon, &bg)) else {
            return;
        };
        let app = pwa::App::from_manifest(&m);
        let name = app.name.clone();
        self.pwa.upsert(app);
        self.pwa.save();
        self.uspace_view = Some("apps".into());
        self.show_user_space();
        self.toast("success", "App installiert", &name);
    }

    fn show_start(&mut self) {
        let id = self.active;
        let html = self.start_html.clone();
        if let Some(t) = self.tabs.iter_mut().find(|t| t.id == id) {
            // Startseite liegt über dem Mica-Hintergrund: Webview durchsichtig, Seite halbtransparent.
            let _ = t.webview.set_background_color((0, 0, 0, 0));
            // load_html statt document.write: Init-Scripts (Shortcuts + IPC) laufen neu.
            let _ = t.webview.load_html(&html);
            t.url = String::new();
            t.is_start = true;
            t.internal = None;
        }
        self.push_tabs();
    }

    fn reload_active(&mut self) {
        let Some(tab) = self.tabs.iter().find(|t| t.id == self.active) else { return };
        let (is_start, internal) = (tab.is_start, tab.internal);
        if is_start {
            self.show_start();
        } else if internal.is_some() {
            // Interne Seite beim Reload neu bauen statt gespeichertes HTML zu halten.
            let html = self.creds_page_html();
            if let Some(t) = self.tabs.iter().find(|t| t.id == self.active) {
                let _ = t.webview.load_html(&html);
            }
        } else {
            self.active_eval("location.reload()");
        }
    }

    fn creds_page_html(&self) -> String {
        let data: Vec<serde_json::Value> = self
            .creds
            .iter()
            .map(|c| serde_json::json!({ "origin": c.origin, "user": c.user, "pass": c.pass }))
            .collect();
        include_str!("../ui/credentials.html")
            // Alle HTML-kritischen Zeichen als \u escapen: die Seite enthält Passwörter,
            // ein kaputtes Script-Tag darf sie nicht in "double escaped" Zustand bringen.
            .replace(
                "{{DATA}}",
                &serde_json::Value::Array(data)
                    .to_string()
                    .replace('<', "\\u003c")
                    .replace('>', "\\u003e")
                    .replace('&', "\\u0026")
                    .replace('\u{2028}', "\\u2028")
                    .replace('\u{2029}', "\\u2029"),
            )
            .replace("__THEME__", THEME_CSS)
    }


    fn toggle_fullscreen(&mut self) {
        if self.window.fullscreen().is_some() {
            self.window.set_fullscreen(None);
            self.chrome_shown = true;
        } else {
            self.window.set_fullscreen(Some(tao::window::Fullscreen::Borderless(None)));
            self.chrome_shown = false;
        }
        self.layout();
    }

    fn raise_chrome(&self) {
        raise_chrome_webview(&self.chrome);
    }

    fn push_bookmarks(&mut self) {
        // Die obere Lesezeichenleiste ist entfallen – Stern-Zustand und Startseite aktualisieren.
        self.star_cache = None; // Lesezeichen geändert -> gecachter Stern ist veraltet
        self.push_star();
        self.rebuild_start();
    }

    /// Startseiten-HTML aus lokalem Lesezeichen-Store + Firefox-Daten neu bauen.
    fn rebuild_start(&mut self) {
        let mut flat = Vec::new();
        flatten_bm(&self.bm.items, &mut flat);
        let local: Vec<(String, String)> = flat.into_iter().map(|(t, u, _)| (t, u)).collect();
        self.start_html =
            firefox::start_page(&local, self.ff.as_ref(), &self.ff_note, &self.accent, &self.start_cfg);
    }

    /// Führt eine Lesezeichen-Änderung mit Undo-Snapshot aus.
    fn bm_edit(&mut self, f: impl FnOnce(&mut bookmarks::Store) -> bool) {
        let snap = self.bm.items.clone();
        if f(&mut self.bm) {
            self.bm_undo = Some(snap);
            self.bm_changed();
        }
    }

    /// Nach jeder Lesezeichen-Änderung: speichern, Leiste aktualisieren, View offen halten.
    fn bm_changed(&mut self) {
        self.bm.save(&self.bm_path);
        self.push_bookmarks();
        // Nur eine offene User-Space-View neu rendern; das Shelf synchronisiert sich
        // über "shelfsync" selbst (sonst würde das Panel das Shelf ersetzen).
        if self.uspace && self.uspace_view.is_some() {
            self.show_user_space();
        }
    }

    fn push_star(&mut self) {
        let url = self.tabs.iter().find(|t| t.id == self.active).map(|t| t.url.clone()).unwrap_or_default();
        // Lesezeichen-Baum nur einmal pro URL durchsuchen: SPA-Seiten ändern den Titel ständig,
        // push_tabs läuft dadurch oft mit unveränderter URL.
        let cached = match &self.star_cache {
            Some((u, m)) if u == &url => Some(*m),
            _ => None,
        };
        let marked = match cached {
            Some(m) => m,
            None => {
                let m = self.bm.contains_url(&url);
                self.star_cache = Some((url, m));
                m
            }
        };
        let _ = self.chrome.evaluate_script(&format!("profox.setStar({marked})"));
    }

    /// Stern in der Leiste und Kontextmenü "Seite als Lesezeichen": aktuelle Seite umschalten.
    fn toggle_bookmark(&mut self) {
        let Some(tab) = self.tabs.iter().find(|t| t.id == self.active) else { return };
        if tab.url.is_empty() || tab.url == "about:blank" {
            return;
        }
        let (url, title) = (tab.url.clone(), tab.title.clone());
        self.bm.toggle_url(title, url);
        self.bm.save(&self.bm_path);
        self.push_bookmarks();
    }

    /// Besuchte Seite in den Verlauf (vorn, je URL einmal) und auf Platte schreiben.
    fn record_history(&mut self, url: &str, title: &str) {
        if history_insert(&mut self.history, title, url) {
            self.save_history();
        }
    }

    fn save_history(&self) {
        if let Ok(s) = serde_json::to_string(&self.history) {
            let _ = std::fs::write(&self.history_path, s);
        }
    }

    fn end_peek(&mut self) {
        if !self.peek {
            return;
        }
        self.peek = false;
        self.close_user_space();
    }

    fn push_downloads(&self) {
        let dl = self.downloads.lock().unwrap();
        let active = dl.active_count() + self.torrents.active_count();
        let list = dl.active_json();
        let _ = self.chrome.evaluate_script(&format!("profox.setDownloads({active}, {list});"));
    }

    fn run_download_cmd(&mut self, msg: &str) {
        let (cmd, arg) = msg.split_once(' ').unwrap_or((msg, ""));
        let Ok(id) = arg.parse::<u32>() else { return };
        let cmd = match cmd {
            "dlpause" => "pause",
            // Noch ohne Button in der Downloads-View - bleibt für die UI bereit.
            "dlresume" => "resume",
            "dlcancel" => "cancel",
            "dlopen" => "open",
            "dlshow" => "show",
            _ => return,
        };
        self.downloads.lock().unwrap().command(cmd, id);
        self.push_downloads();
    }

    fn run_torrent_cmd(&mut self, msg: &str) {
        let (cmd, arg) = msg.split_once(' ').unwrap_or((msg, ""));
        if cmd == "torsetproxy" {
            self.torrents.set_proxy(arg);
            return;
        }
        let Ok(id) = arg.parse::<u32>() else { return };
        let cmd = match cmd {
            "torpause" => "pause",
            "torresume" => "resume",
            "torcancel" => "cancel",
            "torshow" => "show",
            _ => return,
        };
        self.torrents.command(cmd, id);
        self.push_downloads();
    }

    fn handle_cc(&mut self, msg: &str, cf: &mut ControlFlow) {
        let (cmd, arg) = msg.split_once(' ').unwrap_or((msg, ""));
        match cmd {
            "cc:newtab" => self.new_tab(),
            "cc:home" => self.show_start(),
            "cc:appopen" => self.open_app(arg.trim()),
            "cc:installcurrent" => self.install_pwa(self.active),
            "cc:appremove" => {
                let id = arg.trim();
                let name = self.pwa.get(id).map(|a| a.name.clone()).unwrap_or_else(|| id.to_string());
                if self.pwa.remove(id) {
                    self.pwa.save();
                    self.uspace_view = Some("apps".into());
                    self.show_user_space();
                    self.toast("info", "App entfernt", &name);
                }
            }
            "cc:navnewtab" => {
                // Mittelklick auf Lesezeichen/Verlauf: im neuen Tab öffnen.
                let u = arg.trim();
                if u.starts_with("http://") || u.starts_with("https://") {
                    let _ = self.proxy.send_event(UserEvent::NavigateNewTab(u.to_string()));
                }
            }
            "cc:nav" => self.active_load(arg),
            "cc:activate" => {
                if let Ok(id) = arg.parse() {
                    self.activate(id);
                }
            }
            "cc:close" => {
                if let Ok(id) = arg.parse() {
                    self.close_tab(id, cf);
                }
            }
            "cc:credfill" => {
                if let Ok(i) = arg.parse::<usize>() {
                    if let Some(g) = self.cred_global_index(i) {
                        self.cred_fill(g);
                    }
                }
            }
            "cc:credadd" => {
                if let Ok(v) = serde_json::from_str::<serde_json::Value>(arg) {
                    let f = |k: &str| v[k].as_str().unwrap_or("").to_string();
                    let (origin, user, pass) = (f("origin"), f("user"), f("pass"));
                    if !origin.is_empty() && !pass.is_empty() {
                        self.creds.push(credentials::Login { origin, user, pass });
                        credentials::save_store(&self.cred_path, &self.creds);
                        self.uspace_view = Some("credentials".into());
                        self.show_user_space();
                    }
                }
            }
            "cc:creddelete" => {
                if let Ok(i) = arg.parse::<usize>() {
                    if i < self.creds.len() {
                        drop(self.creds.remove(i));
                        credentials::save_store(&self.cred_path, &self.creds);
                        self.uspace_view = Some("credentials".into());
                        self.show_user_space();
                    }
                }
            }
            "cc:credreveal" => {
                if let Ok(i) = arg.parse::<usize>() {
                    if self.cred_gate(CredAction::Reveal(i)) {
                        self.cred_reveal(i);
                    }
                }
            }
            "cc:credcopy" => {
                if let Some(i) = arg.split_whitespace().next().and_then(|v| v.parse::<usize>().ok()) {
                    let a = CredAction::Copy(i);
                    if self.cred_gate(a.clone()) {
                        self.run_cred_action(a);
                    }
                }
            }
            "cc:credcheck" => {
                // Datenleck-Prüfung im Thread: Netzwerk darf die UI nie blockieren.
                // Es geht nur der 5-stellige SHA-1-Prefix raus (k-Anonymity).
                if let Ok(i) = arg.parse::<usize>() {
                    if let Some(c) = self.creds.get(i) {
                        let pass = c.pass.clone();
                        let proxy = self.proxy.clone();
                        std::thread::spawn(move || {
                            let count = breach_count(&pass).unwrap_or(0);
                            let _ = proxy.send_event(UserEvent::CredBreach(i, count));
                        });
                    }
                }
            }
            "cc:credbackup" => {
                let bak = self.cred_path.with_extension("dat.bak");
                let _ = std::fs::copy(&self.cred_path, &bak);
                self.uspace_view = Some("credentials".into());
                self.show_user_space();
            }
            "cc:bmnewfolder" => {
                let parent = arg.trim().parse::<u64>().ok().filter(|p| *p > 0);
                self.bm_edit(|bm| { bm.add_folder(parent); true });
            }
            "cc:bmadd" => {
                if let Ok(v) = serde_json::from_str::<serde_json::Value>(arg) {
                    let f = |k: &str| v[k].as_str().unwrap_or("").to_string();
                    let (title, url) = (f("title"), f("url"));
                    let parent = v["parent"].as_u64().filter(|p| *p > 0);
                    if !url.is_empty() {
                        self.bm_edit(|bm| { bm.add_bookmark(title, url, parent); true });
                    }
                }
            }
            "cc:bmrename" => {
                if let Some((id, name)) = arg.split_once(' ') {
                    if let Ok(id) = id.parse() {
                        self.bm_edit(|bm| bm.rename(id, name));
                    }
                }
            }
            "cc:bmcolor" => {
                if let Some((id, color)) = arg.split_once(' ') {
                    if let Ok(id) = id.parse() {
                        let c = if color == "none" { None } else { Some(color.to_string()) };
                        self.bm_edit(|bm| bm.set_color(id, c));
                    }
                }
            }
            "cc:credpage" => {
                let a = CredAction::Page;
                if self.cred_gate(a.clone()) {
                    self.run_cred_action(a);
                }
            }
            "cc:credopen" => {
                // Rail-Klick "Passwörter": erst nach Windows-Login rendern.
                let a = CredAction::OpenView;
                if self.cred_gate(a.clone()) {
                    self.run_cred_action(a);
                }
            }
            "cc:credimport" => {
                if let Ok(i) = arg.trim().parse::<usize>() {
                    // Gleiche gecachte Liste wie im Payload: der Index bleibt stabil.
                    if let Some((_, root)) = self.import_browsers.get(i) {
                        let a = CredAction::Import(root.clone());
                        if self.cred_gate(a.clone()) {
                            self.run_cred_action(a);
                        }
                    }
                }
            }
            "cc:credimportcsv" => {
                if let Ok(text) = serde_json::from_str::<String>(arg) {
                    let a = CredAction::Csv(text);
                    if self.cred_gate(a.clone()) {
                        self.run_cred_action(a);
                    }
                }
            }
            "cc:credupdate" => {
                if let Ok(v) = serde_json::from_str::<serde_json::Value>(arg) {
                    let done = v["i"].as_u64().map(|i| i as usize).and_then(|i| {
                        let c = self.creds.get_mut(i)?;
                        let origin = v["origin"].as_str().unwrap_or("");
                        if !origin.is_empty() {
                            c.origin = origin.to_string();
                        }
                        c.user = v["user"].as_str().unwrap_or("").to_string();
                        if let Some(p) = v["pass"].as_str().filter(|p| !p.is_empty()) {
                            c.pass = p.to_string();
                        }
                        Some(())
                    });
                    if done.is_some() {
                        self.cred_after_change();
                    }
                }
            }
            "cc:openfolder" => {
                let dir = data_dir().join("extensions");
                let _ = std::fs::create_dir_all(&dir);
                let _ = crate::hidden(std::process::Command::new("explorer")).arg(&dir).spawn();
            }
            // Splitscreen: zweiten Tab neben den aktiven legen (left/right/top/bottom).
            "cc:splitset" => {
                let mut it = arg.split_whitespace();
                let id = it.next().and_then(|v| v.parse::<u64>().ok());
                let side = it.next().unwrap_or("right");
                let valid = matches!(side, "left" | "right" | "top" | "bottom");
                match id {
                    Some(id) if valid && id != self.active && self.tabs.iter().any(|t| t.id == id) => {
                        self.split = Some((id, side.to_string()));
                        if let Some(t) = self.tabs.iter().find(|t| t.id == id) {
                            let _ = t.webview.set_memory_usage_level(wry::MemoryUsageLevel::Normal);
                        }
                        self.layout();
                        self.push_tabs();
                    }
                    _ => self.toast("error", "Split", "Nur ein anderer Tab kann angeheftet werden"),
                }
            }
            "cc:splitclose" => {
                if self.split.is_some() {
                    self.clear_split();
                    self.layout();
                    self.push_tabs();
                    self.focus_active();
                }
            }
            "cc:extremove" => {
                // Nur direkte Unterordner des Extensions-Ordners, nie Pfade mit Trennern.
                let folder = arg.trim();
                let target = data_dir().join("extensions").join(folder);
                if folder.is_empty() || folder.contains(['/', '\\']) || !target.is_dir() {
                    self.toast("error", "Extensions", "Unbekannte Extension");
                } else {
                    match std::fs::remove_dir_all(&target) {
                        Ok(()) => {
                            self.extensions = extensions_list();
                            self.toast("success", "Extensions", &format!("{folder} entfernt – Neustart beendet sie."));
                            if self.uspace {
                                self.show_user_space();
                            }
                        }
                        Err(e) => self.toast("error", "Extensions", &format!("Entfernen: {e}")),
                    }
                }
            }
            "cc:restart" => {
                restart_app();
                *cf = ControlFlow::Exit;
            }            "cc:extstore" => {
                self.new_tab();
                self.active_load("https://chromewebstore.google.com/");
            }
            "cc:extinstall" => {
                let id = arg.trim().to_string();
                if !ext_id_ok(&id) {
                    self.toast("error", "Extensions", "Ungültige Extension-ID (32 Zeichen, nur a-p).");
                } else {
                    // Die Store-Sektion lebt in der Extensions-View: nach dem Re-Render wieder öffnen.
                    self.uspace_view = Some("extensions".into());
                    self.spawn_ext_install(id);
                }
            }
            "cc:pin" => self.peek = false,
            "cc:bmmove" => {
                let mut it = arg.split_whitespace();
                if let (Some(a), Some(b)) = (it.next(), it.next()) {
                    if let (Ok(a), Ok(b)) = (a.parse::<u64>(), b.parse::<u64>()) {
                        self.bm_edit(|bm| bm.move_to(a, if b == 0 { None } else { Some(b) }));
                    }
                }
            }
            "cc:bmmovepos" => {
                let mut it = arg.split_whitespace();
                if let (Some(a), Some(b), Some(i)) = (it.next(), it.next(), it.next()) {
                    if let (Ok(a), Ok(b), Ok(i)) = (a.parse::<u64>(), b.parse::<u64>(), i.parse::<usize>()) {
                        self.bm_edit(|bm| bm.move_to_pos(a, if b == 0 { None } else { Some(b) }, i));
                    }
                }
            }
            "cc:bmgroup" => {
                // Lesezeichen auf Lesezeichen gezogen -> gemeinsamer neuer Ordner.
                let mut it = arg.split_whitespace();
                if let (Some(a), Some(b)) = (it.next(), it.next()) {
                    if let (Ok(a), Ok(b)) = (a.parse::<u64>(), b.parse::<u64>()) {
                        self.bm_edit(|bm| bm.group_into_folder(a, b).is_some());
                    }
                }
            }
            "cc:bmdelete" => {
                if let Ok(id) = arg.parse() {
                    self.bm_edit(|bm| bm.remove(id));
                }
            }
            "cc:bmundo" => {
                if let Some(snap) = self.bm_undo.take() {
                    self.bm.items = snap;
                    self.bm_changed();
                }
            }
            "cc:profilset" => {
                let name: String = arg.trim().chars().take(40).collect();
                if let Some(o) = self.profile.as_object_mut() {
                    o.insert("name".into(), name.into());
                }
                self.save_profile();
                if self.uspace {
                    self.uspace_view = Some("profile".into());
                    self.show_user_space();
                }
            }
            "cc:profileavatar" => {
                // Leer = entfernen; sonst Data-URL (die UI liest die Bilddatei).
                let a = arg.trim();
                if !a.is_empty() && (!a.starts_with("data:image/") || a.len() > 500_000) {
                    self.toast("error", "Profilbild", "Nur Bilder bis 500 KB");
                    return;
                }
                if let Some(o) = self.profile.as_object_mut() {
                    o.insert("avatar".into(), a.into());
                }
                self.save_profile();
                if self.uspace {
                    self.uspace_view = Some("profile".into());
                    self.show_user_space();
                }
            }
            "cc:updatecheck" => {
                // Manuelle Prüfung: gleicher Thread wie beim Start, aber mit Rückmeldung.
                self.update_manual = true;
                let proxy = self.proxy.clone();
                let dir = data_dir();
                std::thread::spawn(move || {
                    let _ = proxy.send_event(UserEvent::Update(updater::check_and_stage(&dir)));
                });
            }
            "cc:setsetting" => {
                // Shell-Einstellungen im Profil ablegen (localStorage ist in der Leisten-Webview gesperrt).
                if let Some((k, v)) = arg.split_once(' ') {
                    if ["search", "altpeek"].contains(&k) {
                        if let Some(o) = self.profile.as_object_mut() {
                            let s = o.entry("settings").or_insert_with(|| serde_json::json!({}));
                            if let Some(so) = s.as_object_mut() {
                                so.insert(k.into(), v.trim().into());
                            }
                        }
                        self.save_profile();
                    }
                }
            }
            "cc:ffimport" => self.spawn_firefox_import(),
            "cc:setdefault" => self.register_as_browser(),
            _ if cmd.starts_with("cc:tor") => {
                self.run_torrent_cmd(&msg[3..]);
                // Offene View mit frischem Stand neu rendern.
                if self.uspace {
                    self.uspace_view = Some(
                        if msg.starts_with("cc:torsetproxy") { "settings".into() } else { "downloads".into() },
                    );
                    self.show_user_space();
                }
            }
            _ if cmd.starts_with("cc:dl") => {
                self.run_download_cmd(&msg[3..]);
                // Offene Downloads-View mit frischem Stand neu rendern.
                if self.uspace {
                    self.uspace_view = Some("downloads".into());
                    self.show_user_space();
                }
            }
            _ => {}
        }
    }

    fn close_tab(&mut self, id: u64, cf: &mut ControlFlow) {
        match self.tab_owner(id) {
            Some(0) => {
                let Some(idx) = self.tabs.iter().position(|t| t.id == id) else { return };
                let was_active = self.active == id;
                let was_split = self.split.as_ref().map(|(sec, _)| *sec == id).unwrap_or(false);
                self.tabs.remove(idx);
                if was_active || was_split {
                    self.clear_split();
                }
                if self.tabs.is_empty() {
                    // Mit offenen Nebenfenstern bleibt die App am Leben -> Hauptfenster neu starten.
                    if self.windows.is_empty() {
                        *cf = ControlFlow::Exit;
                    } else {
                        self.new_tab();
                    }
                    return;
                }
                if self.active == id {
                    self.active = self.tabs[idx.saturating_sub(1).min(self.tabs.len() - 1)].id;
                }
                // Gruppen ohne Tabs aufräumen.
                self.groups.retain(|g| self.tabs.iter().any(|t| t.group == Some(g.id)));
                self.layout();
                self.push_tabs();
                self.focus_active();
            }
            Some(w) => {
                let i = w - 1;
                let empty;
                {
                    let win = &mut self.windows[i];
                    let Some(idx) = win.tabs.iter().position(|t| t.id == id) else { return };
                    win.tabs.remove(idx);
                    if win.active == id && !win.tabs.is_empty() {
                        win.active = win.tabs[idx.saturating_sub(1).min(win.tabs.len() - 1)].id;
                    }
                    empty = win.tabs.is_empty();
                }
                if empty {
                    self.close_window(i);
                } else {
                    self.windows[i].layout();
                    self.windows[i].push_tabs();
                    self.focus_active_in(w);
                }
            }
            None => {}
        }
    }

    // ---------- Multi-Window: Fenster, Routing, Tear-off/Merge ----------

    /// Besitzendes Fenster eines Tabs: 0 = Hauptfenster, sonst Index+1 in windows.
    fn tab_owner(&self, id: u64) -> Option<usize> {
        if self.tabs.iter().any(|t| t.id == id) {
            return Some(0);
        }
        self.windows.iter().position(|w| w.tabs.iter().any(|t| t.id == id)).map(|i| i + 1)
    }

    fn tab_ref(&self, id: u64) -> Option<&Tab> {
        self.tabs
            .iter()
            .find(|t| t.id == id)
            .or_else(|| self.windows.iter().flat_map(|w| w.tabs.iter()).find(|t| t.id == id))
    }

    /// Tab per Webview-/Tab-ID in irgendeinem Fenster finden (Content-IPC trägt die Tab-ID).
    fn find_tab_mut(&mut self, id: u64) -> Option<&mut Tab> {
        if let Some(t) = self.tabs.iter_mut().find(|t| t.id == id) {
            return Some(t);
        }
        for w in self.windows.iter_mut() {
            if let Some(t) = w.tabs.iter_mut().find(|t| t.id == id) {
                return Some(t);
            }
        }
        None
    }

    fn active_of(&self, w: usize) -> u64 {
        if w == 0 { self.active } else { self.windows.get(w - 1).map(|x| x.active).unwrap_or(0) }
    }

    fn window_of(&self, w: usize) -> Option<&Window> {
        if w == 0 { Some(&self.window) } else { self.windows.get(w - 1).map(|x| &x.window) }
    }

    fn window_by_id(&self, id: u64) -> Option<usize> {
        self.windows.iter().position(|w| w.id == id).map(|i| i + 1)
    }

    #[cfg(windows)]
    fn window_by_handle(&self, hwnd: isize) -> Option<usize> {
        use tao::platform::windows::WindowExtWindows;
        if self.window.hwnd() == hwnd {
            return Some(0);
        }
        self.windows.iter().position(|w| w.window.hwnd() == hwnd).map(|i| i + 1)
    }

    /// Welches eigene Fenster liegt unter dem Bildschirmpunkt? (0 = Hauptfenster)
    fn window_index_at(&self, x: i32, y: i32) -> Option<usize> {
        self.window_by_handle(root_window_at(x, y)?)
    }

    #[cfg(not(windows))]
    fn window_by_handle(&self, _hwnd: isize) -> Option<usize> {
        None
    }

    fn focus_active_in(&self, w: usize) {
        let id = self.active_of(w);
        let tab = if w == 0 {
            self.tabs.iter().find(|t| t.id == id)
        } else {
            self.windows.get(w - 1).and_then(|x| x.tabs.iter().find(|t| t.id == id))
        };
        if let Some(t) = tab {
            let _ = t.webview.focus();
        }
    }

    fn focus_chrome_in(&self, w: usize) {
        let chrome = if w == 0 {
            &self.chrome
        } else {
            match self.windows.get(w - 1) {
                Some(x) => &x.chrome,
                None => return,
            }
        };
        let _ = chrome.focus();
        let _ = chrome.evaluate_script(
            "const u=document.getElementById('url'); if(u){u.focus();u.select();}",
        );
    }

    fn toggle_fullscreen_in(&mut self, w: usize) {
        if w == 0 {
            self.toggle_fullscreen();
            return;
        }
        if let Some(win) = self.windows.get_mut(w - 1) {
            if win.window.fullscreen().is_some() {
                win.window.set_fullscreen(None);
            } else {
                win.window.set_fullscreen(Some(tao::window::Fullscreen::Borderless(None)));
            }
            win.layout();
        }
    }

    fn activate_in(&mut self, w: usize, id: u64) {
        if w == 0 {
            self.activate(id);
            return;
        }
        let Some(win) = self.windows.get_mut(w - 1) else { return };
        if win.tabs.iter().any(|t| t.id == id) {
            win.active = id;
            win.uspace = false;
            win.bar_menu = false;
            win.layout();
            win.push_tabs();
            if let Some(t) = win.tabs.iter().find(|t| t.id == id) {
                let _ = t.webview.focus();
            }
        }
    }

    fn move_tab_in(&mut self, w: usize, id: u64, idx: usize) {
        if w == 0 {
            if let Some(pos) = self.tabs.iter().position(|t| t.id == id) {
                let tab = self.tabs.remove(pos);
                let i = idx.min(self.tabs.len());
                self.tabs.insert(i, tab);
                self.push_tabs();
            }
            return;
        }
        let Some(win) = self.windows.get_mut(w - 1) else { return };
        if let Some(pos) = win.tabs.iter().position(|t| t.id == id) {
            let tab = win.tabs.remove(pos);
            let i = idx.min(win.tabs.len());
            win.tabs.insert(i, tab);
            win.push_tabs();
        }
    }

    fn load_in(&mut self, w: usize, url: &str) {
        if w == 0 {
            self.close_suggest();
            self.active_load(url);
            return;
        }
        // Torrents/Aktionen hängen am Hauptfenster (User Space, Downloads-View).
        if url.starts_with("magnet:") {
            self.active_load(url);
            return;
        }
        let Some(win) = self.windows.get_mut(w - 1) else { return };
        if let Some(t) = win.tabs.iter_mut().find(|t| t.id == win.active) {
            if t.is_start || t.internal.is_some() {
                let _ = t.webview.set_background_color(page_bg().0);
            }
            let _ = t.webview.load_url(url);
        }
    }

    /// Adressleisten-Eingabe eines Nebenfensters normalisieren und laden.
    fn nav_text_in(&mut self, w: usize, raw: &str) {
        let v = raw.trim();
        if v.is_empty() {
            return;
        }
        let target = if v.starts_with("magnet:") {
            v.to_string()
        } else if v.contains("://") || v.starts_with("file:") {
            v.to_string()
        } else if v.contains('.') && !v.contains(' ') {
            format!("https://{v}")
        } else {
            format!("https://www.google.com/search?q={}", url_encode(v))
        };
        self.load_in(w, &target);
    }

    fn eval_in(&mut self, w: usize, js: &str) {
        if w == 0 {
            self.active_eval(js);
            return;
        }
        if let Some(win) = self.windows.get(w - 1) {
            if let Some(t) = win.tabs.iter().find(|t| t.id == win.active) {
                let _ = t.webview.evaluate_script(js);
            }
        }
    }

    fn reload_in(&mut self, w: usize) {
        if w == 0 {
            self.reload_active();
            return;
        }
        let html = self.start_html.clone();
        let (is_start, internal) = match self
            .windows
            .get(w - 1)
            .and_then(|x| x.tabs.iter().find(|t| t.id == x.active))
        {
            Some(t) => (t.is_start, t.internal),
            None => return,
        };
        if is_start {
            if let Some(t) = self.windows[w - 1].tabs.iter().find(|t| t.id == self.windows[w - 1].active) {
                let _ = t.webview.load_html(&html);
            }
        } else if internal.is_some() {
            let page = self.creds_page_html();
            if let Some(t) = self.windows[w - 1].tabs.iter().find(|t| t.id == self.windows[w - 1].active) {
                let _ = t.webview.load_html(&page);
            }
        } else {
            self.eval_in(w, "location.reload()");
        }
    }

    fn home_in(&mut self, w: usize) {
        if w == 0 {
            self.show_start();
            return;
        }
        let html = self.start_html.clone();
        let active = self.windows[w - 1].active;
        if let Some(t) = self.windows[w - 1].tabs.iter_mut().find(|t| t.id == active) {
            let _ = t.webview.set_background_color((0, 0, 0, 0));
            let _ = t.webview.load_html(&html);
            t.url = String::new();
            t.is_start = true;
            t.internal = None;
        }
        self.windows[w - 1].push_tabs();
    }

    fn toggle_bookmark_in(&mut self, w: usize) {
        if w == 0 {
            self.toggle_bookmark();
            return;
        }
        let hit = self.windows.get(w - 1).and_then(|x| {
            x.tabs.iter().find(|t| t.id == x.active).map(|t| (t.url.clone(), t.title.clone()))
        });
        let Some((url, title)) = hit else { return };
        if url.is_empty() || url == "about:blank" {
            return;
        }
        self.bm.toggle_url(title, url);
        self.bm.save(&self.bm_path);
        self.push_bookmarks();
    }

    fn close_window(&mut self, idx: usize) {
        if idx < self.windows.len() {
            self.windows.remove(idx);
        }
        // Kein Nebenfenster mehr: Hauptfenster wieder zeigen, falls es versteckt war.
        if self.windows.is_empty() {
            self.window.set_visible(true);
            if self.tabs.is_empty() {
                self.new_tab();
            }
            self.layout();
        }
    }

    /// Neues Fenster am Bildschirmpunkt erzeugen. Größe wird vom Quellfenster geerbt.
    fn spawn_window(
        &mut self,
        elwt: &EventLoopWindowTarget<UserEvent>,
        pos: (i32, i32),
        size: Option<(u32, u32)>,
    ) -> Option<usize> {
        let inner = match size {
            Some((w, h)) => Size::Physical(PhysicalSize::new(w.max(320), h.max(240))),
            None => Size::Logical(tao::dpi::LogicalSize::new(900.0, 700.0)),
        };
        let mut builder = WindowBuilder::new()
            .with_title("Glassea")
            .with_inner_size(inner)
            .with_visible(false)
            .with_decorations(false)
            .with_transparent(true);
        #[cfg(windows)]
        {
            use tao::platform::windows::WindowBuilderExtWindows;
            builder = builder.with_undecorated_shadow(true);
        }
        let icon =
            tao::window::Icon::from_rgba(tint_icon(include_bytes!("../assets/glassea-64.rgba"), &self.accent), 64, 64).ok();
        builder = builder.with_window_icon(icon);
        let window = builder.build(elwt).ok()?;
        window.set_outer_position(Position::Physical(PhysicalPosition::new(pos.0.max(0), pos.1.max(0))));
        apply_backdrop(&window, &self.accent);
        #[cfg(windows)]
        strip_caption_styles(&window);
        let id = self.next_window;
        self.next_window += 1;
        let proxy = self.proxy.clone();
        let accent = self.accent.clone();
        let chrome = WebViewBuilder::new_with_web_context(&mut self.ctx)
            .with_html(&chrome_html())
            .with_focused(true)
            .with_transparent(true)
            .with_default_context_menus(false)
            .with_initialization_script(format!(
                "(() => {{ const a = {}; const apply = () => {{ if (document.documentElement) {{ document.documentElement.style.setProperty('--accent', a); }} else {{ setTimeout(apply, 0); }} }}; apply(); }})()",
                js_str(&accent)
            ))
            .with_ipc_handler(move |req| {
                let _ = proxy.send_event(UserEvent::ChromeAt(id, req.body().clone()));
            })
            // Gleiche Environment-Optionen wie die Haupt-Leiste, sonst 0x8007139F beim 2. Fenster.
            .with_browser_extensions_enabled(true)
            .with_extensions_path(data_dir().join("extensions"))
            .build_as_child(&window)
            .ok()?;
        let s = window.inner_size();
        let scale = window.scale_factor();
        // Fenster erst zeigen, wenn die Chrome-Webview daran hängt (WebView2 mag kein
        // Anlegen in einem noch nicht sichtbaren Fenster -> ERROR_INVALID_STATE).
        window.set_visible(true);
        self.windows.push(SubWindow {
            id,
            chrome,
            tabs: vec![],
            active: 0,
            tabs_dirty: true,
            uspace: false,
            bar_menu: false,
            last_layout: (s.width, s.height, scale),
            window,
        });
        Some(self.windows.len() - 1)
    }

    /// Neuen Tab in Fenster `w` öffnen: Startseite, interne Seite oder URL.
    fn open_tab_in(&mut self, w: usize, url: &str, is_start: bool, internal: Option<Internal>) -> Option<u64> {
        if w == 0 {
            if is_start {
                self.new_tab();
            } else if internal.is_some() {
                let html = self.creds_page_html();
                self.new_tab_html_ext(html, false, false);
            } else {
                self.new_tab();
                self.active_load(url);
            }
            return Some(self.active);
        }
        let id = self.next_id;
        self.next_id += 1;
        let start = is_start || (url.is_empty() && internal.is_none());
        let html = if start {
            self.start_html.clone()
        } else if internal.is_some() {
            self.creds_page_html()
        } else {
            String::new()
        };
        let built = {
            let Self { windows, ctx, proxy, downloads, .. } = self;
            let win = windows.get_mut(w - 1)?;
            build_tab(&win.window, ctx, id, proxy, downloads, &html, "", true)
        };
        let mut tab = built.ok()?;
        if start {
            tab.is_start = true;
            let _ = tab.webview.set_background_color((0, 0, 0, 0));
        } else if internal.is_some() {
            tab.internal = internal;
        } else {
            let _ = tab.webview.load_url(url);
            tab.url = url.to_string();
        }
        let win = self.windows.get_mut(w - 1)?;
        win.tabs.push(tab);
        win.active = id;
        win.layout();
        win.push_tabs();
        self.focus_active_in(w);
        Some(id)
    }

    fn new_tab_in(&mut self, w: usize) {
        if w == 0 {
            self.new_tab();
            return;
        }
        self.open_tab_in(w, "", true, None);
    }

    fn tab_info(&self, id: u64) -> Option<(String, bool, Option<Internal>)> {
        self.tab_ref(id).map(|t| (t.url.clone(), t.is_start, t.internal))
    }

    /// Tab entfernen, ohne die App zu beenden: leeres Hauptfenster bekommt eine
    /// neue Startseite, ein leeres Nebenfenster wird geschlossen.
    fn remove_tab_keep_alive(&mut self, id: u64) {
        match self.tab_owner(id) {
            Some(0) => {
                if let Some(p) = self.tabs.iter().position(|t| t.id == id) {
                    self.tabs.remove(p);
                    if self.active == id {
                        self.active = self
                            .tabs
                            .get(p.saturating_sub(1))
                            .or_else(|| self.tabs.last())
                            .map(|t| t.id)
                            .unwrap_or(0);
                    }
                }
                self.groups.retain(|g| self.tabs.iter().any(|t| t.group == Some(g.id)));
                if self.tabs.is_empty() {
                    if self.windows.is_empty() {
                        self.new_tab();
                    } else {
                        // Letzter Tab in ein anderes Fenster verschoben: Hauptfenster zu,
                        // die App lebt in den verbliebenen Fenstern weiter.
                        self.window.set_visible(false);
                        if let Some(w) = self.windows.first() {
                            let _ = w.window.set_focus();
                        }
                    }
                } else {
                    self.layout();
                    self.push_tabs();
                    self.focus_active();
                }
            }
            Some(w) => {
                let i = w - 1;
                let empty;
                {
                    let win = &mut self.windows[i];
                    if let Some(p) = win.tabs.iter().position(|t| t.id == id) {
                        win.tabs.remove(p);
                        if win.active == id && !win.tabs.is_empty() {
                            win.active = win.tabs[p.saturating_sub(1).min(win.tabs.len() - 1)].id;
                        }
                    }
                    empty = win.tabs.is_empty();
                }
                if empty {
                    self.close_window(i);
                } else {
                    self.windows[i].layout();
                    self.windows[i].push_tabs();
                    self.focus_active_in(w);
                }
            }
            None => {}
        }
    }

    /// Tab aus dem Fenster ziehen: neues Fenster an der Drop-Position mit derselben URL.
    /// Webviews lassen sich nicht umhängen -> neue Webview im selben Profil.
    fn tear_off(&mut self, elwt: &EventLoopWindowTarget<UserEvent>, tab_id: u64, pos: (i32, i32)) {
        let Some(src) = self.tab_owner(tab_id) else { return };
        let Some((url, is_start, internal)) = self.tab_info(tab_id) else { return };
        let size = self.window_of(src).map(|w| {
            let s = w.inner_size();
            (s.width, s.height)
        });
        let Some(dst) = self.spawn_window(elwt, pos, size) else { return };
        let dst_id = self.windows[dst].id;
        // spawn_window liefert 0-basiert, open_tab_in erwartet 1-basiert (0 = Hauptfenster).
        if self.open_tab_in(dst + 1, &url, is_start, internal).is_none() {
            // Anlegen fehlgeschlagen: Fenster wieder schließen, Quell-Tab bleibt.
            self.close_window(dst);
            return;
        }
        self.remove_tab_keep_alive(tab_id);
        // Nach dem Entfernen neu suchen: Indizes verschieben sich.
        if let Some(d) = self.window_by_id(dst_id) {
            if let Some(win) = self.windows.get(d - 1) {
                let _ = win.window.set_focus();
            }
            self.focus_active_in(d);
        }
    }

    /// Tab in ein anderes Glassea-Fenster schieben (gleiche URL, neue Webview, Quell-Tab schließt).
    fn merge_tab(&mut self, tab_id: u64, target: usize) {
        let Some(src) = self.tab_owner(tab_id) else { return };
        if src == target {
            return;
        }
        let Some((url, is_start, internal)) = self.tab_info(tab_id) else { return };
        #[cfg(windows)]
        let target_hwnd = self.window_of(target).map(|w| {
            use tao::platform::windows::WindowExtWindows;
            w.hwnd()
        });
        let Some(new_id) = self.open_tab_in(target, &url, is_start, internal) else { return };
        self.remove_tab_keep_alive(tab_id);
        #[cfg(windows)]
        let target = target_hwnd.and_then(|h| self.window_by_handle(h)).unwrap_or(target);
        if target > 0 {
            if let Some(win) = self.windows.get(target - 1) {
                let _ = win.window.set_focus();
            }
        }
        self.activate_in(target, new_id);
        self.focus_active_in(target);
    }

    /// Drop aus der Tab-Leiste: über einem anderen Glassea-Fenster mergen, sonst Tear-off.
    fn tab_drop(&mut self, elwt: &EventLoopWindowTarget<UserEvent>, tab_id: u64, sx: i32, sy: i32) {
        let Some(src) = self.tab_owner(tab_id) else { return };
        let scale = self.window_of(src).map(|w| w.scale_factor()).unwrap_or(1.0);
        // dnd.js liefert CSS-px; GetCursorPos ist physikalisch und exakt.
        let pt = cursor_pos().unwrap_or(((sx as f64 * scale) as i32, (sy as f64 * scale) as i32));
        match self.window_index_at(pt.0, pt.1) {
            Some(t) if t == src => {
                // Im eigenen Fenster über der Seitenfläche losgelassen: an den Rand = Split (Windows-Snap).
                if src == 0 && tab_id != self.active {
                    if let Some(side) = self.snap_side(pt.0, pt.1) {
                        self.split = Some((tab_id, side.to_string()));
                        if let Some(t) = self.tabs.iter().find(|t| t.id == tab_id) {
                            let _ = t.webview.set_memory_usage_level(wry::MemoryUsageLevel::Normal);
                        }
                        self.layout();
                        self.push_tabs();
                    }
                }
            }
            Some(t) => self.merge_tab(tab_id, t),
            None => self.tear_off(elwt, tab_id, (pt.0 - 80, pt.1 - 12)),
        }
    }

    /// Split-Seite für einen Drop im Hauptfenster: nahe Rand (20%-Zone) der nächstgelegene.
    fn snap_side(&self, x: i32, y: i32) -> Option<&'static str> {
        let pos = self.window.outer_position().ok()?;
        let (w, h, scale) = self.size();
        snap_side_at(x - pos.x, y - pos.y, w as i32, h as i32, (CHROME_H * scale) as i32)
    }

    /// Position der Split-Trennlinie (Fenster-Pixel): (vertikal?, Koordinate).
    fn split_divider(&self) -> Option<(bool, f64)> {
        let (sec, side) = self.split.as_ref()?;
        if *sec == self.active || !self.tabs.iter().any(|t| t.id == *sec) {
            return None;
        }
        let (w, h, scale) = self.size();
        let bar = (CHROME_H * scale) as f64;
        let pos = self.split_pos.clamp(0.15, 0.85);
        match side.as_str() {
            "top" | "bottom" => Some((false, bar + (h as f64 - bar) * pos)),
            _ => Some((true, w as f64 * pos)),
        }
    }

    /// Maus bewegt: während des Ziehens die Trennlinie verschieben.
    fn split_cursor_moved(&mut self, x: f64, y: f64) {
        self.split_cursor = (x, y);
        // Hover an der Trennlinie: Akzent-Griff in beiden Flächen ein-/ausblenden.
        match self.split_divider() {
            Some((vertical, at)) => {
                let near = if vertical { (x - at).abs() <= 8.0 } else { (y - at).abs() <= 8.0 };
                if near != self.split_hover {
                    self.split_hover = near;
                    self.split_handle(near);
                }
            }
            None => {
                if self.split_hover {
                    self.hide_split_handles();
                }
            }
        }
        if !self.split_drag {
            return;
        }
        let (w, h, scale) = self.size();
        let bar = (CHROME_H * scale) as f64;
        let pos = match self.split.as_ref().map(|(_, s)| s.as_str()) {
            Some("top") | Some("bottom") => (y - bar) / (h as f64 - bar).max(1.0),
            _ => x / w.max(1) as f64,
        };
        self.split_pos = pos.clamp(0.15, 0.85);
        self.layout();
    }

    /// Maustaste gedrückt: nahe der Trennlinie beginnt das Ziehen (mit Maus-Capture).
    fn split_press(&mut self) {
        let Some((vertical, at)) = self.split_divider() else { return };
        let (x, y) = self.split_cursor;
        let near = if vertical { (x - at).abs() <= 8.0 } else { (y - at).abs() <= 8.0 };
        if near {
            self.split_drag = true;
            mouse_capture(&self.window, true);
        }
    }

    fn split_release(&mut self) {
        if self.split_drag {
            self.split_drag = false;
            mouse_capture(&self.window, false);
            // Verhältnis merken: beim nächsten Start steht die Trennlinie wieder dort.
            if let Some(o) = self.profile.as_object_mut() {
                let s = o.entry("settings").or_insert_with(|| serde_json::json!({}));
                if let Some(so) = s.as_object_mut() {
                    so.insert("splitpos".into(), serde_json::json!(format!("{:.4}", self.split_pos)));
                }
            }
            self.save_profile();
        }
    }

    /// Akzent-Griff an der Trennlinie in beiden Flächen ein-/ausblenden.
    fn split_handle(&mut self, on: bool) {
        let Some((sec, side)) = self.split.clone() else { return };
        if sec == self.active || !self.tabs.iter().any(|t| t.id == sec) {
            return;
        }
        // Seite des Griffs je Fläche: der Griff liegt immer an der Trennlinie.
        let (a_side, b_side) = match side.as_str() {
            "left" => ("left", "right"),
            "top" => ("top", "bottom"),
            "bottom" => ("bottom", "top"),
            _ => ("right", "left"),
        };
        let accent = self.accent.clone();
        for (id, s) in [(self.active, a_side), (sec, b_side)] {
            if let Some(t) = self.tabs.iter().find(|t| t.id == id) {
                let _ = t.webview.evaluate_script(&format!(
                    "window.__glasseaSplit && window.__glasseaSplit({}, {}, {});",
                    js_str(s),
                    on,
                    js_str(&accent)
                ));
            }
        }
    }

    fn hide_split_handles(&mut self) {
        for t in &self.tabs {
            let _ = t.webview.evaluate_script("window.__glasseaSplit && window.__glasseaSplit('left', false);");
        }
        self.split_hover = false;
    }

    /// Split beenden: Griffe ausblenden und State löschen.
    fn clear_split(&mut self) {
        if self.split.is_some() {
            self.hide_split_handles();
            self.split = None;
        }
    }

    /// Liegt die Fläche dieses Tabs am unteren Fensterrand? In Split-View oben/unten nur die untere.
    fn pane_at_window_bottom(&self, id: u64) -> bool {
        match &self.split {
            Some((sec, side)) if *sec != self.active && self.tabs.iter().any(|t| t.id == *sec) => match side.as_str() {
                "top" => id != *sec,   // aktiver Tab liegt unten
                "bottom" => id == *sec, // zweiter Tab liegt unten
                _ => true,             // links/rechts: beide Flächen reichen bis unten
            },
            _ => true,
        }
    }

    /// Lesezeichen-Shelf am unteren Rand öffnen (Leiste expandiert dafür).
    fn open_shelf(&mut self) {
        if self.uspace {
            return;
        }
        self.uspace = true;
        self.layout();
        self.raise_chrome();
        let list = serde_json::to_string(&self.bm.items).unwrap_or_else(|_| "[]".into());
        let _ = self.chrome.evaluate_script(&format!("profox.showShelf({list})"));
    }

    /// `tabdrop|tabtear|tabmerge` aus der Chrome-Leiste parsen.
    fn handle_tab_drop_cmd(&mut self, _elwt: &EventLoopWindowTarget<UserEvent>, cmd: &str, arg: &str) {
        let mut it = arg.split_whitespace();
        let Some(id) = it.next().and_then(|v| v.parse::<u64>().ok()) else { return };
        match cmd {
            "tabdrop" => {
                let sx = it.next().and_then(|v| v.parse().ok()).unwrap_or(0);
                let sy = it.next().and_then(|v| v.parse().ok()).unwrap_or(0);
                let _ = self.proxy.send_event(UserEvent::TabDrop(id, sx, sy));
            }
            "tabtear" => {
                // Koordinaten aus dnd.js: gleiche Auflösung wie tabdrop (Merge über anderem Fenster).
                let sx = it.next().and_then(|v| v.parse().ok());
                let sy = it.next().and_then(|v| v.parse().ok());
                match (sx, sy) {
                    (Some(sx), Some(sy)) => { let _ = self.proxy.send_event(UserEvent::TabDrop(id, sx, sy)); }
                    _ => {
                        let pt = cursor_pos().unwrap_or((200, 120));
                        let _ = self.proxy.send_event(UserEvent::TabDrop(id, pt.0 - 80, pt.1 - 12));
                    }
                }
            }
            "tabmerge" => {
                if let Some(wid) = it.next().and_then(|v| v.parse::<u64>().ok()) {
                    if let Some(t) = self.window_by_id(wid) {
                        self.merge_tab(id, t);
                    }
                }
            }
            _ => {}
        }
    }

    /// IPC der Chrome-Leiste eines Nebenfensters (Teilmenge der Haupt-Befehle).
    fn handle_chrome_at(
        &mut self,
        w: usize,
        msg: &str,
        cf: &mut ControlFlow,
        elwt: &EventLoopWindowTarget<UserEvent>,
    ) {
        if w == 0 || w > self.windows.len() {
            return;
        }
        let (cmd, arg) = msg.split_once(' ').unwrap_or((msg, ""));
        // Fenster-Befehle zuerst: sie brauchen nur das Window, keine Browser-Methoden.
        match cmd {
            "drag" | "min" | "maxtoggle" | "closewin" => {
                let win = &mut self.windows[w - 1];
                match cmd {
                    "drag" => start_window_drag(&win.window),
                    "min" => win.window.set_minimized(true),
                    "maxtoggle" => win.window.set_maximized(!win.window.is_maximized()),
                    _ => {}
                }
                if cmd == "closewin" {
                    self.close_window(w - 1);
                }
                return;
            }
            _ => {}
        }
        match cmd {
            "nav" => self.load_in(w, arg),
            "back" => self.eval_in(w, "history.back()"),
            "forward" => self.eval_in(w, "history.forward()"),
            "reload" => self.reload_in(w),
            "home" => self.home_in(w),
            "newtab" => self.new_tab_in(w),
            "suggestenter" => self.nav_text_in(w, arg),
            "activate" => {
                if let Ok(id) = arg.parse() {
                    self.activate_in(w, id);
                }
            }
            "close" => {
                if let Ok(id) = arg.parse() {
                    self.close_tab(id, cf);
                }
            }
            "closetab" => {
                let id = self.active_of(w);
                self.close_tab(id, cf);
            }
            "tabmove" => {
                let mut it = arg.split_whitespace();
                if let (Some(a), Some(i)) = (it.next(), it.next()) {
                    if let (Ok(a), Ok(i)) = (a.parse::<u64>(), i.parse::<usize>()) {
                        self.move_tab_in(w, a, i);
                    }
                }
            }
            "tabdrop" | "tabtear" | "tabmerge" => self.handle_tab_drop_cmd(elwt, cmd, arg),
            "focusurl" => self.focus_chrome_in(w),
            "fullscreen" => self.toggle_fullscreen_in(w),
            "bookmarktoggle" => self.toggle_bookmark_in(w),
            "barmenu" => {
                let win = &mut self.windows[w - 1];
                if !win.bar_menu {
                    win.bar_menu = true;
                    win.layout();
                }
            }
            "uspaceclose" => {
                let win = &mut self.windows[w - 1];
                if win.bar_menu || win.uspace {
                    win.bar_menu = false;
                    win.uspace = false;
                    win.layout();
                }
            }
            // commandcenter/peek/apps/Passwörter bleiben dem Hauptfenster vorbehalten.
            _ => {}
        }
    }

    fn activate(&mut self, id: u64) {
        if self.tabs.iter().any(|t| t.id == id) {
            // Split offen: den anderen Tab aktivieren tauscht die Rollen statt den Split zu schließen.
            // Den aktiven Tab erneut anklicken darf den Split nicht beenden.
            if id != self.active {
                if let Some((sec, side)) = self.split.take() {
                    self.hide_split_handles();
                    if id == sec {
                        let other = match side.as_str() {
                            "left" => "right",
                            "right" => "left",
                            "top" => "bottom",
                            _ => "top",
                        };
                        self.split = Some((self.active, other.to_string()));
                    }
                }
            }
            self.active = id;
            // Speicher: sichtbare Tabs (aktiv + Split) laufen auf Normal, alle anderen auf Low.
            for t in &self.tabs {
                let visible = t.id == id || self.split.as_ref().map(|(s, _)| *s == t.id).unwrap_or(false);
                let _ = t.webview.set_memory_usage_level(if visible {
                    wry::MemoryUsageLevel::Normal
                } else {
                    wry::MemoryUsageLevel::Low
                });
            }
            // Tab-Wechsel schließt ein offenes User Space (Daten wären sonst veraltet).
            self.close_user_space();
            self.layout();
            self.push_tabs();
            self.focus_active();
        }
    }

    fn active_load(&mut self, url: &str) {
        self.close_user_space();
        if url.starts_with("magnet:") {
            if self.torrents.add(url).is_some() {
                self.uspace_view = Some("downloads".into());
                self.show_user_space();
            }
            return;
        }
        if let Some(t) = self.tabs.iter_mut().find(|t| t.id == self.active) {
            // Normale Seiten brauchen eine deckende Fläche (Startseite war durchsichtig).
            // Sonst ist die Fläche schon deckend – kein zweiter COM-Aufruf pro Navigation.
            if t.is_start || t.internal.is_some() {
                let _ = t.webview.set_background_color(page_bg().0);
            }
            let _ = t.webview.load_url(url);
        }
    }

    fn active_eval(&mut self, js: &str) {
        if let Some(t) = self.tabs.iter_mut().find(|t| t.id == self.active) {
            let _ = t.webview.evaluate_script(js);
        }
    }

    fn focus_url(&self) {
        let _ = self.chrome.evaluate_script(
            "document.getElementById('url').focus(); document.getElementById('url').select();",
        );
    }

    fn update_suggestions(&mut self, text: &str) {
        let q = text.trim().to_lowercase();
        let raw = text.trim().to_string();
        self.suggest_query = raw.clone();
        self.web_sugg_gen += 1;
        let generation = self.web_sugg_gen;
        let mut out: Vec<(String, String, &'static str)> = vec![];
        // Jede Eingabe zählt als neue Generation: eine noch wartende Web-Suche wird verworfen.
        static WEB_SUGG_LATEST: AtomicU64 = AtomicU64::new(0);
        WEB_SUGG_LATEST.store(generation, Ordering::Relaxed);
        if !q.is_empty() {
            // Nur geliehene Kandidaten: kein Klon von Tabs, Lesezeichen und Verlauf pro Tastendruck.
            let mut cands: Vec<(&str, &str, &'static str)> =
                self.tabs.iter().map(|t| (t.title.as_str(), t.url.as_str(), "tab")).collect();
            flatten_bm_ref(&self.bm.items, &mut cands);
            cands.extend(self.history.iter().map(|(t, u)| (t.as_str(), u.as_str(), "history")));
            for (t, u, k) in cands {
                if out.len() >= 6 {
                    break;
                }
                if u.is_empty() || u == "about:blank" || out.iter().any(|o| o.1 == u) {
                    continue;
                }
                if t.to_lowercase().contains(&q) || u.to_lowercase().contains(&q) {
                    out.push((t.to_string(), u.to_string(), k));
                }
            }
            out.push((
                format!("Suche nach \"{raw}\""),
                format!("https://www.google.com/search?q={}", url_encode(&raw)),
                "search",
            ));
            // Echte Suchmaschinen-Vorschläge im Hintergrund (curl.exe, da die API kein CORS erlaubt).
            // Kurz warten und veraltete Anfragen verwerfen, statt pro Tastendruck einen Prozess zu starten.
            let proxy = self.proxy.clone();
            let query = raw.clone();
            std::thread::spawn(move || {
                std::thread::sleep(Duration::from_millis(150));
                if WEB_SUGG_LATEST.load(Ordering::Relaxed) != generation {
                    return;
                }
                let url = format!(
                    "https://suggestqueries.google.com/complete/search?client=firefox&q={}",
                    url_encode(&query)
                );
                let Ok(out) = crate::hidden(std::process::Command::new("curl.exe"))
                    .args(["-s", "--max-time", "3", &url])
                    .output()
                else {
                    return;
                };
                let Ok(v) = serde_json::from_slice::<serde_json::Value>(&out.stdout) else { return };
                let list: Vec<String> = v[1]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter_map(|x| x.as_str().map(String::from))
                    .collect();
                let _ = proxy.send_event(UserEvent::WebSuggest(generation, query, list));
            });
        }
        self.sugg = out;
        self.suggest_sel = -1;
        self.render_suggest();
    }

    fn apply_web_suggestions(&mut self, list: Vec<String>) {
        if self.sugg.is_empty() {
            return;
        }
        let mut added = 0;
        for s in list {
            if added >= 4 || self.sugg.len() >= 10 {
                break;
            }
            if s.is_empty()
                || self.sugg.iter().any(|e| e.0 == s || e.1.ends_with(&url_encode(&s)))
            {
                continue;
            }
            let entry = (
                s.clone(),
                format!("https://www.google.com/search?q={}", url_encode(&s)),
                "web",
            );
            let idx = self.sugg.iter().position(|e| e.2 == "search").unwrap_or(self.sugg.len());
            self.sugg.insert(idx, entry);
            added += 1;
        }
        if added > 0 {
            self.render_suggest();
        }
    }

    fn close_suggest(&mut self) {
        if self.sugg.is_empty() {
            return;
        }
        self.sugg.clear();
        self.suggest_sel = -1;
        self.render_suggest();
    }

    fn move_suggest(&mut self, delta: i32) {
        if self.sugg.is_empty() {
            return;
        }
        let n = self.sugg.len() as i32;
        self.suggest_sel = (self.suggest_sel + delta).clamp(-1, n - 1);
        self.render_suggest();
    }

    /// Zeichnet das Vorschlags-Dropdown als Overlay in der aktiven Seite (über allem).
    fn render_suggest(&self) {
        let Some(tab) = self.tabs.iter().find(|t| t.id == self.active) else { return };
        if self.sugg.is_empty() {
            let _ = tab.webview.evaluate_script("document.getElementById('__profox_sugg')?.remove()");
            return;
        }
        let list = self
            .sugg
            .iter()
            .map(|(t, u, k)| {
                format!("{{\"title\":{},\"url\":{},\"kind\":{}}}", js_str(t), js_str(u), js_str(k))
            })
            .collect::<Vec<_>>()
            .join(",");
        // Seite beginnt im Fenstermodus unter der Leiste -> Dropdown an deren Unterkante (0 im Seiten-Viewport),
        // nur im Fullscreen läuft die Seite full-bleed und braucht den Leisten-Offset.
        let top = if self.window.fullscreen().is_some() { CHROME_H } else { 0.0 };
        let js = format!(
            r#"
(() => {{
  const id = '__profox_sugg';
  const old = document.getElementById(id);
  const fresh = !old;
  if (old) old.remove();
  const list = [{list}], sel = {sel}, ACCENT = {accent};
  const light = matchMedia('(prefers-color-scheme: light)').matches;
  const C = light
    ? {{ bg: 'rgba(249,249,249,.97)', fg: 'rgba(0,0,0,.8956)', stroke: 'rgba(0,0,0,.06)', sub: 'rgba(0,0,0,.62)', hover: 'rgba(0,0,0,.0373)' }}
    : {{ bg: 'rgba(32,31,39,.97)', fg: '#fff', stroke: 'rgba(255,255,255,.08)', sub: 'rgba(255,255,255,.544)', hover: 'rgba(255,255,255,.06)' }};
  const SEARCH = '<svg style="width:15px;height:15px;stroke:currentColor;fill:none;stroke-width:2;stroke-linecap:round;stroke-linejoin:round" viewBox="0 0 24 24"><circle cx="11" cy="11" r="8"/><path d="m21 21-4.3-4.3"/></svg>';
  const box = document.createElement('div');
  box.id = id;
  box.setAttribute('role', 'listbox');
    Object.assign(box.style, {{ position: 'fixed', top: '{top}px', left: '{left}px', width: '{width}px',
    zIndex: '2147483647', background: C.bg, color: C.fg, border: '1px solid ' + C.stroke,
    borderTop: 'none', borderRadius: '0 0 10px 10px', boxShadow: '0 16px 40px rgba(0,0,0,.45)',
    padding: '4px', overflow: 'hidden',
    backdropFilter: 'blur(24px) saturate(1.3)',
    font: '13px "Montserrat","Segoe UI",system-ui,sans-serif' }});
  if (fresh) {{
    box.style.opacity = '0';
    box.style.transform = 'translateY(-6px)';
    box.style.transition = 'opacity .14s ease, transform .14s ease';
  }}
  list.forEach((s, i) => {{
    const r = document.createElement('div');
    r.setAttribute('role', 'option');
    r.setAttribute('aria-selected', i === sel ? 'true' : 'false');
    Object.assign(r.style, {{ display: 'flex', alignItems: 'center', gap: '9px',
      padding: '7px 10px', borderRadius: '4px', overflow: 'hidden', cursor: 'default',
      background: i === sel ? C.hover : 'transparent',
      boxShadow: i === sel ? 'inset 2px 0 0 ' + ACCENT : 'none',
      transition: 'background .1s ease, opacity .12s ease, transform .12s ease' }});
    if (fresh) {{
      r.style.opacity = '0';
      r.style.transform = 'translateY(-3px)';
      requestAnimationFrame(() => setTimeout(() => {{
        r.style.opacity = '1';
        r.style.transform = 'none';
      }}, i * 18));
    }}
    const icon = document.createElement('div');
    Object.assign(icon.style, {{ width: '15px', height: '15px', flex: 'none', display: 'flex',
      alignItems: 'center', justifyContent: 'center' }});
    if (s.kind === 'search' || s.kind === 'web') {{
      icon.style.color = ACCENT;
      icon.innerHTML = SEARCH;
    }} else {{
      const img = document.createElement('img');
      Object.assign(img.style, {{ width: '15px', height: '15px', borderRadius: '3px', display: 'block' }});
      let hue = 0;
      for (const ch of s.title) hue = (hue * 31 + ch.charCodeAt(0)) % 360;
      const dot = document.createElement('div');
      Object.assign(dot.style, {{ width: '15px', height: '15px', borderRadius: '50%', display: 'none',
        background: 'hsl(' + hue + ' 80% 68%)', fontSize: '9px', color: '#000', fontWeight: '700',
        alignItems: 'center', justifyContent: 'center' }});
      dot.textContent = (s.title || '?').charAt(0).toUpperCase();
      img.onerror = () => {{ img.remove(); dot.style.display = 'flex'; }};
      let host = '';
      try {{ host = new URL(s.url).hostname; }} catch (err) {{}}
      if (host) img.src = 'https://' + host + '/favicon.ico'; else img.onerror();
      icon.append(img, dot);
    }}
    const mid = document.createElement('div');
    Object.assign(mid.style, {{ display: 'flex', flexDirection: 'column', gap: '1px',
      overflow: 'hidden', flex: '1' }});
    const t = document.createElement('div');
    Object.assign(t.style, {{ whiteSpace: 'nowrap', overflow: 'hidden', textOverflow: 'ellipsis' }});
    t.textContent = s.title;
    const u = document.createElement('div');
    Object.assign(u.style, {{ fontSize: '10.5px', color: C.sub, whiteSpace: 'nowrap',
      overflow: 'hidden', textOverflow: 'ellipsis' }});
    u.textContent = s.url;
    mid.append(t, u);
    r.append(icon, mid);
    r.onmouseenter = () => {{ if (i !== sel) r.style.background = C.hover; }};
    r.onmouseleave = () => {{ if (i !== sel) r.style.background = 'transparent'; }};
    r.onmousedown = (ev) => {{ ev.preventDefault();
      window.ipc && window.ipc.postMessage('suggestnav ' + i); }};
    box.append(r);
  }});
  (document.body || document.documentElement).appendChild(box);
  if (fresh) requestAnimationFrame(() => {{ box.style.opacity = '1'; box.style.transform = 'none'; }});
}})();
"#,
            sel = self.suggest_sel,
            accent = js_str(&self.accent),
            top = top,
            left = self.suggest_geom.0,
            width = self.suggest_geom.1
        );
        let _ = tab.webview.evaluate_script(&js);
    }

    fn creds_for_active(&self) -> Vec<&credentials::Login> {
        let Some(tab) = self.tabs.iter().find(|t| t.id == self.active) else { return vec![] };
        let origin = origin_of(&tab.url);
        // Ohne echten Origin (about:blank, Startseite) keine Logins anbieten.
        if origin.is_empty() {
            return vec![];
        }
        self.creds.iter().filter(|c| origin_of(&c.origin) == origin).collect()
    }

    fn show_user_space(&mut self) {
        let tabs: Vec<serde_json::Value> = self
            .tabs
            .iter()
            .map(|t| {
                serde_json::json!({
                    "id": t.id,
                    "title": t.title,
                    "url": t.url,
                    "favicon": t.favicon,
                    "gid": t.group,
                    "active": t.id == self.active,
                })
            })
            .collect();
        let groups: Vec<serde_json::Value> = self
            .groups
            .iter()
            .map(|g| serde_json::json!({"id": g.id, "name": g.name, "color": g.color, "collapsed": g.collapsed}))
            .collect();
        // Passwort-Metadaten (Origins, Benutzer) nur nach PIN-Entsperrung wie die Passwörter selbst.
        let unlocked = self.creds_unlocked();
        let users: Vec<String> = if unlocked {
            self.creds_for_active().iter().map(|c| c.user.clone()).collect()
        } else {
            vec![]
        };
        let all_creds: Vec<serde_json::Value> = if unlocked {
            self.creds
                .iter()
                .map(|c| serde_json::json!({"origin": c.origin, "user": c.user}))
                .collect()
        } else {
            vec![]
        };
        let downloads: serde_json::Value = serde_json::from_str(&self.downloads.lock().unwrap().json())
            .unwrap_or_else(|_| serde_json::json!([]));
        let torrents: serde_json::Value = serde_json::from_str(&self.torrents.json())
            .unwrap_or_else(|_| serde_json::json!([]));
        let history: Vec<&(String, String)> = self.history.iter().take(HISTORY_PUSH).collect();
        let backup = self.cred_path.with_extension("dat.bak").exists();
        // View bleibt stehen: ein asynchroner Re-Render darf die offene Sub-View nicht schließen.
        let view = self.uspace_view.clone().unwrap_or_default();
        let (sha, date) = (
            option_env!("GLASSEA_BUILD_SHA").unwrap_or(""),
            option_env!("GLASSEA_BUILD_DATE").unwrap_or(""),
        );
        let channel = if cfg!(debug_assertions) { "dev" } else { "stable" };
        let build = serde_json::json!({ "sha": sha, "date": date, "channel": channel });
        let data = serde_json::json!({
            "tabs": tabs,
            "groups": groups,
            "downloads": downloads,
            "torrents": torrents,
            "torrentProxy": self.torrents.proxy(),
            "users": users,
            "bookmarks": &self.bm.items,
            "history": history,
            "historyTotal": self.history.len(),
            "apps": &self.pwa.apps,
            "accent": self.accent,
            "user": std::env::var("USERNAME").unwrap_or_default(),
            "profile": &self.profile,
            "dataDir": data_dir().display().to_string(),
            "version": env!("CARGO_PKG_VERSION"),
            "update": {
                "latest": self.update.latest,
                "ready": self.update.ready,
                "error": self.update.error,
                "notes": self.update.notes,
                "dev": cfg!(debug_assertions),
            },
            "extensions": &self.extensions,
            "allCreds": all_creds,
            // true = Passwort-Metadaten sind ausgeblendet, bis die PIN-Entsperrung gilt.
            "credsLocked": !unlocked,
            "pinSet": credentials::pin_is_set(&self.pin_path()),
            "backup": backup,
            // Importierbare Browser: id = Index in der gecachten Liste (stabil zwischen Render und Klick).
            "importBrowsers": self
                .import_browsers
                .iter()
                .enumerate()
                .map(|(i, (name, _))| serde_json::json!({ "id": i, "label": name }))
                .collect::<Vec<_>>(),
            "startCfg": &self.start_cfg,
            "changelog": updater::CHANGELOG,
            "build": build,
            "view": view,
            // Höhe der Leiste in CSS-px: das Panel beginnt darunter, die Leiste bleibt bedienbar.
            "barH": CHROME_H,
        });
        self.uspace = true;
        self.layout();
        self.raise_chrome();
        // Panel lebt in der Chrome-Webview -> unabhängig von CSP/Frames/Seiten-JS.
        let _ = self.chrome.focus();
        let _ = self.chrome.evaluate_script(&format!("profox.showUserSpace({data})"));
    }

    fn close_user_space(&mut self) {
        // Sub-View endet mit dem Panel (Schließen/Navigation); Re-Renders behalten sie dagegen bei.
        self.uspace_view = None;
        if !self.uspace {
            return;
        }
        self.uspace = false;
        self.layout();
        let _ = self.chrome.evaluate_script("profox.hideUserSpace(); profox.hideShelf();");
        self.focus_active();
    }

    fn show_creds(&mut self) {
        if self.cred_gate(CredAction::Panel) {
            self.show_creds_now();
        }
    }

    fn show_creds_now(&mut self) {
        let users = self
            .creds_for_active()
            .iter()
            .map(|c| js_str(&c.user))
            .collect::<Vec<_>>()
            .join(",");
        let host = self
            .tabs
            .iter()
            .find(|t| t.id == self.active)
            .and_then(|t| origin_of(&t.url).split("://").nth(1).map(str::to_string))
            .unwrap_or_default();
        // Leiste kurz expandieren: das Popover liegt unterhalb der 76-px-Leiste und
        // würde sonst abgeschnitten. Schließen kollabiert über "uspaceclose".
        if !self.uspace {
            self.bar_menu = true;
            self.layout();
            self.raise_chrome();
        }
        // Panel lebt in der Chrome-Webview: die Seite sieht nur, dass ein Klick kam.
        let _ = self.chrome.evaluate_script(&format!(
            "profox.showCreds([{users}], {});",
            js_str(&host)
        ));
    }

    /// Passwörter entsperrt? Pin-Gate für Aktionen und für den Payload.
    fn creds_unlocked(&self) -> bool {
        self.cred_unlock.map(|t| t.elapsed().as_secs() < CRED_UNLOCK_SECS).unwrap_or(false)
    }

    /// PIN-Gate: true, wenn entsperrt; sonst PIN abfragen und die Aktion nach
    /// erfolgreicher Eingabe ausführen (cred_unlocked).
    fn cred_gate(&mut self, action: CredAction) -> bool {
        if self.creds_unlocked() {
            return true;
        }
        if self.cred_pending.is_some() || self.pin_busy {
            return false; // nur eine Abfrage gleichzeitig
        }
        self.cred_pending = Some(action);
        self.show_pin_prompt();
        false
    }

    fn pin_path(&self) -> PathBuf {
        self.cred_path.with_file_name("pin.dat")
    }

    fn show_pin_prompt(&mut self) {
        // Leiste expandieren: das PIN-Fenster rendert in der Chrome-Webview über der Seite.
        if !self.uspace {
            self.bar_menu = true;
            self.layout();
            self.raise_chrome();
        }
        let set = !credentials::pin_is_set(&self.pin_path());
        let _ = self.chrome.focus();
        let _ = self.chrome.evaluate_script(&format!("profox.showPinPrompt({set});"));
    }

    fn cred_unlocked(&mut self) {
        self.cred_unlock = Some(Instant::now());
        let _ = self.chrome.evaluate_script("profox.hidePinPrompt();");
        if let Some(a) = self.cred_pending.take() {
            self.run_cred_action(a);
        }
    }

    fn cred_fill(&mut self, i: usize) {
        if self.cred_gate(CredAction::Fill(i)) {
            self.fill_cred(i);
        }
    }

    /// Führt die Aktion aus, die auf die Entsperrung gewartet hat.
    fn run_cred_action(&mut self, a: CredAction) {
        match a {
            CredAction::Panel => self.show_creds_now(),
            CredAction::OpenView => {
                self.uspace_view = Some("credentials".into());
                self.show_user_space();
            }
            CredAction::Page => {
                // Passwort-Seite als interne Webview ohne Extensions.
                let html = self.creds_page_html();
                self.new_tab_html_ext(html, false, false);
            }
            CredAction::Fill(i) => self.fill_cred(i),
            CredAction::Reveal(i) => self.cred_reveal(i),
            CredAction::Copy(i) => {
                // Passwort nur in die vertrauenswürdige Leisten-Webview geben, nie in die Seite.
                if let Some(c) = self.creds.get(i) {
                    let _ = self.chrome.evaluate_script(&format!("profox.copyText({});", js_str(&c.pass)));
                }
            }
            CredAction::Import(root) => {
                // Datei-I/O + DPAPI + AES im Thread; das Ergebnis kommt als UserEvent zurück.
                let proxy = self.proxy.clone();
                std::thread::spawn(move || {
                    let _ = proxy.send_event(UserEvent::CredImport(credentials::import_chromium(&root)));
                });
            }
            CredAction::Csv(text) => {
                let proxy = self.proxy.clone();
                std::thread::spawn(move || {
                    let _ = proxy.send_event(UserEvent::CredImport(credentials::import_csv(&text)));
                });
            }
        }
    }

    fn cred_reveal(&mut self, i: usize) {
        // Passwort nur auf Klick und nur an die Leisten-Webview schicken.
        if let Some(c) = self.creds.get(i) {
            let _ = self.chrome.evaluate_script(&format!(
                "profox.setCredPass({}, {});",
                i,
                js_str(&c.pass)
            ));
        }
    }

    /// Nutzer-Meldungen: unten rechts im ganzen Fenster – im offenen User Space in der
    /// Leiste, sonst direkt in der aktiven Seite (eigene Toast-Ebene).
    fn toast(&mut self, kind: &str, title: &str, text: &str) {
        let js = format!(
            "window.__profoxToast({}, {}, {});",
            js_str(kind), js_str(title), js_str(text)
        );
        if self.uspace {
            let _ = self.chrome.evaluate_script(&js);
        } else {
            self.active_eval(&js);
        }
    }

    fn cred_notice(&mut self, text: &str) {
        self.toast("key", "Passwörter", text);
    }

    /// Ergebnis der Hintergrund-Update-Prüfung: Toast + User-Space-Karte aktualisieren.
    fn save_profile(&self) {
        let _ = std::fs::write(
            data_dir().join("profile.json"),
            serde_json::to_string_pretty(&self.profile).unwrap_or_default(),
        );
    }

    /// Lädt eine Store-Extension im Thread; das Ergebnis kommt als `UserEvent::ExtDone`.
    fn spawn_ext_install(&self, id: String) {
        let proxy = self.proxy.clone();
        std::thread::spawn(move || {
            let _ = proxy.send_event(UserEvent::ExtDone(ext_install(&id)));
        });
    }

    /// Importiert Firefox-Daten (Lesezeichen, Verlauf, Passwörter) im Hintergrund – nur auf Wunsch.
    fn spawn_firefox_import(&self) {
        let proxy = self.proxy.clone();
        let bm_path = self.bm_path.clone();
        let cred_path = self.cred_path.clone();
        let bm_needs_import = !bm_path.exists();
        std::thread::spawn(move || {
            let profile = firefox::profile_dir();
            let ff = profile.as_deref().and_then(firefox::import);
            let bm = if bm_needs_import {
                profile.as_deref().map(|p| {
                    let mut s = bookmarks::Store::default();
                    s.from_firefox(firefox::import_tree(p));
                    s.save(&bm_path);
                    s
                })
            } else {
                None
            };
            let mut note = String::new();
            let mut store_ok = true;
            let mut creds = match credentials::load_store(&cred_path) {
                Ok(c) => c,
                Err(e) => {
                    // Nie mit leerem Store weiterarbeiten: der nächste Save würde alles überschreiben.
                    store_ok = false;
                    note = format!("Passwort-Store nicht lesbar ({e}) - Import und Speichern übersprungen.");
                    vec![]
                }
            };
            if store_ok {
                if let Some(p) = profile.as_deref() {
                    match credentials::import_firefox(p) {
                        Ok(imported) => {
                            let n = imported.len();
                            credentials::merge(&mut creds, imported);
                            credentials::save_store(&cred_path, &creds);
                            note = format!(
                                "{n} Passwörter aus Firefox übernommen - User Space (Ctrl+K) oder Ctrl+Shift+P zum Ausfüllen."
                            );
                        }
                        Err(e) => note = format!("Passwort-Import: {e}"),
                    }
                }
            }
            let _ = proxy.send_event(UserEvent::FirefoxImport(ff, creds, note, bm));
        });
    }

    /// Trägt Glassea als Browser in der Registry ein und öffnet die Windows-Standardapps.
    /// Windows erlaubt das Setzen des Standards seit Win10 nur noch über die Einstellungen-App.
    fn register_as_browser(&mut self) {
        let Ok(exe) = std::env::current_exe() else { return };
        let exe = exe.display().to_string();
        let cmd = format!("\"{exe}\" \"%1\"");
        let add = |key: &str, name: Option<&str>, value: &str| {
            let mut args: Vec<String> = vec!["add".into(), key.into()];
            match name {
                Some(n) => args.extend(["/v".into(), n.into()]),
                None => args.push("/ve".into()),
            }
            args.extend(["/t".into(), "REG_SZ".into(), "/d".into(), value.into(), "/f".into()]);
            let _ = crate::hidden(std::process::Command::new("reg")).args(&args).output();
        };
        add(r"HKCU\Software\Classes\Glassea", None, "Glassea HTML");
        add(r"HKCU\Software\Classes\Glassea\shell\open\command", None, &cmd);
        add(r"HKCU\Software\Classes\Glassea\DefaultIcon", None, &format!("{exe},0"));
        add(r"HKCU\Software\Classes\Glassea\Application", Some("ApplicationName"), "Glassea");
        add(r"HKCU\Software\Classes\Glassea\Application", Some("ApplicationIcon"), &format!("{exe},0"));
        let cap = r"HKCU\Software\Glassea\Capabilities";
        add(cap, Some("ApplicationName"), "Glassea");
        add(cap, Some("ApplicationIcon"), &format!("{exe},0"));
        add(&format!(r"{cap}\URLAssociations"), Some("http"), "Glassea");
        add(&format!(r"{cap}\URLAssociations"), Some("https"), "Glassea");
        add(r"HKCU\Software\RegisteredApplications", Some("Glassea"), r"Software\Glassea\Capabilities");
        let _ = crate::hidden(std::process::Command::new("cmd"))
            .args(["/C", "start", "ms-settings:defaultapps"])
            .spawn();
        self.toast("info", "Standardbrowser", "In den Windows-Einstellungen Glassea auswählen");
    }

    fn update_result(&mut self, res: Result<(String, String), String>) {
        let manual = std::mem::take(&mut self.update_manual);
        match res {
            Ok((v, notes)) => {
                let dev = cfg!(debug_assertions);
                self.update = updater::State { latest: v.clone(), ready: true, error: String::new(), notes };
                self.toast(
                    "download",
                    if dev { "Update verfügbar" } else { "Update bereit" },
                    &format!("v{v}{}", if dev { " – Dev-Build: keine Installation" } else { " – wird beim Beenden installiert" }),
                );
                if self.uspace {
                    self.show_user_space();
                }
            }
            Err(e) if !e.is_empty() => {
                self.update = updater::State { latest: String::new(), ready: false, error: e, notes: String::new() };
                if self.uspace {
                    self.show_user_space();
                }
            }
            Err(_) => {
                // alles aktuell
                if manual {
                    self.toast("info", "Update", "Keine neue Version – aktuell");
                }
            }
        }
    }

    fn cred_after_change(&mut self) {
        credentials::save_store(&self.cred_path, &self.creds);
        // Import läuft im Thread: Panel nicht aufreißen, wenn der Nutzer es schon geschlossen hat.
        if self.uspace {
            self.uspace_view = Some("credentials".into());
            self.show_user_space();
        }
    }

    fn cred_import_done(&mut self, r: Result<Vec<credentials::Login>, String>) {
        match r {
            Ok(v) => {
                let n = v.len();
                credentials::merge(&mut self.creds, v);
                self.cred_notice(&format!("{n} Passwörter übernommen"));
                self.cred_after_change();
            }
            Err(e) => self.cred_notice(&e),
        }
    }

    /// Globaler Store-Index des n-ten Logins für die aktive Origin.
    /// Menü/Popover listen nur die passenden Einträge, adressieren aber den Store.
    fn cred_global_index(&self, local: usize) -> Option<usize> {
        let tab = self.tabs.iter().find(|t| t.id == self.active)?;
        let origin = origin_of(&tab.url);
        if origin.is_empty() {
            return None;
        }
        self.creds
            .iter()
            .enumerate()
            .filter(|(_, c)| origin_of(&c.origin) == origin)
            .nth(local)
            .map(|(i, _)| i)
    }

    fn fill_cred(&self, i: usize) {
        let Some(login) = self.creds.get(i) else { return };
        let (user, pass) = (js_str(&login.user), js_str(&login.pass));
        let js = format!(
            r#"
(() => {{
  window.__profoxNoProbe = true; // kein erneutes Autofill-Angebot direkt nach dem Füllen
  if (window.__profoxMenuCleanup) {{ window.__profoxMenuCleanup(); window.__profoxMenuCleanup = null; }}
  document.getElementById('__profox_logins')?.remove();
  const set = (el, v) => {{
    const d = Object.getOwnPropertyDescriptor(el.constructor.prototype, 'value');
    (d && d.set ? d.set : (x => el.value = x)).call(el, v);
    el.dispatchEvent(new Event('input', {{ bubbles: true }}));
    el.dispatchEvent(new Event('change', {{ bubbles: true }}));
  }};
  // Feld, das das Autofill-Menü geöffnet hat; sonst erstes sichtbares Passwortfeld.
  const cand = window.__profoxPwEl;
  const pw = (cand && cand.isConnected && cand.getClientRects().length)
    ? cand
    : [...document.querySelectorAll('input[type=password]')].find((e) => e.getClientRects().length > 0);
  if (!pw) return;
  set(pw, {pass});
  const scope = pw.form || document;
  const all = [...scope.querySelectorAll('input')];
  const user = all.slice(0, all.indexOf(pw)).reverse()
    .find(i => /^(text|email|tel|)$/i.test(i.type) && i.getClientRects().length > 0);
  if (user) set(user, {user});
}})();
"#
        );
        if let Some(t) = self.tabs.iter().find(|t| t.id == self.active) {
            let _ = t.webview.evaluate_script(&js);
        }
    }

    /// Autofill-Menü direkt über/unter dem fokussierten Passwortfeld in der Seite.
    /// Es zeigt nur Benutzernamen - Passwörter bleiben aus dem Seiten-DOM, bis
    /// der Nutzer einen Eintrag wählt (dann füllt die Shell per fill_cred).
    fn render_login_menu(&self) {
        let Some(tab) = self.tabs.iter().find(|t| t.id == self.active) else { return };
        let origin = origin_of(&tab.url);
        if origin.is_empty() {
            return;
        }
        let items = self
            .creds
            .iter()
            .enumerate()
            .filter(|(_, c)| origin_of(&c.origin) == origin)
            .map(|(i, c)| format!("{{\"i\":{i},\"u\":{}}}", js_str(&c.user)))
            .collect::<Vec<_>>();
        if items.is_empty() {
            return;
        }
        let js = format!(
            r#"
(() => {{
  const id = '__profox_logins';
  if (window.__profoxMenuCleanup) {{ window.__profoxMenuCleanup(); window.__profoxMenuCleanup = null; }}
  document.getElementById(id)?.remove();
  const items = [{items}];
  const field = window.__profoxPwEl;
  if (!field || !field.isConnected) return;
  field.setAttribute('aria-expanded', 'true');
  field.setAttribute('aria-haspopup', 'listbox');
  field.setAttribute('aria-controls', id);
  const r = field.getBoundingClientRect();
  const light = matchMedia('(prefers-color-scheme: light)').matches;
  const C = light
    ? {{ bg: 'rgba(249,249,249,.98)', fg: 'rgba(0,0,0,.8956)', stroke: 'rgba(0,0,0,.08)', sub: 'rgba(0,0,0,.62)', hover: 'rgba(0,0,0,.06)' }}
    : {{ bg: 'rgba(32,31,39,.98)', fg: '#fff', stroke: 'rgba(255,255,255,.08)', sub: 'rgba(255,255,255,.544)', hover: 'rgba(255,255,255,.07)' }};
  const ACCENT = {accent};
  const width = Math.min(Math.max(r.width, 260), innerWidth - 16);
  const box = document.createElement('div');
  box.id = id;
  box.setAttribute('role', 'listbox');
  box.setAttribute('aria-label', 'Gespeicherte Logins');
  Object.assign(box.style, {{ position: 'fixed', left: Math.max(8, Math.min(r.left, innerWidth - width - 8)) + 'px',
    width: width + 'px', top: (r.bottom + 6) + 'px', zIndex: '2147483647',
    maxHeight: (innerHeight - 16) + 'px', overflowY: 'auto', background: C.bg, color: C.fg,
    border: '1px solid ' + C.stroke, borderRadius: '10px', boxShadow: '0 12px 32px rgba(0,0,0,.45)',
    padding: '4px', backdropFilter: 'blur(24px) saturate(1.3)',
    font: '13px "Montserrat","Segoe UI",system-ui,sans-serif' }});
  const head = document.createElement('div');
  head.textContent = 'Gespeicherte Logins';
  Object.assign(head.style, {{ padding: '5px 9px 6px', fontSize: '11px', color: C.sub,
    textTransform: 'uppercase', letterSpacing: '.6px' }});
  box.append(head);
  const KEY = '<svg style="width:14px;height:14px;stroke:currentColor;fill:none;stroke-width:2;stroke-linecap:round;stroke-linejoin:round" viewBox="0 0 24 24"><circle cx="7.5" cy="15.5" r="5.5"/><path d="m21 2-9.6 9.6"/><path d="m15.5 7.5 3 3L22 7l-3-3"/></svg>';
  const rows = [];
  let sel = -1;
  const paint = () => {{
    rows.forEach((row, i) => {{
      row.style.background = i === sel ? C.hover : 'transparent';
      row.style.boxShadow = i === sel ? 'inset 2px 0 0 ' + ACCENT : 'none';
      row.setAttribute('aria-selected', i === sel ? 'true' : 'false');
    }});
    if (sel >= 0) field.setAttribute('aria-activedescendant', rows[sel].id);
    else field.removeAttribute('aria-activedescendant');
  }};
  items.forEach((it, i) => {{
    const row = document.createElement('div');
    row.id = id + '-' + i;
    row.setAttribute('role', 'option');
    row.setAttribute('aria-selected', 'false');
    Object.assign(row.style, {{ display: 'flex', alignItems: 'center', gap: '9px', padding: '8px 9px',
      borderRadius: '6px', cursor: 'default' }});
    const key = document.createElement('span');
    Object.assign(key.style, {{ display: 'grid', color: ACCENT, flex: 'none' }});
    key.innerHTML = KEY;
    const u = document.createElement('div');
    u.textContent = it.u || '(ohne Benutzername)';
    Object.assign(u.style, {{ flex: '1', overflow: 'hidden', whiteSpace: 'nowrap', textOverflow: 'ellipsis' }});
    const dots = document.createElement('div');
    dots.textContent = '\u2022'.repeat(8);
    dots.style.color = C.sub;
    row.append(key, u, dots);
    row.onmouseenter = () => {{ sel = rows.indexOf(row); paint(); }};
    row.onmousedown = (e) => {{ e.preventDefault(); pick(it.i); }};
    rows.push(row);
    box.append(row);
  }});
  (document.body || document.documentElement).append(box);
  // Über dem Feld öffnen, wenn dort Platz ist (wie gewünscht), sonst darunter.
  const h = box.getBoundingClientRect().height;
  box.style.top = Math.max(8, Math.min(r.top > h + 8 ? r.top - h - 6 : r.bottom + 6, innerHeight - h - 8)) + 'px';
  const close = () => {{
    if (window.__profoxMenuCleanup) {{ window.__profoxMenuCleanup(); window.__profoxMenuCleanup = null; }}
    box.remove();
    field.setAttribute('aria-expanded', 'false');
    field.removeAttribute('aria-activedescendant');
  }};
  const pick = (i) => {{ close(); window.ipc && window.ipc.postMessage('credlogin ' + i); }};
  const onKey = (e) => {{
    if (e.key === 'ArrowDown' || e.key === 'ArrowUp') {{
      e.preventDefault(); e.stopPropagation();
      sel = sel < 0
        ? (e.key === 'ArrowDown' ? 0 : rows.length - 1)
        : (sel + (e.key === 'ArrowDown' ? 1 : -1) + rows.length) % rows.length;
      paint(); rows[sel].scrollIntoView({{ block: 'nearest' }});
    }} else if (e.key === 'Enter' && sel >= 0) {{
      e.preventDefault(); e.stopPropagation(); pick(items[sel].i);
    }} else if (e.key === 'Escape') {{
      close();
    }}
  }};
  const onDown = (e) => {{ if (!box.contains(e.target)) close(); }};
  const onScroll = () => close();
  document.addEventListener('keydown', onKey, true);
  document.addEventListener('mousedown', onDown, true);
  document.addEventListener('scroll', onScroll, true);
  window.__profoxMenuCleanup = () => {{
    document.removeEventListener('keydown', onKey, true);
    document.removeEventListener('mousedown', onDown, true);
    document.removeEventListener('scroll', onScroll, true);
  }};
}})();
"#,
            items = items.join(","),
            accent = js_str(&self.accent),
        );
        let _ = tab.webview.evaluate_script(&js);
    }

    fn handle_chrome(
        &mut self,
        msg: &str,
        cf: &mut ControlFlow,
        elwt: &EventLoopWindowTarget<UserEvent>,
    ) {
        let (cmd, arg) = msg.split_once(' ').unwrap_or((msg, ""));
        match cmd {
            "drag" => start_window_drag(&self.window),
            "min" => self.window.set_minimized(true),
            "maxtoggle" => self.window.set_maximized(!self.window.is_maximized()),
            "closewin" => *cf = ControlFlow::Exit,
            "updateinstall" => {
                // Kopieren + Neustart im Thread (Platten-I/O); Beenden erst nach dem Ergebnis.
                let proxy = self.proxy.clone();
                let dir = data_dir();
                std::thread::spawn(move || {
                    let _ = proxy.send_event(UserEvent::UpdateInstalled(updater::apply_now(&dir).is_ok()));
                });
            }
            "nav" => {
                self.close_suggest();
                self.active_load(arg);
            }
            "suggestgeom" => {
                let mut it = arg.split_whitespace();
                if let (Some(l), Some(w)) = (it.next(), it.next()) {
                    if let (Ok(l), Ok(w)) = (l.parse(), w.parse()) {
                        self.suggest_geom = (l, w);
                    }
                }
            }
            "suggest" => self.update_suggestions(arg),
            "suggestclose" => self.close_suggest(),
            "suggestdown" => self.move_suggest(1),
            "suggestup" => self.move_suggest(-1),
            "suggestenter" => {
                let picked = if self.suggest_sel >= 0 {
                    self.sugg.get(self.suggest_sel as usize).map(|s| s.1.clone())
                } else {
                    None
                };
                self.close_suggest();
                if let Some(u) = picked {
                    self.active_load(&u);
                } else {
                    let v = arg.trim();
                    if !v.is_empty() {
                        let target = if v.starts_with("magnet:") {
                            v.to_string()
                        } else if v.contains("://") || v.starts_with("file:") {
                            v.to_string()
                        } else if v.contains('.') && !v.contains(' ') {
                            format!("https://{v}")
                        } else {
                            format!("https://www.google.com/search?q={}", url_encode(v))
                        };
                        self.active_load(&target);
                    }
                }
            }
            "suggestnav" => {
                if let Ok(i) = arg.parse::<usize>() {
                    if let Some(url) = self.sugg.get(i).map(|s| s.1.clone()) {
                        self.close_suggest();
                        self.active_load(&url);
                    }
                }
            }
            "back" => self.active_eval("history.back()"),
            "forward" => self.active_eval("history.forward()"),
            "reload" => self.reload_active(),
            "home" => self.show_start(),
            "fullscreen" => self.toggle_fullscreen(),
            "newtab" => self.new_tab(),
            "activate" => {
                if let Ok(id) = arg.parse() {
                    self.activate(id);
                }
            }
            "close" => {
                if let Ok(id) = arg.parse() {
                    self.close_tab(id, cf);
                }
            }
            "closetab" => {
                let id = self.active;
                self.close_tab(id, cf);
            }
            // Stern in der Leiste: gleiches Verhalten wie im Kontextmenü der Seite.
            "bookmarktoggle" => self.toggle_bookmark(),
            "tabmove" => {
                let mut it = arg.split_whitespace();
                if let (Some(a), Some(i)) = (it.next(), it.next()) {
                    if let (Ok(a), Ok(i)) = (a.parse::<u64>(), i.parse::<usize>()) {
                        if let Some(pos) = self.tabs.iter().position(|t| t.id == a) {
                            let tab = self.tabs.remove(pos);
                            let i = i.min(self.tabs.len());
                            self.tabs.insert(i, tab);
                            self.push_tabs();
                        }
                    }
                }
            }
            "tabdrop" | "tabtear" | "tabmerge" => self.handle_tab_drop_cmd(elwt, cmd, arg),
            "tabgroup" => {
                let mut it = arg.split_whitespace();
                if let (Some(a), Some(b)) = (it.next(), it.next()) {
                    if let (Ok(a), Ok(b)) = (a.parse::<u64>(), b.parse::<u64>()) {
                        // Ziel-Gruppe bestimmen oder aus beiden Tabs eine neue bilden.
                        let target_group = self.tabs.iter().find(|t| t.id == b).and_then(|t| t.group);
                        let gid = match target_group {
                            Some(g) => g,
                            None => {
                                const COLORS: [&str; 7] = ["#ff6b6b", "#ffa94d", "#ffd43b", "#69db7c", "#4dabf7", "#b197fc", "#f783ac"];
                                let gid = self.next_group;
                                self.next_group += 1;
                                let color = COLORS[(gid as usize) % COLORS.len()].to_string();
                                self.groups.push(TabGroup { id: gid, name: format!("Gruppe {gid}"), color, collapsed: false });
                                if let Some(t) = self.tabs.iter_mut().find(|t| t.id == b) {
                                    t.group = Some(gid);
                                }
                                gid
                            }
                        };
                        if let Some(t) = self.tabs.iter_mut().find(|t| t.id == a) {
                            t.group = Some(gid);
                        }
                        // Gruppierte Tabs zusammenhalten: a direkt hinter b einsortieren.
                        if let Some(pos) = self.tabs.iter().position(|t| t.id == a) {
                            let tab = self.tabs.remove(pos);
                            let target = self.tabs.iter().position(|t| t.id == b).unwrap_or(0);
                            let at = (target + 1).min(self.tabs.len());
                            self.tabs.insert(at, tab);
                        }
                        self.push_tabs();
                    }
                }
            }
            // Noch ohne Sender in der UI - bleibt für ein "Gruppe verlassen" bereit.
            "tabungroup" => {
                if let Ok(a) = arg.parse::<u64>() {
                    if let Some(t) = self.tabs.iter_mut().find(|t| t.id == a) {
                        t.group = None;
                    }
                    self.groups.retain(|g| self.tabs.iter().any(|t| t.group == Some(g.id)));
                    self.push_tabs();
                }
            }
            "tabgroupcollapse" => {
                if let Ok(g) = arg.parse::<u64>() {
                    if let Some(gr) = self.groups.iter_mut().find(|x| x.id == g) {
                        gr.collapsed = !gr.collapsed;
                    }
                    self.push_tabs();
                }
            }
            "focusurl" => self.focus_url(),
            "commandcenter" => {
                self.peek = false;
                self.show_user_space();
            }
            "uspacepeek" => {
                self.peek = true;
                self.show_user_space();
            }
            "uspacepeekend" => self.end_peek(),
            "credfill" => {
                if let Ok(i) = arg.parse::<usize>() {
                    if let Some(g) = self.cred_global_index(i) {
                        self.cred_fill(g);
                    }
                }
            }
            "credpanel" => self.show_creds(),
            // PIN-Prüfung/-Einrichtung im Thread: PBKDF2 (100k) + DPAPI + Datei-I/O
            // blockieren sonst den Event-Loop. pin_busy verhindert parallele Versuche.
            "pinset" if !self.pin_busy => {
                // Erst-Einrichtung: PIN aus der Leisten-Webview (dort doppelt bestätigt).
                self.pin_busy = true;
                let (pin, path, proxy) = (arg.trim().to_string(), self.pin_path(), self.proxy.clone());
                std::thread::spawn(move || {
                    let r = credentials::pin_set(&path, &pin).map(|_| true);
                    let _ = proxy.send_event(UserEvent::Pin(r));
                });
            }
            "pincheck" if !self.pin_busy => {
                self.pin_busy = true;
                let (pin, path, proxy) = (arg.trim().to_string(), self.pin_path(), self.proxy.clone());
                std::thread::spawn(move || {
                    let ok = credentials::pin_check(&path, &pin);
                    let _ = proxy.send_event(UserEvent::Pin(Ok(ok)));
                });
            }
            "pincancel" => {
                self.cred_pending = None;
                let _ = self.chrome.evaluate_script("profox.hidePinPrompt();");
                if !self.uspace && self.bar_menu {
                    self.bar_menu = false;
                    self.layout();
                }
            }
            "uspaceclose" => {
                self.close_user_space();
                if self.bar_menu {
                    self.bar_menu = false;
                    self.layout();
                }
            }
            "barmenu" => {
                // Kontextmenü der Lesezeichenleiste braucht Platz -> Leiste kurz expandieren.
                if !self.bar_menu {
                    self.bar_menu = true;
                    self.layout();
                    self.raise_chrome();
                }
            }
            "shelfsync" => {
                // Shelf-Inhalt nach Änderungen neu schicken, im selben Ordner bleiben.
                if self.uspace {
                    let list = serde_json::to_string(&self.bm.items).unwrap_or_else(|_| "[]".into());
                    let start = arg.trim().parse::<u64>().unwrap_or(0);
                    let _ = self.chrome.evaluate_script(&format!("profox.showShelf({list}, {start});"));
                }
            }
            "shelfopen" => {
                // Ordner-Chip in der Leiste -> Shelf als App-Grid in diesem Ordner öffnen.
                if !self.uspace {
                    self.uspace = true;
                    self.layout();
                    self.raise_chrome();
                    let list = serde_json::to_string(&self.bm.items).unwrap_or_else(|_| "[]".into());
                    let start = arg.trim().parse::<u64>().unwrap_or(0);
                    let _ = self
                        .chrome
                        .evaluate_script(&format!("profox.showShelf({list}, {start});"));
                }
            }
            "bookmarksview" => {
                self.uspace_view = Some("bookmarks".into());
                self.show_user_space();
            }
            // Schnellzugriff aus der Leiste: User Space direkt mit einer View öffnen.
            "uspaceview" => {
                let view = arg.trim();
                if !view.is_empty() {
                    self.uspace_view = Some(view.into());
                    self.show_user_space();
                }
            }
            "downloadsview" => {
                self.uspace_view = Some("downloads".into());
                self.show_user_space();
            }
            "appexit" => self.exit_app(),
            _ if cmd.starts_with("cc:") => self.handle_cc(msg, cf),
            _ => {}
        }
    }

    fn handle_content(&mut self, id: u64, msg: &str, cf: &mut ControlFlow) {
        // Besitzendes Fenster des auslösenden Tabs (0 = Hauptfenster).
        let w = self.tab_owner(id).unwrap_or(0);
        match msg {
            "focusurl" => self.focus_chrome_in(w),
            _ if msg.starts_with("startcfg ") => {
                // Einstellungen der Startseite (Wetter-Anbieter, Ort, News-Quellen, Suchverlauf).
                let Ok(v) = serde_json::from_str::<serde_json::Value>(&msg["startcfg ".len()..]) else { return };
                if !v.is_object() {
                    return;
                }
                let old = format!("window.START_CFG = {};", firefox::cfg_json(&self.start_cfg));
                let new = format!("window.START_CFG = {};", firefox::cfg_json(&v));
                if old == new {
                    return;
                }
                self.start_html = self.start_html.replace(&old, &new);
                let path = data_dir().join("start.json");
                let _ = std::fs::write(&path, serde_json::to_string_pretty(&v).unwrap_or_default());
                self.start_cfg = v;
            }
            "shelfhot" => {
                // Nur die Fläche am unteren Fensterrand öffnet das Shelf – nicht die Split-Trennlinie.
                if w == 0 && !self.uspace && self.pane_at_window_bottom(id) {
                    self.open_shelf();
                }
            }
            "commandcenter" => {
                self.peek = false;
                self.show_user_space();
            }
            "uspacepeek" => {
                self.peek = true;
                self.show_user_space();
            }
            "uspacepeekend" => self.end_peek(),
            "bookmarktoggle" => self.toggle_bookmark_in(w),
            "fullscreen" => self.toggle_fullscreen_in(w),
            "topmouse" => {
                if w > 0 {
                    return;
                }
                if self.window.fullscreen().is_some() && !self.chrome_shown {
                    self.chrome_shown = true;
                    self.layout();
                    self.raise_chrome();
                }
            }
            "leavetop" => {
                if w > 0 {
                    return;
                }
                if self.window.fullscreen().is_some() && self.chrome_shown {
                    self.chrome_shown = false;
                    self.layout();
                }
            }
            "newtab" => self.new_tab_in(w),
            "closetab" => self.close_tab(id, cf),
            "credpanel" => self.show_creds(),
            "loginform" => self.render_login_menu(),
            _ if msg.starts_with("credlogin ") => {
                // Auswahl aus dem Autofill-Menü - Entsperrung vor dem Füllen.
                if let Ok(i) = msg["credlogin ".len()..].parse() {
                    self.cred_fill(i);
                }
            }
            _ if msg.starts_with("pwamanifest ") => {
                let Ok(v) = serde_json::from_str::<serde_json::Value>(&msg["pwamanifest ".len()..]) else {
                    return;
                };
                let Some(url) = v["url"].as_str() else { return };
                let Some(m) = v.get("manifest") else { return };
                if let Some(m) = pwa::Manifest::parse(url, &m.to_string()) {
                    if let Some(t) = self.find_tab_mut(id) {
                        t.manifest = Some(m);
                    }
                }
            }
            "installpwa" => self.install_pwa(id),
            _ if msg.starts_with("toast ") => {
                // window.glassea.notify(...) aus der Seite: unten rechts als Toast zeigen.
                let text: String = msg["toast ".len()..].chars().take(200).collect();
                if !text.trim().is_empty() {
                    self.toast("info", "", text.trim());
                }
            }
            _ if msg.starts_with("apptitlebar ") => {
                let Ok(v) = serde_json::from_str::<serde_json::Value>(&msg["apptitlebar ".len()..]) else {
                    return;
                };
                let Some(t) = self.find_tab_mut(id) else { return };
                let before = (t.tb.height, t.tb.overlay, t.tb.background.clone(), t.tb.color.clone());
                if let Some(h) = v["height"].as_f64() {
                    t.tb.height = h.clamp(24.0, 96.0);
                }
                t.tb.background = v["background"].as_str().filter(|s| !s.is_empty()).map(str::to_string);
                t.tb.color = v["color"].as_str().filter(|s| !s.is_empty()).map(str::to_string);
                if let Some(o) = v["overlay"].as_bool() {
                    t.tb.overlay = Some(o);
                }
                // Apps rufen setTitlebar auch auf Scroll/Resize: unveränderte Werte nicht neu layouten.
                if before != (t.tb.height, t.tb.overlay, t.tb.background.clone(), t.tb.color.clone()) {
                    self.layout();
                }
            }
            _ if msg.starts_with("appwin ") => match &msg["appwin ".len()..] {
                "minimize" => {
                    if w == 0 {
                        self.window.set_minimized(true);
                    } else if let Some(x) = self.windows.get(w - 1) {
                        x.window.set_minimized(true);
                    }
                }
                "maximize" => {
                    if w == 0 {
                        self.window.set_maximized(!self.window.is_maximized());
                    } else if let Some(x) = self.windows.get(w - 1) {
                        x.window.set_maximized(!x.window.is_maximized());
                    }
                }
                "close" => self.close_tab(id, cf),
                _ => {}
            },
            _ if msg.starts_with("apptitle ") => {
                let title = msg["apptitle ".len()..].to_string();
                if let Some(t) = self.find_tab_mut(id) {
                    t.title = title;
                }
                self.push_tabs();
            }
            _ if msg.starts_with("appopenurl ") => {
                let url = msg["appopenurl ".len()..].trim();
                // Nur echte Web-URLs - keine javascript:/data:-Injection aus der App.
                if url.starts_with("https://") || url.starts_with("http://") {
                    let _ = self.proxy.send_event(UserEvent::NavigateNewTab(url.to_string()));
                }
            }
            _ if msg.starts_with("appexternal ") => {
                let url = msg["appexternal ".len()..].trim();
                if url.starts_with("https://") || url.starts_with("http://") {
                    let _ = crate::hidden(std::process::Command::new("cmd")).args(["/C", "start", "", url]).spawn();
                }
            }
            "appexit" => self.exit_app(),
            _ if msg.starts_with("pagebg ") => {
                // "pagebg <0|1> rgb(r,g,b)": oberste Seitenfarbe + Helligkeit übernehmen.
                let mut it = msg["pagebg ".len()..].splitn(2, ' ');
                if let (Some(l), Some(bg)) = (it.next(), it.next()) {
                    if let Some(t) = self.find_tab_mut(id) {
                        t.light = l == "1";
                        t.bg = bg.to_string();
                    }
                    self.push_tabs();
                }
            }
            "shelfopen" => {
                // Unterer Rand: Lesezeichen-Shelf über die volle Fensterbreite.
                // Bei aktivem Split entscheidet die Seiten-Meldung 'shelfhot', welche Fläche am Boden liegt.
                if self.split.is_none() {
                    self.open_shelf();
                }
            }
            _ if msg.starts_with("opennewtab ") => {
                // Nur echte Web-URLs - keine javascript:/data:-Injection über das Kontextmenü.
                let url = msg["opennewtab ".len()..].trim();
                if url.starts_with("https://") || url.starts_with("http://") {
                    let _ = self.proxy.send_event(UserEvent::NavigateNewTab(url.to_string()));
                }
            }
            _ if msg.starts_with("extinstall ") => {
                // Eigener Button auf der Chrome-Web-Store-Seite: gleiche Installation wie in der Extensions-View.
                let id = msg["extinstall ".len()..].trim().to_string();
                if ext_id_ok(&id) {
                    self.spawn_ext_install(id);
                }
            }
            _ => {}
        }
    }
}

fn main() -> wry::Result<()> {
    let dir = data_dir();
    let _ = std::fs::create_dir_all(&dir);
    let ext_dir = dir.join("extensions");
    let _ = std::fs::create_dir_all(&ext_dir);
    if !ext_dir.join("README.txt").exists() {
        let _ = std::fs::write(ext_dir.join("README.txt"), EXT_README);
    }
    extensions::prepare(&ext_dir);

    // Windows-Akzentfarbe als Theme-Tint für Fenster und UI – der Browser gehört dem Nutzer.
    let accent = accent_color().unwrap_or_else(|| "#60cdff".into());

    // Start-Panel lebt im Binary (with_html); Einstellungen der Startseite in profox-data/start.json.
    let start_cfg: serde_json::Value = std::fs::read_to_string(data_dir().join("start.json"))
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_else(|| serde_json::json!({}));
    // Startseite direkt mit den echten Lesezeichen bauen (sonst zeigt der erste Tab 0).
    let bm0 = bookmarks::Store::load(&data_dir().join("bookmarks.json")).unwrap_or_default();
    let mut flat = Vec::new();
    flatten_bm(&bm0.items, &mut flat);
    let local: Vec<(String, String)> = flat.into_iter().map(|(t, u, _)| (t, u)).collect();
    let mut start_html = firefox::start_page(&local, None, "", &accent, &start_cfg);

    let event_loop = EventLoopBuilder::<UserEvent>::with_user_event().build();
    #[allow(unused_mut)]
    let mut window_builder = WindowBuilder::new()
        .with_title("Glassea")
        .with_inner_size(tao::dpi::LogicalSize::new(1280.0, 800.0))
        .with_decorations(false)
        .with_transparent(true);
    #[cfg(windows)]
    {
        use tao::platform::windows::WindowBuilderExtWindows;
        window_builder = window_builder.with_undecorated_shadow(true);
    }
    // Taskbar-/Fenster-Icon aus den Rohpixeln des Glassea-Logos (unabhängig von der EXE-Ressource),
    // Welle eingefärbt im aktuellen Akzent.
    let icon_rgba = tint_icon(include_bytes!("../assets/glassea-64.rgba"), &accent);
    let icon = tao::window::Icon::from_rgba(icon_rgba, 64, 64).ok();
    window_builder = window_builder.with_window_icon(icon);
    let window = window_builder.build(&event_loop).unwrap();
    apply_backdrop(&window, &accent);
    #[cfg(windows)]
    strip_caption_styles(&window);
    let proxy = event_loop.create_proxy();

    let mut ctx = WebContext::new(Some(dir.join("webview")));

    // Store-Datei auf den aktuellen Benutzer (plus SYSTEM/Administratoren) beschränken –
    // DPAPI schützt den Inhalt, die ACL den Zugriff auf die Datei selbst.
    // Marker-Datei: icacls (eigener Prozess, ~50-100 ms) nur beim ersten Start bzw. nach
    // Neuanlage der Datei (save_store schreibt sie neu -> mtime neuer als der Marker).
    let cred_file = dir.join("credentials.dat");
    let acl_marker = dir.join("credentials.acl");
    let acl_stale = cred_file.exists()
        && std::fs::metadata(&cred_file)
            .and_then(|m| m.modified())
            .map(|mf| std::fs::metadata(&acl_marker).and_then(|m| m.modified()).map(|ma| mf > ma).unwrap_or(true))
            .unwrap_or(false);
    if let (true, Ok(user)) = (acl_stale, std::env::var("USERNAME")) {
        let ok = crate::hidden(std::process::Command::new("icacls"))
            .arg(&cred_file)
            .args(["/inheritance:r", "/grant:r"])
            .arg(format!("{user}:(R,W)"))
            .args(["*S-1-5-18:(F)", "*S-1-5-32-544:(F)"])
            .status()
            .map(|s| s.success())
            .unwrap_or(false);
        if ok {
            let _ = std::fs::write(&acl_marker, "");
        }
    }

    // Chrome-Leiste (Tabs + Toolbar). Extensions werden nur hier einmal geladen (Profil-weit).
    let chrome_ipc = proxy.clone();
    let chrome_html = chrome_html();
    let chrome = WebViewBuilder::new_with_web_context(&mut ctx)
        .with_html(&chrome_html)
        .with_focused(true)
        .with_transparent(true)
        .with_default_context_menus(false)
        .with_initialization_script(format!(
            // documentElement existiert beim Init-Script noch nicht immer -> nachziehen.
            "(() => {{ const a = {}; const apply = () => {{ if (document.documentElement) {{ document.documentElement.style.setProperty('--accent', a); }} else {{ setTimeout(apply, 0); }} }}; apply(); }})()",
            js_str(&accent)
        ))
        .with_ipc_handler(move |req| {
            let _ = chrome_ipc.send_event(UserEvent::Chrome(req.body().clone()));
        })
        .with_browser_extensions_enabled(true)
        .with_extensions_path(ext_dir.clone())
        .build_as_child(&window)?;

    let downloads = Arc::new(Mutex::new(downloads::Downloads::load(dir.join("downloads.json"))));
    let torrents = torrents::Torrents::new(&dir, proxy.clone());
    let bm_path = dir.join("bookmarks.json");
    let cred_path = dir.join("credentials.dat");
    let pwa = pwa::Store::load(&dir.join("pwa.json"));
    let bm = bookmarks::Store::load(&bm_path).unwrap_or_default();
    // Eigener Verlauf (wird beim Browsen ergänzt) + einmal gecachte Listen für den Payload.
    let history_path = dir.join("history.json");
    let history: Vec<(String, String)> = std::fs::read_to_string(&history_path)
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default();
    let extensions = extensions_list();
    let import_browsers = credentials::chromium_roots();
    let mut first = build_tab(&window, &mut ctx, 1, &proxy, &downloads, &start_html, "", true)?;
    // Erster Tab zeigt die Startseite: is_start setzen (Reload/Home) und durchsichtige Webview über Mica.
    first.is_start = true;
    let _ = first.webview.set_background_color((0, 0, 0, 0));
    // Vor dem Move des Fensters in den Browser merken (Resize-Coalescing im Event-Loop).
    let init_size = window.inner_size();
    let init_scale = window.scale_factor();
    let init_maximized = window.is_maximized();

    let mut browser = Browser {
        window,
        chrome,
        ctx,
        proxy,
        tabs: vec![first],
        windows: vec![],
        next_window: 1,
        groups: vec![],
        next_group: 1,
        active: 1,
        next_id: 2,
        start_html: std::mem::take(&mut start_html),
        start_cfg,
        profile: std::fs::read_to_string(data_dir().join("profile.json"))
            .ok()
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_else(|| {
                serde_json::json!({ "name": std::env::var("USERNAME").unwrap_or_default(), "avatar": "" })
            }),
        update: updater::State::default(),
        update_manual: false,
        pending_notes: None,
        ff: None,
        ff_note: String::new(),
        downloads,
        torrents,
        last_dl_push: None,
        creds: vec![],
        cred_path: cred_path.clone(),
        bm,
        bm_path: bm_path.clone(),
        pwa,
        bm_undo: None,
        history,
        history_path,
        extensions,
        import_browsers,
        pin_busy: false,
        accent,
        peek: false,
        split: None,
        split_pos: 0.5,
        split_drag: false,
        split_hover: false,
        split_cursor: (0.0, 0.0),
        chrome_shown: true,
        uspace: false,
        bar_menu: false,
        uspace_view: None,
        cred_unlock: None,
        cred_pending: None,
        suggest_sel: -1,
        suggest_geom: (140.0, 720.0),
        suggest_query: String::new(),
        web_sugg_gen: 0,
        sugg: vec![],
        tabs_dirty: false,
        star_cache: None,
        last_layout: (init_size.width, init_size.height, init_scale),
        last_maximized: init_maximized,
    };
    // Gemerktes Split-Verhältnis aus dem Profil übernehmen.
    browser.split_pos = split_pos_from(&browser.profile);
    browser.layout();
    browser.push_tabs();
    browser.flush_tabs();
    browser.push_bookmarks();

    // Aufruf aus der Windows-Suche/Shell: URL direkt öffnen, freien Begriff suchen.
    if let Some(arg) = std::env::args().skip(1).find(|a| !a.starts_with('-') && !a.trim().is_empty()) {
        let arg = arg.trim().to_string();
        let url = if arg.contains("://") {
            arg
        } else if !arg.contains(' ') && arg.contains('.') {
            format!("https://{arg}")
        } else {
            let base = browser
                .profile
                .get("settings")
                .and_then(|s| s.get("search"))
                .and_then(|v| v.as_str())
                .unwrap_or("https://www.google.com/search?q=");
            format!("{base}{}", url_encode(&arg))
        };
        browser.active_load(&url);
    }

    // Importe laufen nur auf Wunsch (Einstellungen -> Import), nicht automatisch beim Start.

    // Update-Prüfung im Hintergrund (GitHub Releases): lädt die neue exe nach profox-data\update.
    if updater::take_old() {
        browser.pending_notes = Some(updater::summary_for_current());
    }
    {
        let proxy = browser.proxy.clone();
        let dir = data_dir();
        std::thread::spawn(move || {
            let _ = proxy.send_event(UserEvent::Update(updater::check_and_stage(&dir)));
        });
    }

    event_loop.run(move |event, elwt, cf| {
        *cf = ControlFlow::Wait;
        match event {
            // Schließen: Hauptfenster beendet die App (wie bisher), Nebenfenster nur sich selbst.
            Event::WindowEvent { window_id, event: WindowEvent::CloseRequested, .. } => {
                if window_id == browser.window.id() {
                    *cf = ControlFlow::Exit;
                } else if let Some(i) = browser.windows.iter().position(|w| w.window.id() == window_id) {
                    browser.close_window(i);
                }
            }
            Event::WindowEvent { window_id, event: WindowEvent::Resized(size), .. } => {
                if window_id == browser.window.id() {
                    // Windows feuert Resized während des Ziehens im Rudel: nur echte
                    // Größenänderungen layouten (set_bounds/raise je Tab sind COM-Aufrufe).
                    // Skalierung mit prüfen: Monitorwechsel kann die DPI ändern.
                    let key = (size.width, size.height, browser.window.scale_factor());
                    if key != browser.last_layout {
                        browser.last_layout = key;
                        browser.layout();
                    }
                    // Caption-Stile hängen nicht an der Größe – nur beim Maximieren-Wechsel neu setzen.
                    let max = browser.window.is_maximized();
                    if max != browser.last_maximized {
                        browser.last_maximized = max;
                        #[cfg(windows)]
                        strip_caption_styles(&browser.window);
                    }
                } else if let Some(w) = browser.windows.iter_mut().find(|w| w.window.id() == window_id) {
                    let key = (size.width, size.height, w.window.scale_factor());
                    if key != w.last_layout {
                        w.last_layout = key;
                        w.layout();
                    }
                }
            }
            // Trennlinie im Split: Position merken, beim Ziehen mit Maus-Capture verschieben.
            Event::WindowEvent { window_id, event: WindowEvent::CursorMoved { position, .. }, .. } => {
                if window_id == browser.window.id() {
                    browser.split_cursor_moved(position.x, position.y);
                }
            }
            Event::WindowEvent { window_id,
                event: WindowEvent::MouseInput { state, button: MouseButton::Left, .. }, .. } => {
                if window_id == browser.window.id() {
                    match state {
                        ElementState::Pressed => browser.split_press(),
                        ElementState::Released => browser.split_release(),
                        _ => {}
                    }
                }
            }
            Event::UserEvent(ev) => match ev {
                UserEvent::Chrome(m) => browser.handle_chrome(&m, cf, elwt),
                UserEvent::ChromeAt(wid, m) => {
                    if let Some(w) = browser.window_by_id(wid) {
                        browser.handle_chrome_at(w, &m, cf, elwt);
                    }
                }
                UserEvent::Content(id, m) => browser.handle_content(id, &m, cf),
                UserEvent::Title(id, t) => {
                    if let Some(tab) = browser.find_tab_mut(id) {
                        tab.title = t;
                    }
                    browser.push_tabs();
                }
                UserEvent::Favicon(id, uri) => {
                    if let Some(tab) = browser.find_tab_mut(id) {
                        tab.favicon = uri;
                    }
                    browser.push_tabs();
                }
                UserEvent::Loaded(id, u) => {
                    let active = browser.active_of(browser.tab_owner(id).unwrap_or(0));
                    let mut app_reload = false;
                    let mut visited = None;
                    if let Some(tab) = browser.find_tab_mut(id) {
                        // Echte Navigation: Start-/Intern-Seiten-Zustand nicht mehr anwenden,
                        // sonst zeigt Reload wieder die Startseite.
                        if !u.is_empty() && u != "about:blank" {
                            // Manifest der vorherigen Seite nicht auf die neue Seite übertragen.
                            if tab.url != u {
                                tab.manifest = None;
                            }
                            // Nur Start-/Intern-Seiten waren durchsichtig – sonst ist die Fläche
                            // schon deckend (active_load/Loaded der vorigen Seite), kein COM-Aufruf nötig.
                            let was_internal = tab.is_start || tab.internal.is_some();
                            tab.is_start = false;
                            tab.internal = None;
                            if was_internal {
                                let _ = tab.webview.set_background_color(page_bg().0);
                            }
                        }
                        tab.url = u;
                        app_reload = tab.app.is_some() && tab.id == active;
                        visited = Some((tab.url.clone(), tab.title.clone()));
                    }
                    // Eigene Besuche in den Verlauf (Firefox-Import ist nur die Grundlage).
                    if let Some((url, title)) = visited {
                        browser.record_history(&url, &title);
                    }
                    // Nach einem installierten Update einmalig zeigen, was neu ist.
                    if let Some(notes) = browser.pending_notes.take() {
                        if !notes.is_empty() {
                            browser.toast("download", &format!("Update auf v{} installiert", env!("CARGO_PKG_VERSION")), &notes);
                        }
                    }
                    browser.push_tabs();
                    // Init-Script der App (Titelleisten-Bridge) läuft bei jeder Navigation neu.
                    if app_reload {
                        browser.layout();
                    }
                }
                UserEvent::NavigateNewTab(u) => {
                    browser.close_user_space();
                    browser.new_tab();
                    browser.active_load(&u);
                }
                UserEvent::WebSuggest(generation, query, list) => {
                    if generation == browser.web_sugg_gen && query == browser.suggest_query {
                        browser.apply_web_suggestions(list);
                    }
                }
                UserEvent::Downloads => {
                    let active = browser.downloads.lock().unwrap().active_count();
                    let throttled = browser
                        .last_dl_push
                        .map(|t| t.elapsed().as_millis() < 250)
                        .unwrap_or(false);
                    if active == 0 || !throttled {
                        browser.last_dl_push = Some(Instant::now());
                        browser.push_downloads();
                    }
                }
                UserEvent::DownloadDone(id, name, state) => {
                    if state == "done" {
                        browser.toast("download", "Download fertig", &name);
                        // Icon bleibt sichtbar, bis die Quickview einmal geöffnet wurde.
                        let _ = browser
                            .chrome
                            .evaluate_script(&format!("profox.setDownloadDone({}, {});", id, js_str(&name)));
                        browser.push_downloads();
                    } else {
                        browser.toast("error", "Download fehlgeschlagen", &name);
                    }
                }
                UserEvent::CredBreach(i, count) => {
                    let _ = browser
                        .chrome
                        .evaluate_script(&format!("profox.setCredBreach({}, {});", i, count));
                }
                UserEvent::FirefoxImport(ff, creds, note, bm) => {
                    browser.creds = creds;
                    if let Some(bm) = bm {
                        browser.bm = bm;
                    }
                    if !note.is_empty() {
                        browser.toast("info", "Import", &note);
                    }
                    if let Some(d) = &ff {
                        // Firefox-Verlauf hinter die eigenen Besuche einsortieren (je URL einmal).
                        for (title, url) in &d.history {
                            if history_url_ok(url) && !browser.history.iter().any(|(_, u)| u == url) {
                                browser.history.push((title.clone(), url.clone()));
                            }
                        }
                        browser.history.truncate(HISTORY_MAX);
                        browser.save_history();
                    }
                    browser.ff = ff;
                    browser.ff_note = note;
                    browser.push_bookmarks();
                    let html = browser.start_html.clone();
                    let ids: Vec<u64> = browser
                        .tabs
                        .iter()
                        .filter(|t| t.is_start && (t.url.is_empty() || t.url == "about:blank"))
                        .map(|t| t.id)
                        .collect();
                    for id in ids {
                        if let Some(t) = browser.tabs.iter_mut().find(|t| t.id == id) {
                            let _ = t.webview.load_html(&html);
                        }
                    }
                }
                UserEvent::Update(res) => browser.update_result(res),
                UserEvent::TabDrop(id, x, y) => browser.tab_drop(elwt, id, x, y),
                UserEvent::PageFullscreen(_, fs) => {
                    // Video-Fullscreen: Leiste und Taskleiste weichen wie bei F11.
                    browser.chrome_shown = !fs;
                    if fs {
                        browser.window.set_fullscreen(Some(tao::window::Fullscreen::Borderless(None)));
                    } else {
                        browser.window.set_fullscreen(None);
                    }
                    browser.layout();
                }
                UserEvent::Pin(res) => {
                    browser.pin_busy = false;
                    match res {
                        Ok(true) => browser.cred_unlocked(),
                        Ok(false) => {
                            let _ = browser.chrome.evaluate_script("profox.pinError();");
                        }
                        Err(e) => browser.cred_notice(&e),
                    }
                }
                UserEvent::CredImport(r) => browser.cred_import_done(r),
                UserEvent::UpdateInstalled(ok) => {
                    if ok {
                        // Neue exe läuft bereits -> alte Instanz beenden.
                        *cf = ControlFlow::Exit;
                    } else {
                        browser.toast("error", "Update", "Installation fehlgeschlagen");
                    }
                }
                UserEvent::ExtDone(res) => {
                    browser.extensions = extensions_list();
                    if browser.uspace {
                        browser.show_user_space();
                    }
                    match res {
                        Ok(msg) => browser.toast("success", "Extensions", &msg),
                        Err(e) => browser.toast("error", "Extensions", &e),
                    }
                }
            },
            Event::LoopDestroyed => updater::apply_at_exit(&data_dir()),
            _ => {}
        }
        // Einmal pro Event-Loop-Runde: gesammelte Tab-Änderungen (Titel, Favicon, pagebg, ...).
        if !matches!(*cf, ControlFlow::Exit) {
            browser.flush_tabs();
            browser.flush_windows();
        }
    });
}

#[cfg(test)]
mod tests {
    use super::origin_of;

    #[test]
    fn origin_normalization() {
        assert_eq!(origin_of("https://Bank.de/login?x=1"), "https://bank.de");
        assert_eq!(origin_of("https://www.bank.de/"), "https://bank.de");
        assert_eq!(origin_of("https://bank.de:443/"), "https://bank.de");
        assert_eq!(origin_of("http://bank.de:8080/a"), "http://bank.de:8080");
        assert_eq!(origin_of("https://user:pw@bank.de/x"), "https://bank.de");
        assert_ne!(origin_of("http://bank.de"), origin_of("https://bank.de"));
        assert_eq!(origin_of("about:blank"), "");
        assert_eq!(origin_of("data:text/html,x"), "");
    }

    #[test]
    fn history_insert_dedupes_and_caps() {
        let mut h = Vec::new();
        assert!(super::history_insert(&mut h, "A", "https://a.de/"));
        assert!(super::history_insert(&mut h, "B", "https://b.de/"));
        assert!(!super::history_insert(&mut h, "B", "https://b.de/"), "Reload ändert nichts");
        assert!(super::history_insert(&mut h, "A2", "https://a.de/"), "vorhandene URL nach vorn");
        assert_eq!(h[0], ("A2".to_string(), "https://a.de/".to_string()));
        assert_eq!(h.len(), 2);
        assert!(!super::history_insert(&mut h, "Start", ""), "interne Seite nicht im Verlauf");
        for i in 0..super::HISTORY_MAX + 10 {
            super::history_insert(&mut h, "x", &format!("https://x.de/{i}"));
        }
        assert_eq!(h.len(), super::HISTORY_MAX);
    }

    #[test]
    fn breach_response_parsing() {
        let body = "0018A45C4D1DEF81644B54AB7F969B88D65:1\r\n00D4F6E8FA6EECAD2A3AA415EEC418D38EC:2\r\n";
        assert_eq!(super::breach_hits(body, "00D4F6E8FA6EECAD2A3AA415EEC418D38EC"), Some(2));
        assert_eq!(super::breach_hits(body, "FFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFF"), None);
    }

    #[test]
    fn ext_store_helpers() {
        assert!(super::ext_id_ok("cjpalhdlnbpafiamejdnhcphjbkeiagm"));
        assert!(!super::ext_id_ok("cjpalhdlnbpafiamejdnhcphjbkeiag"), "31 Zeichen");
        assert!(!super::ext_id_ok("qjpalhdlnbpafiamejdnhcphjbkeiagm"), "q ist keine Store-ID");
        let mut crx3 = b"Cr24\x03\x00\x00\x00\x64\x00\x00\x00".to_vec();
        crx3.resize(112, 0);
        assert_eq!(super::crx_payload_offset(&crx3), Some(112));
        let mut crx2 = b"Cr24\x02\x00\x00\x00\x0a\x00\x00\x00\x14\x00\x00\x00".to_vec();
        crx2.resize(46, 0);
        assert_eq!(super::crx_payload_offset(&crx2), Some(46));
        assert_eq!(super::crx_payload_offset(b"PK\x03\x04"), None);
        assert_eq!(super::extensions::folder_name("uBlock Origin").as_deref(), Some("uBlock Origin"));
        assert_eq!(super::extensions::folder_name("a/b:c").as_deref(), Some("a_b_c"));
        assert_eq!(super::extensions::folder_name("..."), None);
    }

    #[test]
    fn snap_side_picks_nearest_edge_zone() {
        // Fenster 1200x800, Leiste 76px: nur die 20%-Zonen am Rand snapen.
        assert_eq!(super::snap_side_at(60, 400, 1200, 800, 76), Some("left"));
        assert_eq!(super::snap_side_at(1140, 400, 1200, 800, 76), Some("right"));
        assert_eq!(super::snap_side_at(600, 780, 1200, 800, 76), Some("bottom"));
        assert_eq!(super::snap_side_at(600, 100, 1200, 800, 76), Some("top"));
        assert_eq!(super::snap_side_at(600, 400, 1200, 800, 76), None);
        assert_eq!(super::snap_side_at(60, 30, 1200, 800, 76), None); // in der Leiste
    }

    #[test]
    fn split_pos_reads_profile_and_clamps() {
        let p = |v: serde_json::Value| serde_json::json!({ "settings": { "splitpos": v } });
        assert_eq!(super::split_pos_from(&p(serde_json::json!("0.3"))), 0.3);
        assert_eq!(super::split_pos_from(&p(serde_json::json!(0.7))), 0.7);
        assert_eq!(super::split_pos_from(&p(serde_json::json!("0.01"))), 0.15);
        assert_eq!(super::split_pos_from(&serde_json::json!({})), 0.5);
    }

    #[test]
    fn tint_icon_recolors_wave_keeps_background() {
        // Zwei Pixel: dunkler Hintergrund (#0e2a47) und helle gesättigte Welle.
        let src = vec![14u8, 42, 71, 255, 90, 209, 255, 255];
        let out = super::tint_icon(&src, "#ff0000");
        assert_eq!(&out[0..4], &[14, 42, 71, 255], "Hintergrund bleibt unverändert");
        assert!(out[4] > out[5] && out[4] > out[6], "Welle wird rötlich eingefärbt");
    }
}
