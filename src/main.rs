// Glassea: minimal browser shell over the system WebView2 runtime (no bundled engine).
#![windows_subsystem = "windows"]
mod bitwarden;
mod blocking;
mod bookmarks;
mod credentials;
mod downloads;
mod extensions;
mod firefox;
mod i18n;
mod permissions;
mod privacy;
mod pwa;
mod screenshot;
mod shortcuts;
mod sync;
mod torrents;
mod updater;
mod userscripts;

use serde::{Deserialize, Serialize};
use std::path::PathBuf;
use zeroize::{Zeroize, Zeroizing};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use tao::dpi::{PhysicalPosition, PhysicalSize, Position, Size};
use tao::event::{Event, WindowEvent};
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
const PALETTE_JS: &str = include_str!("../ui/palette.js");
const SHORTCUTS_JS: &str = include_str!("../ui/shortcuts.js");
const THEME_CSS: &str = include_str!("../ui/theme.css");
const HISTORY_MAX: usize = 500; // gespeicherte Verlaufseinträge (profox-data/history.json)
const HISTORY_PUSH: usize = 100; // an die User Space gesendete Einträge
const CLOSED_MAX: usize = 25; // zuletzt geschlossene Tabs (In-Memory für Ctrl+Shift+T, kein Privat-Modus)
const ARCHIVE_MAX: usize = 100; // persistiertes Archiv geschlossener Tabs (profox-data/archive.json)
const TAB_SLEEP_SECS: u64 = 300; // inaktive Tabs nach 5 Minuten per TrySuspend schlafen legen
const CRED_UNLOCK_SECS: u64 = 300; // PIN-Entsperrung gilt 5 Minuten
const BW_IDLE_SECS: u64 = 600; // Bitwarden-Session/Items nach 10 Minuten Leerlauf verwerfen
const LOGINFORM_MIN_MS: u64 = 400; // loginform-IPC pro Tab drosseln
// Zoom-Stufen (Chromium-üblich) – Ctrl+=/-/0 und Ctrl+Mausrad springen zwischen ihnen.
const ZOOM_STEPS: [f64; 17] =
    [0.25, 0.33, 0.5, 0.67, 0.75, 0.8, 0.9, 1.0, 1.1, 1.25, 1.5, 1.75, 2.0, 2.5, 3.0, 4.0, 5.0];
const ZOOM_MIN: f64 = ZOOM_STEPS[0];
const ZOOM_MAX: f64 = ZOOM_STEPS[ZOOM_STEPS.len() - 1];
const PALETTE_RECENT_MAX: usize = 5;
const PALETTE_ID_MAX: usize = 48;
// Bekannte Kommando-IDs der Palette (Allowlist für profile.json settings.palette_recent).
const PALETTE_COMMAND_IDS: &[&str] = &[
    "tab.new", "window.private", "tab.close", "tab.reopen", "tab.search", "tab.split",
    "nav.home", "nav.reload", "nav.address", "nav.reader", "nav.translate", "nav.find", "nav.print",
    "view.zoomin", "view.zoomout", "view.zoomreset", "view.fullscreen",
    "view.screenshot", "view.pip",
    "view.bookmarks", "view.history", "view.downloads", "view.passwords", "view.extensions",
    "view.userscripts", "view.profile", "view.apps", "view.address", "view.modules",
    "view.workspaces", "view.settings", "view.cleardata", "system.updatecheck",
    "system.firefoximport", "system.bmexport", "system.bmimport",
];

/// Allowlist, Dedupe, Längenlimit pro ID und max. 5 zuletzt genutzte Palette-Kommandos.
fn palette_recent_sanitize(raw: &str) -> String {
    let mut out: Vec<&str> = Vec::new();
    for part in raw.split(',') {
        let id = part.trim();
        if id.is_empty() || id.len() > PALETTE_ID_MAX {
            continue;
        }
        let known = PALETTE_COMMAND_IDS.contains(&id)
            || id.strip_prefix("workspace.")
                .map(|rest| !rest.is_empty()
                    && rest.chars().all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-'))
                .unwrap_or(false);
        if !known || out.contains(&id) {
            continue;
        }
        out.push(id);
        if out.len() == PALETTE_RECENT_MAX {
            break;
        }
    }
    out.join(",")
}

// In jede Content-Seite injiziert: weiches Einblenden + Tastatur-Shortcuts -> IPC an die Shell.
// window-Capture: läuft vor allen Seiten-Handlern (Seiten fangen z. B. Ctrl+K selbst ab).
const CONTENT_JS: &str = r#"
// Shortcut-/Gesten-Logik + gemergte Bindings aus src/shortcuts.rs.
__SHORTCUTS_JS__
__SHORTCUTS_BOOT__
window.__profoxApplyShortcuts = (cfg) => { window.__profoxShortcutCfg = cfg; };
// Toast-System (unten rechts) – geteilt mit ui/chrome.html.
__TOAST_JS__
// Obergrenze für Text-Übersetzung in der URL-Query (Rust: TRANSLATE_TEXT_MAX).
const __profoxTranslateMax = __TRANSLATE_MAX__;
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

// Klick in eine Seite meldet der Shell, welche Split-Pane fokussiert wurde.
window.addEventListener('pointerdown', () => {
  if (window.ipc) window.ipc.postMessage('paneclick');
}, true);

// Tastaturkürzel aus der zentralen Tabelle (src/shortcuts.rs); die Leiste nutzt dieselben IDs.
const __profoxContentMsg = {
  'tab.new': 'newtab', 'tab.close': 'closetab', 'tab.reopen': 'reopenclosed',
  'tab.search': 'tabsearch', 'tab.split': 'split', 'tab.private': 'newprivate',
  'nav.address': 'focusurl', 'nav.find': 'findbar', 'nav.print': 'printpage',
  'nav.passwords': 'credpanel', 'nav.commandcenter': 'commandcenter',
  'nav.reload': 'reload', 'nav.reloadAlt': 'reload',
  'nav.back': 'back', 'nav.forward': 'forward', 'nav.home': 'home',
  'view.zoomin': 'zoomin', 'view.zoominAlt': 'zoomin', 'view.zoomout': 'zoomout',
  'view.zoomreset': 'zoomreset', 'view.fullscreen': 'fullscreen',
  'view.screenshot': 'screenshot',
};
window.__profoxRunAction = (id) => {
  if (!window.ipc) return false;
  if (id === 'view.screenshot') {
    // Content-IPC ist nicht vertrauenswürdig: Shortcut nur mit aktiver Nutzerinteraktion senden.
    // Der Rust-Teil prüft zusätzlich ein Rate-Limit pro Tab.
    if (!(navigator.userActivation && navigator.userActivation.isActive)) return true;
    window.ipc.postMessage('screenshot');
    return true;
  }
  if (id === 'nav.reader') {
    if (window.__profoxReaderToggle) window.__profoxReaderToggle();
    return true;
  }
  const m = __profoxContentMsg[id];
  if (!m) return false;
  window.ipc.postMessage(m);
  return true;
};
window.addEventListener('keydown', (e) => {
  if (!window.ipc) return;
  const id = ProfoxShortcuts.actionFor(window.__profoxShortcutCfg, e);
  if (!id) return;
  // bookmarks.undo gibt es nur in der Leiste – Ctrl+Z bleibt in der Seite der Seite/Textfeldern.
  if (id !== 'nav.reader' && !__profoxContentMsg[id]) return;
  const t = e.target;
  const inField = !!(t && t.closest && t.closest('input, textarea, select, [contenteditable="true"], [contenteditable=""]'));
  // In Textfeldern nur Browser-Aktionen (Tabs, Adresse, Finden, Zoom …), nie Reader/Split/Unbekanntes.
  if (ProfoxShortcuts.ignoreInField(id, inField)) return;
  if (id === 'nav.reader' || id === 'tab.split') {
    // Offene Shell-Overlays sperren Reader/Split wie bisher.
    const findBox = document.getElementById('__profoxFind');
    const panel = (findBox && findBox.style.display !== 'none') ||
      !!document.getElementById('__profox_logins') || !!document.getElementById('__profox_sugg');
    if (panel) return;
  }
  e.preventDefault();
  e.stopImmediatePropagation();
  window.__profoxRunAction(id);
}, true);

// Medien: größtes sichtbares <video>/<audio> für Media-Tasten und Bild-in-Bild.
window.__profoxLargestMedia = (onlyVideo) => {
  const all = Array.from(document.querySelectorAll(onlyVideo ? 'video' : 'video,audio'));
  if (!all.length) return null;
  const area = (el) => {
    const r = el.getBoundingClientRect();
    return Math.max(0, r.width) * Math.max(0, r.height);
  };
  const playing = (el) => !el.paused && !el.ended && el.readyState > 0;
  const pick = (list) => list.reduce((best, el) => (best == null || area(el) > area(best) ? el : best), null);
  if (onlyVideo) return pick(all.filter(playing)) || pick(all);
  return pick(all.filter((el) => area(el) > 0)) || pick(all.filter(playing)) || all[0];
};

// Bild-in-Bild (v0): größtes laufendes <video> im Tab über die native PiP-API.
// Kein PiP-Support (document.pictureInPictureEnabled false): klare Meldung, keine Aktion.
let __profoxPipPending = false;
window.__profoxTogglePip = () => {
  const note = (kind, text) => { if (window.__profoxToast) window.__profoxToast(kind, 'Bild-in-Bild', text); };
  if (!document.pictureInPictureEnabled) {
    note('info', 'Bild-in-Bild wird von dieser Seite nicht unterstützt.');
    return;
  }
  if (__profoxPipPending) return;
  const done = () => { __profoxPipPending = false; };
  if (document.pictureInPictureElement) {
    __profoxPipPending = true;
    document.exitPictureInPicture().then(done, (e) => { done(); note('error', String((e && e.message) || e)); });
    return;
  }
  const v = window.__profoxLargestMedia(true);
  if (!v) { note('info', 'Kein Video auf dieser Seite gefunden.'); return; }
  __profoxPipPending = true;
  try {
    const p = v.requestPictureInPicture();
    if (p && p.then) p.then(done, (e) => { done(); note('error', String((e && e.message) || e)); });
    else done();
  } catch (e) {
    done();
    note('error', String((e && e.message) || e));
  }
};

// Media-Tasten als keydown (falls WebView2/Chromium sie in die Seite liefert):
// Play/Pause, Stop, Next/Prev bzw. Seek springen ±10 s. Ein generisches "nächster Track"
// gibt es in der Web-API nicht; ohne Media-Element bleibt das Event unberührt.
window.addEventListener('keydown', (e) => {
  const k = e.key;
  if (!/^(MediaPlayPause|MediaPlay|MediaPause|MediaStop|MediaTrackNext|MediaTrackPrevious|MediaSeekForward|MediaSeekBackward|MediaFastForward|MediaRewind)$/.test(k)) return;
  const m = window.__profoxLargestMedia(false);
  if (!m) return;
  e.preventDefault();
  e.stopImmediatePropagation();
  const note = (kind, text) => { if (window.__profoxToast) window.__profoxToast(kind, 'Media', text); };
  const errText = (e) => 'Wiedergabe fehlgeschlagen: ' + String((e && e.message) || e);
  const start = (okText) => {
    try {
      const p = m.play();
      if (p && p.then) p.then(() => note('info', okText), (err) => note('error', errText(err)));
      else note('info', okText);
    } catch (err) {
      note('error', errText(err));
    }
  };
  if (k === 'MediaPlayPause') {
    if (m.paused) start('Wiedergabe'); else { m.pause(); note('info', 'Pause'); }
  } else if (k === 'MediaPlay') {
    start('Wiedergabe');
  } else if (k === 'MediaPause') {
    m.pause();
    note('info', 'Pause');
  } else if (k === 'MediaStop') {
    m.pause();
    try { m.currentTime = 0; } catch (_) {}
    note('info', 'Gestoppt');
  } else {
    const dir = /Next|Forward/.test(k) ? 1 : -1;
    const dur = Number.isFinite(m.duration) ? m.duration : Infinity;
    try {
      m.currentTime = Math.max(0, Math.min(dur, m.currentTime + dir * 10));
      note('info', dir > 0 ? '+10 s' : '-10 s');
    } catch (err) {
      note('error', errText(err));
    }
  }
}, true);

// Maus-Gesten (Rechtsklick-Ziehen): Richtung(en) erkennen, Pfad als SVG-Linie zeigen.
// Normaler Rechtsklick (ohne Mindestbewegung) bleibt unberührt fürs Seiten-Kontextmenü.
(() => {
  const REDUCE = !!(window.matchMedia && window.matchMedia('(prefers-reduced-motion: reduce)').matches);
  const st = { down: false, active: false, x0: 0, y0: 0, pts: [], overlay: null, halo: null, poly: null,
    dot: null, dhalo: null, hideTimer: 0, suppressUntil: 0 };
  // gestureMinMove kommt aus dem Rust-Payload (Default 16).
  const minMove = () => {
    const cfg = window.__profoxShortcutCfg || {};
    return typeof cfg.gestureMinMove === 'number' ? cfg.gestureMinMove : ProfoxShortcuts.MIN_MOVE;
  };
  const accent = () => window.__profoxAccent || '#60cdff';
  const ensureOverlay = () => {
    if (st.overlay) return;
    const box = document.createElement('div');
    box.id = '__profoxGesture';
    box.setAttribute('aria-hidden', 'true');
    Object.assign(box.style, { position: 'fixed', inset: '0', zIndex: '2147483647', pointerEvents: 'none',
      display: 'none', opacity: '1', transition: REDUCE ? 'none' : 'opacity .18s ease' });
    const svg = document.createElementNS('http://www.w3.org/2000/svg', 'svg');
    svg.setAttribute('width', '100%');
    svg.setAttribute('height', '100%');
    Object.assign(svg.style, { position: 'absolute', inset: '0', overflow: 'visible' });
    const makePoly = () => {
      const p = document.createElementNS('http://www.w3.org/2000/svg', 'polyline');
      p.setAttribute('fill', 'none');
      p.style.strokeLinecap = 'round';
      p.style.strokeLinejoin = 'round';
      return p;
    };
    // Dunkler Halo darunter: Kontrast auch auf hellen Seiten.
    const halo = makePoly();
    halo.style.stroke = 'rgba(0,0,0,.45)';
    halo.style.strokeWidth = '7';
    const poly = makePoly();
    poly.style.strokeWidth = '3';
    const dhalo = document.createElementNS('http://www.w3.org/2000/svg', 'circle');
    dhalo.setAttribute('r', '8');
    dhalo.style.fill = 'rgba(0,0,0,.35)';
    const dot = document.createElementNS('http://www.w3.org/2000/svg', 'circle');
    dot.setAttribute('r', '5');
    svg.append(halo, poly, dhalo, dot);
    box.append(svg);
    (document.body || document.documentElement).append(box);
    st.overlay = box; st.halo = halo; st.poly = poly; st.dot = dot; st.dhalo = dhalo;
  };
  const draw = () => {
    ensureOverlay();
    clearTimeout(st.hideTimer);
    const pts = st.pts.map((p) => p[0] + ',' + p[1]).join(' ');
    st.overlay.style.display = 'block';
    st.overlay.style.opacity = '1';
    st.halo.setAttribute('points', pts);
    st.poly.setAttribute('points', pts);
    // Akzent kann sich per Theme-Wechsel ändern; Farben per CSSOM (keine Präsentationsattribute).
    st.poly.style.stroke = accent();
    st.dot.style.fill = accent();
    const last = st.pts[st.pts.length - 1];
    for (const c of [st.dot, st.dhalo]) {
      c.setAttribute('cx', String(last[0]));
      c.setAttribute('cy', String(last[1]));
    }
  };
  const hide = (fade) => {
    if (!st.overlay) return;
    clearTimeout(st.hideTimer);
    if (!fade || REDUCE) {
      st.overlay.style.opacity = '0';
      st.overlay.style.display = 'none';
      return;
    }
    st.overlay.style.opacity = '0';
    st.hideTimer = setTimeout(() => { if (st.overlay) st.overlay.style.display = 'none'; }, 200);
  };
  const finish = (pts) => {
    const cfg = window.__profoxShortcutCfg || {};
    const seq = ProfoxShortcuts.gestureDirection(pts, minMove());
    const action = ProfoxShortcuts.gestureAction(cfg.gestures || {}, seq);
    if (action) window.__profoxRunAction && window.__profoxRunAction(action);
  };
  const cancel = () => { st.down = false; st.active = false; st.pts = []; hide(false); };
  window.addEventListener('mousedown', (e) => {
    if (e.button !== 2) return;
    st.suppressUntil = 0;
    st.down = true; st.active = false; st.x0 = e.clientX; st.y0 = e.clientY;
    st.pts = [[e.clientX, e.clientY]];
  }, true);
  window.addEventListener('mousemove', (e) => {
    if (!st.down) return;
    if (typeof e.buttons === 'number' && (e.buttons & 2) === 0) { cancel(); return; }
    const p = [e.clientX, e.clientY];
    const last = st.pts[st.pts.length - 1];
    if (last && Math.abs(last[0] - p[0]) + Math.abs(last[1] - p[1]) < 3) return;
    st.pts.push(p);
    if (st.pts.length > 600) st.pts.splice(0, st.pts.length - 600);
    if (!st.active && Math.hypot(p[0] - st.x0, p[1] - st.y0) >= minMove()) st.active = true;
    if (st.active) draw();
  }, true);
  window.addEventListener('mouseup', (e) => {
    if (e.button !== 2 || !st.down) return;
    const pts = st.pts, active = st.active;
    st.down = false; st.active = false; st.pts = [];
    if (!active) { hide(false); return; } // normaler Rechtsklick -> Kontextmenü
    st.suppressUntil = Date.now() + 500;
    finish(pts);
    hide(true);
  }, true);
  window.addEventListener('contextmenu', (e) => {
    // Manche Engines feuern contextmenu vor mouseup: Geste hier abschließen und Menü unterdrücken.
    if (st.down && st.active) {
      const pts = st.pts;
      st.down = false; st.active = false; st.pts = [];
      st.suppressUntil = Date.now() + 500;
      e.preventDefault(); e.stopImmediatePropagation();
      finish(pts);
      hide(true);
      return;
    }
    if (st.suppressUntil && Date.now() <= st.suppressUntil) {
      e.preventDefault(); e.stopImmediatePropagation();
      st.suppressUntil = 0;
    }
  }, true);
  window.addEventListener('keydown', (e) => {
    if (e.key === 'Escape' && st.down) {
      // Escape bricht die Geste ab und unterdrückt das Kontextmenü beim Loslassen.
      st.suppressUntil = Date.now() + 5000;
      cancel();
    }
  }, true);
  // Fenster-/iframe-Verlassen (iframe-mouseleave) bricht die Geste ab.
  document.addEventListener('mouseout', (e) => {
    if (!st.down) return;
    const rt = e.relatedTarget;
    if (!rt || (rt.tagName && rt.tagName === 'IFRAME')) cancel();
  }, true);
  window.addEventListener('blur', () => { if (st.down) cancel(); }, true);
})();
// Ende Maus-Gesten

// Eigene Video-/Audio-Steuerung für direkt geöffnete Mediendateien (file://…mp4/.webm/.mp3):
// WebView2 rendert dann eine Generator-Seite mit genau einem <video>/<audio>. Normale Webseiten
// mit eingebetteten Medien bleiben unberührt. Optik wie Find-/Reader-Overlay (Radius 10,
// Montserrat/Segoe, Glas-Fläche dunkel/hell).
(() => {
  const BAR_ID = '__profoxMediaBar';
  const HIDE_MS = 2500;
  const POLL_MS = 150;
  const MAX_POLLS = 40;
  const SEEK_STEP = 5;
  const VOL_STEP = 0.05;
  const SPEEDS = [1, 1.5, 2];
  // Statische Icon-Pfade (24x24, stroke=currentColor) – niemals Fremddaten.
  const ICONS = {
    play: '<path d="M8 5v14l11-7z" fill="currentColor" stroke="none"/>',
    pause: '<path d="M7 5h4v14H7zM13 5h4v14h-4z" fill="currentColor" stroke="none"/>',
    vol: '<path d="M4 9v6h4l5 4V5L8 9z"/><path d="M16 8.5a5 5 0 0 1 0 7"/><path d="M18.5 6a8.5 8.5 0 0 1 0 12"/>',
    muted: '<path d="M4 9v6h4l5 4V5L8 9z"/><path d="m16 9 5 6M21 9l-5 6"/>',
    pip: '<rect x="3" y="5" width="18" height="14" rx="2"/><rect x="12" y="12" width="7" height="5" rx="1"/>',
    fullscreen: '<path d="M4 9V4h5M20 9V4h-5M4 15v5h5M20 15v5h-5"/>',
    exitfullscreen: '<path d="M9 4v5H4M15 4v5h5M9 20v-5H4M15 20v-5h5"/>',
  };
  // Reine Helfer (auch von scripts/test-mediaplayer.mjs getestet).
  window.__profoxMediaFmtTime = (sec) => {
    const s = Number(sec);
    if (!Number.isFinite(s) || s < 0) return '00:00';
    const t = Math.floor(s);
    const m = Math.floor(t / 60), r = t % 60;
    return String(m).padStart(2, '0') + ':' + String(r).padStart(2, '0');
  };
  window.__profoxMediaTimeToPct = (cur, dur) => {
    const c = Number(cur), d = Number(dur);
    if (!Number.isFinite(d) || d <= 0 || !Number.isFinite(c) || c <= 0) return 0;
    return Math.max(0, Math.min(100, (c / d) * 100));
  };
  window.__profoxMediaPctToTime = (pct, dur) => {
    const p = Number(pct), d = Number(dur);
    if (!Number.isFinite(d) || d <= 0 || !Number.isFinite(p) || p <= 0) return 0;
    return Math.max(0, Math.min(d, (Math.min(100, p) / 100) * d));
  };
  const isMediaContentType = () => {
    const ct = String(document.contentType || '').trim().toLowerCase();
    return ct.indexOf('video/') === 0 || ct.indexOf('audio/') === 0;
  };
  const isNoise = (el) => /^(SCRIPT|STYLE|LINK|META|TEMPLATE|NOSCRIPT)$/i.test((el && el.tagName) || '');
  // Mediendokument (Content-Type) oder minimale Seite mit genau einem Medium als einziger Struktur.
  window.__profoxMediaFind = () => {
    const all = Array.from(document.querySelectorAll('video, audio'));
    if (isMediaContentType()) return all[0] || null;
    if (all.length !== 1) return null;
    const m = all[0];
    const body = document.body;
    if (!body) return null;
    const kids = Array.from(body.children || []).filter((c) => !isNoise(c));
    if (kids.length !== 1) return null;
    const k = kids[0];
    if (k === m) return m;
    if (!/^(DIV|MAIN|SECTION|ARTICLE|FIGURE)$/i.test(k.tagName || '') || !k.contains(m)) return null;
    if ((k.textContent || '').trim().length > 200) return null;
    // Wrapper darf neben dem Medium nur <source>/<track> und minimales Beiwerk enthalten.
    const foreign = Array.from(k.querySelectorAll('*')).filter((el) => el !== m && !m.contains(el) &&
      !/^(SOURCE|TRACK|BR|WBR)$/i.test(el.tagName || ''));
    return foreign.length <= 2 ? m : null;
  };

  const mount = (media) => {
    if (!media || !document.body) return false;
    if (document.getElementById(BAR_ID)) return true;
    media.controls = false;
    try { media.removeAttribute('controls'); } catch (_) {}

    const dark = !(window.matchMedia && window.matchMedia('(prefers-color-scheme: light)').matches);
    const accent = () => window.__profoxAccent || '#60cdff';
    const base = dark ? 'rgba(28,28,30,.99)' : 'rgba(249,249,249,.99)';
    const bg = (dark ? 'linear-gradient(180deg, rgba(255,255,255,.04), transparent 55%), '
      : 'linear-gradient(180deg, rgba(0,0,0,.03), transparent 55%), ') + base;
    const fg = dark ? '#fff' : 'rgba(0,0,0,.8956)';
    const stroke = dark ? 'rgba(255,255,255,.1)' : 'rgba(0,0,0,.1)';
    const hover = dark ? 'rgba(255,255,255,.1)' : 'rgba(0,0,0,.06)';
    const track = dark ? 'rgba(255,255,255,.24)' : 'rgba(0,0,0,.2)';

    const host = document.createElement('div');
    host.id = BAR_ID;
    const sr = host.attachShadow ? host.attachShadow({ mode: 'open' }) : host;
    const style = document.createElement('style');
    style.textContent =
      ':host { all: initial; }' +
      '.wrap { position: fixed; left: 50%; bottom: 16px; transform: translateX(-50%);' +
      ' width: min(760px, calc(100vw - 32px)); box-sizing: border-box; z-index: 2147483647;' +
      ' display: flex; align-items: center; gap: 6px 10px; flex-wrap: wrap; padding: 8px 12px;' +
      ' border-radius: 10px; border: 1px solid ' + stroke + '; background: ' + bg + ';' +
      ' color: ' + fg + '; box-shadow: 0 12px 32px rgba(0,0,0,.45);' +
      ' font: 12px "Montserrat","Segoe UI",system-ui,sans-serif;' +
      ' --accent: ' + accent() + '; --fill: 0%; transition: opacity .18s ease; }' +
      '.wrap button { border: 0; background: none; color: inherit; width: 32px; height: 32px;' +
      ' padding: 0; border-radius: 6px; display: grid; place-items: center; cursor: pointer; flex: none; }' +
      '.wrap button:hover { background: ' + hover + '; }' +
      '.wrap button:focus-visible, .wrap input:focus-visible { outline: 2px solid var(--accent); outline-offset: 2px; }' +
      '.wrap svg { width: 18px; height: 18px; display: block; }' +
      '.wrap button.speed { width: auto; min-width: 38px; padding: 0 6px;' +
      ' font: 600 12px "Montserrat","Segoe UI",system-ui,sans-serif; }' +
      '.time { font-variant-numeric: tabular-nums; white-space: nowrap; opacity: .86; min-width: 88px; text-align: center; }' +
      '.seek { flex: 1 1 160px; min-width: 120px; }' +
      '.vol { width: 84px; flex: none; }' +
      '.wrap input[type=range] { -webkit-appearance: none; appearance: none; height: 20px; margin: 0; padding: 0;' +
      ' background: transparent; cursor: pointer; }' +
      '.wrap input[type=range]::-webkit-slider-runnable-track { height: 4px; border-radius: 2px;' +
      ' background: linear-gradient(90deg, var(--accent) var(--fill), ' + track + ' var(--fill)); }' +
      '.wrap input[type=range]::-webkit-slider-thumb { -webkit-appearance: none; width: 12px; height: 12px;' +
      ' margin-top: -4px; border-radius: 50%; background: var(--accent); border: 0; }' +
      '@media (forced-colors: active) {' +
      ' .wrap button { border: 1px solid ButtonBorder; }' +
      ' .wrap button:focus-visible, .wrap input:focus-visible { outline: 2px solid Highlight; outline-offset: 2px; }' +
      '}';
    sr.appendChild(style);

    const makeIcon = (name) => {
      const svg = document.createElementNS ? document.createElementNS('http://www.w3.org/2000/svg', 'svg')
        : document.createElement('svg');
      svg.setAttribute('viewBox', '0 0 24 24');
      svg.setAttribute('aria-hidden', 'true');
      svg.setAttribute('focusable', 'false');
      svg.setAttribute('fill', 'none');
      svg.setAttribute('stroke', 'currentColor');
      svg.setAttribute('stroke-width', '2');
      svg.setAttribute('stroke-linecap', 'round');
      svg.setAttribute('stroke-linejoin', 'round');
      svg.innerHTML = ICONS[name] || '';
      return svg;
    };
    const setIcon = (btn, name) => {
      btn.textContent = '';
      btn.appendChild(makeIcon(name));
    };
    const mkBtn = (name, label, fn, cls) => {
      const b = document.createElement('button');
      b.type = 'button';
      if (cls) b.className = cls;
      b.setAttribute('aria-label', label);
      b.title = label;
      b.appendChild(makeIcon(name));
      b.addEventListener('click', fn);
      return b;
    };
    const mkRange = (label, cls, min, max, step) => {
      const r = document.createElement('input');
      r.type = 'range';
      if (cls) r.className = cls;
      r.min = String(min);
      r.max = String(max);
      r.step = String(step);
      r.setAttribute('aria-label', label);
      return r;
    };

    const wrap = document.createElement('div');
    wrap.className = 'wrap';
    wrap.setAttribute('role', 'toolbar');
    wrap.setAttribute('aria-label', 'Mediensteuerung');
    const playBtn = mkBtn('play', 'Wiedergabe (Leertaste)', () => togglePlay());
    const seek = mkRange('Wiedergabeposition', 'seek', 0, 100, 0.01);
    seek.value = '0';
    const timeEl = document.createElement('span');
    timeEl.className = 'time';
    const muteBtn = mkBtn('vol', 'Ton ausschalten (M)', () => toggleMute());
    const volEl = mkRange('Lautstärke', 'vol', 0, 100, 1);
    volEl.value = '100';
    const speedBtn = document.createElement('button');
    speedBtn.type = 'button';
    speedBtn.className = 'speed';
    speedBtn.textContent = '1×';
    speedBtn.setAttribute('aria-label', 'Wiedergabegeschwindigkeit: 1×');
    speedBtn.title = 'Wiedergabegeschwindigkeit';
    speedBtn.addEventListener('click', () => cycleSpeed());
    const pipSupported = !!media.tagName && media.tagName.toUpperCase() === 'VIDEO' && !!document.pictureInPictureEnabled;
    const pipBtn = pipSupported ? mkBtn('pip', 'Bild-in-Bild', () => togglePip()) : null;
    const fsBtn = mkBtn('fullscreen', 'Vollbild (F)', () => toggleFullscreen());
    wrap.appendChild(playBtn);
    wrap.appendChild(seek);
    wrap.appendChild(timeEl);
    wrap.appendChild(muteBtn);
    wrap.appendChild(volEl);
    wrap.appendChild(speedBtn);
    if (pipBtn) wrap.appendChild(pipBtn);
    wrap.appendChild(fsBtn);
    sr.appendChild(wrap);
    (document.body || document.documentElement).appendChild(host);

    let hideTimer = 0;
    let hovering = false;
    let barFocus = false;
    let dragging = false;
    let seeking = false;
    let volumeDrag = false;

    const hide = () => {
      wrap.style.opacity = '0';
      wrap.style.pointerEvents = 'none';
    };
    const scheduleHide = () => {
      clearTimeout(hideTimer);
      hideTimer = 0;
      if (media.paused || hovering || barFocus || dragging || seeking) return;
      hideTimer = setTimeout(() => {
        hideTimer = 0;
        if (!media.paused && !hovering && !barFocus && !dragging && !seeking) hide();
      }, HIDE_MS);
    };
    const show = () => {
      wrap.style.opacity = '1';
      wrap.style.pointerEvents = 'auto';
      scheduleHide();
    };

    const paintFill = (el) => {
      const v = Number(el.value);
      const pct = Number.isFinite(v) ? Math.max(0, Math.min(100, v)) : 0;
      el.style.setProperty('--fill', pct + '%');
    };
    const syncPlay = () => {
      const paused = !!media.paused;
      setIcon(playBtn, paused ? 'play' : 'pause');
      const label = paused ? 'Wiedergabe (Leertaste)' : 'Pause (Leertaste)';
      playBtn.setAttribute('aria-label', label);
      playBtn.title = label;
      if (paused) show(); else scheduleHide();
    };
    const syncTime = () => {
      const dur = Number.isFinite(media.duration) ? media.duration : 0;
      if (!seeking) {
        const pct = window.__profoxMediaTimeToPct(media.currentTime, dur);
        seek.value = String(Math.round(pct * 100) / 100);
        paintFill(seek);
      }
      timeEl.textContent = window.__profoxMediaFmtTime(media.currentTime) + ' / ' + window.__profoxMediaFmtTime(dur);
      seek.setAttribute('aria-valuetext', timeEl.textContent);
    };
    const syncVolume = () => {
      const vol = media.muted ? 0 : Math.round((Number.isFinite(media.volume) ? media.volume : 1) * 100);
      if (!volumeDrag) {
        volEl.value = String(vol);
        paintFill(volEl);
      }
      volEl.setAttribute('aria-valuetext', vol + '%');
      const silent = !!media.muted || vol === 0;
      setIcon(muteBtn, silent ? 'muted' : 'vol');
      const label = media.muted ? 'Ton einschalten (M)' : 'Ton ausschalten (M)';
      muteBtn.setAttribute('aria-label', label);
      muteBtn.title = label;
    };
    const syncSpeed = () => {
      const r = Number(media.playbackRate) || 1;
      const txt = (Number.isInteger(r) ? String(r) : String(r).replace('.', ',')) + '×';
      speedBtn.textContent = txt;
      speedBtn.setAttribute('aria-label', 'Wiedergabegeschwindigkeit: ' + txt);
      speedBtn.title = 'Wiedergabegeschwindigkeit: ' + txt;
    };
    const syncFs = () => {
      const on = !!(document.fullscreenElement || document.webkitFullscreenElement);
      setIcon(fsBtn, on ? 'exitfullscreen' : 'fullscreen');
      const label = on ? 'Vollbild beenden (F)' : 'Vollbild (F)';
      fsBtn.setAttribute('aria-label', label);
      fsBtn.title = label;
    };

    const togglePlay = () => {
      if (media.paused) {
        const fail = (e) => {
          if (window.__profoxToast) window.__profoxToast('error', 'Media', 'Wiedergabe fehlgeschlagen: ' + String((e && e.message) || e));
        };
        try {
          const p = media.play();
          if (p && p.then) p.then(null, fail);
        } catch (e) { fail(e); }
      } else {
        try { media.pause(); } catch (_) {}
      }
    };
    const seekTo = (t) => {
      const dur = Number.isFinite(media.duration) ? media.duration : Infinity;
      try { media.currentTime = Math.max(0, Math.min(dur, t)); } catch (_) {}
    };
    const seekBy = (delta) => {
      seekTo((Number(media.currentTime) || 0) + delta);
      syncTime();
    };
    const setVolume = (v) => {
      const n = Math.max(0, Math.min(1, Math.round(v * 100) / 100));
      media.muted = false;
      try { media.volume = n; } catch (_) {}
      syncVolume();
    };
    const toggleMute = () => {
      media.muted = !media.muted;
      if (!media.muted && media.volume === 0) { try { media.volume = 0.5; } catch (_) {} }
      syncVolume();
    };
    const cycleSpeed = () => {
      const r = Number(media.playbackRate) || 1;
      const i = SPEEDS.indexOf(r);
      const next = SPEEDS[(i + 1) % SPEEDS.length];
      try { media.playbackRate = next; } catch (_) {}
      syncSpeed();
    };
    const togglePip = () => {
      if (typeof window.__profoxTogglePip === 'function') { window.__profoxTogglePip(); return; }
      try {
        if (document.pictureInPictureElement) {
          const p = document.exitPictureInPicture();
          if (p && p.catch) p.catch(() => {});
        } else if (media.requestPictureInPicture) {
          const p = media.requestPictureInPicture();
          if (p && p.catch) p.catch(() => {});
        }
      } catch (_) {}
    };
    const toggleFullscreen = () => {
      try {
        const on = !!(document.fullscreenElement || document.webkitFullscreenElement);
        if (on) {
          const fn = document.exitFullscreen || document.webkitExitFullscreen;
          const p = fn && fn.call(document);
          if (p && p.catch) p.catch(() => {});
        } else {
          const t = document.documentElement || document.body;
          const fn = t && (t.requestFullscreen || t.webkitRequestFullscreen);
          if (fn) {
            const p = fn.call(t);
            if (p && p.catch) p.catch(() => {});
          }
        }
      } catch (_) {}
    };

    seek.addEventListener('input', () => {
      seeking = true;
      const dur = Number.isFinite(media.duration) ? media.duration : 0;
      try { media.currentTime = window.__profoxMediaPctToTime(seek.value, dur); } catch (_) {}
      paintFill(seek);
      timeEl.textContent = window.__profoxMediaFmtTime(media.currentTime) + ' / ' + window.__profoxMediaFmtTime(dur);
      show();
    });
    seek.addEventListener('change', () => { seeking = false; scheduleHide(); });
    seek.addEventListener('pointerdown', () => { seeking = true; show(); });
    volEl.addEventListener('input', () => {
      volumeDrag = true;
      setVolume((Number(volEl.value) || 0) / 100);
      paintFill(volEl);
      show();
    });
    volEl.addEventListener('change', () => { volumeDrag = false; scheduleHide(); });
    volEl.addEventListener('pointerdown', () => { volumeDrag = true; show(); });
    window.addEventListener('pointerup', () => {
      if (!dragging && !seeking && !volumeDrag) return;
      dragging = false; seeking = false; volumeDrag = false;
      scheduleHide();
    }, true);

    wrap.addEventListener('pointerenter', () => { hovering = true; show(); });
    wrap.addEventListener('pointerleave', () => { hovering = false; scheduleHide(); });
    wrap.addEventListener('focusin', () => { barFocus = true; show(); });
    wrap.addEventListener('focusout', () => { barFocus = false; scheduleHide(); });
    wrap.addEventListener('pointerdown', () => { dragging = true; show(); });

    const onActivity = () => { show(); };
    document.addEventListener('mousemove', onActivity, true);
    document.addEventListener('pointerdown', onActivity, true);
    document.addEventListener('touchstart', onActivity, true);
    media.addEventListener('mouseenter', onActivity);
    document.addEventListener('mouseleave', () => { if (!media.paused && !barFocus) hide(); });

    media.addEventListener('play', syncPlay);
    media.addEventListener('playing', syncPlay);
    media.addEventListener('pause', syncPlay);
    media.addEventListener('ended', syncPlay);
    media.addEventListener('loadedmetadata', syncTime);
    media.addEventListener('durationchange', syncTime);
    media.addEventListener('timeupdate', syncTime);
    media.addEventListener('seeked', syncTime);
    media.addEventListener('volumechange', syncVolume);
    media.addEventListener('ratechange', syncSpeed);
    document.addEventListener('fullscreenchange', syncFs);
    document.addEventListener('webkitfullscreenchange', syncFs);

    const editable = (el) => {
      if (!el) return false;
      const tag = el.tagName || '';
      if (tag === 'TEXTAREA' || tag === 'SELECT') return true;
      if (tag === 'INPUT' && el !== seek && el !== volEl) return true;
      return !!(el.isContentEditable || (el.closest && el.closest('[contenteditable="true"],[contenteditable=""]')));
    };
    window.addEventListener('keydown', (e) => {
      if (e.ctrlKey || e.altKey || e.metaKey) return;
      const t = e.target;
      if (editable(t)) return;
      const tag = (t && t.tagName) || '';
      const k = e.key;
      if (tag === 'BUTTON' && (k === ' ' || k === 'Enter')) return;
      if (k === ' ' || k === 'Spacebar') {
        e.preventDefault(); togglePlay(); show();
      } else if (k === 'ArrowLeft' || k === 'ArrowRight') {
        e.preventDefault(); seekBy(k === 'ArrowRight' ? SEEK_STEP : -SEEK_STEP); show();
      } else if (k === 'ArrowUp' || k === 'ArrowDown') {
        e.preventDefault();
        const cur = media.muted ? 0 : (Number(media.volume) || 0);
        setVolume(cur + (k === 'ArrowUp' ? VOL_STEP : -VOL_STEP));
        show();
      } else if (k === 'm' || k === 'M') {
        e.preventDefault(); toggleMute(); show();
      } else if (k === 'f' || k === 'F') {
        e.preventDefault(); toggleFullscreen(); show();
      }
    }, true);

    syncPlay();
    syncTime();
    syncVolume();
    syncSpeed();
    syncFs();
    show();
    return true;
  };

  let watching = false;
  const boot = () => {
    if (document.getElementById(BAR_ID)) return true;
    if (!isMediaContentType()) {
      // Normale Seite: nur prüfen, nie beobachten oder umbauen.
      const m = window.__profoxMediaFind();
      return !!(m && mount(m));
    }
    const m = window.__profoxMediaFind();
    if (m && mount(m)) return true;
    if (!document.body || watching) return false;
    watching = true;
    let polls = 0;
    let timer = 0;
    let observer = null;
    const stop = () => {
      watching = false;
      if (timer) { clearInterval(timer); timer = 0; }
      if (observer) { try { observer.disconnect(); } catch (_) {} observer = null; }
    };
    const attempt = () => {
      if (document.getElementById(BAR_ID)) { stop(); return true; }
      const el = window.__profoxMediaFind();
      if (el && mount(el)) { stop(); return true; }
      return false;
    };
    // Medium kommt bei Mediendokumenten evtl. erst per JS/Stream: begrenzt beobachten.
    if (typeof MutationObserver === 'function' && document.documentElement) {
      try {
        observer = new MutationObserver(() => { attempt(); });
        observer.observe(document.documentElement, { childList: true, subtree: true });
      } catch (_) { observer = null; }
    }
    timer = setInterval(() => {
      polls++;
      if (attempt() || polls >= MAX_POLLS) stop();
    }, POLL_MS);
    return false;
  };
  window.__profoxMediaBoot = boot;
  if (document.readyState === 'loading') document.addEventListener('DOMContentLoaded', boot, { once: true });
  else boot();
  window.addEventListener('load', () => { if (!document.getElementById(BAR_ID)) boot(); }, { once: true });
})();

// Strg + Mausrad (auch Touchpad-Pinch): Zoom über die Shell, in Stufen statt jeden Wheel-Tick.
(() => {
  let acc = 0;
  window.addEventListener('wheel', (e) => {
    if (!e.ctrlKey || !window.ipc) return;
    e.preventDefault();
    e.stopImmediatePropagation();
    acc += e.deltaY;
    if (Math.abs(acc) < 60) return;
    window.ipc.postMessage(acc < 0 ? 'zoomin' : 'zoomout');
    acc = 0;
  }, { capture: true, passive: false });
})();

// Find-in-Page: Treffer hervorheben, zum aktuellen scrollen. q = null behält die Suche,
// '' löscht sie; step 1/-1 springt vor/zurück. Rückgabe [Treffer, aktueller].
window.__profoxFindDo = (q, step) => {
  const F = window.__profoxFind || (window.__profoxFind = { q: null, ranges: [], cur: -1 });
  const paint = () => {
    if (typeof CSS === 'undefined' || !CSS.highlights || typeof Highlight === 'undefined') return;
    if (!F.ranges.length) { CSS.highlights.delete('gfind'); CSS.highlights.delete('gfindcur'); return; }
    if (!document.getElementById('__profoxFindStyle')) {
      const s = document.createElement('style');
      s.id = '__profoxFindStyle';
      s.textContent = '::highlight(gfind){background:#ffd43b;color:#000}::highlight(gfindcur){background:#ff8a2a;color:#000}';
      document.documentElement.append(s);
    }
    CSS.highlights.set('gfind', new Highlight(...F.ranges));
    if (F.cur >= 0) CSS.highlights.set('gfindcur', new Highlight(F.ranges[F.cur]));
  };
  if (q !== null && q !== F.q) {
    F.q = q; F.ranges = []; F.cur = -1;
    const ql = q.toLowerCase();
    if (ql) {
      // documentElement + offene Shadow Roots (Reader-Overlay liegt im Shadow DOM).
      const roots = [];
      const collect = (root) => {
        roots.push(root);
        for (const el of root.querySelectorAll('*')) if (el.shadowRoot) collect(el.shadowRoot);
      };
      collect(document.documentElement);
      for (const root of roots) {
        if (root.host && root.host.id === '__profox_toast_host') continue;
        const w = document.createTreeWalker(root, NodeFilter.SHOW_TEXT);
        let n;
        // Obergrenze: Highlight mit zehntausenden Ranges friert das Webview ein.
        while ((n = w.nextNode()) && F.ranges.length < 1000) {
          if (n.parentElement && n.parentElement.closest('#__profoxFind')) continue;
          const low = n.textContent.toLowerCase();
          let i = 0;
          while ((i = low.indexOf(ql, i)) !== -1 && F.ranges.length < 1000) {
            const r = document.createRange();
            r.setStart(n, i); r.setEnd(n, i + ql.length);
            F.ranges.push(r); i += ql.length;
          }
        }
        if (F.ranges.length >= 1000) break;
      }
    }
  }
  if (!F.ranges.length) { paint(); return [0, 0]; }
  if (F.cur === -1) F.cur = 0;
  else if (step) F.cur = (F.cur + step + F.ranges.length) % F.ranges.length;
  paint();
  const el = F.ranges[F.cur].startContainer.parentElement;
  if (el) el.scrollIntoView({ block: 'center' });
  return [F.ranges.length, F.cur + 1];
};

// Find-Overlay (Ctrl+F): Island-Popover am oberen rechten Rand, im Stil der Browser-Leiste
// (gleiche Tokens wie ui/theme.css: Fläche, Stroke, Radius 10, Blur 22px, Montserrat/Segoe).
window.__profoxFindOpen = () => {
  let box = document.getElementById('__profoxFind');
  if (!box) {
    const dark = !matchMedia('(prefers-color-scheme: light)').matches;
    // Gleiche Tokens wie panelTheme/popBg in ui/chrome.html.
    const base = dark ? 'rgba(28,28,30,.99)' : 'rgba(249,249,249,.99)';
    const bg = (dark ? 'linear-gradient(180deg, rgba(255,255,255,.04), transparent 55%), '
      : 'linear-gradient(180deg, rgba(0,0,0,.03), transparent 55%), ') + base;
    const fg = dark ? '#fff' : 'rgba(0,0,0,.8956)';
    const muted = dark ? 'rgba(255,255,255,.62)' : 'rgba(0,0,0,.62)';
    const stroke = dark ? 'rgba(255,255,255,.08)' : 'rgba(0,0,0,.08)';
    const hover = dark ? 'rgba(255,255,255,.08)' : 'rgba(0,0,0,.055)';
    // Nur die Highlight-Pseudoklassen brauchen ein Stylesheet – der Rest ist inline
    // (robust, unabhängig von CSP/Style-Injection der Seite).
    if (!document.getElementById('__profoxFindStyle')) {
      const s = document.createElement('style');
      s.id = '__profoxFindStyle';
      s.textContent = '::highlight(gfind){background:#ffd43b;color:#000}::highlight(gfindcur){background:#ff8a2a;color:#000}';
      (document.head || document.documentElement).append(s);
    }
    box = document.createElement('div');
    box.id = '__profoxFind';
    box.style.cssText = 'position:fixed;top:8px;right:16px;z-index:2147483647;display:flex;align-items:center;gap:2px;' +
      'height:36px;padding:4px 6px 4px 12px;border-radius:10px;border:1px solid ' + stroke + ';background:' + bg + ';' +
      'color:' + fg + ';box-shadow:0 12px 32px rgba(0,0,0,.45);' +
      'font:14px "Montserrat","Segoe UI",system-ui,sans-serif';
    const inp = document.createElement('input');
    inp.id = '__profoxFindQ';
    inp.placeholder = 'Auf der Seite suchen…';
    inp.spellcheck = false; // Suchfeld: keine Rechtschreibprüfung für Suchbegriffe.
    inp.style.cssText = 'width:200px;background:none;border:0;outline:none;color:inherit;font:inherit';
    const n = document.createElement('span');
    n.id = '__profoxFindN';
    n.style.cssText = 'min-width:40px;text-align:right;color:' + muted + ';font-variant-numeric:tabular-nums';
    const svg = (d) => '<svg viewBox="0 0 24 24" aria-hidden="true" style="width:15px;height:15px;stroke:currentColor;' +
      'fill:none;stroke-width:2;stroke-linecap:round;stroke-linejoin:round">' + d + '</svg>';
    const btn = (icon, title, fn) => {
      const b = document.createElement('button');
      b.innerHTML = svg(icon); b.title = title;
      b.style.cssText = 'border:0;background:none;color:' + muted + ';width:26px;height:26px;border-radius:6px;' +
        'cursor:pointer;display:grid;place-items:center;padding:0';
      b.onmouseenter = () => { b.style.background = hover; b.style.color = fg; };
      b.onmouseleave = () => { b.style.background = 'none'; b.style.color = muted; };
      b.onclick = fn;
      return b;
    };
    const run = (step) => {
      const r = window.__profoxFindDo(inp.value, step) || [0, 0];
      n.textContent = r[0] ? r[1] + '/' + r[0] : '0/0';
    };
    box.__run = run;
    let t = null;
    inp.oninput = () => { clearTimeout(t); t = setTimeout(() => run(0), 120); };
    inp.onkeydown = (e) => {
      if (e.key === 'Enter') { e.preventDefault(); run(e.shiftKey ? -1 : 1); }
      else if (e.key === 'Escape') { e.preventDefault(); window.__profoxFindClose(); }
      e.stopPropagation();
    };
    box.append(inp, n,
      btn('<path d="m18 15-6-6-6 6"/>', 'Vorheriger Treffer (Shift+Enter)', () => run(-1)),
      btn('<path d="m6 9 6 6 6-6"/>', 'Nächster Treffer (Enter)', () => run(1)),
      btn('<path d="M18 6 6 18"/><path d="m6 6 12 12"/>', 'Schließen (Esc)', () => window.__profoxFindClose()));
    (document.body || document.documentElement).append(box);
  }
  box.style.display = 'flex';
  const inp = document.getElementById('__profoxFindQ');
  inp.focus(); inp.select();
  if (inp.value && box.__run) box.__run(0);
};

window.__profoxFindClose = () => {
  const box = document.getElementById('__profoxFind');
  if (box) box.style.display = 'none';
  window.__profoxFindDo('', 0);
};

// Seiten-Kontextmenü: Der WebView2-Default ist deaktiviert, also ein eigenes Menü im
// Browser-Design (wie die übrigen Overlays: dunkel/hell je Systemschema, Segoe/Montserrat).
(() => {
  let menu = null;
  const close = () => { if (menu) { menu.remove(); menu = null; } };
  const dark = !matchMedia('(prefers-color-scheme: light)').matches;
  const colors = () => ({
    bg: dark ? 'rgba(28,28,30,.99)' : 'rgba(249,249,249,.99)',
    fg: dark ? '#fff' : 'rgba(0,0,0,.8956)',
    sub: dark ? 'rgba(255,255,255,.62)' : 'rgba(0,0,0,.62)',
    stroke: dark ? 'rgba(255,255,255,.08)' : 'rgba(0,0,0,.08)',
    hover: dark ? 'rgba(255,255,255,.08)' : 'rgba(0,0,0,.055)',
  });
  const ICONS = {
    back: '<path d="m12 19-7-7 7-7"/><path d="M19 12H5"/>',
    fwd: '<path d="M5 12h14"/><path d="m12 5 7 7-7 7"/>',
    reload: '<path d="M21 12a9 9 0 1 1-9-9c2.52 0 4.93 1 6.74 2.74L21 8"/><path d="M21 3v5h-5"/>',
    copy: '<rect width="14" height="14" x="8" y="8" rx="2"/><path d="M4 16c-1.1 0-2-.9-2-2V4c0-1.1.9-2 2-2h10c1.1 0 2 .9 2 2"/>',
    select: '<path d="M4 7V4h16v3"/><path d="M9 20h6"/><path d="M12 4v16"/>',
    external: '<path d="M15 3h6v6"/><path d="M10 14 21 3"/><path d="M18 13v6a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2V8a2 2 0 0 1 2-2h6"/>',
    translate: '<path d="m5 8 6 6"/><path d="m4 14 6-6 2-3"/><path d="M2 5h12"/><path d="m22 22-5-10-5 10"/><path d="M14 18h6"/>',
    cut: '<circle cx="6" cy="6" r="3"/><path d="M8.12 8.12 12 12"/><path d="M20 4 8.12 15.88"/><circle cx="6" cy="18" r="3"/><path d="M14.8 14.8 20 20"/>',
    paste: '<rect width="8" height="4" x="8" y="2" rx="1"/><path d="M16 4h2a2 2 0 0 1 2 2v14a2 2 0 0 1-2 2H6a2 2 0 0 1-2-2V6a2 2 0 0 1 2-2h2"/>',
  };
  const svg = (d) => '<svg viewBox="0 0 24 24" aria-hidden="true" style="width:15px;height:15px;stroke:currentColor;fill:none;stroke-width:2;stroke-linecap:round;stroke-linejoin:round">' + d + '</svg>';
  const copyText = (text) => {
    if (navigator.clipboard && navigator.clipboard.writeText) {
      navigator.clipboard.writeText(text).catch(() => {});
      return;
    }
    const ta = document.createElement('textarea');
    ta.value = text;
    document.body.append(ta);
    ta.select();
    try { document.execCommand('copy'); } catch (_) {}
    ta.remove();
  };
  const open = (x, y, link, img, sel, editable) => {
    close();
    const C = colors();
    const box = document.createElement('div');
    box.id = '__profoxCtxMenu';
    Object.assign(box.style, { position: 'fixed', zIndex: '2147483646', minWidth: '220px',
      maxWidth: 'min(380px, calc(100vw - 16px))', padding: '6px', borderRadius: '10px',
      background: C.bg, color: C.fg, border: '1px solid ' + C.stroke,
      boxShadow: '0 12px 32px rgba(0,0,0,.45)',
      font: '13px "Montserrat","Segoe UI",system-ui,sans-serif' });
    const add = (label, icon, fn, hint) => {
      const b = document.createElement('button');
      b.type = 'button';
      Object.assign(b.style, { display: 'flex', alignItems: 'center', gap: '10px', width: '100%',
        border: '0', background: 'none', color: 'inherit', padding: '8px 10px', borderRadius: '7px',
        font: 'inherit', textAlign: 'left', cursor: 'pointer' });
      const ic = document.createElement('span');
      ic.style.cssText = 'display:inline-flex;flex:none;color:' + C.sub;
      ic.innerHTML = svg(icon); // statische Pfade, keine Fremddaten
      const tx = document.createElement('span');
      tx.textContent = label;
      tx.style.cssText = 'flex:1;min-width:0;overflow:hidden;text-overflow:ellipsis;white-space:nowrap';
      b.append(ic, tx);
      if (hint) {
        const h = document.createElement('span');
        h.textContent = hint;
        h.style.cssText = 'color:' + C.sub + ';font-size:11px;max-width:130px;overflow:hidden;text-overflow:ellipsis;white-space:nowrap;flex:none';
        b.append(h);
      }
      b.onmouseenter = () => b.style.background = C.hover;
      b.onmouseleave = () => b.style.background = 'none';
      b.onclick = () => { close(); fn(); };
      box.append(b);
    };
    const sep = () => box.append(Object.assign(document.createElement('div'),
      { style: 'height:1px;margin:4px 8px;background:rgba(127,127,127,.25)' }));
    if (link || img) {
      if (link) {
        add('Link in neuem Tab öffnen', ICONS.external,
          () => window.ipc && window.ipc.postMessage('opennewtab ' + link), link);
        add('Link kopieren', ICONS.copy, () => copyText(link));
      } else {
        add('Bild in neuem Tab öffnen', ICONS.external,
          () => window.ipc && window.ipc.postMessage('opennewtab ' + img), img);
        add('Bildadresse kopieren', ICONS.copy, () => copyText(img));
      }
      sep();
    }
    if (sel) {
      add('Kopieren', ICONS.copy, () => { try { document.execCommand('copy'); } catch (_) {} }, sel);
      add('Übersetzen (an Dienst senden)', ICONS.translate,
        () => window.ipc && window.ipc.postMessage('translatetext ' + sel));
      sep();
    }
    if (editable) {
      add('Ausschneiden', ICONS.cut, () => { try { document.execCommand('cut'); } catch (_) {} });
      add('Einfügen', ICONS.paste, () => {
        if (navigator.clipboard && navigator.clipboard.readText) {
          navigator.clipboard.readText()
            .then((t) => document.execCommand('insertText', false, t))
            .catch(() => document.execCommand('paste'));
        } else {
          document.execCommand('paste');
        }
      });
      sep();
    }
    add('Alles auswählen', ICONS.select, () => {
      const ae = document.activeElement;
      if (editable && ae && ae.select) ae.select();
      else window.getSelection().selectAllChildren(document.body);
    });
    sep();
    add('Zurück', ICONS.back, () => history.back());
    add('Vorwärts', ICONS.fwd, () => history.forward());
    add('Neu laden', ICONS.reload, () => location.reload());
    document.documentElement.append(box);
    const r = box.getBoundingClientRect();
    box.style.left = Math.max(4, Math.min(x, innerWidth - r.width - 4)) + 'px';
    box.style.top = Math.max(4, Math.min(y, innerHeight - r.height - 4)) + 'px';
    menu = box;
  };
  document.addEventListener('contextmenu', (e) => {
    if (!(e.target instanceof Element)) return;
    // Eigene Overlays (Find, Reader, Media-Leiste) behalten ihr Verhalten.
    if (e.target.closest('#__profoxFind, #__profoxReader, #__profoxMediaBar')) return;
    e.preventDefault();
    const a = e.target.closest('a[href]');
    const img = e.target.closest('img');
    const href = a && /^(https?:|file:|mailto:)/i.test(a.href) ? a.href : '';
    const src = img ? (img.currentSrc || img.src || '') : '';
    const sel = String(window.getSelection() || '').trim().slice(0, 500);
    const editable = e.target.closest('input, textarea, [contenteditable]') != null;
    open(e.clientX, e.clientY, href, src, sel, editable);
  }, true);
  document.addEventListener('mousedown', (e) => { if (menu && !menu.contains(e.target)) close(); }, true);
  document.addEventListener('keydown', (e) => {
    if (e.key === 'Escape' && menu) { e.preventDefault(); e.stopPropagation(); close(); }
  }, true);
  window.addEventListener('scroll', close, true);
  window.addEventListener('blur', close);
})();

// Lesezeichen-Handlebar: glasige Akzent-Linie am unteren Rand, nach oben ziehbar.
// Ziehen (oder Klick) öffnet das Shelf; beim Öffnen „geht sie rein", sonst federt sie zurück.
let __hb = null, __hbHide = 0, __hbDrag = null, __hbDocked = false;
// Gleiche Outline-Farbe wie das Panel (Shelf), damit die Bar flush sitzt.
const __edge = matchMedia('(prefers-color-scheme: light)').matches ? 'rgba(0,0,0,.1)' : 'rgba(255,255,255,.12)';
// Neutrale Glasfläche statt Akzentfarbe – die Bar soll wie ein Teil des Panels wirken.
const __glass = matchMedia('(prefers-color-scheme: light)').matches ? 'rgba(243,243,243,.85)' : 'rgba(28,27,34,.85)';
const __hideHb = () => {
  if (__hbDrag || __hbDocked) return; // beim Ziehen und gedockt am Panel bleibt sie sichtbar
  clearTimeout(__hbHide);
  __hbHide = setTimeout(() => {
    if (!__hb || __hbDrag) return;
    __hb.style.transform = 'translate(-50%,100%)';
    __hb.style.opacity = '0';
  }, 350);
};
const __showHb = () => {
  if (window.__profoxNoShelf) return; // App-Fenster: keine Lesezeichen-Logik
  if (!__hb) {
    __hb = document.createElement('div');
    __hb.setAttribute('role', 'button');
    __hb.setAttribute('aria-label', 'Lesezeichen öffnen');
    __hb.style.cssText = 'position:fixed;left:50%;bottom:0;width:min(360px,50vw);height:10px;z-index:2147483646;' +
      'transform:translate(-50%,100%);opacity:0;cursor:grab;pointer-events:auto;border-radius:10px 10px 0 0;' +
      'border-top:1px solid ' + __edge + ';' +      'background:linear-gradient(180deg,rgba(255,255,255,.35),rgba(255,255,255,.06) 55%,rgba(255,255,255,0) 100%), ' + __glass + ';' +
      'backdrop-filter:blur(16px) saturate(1.4);-webkit-backdrop-filter:blur(16px) saturate(1.4);' +
      'box-shadow:0 -2px 12px rgba(0,0,0,.18), inset 0 1px 0 rgba(255,255,255,.25);' +
      'transition:transform .16s cubic-bezier(.2,.8,.2,1), opacity .16s ease, height .16s ease;' +
      'touch-action:none;user-select:none;';
    const grip = document.createElement('i');
    grip.style.cssText = 'position:absolute;top:3px;left:50%;transform:translateX(-50%);width:46px;height:3px;' +
      'border-radius:2px;background:rgba(255,255,255,.8);box-shadow:0 0 6px rgba(255,255,255,.45);pointer-events:none;';
    __hb.append(grip);
    __hb.onpointerdown = (e) => {
      e.preventDefault();
      __hb.setPointerCapture(e.pointerId);
      __hbDrag = { y0: e.clientY, dy: 0, target: 0, raf: 0, id: e.pointerId, mode: __hbDocked ? 'down' : 'up' };
      __hb.style.cursor = 'grabbing';
      __hb.style.transition = 'opacity .1s ease';
      clearTimeout(__hbHide);
    };
    // Flüssig mit Widerstand: die Leiste zieht dem Zeiger weich nach statt 1:1 zu kleben.
    __hb.onpointermove = (e) => {
      if (!__hbDrag || e.pointerId !== __hbDrag.id) return;
      __hbDrag.y = e.clientY;
      __hbDrag.target = __hbDrag.mode === 'down'
        ? Math.max(0, Math.min(224, e.clientY - __hbDrag.y0))
        : Math.max(0, Math.min(160, __hbDrag.y0 - e.clientY));
      if (__hbDrag.raf) return;
      const step = () => {
        if (!__hbDrag) return;
        __hbDrag.dy += (__hbDrag.target - __hbDrag.dy) * 0.32;
        if (Math.abs(__hbDrag.target - __hbDrag.dy) < 0.5) {
          __hbDrag.dy = __hbDrag.target;
          __hbDrag.raf = 0;
        } else {
          __hbDrag.raf = requestAnimationFrame(step);
        }
        // Bleibt sichtbar als Teil des Panels: die Bar sitzt auf der Panel-Oberkante wie eine Einkärbung.
        if (__hbDrag.mode === 'down') {
          // Panel runterziehen: die Bar folgt der Panel-Oberkante.
          __hb.style.transform = 'translate(-50%,' + (-224 + __hbDrag.dy) + 'px)';
          if (__hbDrag.dy !== __hbDrag.sent) {
            __hbDrag.sent = __hbDrag.dy;
            try { window.ipc && window.ipc.postMessage('shelfpulldown ' + Math.round(__hbDrag.dy)); } catch (_) {}
          }
          return;
        }
        __hb.style.transform = 'translate(-50%,' + (-__hbDrag.dy) + 'px)';
        __hb.style.height = (10 + Math.min(8, __hbDrag.dy / 12)) + 'px';
        // Shell mitziehen: Shelf folgt der Zieh-Höhe – jeden Frame, damit Panel und Bar auf einer Linie bleiben.
        if (__hbDrag.dy !== __hbDrag.sent) {
          __hbDrag.sent = __hbDrag.dy;
          try { window.ipc && window.ipc.postMessage('shelfpeek ' + Math.round(__hbDrag.dy)); } catch (_) {}
        }
      };
      __hbDrag.raf = requestAnimationFrame(step);
    };
    const endDrag = (e, cancel) => {
      if (!__hbDrag || (e && e.pointerId !== __hbDrag.id)) return;
      const dy = __hbDrag.dy, peeked = !!__hbDrag.sent, mode = __hbDrag.mode;
      __hbDrag = null;
      __hb.style.cursor = 'grab';
      if (mode === 'down') {
        // Panel-Runterziehen losgelassen: weit genug = schließen, sonst wieder andocken.
        try { window.ipc && window.ipc.postMessage('shelfpulldown ' + (dy > 96 ? 224 : 0)); } catch (_) {}
        return;
      }
      if (!cancel && dy > 48) {
        // Weit genug gezogen: Shelf dockt an, die Bar rastet an der Panel-Oberkante ein
        // und bleibt als Akzent-Einkärbung sichtbar (Shelf ist 224 px hoch).
        try { window.ipc && window.ipc.postMessage('shelfrelease 1'); } catch (_) {}
        __hbDocked = true;
        // Kein Weg über das Panel: Position sofort an die Kante, nur Form morpht.
        __hb.style.transition = 'width .18s ease, height .18s ease, border-radius .18s ease';
        __hb.style.transform = 'translate(-50%,-224px)';
        // Keine eigene Linie: die Farbe fließt in die vorhandene Panel-Outline (folgt den runden Ecken).
        try { window.ipc && window.ipc.postMessage('shelfcolor ' + __edge); } catch (_) {}
        __hb.style.transition = 'opacity .18s ease';
        __hb.style.opacity = '0';
      } else if (!cancel && dy < 6) {
        // Kurz getippt: ganz normal öffnen, Bar dockt an der Panel-Oberkante an.
        if (window.ipc) window.ipc.postMessage('shelfopen');
        __hbDocked = true;
        __hb.style.transition = 'width .18s ease, height .18s ease, border-radius .18s ease';
        __hb.style.transform = 'translate(-50%,-224px)';
        // Keine eigene Linie: die Farbe fließt in die vorhandene Panel-Outline (folgt den runden Ecken).
        try { window.ipc && window.ipc.postMessage('shelfcolor ' + __edge); } catch (_) {}
        __hb.style.transition = 'opacity .18s ease';
        __hb.style.opacity = '0';
      } else {
        // Zurückgezogen: Shelf fährt zurück, Handlebar federt an die Kante.
        __hbDocked = false;
        if (peeked) { try { window.ipc && window.ipc.postMessage('shelfrelease 0'); } catch (_) {} }
        __hb.style.transition = 'transform .2s cubic-bezier(.2,.8,.2,1), height .2s ease, opacity .2s ease, width .2s, border-radius .2s';
        __hb.style.transform = 'translate(-50%,0)';
        __hb.style.height = '10px';
        __hb.style.width = 'min(360px,50vw)';
        __hb.style.borderRadius = '10px 10px 0 0';
        __hb.style.background = '';
        __hb.style.boxShadow = '';
        __hb.style.opacity = '1';
      }
    };
    __hb.onpointerup = (e) => endDrag(e);
    __hb.onpointercancel = (e) => endDrag(e, true);
    __hb.onmouseenter = () => clearTimeout(__hbHide);
    __hb.onmouseleave = () => __hideHb();
    document.documentElement.append(__hb);
  }
  clearTimeout(__hbHide);
  requestAnimationFrame(() => {
    if (!__hb) return;
    if (!__hbDrag) __hb.style.height = '10px';
    __hb.style.transform = 'translate(-50%,0)';
    __hb.style.opacity = '1';
  });
};
addEventListener('mousemove', (e) => {
  // Hängengebliebener Drag (Release ging verloren): zurücksetzen.
  if (__hbDrag && !e.buttons) {
    __hbDrag = null;
    if (__hb) {
      __hb.style.height = '10px';
      __hb.style.width = 'min(360px,50vw)';
      __hb.style.borderRadius = '10px 10px 0 0';
      __hb.style.transform = 'translate(-50%,100%)';
      __hb.style.opacity = '0';
    }
  }
  if (__hbDrag) return;
  if (e.clientY > innerHeight - 10) __showHb();
  else if (e.clientY < innerHeight - 48) __hideHb();
}, { passive: true });
// Rand-Hover der Shell (kommt aus dem Chrome-Webview): Bar als Griff zeigen bzw. zur Einkärbung zurück.
window.__hbEdge = (on) => {
  if (!__hb || __hbDrag) return;
  clearTimeout(__hbHide);
  __hb.style.transition = 'height .15s ease, width .15s ease, border-radius .15s ease, opacity .15s ease';
  __hb.style.transform = 'translate(-50%,-224px)';
  __hb.style.borderTopColor = __edge;
  if (on) {
    // Vergrößert sich zur ziehbaren Handlebar.
    __hb.style.opacity = '1';
    __hb.style.width = 'min(360px,50vw)';
    __hb.style.height = '10px';
    __hb.style.borderRadius = '10px 10px 0 0';
  } else {
    // Keine eigene Linie: die Panel-Outline ist die Linie.
    __hb.style.opacity = '0';
  }
};
// Shelf geschlossen (Rust-Signal): die Bar zurück an die Unterkante setzen.
window.__hbRelease = () => {
  __hbDrag = null;
  __hbDocked = false;
  if (!__hb) return;
  __hb.style.transition = 'none';
  __hb.style.width = 'min(360px,50vw)';
  __hb.style.height = '10px';
  __hb.style.borderRadius = '10px 10px 0 0';
  __hb.style.background = '';
  __hb.style.boxShadow = '';
  __hb.style.transform = 'translate(-50%,100%)';
  __hb.style.opacity = '0';
};


// Oberste sichtbare Seitenfarbe an die Leiste melden: sie setzt die Seite oben fort.
// Gradients werden als Farbstopps übernommen – nie rohes CSS der Seite weiterreichen.
const topColor = () => {
  // Was berührt die oberste Kante? Erste deckende Hintergrundfarbe bzw. Gradient des Elements dort.
  for (const x of [4, innerWidth / 2, innerWidth - 4]) {
    let el = document.elementFromPoint(x, 1);
    while (el) {
      const cs = getComputedStyle(el);
      if (cs.backgroundImage.includes('gradient(')) return cs.backgroundImage;
      const c = cs.backgroundColor;
      if (c && c !== 'transparent' && c !== 'rgba(0, 0, 0, 0)') return c;
      el = el.parentElement;
    }
  }
  return getComputedStyle(document.body || document.documentElement).backgroundColor;
};
const normStop = (s) => {
  const m = s.match(/rgba?\(([^)]+)\)/);
  if (!m) return null;
  const p = m[1].split(',').map(Number);
  const a = p.length > 3 ? p[3] : 1;
  return {
    css: a < 1 ? 'rgba(' + p[0] + ',' + p[1] + ',' + p[2] + ',' + a + ')' : 'rgb(' + p[0] + ',' + p[1] + ',' + p[2] + ')',
    lum: 0.2126 * p[0] + 0.7152 * p[1] + 0.0722 * p[2],
    a,
  };
};
const probe = () => {
  const raw = topColor();
  let stops = (/gradient\(/.test(raw) ? raw.match(/rgba?\([^)]*\)/g) || [] : [raw])
    .slice(0, 3).map(normStop).filter(Boolean);
  if (!stops.length) return;
  // Nichts Deckendes gefunden (alpha 0) -> weißer Seitenhintergrund, nicht schwarz.
  if (stops.every((s) => s.a === 0)) stops = [{ css: 'rgb(255,255,255)', lum: 255 }];
  // Mehrere Stopps -> horizontaler Verlauf in der Leiste (volle Palette sichtbar), sonst reine Farbe.
  const col = stops.length > 1
    ? 'linear-gradient(90deg, ' + stops.map((s) => s.css).join(', ') + ')'
    : stops[0].css;
  const now = Date.now();
  // Nur bei echter Änderung melden, aber alle 2 s trotzdem wiederholen
  // (eine verlorene Erstmeldung darf die Leiste nicht dauerhaft einfrieren).
  if (col === probe.last && now - (probe.lastAt || 0) < 2000) return;
  probe.last = col; probe.lastAt = now;
  const lum = stops.reduce((s, x) => s + x.lum, 0) / stops.length;
  if (window.ipc) window.ipc.postMessage('pagebg ' + (lum > 140 ? 1 : 0) + ' ' + col);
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

// Adressfeld erkannt -> Shell zeigt das Autofill-Menü in der Leiste.
// __profoxAddrKind wird auch vom Füll-JS in derselben Seite benutzt.
window.__profoxAddrKind = (el) => {
  if (!el || !el.matches || !el.matches('input, textarea, select')) return '';
  const ac = (el.getAttribute('autocomplete') || '').toLowerCase().split(/\s+/);
  const has = (...keys) => keys.some((k) => ac.includes(k));
  if (has('given-name')) return 'given-name';
  if (has('family-name')) return 'family-name';
  if (has('name')) return 'name';
  if (has('email')) return 'email';
  if (has('tel')) return 'tel';
  if (has('street-address', 'address-line1', 'address-line2')) return 'street-address';
  if (has('postal-code')) return 'postal-code';
  if (has('address-level2')) return 'address-level2';
  if (has('country', 'country-name')) return 'country';
  const type = (el.type || '').toLowerCase();
  const key = ((el.name || '') + ' ' + (el.id || '') + ' ' + (el.placeholder || '')).toLowerCase();
  if (type === 'email' || /\b(e-?mail)\b/.test(key)) return 'email';
  if (type === 'tel' || /\b(phone|tel|telefon|mobile)\b/.test(key)) return 'tel';
  if (/plz|zip|postal|postcode/.test(key)) return 'postal-code';
  if (/\b(city|ort|stadt|town)\b/.test(key)) return 'address-level2';
  if (/\b(country|land|nation)\b/.test(key)) return 'country';
  if (/street|strasse|straße|address|addr\b/.test(key)) return 'street-address';
  if (/\b(vorname|firstname|first-name|given)\b/.test(key)) return 'given-name';
  if (/\b(nachname|lastname|last-name|family|surname)\b/.test(key)) return 'family-name';
  if (/\b(name|fullname|full-name)\b/.test(key) && !/user|host|login/.test(key)) return 'name';
  return '';
};
document.addEventListener('focusin', (e) => {
  if (window.__profoxNoProbe) return;
  const el = e.target;
  const kind = window.__profoxAddrKind(el);
  if (!kind || !el.getClientRects || !el.getClientRects().length) return;
  window.__profoxAddrEl = el;
  // Pro Feld nur einmal fragen, sonst expandiert die Leiste bei jedem Klick erneut.
  const seen = window.__profoxAddrShown || (window.__profoxAddrShown = new WeakSet());
  if (seen.has(el)) return;
  seen.add(el);
  if (window.ipc) window.ipc.postMessage('addrform ' + kind);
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
      translate: '<path d="m5 8 6 6"/><path d="m4 14 6-6 2-3"/><path d="M2 5h12"/><path d="M7 2h1"/><path d="m22 22-5-10-5 10"/><path d="M14 18h6"/>',
    };
    const NAV = '#6cc4ff', EDIT = '#b197fc', COPY = 'rgba(160,160,160,.95)', MARK = '#ffd43b', CMD = '#69db7c';
    const META = {
      'Link im neuen Tab öffnen': ['external', NAV],
      'Link öffnen': ['link', NAV],
      'Link-Adresse kopieren': ['copy', COPY],
      'Bild im neuen Tab öffnen': ['external', NAV],
      'Bild-Adresse kopieren': ['copy', COPY],
      'Kopieren': ['copy', COPY],
      'Übersetzen': ['translate', CMD],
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
    if (sel) {
      item('Kopieren', () => copyText(sel));
      // Nur auf Klick: Text landet in der Zwischenablage, der Dienst bekommt ihn per Query
      // (wenn das Template {text} enthält) oder die Seite.
      item('Übersetzen', () => {
        if (window.ipc) window.ipc.postMessage('translatetext ' + sel.slice(0, __profoxTranslateMax));
      });
      sep();
    }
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

// Reader-Ansicht (Ctrl+Alt+R): Artikel heuristisch extrahieren und in einem eigenen Overlay
// anzeigen. Seiteninhalt wird ausschließlich per textContent übernommen, die Seite selbst
// bleibt unverändert (Schließen entfernt nur das Overlay). Das Overlay lebt in einem
// offenen Shadow DOM, damit Seiten-CSS/-JS es nicht erreichen.
(() => {
  const READER_ID = '__profoxReader';
  const MIN_CHARS = 80;
  const MAX_CANDIDATES = 600;
  const MAX_SCAN_BLOCKS = 400;
  const MAX_SCAN_CHARS = 200000;
  const MAX_TEXT_CHARS = 100000;
  const MAX_WALK_NODES = 4000;
  const NOISE = 'nav,aside,header,footer,form,iframe,script,style,noscript,svg,canvas,button,input,select,textarea,[role="navigation"],[role="complementary"],[role="banner"],[role="contentinfo"],[aria-hidden="true"],.ad,.ads,.advert,.advertisement,.sidebar,.share,.social,.cookie,.newsletter,.related,.comments';
  const ALLOWED = { H1: 1, H2: 1, H3: 1, H4: 1, H5: 1, H6: 1, P: 1, UL: 1, OL: 1, LI: 1, BLOCKQUOTE: 1, PRE: 1, FIGURE: 1, FIGCAPTION: 1, HR: 1 };
  const clean = (s) => String(s || '').replace(/\s+/g, ' ').trim();
  const txt = (el) => (el && el.textContent ? clean(el.textContent) : '');
  const meta = (sel) => {
    const el = document.querySelector(sel);
    if (!el) return '';
    const raw = el.getAttribute('content') || el.getAttribute('datetime') || el.textContent || '';
    return clean(raw).slice(0, 300);
  };
  const safeImg = (el) => {
    // Absolute URL (currentSrc/src) statt relativer src-Angabe – sonst fehlen Bilder im Reader.
    const src = el.currentSrc || el.src || el.getAttribute('src') || '';
    return /^(https?:|data:image\/(png|jpe?g|gif|webp);)/i.test(src) ? src : '';
  };
  // Textmenge minus Linkanteil: Menüs und Teaser mit vielen Links fallen durch.
  const score = (el) => {
    if (!el || !el.querySelectorAll) return 0;
    let chars = 0, links = 0, scanned = 0;
    for (const p of el.querySelectorAll('p, li, blockquote, pre, h2, h3')) {
      if (scanned >= MAX_SCAN_BLOCKS || chars >= MAX_SCAN_CHARS) break;
      scanned++;
      if (p.closest('nav,aside,header,footer,form')) continue;
      const t = txt(p);
      if (t.length < (p.tagName === 'LI' ? 20 : 30)) continue;
      const len = Math.min(t.length, MAX_SCAN_CHARS - chars);
      chars += len;
      const a = p.querySelectorAll('a');
      if (a.length) {
        let al = 0;
        for (const x of a) al += txt(x).length;
        links += Math.min(len, al);
      }
    }
    if (!chars) return 0;
    return chars * (1 - Math.min(0.9, links / chars));
  };
  const pickRoot = () => {
    const cache = new WeakMap();
    const getScore = (el) => {
      if (cache.has(el)) return cache.get(el);
      const s = score(el);
      cache.set(el, s);
      return s;
    };
    const semantic = document.querySelectorAll('article, main, [role="main"], [itemprop="articleBody"], .post-content, .entry-content, .article-content, .article-body');
    let best = null, bestScore = 0, seen = 0;
    for (const el of semantic) {
      if (seen >= MAX_CANDIDATES) break;
      seen++;
      const s = getScore(el);
      if (s > bestScore) { best = el; bestScore = s; }
    }
    if (bestScore >= MIN_CHARS * 2) return best;
    // Fallback: größter Textblock unter div/section (Kandidaten begrenzt, damit die Suche flott bleibt).
    seen = 0;
    for (const el of document.querySelectorAll('div, section')) {
      if (seen >= MAX_CANDIDATES) break;
      if (el.closest('nav,aside,footer,header,form')) continue;
      const len = (el.textContent || '').length;
      if (len < MIN_CHARS || len > MAX_SCAN_CHARS) continue;
      seen++;
      const s = getScore(el);
      if (s > bestScore) { best = el; bestScore = s; }
    }
    if (best && bestScore >= MIN_CHARS) return best;
    return document.body && txt(document.body).length >= MIN_CHARS ? document.body : null;
  };
  const extract = () => {
    const root = pickRoot();
    if (!root) return null;
    const clone = root.cloneNode(true);
    clone.querySelectorAll(NOISE).forEach((n) => n.remove());
    const blocks = [];
    let totalChars = 0, walked = 0;
    const pushText = (tag, el) => {
      if (blocks.length >= MAX_SCAN_BLOCKS || totalChars >= MAX_TEXT_CHARS) return;
      let t;
      if (tag === 'pre') {
        // Code-Blöcke behalten Zeilenumbrüche und Einrückung.
        t = (el.textContent || '').replace(/\r\n?/g, '\n').replace(/^\n+|\s+$/g, '');
      } else {
        t = txt(el);
      }
      if (!t) return;
      const room = MAX_TEXT_CHARS - totalChars;
      if (t.length > room) t = t.slice(0, room);
      blocks.push({ tag, text: t });
      totalChars += t.length;
    };
    const pushImg = (el) => {
      if (blocks.length >= MAX_SCAN_BLOCKS) return;
      const src = safeImg(el);
      if (src) blocks.push({ tag: 'img', src, alt: clean(el.getAttribute('alt')).slice(0, 300) });
    };
    const walk = (node) => {
      for (const child of node.children) {
        if (++walked > MAX_WALK_NODES || blocks.length >= MAX_SCAN_BLOCKS || totalChars >= MAX_TEXT_CHARS) return;
        const tag = child.tagName;
        if (tag === 'IMG') { pushImg(child); }
        else if (ALLOWED[tag]) {
          if (tag === 'UL' || tag === 'OL') {
            for (const li of child.children) if (li.tagName === 'LI') pushText('li', li);
          } else if (tag === 'FIGURE') {
            for (const im of child.querySelectorAll('img')) pushImg(im);
            const cap = child.querySelector('figcaption');
            if (cap) pushText('figcaption', cap);
          } else if (tag === 'HR') {
            if (blocks.length < MAX_SCAN_BLOCKS) blocks.push({ tag: 'hr', text: '' });
          } else {
            pushText(tag.toLowerCase(), child);
          }
        } else {
          walk(child);
        }
      }
    };
    walk(clone);
    if (!blocks.length || totalChars < MIN_CHARS) {
      // Fallback: reiner Text ohne Absatz-Auszeichnung, in Absätze zerlegt.
      blocks.length = 0;
      totalChars = 0;
      const raw = (clone.textContent || '').trim();
      if (raw.length < MIN_CHARS) return null;
      for (const part of raw.slice(0, MAX_TEXT_CHARS).split(/\n\s*\n/)) {
        if (blocks.length >= MAX_SCAN_BLOCKS || totalChars >= MAX_TEXT_CHARS) break;
        let t = clean(part);
        if (!t) continue;
        const room = MAX_TEXT_CHARS - totalChars;
        if (t.length > room) t = t.slice(0, room);
        blocks.push({ tag: 'p', text: t });
        totalChars += t.length;
      }
    }
    if (!blocks.length || totalChars < MIN_CHARS) return null;
    const title = (txt(root.querySelector('h1')) || meta('meta[property="og:title"]') ||
      txt(document.querySelector('h1')) || clean(document.title)).slice(0, 300);
    const author = (meta('meta[name="author"]') || meta('meta[property="article:author"]') ||
      txt(document.querySelector('[rel="author"], [itemprop="author"], .author, .byline'))).slice(0, 300);
    const date = meta('meta[property="article:published_time"]') || meta('meta[name="date"]') ||
      meta('time[datetime]') || meta('time') || '';
    if (blocks.length && blocks[0].tag === 'h1' && blocks[0].text === title) blocks.shift();
    const text = blocks.map((b) => b.text || '').filter(Boolean).join('\n\n');
    return { title, author, date, blocks, text };
  };
  const theme = () => {
    const dark = !matchMedia('(prefers-color-scheme: light)').matches;
    return {
      dark,
      bg: dark ? '#1c1c1e' : '#f9f9f9',
      fg: dark ? '#fff' : 'rgba(0,0,0,.8956)',
      muted: dark ? 'rgba(255,255,255,.62)' : 'rgba(0,0,0,.62)',
      stroke: dark ? 'rgba(255,255,255,.1)' : 'rgba(0,0,0,.1)',
      control: dark ? 'rgba(255,255,255,.34)' : 'rgba(0,0,0,.42)',
      accent: dark ? '#60cdff' : '#0067c0',
      btn: dark ? 'rgba(255,255,255,.07)' : 'rgba(0,0,0,.05)',
      hover: dark ? 'rgba(255,255,255,.14)' : 'rgba(0,0,0,.1)',
    };
  };
  // Zentraler Clipboard-Helfer: wird von der Shell nur benutzt, wenn die Übersetzer-Vorlage
  // kein {text} enthält (Text dann zusätzlich in die Zwischenablage kopieren).
  window.__profoxCopyText = (t) => {
    t = String(t == null ? '' : t);
    try {
      const ta = document.createElement('textarea');
      ta.value = t;
      Object.assign(ta.style, { position: 'fixed', opacity: '0', left: '-9999px' });
      (document.body || document.documentElement).append(ta);
      ta.select();
      try { document.execCommand('copy'); } catch (_) {}
      ta.remove();
      try {
        if (navigator.clipboard && navigator.clipboard.writeText) navigator.clipboard.writeText(t).catch(() => {});
      } catch (_) {}
    } catch (_) {}
  };
  const mkBtn = (label, title, fn, T) => {
    const b = document.createElement('button');
    b.type = 'button';
    b.textContent = label;
    b.title = title;
    b.setAttribute('aria-label', title || label);
    Object.assign(b.style, {
      minHeight: '44px', padding: '8px 14px', borderRadius: '8px',
      border: '1px solid ' + T.control, background: T.btn, color: T.fg,
      font: '600 13px "Montserrat","Segoe UI",system-ui,sans-serif', cursor: 'pointer',
    });
    b.onmouseenter = () => { if (!b.disabled) b.style.background = T.hover; };
    b.onmouseleave = () => { b.style.background = T.btn; };
    b.onclick = fn;
    return b;
  };
  let keys = null, prevFocus = null, scrollLock = null;
  const lockScroll = () => {
    if (scrollLock) return;
    const de = document.documentElement, b = document.body;
    scrollLock = { de: de ? de.style.overflow : '', b: b ? b.style.overflow : '' };
    if (de) de.style.overflow = 'hidden';
    if (b) b.style.overflow = 'hidden';
  };
  const unlockScroll = () => {
    if (!scrollLock) return;
    if (document.documentElement) document.documentElement.style.overflow = scrollLock.de;
    if (document.body) document.body.style.overflow = scrollLock.b;
    scrollLock = null;
  };
  const close = () => {
    const el = document.getElementById(READER_ID);
    if (el) el.remove();
    if (keys) { window.removeEventListener('keydown', keys, true); keys = null; }
    unlockScroll();
    const p = prevFocus;
    prevFocus = null;
    if (p && p.isConnected && p.focus) {
      try { p.focus({ preventScroll: true }); } catch (_) {}
    }
  };
  window.__profoxReaderClose = close;
  const readerFocusables = (sr) => [...sr.querySelectorAll('button:not([disabled]), input:not([disabled]), a[href], [tabindex]:not([tabindex="-1"])')]
    .filter((el) => el.getClientRects().length > 0);
  const attachKeys = (sr) => {
    if (keys) return;
    keys = (e) => {
      // Das Find-Overlay liegt darüber und behandelt Escape/Tab selbst.
      if (e.target && e.target.closest && e.target.closest('#__profoxFind')) return;
      if (e.key === 'Escape') {
        e.preventDefault();
        e.stopImmediatePropagation();
        close();
        return;
      }
      if (e.key !== 'Tab') return;
      const list = readerFocusables(sr);
      if (!list.length) { e.preventDefault(); return; }
      const cur = sr.activeElement;
      const i = list.indexOf(cur);
      if (i < 0) { e.preventDefault(); list[0].focus(); return; }
      if (e.shiftKey && i === 0) { e.preventDefault(); list[list.length - 1].focus(); }
      else if (!e.shiftKey && i === list.length - 1) { e.preventDefault(); list[0].focus(); }
    };
    window.addEventListener('keydown', keys, true);
  };
  const shell = (T) => {
    prevFocus = document.activeElement;
    const host = document.createElement('div');
    host.id = READER_ID;
    Object.assign(host.style, {
      position: 'fixed', inset: '0', zIndex: '2147483646', overflowY: 'auto',
      overscrollBehavior: 'contain',
      background: T.bg, color: T.fg,
      font: '16px "Montserrat","Segoe UI",system-ui,sans-serif',
    });
    const sr = host.attachShadow ? host.attachShadow({ mode: 'open' }) : host;
    const style = document.createElement('style');
    style.textContent =
      'button:focus-visible, input:focus-visible { outline: 2px solid ' + T.accent + '; outline-offset: 2px; }' +
      '::highlight(gfind) { background: #ffd43b; color: #000; }' +
      '::highlight(gfindcur) { background: #ff8a2a; color: #000; }' +
      '@media (forced-colors: active) {' +
      '  button { border-color: ButtonBorder !important; background: ButtonFace !important; color: ButtonText !important; }' +
      '  button:disabled { border-color: GrayText !important; color: GrayText !important; }' +
      '  button:focus-visible, input:focus-visible { outline: 2px solid Highlight !important; outline-offset: 2px; }' +
      '}';
    sr.append(style);
    (document.documentElement || document.body).append(host);
    attachKeys(sr);
    return { host, sr };
  };
  const showNotice = () => {
    const T = theme();
    const { host, sr } = shell(T);
    host.setAttribute('role', 'status');
    host.setAttribute('aria-live', 'polite');
    host.setAttribute('aria-label', 'Reader-Ansicht');
    // Kleine, schwebende Meldung statt Vollbild – die Seite bleibt sichtbar (kein Toggle).
    Object.assign(host.style, {
      inset: 'auto', top: '16px', left: '50%', transform: 'translateX(-50%)',
      width: 'min(440px, calc(100vw - 32px))', overflowY: 'visible',
      display: 'flex', alignItems: 'center', gap: '12px', padding: '12px 14px',
      borderRadius: '10px', border: '1px solid ' + T.control,
      boxShadow: '0 12px 32px rgba(0,0,0,.45)',
    });
    const msg = document.createElement('div');
    msg.textContent = 'Reader-Ansicht nicht möglich: Auf dieser Seite wurde kein Artikeltext gefunden.';
    Object.assign(msg.style, { flex: '1', minWidth: '0', fontSize: '14px', lineHeight: '1.45' });
    const ok = mkBtn('Schließen', 'Meldung schließen (Esc)', close, T);
    sr.append(msg, ok);
    ok.focus();
  };
  const openReader = (data) => {
    lockScroll();
    const T = theme();
    const { sr } = shell(T);
    let size = 18;
    const bar = document.createElement('div');
    Object.assign(bar.style, {
      position: 'sticky', top: '0', zIndex: '2', display: 'flex', alignItems: 'center',
      gap: '8px', flexWrap: 'wrap', padding: '10px 16px', background: T.bg,
      borderBottom: '1px solid ' + T.stroke,
    });
    const label = document.createElement('div');
    label.textContent = 'Reader';
    Object.assign(label.style, { fontWeight: '700', fontSize: '14px', letterSpacing: '.3px', marginRight: 'auto' });
    const col = document.createElement('div');
    Object.assign(col.style, {
      maxWidth: 'min(720px, 68ch)', margin: '0 auto', padding: '32px 24px 80px',
      fontFamily: 'Georgia, "Times New Roman", serif', fontSize: size + 'px',
      lineHeight: '1.75', overflowWrap: 'break-word', userSelect: 'text',
    });
    const minus = mkBtn('A−', 'Schrift verkleinern', () => { size = Math.max(14, size - 2); applySize(); }, T);
    const plus = mkBtn('A+', 'Schrift vergrößern', () => { size = Math.min(32, size + 2); applySize(); }, T);
    const applySize = () => {
      col.style.fontSize = size + 'px';
      minus.disabled = size <= 14;
      plus.disabled = size >= 32;
      minus.style.opacity = minus.disabled ? '.45' : '1';
      plus.style.opacity = plus.disabled ? '.45' : '1';
    };
    const trans = mkBtn('Übersetzen', 'Reader-Text an den Übersetzungsdienst senden (öffnet neuen Tab)', () => {
      // Text an die Shell: kopiert ihn nur in die Zwischenablage, wenn die Vorlage kein {text} hat.
      if (window.ipc) window.ipc.postMessage('translatetext ' + data.text.slice(0, __profoxTranslateMax));
    }, T);
    const closeBtn = mkBtn('Schließen', 'Schließen (Esc)', close, T);
    bar.append(label, minus, plus, trans, closeBtn);
    sr.append(bar);
    if (data.title) {
      const h1 = document.createElement('h1');
      h1.textContent = data.title;
      Object.assign(h1.style, { fontSize: '1.7em', lineHeight: '1.25', margin: '0 0 12px', fontWeight: '700' });
      col.append(h1);
    }
    const by = [data.author, data.date].filter(Boolean).join(' · ');
    if (by) {
      const m = document.createElement('div');
      m.textContent = by;
      Object.assign(m.style, {
        color: T.muted, fontFamily: '"Montserrat","Segoe UI",system-ui,sans-serif',
        fontSize: '14px', margin: '0 0 24px',
      });
      col.append(m);
    }
    let list = null;
    const flushList = () => { if (list) { col.append(list); list = null; } };
    for (const b of data.blocks) {
      if (b.tag === 'li') {
        if (!list) {
          list = document.createElement('ul');
          Object.assign(list.style, { margin: '0 0 1em', paddingLeft: '1.4em' });
        }
        const li = document.createElement('li');
        li.textContent = b.text;
        li.style.margin = '0.3em 0';
        list.append(li);
        continue;
      }
      flushList();
      if (b.tag === 'hr') {
        const hr = document.createElement('hr');
        Object.assign(hr.style, { border: '0', borderTop: '1px solid ' + T.stroke, margin: '1.6em 0' });
        col.append(hr);
        continue;
      }
      if (b.tag === 'img') {
        const img = document.createElement('img');
        img.src = b.src;
        img.alt = b.alt || '';
        img.loading = 'lazy';
        Object.assign(img.style, { display: 'block', maxWidth: '100%', height: 'auto', margin: '1.2em auto', borderRadius: '8px' });
        col.append(img);
        if (b.alt) {
          const cap = document.createElement('div');
          cap.textContent = b.alt;
          Object.assign(cap.style, {
            color: T.muted, fontSize: '13px', textAlign: 'center', marginTop: '-.8em', marginBottom: '1.2em',
            fontFamily: '"Montserrat","Segoe UI",system-ui,sans-serif',
          });
          col.append(cap);
        }
        continue;
      }
      const allowed = ['h1', 'h2', 'h3', 'h4', 'h5', 'h6', 'p', 'blockquote', 'pre', 'figcaption'];
      const tag = allowed.includes(b.tag) ? b.tag : 'p';
      const node = document.createElement(tag);
      node.textContent = b.text;
      if (tag === 'h1' || tag === 'h2') {
        Object.assign(node.style, { fontSize: '1.45em', lineHeight: '1.3', margin: '1.4em 0 .5em', fontWeight: '700' });
      } else if (tag === 'h3') {
        Object.assign(node.style, { fontSize: '1.25em', lineHeight: '1.35', margin: '1.2em 0 .4em', fontWeight: '700' });
      } else if (/^h[4-6]$/.test(tag)) {
        Object.assign(node.style, { fontSize: '1.1em', margin: '1.1em 0 .4em', fontWeight: '700' });
      } else if (tag === 'blockquote') {
        Object.assign(node.style, { margin: '1em 0', paddingLeft: '1em', borderLeft: '3px solid ' + T.accent, color: T.muted, fontStyle: 'italic' });
      } else if (tag === 'pre') {
        Object.assign(node.style, {
          fontFamily: 'Consolas, "Cascadia Mono", monospace', fontSize: '.82em', overflowX: 'auto',
          padding: '12px 14px', background: T.btn, borderRadius: '8px', lineHeight: '1.5',
          whiteSpace: 'pre-wrap', wordBreak: 'break-word',
        });
      } else if (tag === 'figcaption') {
        Object.assign(node.style, { color: T.muted, fontSize: '.8em', textAlign: 'center' });
      } else {
        Object.assign(node.style, { margin: '0 0 1em' });
      }
      col.append(node);
    }
    flushList();
    sr.append(col);
    applySize();
    closeBtn.focus();
  };
  window.__profoxReaderExtract = extract;
  window.__profoxReaderToggle = () => {
    if (document.getElementById(READER_ID)) { close(); return; }
    // Auch intern/Startseite per Ctrl+Alt+R: nur http(s)-Seiten (Boot-Flag setzt Rust).
    if (window.__profoxInternal || (location.protocol !== 'http:' && location.protocol !== 'https:')) {
      if (window.__profoxToast) window.__profoxToast('info', 'Reader-Ansicht', 'Reader-Ansicht ist nur auf Webseiten verfügbar.');
      return;
    }
    let data = null;
    try { data = extract(); } catch (_) { data = null; }
    if (!data) { showNotice(); return; }
    openReader(data);
  };
})();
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

/// Ergebnis eines Datei-Syncs im Thread: gemergte Klone + Report (erst nach Erfolg übernehmen).
struct SyncApplied {
    outcome: sync::Outcome,
    bookmarks: bookmarks::Store,
    workspaces: WorkspaceStore,
    startcfg: serde_json::Value,
    profile: serde_json::Value,
}

enum UserEvent {
    Chrome(String),
    /// IPC der Chrome-Leiste eines Nebenfensters: (Fenster-ID, Nachricht).
    ChromeAt(u64, String),
    Content(u64, String),
    Title(u64, String),
    Favicon(u64, String),
    Loaded(u64, String),
    NavigateNewTab(u64, String),
    /// Ton-Zustand der Tabs abfragen (Lautsprecher-Icon) – WebView2-Event gibt es in den Crates nicht.
    AudioPoll,
    FirefoxImport(Option<firefox::FirefoxData>, Vec<credentials::Login>, String, Option<bookmarks::Store>),
    WebSuggest(u64, String, Vec<String>),
    Downloads,
    /// Fertiger/fehlgeschlagener Download: (ID, Name, "done" | "failed", privat).
    DownloadDone(u32, String, &'static str, bool),
    CredBreach(usize, u32),
    /// Update-Prüfung: Ok((version, notes)) = heruntergeladen, Err("") = aktuell, Err(text) = Fehler.
    Update(Result<(String, String), String>),
    /// PIN-Prüfung/-Einrichtung im Thread: Ok(true) = entsperrt, Ok(false) = falsche PIN, Err = Meldung.
    Pin(Result<bool, String>),
    /// Chromium-/CSV-Import im Thread (Datei-I/O, DPAPI, AES).
    CredImport(Result<Vec<credentials::Login>, String>),
    /// Bitwarden-Status im Thread (Generation, Ergebnis).
    BwStatus(u64, Result<bitwarden::Status, String>),
    /// Bitwarden-Liste im Thread (Generation, Ergebnis).
    BwItems(u64, Result<Vec<bitwarden::Item>, String>),
    /// Bitwarden im Thread: Ok((Session-Key, Liste für Host)) oder Err(Meldung).
    BwUnlock(Result<(bitwarden::Session, Result<Vec<bitwarden::Item>, String>), String>),
    /// `bw lock` im Thread: Fehler werden als Toast gemeldet (lokale Session ist bereits verworfen).
    BwLocked(Result<(), String>),
    /// Sofort-Update im Thread: true = neue exe läuft, alte Instanz kann beenden.
    UpdateInstalled(bool),
    /// Tab-Drop außerhalb: wird nach dem IPC-Callback im Event-Loop verarbeitet (Reentrancy).
    TabDrop(u64, i32, i32),
    /// Chrome-Web-Store-Installation im Thread: Ok(Meldung) oder Err(Fehler).
    ExtDone(Result<String, String>),
    /// Filterlisten-Download im Thread: Ok(Meldung) oder Err(Fehler).
    FiltersDone(Result<String, String>),
    /// Datei-Sync im Thread: Ok(gemergte Klone + Report) oder Err(Fehler).
    SyncDone(Result<SyncApplied, String>),
    /// Seite hat Fullscreen angefordert/verlassen (Video-Fullscreen).
    PageFullscreen(u64, bool),
    /// Ergebnis von ICoreWebView2_3::TrySuspend (Tab-ID, tatsächlich schlafend).
    TabSuspended(u64, bool),
    /// Screenshot-Ergebnis (Tab-ID, Temp-/Zielpfad oder Fehlermeldung) fürs Umbenennen + Toast.
    Screenshot(u64, Result<(PathBuf, PathBuf), String>),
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

/// Offener Bitwarden-Master-Passwort-Dialog: Ziel-Tab und Fenster.
struct BwPending {
    owner: u64, // 0 = Hauptfenster, sonst stabile SubWindow.id
    tab: u64,
    host: String,
    origin: String,
}

/// Laufende asynchrone Status-/Listenabfrage (Ergebnis kommt als UserEvent).
struct BwProbe {
    tab: u64,
    origin: String,
    host: String,
}

/// Einmal-Freigabe aus einem tatsächlich gerenderten Login-Menü eines Tabs.
struct BwGrant {
    tab: u64,
    origin: String,
    token: String,
}

/// Tab-Kontext für das Login-Menü (Glassea nur im Hauptfenster, Bitwarden nur nicht-privat).
struct MenuTarget {
    tab_id: u64,
    w: usize,
    owner: u64,
    private: bool,
    origin: String,
    host: String,
}

struct TabGroup {
    id: u64,
    name: String,
    color: String,
    collapsed: bool,
}

/// Gespeicherte Sitzung (profox-data/session.json): nur Tabs des Hauptfensters.
/// Nebenfenster werden in v0 nicht wiederhergestellt; private Fenster/Tabs nie gespeichert.
#[derive(Serialize, Deserialize)]
struct Session {
    tabs: Vec<SessionTab>,
    active: usize,
}

#[derive(Clone, Serialize, Deserialize)]
pub(crate) struct SessionTab {
    pub(crate) url: String,
    pub(crate) title: String,
    pub(crate) is_start: bool,
}

const DEFAULT_WORKSPACE_ID: &str = "default";
const WORKSPACE_MAX_TABS: usize = 200;
pub(crate) const WORKSPACES_MAX: usize = 50;
const WORKSPACES_MAX_BYTES: u64 = 10 * 1024 * 1024;
const WORKSPACE_NAME_MAX: usize = 40;
const WORKSPACE_UI_PROFILE: &str = "webview-ui";
// Farbpalette für Workspace-Punkte: Standard nutzt den Akzent-Blauton, neue Workspaces rotieren.
const WORKSPACE_COLORS: [&str; 7] =
    ["#60cdff", "#69db7c", "#ffd43b", "#ffa94d", "#f783ac", "#b197fc", "#ff6b6b"];
// Wählbare Workspace-Icons (Namen existieren in der Icon-Map der Leiste).
const WORKSPACE_ICONS: [&str; 12] = [
    "globe", "home", "user", "grid", "folder", "bookmark", "key", "gear", "mask", "palette", "reader", "shield",
];

/// Icon-Name normalisieren: unbekannte/leere Werte fallen auf "globe".
fn normalize_workspace_icon(icon: &str) -> String {
    let i = icon.trim().to_ascii_lowercase();
    WORKSPACE_ICONS
        .iter()
        .find(|x| **x == i)
        .map(|x| x.to_string())
        .unwrap_or_else(|| "globe".to_string())
}

/// Ein Workspace = benannte Tab-Sammlung mit eigener Sitzung und eigenem WebView2-Profil
/// (profox-data/workspaces.json). Private Fenster werden nie hier gespeichert.
#[derive(Clone, Serialize, Deserialize)]
pub(crate) struct Workspace {
    pub(crate) id: String,
    pub(crate) name: String,
    #[serde(default)]
    pub(crate) color: String,
    /// Icon-Name aus WORKSPACE_ICONS (Pill, Listen, Picker); leer = Standard.
    #[serde(default)]
    pub(crate) icon: String,
    #[serde(default)]
    pub(crate) tabs: Vec<SessionTab>,
    #[serde(default)]
    pub(crate) active: usize,
}

#[derive(Clone, Default, Serialize, Deserialize)]
pub(crate) struct WorkspaceStore {
    #[serde(default)]
    pub(crate) workspaces: Vec<Workspace>,
    #[serde(default)]
    pub(crate) active: String,
    /// Monoton steigende ID für neue Workspaces: gelöschte IDs (und ihre Profilordner)
    /// werden nie wiederverwendet.
    #[serde(default)]
    pub(crate) next_id: u64,
}

/// Ergebnis vom Laden der workspaces.json: `existed` steuert die einmalige
/// session.json-Erstmigration, `locked` verhindert das Überschreiben eines Originals,
/// das nicht als `.json.corrupt` gesichert werden konnte.
struct WorkspaceLoad {
    store: WorkspaceStore,
    existed: bool,
    locked: bool,
}

/// Ziel eines Workspace-Wechsels: Ziel-ID, dessen Tabs und aktiver Tab-Index.
#[derive(Clone)]
struct WorkspaceSwitch {
    id: String,
    tabs: Vec<SessionTab>,
    active: usize,
}

fn workspaces_path() -> PathBuf {
    data_dir().join("workspaces.json")
}

pub(crate) fn workspace_id_ok(id: &str) -> bool {
    !id.is_empty() && id.len() <= 32 && id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-')
}

/// Farbe trimmen/normalisieren: "#abc" -> "#aabbcc", Großschreibung -> klein, ohne führendes # erlaubt.
fn normalize_workspace_color(color: &str) -> Option<String> {
    let raw = color.trim().trim_start_matches('#').to_ascii_lowercase();
    if !raw.chars().all(|c| c.is_ascii_hexdigit()) {
        return None;
    }
    match raw.len() {
        3 => {
            let expanded: String = raw.chars().flat_map(|c| [c, c]).collect();
            Some(format!("#{expanded}"))
        }
        6 => Some(format!("#{raw}")),
        _ => None,
    }
}

/// Eigenes WebView2-Profil pro Workspace (eigener Ordner, gleiche Lebensdauer wie das Fenster).
/// Der Standard-Workspace behält `profox-data/webview`, damit bestehende Logins erhalten bleiben.
fn workspace_webview_dir(id: &str) -> PathBuf {
    if id == DEFAULT_WORKSPACE_ID {
        return data_dir().join("webview");
    }
    let safe: String = id
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || *c == '-')
        .take(32)
        .collect();
    let safe = if safe.is_empty() { "x".to_string() } else { safe };
    data_dir().join(format!("webview-ws-{safe}"))
}

/// Eigenes Profil für die Leisten-Webview (unabhängig vom aktiven Workspace).
fn workspace_ui_dir() -> PathBuf {
    data_dir().join(WORKSPACE_UI_PROFILE)
}

fn workspace_pending_delete_path(dir: &std::path::Path) -> PathBuf {
    dir.with_extension("delete")
}

/// Profilordner eines gelöschten Workspace entfernen. Ist er noch von WebView2 gesperrt,
/// wird er in `*.delete` umbenannt und beim nächsten Start in `clean_pending_workspace_dirs()`
/// aufgeräumt (die ID wird ohnehin nie wiederverwendet).
fn remove_workspace_profile(dir: &std::path::Path) -> Result<(), String> {
    if !dir.exists() {
        return Ok(());
    }
    match std::fs::remove_dir_all(dir) {
        Ok(()) => Ok(()),
        Err(e) => {
            let pending = workspace_pending_delete_path(dir);
            if std::fs::rename(dir, &pending).is_ok() {
                let _ = std::fs::remove_dir_all(&pending);
                Ok(())
            } else {
                Err(e.to_string())
            }
        }
    }
}

/// Reste von `webview-ws-<id>.delete` beim Start löschen (best effort).
fn clean_pending_workspace_dirs() {
    let Ok(rd) = std::fs::read_dir(data_dir()) else { return };
    for e in rd.flatten() {
        let name = e.file_name().to_string_lossy().to_string();
        if name.starts_with("webview-ws-") && name.ends_with(".delete") {
            let _ = std::fs::remove_dir_all(e.path());
        }
    }
}

/// Tabs für Workspaces normalisieren (gleiche Limits wie in `ensure`/`save_tabs`).
fn sanitize_workspace_tabs(tabs: Vec<SessionTab>) -> Vec<SessionTab> {
    tabs.into_iter()
        .filter(|t| t.is_start || history_url_ok(&t.url))
        .map(|mut t| {
            t.title = t.title.chars().take(512).collect();
            t.url = t.url.chars().take(4096).collect();
            t
        })
        .take(WORKSPACE_MAX_TABS)
        .collect()
}

impl Workspace {
    fn default_ws() -> Self {
        Workspace {
            id: DEFAULT_WORKSPACE_ID.to_string(),
            name: "Standard".to_string(),
            color: WORKSPACE_COLORS[0].to_string(),
            icon: "globe".to_string(),
            tabs: Vec::new(),
            active: 0,
        }
    }
}

impl WorkspaceStore {
    /// workspaces.json laden (Details: `load_workspaces`).
    fn load(path: &std::path::Path) -> WorkspaceLoad {
        load_workspaces(path)
    }

    /// Standard-Workspace immer vorhanden, IDs eindeutig und pfadsicher, Farben/URLs/Längen
    /// gedeckelt, aktiver Workspace und aktiver Tab gültig.
    pub(crate) fn ensure(&mut self) {
        let mut out: Vec<Workspace> = Vec::new();
        for mut w in std::mem::take(&mut self.workspaces) {
            if !workspace_id_ok(&w.id) || out.iter().any(|x| x.id == w.id) {
                continue;
            }
            w.name = w.name.trim().chars().take(WORKSPACE_NAME_MAX).collect();
            if w.name.is_empty() {
                w.name = if w.id == DEFAULT_WORKSPACE_ID { "Standard".into() } else { w.id.clone() };
            }
            w.color = normalize_workspace_color(&w.color)
                .unwrap_or_else(|| WORKSPACE_COLORS[out.len() % WORKSPACE_COLORS.len()].to_string());
            w.icon = normalize_workspace_icon(&w.icon);
            w.tabs = sanitize_workspace_tabs(w.tabs);
            w.active = if w.tabs.is_empty() { 0 } else { w.active.min(w.tabs.len() - 1) };
            out.push(w);
        }
        if !out.iter().any(|w| w.id == DEFAULT_WORKSPACE_ID) {
            out.insert(0, Workspace::default_ws());
        } else if let Some(pos) = out.iter().position(|w| w.id == DEFAULT_WORKSPACE_ID) {
            if pos != 0 {
                let def = out.remove(pos);
                out.insert(0, def);
            }
        }
        let max_num = out
            .iter()
            .filter_map(|w| w.id.parse::<u64>().ok())
            .max()
            .unwrap_or(0);
        out.truncate(WORKSPACES_MAX);
        self.workspaces = out;
        self.next_id = self.next_id.max(max_num.saturating_add(1)).max(1);
        if !self.workspaces.iter().any(|w| w.id == self.active) {
            self.active = DEFAULT_WORKSPACE_ID.to_string();
        }
    }

    pub(crate) fn unique_name(&self, name: &str, skip_id: Option<&str>) -> String {
        let base: String = name.trim().chars().take(WORKSPACE_NAME_MAX).collect();
        let base = if base.is_empty() { "Workspace".to_string() } else { base };
        let mut n = 1u32;
        loop {
            let suffix = if n == 1 { String::new() } else { format!(" {n}") };
            let keep = WORKSPACE_NAME_MAX.saturating_sub(suffix.chars().count());
            let cand = format!("{}{}", base.chars().take(keep).collect::<String>(), suffix);
            if !self
                .workspaces
                .iter()
                .any(|w| Some(w.id.as_str()) != skip_id && w.name.eq_ignore_ascii_case(&cand))
            {
                return cand;
            }
            n = n.saturating_add(1);
        }
    }

    /// Tabs des aktiven Workspace aktualisieren (ohne Umschalten), mit denselben Limits wie beim Laden.
    fn save_tabs(&mut self, tabs: Vec<SessionTab>, active: usize) {
        let id = self.active.clone();
        if let Some(w) = self.workspaces.iter_mut().find(|w| w.id == id) {
            let tabs = sanitize_workspace_tabs(tabs);
            w.active = if tabs.is_empty() { 0 } else { active.min(tabs.len() - 1) };
            w.tabs = tabs;
        }
    }

    /// Neuen Workspace anlegen: Name eindeutig, ID numerisch + monoton (`next_id`),
    /// vorhandene Profilordner werden nie wiederverwendet.
    fn add(&mut self, name: &str) -> Option<String> {
        self.ensure();
        if self.workspaces.len() >= WORKSPACES_MAX {
            return None;
        }
        let name = self.unique_name(name, None);
        let mut id_n = self.next_id.max(1);
        let id = loop {
            let cand = format!("{id_n}");
            if !self.workspaces.iter().any(|w| w.id == cand) && !workspace_webview_dir(&cand).exists() {
                break cand;
            }
            id_n = id_n.saturating_add(1);
        };
        let n = id.parse::<u64>().unwrap_or(id_n);
        self.next_id = n.saturating_add(1);
        let color = WORKSPACE_COLORS[self.workspaces.len() % WORKSPACE_COLORS.len()].to_string();
        let icon = WORKSPACE_ICONS[self.workspaces.len() % WORKSPACE_ICONS.len()].to_string();
        self.workspaces.push(Workspace {
            id: id.clone(),
            name,
            color,
            icon,
            tabs: Vec::new(),
            active: 0,
        });
        Some(id)
    }

    /// Icon eines Workspace setzen (aus dem Icon-Picker).
    fn set_icon(&mut self, id: &str, icon: &str) -> bool {
        let icon = normalize_workspace_icon(icon);
        if let Some(w) = self.workspaces.iter_mut().find(|w| w.id == id) {
            w.icon = icon;
            return true;
        }
        false
    }

    /// Umbenennen mit derselben Eindeutigkeitsregel wie `add` (eigener Name bleibt erlaubt).
    fn rename(&mut self, id: &str, name: &str) -> bool {
        if name.trim().is_empty() || !self.workspaces.iter().any(|w| w.id == id) {
            return false;
        }
        let unique = self.unique_name(name, Some(id));
        if let Some(w) = self.workspaces.iter_mut().find(|w| w.id == id) {
            w.name = unique;
            return true;
        }
        false
    }

    /// Löschen nur für nicht-aktive, nicht-Standard Workspaces.
    fn remove(&mut self, id: &str) -> bool {
        if id == DEFAULT_WORKSPACE_ID || id == self.active {
            return false;
        }
        let before = self.workspaces.len();
        self.workspaces.retain(|w| w.id != id);
        self.workspaces.len() != before
    }
}

/// workspaces.json laden (max. 10 MiB, max. WORKSPACES_MAX Einträge).
/// Nicht gefunden = frischer Standard-Store (Erstmigration), Parse-/Größen-/Lesefehler
/// sichern das Original als `workspaces.json.corrupt` und starten mit Standard.
fn load_workspaces(path: &std::path::Path) -> WorkspaceLoad {
    let fresh = || {
        let mut store = WorkspaceStore::default();
        store.ensure();
        store
    };
    let meta = match std::fs::metadata(path) {
        Ok(m) => m,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            return WorkspaceLoad { store: fresh(), existed: false, locked: false };
        }
        Err(_) => {
            let locked = !backup_corrupt(path);
            return WorkspaceLoad { store: fresh(), existed: true, locked };
        }
    };
    if meta.len() > WORKSPACES_MAX_BYTES {
        let locked = !backup_corrupt(path);
        return WorkspaceLoad { store: fresh(), existed: true, locked };
    }
    let parsed = std::fs::read_to_string(path)
        .ok()
        .and_then(|s| serde_json::from_str::<WorkspaceStore>(&s).ok());
    match parsed {
        Some(mut store) => {
            store.ensure();
            WorkspaceLoad { store, existed: true, locked: false }
        }
        None => {
            let locked = !backup_corrupt(path);
            WorkspaceLoad { store: fresh(), existed: true, locked }
        }
    }
}

/// Sichert eine kaputte/übergroße JSON-Datei als `.json.corrupt` (bzw. `.json.corrupt.1`,
/// `.json.corrupt.2`, … statt eine vorhandene Sicherung zu überschreiben).
/// true = Original ist gesichert oder nicht mehr vorhanden.
pub(crate) fn backup_corrupt(path: &std::path::Path) -> bool {
    let mut bak = path.with_extension("json.corrupt");
    let mut n = 1;
    while bak.exists() {
        bak = path.with_extension(format!("json.corrupt.{n}"));
        n += 1;
    }
    if std::fs::rename(path, &bak).is_ok() {
        return true;
    }
    if !path.exists() {
        return true;
    }
    if std::fs::copy(path, &bak).is_ok() && (std::fs::remove_file(path).is_ok() || !path.exists()) {
        return true;
    }
    false
}

/// Aktuelle Tabs im Quell-Workspace sichern, Ziel aktivieren und dessen Tabs zurückgeben.
/// Reine Logik ohne Fenster/WebViews (getestet); die UI baut die Tabs danach neu.
fn workspace_switch(
    store: &mut WorkspaceStore,
    current_tabs: Vec<SessionTab>,
    current_active: usize,
    target: &str,
) -> Option<WorkspaceSwitch> {
    if !store.workspaces.iter().any(|w| w.id == target) || store.active == target {
        return None;
    }
    store.save_tabs(current_tabs, current_active);
    store.active = target.to_string();
    let w = store.workspaces.iter().find(|w| w.id == target)?;
    Some(WorkspaceSwitch {
        id: w.id.clone(),
        tabs: w.tabs.clone(),
        active: w.active,
    })
}

/// Darf die aktuelle Tab-Liste in Workspace/Session gespeichert werden?
/// Erst nach abgeschlossenem Start-Restore – sonst überschreibt der synthetische
/// Start-Tab die gespeicherten Tabs des aktiven Workspace.
fn session_save_allowed(session_ready: bool, restore_enabled: bool) -> bool {
    session_ready && restore_enabled
}

/// Speichert Tabs in den aktiven Workspace, aber nur wenn der Start-Restore fertig ist.
/// Auch eine leere Tab-Liste wird geschrieben (Workspace dann leer), statt früh abzubrechen.
fn persist_workspace_tabs(
    store: &mut WorkspaceStore,
    allowed: bool,
    tabs: Vec<SessionTab>,
    active: usize,
) -> bool {
    if !allowed {
        return false;
    }
    store.save_tabs(tabs, active);
    true
}

/// Wechsel mit offenen nicht-privaten Nebenfenstern würde Profile mischen -> ablehnen.
/// Private Fenster (`true`) stören nicht, sie bleiben auf ihrem Wegwerf-Profil.
fn workspace_switch_blocked(private_flags: &[bool]) -> bool {
    private_flags.iter().any(|p| !p)
}

/// Workspace-Liste für Leiste (setWorkspaces) und User-Space-Payload.
/// `current_tabs` = tatsächliche Tab-Zahl des Hauptfensters für den aktiven Workspace.
fn workspaces_json(store: &WorkspaceStore, current_tabs: usize) -> serde_json::Value {
    let list: Vec<serde_json::Value> = store
        .workspaces
        .iter()
        .map(|w| {
            let active = w.id == store.active;
            serde_json::json!({
                "id": w.id,
                "name": w.name,
                "color": w.color,
                "icon": w.icon,
                "tabs": if active { current_tabs } else { w.tabs.len() },
                "active": active,
                "isDefault": w.id == DEFAULT_WORKSPACE_ID,
            })
        })
        .collect();
    serde_json::json!({ "active": store.active, "list": list })
}

/// Zuletzt geschlossener Tab für Ctrl+Shift+T und das Archiv (profox-data/archive.json).
/// Private Tabs werden nie aufgenommen. `win`: 0 = Hauptfenster, sonst Index+1.
#[derive(Clone, Serialize, Deserialize)]
struct ClosedTab {
    url: String,
    title: String,
    is_start: bool,
    win: usize,
}

fn push_closed(stack: &mut Vec<ClosedTab>, tab: ClosedTab) {
    stack.push(tab);
    if stack.len() > CLOSED_MAX {
        stack.drain(..stack.len() - CLOSED_MAX);
    }
}

fn archive_path() -> PathBuf {
    data_dir().join("archive.json")
}

fn load_archive() -> Vec<ClosedTab> {
    let path = archive_path();
    let Ok(s) = std::fs::read_to_string(&path) else { return Vec::new() };
    // Größenlimit: mehr als 1 MiB kann kein legitimes Archiv sein.
    if s.len() > 1_048_576 {
        let _ = std::fs::rename(&path, path.with_extension("json.corrupt"));
        return Vec::new();
    }
    match serde_json::from_str::<Vec<ClosedTab>>(&s) {
        // Nur wieder öffnbare URLs, Längen gedeckelt, Limit wie beim Schreiben.
        Ok(v) => v
            .into_iter()
            .filter(|c| c.is_start || history_url_ok(&c.url))
            .map(|mut c| {
                c.title = c.title.chars().take(512).collect();
                c.url = c.url.chars().take(4096).collect();
                c
            })
            .take(ARCHIVE_MAX)
            .collect(),
        Err(_) => {
            // Kaputte Datei nie still überschreiben: Original als .corrupt behalten.
            let _ = std::fs::rename(&path, path.with_extension("json.corrupt"));
            Vec::new()
        }
    }
}

/// Archiv ist neueste zuerst – die UI braucht keine Index-Umrechnung.
fn push_archive(list: &mut Vec<ClosedTab>, tab: ClosedTab) {
    list.insert(0, tab);
    list.truncate(ARCHIVE_MAX);
}

/// Physische Geometrie von Chrome- und Inhalts-WebView (inkl. DPI-Skalierung).
/// App-Modus und Fullscreen bleiben als eigene Layoutfälle erhalten.
struct LayoutGeom {
    chrome_w: u32,
    chrome_h: u32,
    left: i32,
    top: i32,
    content_w: u32,
    content_h: u32,
    // Split View: rechte Pane (Pane 1); pane1_w == 0 = kein Split.
    pane1_left: i32,
    pane1_w: u32,
}

fn layout_geom(
    w: u32,
    h: u32,
    scale: f64,
    fullscreen: bool,
    expanded: bool,
    app: Option<(f64, bool)>, // (Titelleistenhöhe, Overlay)
    split: bool,
) -> LayoutGeom {
    let px = |v: f64| (v * scale) as u32;
    let (chrome_w, chrome_h, left, top) = if expanded {
        (w, h, 0, 0)
    } else if let Some((tb_h, overlay)) = app {
        let ch = px(tb_h);
        (w, ch, 0, if overlay { 0 } else { ch as i32 })
    } else {
        (w, px(CHROME_H + SHADOW_PAD), 0, if fullscreen { 0 } else { px(CHROME_H) as i32 })
    };
    let full_w = w.saturating_sub(left as u32);
    let content_h = h.saturating_sub(top as u32);
    let usable_w = full_w;
    let (pane0_w, pane1_left, pane1_w) = if split && usable_w >= 2 {
        let half = usable_w / 2;
        (half, left as u32 + half, usable_w - half)
    } else {
        (usable_w, 0, 0)
    };
    LayoutGeom {
        chrome_w,
        chrome_h,
        left,
        top,
        content_w: pane0_w,
        content_h,
        pane1_left: pane1_left as i32,
        pane1_w,
    }
}

/// Split View: zwei Panes pro Fenster (0 = links, 1 = rechts). `pane_active` hält je Pane
/// die aktive Tab-ID; `active` im Fenster ist immer der Tab der `active_pane`.
#[derive(Clone, Copy, Default)]
struct SplitState {
    on: bool,
    active_pane: u8,
    pane_active: [u64; 2],
}

impl SplitState {
    /// Sichtbare Tabs: bei Split beide Panes (Pane 0 zuerst), sonst nur der aktive Tab.
    fn visible(&self, active: u64) -> [u64; 2] {
        if self.on {
            self.pane_active
        } else {
            [active, 0]
        }
    }
}

/// Partner-Tab für die zweite Pane: zuletzt aktiver Tab außer `active`, sonst None.
fn split_partner(tabs: &[(u64, Instant)], active: u64) -> Option<u64> {
    tabs.iter()
        .filter(|(id, _)| *id != active)
        .max_by_key(|(_, last)| *last)
        .map(|(id, _)| *id)
}

/// Partner-Wahl für `cc:split [tabid]`: explizit gewünschter Tab (falls vorhanden und nicht
/// der aktive), sonst zuletzt aktiver anderer Tab.
fn choose_split_partner(tabs: &[(u64, Instant)], active: u64, explicit: Option<u64>) -> Option<u64> {
    explicit
        .filter(|id| *id != active && tabs.iter().any(|(tid, _)| tid == id))
        .or_else(|| split_partner(tabs, active))
}

/// Split-Zustand nach Tab-Änderungen (Schließen/Verschieben) reparieren.
/// `tabs`: (Tab-ID, Pane). Leere Pane beendet den Split; alle Tabs landen dann wieder
/// in Pane 0 und der aktive Tab bleibt aktiv. Mutiert die Pane-Zuordnung in `tabs`.
fn normalize_split(tabs: &mut [(u64, u8)], st: &mut SplitState, active: &mut u64) {
    if !st.on {
        let keep = if tabs.iter().any(|(id, _)| id == active) {
            *active
        } else {
            tabs.last().map(|(id, _)| *id).unwrap_or(0)
        };
        *active = keep;
        for (_, p) in tabs.iter_mut() {
            *p = 0;
        }
        st.on = false;
        st.active_pane = 0;
        st.pane_active = [keep, 0];
        return;
    }
    // Tote Tab-IDs jeder Pane durch den letzten verbliebenen Tab derselben Pane ersetzen.
    for p in 0..2usize {
        let cur = st.pane_active[p];
        if !tabs.iter().any(|(id, _)| *id == cur) {
            st.pane_active[p] = tabs
                .iter()
                .rev()
                .find(|(_, tp)| *tp as usize == p)
                .map(|(id, _)| *id)
                .unwrap_or(0);
        }
    }
    let (p0, p1) = (st.pane_active[0], st.pane_active[1]);
    if p0 == 0 || p1 == 0 || p0 == p1 {
        // Eine Pane hat keinen Tab mehr: Split sauber beenden.
        let keep = if tabs.iter().any(|(id, _)| id == active) {
            *active
        } else if p0 != 0 {
            p0
        } else {
            tabs.last().map(|(id, _)| *id).unwrap_or(0)
        };
        *active = keep;
        for (_, p) in tabs.iter_mut() {
            *p = 0;
        }
        st.on = false;
        st.active_pane = 0;
        st.pane_active = [keep, 0];
        return;
    }
    if st.active_pane > 1 {
        st.active_pane = 0;
    }
    if !tabs.iter().any(|(id, _)| *id == *active) {
        *active = st.pane_active[st.active_pane as usize];
    } else {
        let pane = tabs
            .iter()
            .find(|(id, _)| *id == *active)
            .map(|(_, p)| (*p).min(1) as usize)
            .unwrap_or(st.active_pane as usize);
        st.active_pane = pane as u8;
        st.pane_active[pane] = *active;
    }
}

/// Fenster-Tabs auf `normalize_split` anwenden (Tab.pane zurückschreiben).
/// Neu sichtbare Split-Tabs werden aufgeweckt, damit keine schlafende Pane stehen bleibt.
fn normalize_tabs(tabs: &mut [Tab], st: &mut SplitState, active: &mut u64, shortcuts_js: &str) {
    let mut pairs: Vec<(u64, u8)> = tabs.iter().map(|t| (t.id, t.pane)).collect();
    normalize_split(&mut pairs, st, active);
    for t in tabs.iter_mut() {
        if let Some((_, p)) = pairs.iter().find(|(id, _)| *id == t.id) {
            t.pane = *p;
        }
    }
    sync_visible_tabs(tabs, st, *active, shortcuts_js);
}

/// Beide sichtbaren Panes (bzw. den aktiven Tab) aufwecken, als zuletzt aktiv markieren
/// und auf Normal-Speicher halten; alle anderen Tabs bleiben Low.
fn sync_visible_tabs(tabs: &mut [Tab], split: &SplitState, active: u64, shortcuts_js: &str) {
    let shown = split.visible(active);
    let now = Instant::now();
    for t in tabs {
        let vis = t.id == shown[0] || (split.on && t.id == shown[1]);
        if vis {
            if t.asleep || tab_is_suspended(t) {
                resume_tab(t);
                // Nach dem Aufwecken die aktuellen Shortcut-/Gesten-Bindings nachziehen
                // (das Init-Script ist beim Erzeugen eingefroren).
                let _ = t.webview.evaluate_script(shortcuts_js);
                t.asleep = false;
            }
            t.last_active = now;
        }
        let _ = t.webview.set_memory_usage_level(if vis {
            wry::MemoryUsageLevel::Normal
        } else {
            wry::MemoryUsageLevel::Low
        });
    }
}

/// Art einer internen Seite: das HTML wird beim Reload neu gebaut statt pro Tab kopiert zu halten.
#[derive(Clone, Copy, PartialEq)]
enum Internal {
    Creds,
}

struct Tab {
    id: u64,
    webview: WebView,
    blocks: std::sync::Arc<AtomicU64>, // vom Blocker gezählte Requests
    blocked: std::sync::Arc<std::sync::Mutex<std::collections::HashMap<String, u64>>>, // "host|Typ" -> Anzahl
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
    zoom: f64,              // Zoom-Faktor der Seite (Ctrl+=/-/0)
    muted: bool,            // Tab über WebView2 stummgeschaltet
    audio: bool,            // spielt gerade Ton ab (Lautsprecher-Icon in der Tab-Leiste)
    asleep: bool,           // per TrySuspend schlafen gelegt (UI dimmt den Tab)
    last_active: Instant,   // letzte Aktivierung – Timeout fürs Schlafen
    pane: u8,               // Split View: Pane 0 (links) oder 1 (rechts)
    screenshots: Vec<Instant>, // Zeitpunkte der Screenshot-Versuche (Rate-Limit pro Tab)
    last_screenshot: Option<PathBuf>, // letzter erfolgreicher Screenshot („Ordner öffnen“)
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
    app: Option<pwa::App>, // gesetzt = App-Fenster (Titelleiste statt Browser-Leiste)
    /// Privates Fenster: eigener WebView2-Kontext (eigenes Profil in `private_dir`),
    /// keine Extensions, kein Verlauf, keine Passwörter. Wird beim Schließen gelöscht.
    private: bool,
    ctx: Option<WebContext>, // eigener Kontext nur im privaten Fenster, sonst der gemeinsame
    private_dir: Option<PathBuf>,
    last_layout: (u32, u32, f64),
    split: SplitState,
    window: Window,
}

impl SubWindow {
    fn size(&self) -> (u32, u32, f64) {
        let s = self.window.inner_size();
        (s.width, s.height, self.window.scale_factor())
    }

    /// Gleiche Geometrie wie Browser::layout – im App-Modus als Titelleiste der Web-App.
    fn layout(&self) {
        let (w, h, scale) = self.size();
        let fullscreen = self.window.fullscreen().is_some();
        let app = self.app.as_ref().map(|_| (32.0, false));
        let modal = self.uspace;
        let g = layout_geom(w, h, scale, fullscreen, modal, app, self.split.on);
        // Kontextmenüs/Palette vergrößern nur die Chrome-Webview, nicht die Content-Geometrie.
        let (chrome_w, chrome_h) = if self.bar_menu && !modal {
            (w, h)
        } else {
            (g.chrome_w, g.chrome_h)
        };
        let _ = self.chrome.set_bounds(Rect {
            position: Position::Physical(PhysicalPosition::new(0, 0)),
            size: Size::Physical(PhysicalSize::new(chrome_w, chrome_h)),
        });
        let _ = self.chrome.set_visible(true);
        let _ = self.chrome.evaluate_script(&format!(
            "document.documentElement.classList.toggle('fsbar', {fullscreen});"
        ));
        let shown = self.split.visible(self.active);
        for t in &self.tabs {
            let rect = if t.id == shown[0] {
                Some((g.left, g.top, g.content_w, g.content_h))
            } else if self.split.on && t.id == shown[1] {
                Some((g.pane1_left, g.top, g.pane1_w, g.content_h))
            } else {
                None
            };
            match rect {
                Some((l, top, cw, ch)) => {
                    let _ = t.webview.set_bounds(Rect {
                        position: Position::Physical(PhysicalPosition::new(l, top)),
                        size: Size::Physical(PhysicalSize::new(cw, ch)),
                    });
                    let _ = t.webview.set_visible(cw > 0 && ch > 0);
                }
                None => {
                    let _ = t.webview.set_visible(false);
                }
            }
        }
        // Leiste wird im App-Fenster zur Titelleiste der Web-App (Name, Icon, kein Browser-Chrome).
        match self.app.as_ref() {
            Some(a) => {
                let data = serde_json::json!({
                    "name": a.name,
                    "icon": a.icon,
                    "background": if a.background_color.is_empty() { &a.theme_color } else { &a.background_color },
                    "color": "",
                    "overlay": false,
                    "height": 32.0,
                });
                let _ = self.chrome.evaluate_script(&format!("profox.setAppMode({data});"));
            }
            None => {
                let _ = self.chrome.evaluate_script("profox.setAppMode(null);");
            }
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
        let list = self.tabs.iter().map(|t| tab_json(t)).collect::<Vec<_>>().join(",");
        let _ = self.chrome.evaluate_script(&format!(
            "window.profox && profox.setTabs([{list}], {}, {}, [{groups}], {}, {});",
            self.active, CHROME_H, self.split.on, self.split.active_pane
        ));
    }
}

/// Tab als JSON für die Tab-Leiste (chrome.html: setTabs).
fn tab_json(t: &Tab) -> String {
    let (can_back, can_fwd) = nav_state(&t.webview);
    let host = blocking::host_of(&t.url).unwrap_or_default();
    let shields = blocking::with(|b| b.shields_on(&host)).unwrap_or(true);
    let perms = permissions::state(&host);
    // Was wurde blockiert? Top 10 nach Anzahl für das Shields-Panel.
    let blocked: Vec<serde_json::Value> = {
        let l = t.blocked.lock().unwrap();
        let mut v: Vec<(&String, &u64)> = l.iter().collect();
        v.sort_by(|a, b| b.1.cmp(a.1));
        v.into_iter()
            .take(10)
            .map(|(k, n)| {
                let (h, kind) = k.split_once('|').unwrap_or((k.as_str(), "?"));
                serde_json::json!({ "host": h, "kind": kind, "n": n })
            })
            .collect()
    };
    format!(
        "{{\"id\":{},\"title\":{},\"url\":{},\"icon\":{},\"light\":{},\"bg\":{},\"gid\":{},\"canBack\":{},\"canFwd\":{},\"isStart\":{},\"internal\":{},\"blocks\":{},\"shields\":{},\"perms\":{},\"blocked\":{},\"zoom\":{},\"muted\":{},\"audio\":{},\"sleep\":{},\"pane\":{}}}",
        t.id,
        js_str(&t.title),
        js_str(&t.url),
        js_str(&t.favicon),
        t.light,
        js_str(&t.bg),
        t.group.map(|g| g.to_string()).unwrap_or_else(|| "null".into()),
        can_back,
        can_fwd,
        t.is_start,
        t.internal.is_some(),
        t.blocks.load(Ordering::Relaxed),
        shields,
        perms,
        serde_json::Value::Array(blocked),
        t.zoom,
        t.muted,
        t.audio,
        t.asleep,
        t.pane
    )
}

/// Spielt der Tab gerade Ton ab? (Lautsprecher-Icon; WebView2-Event gibt es in den Crates nicht.)
fn tab_audio(t: &Tab) -> bool {
    use webview2_com::Microsoft::Web::WebView2::Win32::ICoreWebView2_8;
    use windows_core::Interface;
    use wry::WebViewExtWindows;
    let Ok(core) = t.webview.webview().cast::<ICoreWebView2_8>() else { return false };
    let mut v = windows_core::BOOL(0);
    unsafe { core.IsDocumentPlayingAudio(&mut v) }.is_ok() && v.0 != 0
}

/// Reine Schlaf-Entscheidung: nie den aktiven Tab, nie einen schlafenden oder tonspielenden.
fn should_sleep_tab(id: u64, active: u64, asleep: bool, last_active: Instant, now: Instant, audio: bool) -> bool {
    id != active && !asleep && !audio && now.duration_since(last_active) >= Duration::from_secs(TAB_SLEEP_SECS)
}

/// ICoreWebView2_3::TrySuspend – Ergebnis kommt asynchron über den Callback (kein Blockieren).
fn try_suspend_tab(t: &Tab, proxy: &EventLoopProxy<UserEvent>) -> bool {
    use webview2_com::Microsoft::Web::WebView2::Win32::ICoreWebView2_3;
    use webview2_com::TrySuspendCompletedHandler;
    use windows_core::Interface;
    let Ok(core) = t.webview.webview().cast::<ICoreWebView2_3>() else { return false };
    let (id, p) = (t.id, proxy.clone());
    let handler = TrySuspendCompletedHandler::create(Box::new(move |hr: windows_core::Result<()>, ok: bool| {
        let _ = p.send_event(UserEvent::TabSuspended(id, hr.is_ok() && ok));
        Ok(())
    }));
    unsafe { core.TrySuspend(&handler) }.is_ok()
}

/// ICoreWebView2_3::Resume beim Aktivieren eines schlafenden Tabs.
fn resume_tab(t: &Tab) -> bool {
    use webview2_com::Microsoft::Web::WebView2::Win32::ICoreWebView2_3;
    use windows_core::Interface;
    let Ok(core) = t.webview.webview().cast::<ICoreWebView2_3>() else { return false };
    unsafe { core.Resume() }.is_ok()
}

/// Ist der WebView2-Controller tatsächlich suspendiert? (IsSuspended)
fn tab_is_suspended(t: &Tab) -> bool {
    use webview2_com::Microsoft::Web::WebView2::Win32::ICoreWebView2_3;
    use windows_core::Interface;
    let Ok(core) = t.webview.webview().cast::<ICoreWebView2_3>() else { return false };
    let mut v = windows_core::BOOL(0);
    unsafe { core.IsSuspended(&mut v) }.is_ok() && v.0 != 0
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

/// Eigene Taskbar-Identität für gestartete Web-Apps (sonst gruppiert Windows sie mit dem Browser).
#[cfg(windows)]
fn set_app_user_model_id(id: &str) {
    #[link(name = "shell32")]
    unsafe extern "system" {
        fn SetCurrentProcessExplicitAppUserModelID(appid: *const u16) -> i32;
    }
    let wide: Vec<u16> = id.encode_utf16().chain(std::iter::once(0)).collect();
    unsafe {
        SetCurrentProcessExplicitAppUserModelID(wide.as_ptr());
    }
}
#[cfg(not(windows))]
fn set_app_user_model_id(_id: &str) {}

/// Fenster-Icon aus einer .ico-Datei setzen (für Web-App-Fenster: das Icon der App selbst).
#[cfg(windows)]
fn apply_window_icon_from_file(window: &Window, ico: &std::path::Path) {
    use tao::platform::windows::WindowExtWindows;
    #[link(name = "user32")]
    unsafe extern "system" {
        fn LoadImageW(inst: isize, name: *const u16, kind: u32, cx: i32, cy: i32, flags: u32) -> isize;
        fn SendMessageW(hwnd: isize, msg: u32, wp: usize, lp: isize) -> isize;
    }
    const IMAGE_ICON: u32 = 1;
    const LR_LOADFROMFILE: u32 = 0x10;
    const WM_SETICON: u32 = 0x0080;
    let wide: Vec<u16> = ico.to_string_lossy().encode_utf16().chain(std::iter::once(0)).collect();
    unsafe {
        let big = LoadImageW(0, wide.as_ptr(), IMAGE_ICON, 32, 32, LR_LOADFROMFILE);
        let small = LoadImageW(0, wide.as_ptr(), IMAGE_ICON, 16, 16, LR_LOADFROMFILE);
        let hwnd = window.hwnd();
        if big != 0 {
            SendMessageW(hwnd, WM_SETICON, 1, big); // ICON_BIG: Taskbar/Alt+Tab
        }
        if small != 0 {
            SendMessageW(hwnd, WM_SETICON, 0, small); // ICON_SMALL: Titelleiste
        }
    }
}
#[cfg(not(windows))]
fn apply_window_icon_from_file(_window: &Window, _ico: &std::path::Path) {}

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
    chrome: WebView,
    proxy: EventLoopProxy<UserEvent>,
    tabs: Vec<Tab>,
    /// Zusätzliche Fenster (Tab-Tear-off/Web-Apps/privat). Das Hauptfenster bleibt oben;
    /// jedes Nebenfenster hat eigene Chrome-Leiste + Tabs. Nicht-private Nebenfenster nutzen
    /// das Profil des aktiven Workspace, private ein eigenes Temp-Profil.
    windows: Vec<SubWindow>,
    next_window: u64,
    groups: Vec<TabGroup>,
    next_group: u64,
    active: u64,
    next_id: u64,
    start_html: String,
    start_cfg: serde_json::Value, // Einstellungen der Startseite (profox-data/start.json)
    profile: serde_json::Value,   // Shell-Profil: Name + Avatar (profox-data/profile.json)
    workspaces: WorkspaceStore,  // Workspaces/Profile: Tabs + eigenes WebView2-Profil pro Space
    workspaces_locked: bool,     // workspaces.json unlesbar und .corrupt-Sicherung fehlgeschlagen -> nicht überschreiben
    session_ready: bool,         // erst nach Start-Restore true: kein Überschreiben gespeicherter Tabs durch Start-Tab
    session_migration: bool,    // workspaces.json war beim Start nicht vorhanden -> session.json als Erstmigration erlaubt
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
    cred_err: String,
    addr: credentials::Address,
    addr_err: String,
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
    chrome_shown: bool,
    uspace: bool,            // User-Space-Panel offen -> Chrome-Webview deckt das ganze Fenster
    shelf_peek: bool,        // Shelf wird gerade per Handlebar-Drag aufgezogen (Peek-Modus)
    bar_menu: bool,          // Kontextmenü der Lesezeichenleiste offen -> Leiste expandiert
    uspace_view: Option<String>, // Sub-View, die nach dem Re-Render wieder geöffnet wird
    sync_busy: bool,             // Datei-Sync läuft im Thread
    sync_last: Option<u64>,      // Unix-Zeitstempel des letzten erfolgreichen Syncs (nur im Speicher)
    sync_status: String,         // letzter Sync-Status/Fehler für die Einstellungen-View
    sync_error: bool,            // letzter Sync-Status ist ein Fehler (Danger-Farbe in der UI)
    cred_unlock: Option<Instant>, // letzte PIN-Bestätigung (gilt 5 Minuten)
    cred_pending: Option<CredAction>, // Aktion, die auf die Entsperrung wartet
    bw_session: Option<Arc<bitwarden::Session>>, // Bitwarden-Session-Key, nur im Speicher (Zeroize beim Drop)
    bw_owner: Option<u64>, // Fenster-ID, dem die Session gehört (0 = Hauptfenster)
    bw_status: Option<bitwarden::Status>, // gecachter Status bis zur nächsten Änderung
    bw_status_err: String,
    bw_items: Vec<bitwarden::Item>, // zuletzt geladene Bitwarden-Logins für Host+Origin
    bw_items_host: String,
    bw_items_origin: String,
    bw_items_err: String,
    bw_probe_busy: bool, // Status-/Listenabfrage läuft im Thread
    bw_probe: Option<BwProbe>,
    bw_gen: u64, // invalidiert Ergebnisse von Status-/Listen-Threads nach Discard
    bw_busy: bool, // `bw unlock` läuft im Thread
    bw_pending: Option<BwPending>, // offener Master-Passwort-Dialog
    bw_grant: Option<BwGrant>, // Einmal-Freigabe für bwopen/bwlogin aus dem Menü
    bw_grant_seq: u64,
    bw_last_used: Option<Instant>, // Idle-Timeout für Session + Klartext-Passwörter
    loginform_last: std::collections::HashMap<u64, Instant>, // Drosselung von loginform pro Tab
    pin_uspace: bool, // PIN-Dialog hat uspace selbst geöffnet
    bw_uspace: bool, // Bitwarden-Dialog hat uspace selbst geöffnet
    suggest_sel: i32,
    suggest_geom: (f64, f64), // (left, width) der Adressleiste in CSS-px
    suggest_query: String,
    web_sugg_gen: u64,
    sugg: Vec<(String, String, &'static str)>, // (Titel, URL, Art)
    tabs_dirty: bool, // Tab-Leiste neu schieben – gesammelt, einmal pro Event-Loop-Runde
    closed: Vec<ClosedTab>, // Ctrl+Shift+T: zuletzt geschlossene Tabs (In-Memory, ohne Privat)
    archive: Vec<ClosedTab>, // profox-data/archive.json: geschlossene Tabs neueste zuerst, ohne Privat
    star_cache: Option<(String, bool)>, // Stern-Zustand je aktiver URL statt Baum-Walk je Titel-Event
    last_layout: (u32, u32, f64), // zuletzt gelayoutete Größe + Skalierung (Resize-Events kommen im Rudel)
    last_maximized: bool,
    standalone: bool, // per --app gestartet: nur das App-Fenster ist sichtbar // Maximiert-Zustand – Caption-Stile nur bei Wechsel neu setzen
    split: SplitState, // Split View (zwei Panes) im Hauptfenster
    // Feldreihenfolge = Drop-Reihenfolge: WebViews + WebContext müssen vor dem HWND sterben.
    ctx: WebContext, // WebView2-Profil des aktiven Workspace (Default: profox-data/webview)
    window: Window,
}

/// Temp-Profil eines privaten Fensters. Wird beim Schließen gelöscht; Reste von
/// abgestürzten Instanzen räumt `clean_private_dirs` beim Start weg.
fn private_dir(id: u64) -> PathBuf {
    std::env::temp_dir().join(format!("glassea-private-{}-{}", std::process::id(), id))
}

/// Alte private Profile löschen. Nur der Präfix entscheidet; Ordner, die eine laufende
/// Instanz nutzt, werden ständig beschrieben und sind nie alt – `shortcut:` mtime statt
/// echter Datei-Locks, reicht, solange WebView2 laufend schreibt.
fn clean_private_dirs() {
    let Ok(rd) = std::fs::read_dir(std::env::temp_dir()) else { return };
    for e in rd.flatten() {
        if !e.file_name().to_string_lossy().starts_with("glassea-private-") {
            continue;
        }
        let old = e
            .metadata()
            .and_then(|m| m.modified())
            .map(|t| t.elapsed().map(|d| d.as_secs() > 24 * 3600).unwrap_or(false))
            .unwrap_or(false);
        if old {
            let _ = std::fs::remove_dir_all(e.path());
        }
    }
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

/// `Flags` aus `HKCU\Control Panel\Accessibility\HighContrast`: Bit 0 = HCF_HIGHCONTRASTON.
/// REG_SZ ist meist Dezimal (z. B. "126"), gelegentlich hexadezimal.
fn high_contrast_flags_on(flags: &str) -> bool {
    let s = flags.trim().trim_start_matches("0x");
    u32::from_str_radix(s, 10)
        .or_else(|_| u32::from_str_radix(s, 16))
        .map(|n| n & 1 != 0)
        .unwrap_or(false)
}

fn high_contrast() -> bool {
    reg_value(r"HKCU\Control Panel\Accessibility\HighContrast", "Flags")
        .map(|v| high_contrast_flags_on(&v))
        .unwrap_or(false)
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
/// Öffnet eine Datei oder URL über ShellExecuteW – kein cmd.exe, also keine Metazeichen-Injection.
pub(crate) fn shell_open(target: &str) {
    #[cfg(windows)]
    unsafe {
        use windows::Win32::UI::Shell::ShellExecuteW;
        use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;
        let file = windows::core::HSTRING::from(target);
        ShellExecuteW(None, windows::core::w!("open"), &file, None, None, SW_SHOWNORMAL);
    }
    #[cfg(not(windows))]
    let _ = target;
}

/// Schreibt atomar (Temp-Datei + Rename), damit ein Crash die Datei nicht trunkiert.
pub(crate) fn write_atomic(path: &std::path::Path, data: &[u8]) -> std::io::Result<()> {
    let tmp = path.with_extension("tmp");
    std::fs::write(&tmp, data)?;
    match std::fs::rename(&tmp, path) {
        Ok(()) => Ok(()),
        Err(e) => { let _ = std::fs::remove_file(&tmp); Err(e) }
    }
}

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
        let hc = high_contrast();
        dwm_set(hwnd, 20, dark); // DWMWA_USE_IMMERSIVE_DARK_MODE
        // Hochkontrast: kein Mica und kein Akzent-Rahmen; UI-Farben kommen aus @media (forced-colors: active).
        dwm_set(hwnd, 38, if hc { 1 } else { 2 }); // DWMWA_SYSTEMBACKDROP_TYPE: DWMSBT_NONE / DWMSBT_MAINWINDOW
        dwm_set(hwnd, 33, 2); // DWMWA_WINDOW_CORNER_PREFERENCE = DWMWCP_ROUND
        dwm_set(hwnd, 34, if hc { 0xFFFFFFFE } else { colorref(accent) }); // DWMWA_BORDER_COLOR / DWMWA_COLOR_NONE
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

fn session_path() -> PathBuf {
    data_dir().join("session.json")
}

/// Einstellung "sitzung_wiederherstellen" (Default: an), im Shell-Profil abgelegt.
fn session_restore_enabled(profile: &serde_json::Value) -> bool {
    profile
        .get("settings")
        .and_then(|s| s.get("sitzung_wiederherstellen"))
        .and_then(|v| v.as_str())
        .map(|v| v != "0")
        .unwrap_or(true)
}

/// Secure-Preferences-Datei eines WebView2-Profils (dort stehen die registrierten Extensions).
fn profile_secure_prefs_path(profile_dir: &std::path::Path) -> PathBuf {
    profile_dir.join("EBWebView").join("Default").join("Secure Preferences")
}

/// Sind die Extensions im konkreten WebView2-Profil schon registriert? Erneutes Hinzufügen
/// lässt Extensions wie AdBlock glauben, sie seien neu installiert (→ Werbe-Tabs).
fn extensions_registered(profile_dir: &std::path::Path) -> bool {
    extensions::all_registered(&data_dir().join("extensions"), &profile_secure_prefs_path(profile_dir))
}

/// Pfad zum einmaligen Laden der Extensions beim ersten WebView eines Profils.
/// `None`, wenn das Profil sie schon hat oder in diesem Prozess bereits geladen wurde
/// (pro Tab wiederholen ist verboten). Private Profile rufen dies nie auf.
fn extension_path_for_profile(profile_dir: &std::path::Path) -> Option<PathBuf> {
    if extensions_registered(profile_dir) {
        return None;
    }
    static LOADED: std::sync::OnceLock<Mutex<std::collections::HashSet<PathBuf>>> =
        std::sync::OnceLock::new();
    let mut set = LOADED
        .get_or_init(|| Mutex::new(std::collections::HashSet::new()))
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    if set.insert(profile_dir.to_path_buf()) {
        Some(data_dir().join("extensions"))
    } else {
        None
    }
}
/// Desktop- und Startmenü-Verknüpfung einer Web-App.
fn app_shortcut_paths(app: &pwa::App) -> Vec<PathBuf> {
    let name = extensions::folder_name(&app.name).unwrap_or_else(|| "App".into());
    let mut out = Vec::new();
    if let Ok(p) = std::env::var("USERPROFILE") {
        out.push(PathBuf::from(p).join("Desktop").join(format!("{name}.lnk")));
    }
    if let Ok(p) = std::env::var("APPDATA") {
        out.push(
            PathBuf::from(p)
                .join("Microsoft")
                .join("Windows")
                .join("Start Menu")
                .join("Programs")
                .join("Glassea")
                .join(format!("{name}.lnk")),
        );
    }
    out
}

/// Icon einer Web-App als .ico unter profox-data/apps/<id> ablegen (Data-URL oder HTTP).
fn app_icon_file(app: &pwa::App) -> Option<PathBuf> {
    let dir = data_dir().join("apps").join(extensions::folder_name(&app.id)?);
    let ico = dir.join("icon.ico");
    if ico.exists() {
        return Some(ico);
    }
    let bytes = if app.icon.starts_with("data:") {
        pwa::decode_data_url(&app.icon)?.1
    } else if app.icon.starts_with("http") {
        use std::io::Read;
        let mut b = Vec::new();
        ureq::get(&app.icon).call().ok()?.into_reader().read_to_end(&mut b).ok()?;
        b
    } else {
        return None;
    };
    let ico_bytes = if bytes.starts_with(b"\x89PNG") {
        pwa::png_to_ico(&bytes)?
    } else if bytes.starts_with(&[0, 0, 1, 0]) {
        bytes // schon ein ICO
    } else {
        return None; // SVG & Co. können keine ICO-Datei werden
    };
    std::fs::create_dir_all(&dir).ok()?;
    std::fs::write(&ico, ico_bytes).ok()?;
    Some(ico)
}

/// .lnk schreiben: Ziel glassea.exe --app <id>, mit Icon und Beschreibung.
fn write_app_shortcut(app: &pwa::App, lnk: &std::path::Path, icon: Option<&std::path::Path>) -> bool {
    let Ok(exe) = std::env::current_exe() else { return false };
    if let Some(dir) = lnk.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    // PowerShell-Einfachstrings: ' wird verdoppelt.
    let esc = |s: &str| s.replace('\'', "''");
    let icon_cmd = icon
        .map(|i| format!("$s.IconLocation='{}';", esc(&i.to_string_lossy())))
        .unwrap_or_default();
    let ps = format!(
        "$s=(New-Object -ComObject WScript.Shell).CreateShortcut('{}');\
         $s.TargetPath='{}';$s.Arguments='--app {}';$s.WorkingDirectory='{}';$s.Description='{}';{}$s.Save()",
        esc(&lnk.to_string_lossy()),
        esc(&exe.to_string_lossy()),
        esc(&app.id),
        esc(&exe.parent().map(|p| p.to_string_lossy().to_string()).unwrap_or_default()),
        esc(&app.name),
        icon_cmd
    );
    crate::hidden(std::process::Command::new("powershell"))
        .args(["-NoProfile", "-NonInteractive", "-Command", &ps])
        .status()
        .map(|s| s.success())
        .unwrap_or(false)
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
            let (options, managed) = extensions::settings_info(&e.path());
            serde_json::json!({ "name": name, "description": description, "version": version,
                "mv": mv, "folder": folder, "icon": extensions::icon_data_url(&e.path()).unwrap_or_default(),
                "options": options, "managed": managed })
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
    let payload = bytes.get(offset..).ok_or("Kein gültiges CRX-Paket")?;
    let mut archive = zip::ZipArchive::new(std::io::Cursor::new(payload))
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

/// JS-Aufruf für das Toast-System (ui/toast.js) in Leiste oder Seite.
fn toast_script(kind: &str, title: &str, text: &str) -> String {
    format!("window.__profoxToast({}, {}, {});", js_str(kind), js_str(title), js_str(text))
}

/// Screenshot-Toast mit längerer Standzeit und Aktionen (Pfad kopieren / Ordner öffnen).
fn screenshot_toast_script(path: &str) -> String {
    format!(
        "window.__profoxToast({}, {}, {}, 12000, [{{ label: {}, copy: {} }}, {{ label: {}, ipc: 'screenshotfolder' }}]);",
        js_str("success"),
        js_str("Screenshot gespeichert"),
        js_str(path),
        js_str("Pfad kopieren"),
        js_str(path),
        js_str("Ordner öffnen")
    )
}

/// Chrome-Leisten-HTML mit eingesetzten Assets (Theme, Toast, DnD).
fn chrome_html() -> String {
    let html = CHROME_HTML
        .replace("__THEME__", THEME_CSS)
        .replace("__TOAST_JS__", TOAST_JS)
        .replace("__DND__", DND_JS)
        .replace("__I18N__", &i18n::chrome_js())
        .replace("__PALETTE_JS__", PALETTE_JS)
        .replace("__SHORTCUTS_JS__", SHORTCUTS_JS);
    // Custom-Theme (profox-data\theme.css) nach den eigenen Styles der Leiste.
    userscripts::inject_style(&html, userscripts::THEME_CSS_ID, &userscripts::theme_css())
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

/// Eingabe aus der Adressleiste, die ein existierender lokaler Dateipfad ist, als file://-URL.
/// Erkennt `C:\...`, `C:/...` und `\\server\share\...` (auch in Anführungszeichen).
/// Alles andere bleibt None – normale URLs und Suchbegriffe laufen unverändert weiter.
fn path_to_file_url(raw: &str) -> Option<String> {
    let p = raw.trim();
    let p = p.strip_prefix('"').and_then(|x| x.strip_suffix('"')).unwrap_or(p).trim();
    let b = p.as_bytes();
    let drive = b.len() > 2 && b[0].is_ascii_alphabetic() && b[1] == b':' && (b[2] == b'\\' || b[2] == b'/');
    let unc = p.starts_with(r"\\");
    if !drive && !unc {
        return None;
    }
    if !std::path::Path::new(p).is_file() {
        return None;
    }
    // Datei-URL: Laufwerk = file:///C:/…, UNC = file://server/share/… (Host im Pfad).
    let mut out = String::from(if unc { "file:" } else { "file:///" });
    for ch in p.replace('\\', "/").chars() {
        match ch {
            'A'..='Z' | 'a'..='z' | '0'..='9' | '-' | '_' | '.' | '~' | '/' | ':' => out.push(ch),
            _ => {
                let mut buf = [0u8; 4];
                for byte in ch.encode_utf8(&mut buf).bytes() {
                    out.push_str(&format!("%{byte:02X}"));
                }
            }
        }
    }
    Some(out)
}

const DEFAULT_TRANSLATOR_URL: &str = "https://translate.google.com/translate?sl=auto&tl=de&u={url}";
const TRANSLATOR_TEMPLATE_MAX: usize = 1024;
// URL-Query-Länge begrenzen: Browser und Dienste schneiden sehr lange URLs ab.
const TRANSLATE_TEXT_MAX: usize = 2000;

fn truncate_chars(s: &str, max: usize) -> &str {
    match s.char_indices().nth(max) {
        Some((i, _)) => &s[..i],
        None => s,
    }
}

/// Erlaubte Übersetzer-Vorlage: nur http(s), begrenzte Länge, keine Leerzeichen/
/// Steuerzeichen/Quotes/`<>`, nur die Platzhalter `{url}` und `{text}`.
/// `http://` bleibt erlaubt (z. B. lokaler LibreTranslate), ist aber unverschlüsselt.
pub(crate) fn translator_template_ok(s: &str) -> bool {
    if s.is_empty() || s.len() > TRANSLATOR_TEMPLATE_MAX {
        return false;
    }
    if !(s.starts_with("https://") || s.starts_with("http://")) {
        return false;
    }
    let host = s.split_once("://").map(|(_, r)| r).unwrap_or("");
    if host.split(['/', '?', '#']).next().unwrap_or("").is_empty() {
        return false;
    }
    if s.chars().any(|c| c.is_whitespace() || c.is_control() || matches!(c, '"' | '\'' | '<' | '>')) {
        return false;
    }
    let rest = s.replace("{url}", "").replace("{text}", "");
    !rest.contains('{') && !rest.contains('}')
}

/// Gültige Vorlage aus dem Profil oder Default (leere/ungültige Werte -> Default).
fn translator_template_for(profile: &serde_json::Value) -> &str {
    let tpl = profile
        .get("settings")
        .and_then(|s| s.get("uebersetzer_url"))
        .and_then(|v| v.as_str())
        .unwrap_or("");
    if translator_template_ok(tpl) { tpl } else { DEFAULT_TRANSLATOR_URL }
}

fn append_query_param(base: &str, key: &str, val: &str) -> String {
    let (before, frag) = match base.find('#') {
        Some(i) => (&base[..i], &base[i..]),
        None => (base, ""),
    };
    let trimmed = before.trim_end_matches(|c| c == '?' || c == '&');
    let sep = if trimmed.contains('?') { '&' } else { '?' };
    format!("{trimmed}{sep}{key}={val}{frag}")
}

/// Übersetzungs-URL aus Vorlage bauen. Platzhalter: `{url}` = Seitenadresse,
/// `{text}` = Reader-/Auswahltext (jeweils URL-kodiert). Ungültige Vorlagen fallen
/// auf `DEFAULT_TRANSLATOR_URL` zurück; Parameter werden vor `#fragment` angehängt.
/// Ohne `{text}` im Template wird der Text vorher in die Zwischenablage gelegt und
/// der Dienst mit der Seitenadresse geöffnet. `{text}`-only-Vorlagen bekommen bei
/// Seitenübersetzung ein angehängtes `url=` (der Platzhalter wird nie mit der URL gefüllt).
fn translator_url(template: &str, page_url: &str, text: Option<&str>) -> Option<String> {
    let page = page_url.trim();
    let text = text.map(str::trim).filter(|t| !t.is_empty());
    if page.is_empty() && text.is_none() {
        return None;
    }
    let tpl = template.trim();
    let tpl = if translator_template_ok(tpl) { tpl } else { DEFAULT_TRANSLATOR_URL };
    let enc_url = url_encode(page);
    let enc_text = url_encode(truncate_chars(text.unwrap_or(""), TRANSLATE_TEXT_MAX));
    let has_url = tpl.contains("{url}");
    let has_text = tpl.contains("{text}");
    if text.is_some() {
        if has_text {
            return Some(tpl.replace("{url}", &enc_url).replace("{text}", &enc_text));
        }
        if has_url && !page.is_empty() {
            return Some(tpl.replace("{url}", &enc_url));
        }
        let base = tpl.replace("{url}", "").replace("{text}", "");
        return Some(append_query_param(&base, "text", &enc_text));
    }
    if has_url {
        return Some(tpl.replace("{url}", &enc_url).replace("{text}", ""));
    }
    // {text}-only-Templates nicht mit der Seitenadresse füllen: {text} leeren, url= anhängen.
    let base = tpl.replace("{text}", "");
    Some(append_query_param(&base, "url", &enc_url))
}

/// Übersetzungs-URL aus der Profil-Einstellung `uebersetzer_url` (Default siehe Konstante).
fn translate_url_for(profile: &serde_json::Value, page_url: &str, text: Option<&str>) -> Option<String> {
    translator_url(translator_template_for(profile), page_url, text)
}

/// Verlauf nur für echte Web-Seiten (keine Start-/Intern-Seiten mit about:blank).
pub(crate) fn history_url_ok(url: &str) -> bool {
    url.starts_with("http://") || url.starts_with("https://")
}

/// Erlaubte Navigationsziele aus der Leiste (`cc:nav`): http(s) und magnet (Torrents).
/// Blockt `javascript:`, `file:`, `data:` usw. auch bei manipulierten Lesezeichen/Remote-Daten.
fn nav_url_ok(url: &str) -> bool {
    let u = url.trim();
    u.starts_with("http://") || u.starts_with("https://") || u.starts_with("magnet:")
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

/// Kann der Tab vor/zurück? (für deaktivierte Buttons in der Leiste)
fn nav_state(webview: &WebView) -> (bool, bool) {
    use windows_core::Interface;
    use wry::WebViewExtWindows;
    let Ok(core) = webview.webview().cast::<webview2_com::Microsoft::Web::WebView2::Win32::ICoreWebView2>() else {
        return (false, false);
    };
    let mut back = windows_core::BOOL(0);
    let mut fwd = windows_core::BOOL(0);
    unsafe {
        let _ = core.CanGoBack(&mut back);
        let _ = core.CanGoForward(&mut fwd);
    }
    (back.0 != 0, fwd.0 != 0)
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
    // Some(profile_dir) = Extensions in diesem Profil erlaubt; None = aus (private Fenster,
    // interne Seiten). Der Extensions-Pfad wird pro Profil nur einmal gesetzt.
    extensions_profile: Option<&std::path::Path>,
    private: bool,
    shortcuts_boot: &str,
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
            CONTENT_JS
                .replace("__BG__", bg_css)
                .replace("__TOAST_JS__", TOAST_JS)
                .replace("__TRANSLATE_MAX__", &TRANSLATE_TEXT_MAX.to_string())
                .replace("__SHORTCUTS_JS__", SHORTCUTS_JS)
                .replace("__SHORTCUTS_BOOT__", shortcuts_boot)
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
            let _ = nav_p.send_event(UserEvent::NavigateNewTab(id, url));
            NewWindowResponse::Deny
        });
    // Interne Seiten mit Passwörtern und private Fenster laufen ohne Extensions.
    // Pro Profil wird der Extensions-Pfad nur beim ersten WebView gesetzt – AddBrowserExtension
    // pro Tab-Webview ließe Extensions wie AdBlock endlos ihre Werbe-Tabs öffnen.
    let builder = match extensions_profile {
        Some(dir) => {
            let b = builder.with_browser_extensions_enabled(true);
            match extension_path_for_profile(dir) {
                Some(ext) => b.with_extensions_path(ext),
                None => b,
            }
        }
        None => builder,
    };
    let webview = builder.with_html(start_html).build_as_child(window)?;
    let blocks = std::sync::Arc::new(AtomicU64::new(0));
    let blocked = std::sync::Arc::new(std::sync::Mutex::new(std::collections::HashMap::new()));
    blocking::install(&webview, blocks.clone(), blocked.clone());
    permissions::attach(&webview);
    privacy::attach(&webview, id);
    downloads::attach(&webview, Arc::clone(downloads), proxy.clone(), private);
    attach_favicon(&webview, id, proxy.clone());
    attach_fullscreen(&webview, id, proxy.clone());
    // Userscripts mit @run-at document-start: je Skript ein eigenes Init-Script (ein Syntaxfehler
    // bricht so weder CONTENT_JS noch andere Userscripts). Die IDs merken wir uns pro Tab, damit
    // Toggle/Löschen/Bearbeiten sie per RemoveScriptToExecuteOnDocumentCreated ersetzen können.
    // Der URL-Match wird im Init-Script vor der Ausführung gegen location.href geprüft.
    userscripts::register_doc_start_for_tab(id, &webview);
    Ok(Tab { id, webview, blocks, blocked, url: String::new(), title: "Neuer Tab".into(), favicon: String::new(), is_start: false, internal: None, light: false, bg: String::new(), group: None, manifest: None, app: None, tb: pwa::Titlebar::default(), zoom: 1.0, muted: false, audio: false, asleep: false, last_active: Instant::now(), pane: 0, screenshots: Vec::new(), last_screenshot: None })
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
        let fullscreen = self.window.fullscreen().is_some();
        // User Space/Kontextmenü offen: Chrome-Webview deckt das ganze Fenster, das Panel rendert darin.
        // Sonst: Leistenhöhe + transparente Schatten-Zone unten.
        // Nur der User Space ist modal; ein Leisten-Kontextmenü lässt Content an seinem Platz.
        let modal = self.uspace;
        // App-Modus: aktiver Tab ist eine installierte Web-App -> Leiste wird zur Titelleiste.
        let app = self
            .tabs
            .iter()
            .find(|t| t.id == self.active)
            .and_then(|t| t.app.as_ref().map(|a| (a.clone(), t.tb.clone())));
        let overlay = app.as_ref().map(|(a, tb)| tb.overlay.unwrap_or(a.overlay())).unwrap_or(false);
        let tb_h = app.as_ref().map(|(_, tb)| tb.height).unwrap_or(32.0);
        let app_geom = app.as_ref().map(|_| (tb_h, overlay));
        let expanded = modal || self.bar_menu;
        let g = layout_geom(w, h, scale, fullscreen, modal, app_geom, self.split.on);
        let (chrome_w, chrome_h) = if expanded && !modal {
            (w, h)
        } else {
            (g.chrome_w, g.chrome_h)
        };
        let _ = self.chrome.set_bounds(Rect {
            position: Position::Physical(PhysicalPosition::new(0, 0)),
            size: Size::Physical(PhysicalSize::new(chrome_w, chrome_h)),
        });
        let _ = self.chrome.set_visible(expanded || !fullscreen || self.chrome_shown || app.is_some());
        // Fullscreen-Peek: Leiste liegt über der Seite -> deckend rendern, sonst überlappen
        // ihre Buttons mit denen der Seite (doppelt sichtbar).
        let _ = self.chrome.evaluate_script(&format!(
            "document.documentElement.classList.toggle('fsbar', {});",
            fullscreen && self.chrome_shown
        ));
        let shown = self.split.visible(self.active);
        for t in &self.tabs {
            // Versteckte Tabs brauchen keine Bounds: beim Aktivieren layoutet activate() neu.
            let rect = if t.id == shown[0] {
                Some((g.left, g.top, g.content_w, g.content_h))
            } else if self.split.on && t.id == shown[1] {
                Some((g.pane1_left, g.top, g.pane1_w, g.content_h))
            } else {
                None
            };
            match rect {
                Some((l, top, cw, ch)) => {
                    let _ = t.webview.set_bounds(Rect {
                        position: Position::Physical(PhysicalPosition::new(l, top)),
                        size: Size::Physical(PhysicalSize::new(cw, ch)),
                    });
                    let _ = t.webview.set_visible(cw > 0 && ch > 0);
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
        let list = self.tabs.iter().map(tab_json).collect::<Vec<_>>().join(",");
        let groups = self.groups_json();
        let _ = self.chrome.evaluate_script(&format!(
            "window.profox && profox.setTabs([{list}], {}, {}, [{groups}], {}, {});",
            self.active,
            CHROME_H,
            self.split.on,
            self.split.active_pane
        ));
        self.push_star();
        self.save_session();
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
        let ext_profile = if extensions { Some(workspace_webview_dir(&self.workspaces.active)) } else { None };
        // Start- und interne Seiten sind keine Webseiten: Reader dort per Boot-Flag sperren.
        let boot = if is_start || !extensions { "window.__profoxInternal = true;" } else { "" };
        let shortcuts_boot = shortcuts::content_boot(&self.profile, &self.accent);
        let tab = {
            let Self { window, ctx, proxy, downloads, .. } = self;
            build_tab(window, ctx, id, proxy, downloads, &html, boot, ext_profile.as_deref(), false, &shortcuts_boot)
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
        if let Some(mut tab) = tab {
            // Startseite: durchsichtige Webview über dem Mica-Hintergrund (siehe show_start).
            if is_start {
                let _ = tab.webview.set_background_color((0, 0, 0, 0));
            }
            // Neuer Tab landet in der aktiven Pane (Split View).
            tab.pane = if self.split.on { self.split.active_pane.min(1) } else { 0 };
            let pane = tab.pane as usize;
            self.tabs.push(tab);
            self.active = id;
            if self.split.on {
                self.split.pane_active[pane] = id;
            } else {
                self.split.active_pane = 0;
                self.split.pane_active = [id, 0];
            }
            self.touch_active();
        }
        self.layout();
        self.raise_chrome();
        self.push_tabs();
        self.focus_active();
    }

    /// Installierte Web-App in einem eigenen App-Fenster öffnen: fühlt sich standalone an,
    /// dahinter steckt weiter Glassea (gleiches Profil, gleiche Leiste in App-Modus).
    fn open_app(&mut self, elwt: &EventLoopWindowTarget<UserEvent>, id: &str) {
        let Some(app) = self.pwa.get(id).cloned() else { return };
        self.close_user_space();
        // Schon offen: Fenster nach vorn holen statt ein zweites zu öffnen.
        if let Some(i) = self
            .windows
            .iter()
            .position(|w| w.app.as_ref().map(|a| a.id == app.id).unwrap_or(false))
        {
            let _ = self.windows[i].window.set_focus();
            self.focus_active_in(i + 1);
            return;
        }
        let n = self.windows.len() as i32;
        let Some(w) = self.spawn_window(elwt, (180 + n * 40, 140 + n * 40), None, false) else { return };
        self.windows[w].app = Some(app.clone());
        let _ = self.windows[w].window.set_title(&app.name);
        // Eigenes Icon der Web-App im Fenster (Taskbar/Titelleiste), nicht das Glassea-Logo.
        if let Some(ico) = app_icon_file(&app) {
            apply_window_icon_from_file(&self.windows[w].window, &ico);
        }
        let Some(tab_id) = self.open_tab_in(w + 1, &app.start_url, false, None) else { return };
        if let Some(win) = self.windows.get_mut(w) {
            if let Some(t) = win.tabs.iter_mut().find(|t| t.id == tab_id) {
                t.app = Some(app);
                t.title = t.app.as_ref().map(|a| a.name.clone()).unwrap_or_default();
            }
            win.layout();
            win.push_tabs();
        }
        self.focus_active_in(w + 1);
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
            // Startseite: festes Raster-Layout, Zoom wird zurückgesetzt.
            t.zoom = 1.0;
            let _ = t.webview.zoom(1.0);
        }
        self.push_tabs();
    }

    fn reload_active(&mut self) {
        let Some(tab) = self.tabs.iter().find(|t| t.id == self.active) else { return };
        if tab.is_start {
            return; // Startseite: Neuladen ist nicht möglich
        }
        if tab.internal.is_some() {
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

    /// Filterlisten-Stand an die Hauptleiste und alle Nebenfenster pushen.
    fn push_filters(&mut self) {
        let json = blocking::with(|b| b.lists_json()).unwrap_or_else(|| "[]".into());
        let js = format!("window.profox && profox.setFilters({json});");
        let _ = self.chrome.evaluate_script(&js);
        for w in &self.windows {
            let _ = w.chrome.evaluate_script(&js);
        }
    }

    /// Startseiten-HTML aus lokalem Lesezeichen-Store + Firefox-Daten neu bauen.
    fn rebuild_start(&mut self) {
        let mut flat = Vec::new();
        flatten_bm(&self.bm.items, &mut flat);
        let local: Vec<(String, String)> = flat.into_iter().map(|(t, u, _)| (t, u)).collect();
        let page = firefox::start_page(&local, self.ff.as_ref(), &self.ff_note, &self.accent, &self.start_cfg);
        self.start_html = userscripts::inject_style(
            &page,
            userscripts::THEME_CSS_ID,
            &userscripts::theme_css(),
        );
    }

    /// Custom Theme (profox-data\theme.css) und Akzent-Override auf Leiste, Startseiten und
    /// User-Space anwenden. Läuft nur auf der Hauptfenster-UI (Verwaltung nur dort).
    fn apply_theme(&mut self) {
        self.accent = userscripts::accent_override()
            .unwrap_or_else(|| accent_color().unwrap_or_else(|| "#60cdff".into()));
        self.rebuild_start();
        apply_backdrop(&self.window, &self.accent);
        let css = userscripts::theme_css();
        // Leisten (Haupt + Nebenfenster): Style nach den eigenen Styles setzen/entfernen.
        let chrome_js = format!(
            "(() => {{ const css = {}; let s = document.getElementById('{}'); if (!css) {{ if (s) s.remove(); }} else {{ if (!s) {{ s = document.createElement('style'); s.id = '{}'; document.documentElement.append(s); }} s.textContent = css; }} document.documentElement.style.setProperty('--accent', {}); }})()",
            js_str(&css),
            userscripts::THEME_CSS_ID,
            userscripts::THEME_CSS_ID,
            js_str(&self.accent)
        );
        let _ = self.chrome.evaluate_script(&chrome_js);
        for w in &self.windows {
            let _ = w.chrome.evaluate_script(&chrome_js);
        }
        // Startseiten in allen Fenstern: Akzent + Theme-CSS direkt nachziehen.
        let start_js = format!(
            "(() => {{ document.documentElement.style.setProperty('--accent', {}); const css = {}; let s = document.getElementById('{}'); if (!css) {{ if (s) s.remove(); }} else {{ if (!s) {{ s = document.createElement('style'); s.id = '{}'; document.documentElement.append(s); }} s.textContent = css; }} }})()",
            js_str(&self.accent),
            js_str(&css),
            userscripts::THEME_CSS_ID,
            userscripts::THEME_CSS_ID
        );
        let accent_js = format!("window.__profoxAccent = {};", js_str(&self.accent));
        for t in self.tabs.iter().chain(self.windows.iter().flat_map(|w| w.tabs.iter())) {
            let _ = t.webview.evaluate_script(&accent_js);
            if t.is_start {
                let _ = t.webview.evaluate_script(&start_js);
            }
        }
        if self.uspace {
            self.uspace_view = Some("userscripts".into());
            self.show_user_space();
        }
    }

    /// Userscript-Änderungen auf alle offenen Tabs anwenden: alte document-start-Init-Scripts
    /// per RemoveScriptToExecuteOnDocumentCreated entfernen und die aktuellen neu registrieren.
    /// Wirkt ab dem nächsten Dokument (Reload/Navigation), nicht rückwirkend auf die offene Seite.
    fn refresh_doc_start_scripts(&self) {
        for t in self.tabs.iter().chain(self.windows.iter().flat_map(|w| w.tabs.iter())) {
            userscripts::register_doc_start_for_tab(t.id, &t.webview);
        }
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

    /// Export als Netscape-HTML in den Downloads-Ordner (ohne Datei-Dialog).
    fn export_bookmarks(&mut self) {
        let dir = screenshot::downloads_dir();
        let _ = std::fs::create_dir_all(&dir);
        let path = dir.join(format!("glassea-lesezeichen-{}.html", bookmarks::date_stamp()));
        match std::fs::write(&path, self.bm.export_html()) {
            Ok(()) => self.toast("success", "Lesezeichen exportiert", &path.display().to_string()),
            Err(e) => self.toast("error", "Lesezeichen-Export", &e.to_string()),
        }
    }

    /// Import aus Netscape-HTML oder Chromium-Bookmarks-JSON; leerer Pfad = Chrome/Edge auto-entdecken.
    fn import_bookmarks(&mut self, arg: &str) {
        let paths: Vec<std::path::PathBuf> = if arg.is_empty() {
            // Wie credentials::chromium_roots: installierte Chromium-Profile durchsuchen.
            let found: Vec<_> = credentials::chromium_roots()
                .into_iter()
                .map(|(_, root)| root.join("Default").join("Bookmarks"))
                .filter(|p| p.is_file())
                .collect();
            if found.is_empty() {
                self.toast("info", "Lesezeichen-Import", "Keine Chrome/Edge-Lesezeichendatei gefunden – Pfad eingeben");
                return;
            }
            found
        } else {
            let raw = arg.trim().trim_matches('"'); // Explorer "Copy as path"
            let p = std::path::PathBuf::from(raw);
            if !p.is_file() {
                self.toast("error", "Lesezeichen-Import", "Datei nicht gefunden");
                return;
            }
            if std::fs::metadata(&p).map(|m| m.len() > 20 * 1024 * 1024).unwrap_or(true) {
                self.toast("error", "Lesezeichen-Import", "Datei zu groß (max. 20 MB)");
                return;
            }
            vec![p]
        };
        let mut added = 0;
        let mut errs = vec![];
        for p in &paths {
            let Ok(raw) = std::fs::read(p) else {
                errs.push(format!("{}: nicht lesbar", p.display()));
                continue;
            };
            let text = String::from_utf8_lossy(&raw);
            let text = text.trim_start_matches('\u{feff}');
            let lower = text.trim_start().to_ascii_lowercase();
            let res = if lower.starts_with("<!doctype") || lower.starts_with("<dl") || lower.contains("<dt><a") {
                Ok(self.bm.import_html(&text))
            } else {
                self.bm.import_chromium_json(&text)
            };
            match res {
                Ok(n) => added += n,
                Err(e) => errs.push(format!("{}: {e}", p.display())),
            }
        }
        if added == 0 {
            let msg = if errs.is_empty() {
                "Keine neuen Lesezeichen (Duplikate übersprungen)".into()
            } else {
                errs.join(" | ")
            };
            self.toast("info", "Lesezeichen-Import", &msg);
            return;
        }
        self.bm_changed();
        self.reload_start_tabs();
        self.toast("success", "Lesezeichen importiert", &format!("{added} neue Lesezeichen"));
    }

    /// Offene Startseiten-Tabs mit frischem start_html neu laden (nach Import wie FirefoxImport).
    fn reload_start_tabs(&self) {
        let html = self.start_html.clone();
        let ids: Vec<u64> = self
            .tabs
            .iter()
            .filter(|t| t.is_start && (t.url.is_empty() || t.url == "about:blank"))
            .map(|t| t.id)
            .collect();
        for id in ids {
            if let Some(t) = self.tabs.iter().find(|t| t.id == id) {
                let _ = t.webview.load_html(&html);
            }
        }
    }

    /// Voller Verlauf (>100 Einträge): Treffer (max. 100) an die User Space zurückpushen.
    fn search_history(&self, q: &str) {
        let q = q.to_lowercase();
        let hits: Vec<&(String, String)> = if q.is_empty() {
            self.history.iter().take(HISTORY_PUSH).collect()
        } else {
            self.history
                .iter()
                .filter(|(t, u)| t.to_lowercase().contains(&q) || u.to_lowercase().contains(&q))
                .take(HISTORY_PUSH)
                .collect()
        };
        let json = serde_json::to_string(&hits).unwrap_or_else(|_| "[]".into());
        let _ = self.chrome.evaluate_script(&format!("window.profox && profox.setHistory({json});"));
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
            let _ = write_atomic(&self.history_path, s.as_bytes());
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
        let active = dl.active_public_count() + self.torrents.active_count();
        let list = dl.active_public();
        let _ = self.chrome.evaluate_script(&format!("profox.setDownloads({active}, {list});"));
        drop(dl);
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
            "dldelete" => "delete",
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

    fn handle_cc(&mut self, elwt: &EventLoopWindowTarget<UserEvent>, msg: &str, cf: &mut ControlFlow) {
        let (cmd, arg) = msg.split_once(' ').unwrap_or((msg, ""));
        match cmd {
            "cc:newtab" => self.new_tab(),
            "cc:split" => self.split_cmd(arg),
            "cc:home" => self.show_start(),
            "cc:appopen" => self.open_app(elwt, arg.trim()),
            "cc:installcurrent" => self.install_pwa(self.active),
            "cc:appremove" => {
                let id = arg.trim();
                let name = self.pwa.get(id).map(|a| a.name.clone()).unwrap_or_else(|| id.to_string());
                if let Some(app) = self.pwa.get(id).cloned() {
                    // Verknüpfungen und App-Daten mit entfernen.
                    for lnk in app_shortcut_paths(&app) {
                        let _ = std::fs::remove_file(&lnk);
                    }
                    if let Some(dir) = extensions::folder_name(&app.id) {
                        let _ = std::fs::remove_dir_all(data_dir().join("apps").join(dir));
                    }
                }
                if self.pwa.remove(id) {
                    self.pwa.save();
                    self.uspace_view = Some("apps".into());
                    self.show_user_space();
                    self.toast("info", "App entfernt", &name);
                }
            }
            // Desktop-/Startmenü-Verknüpfung einer Web-App anlegen.
            "cc:appshortcut" => {
                let mut it = arg.split_whitespace();
                let id = it.next().unwrap_or("");
                let target = it.next().unwrap_or("desktop");
                let Some(app) = self.pwa.get(id).cloned() else { return };
                let paths = app_shortcut_paths(&app);
                let lnk = if target == "start" { paths.get(1) } else { paths.get(0) };
                if let Some(lnk) = lnk {
                    let icon = app_icon_file(&app);
                    if write_app_shortcut(&app, lnk, icon.as_deref()) {
                        self.toast("success", "App", &format!("{}: {}", app.name,
                            if target == "start" { "Startmenü" } else { "Desktop" }));
                    } else {
                        self.toast("error", "App", "Verknüpfung fehlgeschlagen");
                    }
                }
            }
            "cc:navnewtab" => {
                // Mittelklick auf Lesezeichen/Verlauf: im neuen Tab öffnen.
                let u = arg.trim();
                if u.starts_with("http://") || u.starts_with("https://") {
                    let _ = self.proxy.send_event(UserEvent::NavigateNewTab(self.active, u.to_string()));
                }
            }
            "cc:nav" => {
                let u = arg.trim();
                if nav_url_ok(u) {
                    self.active_load(u);
                }
            }
            "cc:activate" => {
                if let Ok(id) = arg.parse() {
                    self.activate_any(id);
                }
            }
            "cc:mute" => {
                if let Ok(id) = arg.parse() {
                    self.mute_tab(id);
                }
            }
            "cc:tabungroup" => {
                // Tab aus seiner Gruppe lösen (Drag aus der Gruppe oder Kontextmenü).
                if let Ok(id) = arg.parse::<u64>() {
                    if let Some(t) = self.find_tab_mut(id) {
                        t.group = None;
                    }
                    self.groups.retain(|g| self.tabs.iter().any(|t| t.group == Some(g.id)));
                    self.push_tabs();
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
                        self.save_creds();
                        self.uspace_view = Some("credentials".into());
                        self.show_user_space();
                    }
                }
            }
            "cc:creddelete" => {
                if let Ok(i) = arg.parse::<usize>() {
                    if i < self.creds.len() {
                        drop(self.creds.remove(i));
                        self.save_creds();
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
            "cc:extremove" => {
                // Nur direkte Unterordner des Extensions-Ordners, nie Pfade mit Trennern.
                let folder = arg.trim();
                let ext_dir = data_dir().join("extensions");
                let target = ext_dir.join(folder);
                // Canonicalize löst „..", „." und Windows-Tricks (Trailing Spaces/Dots) auf –
                // nur ein direkter Unterordner des Extensions-Ordners darf gelöscht werden.
                let inside = target.canonicalize().ok().zip(ext_dir.canonicalize().ok())
                    .map(|(t, d)| t.parent() == Some(d.as_path()) && t.is_dir())
                    .unwrap_or(false);
                if folder.is_empty() || folder.contains(['/', '\\']) || !inside {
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
            "cc:bmexport" => self.export_bookmarks(),
            "cc:bmimport" => self.import_bookmarks(arg.trim()),
            "cc:histsearch" => self.search_history(arg.trim()),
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
            "cc:addrset" => {
                if !self.addr_err.is_empty() {
                    self.toast("error", "Autofill", "Adress-Profil nicht lesbar - Speichern gesperrt");
                    return;
                }
                if arg.len() > 4096 {
                    self.toast("error", "Autofill", "Daten zu groß");
                    return;
                }
                let Ok(v) = serde_json::from_str::<serde_json::Value>(arg) else { return };
                let f = |k: &str| v[k].as_str().unwrap_or("").trim().chars().take(120).collect::<String>();
                let a = credentials::Address {
                    first: f("first"), last: f("last"), email: f("email"), phone: f("phone"),
                    street: f("street"), zip: f("zip"), city: f("city"), country: f("country"),
                };
                match credentials::save_address(&data_dir().join("address.json"), &a) {
                    Ok(()) => {
                        self.addr = a;
                        self.toast("success", "Autofill", "Adresse gespeichert (DPAPI)");
                    }
                    Err(e) => self.toast("error", "Autofill", &e),
                }
                if self.uspace {
                    self.uspace_view = Some("address".into());
                    self.show_user_space();
                }
            }
            "cc:addrfill" => self.fill_addr(),
            "cc:addrview" => {
                self.uspace_view = Some("address".into());
                self.show_user_space();
            }
            // Workspaces: anlegen, umbenennen, umschalten, löschen (profox-data/workspaces.json).
            "cc:wsadd" => {
                if self.workspaces.add(arg.trim()).is_none() {
                    self.toast("error", "Workspaces", &format!("Maximal {WORKSPACES_MAX} Workspaces"));
                } else {
                    self.save_workspaces_notify();
                    self.push_workspaces();
                    if self.uspace {
                        self.uspace_view = Some("workspaces".into());
                        self.show_user_space();
                    }
                }
            }
            "cc:wsrename" => {
                if let Some((id, name)) = arg.split_once(' ') {
                    if self.workspaces.rename(id.trim(), name.trim()) {
                        self.save_workspaces_notify();
                        self.push_workspaces();
                        if self.uspace {
                            self.uspace_view = Some("workspaces".into());
                            self.show_user_space();
                        }
                    }
                }
            }
            "cc:wsdelete" => {
                let id = arg.trim();
                if id == DEFAULT_WORKSPACE_ID {
                    self.toast("error", "Workspaces", "Der Standard-Workspace kann nicht gelöscht werden");
                } else if id == self.workspaces.active {
                    self.toast("error", "Workspaces", "Der aktive Workspace kann nicht gelöscht werden");
                } else if self.workspaces.remove(id) {
                    // Eigenes Profil des gelöschten Workspace mit entfernen; ist es noch
                    // gesperrt, wird es als *.delete umbenannt und beim Start aufgeräumt.
                    let dir = workspace_webview_dir(id);
                    if dir != data_dir().join("webview") {
                        if let Err(e) = remove_workspace_profile(&dir) {
                            self.toast("error", "Workspaces", &format!("Profil nicht entfernt: {e}"));
                        }
                    }
                    self.save_workspaces_notify();
                    self.push_workspaces();
                    if self.uspace {
                        self.uspace_view = Some("workspaces".into());
                        self.show_user_space();
                    }
                }
            }
            "cc:wsswitch" => self.switch_workspace(arg.trim()),
            "cc:wsicon" => {
                // Icon eines Workspace setzen: "cc:wsicon <id> <icon>".
                if let Some((id, icon)) = arg.split_once(' ') {
                    if self.workspaces.set_icon(id.trim(), icon.trim()) {
                        self.save_workspaces_notify();
                        self.push_workspaces();
                        if self.uspace {
                            self.show_user_space();
                        }
                    }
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
            "cc:lang" => {
                let lang = if arg.trim().eq_ignore_ascii_case("en") { "en" } else { "de" };
                if let Err(e) = std::fs::write(data_dir().join("language.txt"), lang) {
                    self.toast("error", &i18n::t("settings.language"), &e.to_string());
                } else {
                    self.toast("success", &i18n::t("settings.language"), &i18n::t("lang.saved"));
                }
            }
            "cc:shields" => {
                // Shields für die aktive Seite umschalten und neu laden.
                let host = self.tabs.iter().find(|t| t.id == self.active).and_then(|t| blocking::host_of(&t.url));
                let Some(host) = host else { return };
                let Some(on) = blocking::with(|b| {
                    let on = !b.shields_on(&host);
                    b.set_shields(&host, on);
                    on
                }) else { return };
                self.toast("info", "Shields", if on { "Blocking an" } else { "Blocking aus" });
                self.push_tabs();
                self.reload_active();
            }
            "cc:filteradd" | "cc:filterupdate" => {
                let url = arg.trim().to_string();
                if url.is_empty() { return; }
                let proxy = self.proxy.clone();
                let dir = data_dir().join("filters");
                std::thread::spawn(move || {
                    let res = blocking::download_list(&url, &dir).and_then(|rules| {
                        blocking::with(|b| b.register_list(&url, rules));
                        blocking::reload(&data_dir());
                        Ok(format!("{rules} Regeln"))
                    });
                    let _ = proxy.send_event(UserEvent::FiltersDone(res));
                });
            }
            "cc:filterdefault" => {
                let proxy = self.proxy.clone();
                let dir = data_dir().join("filters");
                std::thread::spawn(move || {
                    let mut total = 0usize;
                    let mut first_err = None;
                    for &url in blocking::DEFAULT_LISTS {
                        match blocking::download_list(url, &dir) {
                            Ok(rules) => { total += rules; blocking::with(|b| b.register_list(url, rules)); }
                            Err(e) => { first_err.get_or_insert(e); }
                        }
                    }
                    blocking::reload(&data_dir());
                    let res = match first_err {
                        Some(e) if total == 0 => Err(e),
                        Some(e) => Ok(format!("{total} Regeln (Fehler: {e})")),
                        None => Ok(format!("{total} Regeln")),
                    };
                    let _ = proxy.send_event(UserEvent::FiltersDone(res));
                });
            }
            "cc:filtertoggle" => {
                let url = arg.trim();
                if url.is_empty() { return; }
                blocking::with(|b| b.toggle_list(url));
                blocking::reload(&data_dir());
                self.push_filters();
            }
            "cc:filterremove" => {
                let url = arg.trim();
                if url.is_empty() { return; }
                blocking::with(|b| b.remove_list(url));
                blocking::reload(&data_dir());
                self.push_filters();
            }
            "cc:perm" => {
                // Berechtigung für die aktive Domain umschalten (Kamera/Mikrofon/Standort).
                let host = self.tabs.iter().find(|t| t.id == self.active).and_then(|t| blocking::host_of(&t.url));
                if let Some(h) = host {
                    permissions::toggle(&h, arg.trim());
                    self.push_tabs();
                }
            }
            "cc:shortcutset" => {
                let (id, combo) = arg.split_once(' ').unwrap_or((arg, ""));
                match shortcuts::set_binding(&mut self.profile, id.trim(), combo.trim()) {
                    Ok(()) => {
                        self.save_profile();
                        self.push_shortcuts();
                        if self.uspace {
                            self.uspace_view = Some("shortcuts".into());
                            self.show_user_space();
                        }
                    }
                    Err(e) => self.toast("error", "Shortcuts", &e),
                }
            }
            "cc:shortcutreset" => {
                let id = arg.trim();
                let res = shortcuts::reset_binding(
                    &mut self.profile,
                    if id.is_empty() { None } else { Some(id) },
                );
                match res {
                    Ok(()) => {
                        self.save_profile();
                        self.push_shortcuts();
                        if self.uspace {
                            self.uspace_view = Some("shortcuts".into());
                            self.show_user_space();
                        }
                    }
                    Err(e) => self.toast("error", "Shortcuts", &e),
                }
            }
            "cc:gestureset" => {
                let (dir, act) = arg.split_once(' ').unwrap_or((arg, ""));
                match shortcuts::set_gesture(&mut self.profile, dir.trim(), act.trim()) {
                    Ok(()) => {
                        self.save_profile();
                        self.push_shortcuts();
                        if self.uspace {
                            self.uspace_view = Some("shortcuts".into());
                            self.show_user_space();
                        }
                    }
                    Err(e) => self.toast("error", "Maus-Gesten", &e),
                }
            }
            "cc:gesturereset" => {
                shortcuts::reset_gestures(&mut self.profile);
                self.save_profile();
                self.push_shortcuts();
                if self.uspace {
                    self.uspace_view = Some("shortcuts".into());
                    self.show_user_space();
                }
            }
            "cc:setsetting" => {
                // Shell-Einstellungen im Profil ablegen (localStorage ist in der Leisten-Webview gesperrt).
                if let Some((k, v)) = arg.split_once(' ') {
                    if ["search", "altpeek", "https_only", "sitzung_wiederherstellen", "uebersetzer_url", "palette_recent", "bitwarden", "bitwarden_path", "sync_dir"].contains(&k) {
                        let mut val = v.trim();
                        if k == "sync_dir" {
                            if self.sync_busy {
                                self.toast("info", "Sync", "Synchronisierung läuft noch");
                                return;
                            }
                            // Ordnerpfad wie beim Lesezeichen-Import: Leerzeichen erlaubt, Quotes/Steuerzeichen nicht.
                            let p = val.trim().trim_matches('"');
                            if p.len() > 1024 || p.chars().any(|c| c.is_control()) {
                                self.toast("error", "Sync", "Ungültiger Ordnerpfad (max. 1024 Zeichen)");
                                return;
                            }
                            if !p.is_empty() {
                                if let Err(e) = sync::check_sync_dir(std::path::Path::new(p)) {
                                    self.toast("error", "Sync", &e);
                                    return;
                                }
                            }
                            val = p;
                        }
                        if k == "search" {
                            if !val.is_empty() && !sync::search_url_ok(val) {
                                self.toast("error", "Suchmaschine",
                                    "Ungültige Such-URL: nur http:// oder https://, max. 1024 Zeichen, keine Leerzeichen.");
                                return;
                            }
                        }
                        if k == "uebersetzer_url" {
                            // Validierung vor dem Speichern (Schema/Länge/Zeichen/Platzhalter).
                            if !val.is_empty() && !translator_template_ok(val) {
                                self.toast("error", "Übersetzen",
                                    "Ungültige URL-Vorlage: https:// oder http://, max. 1024 Zeichen, keine Leerzeichen/Quotes/<>; Platzhalter {url} und {text}.");
                                return;
                            }
                        }
                        if k == "bitwarden" && val != "0" && val != "1" {
                            return;
                        }
                        if k == "bitwarden_path" {
                            // Max. 1024 Zeichen, keine Steuerzeichen/cmd-Metazeichen.
                            if let Err(e) = bitwarden::validate_binary_path(val) {
                                self.toast("error", "Bitwarden", &e);
                                return;
                            }
                            val = val.trim_matches('"');
                        }
                        if let Some(o) = self.profile.as_object_mut() {
                            let s = o.entry("settings").or_insert_with(|| serde_json::json!({}));
                            if let Some(so) = s.as_object_mut() {
                                if (k == "uebersetzer_url" || k == "bitwarden_path" || k == "sync_dir") && val.is_empty() {
                                    // Leer = Default/aus, nichts in profile.json schreiben.
                                    so.remove(k);
                                } else if k == "palette_recent" {
                                    let clean = palette_recent_sanitize(val);
                                    if clean.is_empty() {
                                        so.remove(k);
                                    } else {
                                        so.insert(k.into(), clean.into());
                                    }
                                } else {
                                    so.insert(k.into(), val.into());
                                }
                            }
                        }
                        if k == "https_only" {
                            privacy::set_enabled(val != "0");
                            self.push_privacy_settings();
                        }
                        if k == "bitwarden" || k == "bitwarden_path" {
                            // Einstellung geändert: alte Bitwarden-Sitzung nicht weiter nutzen.
                            if k == "bitwarden" && val == "0" {
                                self.bw_lock();
                                if let Some(p) = self.bw_pending.take() {
                                    self.bw_hide_prompt(p.owner);
                                }
                            } else {
                                self.bw_discard();
                            }
                        }
                        self.save_profile();
                        if k == "uebersetzer_url" {
                            self.toast("success", "Übersetzen",
                                if val.is_empty() { "Standard-Übersetzungsdienst aktiv" } else { "Übersetzungsdienst gespeichert" });
                        }
                        if k == "bitwarden_path" {
                            self.toast("success", "Bitwarden",
                                if val.is_empty() { "Standard: bw aus PATH" } else { "Pfad gespeichert" });
                        }
                        if k == "sync_dir" {
                            // Geänderter/leerer Ordner: alten Status/Zeitpunkt zurücksetzen
                            // (die View zeigt danach ggf. `exported` aus der neuen Remote-Datei).
                            self.sync_last = None;
                            self.sync_status.clear();
                            self.sync_error = false;
                            if self.uspace {
                                self.uspace_view = Some("settings".into());
                                self.show_user_space();
                            }
                            self.toast("success", "Sync",
                                if val.is_empty() { "Sync deaktiviert" } else { "Sync-Ordner gespeichert" });
                        }
                    }
                }
            }
            "cc:sync" => self.start_sync(),
            // Userscripts & User-CSS: lokale Dateien in profox-data\userscripts bzw. usercss.
            "cc:userscriptsave" | "cc:usercsssave" => {
                let is_us = cmd == "cc:userscriptsave";
                let label = if is_us { "Userscripts" } else { "User-CSS" };
                let Ok(v) = serde_json::from_str::<serde_json::Value>(arg) else { return };
                let code = v["code"].as_str().unwrap_or("");
                let id = v["id"].as_str().filter(|s| !s.is_empty());
                let res = if is_us {
                    userscripts::userscript_upsert(id, code)
                } else {
                    userscripts::usercss_upsert(id, code)
                };
                match res {
                    Ok(item) => {
                        if is_us {
                            self.refresh_doc_start_scripts();
                        }
                        if item.matches.is_empty() {
                            self.toast("info", label, "Gespeichert – ohne @match wird nichts injiziert");
                        } else {
                            self.toast("success", label, &format!("Gespeichert: {}", item.name));
                        }
                        if self.uspace {
                            self.uspace_view = Some("userscripts".into());
                            self.show_user_space();
                        }
                    }
                    // Bei Fehler nicht neu rendern: der ungespeicherte Editor-Text bleibt stehen.
                    Err(e) => self.toast("error", label, &e),
                }
            }
            "cc:userscripttoggle" | "cc:usercsstoggle" => {
                let is_us = cmd == "cc:userscripttoggle";
                let label = if is_us { "Userscripts" } else { "User-CSS" };
                let res = if is_us {
                    userscripts::userscript_toggle(arg.trim())
                } else {
                    userscripts::usercss_toggle(arg.trim())
                };
                match res {
                    Ok(Some(on)) => {
                        if is_us {
                            self.refresh_doc_start_scripts();
                        }
                        if self.uspace {
                            self.uspace_view = Some("userscripts".into());
                            self.show_user_space();
                        }
                        self.toast("info", label, if on { "Aktiviert" } else { "Deaktiviert" });
                    }
                    Ok(None) => {}
                    Err(e) => self.toast("error", label, &e),
                }
            }
            "cc:userscriptdelete" | "cc:usercssdelete" => {
                let is_us = cmd == "cc:userscriptdelete";
                let label = if is_us { "Userscripts" } else { "User-CSS" };
                let res = if is_us {
                    userscripts::userscript_delete(arg.trim())
                } else {
                    userscripts::usercss_delete(arg.trim())
                };
                match res {
                    Ok(true) => {
                        if is_us {
                            self.refresh_doc_start_scripts();
                        }
                        if self.uspace {
                            self.uspace_view = Some("userscripts".into());
                            self.show_user_space();
                        }
                        self.toast("info", label, "Gelöscht");
                    }
                    Ok(false) => {}
                    Err(e) => self.toast("error", label, &e),
                }
            }
            "cc:userscriptimport" | "cc:usercssimport" => {
                let is_us = cmd == "cc:userscriptimport";
                let label = if is_us { "Userscripts" } else { "User-CSS" };
                let raw = arg.trim().trim_matches('"');
                let res = if is_us {
                    userscripts::userscript_import(std::path::Path::new(raw))
                } else {
                    userscripts::usercss_import(std::path::Path::new(raw))
                };
                match res {
                    Ok(item) => {
                        if is_us {
                            self.refresh_doc_start_scripts();
                        }
                        if item.matches.is_empty() {
                            self.toast(
                                "info",
                                label,
                                &format!("Importiert: {} – ohne @match wird nichts injiziert", item.name),
                            );
                        } else {
                            self.toast("success", label, &format!("Importiert: {}", item.name));
                        }
                        if self.uspace {
                            self.uspace_view = Some("userscripts".into());
                            self.show_user_space();
                        }
                    }
                    Err(e) => self.toast("error", label, &e),
                }
            }
            "cc:themesave" => {
                let stripped = userscripts::sanitize_theme_css(arg) != arg;
                match userscripts::theme_save_css(arg) {
                    Ok(()) => {
                        self.apply_theme();
                        if stripped {
                            self.toast("info", "Theme", "Gespeichert – @import/url() mit Nicht-data:-Zielen wurden vor der Injektion entfernt");
                        } else {
                            self.toast("success", "Theme", "Gespeichert und angewendet");
                        }
                    }
                    Err(e) => self.toast("error", "Theme", &e),
                }
            }
            "cc:themetoggle" => match userscripts::theme_toggle() {
                Ok(on) => {
                    self.apply_theme();
                    self.toast("info", "Theme", if on { "Aktiviert" } else { "Deaktiviert" });
                }
                Err(e) => self.toast("error", "Theme", &e),
            },
            "cc:themereload" => match userscripts::theme_reload() {
                Ok(()) => {
                    self.apply_theme();
                    self.toast("info", "Theme", "Neu geladen");
                }
                Err(e) => self.toast("error", "Theme", &e),
            },
            "cc:themeaccent" => match userscripts::theme_set_accent(arg) {
                Ok(v) => {
                    self.apply_theme();
                    let msg = if v.is_empty() {
                        "Windows-Akzent aktiv".to_string()
                    } else {
                        format!("Akzent {v}")
                    };
                    self.toast("success", "Akzent", &msg);
                }
                Err(e) => self.toast("error", "Akzent", &e),
            },
            "cc:cleardata" => self.clear_data(arg.trim()),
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
            "cc:dltest" => {
                // Dev-Menü: abgeschlossenen Test-Download anlegen (nie gespeichert) und den
                // normalen DownloadDone-Pfad auslösen – so lässt sich Pill + Popover testen.
                let (id, name) = self.downloads.lock().unwrap().add_test();
                let _ = self.proxy.send_event(UserEvent::DownloadDone(id, name, "done", false));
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
        self.loginform_last.remove(&id);
        self.remember_closed(id);
        match self.tab_owner(id) {
            Some(0) => {
                let Some(idx) = self.tabs.iter().position(|t| t.id == id) else { return };
                self.tabs.remove(idx);
                if self.tabs.is_empty() {
                    self.split = SplitState::default();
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
                // Letzter Tab einer Pane beendet den Split sauber.
                normalize_tabs(&mut self.tabs, &mut self.split, &mut self.active, &shortcuts::apply_js(&self.profile));
                // Gruppen ohne Tabs aufräumen.
                self.groups.retain(|g| self.tabs.iter().any(|t| t.group == Some(g.id)));
                self.touch_active();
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
                    if !empty {
                        normalize_tabs(&mut win.tabs, &mut win.split, &mut win.active, &shortcuts::apply_js(&self.profile));
                    }
                }
                if empty {
                    self.close_window(i);
                } else {
                    self.touch_active();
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

    /// Schlaf-Timer der aktiven Tabs (Hauptfenster + Nebenfenster) neu starten: gerade aktiv
    /// gewordene Tabs sollen nicht sofort schlafen (z. B. nach Tab-Wechsel/Tab schließen).
    fn touch_active(&mut self) {
        // Beide sichtbaren Split-Panes aufwecken/aktiv halten, sonst nur den aktiven Tab.
        let sc = shortcuts::apply_js(&self.profile);
        sync_visible_tabs(&mut self.tabs, &self.split, self.active, &sc);
        for w in self.windows.iter_mut() {
            sync_visible_tabs(&mut w.tabs, &w.split, w.active, &sc);
        }
    }

    fn activate_in(&mut self, w: usize, id: u64) {
        if w == 0 {
            self.activate(id);
            return;
        }
        let Some(win) = self.windows.get_mut(w - 1) else { return };
        if win.tabs.iter().any(|t| t.id == id) {
            let prev = win.active;
            win.active = id;
            if win.split.on {
                let pane = win.tabs.iter().find(|t| t.id == id).map(|t| t.pane.min(1)).unwrap_or(0);
                win.split.active_pane = pane;
                win.split.pane_active[pane as usize] = id;
            } else {
                win.split.active_pane = 0;
                win.split.pane_active = [id, 0];
            }
            win.uspace = false;
            win.bar_menu = false;
            sync_visible_tabs(&mut win.tabs, &win.split, win.active, &shortcuts::apply_js(&self.profile));
            let now = Instant::now();
            if let Some(t) = win.tabs.iter_mut().find(|t| t.id == prev) {
                t.last_active = now;
            }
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
        // Dateipfad -> file://-URL (gleiche Erkennung wie im Hauptfenster).
        if let Some(f) = path_to_file_url(url) {
            self.load_in(w, &f);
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
            privacy::note_typed(t.id, url);
            let _ = t.webview.load_url(url);
        }
    }

    /// Adressleisten-Eingabe eines Nebenfensters normalisieren und laden.
    fn nav_text_in(&mut self, w: usize, raw: &str) {
        let v = raw.trim();
        if v.is_empty() {
            return;
        }
        // Dateipfad zuerst: sonst würde C:\… als https://C:\… oder als Suche enden.
        if let Some(f) = path_to_file_url(v) {
            self.load_in(w, &f);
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
            // Startseite: kein Zoom (festes Raster-Layout).
            t.zoom = 1.0;
            let _ = t.webview.zoom(1.0);
        }
        self.windows[w - 1].push_tabs();
    }

    /// Zoom-Stufen wie in gängigen Browsern: Ctrl+=/-/0 und Ctrl+Mausrad rasten ein.
    fn zoom_in(&mut self, w: usize, dir: i32) {
        let id = self.active_of(w);
        let Some(t) = self.find_tab_mut(id) else { return };
        // Startseite: festes Raster-Layout, kein Zoom.
        if t.is_start {
            return;
        }
        t.zoom = if dir == 0 {
            1.0
        } else if dir > 0 {
            ZOOM_STEPS.iter().copied().find(|&s| s > t.zoom + 0.001).unwrap_or(ZOOM_MAX)
        } else {
            ZOOM_STEPS.iter().rev().copied().find(|&s| s < t.zoom - 0.001).unwrap_or(ZOOM_MIN)
        };
        let _ = t.webview.zoom(t.zoom);
        // Leiste aktualisieren: der Zoom-Chip rechts zeigt den Wert des aktiven Tabs.
        if w == 0 {
            self.push_tabs();
        } else if let Some(win) = self.windows.get_mut(w - 1) {
            win.push_tabs();
        }
    }

    /// Drucken (inkl. „Als PDF speichern") für den aktiven Tab: nativer WebView2-Druckdialog.
    fn print_in(&mut self, w: usize) {
        let id = self.active_of(w);
        if let Some(t) = self.find_tab_mut(id) {
            let _ = t.webview.print();
        }
    }

    /// Screenshot im Ziel-Tab (optional Tab-ID aus dem Tab-Menü, sonst aktiver Tab).
    /// Schließt offene Overlays (User Space/private Palette) und aktiviert den Ziel-Tab.
    fn screenshot_in(&mut self, w: usize, tab_id: Option<u64>) {
        let target = tab_id
            .filter(|id| self.tab_owner(*id).is_some())
            .unwrap_or_else(|| self.active_of(w));
        if target == 0 {
            return;
        }
        let owner = self.tab_owner(target).unwrap_or(w);
        // Offene Overlays vorher schließen, damit der Toast sichtbar ist.
        if owner == 0 {
            self.close_user_space();
            self.close_suggest();
        } else {
            let was_open = self.windows.get(owner - 1).map(|x| x.uspace).unwrap_or(false);
            if was_open {
                if let Some(win) = self.windows.get_mut(owner - 1) {
                    win.uspace = false;
                    win.bar_menu = false;
                    win.layout();
                    let _ = win.chrome.evaluate_script(
                        "window.profox && profox.closePrivatePalette && profox.closePrivatePalette();",
                    );
                }
                self.focus_active_in(owner);
            }
        }
        if self.active_of(owner) != target {
            self.activate_any(target);
        }
        self.screenshot_tab(target);
    }

    /// „Ordner öffnen“ aus dem Screenshot-Toast: nur für den letzten Screenshot dieses Tabs
    /// und nur kurze Zeit nach der Aufnahme (kein allgemeines Shell-Öffnen per Content-IPC).
    fn open_screenshot_folder(&mut self, tab_id: u64) {
        let target = self.tab_ref(tab_id).and_then(|t| {
            let recent = t
                .screenshots
                .last()
                .map(|i| i.elapsed() <= Duration::from_secs(30))
                .unwrap_or(false);
            if recent { t.last_screenshot.clone() } else { None }
        });
        let Some(path) = target else { return; };
        let dir = screenshot::downloads_dir();
        if !path.starts_with(&dir) || !path.is_file() {
            return;
        }
        let _ = crate::hidden(std::process::Command::new("explorer"))
            .arg(format!("/select,{}", path.display()))
            .spawn();
    }

    /// Screenshot des sichtbaren Viewports (WebView2 ICoreWebView2::CapturePreview, PNG)
    /// nach `Downloads\glassea-screenshot-YYYY-MM-DD-HHMMSS.png`.
    fn screenshot_tab(&mut self, tab_id: u64) {
        use webview2_com::Microsoft::Web::WebView2::Win32::{
            ICoreWebView2, COREWEBVIEW2_CAPTURE_PREVIEW_IMAGE_FORMAT_PNG,
        };
        use webview2_com::CapturePreviewCompletedHandler;
        use windows62::Win32::System::Com::{STGM_CREATE, STGM_READWRITE, STGM_SHARE_EXCLUSIVE};
        use windows_core::Interface;
        use wry::WebViewExtWindows;
        // Interne Passwort-Seite: wie PiP/Reader gesperrt; Rate-Limit pro Tab
        // (max. 1 pro 500 ms, max. 5 pro Minute) gegen Content-IPC-Spam.
        let (is_internal, allowed) = match self.find_tab_mut(tab_id) {
            Some(t) => {
                if t.internal.is_some() {
                    (true, false)
                } else {
                    (false, screenshot::allow_capture(&mut t.screenshots, Instant::now()))
                }
            }
            None => return,
        };
        if is_internal {
            self.toast_tab(tab_id, "info", "Screenshot", "Auf internen Seiten nicht verfügbar.");
            return;
        }
        if !allowed {
            return;
        }
        let core = self
            .tab_ref(tab_id)
            .and_then(|t| t.webview.webview().cast::<ICoreWebView2>().ok());
        let Some(core) = core else {
            self.toast_tab(tab_id, "error", "Screenshot", "WebView2 nicht verfügbar");
            return;
        };
        let dir = screenshot::downloads_dir();
        if let Err(e) = std::fs::create_dir_all(&dir) {
            self.toast_tab(tab_id, "error", "Screenshot", &format!("Downloads-Ordner nicht anlegbar: {e}"));
            return;
        }
        let path = screenshot::unique_path(&dir, &screenshot::local_now(), |p| p.exists());
        let tmp = screenshot::temp_path(&path);
        let wide = windows_core::HSTRING::from(tmp.to_string_lossy().as_ref());
        // Datei-Stream auf die .tmp-Datei; erst nach erfolgreichem Capture wird umbenannt.
        let stream = match unsafe {
            windows62::Win32::UI::Shell::SHCreateStreamOnFileEx(
                &wide,
                (STGM_CREATE | STGM_READWRITE | STGM_SHARE_EXCLUSIVE).0,
                0,
                true,
                None::<&windows62::Win32::System::Com::IStream>,
            )
        } {
            Ok(s) => s,
            Err(e) => {
                self.toast_tab(tab_id, "error", "Screenshot", &format!("Datei nicht anlegbar: {e}"));
                return;
            }
        };
        let proxy = self.proxy.clone();
        let tmp_cb = tmp.clone();
        let path_cb = path.clone();
        let keep_stream = stream.clone();
        let handler = CapturePreviewCompletedHandler::create(Box::new(move |hr: windows_core::Result<()>| {
            // Stream bis zum Abschluss des asynchronen CapturePreview am Leben halten;
            // vor dem Aufräumen schließen, damit die .tmp-Datei löschbar ist.
            drop(keep_stream);
            let res = match hr {
                Ok(()) => Ok((tmp_cb.clone(), path_cb.clone())),
                Err(e) => {
                    let _ = std::fs::remove_file(&tmp_cb);
                    Err(format!("Aufnahme fehlgeschlagen: {e}"))
                }
            };
            let _ = proxy.send_event(UserEvent::Screenshot(tab_id, res));
            Ok(())
        }));
        if let Err(e) = unsafe {
            core.CapturePreview(COREWEBVIEW2_CAPTURE_PREVIEW_IMAGE_FORMAT_PNG, &stream, &handler)
        } {
            drop(handler);
            drop(stream);
            let _ = std::fs::remove_file(&tmp);
            self.toast_tab(tab_id, "error", "Screenshot", &format!("Aufnahme fehlgeschlagen: {e}"));
        }
    }

    /// Bild-in-Bild im Ziel-Tab umschalten (JS prüft document.pictureInPictureEnabled
    /// und nimmt das größte laufende <video>). Ziel wird vor dem Guard-Toast aktiviert.
    fn toggle_pip_in(&mut self, w: usize, tab_id: Option<u64>) {
        if w == 0 {
            self.close_user_space();
            self.close_suggest();
        }
        let target = tab_id
            .filter(|id| self.tab_owner(*id).is_some())
            .unwrap_or_else(|| self.active_of(w));
        if target == 0 {
            return;
        }
        if let Some(owner) = self.tab_owner(target) {
            if self.active_of(owner) != target {
                self.activate_any(target);
            }
        }
        if let Some(t) = self.tab_ref(target) {
            if t.is_start || t.internal.is_some() {
                self.toast_tab(target, "info", "Bild-in-Bild", "Auf Start- und internen Seiten nicht verfügbar.");
                return;
            }
        }
        if let Some(t) = self.find_tab_mut(target) {
            let _ = t.webview.focus();
            let _ = t.webview.evaluate_script("window.__profoxTogglePip && window.__profoxTogglePip();");
        }
    }

    /// Find-Band am oberen Seitenrand öffnen (Overlay lebt in der Seite, nicht in der Leiste).
    fn open_find_in(&mut self, w: usize) {
        self.focus_active_in(w);
        let id = self.active_of(w);
        if let Some(t) = self.find_tab_mut(id) {
            let _ = t.webview.evaluate_script("window.__profoxFindOpen && window.__profoxFindOpen();");
        }
    }

    /// Reader-Ansicht im Ziel-Tab umschalten (Overlay lebt pro Tab in der Seite).
    fn toggle_reader_in(&mut self, w: usize, tab_id: Option<u64>) {
        // Palette-Action/Shortcut: User Space und Adressvorschläge nicht über dem Reader stehen lassen.
        if w == 0 {
            self.close_user_space();
            self.close_suggest();
        }
        let target = tab_id
            .filter(|id| self.tab_ref(*id).is_some())
            .unwrap_or_else(|| self.active_of(w));
        if target == 0 {
            return;
        }
        if let Some(t) = self.tab_ref(target) {
            if t.is_start || t.internal.is_some() {
                self.toast("info", "Reader-Ansicht", "Auf Start- und internen Seiten nicht verfügbar.");
                return;
            }
        }
        if self.active_of(w) != target {
            self.activate_any(target);
        }
        if let Some(t) = self.find_tab_mut(target) {
            let _ = t.webview.focus();
            let _ = t.webview.evaluate_script("window.__profoxReaderToggle && window.__profoxReaderToggle();");
        }
    }

    /// Seite über den konfigurierten Übersetzungsdienst (`uebersetzer_url`) in einem neuen Tab öffnen.
    /// Nur auf expliziten Aufruf (Menü/Kommandopalette) – nie automatisch beim Laden.
    fn translate_in(&mut self, w: usize, tab_id: Option<u64>) {
        let id = tab_id
            .filter(|id| self.tab_ref(*id).is_some())
            .unwrap_or_else(|| self.active_of(w));
        let url = self.tab_ref(id).map(|t| t.url.clone()).unwrap_or_default();
        if !history_url_ok(&url) {
            self.toast("info", "Übersetzen", "Diese Seite kann nicht übersetzt werden.");
            return;
        }
        let Some(target) = translate_url_for(&self.profile, &url, None) else { return };
        if w == 0 {
            self.close_user_space();
            self.close_suggest();
            self.new_tab();
            self.active_load(&target);
        } else {
            self.open_tab_in(w, &target, false, None);
        }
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
            // Fenster zu: Bitwarden-Session nur verwerfen, wenn dieses Fenster sie besitzt.
            let closing_id = self.windows[idx].id;
            if self.bw_owner == Some(closing_id) {
                self.bw_discard();
            }
            if self.bw_pending.as_ref().map(|p| p.owner == closing_id).unwrap_or(false) {
                self.bw_pending = None;
            }
            let dir = self.windows[idx].private_dir.take();
            self.windows.remove(idx);
            // Webviews sind gedroppt: das Wegwerf-Profil kann weg (best effort,
            // WebView2-Prozesse halten Dateien manchmal noch kurz).
            if let Some(d) = dir {
                let _ = std::fs::remove_dir_all(d);
            }
            // Letztes privates Fenster zu: private Downloads aus der Liste nehmen und UI neu pushen.
            if !self.windows.iter().any(|w| w.private) {
                self.downloads.lock().unwrap().clear_private();
                self.push_downloads();
            }
        }
        // Kein Nebenfenster mehr: Hauptfenster wieder zeigen, falls es versteckt war.
        // Ausnahme: standalone gestartete Apps - dort beendet der Aufrufer den Prozess.
        if self.windows.is_empty() && !self.standalone {
            self.window.set_visible(true);
            if self.tabs.is_empty() {
                self.new_tab();
            }
            self.layout();
        }
    }

    /// Neues Fenster am Bildschirmpunkt erzeugen. Größe wird vom Quellfenster geerbt.
    /// `private`: eigenes Wegwerf-Profil (privates Fenster) statt des gemeinsamen Kontexts.
    fn spawn_window(
        &mut self,
        elwt: &EventLoopWindowTarget<UserEvent>,
        pos: (i32, i32),
        size: Option<(u32, u32)>,
        private: bool,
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
        // Privates Fenster: eigener WebView2-Kontext mit Wegwerf-Profil im Temp-Ordner,
        // schon vor der Chrome-Webview angelegt – auch die Leiste läuft dort und nie im
        // gemeinsamen Workspace-Profil. Extensions sind privat komplett aus.
        let (mut priv_ctx, private_dir) = if private {
            let dir = private_dir(id);
            std::fs::create_dir_all(&dir).ok()?;
            (Some(WebContext::new(Some(dir.clone()))), Some(dir))
        } else {
            (None, None)
        };
        let proxy = self.proxy.clone();
        let accent = self.accent.clone();
        let search_url = self
            .profile
            .get("settings")
            .and_then(|s| s.get("search"))
            .and_then(|v| v.as_str())
            .unwrap_or("");
        let ui_dir = workspace_ui_dir();
        let _ = std::fs::create_dir_all(&ui_dir);
        let mut ui_ctx = WebContext::new(Some(ui_dir.clone()));
        let chrome_ctx = match priv_ctx.as_mut() {
            Some(c) => c,
            None => &mut ui_ctx,
        };
        // Auch private Fenster bekommen die gemergten Bindings (Overrides gelten dort, nur der Editor fehlt).
        let shortcuts_cfg = shortcuts::client_cfg_json(&self.profile);
        let chrome_builder = WebViewBuilder::new_with_web_context(chrome_ctx)
            .with_html(&chrome_html())
            .with_focused(true)
            .with_transparent(true)
            .with_default_context_menus(false)
            .with_initialization_script(format!(
                "(() => {{ window.__profoxPrivate = {private}; window.__profoxSearchUrl = {}; window.__profoxShortcuts = {shortcuts_cfg}; const a = {}; const apply = () => {{ if (document.documentElement) {{ document.documentElement.style.setProperty('--accent', a); }} else {{ setTimeout(apply, 0); }} }}; apply(); }})()",
                js_str(search_url),
                js_str(&accent)
            ))
            .with_ipc_handler(move |req| {
                let _ = proxy.send_event(UserEvent::ChromeAt(id, req.body().clone()));
            });
        // Nicht-private Leisten nutzen das eigene UI-Profil (Extensions einmalig pro Profil);
        // private Leisten bleiben ohne `with_browser_extensions_enabled`/`with_extensions_path`.
        let chrome_builder = if private {
            chrome_builder
        } else {
            let b = chrome_builder.with_browser_extensions_enabled(true);
            match extension_path_for_profile(&ui_dir) {
                Some(ext) => b.with_extensions_path(ext),
                None => b,
            }
        };
        let chrome = chrome_builder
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
            app: None,
            private,
            ctx: priv_ctx,
            private_dir,
            last_layout: (s.width, s.height, scale),
            split: SplitState::default(),
            window,
        });
        Some(self.windows.len() - 1)
    }

    /// Privates Fenster öffnen (Ctrl+Shift+N): eigenes Profil, Startseite, kein Verlauf.
    fn open_private_window(&mut self, elwt: &EventLoopWindowTarget<UserEvent>) {
        let pos = self.window.outer_position().map(|p| (p.x + 40, p.y + 40)).unwrap_or((180, 140));
        let Some(w) = self.spawn_window(elwt, pos, None, true) else { return };
        let _ = self.windows[w].window.set_title("Glassea – Privat");
        self.open_tab_in(w + 1, "", true, None);
        if let Some(win) = self.windows.get(w) {
            let _ = win.window.set_focus();
        }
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
        let ws_profile = workspace_webview_dir(&self.workspaces.active);
        let shortcuts_boot = shortcuts::content_boot(&self.profile, &self.accent);
        let built = {
            let Self { windows, ctx, proxy, downloads, .. } = self;
            let win = windows.get_mut(w - 1)?;
            // Privates Fenster: eigener Kontext, keine Extensions, kein Login-Probe (auch kein Bitwarden).
            let ext_profile = if win.private { None } else { Some(ws_profile.as_path()) };
            let mut flags = String::new();
            if win.private { flags.push_str("window.__profoxNoProbe = true;"); }
            // App-Fenster (PWA): keine Lesezeichen-Handlebar über der App.
            if win.app.is_some() { flags.push_str("window.__profoxNoShelf = true;"); }
            // Start- und interne Seiten sind keine Webseiten: Reader dort per Boot-Flag sperren.
            if start || internal.is_some() { flags.push_str("window.__profoxInternal = true;"); }
            let c = win.ctx.as_mut().unwrap_or(ctx);
            build_tab(&win.window, c, id, proxy, downloads, &html, &flags, ext_profile, win.private, &shortcuts_boot)
        };
        let mut tab = built.ok()?;
        if start {
            tab.is_start = true;
            let _ = tab.webview.set_background_color((0, 0, 0, 0));
        } else if internal.is_some() {
            tab.internal = internal;
        } else {
            privacy::note_typed(id, url);
            let _ = tab.webview.load_url(url);
            tab.url = url.to_string();
        }
        let win = self.windows.get_mut(w - 1)?;
        tab.pane = if win.split.on { win.split.active_pane.min(1) } else { 0 };
        let pane = tab.pane as usize;
        win.tabs.push(tab);
        win.active = id;
        if win.split.on {
            win.split.pane_active[pane] = id;
        } else {
            win.split.active_pane = 0;
            win.split.pane_active = [id, 0];
        }
        win.layout();
        win.push_tabs();
        self.touch_active();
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
        self.loginform_last.remove(&id);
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
                    self.split = SplitState::default();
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
                    normalize_tabs(&mut self.tabs, &mut self.split, &mut self.active, &shortcuts::apply_js(&self.profile));
                    self.touch_active();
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
                    if !empty {
                        normalize_tabs(&mut win.tabs, &mut win.split, &mut win.active, &shortcuts::apply_js(&self.profile));
                    }
                }
                if empty {
                    self.close_window(i);
                } else {
                    self.touch_active();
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
        // Ein privater Tab bleibt privat: das neue Fenster erbt den Wegwerf-Kontext.
        let private = src > 0 && self.windows.get(src - 1).map(|x| x.private).unwrap_or(false);
        let Some(dst) = self.spawn_window(elwt, pos, size, private) else { return };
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
        // Nie zwischen privatem und normalem Fenster schieben – die URL würde sonst
        // im anderen Profil auftauchen (Verlauf/Persistenz).
        let private = |w: usize| w > 0 && self.windows.get(w - 1).map(|x| x.private).unwrap_or(false);
        if private(src) != private(target) {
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
            Some(t) if t == src => {} // im eigenen Fenster losgelassen
            Some(t) => self.merge_tab(tab_id, t),
            None => self.tear_off(elwt, tab_id, (pt.0 - 80, pt.1 - 12)),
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
                    // Standalone gestartete App: letztes App-Fenster zu = Prozess beenden.
                    if self.standalone && self.windows.is_empty() {
                        *cf = ControlFlow::Exit;
                    }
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
            "newprivate" => self.open_private_window(elwt),
            "zoomin" => self.zoom_in(w, 1),
            "zoomout" => self.zoom_in(w, -1),
            "zoomreset" => self.zoom_in(w, 0),
            "print" => self.print_in(w),
            "screenshot" => self.screenshot_in(w, arg.trim().parse().ok()),
            "cc:pip" => self.toggle_pip_in(w, arg.trim().parse().ok()),
            "findbar" => self.open_find_in(w),
            "cc:reader" => self.toggle_reader_in(w, arg.trim().parse().ok()),
            "cc:translate" => self.translate_in(w, arg.trim().parse().ok()),
            "suggestenter" => self.nav_text_in(w, arg),
            "activate" => {
                if let Ok(id) = arg.parse() {
                    self.activate_any(id);
                }
            }
            "cc:activate" => {
                if let Ok(id) = arg.parse() {
                    self.activate_any(id);
                }
            }
            "cc:mute" => {
                if let Ok(id) = arg.parse() {
                    self.mute_tab(id);
                }
            }
            "tabsearch" => self.push_tab_search(w),
            "cc:split" | "split" => self.split_cmd_in(w, arg),
            "archivereopen" if !self.windows[w - 1].private => {
                if let Ok(i) = arg.parse() {
                    self.reopen_archive(i);
                }
            }
            "archivedelete" if !self.windows[w - 1].private => {
                if let Ok(i) = arg.parse() {
                    self.remove_archive(i);
                    self.push_tab_search(w);
                }
            }
            "reopenclosed" if !self.windows[w - 1].private => self.reopen_closed(),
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
            "bwmaster" => {
                let owner = self.windows.get(w - 1).map(|x| x.id).unwrap_or(0);
                self.bw_submit_master(owner, arg);
            }
            "bwcancel" => {
                let owner = self.windows.get(w - 1).map(|x| x.id).unwrap_or(0);
                self.bw_cancel_prompt(owner);
            }
            "bwlock" => self.bw_lock(),
            // Kommandopalette in Nebenfenstern (privat): Chrome-Webview modal über das ganze
            // Fenster legen, damit das Overlay nicht an der Leiste abgeschnitten wird.
            "paletteopen" => {
                let win = &mut self.windows[w - 1];
                win.uspace = true;
                win.bar_menu = false;
                win.layout();
                let _ = win.chrome.focus();
            }
            "paletteclose" => {
                let win = &mut self.windows[w - 1];
                if win.uspace {
                    win.uspace = false;
                    win.layout();
                }
                self.focus_active_in(w);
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
            let prev = self.active;
            self.active = id;
            if self.split.on {
                let pane = self.tabs.iter().find(|t| t.id == id).map(|t| t.pane.min(1)).unwrap_or(0);
                self.split.active_pane = pane;
                self.split.pane_active[pane as usize] = id;
            } else {
                self.split.active_pane = 0;
                self.split.pane_active = [id, 0];
            }
            // Beide sichtbaren Split-Panes bleiben Normal/aktiv, alle anderen Low.
            sync_visible_tabs(&mut self.tabs, &self.split, self.active, &shortcuts::apply_js(&self.profile));
            let now = Instant::now();
            if let Some(t) = self.tabs.iter_mut().find(|t| t.id == prev) {
                t.last_active = now;
            }
            // Tab-Wechsel schließt ein offenes User Space (Daten wären sonst veraltet).
            self.close_user_space();
            self.layout();
            self.push_tabs();
            self.focus_active();
        }
    }

    /// Split View steuern: ohne Argument umschalten, mit Tab-ID diesen Tab als Partner
    /// öffnen (bei aktivem Split in der nicht-aktiven Pane).
    fn toggle_split(&mut self) {
        self.split_cmd("");
    }

    fn split_cmd(&mut self, arg: &str) {
        let target = arg.trim().parse::<u64>().ok();
        if self.split.on {
            if let Some(id) = target {
                if id != self.active && self.tabs.iter().any(|t| t.id == id) {
                    let other = (1 - self.split.active_pane.min(1)) as usize;
                    for t in &mut self.tabs {
                        if t.id == id {
                            t.pane = other as u8;
                        }
                    }
                    self.split.pane_active[other] = id;
                    sync_visible_tabs(&mut self.tabs, &self.split, self.active, &shortcuts::apply_js(&self.profile));
                    self.layout();
                    self.push_tabs();
                    return;
                }
            }
            self.split.on = false;
            self.split.active_pane = 0;
            for t in &mut self.tabs {
                t.pane = 0;
            }
            self.split.pane_active = [self.active, 0];
            sync_visible_tabs(&mut self.tabs, &self.split, self.active, &shortcuts::apply_js(&self.profile));
            self.layout();
            self.push_tabs();
            return;
        }
        let active = self.active;
        let partner = choose_split_partner(
            &self.tabs.iter().map(|t| (t.id, t.last_active)).collect::<Vec<_>>(),
            active,
            target,
        );
        if let Some(p) = partner {
            for t in &mut self.tabs {
                if t.id == active {
                    t.pane = 0;
                } else if t.id == p {
                    t.pane = 1;
                }
            }
            self.split = SplitState { on: true, active_pane: 0, pane_active: [active, p] };
            sync_visible_tabs(&mut self.tabs, &self.split, self.active, &shortcuts::apply_js(&self.profile));
            self.layout();
            self.push_tabs();
            return;
        }
        // Kein zweiter Tab vorhanden: neuen Tab als rechte Pane öffnen, aktiver Tab bleibt links.
        let Some(new_id) = self.open_tab_in(0, "", true, None) else { return };
        for t in &mut self.tabs {
            if t.id == active {
                t.pane = 0;
            } else if t.id == new_id {
                t.pane = 1;
            }
        }
        self.split = SplitState { on: true, active_pane: 0, pane_active: [active, new_id] };
        self.active = active;
        sync_visible_tabs(&mut self.tabs, &self.split, self.active, &shortcuts::apply_js(&self.profile));
        self.layout();
        self.push_tabs();
        self.focus_active();
    }

    fn toggle_split_in(&mut self, w: usize) {
        self.split_cmd_in(w, "");
    }

    fn split_cmd_in(&mut self, w: usize, arg: &str) {
        if w == 0 {
            self.split_cmd(arg);
            return;
        }
        let target = arg.trim().parse::<u64>().ok();
        if self.windows.get(w - 1).map(|x| x.split.on).unwrap_or(false) {
            if let Some(id) = target {
                let can_use = self
                    .windows
                    .get(w - 1)
                    .map(|win| id != win.active && win.tabs.iter().any(|t| t.id == id))
                    .unwrap_or(false);
                if can_use {
                    if let Some(win) = self.windows.get_mut(w - 1) {
                        let other = (1 - win.split.active_pane.min(1)) as usize;
                        for t in &mut win.tabs {
                            if t.id == id {
                                t.pane = other as u8;
                            }
                        }
                        win.split.pane_active[other] = id;
                        sync_visible_tabs(&mut win.tabs, &win.split, win.active, &shortcuts::apply_js(&self.profile));
                        win.layout();
                        win.push_tabs();
                    }
                    return;
                }
            }
            if let Some(win) = self.windows.get_mut(w - 1) {
                win.split.on = false;
                win.split.active_pane = 0;
                for t in &mut win.tabs {
                    t.pane = 0;
                }
                win.split.pane_active = [win.active, 0];
                sync_visible_tabs(&mut win.tabs, &win.split, win.active, &shortcuts::apply_js(&self.profile));
                win.layout();
                win.push_tabs();
            }
            return;
        }
        let (active, partner) = match self.windows.get(w - 1) {
            Some(win) => {
                let active = win.active;
                let partner = choose_split_partner(
                    &win.tabs.iter().map(|t| (t.id, t.last_active)).collect::<Vec<_>>(),
                    active,
                    target,
                );
                (active, partner)
            }
            None => return,
        };
        if let Some(p) = partner {
            if let Some(win) = self.windows.get_mut(w - 1) {
                for t in &mut win.tabs {
                    if t.id == active {
                        t.pane = 0;
                    } else if t.id == p {
                        t.pane = 1;
                    }
                }
                win.split = SplitState { on: true, active_pane: 0, pane_active: [active, p] };
                sync_visible_tabs(&mut win.tabs, &win.split, win.active, &shortcuts::apply_js(&self.profile));
                win.layout();
                win.push_tabs();
            }
            return;
        }
        let Some(new_id) = self.open_tab_in(w, "", true, None) else { return };
        if let Some(win) = self.windows.get_mut(w - 1) {
            for t in &mut win.tabs {
                if t.id == active {
                    t.pane = 0;
                } else if t.id == new_id {
                    t.pane = 1;
                }
            }
            win.split = SplitState { on: true, active_pane: 0, pane_active: [active, new_id] };
            win.active = active;
            sync_visible_tabs(&mut win.tabs, &win.split, win.active, &shortcuts::apply_js(&self.profile));
            win.layout();
            win.push_tabs();
        }
        self.focus_active_in(w);
    }

    /// Ist der Tab in seinem Fenster gerade sichtbar (aktiver Tab oder zweite Split-Pane)?
    fn is_shown(&self, id: u64) -> bool {
        match self.tab_owner(id) {
            Some(0) => {
                let v = self.split.visible(self.active);
                id == v[0] || (self.split.on && id == v[1])
            }
            Some(w) => self
                .windows
                .get(w - 1)
                .map(|x| {
                    let v = x.split.visible(x.active);
                    id == v[0] || (x.split.on && id == v[1])
                })
                .unwrap_or(false),
            None => false,
        }
    }

    /// Klick in eine Pane macht deren Tab (und damit die Pane) aktiv – ohne Fokus zu stehlen.
    fn focus_pane_of(&mut self, id: u64) {
        match self.tab_owner(id) {
            Some(0) => {
                if !self.split.on {
                    return;
                }
                let pane = self.tab_ref(id).map(|t| t.pane.min(1)).unwrap_or(0);
                if self.split.pane_active[pane as usize] != id {
                    return;
                }
                let changed = self.active != id || self.split.active_pane != pane;
                if changed {
                    self.active = id;
                    self.split.active_pane = pane;
                }
                sync_visible_tabs(&mut self.tabs, &self.split, self.active, &shortcuts::apply_js(&self.profile));
                if changed {
                    self.push_tabs();
                }
            }
            Some(w) => {
                let changed = if let Some(win) = self.windows.get_mut(w - 1) {
                    if win.split.on {
                        let pane = win.tabs.iter().find(|t| t.id == id).map(|t| t.pane.min(1)).unwrap_or(0);
                        if win.split.pane_active[pane as usize] == id
                            && (win.active != id || win.split.active_pane != pane)
                        {
                            win.active = id;
                            win.split.active_pane = pane;
                            sync_visible_tabs(&mut win.tabs, &win.split, win.active, &shortcuts::apply_js(&self.profile));
                            true
                        } else {
                            false
                        }
                    } else {
                        false
                    }
                } else {
                    false
                };
                if changed {
                    self.windows[w - 1].push_tabs();
                }
            }
            None => {}
        }
    }

    fn active_load(&mut self, url: &str) {
        self.close_user_space();
        // Eingetippter/gepasteter Dateipfad wird als file://-URL geöffnet.
        if let Some(f) = path_to_file_url(url) {
            self.active_load(&f);
            return;
        }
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
            privacy::note_typed(t.id, url);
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
        let top = if self.window.fullscreen().is_some() {
            CHROME_H
        } else {
            0.0
        };
        let left = self.suggest_geom.0;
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
            left = left,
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
                let (can_back, can_fwd) = nav_state(&t.webview);
                serde_json::json!({
                    "id": t.id,
                    "title": t.title,
                    "url": t.url,
                    "favicon": t.favicon,
                    "canBack": can_back,
                    "canFwd": can_fwd,
                    "isStart": t.is_start,
                    "blocks": t.blocks.load(Ordering::Relaxed),
                    "shields": blocking::with(|b| blocking::host_of(&t.url).map(|h| b.shields_on(&h)).unwrap_or(true)).unwrap_or(true),
                    "perms": permissions::state(&blocking::host_of(&t.url).unwrap_or_default()),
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
        let downloads: serde_json::Value = serde_json::from_str(&self.downloads.lock().unwrap().json_public())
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
        let sync_dir = self
            .profile
            .get("settings")
            .and_then(|s| s.get("sync_dir"))
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .trim()
            .to_string();
        if sync_dir.is_empty() {
            self.sync_last = None;
            self.sync_status.clear();
            self.sync_error = false;
        }
        let sync_last = if sync_dir.is_empty() {
            None
        } else {
            self.sync_last
                .or_else(|| sync::remote_exported(std::path::Path::new(&sync_dir)))
        };
        let sync_payload = serde_json::json!({
            "last": sync_last,
            "status": self.sync_status,
            "busy": self.sync_busy,
            "error": self.sync_error
        });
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
            "windowsAccent": accent_color().unwrap_or_else(|| "#60cdff".into()),
            "userscripts": userscripts::userscripts_payload(),
            "usercss": userscripts::usercss_payload(),
            "appTheme": userscripts::theme_payload(),
            "shortcuts": shortcuts::client_cfg(&self.profile),
            "user": std::env::var("USERNAME").unwrap_or_default(),
            "profile": &self.profile,
            "workspaces": workspaces_json(&self.workspaces, self.tabs.len()),
            "address": &self.addr,
            "addrErr": &self.addr_err,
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
            // Einzige Quelle für Default und Länge der Übersetzer-Vorlage (nicht in JS pflegen).
            "translatorDefault": DEFAULT_TRANSLATOR_URL,
            "translatorMax": TRANSLATOR_TEMPLATE_MAX,
            "sync": sync_payload,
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
        self.shelf_peek = false;
        if !self.uspace {
            return;
        }
        self.uspace = false;
        self.layout();
        let _ = self.chrome.evaluate_script("profox.hideUserSpace(); profox.hideShelf();");
        // Handlebar im aktiven Tab zurücksetzen (sie hing ggf. als Einkärbung am Panel).
        if let Some(t) = self.tabs.iter().find(|t| t.id == self.active) {
            let _ = t.webview.evaluate_script("window.__hbRelease && window.__hbRelease()");
        }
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
        // Dialog modal über das ganze Fenster legen.
        let set = !credentials::pin_is_set(&self.pin_path());
        if !self.uspace {
            self.uspace = true;
            self.pin_uspace = true;
            self.layout();
            self.raise_chrome();
        }
        let _ = self.chrome.focus();
        let _ = self.chrome.evaluate_script(&format!("profox.showPinPrompt({set});"));
    }

    fn hide_pin_prompt(&mut self) {
        let _ = self.chrome.evaluate_script("profox.hidePinPrompt();");
        if self.pin_uspace {
            self.pin_uspace = false;
            if self.uspace {
                self.uspace = false;
                self.layout();
            }
        }
    }

    fn cred_unlocked(&mut self) {
        self.cred_unlock = Some(Instant::now());
        self.hide_pin_prompt();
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
        let js = toast_script(kind, title, text);
        if self.uspace {
            let _ = self.chrome.evaluate_script(&js);
        } else {
            self.active_eval(&js);
        }
    }

    /// Toast im angegebenen Tab (z. B. privates Nebenfenster). Ist der Tab inzwischen
    /// geschlossen, passiert nichts – kein Leak in die Hauptleiste.
    fn toast_tab(&mut self, tab_id: u64, kind: &str, title: &str, text: &str) {
        let js = toast_script(kind, title, text);
        if let Some(t) = self.find_tab_mut(tab_id) {
            let _ = t.webview.evaluate_script(&js);
        }
    }

    fn cred_notice(&mut self, text: &str) {
        self.toast("key", "Passwörter", text);
    }

    /// Speichert das Shell-Profil (Name + Avatar) atomar.
    fn save_profile(&self) {
        if let Ok(s) = serde_json::to_string_pretty(&self.profile) {
            let _ = write_atomic(&data_dir().join("profile.json"), s.as_bytes());
        }
    }

    /// Hauptfenster-Tabs atomar sichern (private Fenster leben nur in self.windows).
    /// Schreibt nur session.json (Spiegel des aktiven Workspace) und aktualisiert den
    /// Workspace im Speicher – workspaces.json erst bei Workspace-Änderungen/Beenden.
    fn save_session(&mut self) {
        let allowed = session_save_allowed(self.session_ready, session_restore_enabled(&self.profile));
        if !allowed {
            return;
        }
        let (tabs, active) = self.main_session_tabs();
        if !persist_workspace_tabs(&mut self.workspaces, true, tabs.clone(), active) {
            return;
        }
        self.write_session_mirror(&tabs, active);
    }

    fn main_session_tabs(&self) -> (Vec<SessionTab>, usize) {
        let tabs = self
            .tabs
            .iter()
            .map(|t| SessionTab { url: t.url.clone(), title: t.title.clone(), is_start: t.is_start })
            .collect();
        let active = self.tabs.iter().position(|t| t.id == self.active).unwrap_or(0);
        (tabs, active)
    }

    /// session.json als Spiegel des zuletzt genutzten Workspace schreiben (leere Liste leert ihn).
    fn write_session_mirror(&self, tabs: &[SessionTab], active: usize) {
        let ses = Session { tabs: tabs.to_vec(), active };
        if let Ok(s) = serde_json::to_vec(&ses) {
            if let Err(e) = write_atomic(&session_path(), &s) {
                eprintln!("session.json speichern fehlgeschlagen: {e}");
            }
        }
    }

    /// workspaces.json atomar schreiben; Fehler gehen an den Aufrufer (Toast).
    fn save_workspaces(&self) -> Result<(), String> {
        if self.workspaces_locked {
            return Err("Originaldatei konnte nicht als .json.corrupt gesichert werden".into());
        }
        let s = serde_json::to_vec_pretty(&self.workspaces).map_err(|e| e.to_string())?;
        write_atomic(&workspaces_path(), &s).map_err(|e| e.to_string())
    }

    fn save_workspaces_notify(&mut self) {
        if let Err(e) = self.save_workspaces() {
            self.toast("error", "Workspaces", &format!("Speichern fehlgeschlagen: {e}"));
        }
    }

    /// Workspace-Liste an die Leiste schicken (Umschalter links in der Tab-Zeile).
    fn push_workspaces(&self) {
        let data = workspaces_json(&self.workspaces, self.tabs.len());
        let _ = self
            .chrome
            .evaluate_script(&format!("window.profox && profox.setWorkspaces({data});"));
    }

    /// Tabs in das Hauptfenster bauen: erste vorhandene Startseite wird wiederverwendet,
    /// sonst werden neue Tabs angelegt (Workspace-Wechsel und Start-Restore teilen sich das).
    fn restore_into_main(&mut self, tabs: &[SessionTab], active: usize) {
        if tabs.is_empty() {
            if self.tabs.is_empty() {
                self.new_tab();
            }
            return;
        }
        for (i, st) in tabs.iter().enumerate() {
            if i > 0 || self.tabs.is_empty() {
                self.new_tab();
            }
            let id = self.active;
            if let Some(t) = self.tabs.iter_mut().find(|t| t.id == id) {
                t.title = st.title.clone();
                if st.is_start || st.url.is_empty() {
                    t.is_start = true;
                    t.url = String::new();
                    let _ = t.webview.set_background_color((0, 0, 0, 0));
                } else {
                    t.is_start = false;
                    t.url = st.url.clone();
                    let _ = t.webview.set_background_color(page_bg().0);
                    let _ = t.webview.load_url(&st.url);
                }
            }
        }
        let idx = active.min(self.tabs.len() - 1);
        self.activate(self.tabs[idx].id);
    }

    /// Tabs des aktiven Workspace beim Start laden; Nebenfenster und private Fenster werden
    /// in v0 nicht wiederhergestellt. `session.json` dient nur bei der einmaligen
    /// Erstmigration in den Standard-Workspace als Fallback.
    fn restore_session(&mut self) {
        self.session_ready = true;
        if !session_restore_enabled(&self.profile) {
            return;
        }
        let active_id = self.workspaces.active.clone();
        let stored = self
            .workspaces
            .workspaces
            .iter()
            .find(|w| w.id == active_id)
            .filter(|w| !w.tabs.is_empty())
            .map(|w| (w.tabs.clone(), w.active));
        let (tabs, active) = match stored {
            Some(v) => v,
            None => {
                // Fallback nur für den Standard-Workspace bei der Erstmigration
                // (workspaces.json gab es beim Start noch nicht).
                if active_id != DEFAULT_WORKSPACE_ID || !self.session_migration {
                    return;
                }
                let Ok(s) = std::fs::read_to_string(session_path()) else { return };
                let Ok(ses) = serde_json::from_str::<Session>(&s) else { return };
                if ses.tabs.is_empty() {
                    return;
                }
                (ses.tabs, ses.active)
            }
        };
        self.restore_into_main(&tabs, active);
    }

    /// Workspace wechseln: aktuelle Tabs im Quell-Workspace sichern, eigenes WebView2-Profil
    /// des Ziels laden (data_dir\webview-ws-<id>, Standard = webview) und dessen Tabs öffnen.
    /// Wechsel ist gesperrt, solange nicht-private Nebenfenster offen sind (die hingen sonst
    /// im alten Profil, neue Tabs im neuen). Private Fenster bleiben unberührt.
    fn switch_workspace(&mut self, target: &str) {
        if target == self.workspaces.active {
            return;
        }
        let flags: Vec<bool> = self.windows.iter().map(|w| w.private).collect();
        if workspace_switch_blocked(&flags) {
            self.toast(
                "error",
                "Workspaces",
                "Bitte nicht-private Nebenfenster schließen, bevor du den Workspace wechselst.",
            );
            return;
        }
        let (tabs, active) = self.main_session_tabs();
        let Some(sw) = workspace_switch(&mut self.workspaces, tabs, active, target) else { return };
        self.tabs.clear();
        self.active = 0;
        self.groups.clear();
        self.split = SplitState::default();
        let wdir = workspace_webview_dir(&sw.id);
        let _ = std::fs::create_dir_all(&wdir);
        self.ctx = WebContext::new(Some(wdir));
        self.save_workspaces_notify();
        self.restore_into_main(&sw.tabs, sw.active);
        // session.json bleibt der Spiegel des zuletzt genutzten Workspace (auch leer).
        self.write_session_mirror(&sw.tabs, sw.active);
        self.session_ready = true;
        self.push_workspaces();
        if self.uspace {
            self.close_user_space();
        }
    }

    /// Tab-Ton über WebView2 umschalten (ICoreWebView2_8::IsMuted/SetIsMuted).
    fn mute_tab(&mut self, id: u64) {
        use webview2_com::Microsoft::Web::WebView2::Win32::ICoreWebView2_8;
        use windows_core::Interface;
        let Some(t) = self.find_tab_mut(id) else { return };
        let Ok(core) = t.webview.webview().cast::<ICoreWebView2_8>() else { return };
        let mut cur = windows_core::BOOL(0);
        let now_muted = !(unsafe { core.IsMuted(&mut cur).is_ok() && cur.0 != 0 });
        if unsafe { core.SetIsMuted(now_muted) }.is_ok() {
            t.muted = now_muted;
            // Icon in allen Leisten aktualisieren (der Tab kann in einem Nebenfenster liegen).
            self.push_tabs();
            for win in self.windows.iter_mut() {
                win.push_tabs();
            }
        }
    }

    /// Tab-spezifisch neu laden (Content-IPC wirkt auf den sendenden Tab, auch im Split View).
    fn reload_tab_by_id(&mut self, id: u64) {
        let internal = match self.tab_ref(id) {
            Some(t) if t.is_start => return,
            Some(t) => t.internal.is_some(),
            None => return,
        };
        let html = if internal { Some(self.creds_page_html()) } else { None };
        let Some(t) = self.find_tab_mut(id) else { return; };
        if let Some(html) = html {
            let _ = t.webview.load_html(&html);
        } else {
            let _ = t.webview.evaluate_script("location.reload()");
        }
    }

    /// Startseite in genau dem sendenden Tab öffnen (Content-IPC, auch im nicht-aktiven Split-Pane).
    fn home_tab(&mut self, id: u64) {
        let owner = self.tab_owner(id).unwrap_or(0);
        let html = self.start_html.clone();
        let Some(t) = self.find_tab_mut(id) else { return; };
        let _ = t.webview.set_background_color((0, 0, 0, 0));
        let _ = t.webview.load_html(&html);
        t.url = String::new();
        t.is_start = true;
        t.internal = None;
        t.zoom = 1.0;
        let _ = t.webview.zoom(1.0);
        if owner == 0 {
            self.push_tabs();
        } else if let Some(win) = self.windows.get_mut(owner - 1) {
            win.push_tabs();
        }
    }

    /// Offene User-Space-View auf „Einstellungen“ halten und neu zeichnen.
    fn show_settings_if_open(&mut self) {
        if self.uspace {
            self.uspace_view = Some("settings".into());
            self.show_user_space();
        }
    }

    /// Datei-Sync (cc:sync) starten: Datei-I/O und Merge laufen im Thread auf Klonen;
    /// übernommen wird erst nach erfolgreichem Remote-Save über `UserEvent::SyncDone`.
    /// Nur Hauptfenster (private Fenster erreichen handle_cc nicht).
    fn start_sync(&mut self) {
        if self.sync_busy {
            return;
        }
        let dir = self
            .profile
            .get("settings")
            .and_then(|s| s.get("sync_dir"))
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .trim()
            .to_string();
        if dir.is_empty() {
            self.sync_last = None;
            self.sync_status.clear();
            self.sync_error = false;
            self.show_settings_if_open();
            self.toast("info", "Sync", "Kein Sync-Ordner gesetzt");
            return;
        }
        let dir_path = std::path::PathBuf::from(&dir);
        if let Err(e) = sync::check_sync_dir(&dir_path) {
            self.sync_status = format!("Fehler: {e}");
            self.sync_error = true;
            self.show_settings_if_open();
            self.toast("error", "Sync", &e);
            return;
        }
        let device = sync::device_name();
        let now = sync::unix_now();
        let mut bookmarks = self.bm.clone();
        let mut workspaces = self.workspaces.clone();
        let mut startcfg = self.start_cfg.clone();
        let mut profile = self.profile.clone();
        let proxy = self.proxy.clone();
        self.sync_busy = true;
        self.sync_status = "Synchronisiere…".into();
        self.sync_error = false;
        self.show_settings_if_open();
        std::thread::spawn(move || {
            let res = {
                let state = sync::LocalState {
                    bookmarks: &mut bookmarks,
                    workspaces: &mut workspaces,
                    startcfg: &mut startcfg,
                    profile: &mut profile,
                };
                sync::sync_dir(&dir_path, state, &device, now)
            };
            let payload = res.map(|outcome| SyncApplied {
                outcome,
                bookmarks,
                workspaces,
                startcfg,
                profile,
            });
            let _ = proxy.send_event(UserEvent::SyncDone(payload));
        });
    }

    /// Ergebnis des Sync-Threads übernehmen (nur bei Ok wurden alle Dateien geschrieben).
    fn finish_sync(&mut self, res: Result<SyncApplied, String>) {
        self.sync_busy = false;
        match res {
            Ok(applied) => {
                let report = applied.outcome.report;
                self.bm = applied.bookmarks;
                self.workspaces = applied.workspaces;
                self.start_cfg = applied.startcfg;
                self.profile = applied.profile;
                if report.bookmarks_added > 0 {
                    self.bm.save(&self.bm_path);
                    // Gemergte Lesezeichen dürfen nicht per Undo verschwinden.
                    self.bm_undo = None;
                }
                if report.startcfg_adopted {
                    if let Ok(s) = serde_json::to_string_pretty(&self.start_cfg) {
                        let _ = write_atomic(&data_dir().join("start.json"), s.as_bytes());
                    }
                }
                if report.bookmarks_added > 0 || report.startcfg_adopted {
                    self.push_bookmarks();
                    self.reload_start_tabs();
                }
                if report.workspaces_added > 0 {
                    self.save_workspaces_notify();
                    self.push_workspaces();
                }
                if !report.settings_adopted.is_empty() {
                    self.save_profile();
                    let https_only = self
                        .profile
                        .get("settings")
                        .and_then(|s| s.get("https_only"))
                        .and_then(|v| v.as_str())
                        .map(|v| v != "0")
                        .unwrap_or(true);
                    privacy::set_enabled(https_only);
                    self.push_privacy_settings();
                    self.push_shortcuts();
                }
                let msg = format!(
                    "Synchronisiert ({} Lesezeichen, {} Workspaces)",
                    report.bookmarks_total, report.workspaces_total
                );
                self.sync_last = Some(applied.outcome.exported);
                self.sync_status = msg.clone();
                self.sync_error = false;
                self.show_settings_if_open();
                self.toast("success", "Sync", &msg);
            }
            Err(e) => {
                self.sync_status = format!("Fehler: {e}");
                self.sync_error = true;
                self.show_settings_if_open();
                self.toast("error", "Sync", &e);
            }
        }
    }

    /// Inaktive Tabs nach TAB_SLEEP_SECS per TrySuspend schlafen legen (im 1,5-s-Poll).
    /// Nie den aktiven Tab, nie Tabs mit Ton; das Ergebnis kommt über UserEvent::TabSuspended.
    fn poll_tab_sleep(&mut self) {
        // Laufende Downloads nie einfrieren (Download-Objekte kennen ihre Tab-ID nicht).
        if self.downloads.lock().unwrap().active_count() > 0 {
            return;
        }
        let now = Instant::now();
        let proxy = self.proxy.clone();
        let active = self.active;
        let shown = self.split.visible(active);
        // last_active nach jedem Versuch zurück setzen: kein 1,5-s-Hämmern bei synchronem Fehler.
        // Der Callback (TabSuspended) setzt asleep oder lässt den Tab weitere TAB_SLEEP_SECS in Ruhe.
        for t in &mut self.tabs {
            // Beide sichtbaren Split-Panes laufen lassen, nicht nur die aktive Pane.
            if t.id == shown[0] || (self.split.on && t.id == shown[1]) {
                continue;
            }
            if should_sleep_tab(t.id, active, t.asleep, t.last_active, now, t.audio) {
                try_suspend_tab(t, &proxy);
                t.last_active = now;
            }
        }
        for w in &mut self.windows {
            let shown = w.split.visible(w.active);
            let split_on = w.split.on;
            let wa = w.active;
            for t in &mut w.tabs {
                if t.id == shown[0] || (split_on && t.id == shown[1]) {
                    continue;
                }
                if should_sleep_tab(t.id, wa, t.asleep, t.last_active, now, t.audio) {
                    try_suspend_tab(t, &proxy);
                    t.last_active = now;
                }
            }
        }
    }

    /// Tab-Suche: Liste aller Tabs der Fenster an die auslösende Leiste schicken.
    /// Eine private Leiste sieht nur private Fenster und nie das Archiv (keine Spuren).
    fn push_tab_search(&self, w: usize) {
        let private = w > 0 && self.windows.get(w - 1).map(|x| x.private).unwrap_or(false);
        let chrome = if w == 0 { &self.chrome } else { &self.windows[w - 1].chrome };
        let mut out: Vec<serde_json::Value> = vec![];
        let add = |list: &[Tab], win: usize, out: &mut Vec<serde_json::Value>| {
            for t in list {
                out.push(serde_json::json!({
                    "id": t.id, "title": t.title, "url": t.url, "win": win
                }));
            }
        };
        if !private {
            add(&self.tabs, 0, &mut out);
        }
        for (i, win) in self.windows.iter().enumerate() {
            if win.private == private {
                add(&win.tabs, i + 1, &mut out);
            }
        }
        let list = serde_json::to_string(&out).unwrap_or_else(|_| "[]".into());
        let archive = if private {
            "[]".into()
        } else {
            serde_json::to_string(
                &self
                    .archive
                    .iter()
                    .enumerate()
                    .map(|(i, c)| serde_json::json!({
                        "i": i, "title": c.title, "url": c.url, "isStart": c.is_start
                    }))
                    .collect::<Vec<_>>(),
            )
            .unwrap_or_else(|_| "[]".into())
        };
        let _ = chrome.evaluate_script(&format!("profox.showTabSearch({list}, {archive});"));
    }

    /// Tab in seinem Besitzerfenster aktivieren (für Tab-Suche und cc:activate).
    fn activate_any(&mut self, id: u64) {
        match self.tab_owner(id) {
            Some(0) => self.activate(id),
            Some(w) => {
                self.activate_in(w, id);
                let _ = self.windows[w - 1].window.set_focus();
            }
            None => {}
        }
    }

    /// Geschlossenen Tab für Ctrl+Shift+T und das Archiv merken – nie aus privaten Fenstern.
    fn remember_closed(&mut self, id: u64) {
        let Some(w) = self.tab_owner(id) else { return };
        if w > 0 && self.windows[w - 1].private {
            return;
        }
        let Some(t) = self.tab_ref(id) else { return };
        let (url, title, is_start) = (t.url.clone(), t.title.clone(), t.is_start);
        let c = ClosedTab { url, title, is_start, win: w };
        push_closed(&mut self.closed, c.clone());
        // Archiv: dauerhaft in profox-data/archive.json, neueste zuerst, max. ARCHIVE_MAX.
        // Nur wieder öffnbare Einträge (http/https/Startseite) – keine file:/magnet:-Ziele.
        if c.is_start || history_url_ok(&c.url) {
            push_archive(&mut self.archive, c);
            self.save_archive();
        }
    }

    fn save_archive(&self) {
        if let Ok(s) = serde_json::to_string(&self.archive) {
            let _ = write_atomic(&archive_path(), s.as_bytes());
        }
    }

    /// Tab aus dem Archiv (Index, 0 = neuester) im Hauptfenster wiederöffnen.
    fn reopen_archive(&mut self, idx: usize) {
        let Some(c) = self.archive.get(idx).cloned() else { return };
        if self.uspace {
            self.close_user_space();
        }
        if c.is_start || c.url.is_empty() {
            self.new_tab_in(0);
            return;
        }
        if !history_url_ok(&c.url) {
            return;
        }
        let id = self.open_tab_in(0, &c.url, false, None).unwrap_or(0);
        if let Some(t) = self.find_tab_mut(id) {
            t.title = c.title.clone();
        }
    }

    /// Eintrag aus dem Archiv löschen (Index, 0 = neuester).
    fn remove_archive(&mut self, idx: usize) {
        if idx < self.archive.len() {
            self.archive.remove(idx);
            self.save_archive();
        }
    }

    /// Letzten geschlossenen Tab im ursprünglichen Fenster wiederöffnen.
    fn reopen_closed(&mut self) {
        let Some(c) = self.closed.pop() else { return };
        // Fenster inzwischen geschlossen -> Hauptfenster als Fallback.
        let w = if c.win > 0 && c.win <= self.windows.len() && !self.windows[c.win - 1].private {
            c.win
        } else {
            0
        };
        if c.is_start || c.url.is_empty() {
            self.new_tab_in(w);
            return;
        }
        let id = if w == 0 {
            self.new_tab();
            self.active_load(&c.url);
            self.active
        } else {
            self.open_tab_in(w, &c.url, false, None).unwrap_or(0)
        };
        if let Some(t) = self.find_tab_mut(id) {
            t.title = c.title.clone();
        }
    }

    fn push_privacy_settings(&self) {
        let _ = self.chrome.evaluate_script(&format!(
            "window.profox && profox.setHttpsOnly({});",
            privacy::enabled()
        ));
    }

    /// Gemergte Shortcut-/Gesten-Bindings an alle Leisten und Seiten schieben (inkl. privater Fenster).
    fn push_shortcuts(&self) {
        let js = shortcuts::apply_js(&self.profile);
        let _ = self.chrome.evaluate_script(&js);
        for t in &self.tabs {
            let _ = t.webview.evaluate_script(&js);
        }
        for w in &self.windows {
            let _ = w.chrome.evaluate_script(&js);
            for t in &w.tabs {
                let _ = t.webview.evaluate_script(&js);
            }
        }
    }

    /// Aktuelle Shortcut-/Gesten-Bindings in genau einen Tab nachziehen (Navigation/Resume).
    fn push_shortcuts_to_tab(&self, id: u64) {
        let Some(t) = self.tab_ref(id) else { return; };
        let _ = t.webview.evaluate_script(&shortcuts::apply_js(&self.profile));
    }

    /// Löscht die im Dialog ausgewählten Datenkategorien (Bitmaske 1/2/4/8).
    fn clear_data(&mut self, arg: &str) {
        let mask: u8 = arg.parse().unwrap_or(0);
        let mut done = Vec::new();
        if mask & 1 != 0 {
            self.history.clear();
            let _ = std::fs::remove_file(&self.history_path);
            // Tab-Archiv und „zuletzt geschlossen“ enthalten besuchte URLs -> geht mit dem Verlauf.
            self.archive.clear();
            self.closed.clear();
            let _ = std::fs::remove_file(archive_path());
            done.push("Verlauf");
        }
        if mask & 2 != 0 {
            self.downloads.lock().unwrap().clear();
            done.push("Downloads");
        }
        if mask & 4 != 0 {
            let old = format!("window.START_CFG = {};", firefox::cfg_json(&self.start_cfg));
            if let Some(o) = self.start_cfg.as_object_mut() {
                o.insert("searches".into(), serde_json::json!([]));
            }
            let new = format!("window.START_CFG = {};", firefox::cfg_json(&self.start_cfg));
            self.start_html = self.start_html.replace(&old, &new);
            if let Ok(s) = serde_json::to_string_pretty(&self.start_cfg) {
                let _ = write_atomic(&data_dir().join("start.json"), s.as_bytes());
            }
            // Offene Startseiten neu laden, damit der Suchverlauf auch im Speicher weg ist.
            for t in &self.tabs {
                if t.is_start {
                    let _ = t.webview.load_html(&self.start_html);
                }
            }
            for w in &self.windows {
                for t in &w.tabs {
                    if t.is_start {
                        let _ = t.webview.load_html(&self.start_html);
                    }
                }
            }
            done.push("Suchverlauf");
        }
        if mask & 8 != 0 {
            let ok = self
                .tabs
                .iter()
                .find(|t| t.id == self.active)
                .map(|t| privacy::clear_web_data(&t.webview))
                .unwrap_or(false);
            if ok {
                done.push("Website-Daten");
            }
        }
        self.uspace_view = Some("cleardata".into());
        self.show_user_space();
        if done.is_empty() {
            self.toast("info", "Daten löschen", "Nichts gelöscht");
        } else {
            self.toast("success", "Daten gelöscht", &done.join(", "));
        }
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
                            note = match credentials::save_store(&cred_path, &creds) {
                                Ok(()) => format!(
                                    "{n} Passwörter aus Firefox übernommen - User Space (Ctrl+K) oder Ctrl+Shift+P zum Ausfüllen."
                                ),
                                Err(e) => format!("{n} Passwörter importiert, aber Speichern fehlgeschlagen: {e}"),
                            };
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

    /// Speichert die Passwörter – nie, wenn der Store beim Start nicht lesbar war (sonst Datenverlust).
    fn save_creds(&mut self) {
        if !self.cred_err.is_empty() {
            self.toast("error", "Passwörter", "Store nicht lesbar – Speichern gesperrt. Datei sichern und neu starten.");
            return;
        }
        if let Err(e) = credentials::save_store(&self.cred_path, &self.creds) {
            self.toast("error", "Passwörter", &e);
        }
    }

    fn cred_after_change(&mut self) {
        self.save_creds();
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
        self.fill_login_in(self.active, &login.user, &login.pass);
    }

    /// Füllt Benutzername + Passwort in das Login-Formular des Tabs (gemeinsam für
    /// Glassea-Store und Bitwarden; natives Value-Setter-Event, Passwort nie in der Leiste).
    fn fill_login_in(&self, tab_id: u64, login_user: &str, login_pass: &str) {
        let (user, pass) = (js_str(login_user), js_str(login_pass));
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
  const uval = {user};
  if (user && uval) set(user, uval);
}})();
"#
        );
        if let Some(t) = self.tab_ref(tab_id) {
            let _ = t.webview.evaluate_script(&js);
        }
    }

    /// Ziel-Infos eines Tabs für das Login-Menü (Glassea nur Hauptfenster, Bitwarden nur nicht-privat).
    fn menu_target(&self, tab_id: u64) -> Option<MenuTarget> {
        let w = self.tab_owner(tab_id)?;
        let tab = self.tab_ref(tab_id)?;
        let (owner, private) = if w == 0 {
            (0, false)
        } else {
            let win = self.windows.get(w - 1)?;
            (win.id, win.private)
        };
        Some(MenuTarget {
            tab_id,
            w,
            owner,
            private,
            origin: origin_of(&tab.url),
            host: bitwarden::host_from_url(&tab.url),
        })
    }

    fn bw_touch(&mut self) {
        self.bw_last_used = Some(Instant::now());
    }

    /// Status/Einträge/Session verwerfen und laufende Abfragen invalidieren (Zeroize per Drop).
    fn bw_discard(&mut self) {
        self.bw_session = None;
        self.bw_owner = None;
        self.bw_status = None;
        self.bw_status_err.clear();
        self.bw_items.clear();
        self.bw_items_host.clear();
        self.bw_items_origin.clear();
        self.bw_items_err.clear();
        self.bw_probe = None;
        self.bw_probe_busy = false;
        self.bw_grant = None;
        self.bw_last_used = None;
        self.bw_gen = self.bw_gen.wrapping_add(1);
    }

    /// Idle-Timeout (10 Min): Session-Key und gecachte Klartext-Passwörter fliegen raus.
    fn bw_check_idle(&mut self) {
        if self.bw_session.is_none() && self.bw_items.is_empty() && self.bw_items_host.is_empty() {
            return;
        }
        let expired = self
            .bw_last_used
            .map(|t| t.elapsed().as_secs() >= BW_IDLE_SECS)
            .unwrap_or(true);
        if expired {
            self.bw_discard();
            self.toast("info", "Bitwarden", "Sitzung abgelaufen – bitte erneut entsperren");
        }
    }

    /// Einmal-Freigabe für das aktuell gerenderte Login-Menü eines Tabs erzeugen.
    fn bw_new_grant(&mut self, target: &MenuTarget) -> String {
        self.bw_grant_seq = self.bw_grant_seq.wrapping_add(1);
        let ts = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let token = format!("{:x}{:x}{:x}", std::process::id(), self.bw_grant_seq, ts);
        let token: String = token.chars().take(32).collect();
        self.bw_grant = Some(BwGrant {
            tab: target.tab_id,
            origin: target.origin.clone(),
            token: token.clone(),
        });
        token
    }

    fn bw_grant_ok(&self, tab_id: u64, origin: &str, token: &str) -> bool {
        self.bw_grant
            .as_ref()
            .map(|g| !token.is_empty() && g.tab == tab_id && g.origin == origin && g.token == token)
            .unwrap_or(false)
    }

    /// Statusabfrage im Thread starten (nie zwei gleichzeitig).
    fn bw_start_status(&mut self, target: &MenuTarget) {
        if self.bw_probe_busy {
            return;
        }
        self.bw_probe_busy = true;
        self.bw_status_err.clear();
        self.bw_probe = Some(BwProbe {
            tab: target.tab_id,
            origin: target.origin.clone(),
            host: target.host.clone(),
        });
        let bin = bitwarden::binary(&self.profile);
        let generation = self.bw_gen;
        let proxy = self.proxy.clone();
        std::thread::spawn(move || {
            let res = bitwarden::status_with(&bin, &bitwarden::SystemRunner);
            let _ = proxy.send_event(UserEvent::BwStatus(generation, res));
        });
    }

    /// Eintragsliste im Thread starten (nie zwei gleichzeitig); Session nur per Arc im Speicher.
    fn bw_start_list(&mut self, target: &MenuTarget) {
        if self.bw_probe_busy || target.host.is_empty() {
            return;
        }
        self.bw_probe_busy = true;
        self.bw_items_err.clear();
        self.bw_probe = Some(BwProbe {
            tab: target.tab_id,
            origin: target.origin.clone(),
            host: target.host.clone(),
        });
        let bin = bitwarden::binary(&self.profile);
        let session = self.bw_session.clone();
        let host = target.host.clone();
        let generation = self.bw_gen;
        let proxy = self.proxy.clone();
        std::thread::spawn(move || {
            let res = bitwarden::list_with(&bin, &host, session.as_deref(), &bitwarden::SystemRunner);
            let _ = proxy.send_event(UserEvent::BwItems(generation, res));
        });
    }

    /// Autofill-Menü direkt über/unter dem fokussierten Passwortfeld in der Seite.
    /// Zeigt Glassea-Logins (Hauptfenster) und – wenn aktiviert – Bitwarden-Einträge.
    /// Passwörter bleiben aus dem Seiten-DOM, bis der Nutzer einen Eintrag wählt.
    fn render_login_menu_for(&mut self, tab_id: u64, fetch: bool) {
        let Some(target) = self.menu_target(tab_id) else { return };
        if target.origin.is_empty() {
            return;
        }
        let mut items: Vec<serde_json::Value> = Vec::new();
        // Glassea-Store: nur im Hauptfenster und nur bei lesbarem Store (kein Ladefehler).
        if target.w == 0 && !target.private && self.cred_err.is_empty() {
            let mut rows = Vec::new();
            for (i, c) in self.creds.iter().enumerate() {
                if origin_of(&c.origin) == target.origin {
                    rows.push(serde_json::json!({ "c": format!("credlogin {i}"), "u": c.user }));
                }
            }
            if !rows.is_empty() {
                items.push(serde_json::json!({ "h": "Gespeicherte Logins" }));
                items.extend(rows);
            }
        }
        // Bitwarden: nur in nicht-privaten Fenstern; Status/Liste laufen im Thread und werden gecacht.
        if !target.private && bitwarden::enabled(&self.profile) && !target.host.is_empty() {
            let mut rows: Vec<serde_json::Value> = Vec::new();
            let mut ready = false;
            let mut locked_action = false;
            if self.bw_session.is_some() {
                ready = true;
            } else if let Some(st) = self.bw_status {
                match st {
                    bitwarden::Status::Locked => locked_action = true,
                    bitwarden::Status::Unlocked => ready = true,
                    bitwarden::Status::Unauthenticated => {
                        rows.push(serde_json::json!({ "u": "Nicht angemeldet – zuerst `bw login` in der Bitwarden-CLI ausführen", "d": true }));
                    }
                }
            } else if !self.bw_status_err.is_empty() {
                if fetch && !self.bw_probe_busy {
                    self.bw_start_status(&target);
                    rows.push(serde_json::json!({ "u": "Bitwarden wird geprüft…", "d": true }));
                } else if fetch && self.bw_probe_busy {
                    rows.push(serde_json::json!({ "u": "Bitwarden wird geprüft…", "d": true }));
                } else {
                    rows.push(serde_json::json!({ "u": format!("Nicht verfügbar: {}", self.bw_status_err), "d": true }));
                }
            } else {
                if fetch && !self.bw_probe_busy {
                    self.bw_start_status(&target);
                }
                rows.push(serde_json::json!({ "u": "Bitwarden wird geprüft…", "d": true }));
            }
            if locked_action {
                let token = self.bw_new_grant(&target);
                rows.push(serde_json::json!({ "c": format!("bwopen {token}"), "u": "Bitwarden entsperren…", "a": true }));
            }
            if ready {
                if self.bw_items_host == target.host && self.bw_items_origin == target.origin {
                    let token = self.bw_new_grant(&target);
                    if self.bw_items.is_empty() {
                        rows.push(serde_json::json!({ "u": "Keine Bitwarden-Einträge für diese Seite", "d": true }));
                    } else {
                        for (j, it) in self.bw_items.iter().enumerate() {
                            rows.push(serde_json::json!({ "c": format!("bwlogin {token} {j}"), "n": it.name, "u": it.username }));
                        }
                    }
                    self.bw_touch();
                } else if !self.bw_items_err.is_empty() {
                    if fetch && !self.bw_probe_busy {
                        self.bw_start_list(&target);
                        rows.push(serde_json::json!({ "u": "Bitwarden wird geladen…", "d": true }));
                    } else {
                        rows.push(serde_json::json!({ "u": format!("Bitwarden: {}", self.bw_items_err), "d": true }));
                    }
                } else {
                    if fetch && !self.bw_probe_busy {
                        self.bw_start_list(&target);
                    }
                    rows.push(serde_json::json!({ "u": "Bitwarden wird geladen…", "d": true }));
                }
            }
            items.push(serde_json::json!({ "h": "Bitwarden" }));
            items.extend(rows);
        }
        if items.is_empty() {
            return;
        }
        let items_json = serde_json::to_string(&items).unwrap_or_else(|_| "[]".into());
        let js = format!(
            r#"
(() => {{
  const id = '__profox_logins';
  if (window.__profoxMenuCleanup) {{ window.__profoxMenuCleanup(); window.__profoxMenuCleanup = null; }}
  document.getElementById(id)?.remove();
  const items = {items};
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
  const KEY = '<svg style="width:14px;height:14px;stroke:currentColor;fill:none;stroke-width:2;stroke-linecap:round;stroke-linejoin:round" viewBox="0 0 24 24"><circle cx="7.5" cy="15.5" r="5.5"/><path d="m21 2-9.6 9.6"/><path d="m15.5 7.5 3 3L22 7l-3-3"/></svg>';
  const rows = [], entries = [];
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
    if (it.h) {{
      const head = document.createElement('div');
      head.textContent = it.h;
      Object.assign(head.style, {{ padding: rows.length ? '10px 9px 6px' : '5px 9px 6px', fontSize: '11px',
        color: C.sub, textTransform: 'uppercase', letterSpacing: '.6px' }});
      box.append(head);
      return;
    }}
    const row = document.createElement('div');
    row.id = id + '-' + i;
    row.setAttribute('role', 'option');
    row.setAttribute('aria-selected', 'false');
    Object.assign(row.style, {{ display: 'flex', alignItems: 'center', gap: '9px', padding: '8px 9px',
      borderRadius: '6px', cursor: 'default' }});
    const key = document.createElement('span');
    Object.assign(key.style, {{ display: 'grid', color: it.d ? C.sub : ACCENT, flex: 'none' }});
    key.innerHTML = KEY;
    const txt = document.createElement('div');
    Object.assign(txt.style, {{ flex: '1', minWidth: '0', overflow: 'hidden' }});
    const primary = document.createElement('div');
    primary.textContent = it.n || it.u || '(ohne Benutzername)';
    Object.assign(primary.style, {{ overflow: 'hidden', whiteSpace: 'nowrap', textOverflow: 'ellipsis',
      color: it.d ? C.sub : C.fg }});
    txt.append(primary);
    if (it.n) {{
      const sub = document.createElement('div');
      sub.textContent = it.u || '(ohne Benutzername)';
      Object.assign(sub.style, {{ fontSize: '11px', color: C.sub, overflow: 'hidden',
        whiteSpace: 'nowrap', textOverflow: 'ellipsis', marginTop: '1px' }});
      txt.append(sub);
    }}
    row.append(key, txt);
    if (!it.a && !it.d) {{
      const dots = document.createElement('div');
      dots.textContent = '\u2022'.repeat(8);
      dots.style.color = C.sub;
      row.append(dots);
    }}
    row.onmouseenter = () => {{ sel = rows.indexOf(row); paint(); }};
    row.onmousedown = (e) => {{ e.preventDefault(); if (it.c) pick(it.c); }};
    rows.push(row); entries.push(it);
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
  const pick = (cmd) => {{ close(); window.ipc && window.ipc.postMessage(cmd); }};
  const onKey = (e) => {{
    if (rows.length && (e.key === 'ArrowDown' || e.key === 'ArrowUp')) {{
      e.preventDefault(); e.stopPropagation();
      sel = sel < 0
        ? (e.key === 'ArrowDown' ? 0 : rows.length - 1)
        : (sel + (e.key === 'ArrowDown' ? 1 : -1) + rows.length) % rows.length;
      paint(); rows[sel].scrollIntoView({{ block: 'nearest' }});
    }} else if (e.key === 'Enter' && sel >= 0) {{
      e.preventDefault(); e.stopPropagation();
      if (entries[sel] && entries[sel].c) pick(entries[sel].c);
    }} else if (e.key === 'Escape') {{
      close();
    }}
  }};
  const onDown = (e) => {{ if (!box.contains(e.target)) close(); }};
  const onScroll = (e) => {{ if (!box.contains(e.target)) close(); }};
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
            items = items_json,
            accent = js_str(&self.accent),
        );
        if let Some(t) = self.tab_ref(tab_id) {
            let _ = t.webview.evaluate_script(&js);
        }
    }

    /// Ergebnis von `bw status` (im Thread).
    fn bw_status_done(&mut self, generation: u64, res: Result<bitwarden::Status, String>) {
        if generation != self.bw_gen {
            return;
        }
        self.bw_probe_busy = false;
        let Some(probe) = self.bw_probe.take() else { return };
        match res {
            Ok(st) => {
                self.bw_status = Some(st);
                self.bw_status_err.clear();
                if st == bitwarden::Status::Locked {
                    self.bw_items.clear();
                    self.bw_items_host.clear();
                    self.bw_items_origin.clear();
                    self.bw_items_err.clear();
                }
                if st == bitwarden::Status::Unlocked && self.bw_session.is_none() {
                    // Extern entsperrte CLI (z. B. BW_SESSION): Liste im Thread starten.
                    if let Some(t) = self
                        .menu_target(probe.tab)
                        .filter(|t| !t.private && t.host == probe.host && t.origin == probe.origin)
                    {
                        self.bw_start_list(&t);
                    }
                }
            }
            Err(e) => {
                self.bw_status = None;
                self.bw_status_err = e;
            }
        }
        self.render_login_menu_for(probe.tab, false);
    }

    /// Ergebnis von `bw list items` (im Thread).
    fn bw_items_done(&mut self, generation: u64, res: Result<Vec<bitwarden::Item>, String>) {
        if generation != self.bw_gen {
            return;
        }
        self.bw_probe_busy = false;
        let Some(probe) = self.bw_probe.take() else { return };
        match res {
            Ok(list) => {
                self.bw_items = list;
                self.bw_items_host = probe.host;
                self.bw_items_origin = probe.origin;
                self.bw_items_err.clear();
                self.bw_touch();
            }
            Err(e) => {
                // Host bewusst nicht setzen: nächster loginform-Fokus versucht es erneut.
                self.bw_items.clear();
                self.bw_items_host.clear();
                self.bw_items_origin.clear();
                self.bw_items_err = e;
            }
        }
        self.render_login_menu_for(probe.tab, false);
    }

    /// Explizit sperren: lokale Session sofort verwerfen, `bw lock` im Thread.
    fn bw_lock(&mut self) {
        let session = self.bw_session.take();
        let had_state = session.is_some()
            || !self.bw_items_host.is_empty()
            || self.bw_status == Some(bitwarden::Status::Unlocked);
        self.bw_owner = None;
        self.bw_status = None;
        self.bw_status_err.clear();
        self.bw_items.clear();
        self.bw_items_host.clear();
        self.bw_items_origin.clear();
        self.bw_items_err.clear();
        self.bw_probe = None;
        self.bw_probe_busy = false;
        self.bw_grant = None;
        self.bw_last_used = None;
        self.bw_gen = self.bw_gen.wrapping_add(1);
        if !had_state {
            return;
        }
        let bin = bitwarden::binary(&self.profile);
        let proxy = self.proxy.clone();
        std::thread::spawn(move || {
            let res = bitwarden::lock_with(&bin, session.as_deref(), &bitwarden::SystemRunner);
            let _ = proxy.send_event(UserEvent::BwLocked(res));
        });
    }

    /// Master-Passwort-Dialog öffnen – nur mit gültiger Einmal-Freigabe aus dem Login-Menü.
    fn bw_open_prompt(&mut self, tab_id: u64, token: &str) {
        if !bitwarden::enabled(&self.profile) {
            return;
        }
        let Some(target) = self.menu_target(tab_id) else { return };
        if target.private || target.origin.is_empty() {
            return;
        }
        if !self.bw_grant_ok(tab_id, &target.origin, token) {
            return;
        }
        self.bw_grant = None;
        if self.bw_busy {
            self.toast_tab(tab_id, "info", "Bitwarden", "Entsperrung läuft noch…");
            return;
        }
        if let Some(p) = self.bw_pending.as_ref() {
            if p.owner != target.owner {
                self.toast_tab(tab_id, "info", "Bitwarden", "Ein Bitwarden-Dialog ist bereits offen");
                return;
            }
            self.show_bw_prompt(target.owner);
            return;
        }
        self.bw_pending = Some(BwPending {
            owner: target.owner,
            tab: target.tab_id,
            host: target.host.clone(),
            origin: target.origin.clone(),
        });
        self.show_bw_prompt(target.owner);
    }

    fn show_bw_prompt(&mut self, owner: u64) {
        if owner == 0 {
            if !self.uspace {
                self.uspace = true;
                self.bw_uspace = true;
                self.layout();
                self.raise_chrome();
            }
            let _ = self.chrome.focus();
            let _ = self.chrome.evaluate_script("profox.showBwPrompt();");
        } else if let Some(idx) = self.window_by_id(owner) {
            if let Some(win) = self.windows.get_mut(idx - 1) {
                if !win.uspace {
                    win.uspace = true;
                    win.bar_menu = false;
                    win.layout();
                }
                let _ = win.chrome.focus();
                let _ = win.chrome.evaluate_script("profox.showBwPrompt();");
            }
        }
    }

    fn bw_hide_prompt(&mut self, owner: u64) {
        if owner == 0 {
            let _ = self.chrome.evaluate_script("profox.hideBwPrompt();");
            if self.bw_uspace {
                self.bw_uspace = false;
                if self.uspace {
                    self.uspace = false;
                    self.layout();
                }
            }
        } else if let Some(idx) = self.window_by_id(owner) {
            if let Some(win) = self.windows.get_mut(idx - 1) {
                let _ = win.chrome.evaluate_script("profox.hideBwPrompt();");
                if win.uspace {
                    win.uspace = false;
                    win.layout();
                }
            }
        }
    }

    fn bw_cancel_prompt(&mut self, owner: u64) {
        let Some(p) = self.bw_pending.as_ref() else { return };
        if p.owner != owner {
            return;
        }
        self.bw_pending = None;
        self.bw_hide_prompt(owner);
        let idx = if owner == 0 { 0 } else { self.window_by_id(owner).unwrap_or(0) };
        self.focus_active_in(idx);
    }

    fn bw_error_prompt(&mut self, owner: u64, text: &str) {
        let js = format!("profox.bwError({});", js_str(text));
        if owner == 0 {
            let _ = self.chrome.evaluate_script(&js);
        } else if let Some(idx) = self.window_by_id(owner) {
            if let Some(win) = self.windows.get(idx - 1) {
                let _ = win.chrome.evaluate_script(&js);
            }
        }
    }

    /// Master-Passwort aus dem Dialog: nur im Thread an `bw unlock --raw` (stdin),
    /// nie loggen oder speichern; das Passwort ist `Zeroizing<String>`.
    fn bw_submit_master(&mut self, owner: u64, master: &str) {
        if self.bw_busy {
            if let Some(p) = self.bw_pending.as_ref() {
                self.toast_tab(p.tab, "info", "Bitwarden", "Entsperrung läuft noch…");
            }
            return;
        }
        let Some(p) = self.bw_pending.as_ref() else {
            self.bw_error_prompt(owner, "Kein Bitwarden-Dialog offen");
            return;
        };
        if p.owner != owner {
            self.bw_error_prompt(owner, "Kein Bitwarden-Dialog in diesem Fenster");
            return;
        }
        let master = master.trim_end_matches(['\r', '\n']);
        if master.is_empty() {
            self.bw_error_prompt(owner, "Master-Passwort eingeben");
            return;
        }
        self.bw_busy = true;
        let bin = bitwarden::binary(&self.profile);
        let host = p.host.clone();
        let pw = Zeroizing::new(master.to_string());
        let proxy = self.proxy.clone();
        std::thread::spawn(move || {
            let res = bitwarden::unlock_and_list_with(&bin, &pw, &host, &bitwarden::SystemRunner);
            // pw wird beim Drop ge-zeroized.
            let _ = proxy.send_event(UserEvent::BwUnlock(res));
        });
    }

    fn bw_unlock_done(
        &mut self,
        res: Result<(bitwarden::Session, Result<Vec<bitwarden::Item>, String>), String>,
    ) {
        self.bw_busy = false;
        let Some((owner, tab, host, origin)) = self
            .bw_pending
            .as_ref()
            .map(|p| (p.owner, p.tab, p.host.clone(), p.origin.clone()))
        else {
            return;
        };
        match res {
            Ok((session, items)) => {
                self.bw_pending = None;
                self.bw_hide_prompt(owner);
                self.bw_session = Some(Arc::new(session));
                self.bw_owner = Some(owner);
                self.bw_status = Some(bitwarden::Status::Unlocked);
                self.bw_status_err.clear();
                self.bw_touch();
                match items {
                    Ok(list) => {
                        self.bw_items = list;
                        self.bw_items_host = host;
                        self.bw_items_origin = origin;
                        self.bw_items_err.clear();
                    }
                    Err(e) => {
                        self.bw_items.clear();
                        self.bw_items_host.clear();
                        self.bw_items_origin.clear();
                        self.bw_items_err = e;
                        let msg = self.bw_items_err.clone();
                        self.toast_tab(tab, "error", "Bitwarden", &msg);
                    }
                }
                self.render_login_menu_for(tab, false);
            }
            Err(e) => {
                // Dialog offen lassen, Fehler inline zeigen und zusätzlich Toast in die Seite.
                self.bw_error_prompt(owner, &e);
                self.toast_tab(tab, "error", "Bitwarden", &e);
            }
        }
    }

    /// Gewählten Bitwarden-Eintrag per bestehendem Fill-Mechanismus ins Formular füllen.
    /// Akzeptiert nur die Einmal-Freigabe des Tabs und die exakt passende Origin.
    fn bw_fill(&mut self, tab_id: u64, token: &str, idx: usize) {
        self.bw_check_idle();
        let Some(target) = self.menu_target(tab_id) else { return };
        if target.private || target.origin.is_empty() {
            return;
        }
        if !self.bw_grant_ok(tab_id, &target.origin, token) {
            return;
        }
        if self.bw_items_host != target.host || self.bw_items_origin != target.origin {
            return;
        }
        if let Some(item) = self.bw_items.get(idx) {
            self.fill_login_in(tab_id, &item.username, &item.password);
            self.bw_touch();
        }
        self.bw_grant = None;
    }
    /// Adress-Autofill-Menü in der Chrome-Leiste (die Seite sieht nur die Anfrage).
    fn render_addr_menu(&mut self, kind: &str) {
        if !self.addr_err.is_empty() || self.addr.is_empty() {
            return;
        }
        let Some(tab) = self.tabs.iter().find(|t| t.id == self.active) else { return };
        if tab.app.is_some() {
            return; // App-Fenster haben keinen User Space zum Bearbeiten.
        }
        let label = match kind.trim() {
            "given-name" => "Vorname",
            "family-name" => "Nachname",
            "name" => "Name",
            "email" => "E-Mail",
            "tel" => "Telefon",
            "street-address" => "Straße",
            "postal-code" => "PLZ",
            "address-level2" => "Ort",
            "country" => "Land",
            _ => "Adresse",
        };
        let a = &self.addr;
        let mut parts = Vec::new();
        let full = format!("{} {}", a.first, a.last);
        if !full.trim().is_empty() {
            parts.push(full.trim().to_string());
        }
        if !a.street.is_empty() {
            parts.push(a.street.clone());
        }
        let zip_city = format!("{} {}", a.zip, a.city);
        if !zip_city.trim().is_empty() {
            parts.push(zip_city.trim().to_string());
        }
        if !self.uspace {
            self.bar_menu = true;
            self.layout();
            self.raise_chrome();
        }
        let _ = self.chrome.evaluate_script(&format!(
            "profox.showAddrMenu({}, {});",
            js_str(label),
            js_str(&parts.join(" · "))
        ));
    }

    /// Füllt alle erkannten Adressfelder im Formular des aktiven Feldes.
    fn fill_addr(&self) {
        if !self.addr_err.is_empty() || self.addr.is_empty() {
            return;
        }
        let a = &self.addr;
        let vals = serde_json::json!({
            "given-name": a.first,
            "family-name": a.last,
            "name": format!("{} {}", a.first, a.last).trim(),
            "email": a.email,
            "tel": a.phone,
            "street-address": a.street,
            "postal-code": a.zip,
            "address-level2": a.city,
            "country": a.country,
        });
        let js = format!(
            r#"
(() => {{
  if (!window.__profoxAddrKind) return;
  window.__profoxNoProbe = true;
  if (window.__profoxMenuCleanup) {{ window.__profoxMenuCleanup(); window.__profoxMenuCleanup = null; }}
  const vals = {vals};
  const set = (el, v) => {{
    const d = Object.getOwnPropertyDescriptor(el.constructor.prototype, 'value');
    (d && d.set ? d.set : (x => el.value = x)).call(el, v);
    el.dispatchEvent(new Event('input', {{ bubbles: true }}));
    el.dispatchEvent(new Event('change', {{ bubbles: true }}));
  }};
  const focus = window.__profoxAddrEl;
  const scope = focus && focus.isConnected ? (focus.form || document) : document;
  for (const el of scope.querySelectorAll('input, textarea, select')) {{
    if (!el.getClientRects().length) continue;
    const k = window.__profoxAddrKind(el);
    if (k && vals[k]) set(el, vals[k]);
  }}
}})();
"#,
            vals = serde_json::to_string(&vals).unwrap_or_else(|_| "{}".into())
        );
        if let Some(t) = self.tabs.iter().find(|t| t.id == self.active) {
            let _ = t.webview.evaluate_script(&js);
        }
        self.focus_active();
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
            "closewin" => {
                self.bw_discard();
                *cf = ControlFlow::Exit;
            }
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
            "newprivate" => self.open_private_window(elwt),
            "zoomin" => self.zoom_in(0, 1),
            "zoomout" => self.zoom_in(0, -1),
            "zoomreset" => self.zoom_in(0, 0),
            "print" => self.print_in(0),
            "screenshot" => self.screenshot_in(0, arg.trim().parse().ok()),
            "cc:pip" => self.toggle_pip_in(0, arg.trim().parse().ok()),
            "findbar" => self.open_find_in(0),
            "cc:reader" => self.toggle_reader_in(0, arg.trim().parse().ok()),
            "cc:translate" => self.translate_in(0, arg.trim().parse().ok()),
            "activate" => {
                if let Ok(id) = arg.parse() {
                    self.activate_any(id);
                }
            }
            "tabsearch" => self.push_tab_search(0),
            "archivereopen" => {
                if let Ok(i) = arg.parse() {
                    self.reopen_archive(i);
                }
            }
            "archivedelete" => {
                if let Ok(i) = arg.parse() {
                    self.remove_archive(i);
                    // Offenes Tab-Suche-Overlay im Hauptfenster mit frischem Archiv neu zeichnen.
                    self.push_tab_search(0);
                }
            }
            "reopenclosed" => self.reopen_closed(),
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
                // In App-Tabs gibt es keinen User Space (standalone-Gefühl).
                if self.tabs.iter().find(|t| t.id == self.active).map(|t| t.app.is_some()).unwrap_or(false) {
                    return;
                }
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
                self.hide_pin_prompt();
            }
            "uspaceclose" => {
                self.close_user_space();
                if self.bar_menu {
                    self.bar_menu = false;
                    self.layout();
                }
            }
            "bwmaster" => self.bw_submit_master(0, arg),
            "bwcancel" => self.bw_cancel_prompt(0),
            "bwlock" => self.bw_lock(),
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
            _ if cmd.starts_with("cc:") => self.handle_cc(elwt, msg, cf),
            _ => {}
        }
    }

    fn handle_content(
        &mut self,
        elwt: &EventLoopWindowTarget<UserEvent>,
        id: u64,
        msg: &str,
        cf: &mut ControlFlow,
    ) {
        // Besitzendes Fenster des auslösenden Tabs. Stale IPC-Events geschlossener Tabs
        // (z. B. letzter Tab eines privaten Fensters) werden verworfen, nicht als Hauptfenster
        // (0) behandelt – sonst könnten private Aktionen Spuren im normalen Verlauf hinterlassen.
        let Some(w) = self.tab_owner(id) else { return };
        let private = w > 0 && self.windows.get(w - 1).map(|x| x.private).unwrap_or(false);
        match msg {
            "focusurl" => self.focus_chrome_in(w),
            "split" => {
                if w == 0 {
                    self.toggle_split();
                } else {
                    self.toggle_split_in(w);
                }
            }
            "paneclick" => self.focus_pane_of(id),
            _ if msg.starts_with("startcfg ") => {
                // Privates Fenster: die Startseite darf nichts in start.json schreiben.
                if private {
                    return;
                }
                // Nur die eingebaute Startseite darf das – window.ipc hat jede Seite.
                if !self.tab_ref(id).map(|t| t.is_start).unwrap_or(false) {
                    return;
                }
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
                if let Ok(s) = serde_json::to_string_pretty(&v) {
                    let _ = write_atomic(&path, s.as_bytes());
                }
                self.start_cfg = v;
            }
            "commandcenter" => {
                // In App-Fenstern gibt es keinen User Space (standalone-Gefuehl).
                if w > 0 && self.windows.get(w - 1).map(|x| x.app.is_some()).unwrap_or(false) {
                    return;
                }
                // Private Fenster haben keinen User Space – dort öffnet Ctrl+K die eigene
                // Kommandopalette der privaten Leiste (ohne Profil-/Workspace-Befehle).
                if w > 0 && self.windows.get(w - 1).map(|x| x.private).unwrap_or(false) {
                    let win = &self.windows[w - 1];
                    let _ = win.chrome.focus();
                    let _ = win.chrome.evaluate_script(
                        "window.profox && profox.openPrivatePalette && profox.openPrivatePalette();",
                    );
                    return;
                }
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
            // Navigation aus Seiten (Shortcuts/Gesten) – immer auf den sendenden Tab `id`,
            // auch im Split View, wenn er nicht der gerade aktive Tab ist.
            "back" => {
                if let Some(t) = self.find_tab_mut(id) {
                    let _ = t.webview.evaluate_script("history.back()");
                }
            }
            "forward" => {
                if let Some(t) = self.find_tab_mut(id) {
                    let _ = t.webview.evaluate_script("history.forward()");
                }
            }
            "reload" => self.reload_tab_by_id(id),
            "home" => self.home_tab(id),
            "reopenclosed" if !private => self.reopen_closed(),
            "findbar" => {
                if let Some(t) = self.find_tab_mut(id) {
                    let _ = t.webview.focus();
                    let _ = t.webview.evaluate_script("window.__profoxFindOpen && window.__profoxFindOpen();");
                }
            }
            "cc:reader" => self.toggle_reader_in(w, Some(id)),
            "cc:translate" => self.translate_in(w, Some(id)),
            "screenshot" => self.screenshot_in(w, Some(id)),
            "screenshotfolder" => self.open_screenshot_folder(id),
            "newprivate" => self.open_private_window(elwt),
            "tabsearch" => self.push_tab_search(w),
            "printpage" => self.print_in(w),
            "zoomin" => self.zoom_in(w, 1),
            "zoomout" => self.zoom_in(w, -1),
            "zoomreset" => self.zoom_in(w, 0),
            // Private Fenster: keine Passwort-Oberflächen (weder Glassea-Store noch Bitwarden).
            "credpanel" if !private => self.show_creds(),
            "loginform" => {
                // Pro Tab drosseln; jede Seite kann loginform posten.
                let last = self.loginform_last.get(&id).copied();
                if last.map(|t| t.elapsed().as_millis() < LOGINFORM_MIN_MS as u128).unwrap_or(false) {
                    return;
                }
                self.loginform_last.insert(id, Instant::now());
                self.bw_check_idle();
                self.render_login_menu_for(id, true);
            }
            _ if msg.starts_with("addrform ") && !private => {
                self.render_addr_menu(&msg["addrform ".len()..]);
            }
            _ if msg.starts_with("credlogin ") => {
                // Auswahl aus dem Autofill-Menü - Entsperrung vor dem Füllen.
                if !private {
                    if let Ok(i) = msg["credlogin ".len()..].parse() {
                        self.cred_fill(i);
                    }
                }
            }
            // Bitwarden-Öffnen nur mit Einmal-Freigabe aus dem Login-Menü dieses Tabs;
            // bwmaster/bwlock werden ausschließlich in der Chrome-Leiste behandelt.
            _ if msg.starts_with("bwopen ") => {
                let token = msg["bwopen ".len()..].trim();
                self.bw_open_prompt(id, token);
            }
            _ if msg.starts_with("bwlogin ") => {
                let mut it = msg["bwlogin ".len()..].split_whitespace();
                if let (Some(token), Some(idx)) = (it.next(), it.next()) {
                    if let Ok(i) = idx.parse::<usize>() {
                        self.bw_fill(id, token, i);
                    }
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
            "installpwa" if !private => self.install_pwa(id),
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
                    let _ = self.proxy.send_event(UserEvent::NavigateNewTab(id, url.to_string()));
                }
            }
            _ if msg.starts_with("appexternal ") => {
                let url = msg["appexternal ".len()..].trim();
                if url.starts_with("https://") || url.starts_with("http://") {
                    shell_open(&url);
                }
            }
            "appexit" => self.exit_app(),
            _ if msg.starts_with("pagebg ") => {
                // "pagebg <0|1> <Farbe|linear-gradient(...)>": oberste Seitenfarbe + Helligkeit übernehmen.
                let mut it = msg["pagebg ".len()..].splitn(2, ' ');
                if let (Some(l), Some(bg)) = (it.next(), it.next()) {
                    let bg = bg.trim();
                    // Nur einfache rgb-Farben oder aus Farbstopps gebaute Gradienten – nie rohes Seiten-CSS.
                    let ok = bg.len() <= 200
                        && (bg.starts_with("linear-gradient(") || bg.starts_with("rgb"))
                        && !["url(", "image(", ";", "{", "}", "\\", "\"", "'", "<", ">"]
                            .iter()
                            .any(|b| bg.contains(b));
                    if ok {
                        if let Some(t) = self.find_tab_mut(id) {
                            t.light = l == "1";
                            t.bg = bg.to_string();
                        }
                        self.push_tabs();
                    }
                }
            }
            _ if msg.starts_with("shelfpulldown ") => {
                // Handlebar am Panel-Rand nach unten ziehen: Shelf folgt, ab 224 schließt es.
                let px: u32 = msg["shelfpulldown ".len()..].trim().parse().unwrap_or(0).min(224);
                let _ = self.chrome.evaluate_script(&format!("profox.peekShelf({});", 224 - px));
                if px >= 224 {
                    let _ = self.chrome.evaluate_script("profox.cancelShelf();");
                }
            }
            _ if msg.starts_with("shelfcolor ") => {
                // Andock-Farbe der Handlebar in die Panel-Outline fließen lassen (folgt den runden Ecken).
                let c = msg["shelfcolor ".len()..].trim();
                let ok = (c.starts_with("rgb(") || c.starts_with("rgba(") || c.starts_with('#'))
                    && c.len() <= 40
                    && !c.contains([';', '"', '\'', '<', '>', '{', '}']);
                if ok {
                    let _ = self.chrome.evaluate_script(&format!("profox.shelfEdge({})", js_str(c)));
                }
            }
            _ if msg.starts_with("shelfedge ") => {
                // Rand der Shell gehovert: Handlebar im aktiven Tab als Griff zeigen/zurücknehmen.
                let on = msg.trim_end().ends_with('1');
                if let Some(t) = self.tabs.iter().find(|t| t.id == self.active) {
                    let _ = t.webview.evaluate_script(&format!("window.__hbEdge && window.__hbEdge({})", on));
                }
            }
            "shelfopen" => {
                // Unterer Rand: Lesezeichen-Shelf über die volle Fensterbreite.
                self.open_shelf();
            }
            _ if msg.starts_with("shelfpeek ") => {
                // Handlebar wird gezogen: Shelf zeigen und der Zieh-Höhe folgen (einziger Schreibpfad).
                if w != 0 {
                    return;
                }
                let px: u32 = msg["shelfpeek ".len()..]
                    .split_whitespace()
                    .next()
                    .and_then(|s| s.parse().ok())
                    .unwrap_or(0)
                    .min(400);
                if !self.uspace {
                    self.uspace = true;
                    self.shelf_peek = true;
                    self.layout();
                    self.raise_chrome();
                    let list = serde_json::to_string(&self.bm.items).unwrap_or_else(|_| "[]".into());
                    let _ = self.chrome.evaluate_script(&format!("profox.showShelf({list}); profox.peekShelf({px});"));
                } else if self.shelf_peek {
                    let _ = self.chrome.evaluate_script(&format!("profox.peekShelf({px});"));
                }
            }
            _ if msg.starts_with("shelfrelease ") => {
                // Handlebar losgelassen: 1 = andocken (Panel bleibt), 0 = zurückgleiten und schließen.
                if !self.shelf_peek {
                    return;
                }
                self.shelf_peek = false;
                if msg["shelfrelease ".len()..].trim() == "1" {
                    let _ = self.chrome.evaluate_script("profox.settleShelf(1)");
                } else {
                    let _ = self.chrome.evaluate_script("profox.cancelShelf()");
                }
            }
            _ if msg.starts_with("gsbypass ") => {
                // „Weiter zur Webseite" von der Block-Hinweisseite: Shields für die Domain aus, neu laden.
                let url = msg["gsbypass ".len()..].trim().to_string();
                if !(url.starts_with("http://") || url.starts_with("https://")) {
                    return;
                }
                let Some(host) = blocking::host_of(&url) else { return };
                blocking::with(|b| b.set_shields(&host, false));
                if let Some(t) = self.find_tab_mut(id) {
                    privacy::note_typed(t.id, &url);
                    let _ = t.webview.load_url(&url);
                    t.is_start = false;
                }
                self.push_tabs();
            }
            _ if msg.starts_with("opennewtab ") => {
                // Nur echte Web-URLs - keine javascript:/data:-Injection über das Kontextmenü.
                let url = msg["opennewtab ".len()..].trim();
                if url.starts_with("https://") || url.starts_with("http://") {
                    let _ = self.proxy.send_event(UserEvent::NavigateNewTab(id, url.to_string()));
                }
            }
            _ if msg.starts_with("translatetext ") => {
                // Reader-/Auswahltext übersetzen: nur auf expliziten Klick, nie automatisch.
                let text = msg["translatetext ".len()..].trim();
                if text.is_empty() {
                    return;
                }
                // Interne/file://-Adressen nie an den Drittdienst geben.
                let page = self.tab_ref(id).map(|t| t.url.clone()).unwrap_or_default();
                let page = if history_url_ok(&page) { page } else { String::new() };
                let tpl = translator_template_for(&self.profile);
                let Some(target) = translator_url(tpl, &page, Some(text)) else { return };
                if !tpl.contains("{text}") {
                    // Vorlage kann den Text nicht per Query übergeben: Text zusätzlich in die
                    // Zwischenablage legen (auf TRANSLATE_TEXT_MAX begrenzt).
                    let copy = format!(
                        "window.__profoxCopyText && window.__profoxCopyText({});",
                        js_str(truncate_chars(text, TRANSLATE_TEXT_MAX))
                    );
                    if let Some(t) = self.find_tab_mut(id) {
                        let _ = t.webview.evaluate_script(&copy);
                    }
                }
                let _ = self.proxy.send_event(UserEvent::NavigateNewTab(id, target));
            }
            _ if msg.starts_with("extinstall ") => {
                // Eigener Button auf der Chrome-Web-Store-Seite – nur von dort akzeptieren
                // (window.ipc hat jede Seite, nicht nur der Store).
                let from_store = self.tab_ref(id).map(|t| {
                    t.url.starts_with("https://chromewebstore.google.com/")
                        || t.url.starts_with("https://chrome.google.com/webstore")
                }).unwrap_or(false);
                let id = msg["extinstall ".len()..].trim().to_string();
                if from_store && ext_id_ok(&id) {
                    self.spawn_ext_install(id);
                }
            }
            _ => {}
        }
    }
}

fn main() -> wry::Result<()> {
    let dir = data_dir();
    i18n::init(&dir);
    blocking::init(&dir);
    permissions::init();
    userscripts::init(&dir);
    // Eigene Taskbar-Identität für den Browser – sonst erbt er das AUMID einer gestarteten
    // Web-App-Verknüpfung (dann zeigt die Taskleiste das PWA-Icon). Vor jeder Fenstererzeugung setzen.
    set_app_user_model_id("Glassea.Browser");
    let _ = std::fs::create_dir_all(&dir);
    // Reste privater Fenster (Temp-Profil) und gelöschter Workspace-Profile (*.delete) entfernen.
    clean_private_dirs();
    clean_pending_workspace_dirs();
    let ext_dir = dir.join("extensions");
    let _ = std::fs::create_dir_all(&ext_dir);
    if !ext_dir.join("README.txt").exists() {
        let _ = std::fs::write(ext_dir.join("README.txt"), EXT_README);
    }
    extensions::prepare(&ext_dir);

    // Akzent-Tint für Fenster und UI: Override aus theme.json (nur wenn Theme aktiv),
    // sonst Windows-Akzentfarbe – der Browser gehört dem Nutzer.
    let accent = userscripts::accent_override()
        .unwrap_or_else(|| accent_color().unwrap_or_else(|| "#60cdff".into()));

    // Start-Panel lebt im Binary (with_html); Einstellungen der Startseite in profox-data/start.json.
    let start_path = data_dir().join("start.json");
    let start_cfg: serde_json::Value = match std::fs::read_to_string(&start_path) {
        Ok(s) => match serde_json::from_str(&s) {
            Ok(v) => v,
            Err(_) => {
                // Kaputte Datei nicht still überschreiben lassen: Original als .corrupt behalten.
                let _ = std::fs::rename(&start_path, start_path.with_extension("json.corrupt"));
                serde_json::json!({})
            }
        },
        Err(_) => serde_json::json!({}),
    };
    // Startseite direkt mit den echten Lesezeichen bauen (sonst zeigt der erste Tab 0).
    let bm0 = bookmarks::Store::load(&data_dir().join("bookmarks.json")).unwrap_or_default();
    let mut flat = Vec::new();
    flatten_bm(&bm0.items, &mut flat);
    let local: Vec<(String, String)> = flat.into_iter().map(|(t, u, _)| (t, u)).collect();
    let mut start_html = userscripts::inject_style(
        &firefox::start_page(&local, None, "", &accent, &start_cfg),
        userscripts::THEME_CSS_ID,
        &userscripts::theme_css(),
    );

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

    let ws_loaded = WorkspaceStore::load(&workspaces_path());
    let workspaces = ws_loaded.store;
    // Leiste: eigenes UI-Profil (unabhängig vom Workspace). Tabs: eigenes WebView2-Profil des aktiven Workspace.
    let ui_dir = workspace_ui_dir();
    let _ = std::fs::create_dir_all(&ui_dir);
    let mut chrome_ctx = WebContext::new(Some(ui_dir.clone()));
    let ws_dir = workspace_webview_dir(&workspaces.active);
    let _ = std::fs::create_dir_all(&ws_dir);
    let mut ctx = WebContext::new(Some(ws_dir.clone()));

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

    // Profil früh lesen: Leisten-Init, Tabs und Shortcut-Bindings brauchen es vor dem ersten WebView.
    let profile: serde_json::Value = std::fs::read_to_string(data_dir().join("profile.json"))
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_else(|| {
            serde_json::json!({ "name": std::env::var("USERNAME").unwrap_or_default(), "avatar": "" })
        });
    // Chrome-Leiste (Tabs + Toolbar). Extensions werden nur hier einmal geladen (Profil-weit).
    let chrome_ipc = proxy.clone();
    let chrome_html = chrome_html();
    let chrome_shortcuts = shortcuts::client_cfg_json(&profile);
    let chrome = WebViewBuilder::new_with_web_context(&mut chrome_ctx)
        .with_html(&chrome_html)
        .with_focused(true)
        .with_transparent(true)
        .with_default_context_menus(false)
        .with_initialization_script(format!(
            // documentElement existiert beim Init-Script noch nicht immer -> nachziehen.
            "(() => {{ window.__profoxShortcuts = {chrome_shortcuts}; const a = {}; const apply = () => {{ if (document.documentElement) {{ document.documentElement.style.setProperty('--accent', a); }} else {{ setTimeout(apply, 0); }} }}; apply(); }})()",
            js_str(&accent)
        ))
        .with_ipc_handler(move |req| {
            let _ = chrome_ipc.send_event(UserEvent::Chrome(req.body().clone()));
        })
        .with_browser_extensions_enabled(true);
    let chrome = match extension_path_for_profile(&ui_dir) {
        Some(ext) => chrome.with_extensions_path(ext),
        None => chrome,
    };
    let chrome = chrome.build_as_child(&window)?;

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
    let https_only = profile
        .get("settings")
        .and_then(|s| s.get("https_only"))
        .and_then(|v| v.as_str())
        .map(|v| v != "0")
        .unwrap_or(true);
    privacy::set_enabled(https_only);
    let archive = load_archive();
    let first_shortcuts_boot = shortcuts::content_boot(&profile, &accent);
    let mut first = build_tab(&window, &mut ctx, 1, &proxy, &downloads, &start_html, "window.__profoxInternal = true;", Some(ws_dir.as_path()), false, &first_shortcuts_boot)?;
    // Erster Tab zeigt die Startseite: is_start setzen (Reload/Home) und durchsichtige Webview über Mica.
    first.is_start = true;
    let _ = first.webview.set_background_color((0, 0, 0, 0));
    // Vor dem Move des Fensters in den Browser merken (Resize-Coalescing im Event-Loop).
    let init_size = window.inner_size();
    let init_scale = window.scale_factor();
    let init_maximized = window.is_maximized();

    // Store beim Start laden: sonst würde der erste Save alle alten Passwörter überschreiben.
    let (creds, cred_err) = match credentials::load_store(&cred_path) {
        Ok(c) => (c, String::new()),
        Err(e) => (vec![], e),
    };
    let addr_path = data_dir().join("address.json");
    let (addr, addr_err) = match credentials::load_address(&addr_path) {
        Ok(a) => (a, String::new()),
        Err(e) => (credentials::Address::default(), e),
    };
    let mut browser = Browser {
        window,
        chrome,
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
        profile,
        workspaces,
        workspaces_locked: ws_loaded.locked,
        session_ready: false,
        session_migration: !ws_loaded.existed,
        update: updater::State::default(),
        update_manual: false,
        pending_notes: None,
        ff: None,
        ff_note: String::new(),
        downloads,
        torrents,
        last_dl_push: None,
        creds,
        cred_err,
        addr,
        addr_err,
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
        chrome_shown: true,
        uspace: false,
        shelf_peek: false,
        bar_menu: false,
        uspace_view: None,
        sync_busy: false,
        sync_last: None,
        sync_status: String::new(),
        sync_error: false,
        cred_unlock: None,
        cred_pending: None,
        bw_session: None,
        bw_owner: None,
        bw_status: None,
        bw_status_err: String::new(),
        bw_items: vec![],
        bw_items_host: String::new(),
        bw_items_origin: String::new(),
        bw_items_err: String::new(),
        bw_probe_busy: false,
        bw_probe: None,
        bw_gen: 0,
        bw_busy: false,
        bw_pending: None,
        bw_grant: None,
        bw_grant_seq: 0,
        bw_last_used: None,
        loginform_last: std::collections::HashMap::new(),
        pin_uspace: false,
        bw_uspace: false,
        suggest_sel: -1,
        suggest_geom: (140.0, 720.0),
        suggest_query: String::new(),
        web_sugg_gen: 0,
        sugg: vec![],
        tabs_dirty: false,
        closed: vec![],
        archive,
        star_cache: None,
        last_layout: (init_size.width, init_size.height, init_scale),
        last_maximized: init_maximized,
        standalone: false,
        split: SplitState::default(),
        ctx,
    };
    browser.layout();
    browser.push_tabs();
    browser.push_workspaces();
    browser.flush_tabs();
    browser.push_bookmarks();
    browser.push_filters();
    browser.push_privacy_settings();

    // Start aus einer Desktop-/Startmenü-Verknüpfung: --app <id> öffnet die Web-App im App-Modus.
    let args: Vec<String> = std::env::args().skip(1).collect();
    let app_id = args.iter().position(|a| a == "--app").and_then(|i| args.get(i + 1)).cloned();
    // Die Windows-Suche hängt ihre Such-URL mit an: dann gewinnt der Browser, auch wenn
    // versehentlich die PWA-Verknüpfung getroffen wurde.
    let page_arg = args
        .iter()
        .find(|a| !a.starts_with('-') && app_id.as_deref() != Some(a.as_str()) && !a.trim().is_empty())
        .cloned();
    // Explizites --app / URL-Argument gewinnt gegen die gespeicherte Sitzung.
    if app_id.is_none() && page_arg.is_none() {
        browser.restore_session();
    }
    if let (Some(id), None) = (&app_id, &page_arg) {
        // Eigene Taskbar-Gruppe pro Web-App - sonst hängt sie am Glassea-Browser-Icon.
        set_app_user_model_id(&format!(
            "Glassea.App.{}",
            extensions::folder_name(id).unwrap_or_else(|| "app".into())
        ));
        browser.open_app(&event_loop, id);
        // Standalone: nur das App-Fenster zeigen - es fühlt sich wie eine eigene App an.
        browser.standalone = true;
        browser.window.set_visible(false);
    } else if let Some(arg) = page_arg {
        // Aufruf aus der Windows-Suche/Shell: URL direkt öffnen, freien Begriff suchen.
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
    // Erst nach Restore/Startargumenten die Leiste aktualisieren: save_session ist vorher
    // gesperrt (session_ready), damit der synthetische Start-Tab nichts überschreibt.
    browser.flush_tabs();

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
    // Ton-Zustand der Tabs pollen (Lautsprecher-Icon) – das WebView2-Event ist in den Crates nicht gebunden.
    {
        let proxy = event_loop.create_proxy();
        std::thread::spawn(move || loop {
            std::thread::sleep(std::time::Duration::from_millis(1500));
            if proxy.send_event(UserEvent::AudioPoll).is_err() {
                break;
            }
        });
    }

    event_loop.run(move |event, elwt, cf| {
        *cf = ControlFlow::Wait;
        match event {
            // Schließen: Hauptfenster beendet die App (wie bisher), Nebenfenster nur sich selbst.
            Event::WindowEvent { window_id, event: WindowEvent::CloseRequested, .. } => {
                if window_id == browser.window.id() {
                    browser.bw_discard();
                    *cf = ControlFlow::Exit;
                } else if let Some(i) = browser.windows.iter().position(|w| w.window.id() == window_id) {
                    browser.close_window(i);
                    if browser.standalone && browser.windows.is_empty() {
                        *cf = ControlFlow::Exit;
                    }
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
            Event::UserEvent(ev) => match ev {
                UserEvent::Chrome(mut m) => {
                    browser.handle_chrome(&m, cf, elwt);
                    // IPC-String kann das Master-Passwort enthalten (bwmaster) → sofort nullen.
                    m.zeroize();
                }
                UserEvent::ChromeAt(wid, mut m) => {
                    if let Some(w) = browser.window_by_id(wid) {
                        browser.handle_chrome_at(w, &m, cf, elwt);
                    }
                    m.zeroize();
                }
                UserEvent::Content(id, m) => browser.handle_content(elwt, id, &m, cf),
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
                    // Kosmetische Filter: Werbe-Reste per CSS verstecken (nur auf echten Web-Seiten).
                    if u.starts_with("http") {
                        if let Some(t) = browser.find_tab_mut(id) {
                            let host = blocking::host_of(&u).unwrap_or_default();
                            let css = blocking::with(|b| b.cosmetic_css(&host)).unwrap_or_default();
                            if !css.is_empty() {
                                let js = format!(
                                    "(() => {{ const s = document.createElement('style'); s.id = 'gs-cosmetic'; s.textContent = {}; document.documentElement.append(s); }})()",
                                    js_str(&css)
                                );
                                let _ = t.webview.evaluate_script(&js);
                            }
                        }
                    }
                    // Userscripts (@run-at document-end) und User-CSS nach dem Laden injizieren.
                    if u.starts_with("http") || u.starts_with("file://") {
                        if let Some(t) = browser.find_tab_mut(id) {
                            // Nach Redirects kann die Event-URL von der aktuellen Webview-URL
                            // abweichen -> nur injizieren, wenn sie noch übereinstimmt.
                            let current = t.webview.url().unwrap_or_default();
                            if userscripts::page_urls_match(&u, &current) {
                                // Jedes Userscript einzeln, damit ein Syntaxfehler nur es selbst trifft.
                                for js in userscripts::doc_end_scripts(&u) {
                                    let _ = t.webview.evaluate_script(&js);
                                }
                                let css = userscripts::usercss_for_url(&u);
                                if !css.is_empty() {
                                    let js = format!(
                                        "(() => {{ let s = document.getElementById('{}'); if (!s) {{ s = document.createElement('style'); s.id = '{}'; document.documentElement.append(s); }} s.textContent = {}; }})()",
                                        userscripts::USERCSS_ID,
                                        userscripts::USERCSS_ID,
                                        js_str(&css)
                                    );
                                    let _ = t.webview.evaluate_script(&js);
                                }
                            }
                        }
                    }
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
                        // Unser Zoom-Faktor ist maßgeblich (WebView2 merkt sich sonst Zoom je Origin).
                        let _ = tab.webview.zoom(tab.zoom);
                        app_reload = tab.app.is_some() && tab.id == active;
                        visited = Some((tab.url.clone(), tab.title.clone()));
                    }
                    // Init-Script ist beim Tab-Erzeugen eingefroren: geänderte Shortcuts/Gesten
                    // nach jeder Navigation wieder in das neue Dokument schieben.
                    browser.push_shortcuts_to_tab(id);
                    // Eigene Besuche in den Verlauf (Firefox-Import ist nur die Grundlage).
                    // Private Fenster hinterlassen keinen Verlauf.
                    if let Some((url, title)) = visited {
                        let private = browser
                            .tab_owner(id)
                            .map(|w| w > 0 && browser.windows[w - 1].private)
                            .unwrap_or(false);
                        if !private {
                            browser.record_history(&url, &title);
                        }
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
                UserEvent::AudioPoll => {
                    browser.bw_check_idle();
                    // Lautsprecher-Icon: Ton-Zustand aller Tabs nachziehen.
                    let mut changed = false;
                    for t in browser.tabs.iter_mut().chain(browser.windows.iter_mut().flat_map(|w| w.tabs.iter_mut())) {
                        let a = tab_audio(t);
                        if a != t.audio {
                            t.audio = a;
                            changed = true;
                        }
                    }
                    if changed {
                        browser.push_tabs();
                        for w in browser.windows.iter_mut() {
                            w.push_tabs();
                        }
                    }
                    // Inaktive Tabs nach Timeout schlafen legen (Ergebnis über TabSuspended).
                    browser.poll_tab_sleep();
                }
                UserEvent::TabSuspended(id, ok) => {
                    let active = browser.is_shown(id);
                    let sc_js = shortcuts::apply_js(&browser.profile);
                    if let Some(t) = browser.find_tab_mut(id) {
                        if active {
                            // In der Zwischenzeit aktiviert -> sofort aufwecken, nie aktiv schlafen.
                            if ok {
                                resume_tab(t);
                                let _ = t.webview.evaluate_script(&sc_js);
                            }
                            t.asleep = false;
                            t.last_active = Instant::now();
                        } else if ok {
                            t.asleep = true;
                        } else {
                            // Suspend abgelehnt (z. B. Ton): nächsten Versuch erst nach dem Timeout.
                            t.last_active = Instant::now();
                        }
                    }
                    browser.push_tabs();
                }
                UserEvent::Screenshot(tab_id, res) => match res {
                    Ok((tmp, path)) => match std::fs::rename(&tmp, &path) {
                        Ok(()) => {
                            let js = screenshot_toast_script(&path.to_string_lossy());
                            if let Some(t) = browser.find_tab_mut(tab_id) {
                                t.last_screenshot = Some(path.clone());
                                let _ = t.webview.evaluate_script(&js);
                            }
                        }
                        Err(e) => {
                            let _ = std::fs::remove_file(&tmp);
                            browser.toast_tab(
                                tab_id,
                                "error",
                                "Screenshot",
                                &format!("Speichern fehlgeschlagen: {e}"),
                            );
                        }
                    },
                    Err(e) => browser.toast_tab(tab_id, "error", "Screenshot", &e),
                },
                UserEvent::NavigateNewTab(src, u) => {
                    // Nur bei gültigem Besitzer routen; stale Events (Quelle schon geschlossen)
                    // verwerfen, sonst landete z. B. eine URL aus einem geschlossenen privaten
                    // Tab im Hauptfenster und damit im normalen Verlauf.
                    if let Some(owner) = browser.tab_owner(src) {
                        // Aus einem privaten Fenster im selben Fenster öffnen –
                        // sonst landete die URL im normalen Verlauf.
                        if owner > 0 && browser.windows[owner - 1].private {
                            browser.open_tab_in(owner, &u, false, None);
                        } else {
                            browser.close_user_space();
                            browser.new_tab();
                            browser.active_load(&u);
                        }
                    }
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
                UserEvent::DownloadDone(id, name, state, was_private) => {
                    // Private Downloads hinterlassen keine Spur in Toast/Quickview.
                    let private = was_private || browser.downloads.lock().unwrap().is_private(id);
                    if !private {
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
                    browser.reload_start_tabs();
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
                UserEvent::BwStatus(generation, r) => browser.bw_status_done(generation, r),
                UserEvent::BwItems(generation, r) => browser.bw_items_done(generation, r),
                UserEvent::BwUnlock(r) => browser.bw_unlock_done(r),
                UserEvent::BwLocked(Err(e)) => browser.toast("error", "Bitwarden", &e),
                UserEvent::BwLocked(Ok(())) => {}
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
                UserEvent::FiltersDone(res) => {
                    browser.push_filters();
                    match res {
                        Ok(msg) => browser.toast("success", "Filterlisten", &msg),
                        Err(e) => browser.toast("error", "Filterlisten", &e),
                    }
                }
                UserEvent::SyncDone(res) => browser.finish_sync(res),
            },
            Event::LoopDestroyed => {
                browser.bw_discard();
                browser.save_session();
                // workspaces.json wird nur bei Workspace-Änderungen und hier beim Beenden geschrieben.
                browser.save_workspaces_notify();
                updater::apply_at_exit(&data_dir());
            }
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
    fn all_registered_checks_profile_paths() {
        let dir = std::env::temp_dir().join("glassea-ext-reg-test");
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("extensions").join("AdBlock")).unwrap();
        let prefs = dir.join("prefs.json");
        std::fs::write(&prefs, "{}").unwrap();
        assert!(!super::extensions::all_registered(&dir.join("extensions"), &prefs), "leeres Profil = nicht registriert");
        let path = dir.join("extensions").join("AdBlock");
        let json = serde_json::json!({ "extensions": { "settings": {
            "abc": { "path": path.to_string_lossy() } } } });
        std::fs::write(&prefs, json.to_string()).unwrap();
        assert!(super::extensions::all_registered(&dir.join("extensions"), &prefs), "registriert");
        std::fs::create_dir_all(dir.join("extensions").join("Neu")).unwrap();
        assert!(!super::extensions::all_registered(&dir.join("extensions"), &prefs), "neue Extension = wieder hinzufügen");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn tint_icon_recolors_wave_keeps_background() {
        // Zwei Pixel: dunkler Hintergrund (#0e2a47) und helle gesättigte Welle.
        let src = vec![14u8, 42, 71, 255, 90, 209, 255, 255];
        let out = super::tint_icon(&src, "#ff0000");
        assert_eq!(&out[0..4], &[14, 42, 71, 255], "Hintergrund bleibt unverändert");
        assert!(out[4] > out[5] && out[4] > out[6], "Welle wird rötlich eingefärbt");
    }

    #[test]
    fn session_json_roundtrip() {
        let s = super::Session {
            tabs: vec![
                super::SessionTab { url: String::new(), title: "Neuer Tab".into(), is_start: true },
                super::SessionTab { url: "https://example.org/".into(), title: "Example".into(), is_start: false },
            ],
            active: 1,
        };
        let json = serde_json::to_vec(&s).unwrap();
        let back: super::Session = serde_json::from_slice(&json).unwrap();
        assert_eq!(back.tabs.len(), 2);
        assert!(back.tabs[0].is_start);
        assert_eq!(back.tabs[1].url, "https://example.org/");
        assert_eq!(back.tabs[1].title, "Example");
        assert_eq!(back.active, 1);
    }

    #[test]
    fn session_setting_defaults_on() {
        assert!(super::session_restore_enabled(&serde_json::json!({})));
        assert!(super::session_restore_enabled(&serde_json::json!({ "settings": { "sitzung_wiederherstellen": "1" } })));
        assert!(!super::session_restore_enabled(&serde_json::json!({ "settings": { "sitzung_wiederherstellen": "0" } })));
    }

    #[test]
    fn high_contrast_flags_parse() {
        assert!(super::high_contrast_flags_on("1"));
        assert!(super::high_contrast_flags_on("127"));
        assert!(super::high_contrast_flags_on("0x1"));
        assert!(!super::high_contrast_flags_on("126"));
        assert!(!super::high_contrast_flags_on(""));
    }

    #[test]
    fn closed_stack_caps_at_25() {
        let mut stack = Vec::new();
        for i in 0..super::CLOSED_MAX + 5 {
            super::push_closed(&mut stack, super::ClosedTab {
                url: format!("https://x.de/{i}"), title: format!("T{i}"), is_start: false, win: 0,
            });
        }
        assert_eq!(stack.len(), super::CLOSED_MAX);
        assert_eq!(stack[0].url, "https://x.de/5");
        assert_eq!(stack.last().unwrap().url, format!("https://x.de/{}", super::CLOSED_MAX + 4));
    }

    #[test]
    fn file_path_input_becomes_file_url() {
        let dir = std::env::temp_dir().join(format!("glassea-path-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let f = dir.join("Mein Video #1.mp4");
        std::fs::write(&f, b"x").unwrap();
        let p = f.to_string_lossy().to_string();
        let url = super::path_to_file_url(&p).expect("Datei erkannt");
        assert!(url.starts_with("file:///"));
        assert!(url.ends_with(".mp4"));
        assert!(url.contains("Mein%20Video%20%231.mp4"), "kodiert: {url}");
        // Explorer kopiert Pfade in Anführungszeichen, Slash-Schreibweise geht auch.
        assert!(super::path_to_file_url(&format!("\"{p}\"")).is_some());
        assert!(super::path_to_file_url(&p.replace('\\', "/")).is_some());
        // Normale URLs, nicht existierende Pfade und Leeres bleiben unangetastet.
        assert!(super::path_to_file_url("https://example.com/x").is_none());
        assert!(super::path_to_file_url(r"C:\gibt\es\sicher\nicht.txt").is_none());
        assert!(super::path_to_file_url("").is_none());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn workspace_icons_normalize_to_known_set() {
        assert_eq!(super::normalize_workspace_icon(""), "globe");
        assert_eq!(super::normalize_workspace_icon("mask"), "mask");
        assert_eq!(super::normalize_workspace_icon("  SHIELD "), "shield");
        // Unbekannte Werte (auch eingeschleuste) fallen auf den Standard zurück.
        assert_eq!(super::normalize_workspace_icon("<img onerror=1>"), "globe");
    }

    #[test]
    fn layout_geom_horizontal_modes() {
        // Fenster 1000x700 @ 1x.
        let h = super::layout_geom(1000, 700, 1.0, false, false, None, false);
        assert_eq!((h.chrome_w, h.chrome_h), (1000, 84));
        assert_eq!((h.left, h.top, h.content_w, h.content_h), (0, 76, 1000, 624));
        assert_eq!((h.pane1_left, h.pane1_w), (0, 0));
        // Fullscreen: Leiste über der Seite, Seite full-bleed.
        let f = super::layout_geom(1000, 700, 1.0, true, false, None, false);
        assert_eq!((f.chrome_w, f.chrome_h, f.top, f.content_w, f.content_h), (1000, 84, 0, 1000, 700));
        // User Space/Kontextmenü offen: Chrome deckt das ganze Fenster.
        let e = super::layout_geom(1000, 700, 1.0, false, true, None, false);
        assert_eq!((e.chrome_w, e.chrome_h, e.left, e.top, e.content_w, e.content_h), (1000, 700, 0, 0, 1000, 700));
        // App-Modus: Titelzeile oben.
        let a = super::layout_geom(1000, 700, 1.0, false, false, Some((32.0, false)), false);
        assert_eq!((a.chrome_w, a.chrome_h, a.left, a.top, a.content_w, a.content_h), (1000, 32, 0, 32, 1000, 668));
        let ao = super::layout_geom(1000, 700, 1.0, false, false, Some((32.0, true)), false);
        assert_eq!((ao.chrome_w, ao.chrome_h, ao.left, ao.top, ao.content_w, ao.content_h), (1000, 32, 0, 0, 1000, 700));
    }

    #[test]
    fn layout_geom_split() {
        // Split horizontal: 50/50 der Content-Fläche, Pane 0 links, Pane 1 rechts.
        let s = super::layout_geom(1000, 700, 1.0, false, false, None, true);
        assert_eq!((s.left, s.top, s.content_w, s.content_h), (0, 76, 500, 624));
        assert_eq!((s.pane1_left, s.pane1_w), (500, 500));
        // Ungerade Breite: kein Pixel geht verloren.
        let odd = super::layout_geom(1001, 700, 1.0, false, false, None, true);
        assert_eq!((odd.content_w, odd.pane1_left, odd.pane1_w), (500, 500, 501));
    }

    #[test]
    fn split_partner_picks_most_recent_other_tab() {
        use std::time::{Duration, Instant};
        let now = Instant::now();
        let tabs = vec![
            (1u64, now - Duration::from_secs(30)),
            (2u64, now - Duration::from_secs(5)),
            (3u64, now - Duration::from_secs(10)),
        ];
        assert_eq!(super::split_partner(&tabs, 1), Some(2));
        assert_eq!(super::split_partner(&tabs, 2), Some(3));
        assert_eq!(super::split_partner(&tabs[..1], 1), None);
        // cc:split <tabid> öffnet genau diesen Tab, auch wenn ein anderer neuer wäre.
        assert_eq!(super::choose_split_partner(&tabs, 1, Some(3)), Some(3));
        // Unbekannte oder aktive ID fällt auf den zuletzt aktiven anderen Tab zurück.
        assert_eq!(super::choose_split_partner(&tabs, 1, Some(99)), Some(2));
        assert_eq!(super::choose_split_partner(&tabs, 1, Some(1)), Some(2));
    }

    #[test]
    fn split_normalizes_on_close_and_ends_when_pane_empty() {
        // Pane 0: Tabs 1, 3; Pane 1: Tab 2. Aktiv = 1.
        let mut st = super::SplitState { on: true, active_pane: 0, pane_active: [1, 2] };
        assert_eq!(st.visible(1), [1, 2]);
        // Anderen Tab in Pane 0 aktivieren und Pane 1 schließen, während 2 aktiv ist -> Split endet.
        let mut pairs = vec![(1u64, 0u8), (2u64, 1u8), (3u64, 0u8)];
        let mut active = 2;
        st.active_pane = 1;
        st.pane_active = [3, 2];
        pairs.retain(|(id, _)| *id != 2);
        super::normalize_split(&mut pairs, &mut st, &mut active);
        assert!(!st.on, "letzter Tab der Pane beendet den Split");
        assert_eq!(active, 3, "verbleibender Tab bleibt aktiv");
        assert_eq!(st.pane_active, [3, 0]);
        assert_eq!(pairs.iter().map(|(_, p)| *p).collect::<Vec<_>>(), vec![0, 0]);

        // Split bleibt, wenn geschlossener Tab noch Ersatz in derselben Pane hat.
        let mut st = super::SplitState { on: true, active_pane: 1, pane_active: [1, 2] };
        let mut active = 2;
        let mut pairs = vec![(1u64, 0u8), (2u64, 1u8), (4u64, 1u8)];
        pairs.retain(|(id, _)| *id != 2);
        super::normalize_split(&mut pairs, &mut st, &mut active);
        assert!(st.on);
        assert_eq!(st.pane_active, [1, 4]);
        assert_eq!(active, 4, "Ersatz-Tab aus derselben Pane wird aktiv");

        // Kein Split: alles bleibt in Pane 0, ungültiger aktiver Tab fällt auf letzten Tab zurück.
        let mut st = super::SplitState::default();
        let mut active = 99;
        let mut pairs = vec![(5u64, 1u8), (6u64, 1u8)];
        super::normalize_split(&mut pairs, &mut st, &mut active);
        assert!(!st.on);
        assert_eq!(active, 6);
        assert_eq!(st.pane_active, [6, 0]);
        assert_eq!(pairs, vec![(5, 0), (6, 0)]);
    }

    #[test]
    fn archive_newest_first_caps_at_100_and_roundtrips() {
        let mut list = Vec::new();
        for i in 0..super::ARCHIVE_MAX + 5 {
            super::push_archive(&mut list, super::ClosedTab {
                url: format!("https://x.de/{i}"), title: format!("T{i}"), is_start: false, win: 0,
            });
        }
        assert_eq!(list.len(), super::ARCHIVE_MAX);
        assert_eq!(list[0].url, format!("https://x.de/{}", super::ARCHIVE_MAX + 4));
        assert_eq!(list.last().unwrap().url, "https://x.de/5");
        let json = serde_json::to_string(&list).unwrap();
        let back: Vec<super::ClosedTab> = serde_json::from_str(&json).unwrap();
        assert_eq!(back[0].title, format!("T{}", super::ARCHIVE_MAX + 4));
        assert_eq!(back.len(), super::ARCHIVE_MAX);
    }

    #[test]
    fn sleep_never_touches_active_recent_or_playing_tabs() {
        use std::time::{Duration, Instant};
        let now = Instant::now();
        let old = now - Duration::from_secs(super::TAB_SLEEP_SECS + 1);
        let recent = now - Duration::from_secs(10);
        assert!(super::should_sleep_tab(2, 1, false, old, now, false), "inaktiv + alt -> Schlaf");
        assert!(!super::should_sleep_tab(1, 1, false, old, now, false), "aktiver Tab nie");
        assert!(!super::should_sleep_tab(2, 1, true, old, now, false), "schon schlafend");
        assert!(!super::should_sleep_tab(2, 1, false, recent, now, false), "noch nicht alt genug");
        assert!(!super::should_sleep_tab(2, 1, false, old, now, true), "Tab mit Ton nie");
        assert!(super::should_sleep_tab(2, 1, false, now - Duration::from_secs(super::TAB_SLEEP_SECS), now, false));
    }

    #[test]
    fn workspace_store_ensures_default_and_normalizes() {
        let mut store: super::WorkspaceStore = serde_json::from_str(r#"{
            "active": "weg",
            "workspaces": [
                { "id": "../evil", "name": "Kaputt" },
                { "id": "1", "name": "  Arbeit  ", "color": "rot", "tabs": [
                    { "url": "javascript:alert(1)", "title": "bad", "is_start": false },
                    { "url": "https://example.org/", "title": "Example", "is_start": false }
                ], "active": 9 },
                { "id": "1", "name": "Duplikat" }
            ]
        }"#).unwrap();
        store.ensure();
        assert_eq!(store.workspaces.len(), 2, "Standard + gültiger Workspace");
        assert_eq!(store.workspaces[0].id, super::DEFAULT_WORKSPACE_ID);
        assert_eq!(store.workspaces[0].name, "Standard");
        assert!(super::normalize_workspace_color(&store.workspaces[0].color).is_some());
        assert_eq!(store.active, super::DEFAULT_WORKSPACE_ID, "ungültiger aktiver Workspace fällt auf Standard");
        let w = &store.workspaces[1];
        assert_eq!(w.id, "1");
        assert_eq!(w.name, "Arbeit");
        assert!(super::normalize_workspace_color(&w.color).is_some());
        assert_eq!(w.tabs.len(), 1);
        assert_eq!(w.tabs[0].url, "https://example.org/");
        assert_eq!(w.active, 0);
        assert_eq!(super::normalize_workspace_color(" #ABC ").as_deref(), Some("#aabbcc"));
        assert_eq!(super::normalize_workspace_color("69DB7C").as_deref(), Some("#69db7c"));
        assert!(super::normalize_workspace_color("rot").is_none());
        assert_eq!(super::workspace_webview_dir("default"), super::data_dir().join("webview"));
        assert_eq!(super::workspace_webview_dir("1"), super::data_dir().join("webview-ws-1"));
        assert_eq!(super::workspace_ui_dir(), super::data_dir().join("webview-ui"));
        assert!(!super::workspace_webview_dir("../evil").to_string_lossy().contains(".."));
    }

    #[test]
    fn workspace_switch_saves_current_and_loads_target() {
        let mut store = super::WorkspaceStore { workspaces: vec![super::Workspace::default_ws(), super::Workspace {
            id: "1".into(), name: "Arbeit".into(), color: "#69db7c".into(), icon: "globe".into(),
            tabs: vec![super::SessionTab { url: "https://work.example/".into(), title: "Arbeit".into(), is_start: false }],
            active: 0,
        }], active: "default".into(), next_id: 2 };
        let cur = vec![super::SessionTab { url: "https://privat.example/".into(), title: "Privat".into(), is_start: false }];
        // Unbekanntes oder aktuelles Ziel: kein Wechsel, nichts verändert.
        assert!(super::workspace_switch(&mut store, cur.clone(), 0, "default").is_none());
        assert!(super::workspace_switch(&mut store, cur.clone(), 0, "fehlt").is_none());
        assert_eq!(store.workspaces[0].tabs.len(), 0);
        let sw = super::workspace_switch(&mut store, cur.clone(), 0, "1").expect("Wechsel");
        assert_eq!(sw.id, "1");
        assert_eq!(sw.tabs.len(), 1);
        assert_eq!(sw.tabs[0].url, "https://work.example/");
        assert_eq!(store.active, "1");
        assert_eq!(store.workspaces[0].tabs[0].url, "https://privat.example/", "Quell-Tabs gesichert");
        // Zurückwechseln: gespeicherte Tabs des Standard-Workspace kommen zurück.
        let back = super::workspace_switch(&mut store, sw.tabs.clone(), 0, "default").expect("Zurück");
        assert_eq!(back.id, "default");
        assert_eq!(back.tabs[0].url, "https://privat.example/");
        assert_eq!(store.workspaces[1].tabs[0].url, "https://work.example/");
    }

    #[test]
    fn workspace_add_rename_remove_rules() {
        let mut store = super::WorkspaceStore::default();
        store.ensure();
        let id1 = store.add("Arbeit").unwrap();
        let id2 = store.add("Arbeit").unwrap();
        let id3 = store.add("   ").unwrap();
        assert_ne!(id1, id2);
        assert_eq!(id1, "1");
        assert_eq!(id2, "2");
        assert_eq!(store.workspaces.iter().find(|w| w.id == id2).unwrap().name, "Arbeit 2");
        assert_eq!(store.workspaces.iter().find(|w| w.id == id3).unwrap().name, "Workspace");
        assert!(store.rename(&id1, "  Projekt X  "));
        assert_eq!(store.workspaces.iter().find(|w| w.id == id1).unwrap().name, "Projekt X");
        assert!(!store.rename(&id1, "   "), "leerer Name wird abgelehnt");
        assert!(store.rename(&id1, &"x".repeat(80)));
        assert_eq!(store.workspaces.iter().find(|w| w.id == id1).unwrap().name.len(), 40);
        assert!(!store.remove(super::DEFAULT_WORKSPACE_ID), "Standard bleibt immer");
        assert!(!store.remove("default"));
        // Aktiver Workspace (Standard) ist geschützt; aktive Umschaltung erlaubt Löschen danach.
        store.active = id1.clone();
        assert!(!store.remove(&id1), "aktiver Workspace nicht löschbar");
        assert!(store.remove(&id2));
        store.active = super::DEFAULT_WORKSPACE_ID.into();
        assert!(store.remove(&id1));
        assert_eq!(store.workspaces.len(), 2);
        assert!(store.workspaces.iter().any(|w| w.id == super::DEFAULT_WORKSPACE_ID));
        // IDs werden nach dem Löschen nie wiederverwendet (auch über Serialisierung hinweg).
        let json = serde_json::to_string(&store).unwrap();
        let mut reloaded: super::WorkspaceStore = serde_json::from_str(&json).unwrap();
        reloaded.ensure();
        let next = reloaded.add("Neu").unwrap();
        assert_eq!(next, "4", "ID 2 (gelöscht) und 3 bleiben verbraucht");
        assert_eq!(reloaded.next_id, 5);
        // Umbenennen bleibt eindeutig wie beim Anlegen.
        let other = reloaded.add("Projekt X").unwrap();
        assert!(reloaded.rename(&other, "Neu"));
        assert_eq!(reloaded.workspaces.iter().find(|w| w.id == other).unwrap().name, "Neu 2");
    }

    #[test]
    fn workspaces_json_marks_active_and_counts_tabs() {
        let store = super::WorkspaceStore { workspaces: vec![super::Workspace::default_ws(), super::Workspace {
            id: "1".into(), name: "Arbeit".into(), color: "#69db7c".into(), icon: "shield".into(),
            tabs: vec![
                super::SessionTab { url: String::new(), title: "Start".into(), is_start: true },
                super::SessionTab { url: "https://work.example/".into(), title: "W".into(), is_start: false },
            ],
            active: 1,
        }], active: "default".into(), next_id: 2 };
        let v = super::workspaces_json(&store, 3);
        assert_eq!(v["active"], "default");
        assert_eq!(v["list"][0]["active"], true);
        assert_eq!(v["list"][0]["isDefault"], true);
        assert_eq!(v["list"][0]["tabs"], 3, "aktiver Workspace zählt die echten Hauptfenster-Tabs");
        assert_eq!(v["list"][1]["active"], false);
        assert_eq!(v["list"][1]["tabs"], 2);
        assert_eq!(v["list"][1]["name"], "Arbeit");
    }

    fn ws_tmp(name: &str) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!("glassea-ws-test-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn session_save_waits_for_restore_and_preserves_saved_tabs() {
        let saved = vec![super::SessionTab {
            url: "https://saved.example/".into(), title: "Saved".into(), is_start: false,
        }];
        let mut store = super::WorkspaceStore {
            workspaces: vec![super::Workspace {
                id: super::DEFAULT_WORKSPACE_ID.into(), name: "Standard".into(), color: "#60cdff".into(),
                icon: "globe".into(),
                tabs: saved, active: 0,
            }],
            active: "default".into(),
            next_id: 1,
        };
        let synthetic = vec![super::SessionTab {
            url: String::new(), title: "Neuer Tab".into(), is_start: true,
        }];
        // Vor restore_session(): save_session darf die gespeicherten Tabs nicht überschreiben.
        assert!(!super::session_save_allowed(false, true));
        assert!(!super::persist_workspace_tabs(&mut store, super::session_save_allowed(false, true), synthetic.clone(), 0));
        assert_eq!(store.workspaces[0].tabs.len(), 1);
        assert_eq!(store.workspaces[0].tabs[0].url, "https://saved.example/");
        // Nach Restore darf gespeichert werden, auch eine leere Tab-Liste bricht nicht ab.
        assert!(super::session_save_allowed(true, true));
        assert!(super::persist_workspace_tabs(&mut store, true, synthetic.clone(), 0));
        assert!(store.workspaces[0].tabs[0].is_start);
        assert!(!super::session_save_allowed(true, false), "Einstellung Sitzung wiederherstellen aus");
        assert!(super::persist_workspace_tabs(&mut store, true, vec![], 0));
        assert!(store.workspaces[0].tabs.is_empty());
    }

    #[test]
    fn load_workspaces_handles_missing_corrupt_and_oversized() {
        let dir = ws_tmp("load");
        // Fehlt: frischer Standard-Store, Erstmigration erlaubt, keine Datei anlegen.
        let missing = dir.join("workspaces.json");
        let l = super::WorkspaceStore::load(&missing);
        assert!(!l.existed && !l.locked);
        assert_eq!(l.store.active, super::DEFAULT_WORKSPACE_ID);
        assert!(l.store.workspaces.iter().any(|w| w.id == super::DEFAULT_WORKSPACE_ID));
        assert!(!missing.exists());
        // Korrupt: Original wird als .json.corrupt gesichert, kein stilles Überschreiben.
        let corrupt = dir.join("corrupt.json");
        std::fs::write(&corrupt, b"{ kaputt").unwrap();
        let l = super::WorkspaceStore::load(&corrupt);
        assert!(l.existed && !l.locked);
        assert!(!corrupt.exists());
        let bak = corrupt.with_extension("json.corrupt");
        assert_eq!(std::fs::read(&bak).unwrap(), b"{ kaputt");
        assert_eq!(l.store.active, super::DEFAULT_WORKSPACE_ID);
        // Übergroß (> 10 MiB): wie korrupt behandelt, nicht in den Speicher gelesen.
        let big = dir.join("big.json");
        let size = super::WORKSPACES_MAX_BYTES as usize + 1;
        std::fs::write(&big, vec![b' '; size]).unwrap();
        let l = super::WorkspaceStore::load(&big);
        assert!(l.existed && !l.locked);
        assert!(!big.exists());
        assert!(big.with_extension("json.corrupt").exists());
        assert!(l.store.workspaces.iter().any(|w| w.id == super::DEFAULT_WORKSPACE_ID));
        // Zu viele Workspaces: auf WORKSPACES_MAX gedeckelt, Standard zuerst.
        let many: Vec<super::Workspace> = (1..=80).map(|i| super::Workspace {
            id: i.to_string(), name: format!("W{i}"), color: "#69db7c".into(), icon: "globe".into(),
            tabs: vec![], active: 0,
        }).collect();
        let mut store = super::WorkspaceStore { workspaces: many, active: "5".into(), next_id: 1 };
        store.ensure();
        assert_eq!(store.workspaces.len(), super::WORKSPACES_MAX);
        assert_eq!(store.workspaces[0].id, super::DEFAULT_WORKSPACE_ID);
        assert_eq!(store.next_id, 81);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn workspace_save_tabs_applies_limits_and_switch_guard() {
        let mut store = super::WorkspaceStore::default();
        store.ensure();
        let mut tabs: Vec<super::SessionTab> = (0..super::WORKSPACE_MAX_TABS + 5).map(|i| super::SessionTab {
            url: format!("https://x.example/{i}"), title: "t".into(), is_start: false,
        }).collect();
        tabs.insert(0, super::SessionTab { url: "javascript:alert(1)".into(), title: "x".into(), is_start: false });
        tabs[1].title = "y".repeat(1000);
        store.save_tabs(tabs, 999);
        let w = &store.workspaces[0];
        assert_eq!(w.tabs.len(), super::WORKSPACE_MAX_TABS);
        assert!(w.tabs.iter().all(|t| t.url.starts_with("https://")));
        assert_eq!(w.tabs[0].title.len(), 512);
        assert_eq!(w.active, super::WORKSPACE_MAX_TABS - 1);
        // Wechsel-Sperre: nur private Nebenfenster sind unschädlich.
        assert!(!super::workspace_switch_blocked(&[]));
        assert!(!super::workspace_switch_blocked(&[true, true]));
        assert!(super::workspace_switch_blocked(&[true, false]));
        // Pending-Delete-Pfad liegt neben dem Profil und behält den Präfix.
        let pending = super::workspace_pending_delete_path(&super::workspace_webview_dir("1"));
        assert!(pending.file_name().unwrap().to_string_lossy().ends_with(".delete"));
        assert!(pending.file_name().unwrap().to_string_lossy().starts_with("webview-ws-1"));
        // remove_workspace_profile entfernt vorhandene und akzeptiert fehlende Ordner.
        let dir = ws_tmp("delprofile");
        std::fs::write(dir.join("x"), b"1").unwrap();
        assert!(super::remove_workspace_profile(&dir).is_ok());
        assert!(!dir.exists());
        assert!(super::remove_workspace_profile(&dir).is_ok());
    }

    #[test]
    fn translator_default_uses_page_url() {
        let u = super::translate_url_for(
            &serde_json::json!({}),
            "https://example.de/a b?x=1&y=ü#top",
            None,
        )
        .unwrap();
        assert_eq!(
            u,
            "https://translate.google.com/translate?sl=auto&tl=de&u=https%3A%2F%2Fexample.de%2Fa%20b%3Fx%3D1%26y%3D%C3%BC%23top"
        );
        // {text}-only-Vorlage bei Seitenübersetzung: {text} nicht mit URL füllen, url= anhängen.
        let p = serde_json::json!({ "settings": { "uebersetzer_url": "https://www.bing.com/translator?from=auto&to=de&text={text}" } });
        assert_eq!(
            super::translate_url_for(&p, "https://example.de/x", None).unwrap(),
            "https://www.bing.com/translator?from=auto&to=de&text=&url=https%3A%2F%2Fexample.de%2Fx"
        );
        // Ungültige Vorlage im Profil (Leerzeichen) fällt auf den Default zurück.
        let bad = serde_json::json!({ "settings": { "uebersetzer_url": "https://example.de/?q=Hallo Welt" } });
        assert_eq!(
            super::translate_url_for(&bad, "https://a.de/", None).unwrap(),
            "https://translate.google.com/translate?sl=auto&tl=de&u=https%3A%2F%2Fa.de%2F"
        );
    }

    #[test]
    fn translator_text_query_and_clipboard_fallback() {
        // {text} im Template: Text geht als URL-Query an den Dienst, {url} bleibt Seitenadresse.
        let tpl = "https://libretranslate.example/?sl=auto&tl=de&url={url}&text={text}";
        assert_eq!(
            super::translator_url(tpl, "https://a.de/", Some("Hallo Welt & mehr")).unwrap(),
            "https://libretranslate.example/?sl=auto&tl=de&url=https%3A%2F%2Fa.de%2F&text=Hallo%20Welt%20%26%20mehr"
        );
        // Ohne {text}: Dienst bekommt die Seitenadresse, Text liegt in der Zwischenablage.
        assert_eq!(
            super::translator_url(super::DEFAULT_TRANSLATOR_URL, "https://a.de/", Some("Hallo")).unwrap(),
            "https://translate.google.com/translate?sl=auto&tl=de&u=https%3A%2F%2Fa.de%2F"
        );
        // Weder {url} noch {text}: Text wird als Query-Parameter angehängt.
        assert_eq!(
            super::translator_url("https://translate.example/?tl=de", "https://a.de/", Some("Hallo")).unwrap(),
            "https://translate.example/?tl=de&text=Hallo"
        );
        // Keine Seitenadresse (z. B. interne Seite): Text wird trotzdem als Query angehängt.
        assert_eq!(
            super::translator_url(super::DEFAULT_TRANSLATOR_URL, "", Some("Hallo")).unwrap(),
            "https://translate.google.com/translate?sl=auto&tl=de&u=&text=Hallo"
        );
    }

    #[test]
    fn translator_rejects_unsafe_template_and_empty_target() {
        // Kein javascript:/data:-Template aus dem Profil.
        assert_eq!(
            super::translator_url("javascript:alert(1)", "https://a.de/", None).unwrap(),
            "https://translate.google.com/translate?sl=auto&tl=de&u=https%3A%2F%2Fa.de%2F"
        );
        assert_eq!(
            super::translator_url("https://x.de/?u={url}", "https://a.de/", None).unwrap(),
            "https://x.de/?u=https%3A%2F%2Fa.de%2F"
        );
        assert!(super::translator_url(super::DEFAULT_TRANSLATOR_URL, "", None).is_none());
        assert!(super::translator_url(super::DEFAULT_TRANSLATOR_URL, "  ", Some(" ")).is_none());
    }

    #[test]
    fn translator_template_validation() {
        assert!(super::translator_template_ok(super::DEFAULT_TRANSLATOR_URL));
        assert!(super::translator_template_ok("https://x.de/?u={url}#frag"));
        assert!(super::translator_template_ok("https://x.de/?text={text}"));
        assert!(super::translator_template_ok("http://localhost:5000/?sl=auto&tl=de&text={text}"));
        assert!(!super::translator_template_ok(""));
        assert!(!super::translator_template_ok("javascript:alert(1)"));
        assert!(!super::translator_template_ok("https://"));
        assert!(!super::translator_template_ok("https://x.de/?q=Hallo Welt"));
        assert!(!super::translator_template_ok("https://x.de/?q=\"x\""));
        assert!(!super::translator_template_ok("https://x.de/?q='x'"));
        assert!(!super::translator_template_ok("https://x.de/?q=<x>"));
        assert!(!super::translator_template_ok("https://x.de/?q={foo}"));
        assert!(!super::translator_template_ok("https://x.de/?q={url}\n"));
        assert!(!super::translator_template_ok(&format!("https://x.de/?q={}", "a".repeat(super::TRANSLATOR_TEMPLATE_MAX))));
    }

    #[test]
    fn translator_appends_query_before_fragment_and_cleans_separators() {
        assert_eq!(
            super::translator_url("https://x.de/page#sec", "https://a.de/", None).unwrap(),
            "https://x.de/page?url=https%3A%2F%2Fa.de%2F#sec"
        );
        assert_eq!(
            super::translator_url("https://x.de/?tl=de&#sec", "https://a.de/", None).unwrap(),
            "https://x.de/?tl=de&url=https%3A%2F%2Fa.de%2F#sec"
        );
        assert_eq!(
            super::translator_url("https://x.de/?", "https://a.de/", None).unwrap(),
            "https://x.de/?url=https%3A%2F%2Fa.de%2F"
        );
        assert_eq!(
            super::translator_url("https://x.de/?text={text}#frag", "https://a.de/", None).unwrap(),
            "https://x.de/?text=&url=https%3A%2F%2Fa.de%2F#frag"
        );
    }

    #[test]
    fn translator_truncates_text_on_char_boundary() {
        assert_eq!(super::truncate_chars("äöü", 2), "äö");
        assert_eq!(super::truncate_chars("abc", 10), "abc");
        let long = "ü".repeat(super::TRANSLATE_TEXT_MAX + 50);
        let u = super::translator_url("https://x.de/?q={text}", "https://a.de/", Some(&long)).unwrap();
        let q = u.strip_prefix("https://x.de/?q=").unwrap();
        // 2000 × „ü" = 4000 UTF-8-Bytes = 4000 × „%XX" = 12000 Zeichen.
        assert_eq!(q.len(), super::TRANSLATE_TEXT_MAX * 6);
    }

    #[test]
    fn content_js_has_reader_and_translate_wiring() {
        assert!(super::CONTENT_JS.contains("window.__profoxReaderToggle"));
        assert!(super::CONTENT_JS.contains("window.__profoxReaderExtract"));
        assert!(super::CONTENT_JS.contains("translatetext "));
        assert!(super::CONTENT_JS.contains("__profoxInternal"));
        assert!(super::CONTENT_JS.contains("__TRANSLATE_MAX__"));
        assert!(super::CONTENT_JS.contains("attachShadow"));
        // Reader-Rendering übernimmt Seiteninhalt nur per textContent – kein innerHTML im Reader-Block.
        let block = super::CONTENT_JS
            .split("// Reader-Ansicht (Ctrl+Alt+R): Artikel")
            .nth(1)
            .unwrap_or("");
        assert!(!block.is_empty());
        assert!(!block.contains("innerHTML"));
    }

    #[test]
    fn content_js_has_media_player_wiring() {
        assert!(super::CONTENT_JS.contains("__profoxMediaBar"));
        assert!(super::CONTENT_JS.contains("__profoxMediaFmtTime"));
        assert!(super::CONTENT_JS.contains("__profoxMediaTimeToPct"));
        assert!(super::CONTENT_JS.contains("__profoxMediaPctToTime"));
        // Nur Mediendokumente (Content-Type oder minimale Ein-Medium-Seite) umbauen.
        assert!(super::CONTENT_JS.contains("document.contentType"));
        assert!(super::CONTENT_JS.contains("__profoxMediaFind"));
        // PiP-Button nutzt den vorhandenen Toggle.
        assert!(super::CONTENT_JS.contains("window.__profoxTogglePip"));
    }

    #[test]
    fn palette_recent_sanitize_allowlist_limits_and_empty() {
        assert_eq!(super::palette_recent_sanitize(""), "");
        assert_eq!(super::palette_recent_sanitize("unbekannt,<script>,view.unknown"), "");
        assert_eq!(
            super::palette_recent_sanitize("nav.find,tab.new,nav.find,view.settings"),
            "nav.find,tab.new,view.settings"
        );
        // max. 5, Reihenfolge bleibt
        let many = "tab.new,tab.close,nav.find,nav.print,view.settings,tab.search,view.history";
        assert_eq!(
            super::palette_recent_sanitize(many),
            "tab.new,tab.close,nav.find,nav.print,view.settings"
        );
        // dynamische Workspace-IDs bleiben erlaubt, Längenlimit pro ID greift
        assert_eq!(super::palette_recent_sanitize("workspace.12,workspace.,workspace.a b,tab.new"),
            "workspace.12,tab.new");
        let long_id = format!("workspace.{}", "a".repeat(super::PALETTE_ID_MAX));
        assert_eq!(super::palette_recent_sanitize(&long_id), "");
        // unbekannte IDs werden verworfen, gültige bleiben erhalten
        assert_eq!(super::palette_recent_sanitize("system.uspace,tab.reopen"), "tab.reopen");
    }

    #[test]
    fn js_palette_parity_via_node() {
        // Paritätstest Rust <-> JS über scripts/test-palette.mjs.
        // Node ist optional (nur Dev-Umgebung) – fehlt es, bleibt der Rust-Test gültig.
        let script = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("scripts")
            .join("test-palette.mjs");
        match std::process::Command::new("node").arg(&script).output() {
            Ok(out) => {
                assert!(
                    out.status.success(),
                    "Node-Palette-Test fehlgeschlagen:\n{}\n{}",
                    String::from_utf8_lossy(&out.stdout),
                    String::from_utf8_lossy(&out.stderr)
                );
            }
            Err(_) => {}
        }
    }

    #[test]
    fn js_mediaplayer_behaviour_via_node() {
        // Node ist optional (nur Dev-Umgebung) – fehlt es, bleibt der Rust-Test gültig.
        let script = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("scripts")
            .join("test-mediaplayer.mjs");
        match std::process::Command::new("node").arg(&script).output() {
            Ok(out) => assert!(
                out.status.success(),
                "Node-Mediaplayer-Test fehlgeschlagen:\n{}\n{}",
                String::from_utf8_lossy(&out.stdout),
                String::from_utf8_lossy(&out.stderr)
            ),
            Err(_) => {}
        }
    }

    #[test]
    fn nav_url_allows_only_http_https_magnet() {
        assert!(super::nav_url_ok("https://example.org/a"));
        assert!(super::nav_url_ok("http://example.org/"));
        assert!(super::nav_url_ok("magnet:?xt=urn:btih:abc"));
        assert!(!super::nav_url_ok("javascript:alert(1)"));
        assert!(!super::nav_url_ok("file:///C:/Windows/win.ini"));
        assert!(!super::nav_url_ok("data:text/html,<script>alert(1)</script>"));
        assert!(!super::nav_url_ok("about:blank"));
        assert!(!super::nav_url_ok(""));
    }
}
