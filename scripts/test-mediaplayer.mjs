// Testet die eigene Video-/Audio-Steuerung aus CONTENT_JS (src/main.rs) in Node mit DOM-Mocks.
// Aufruf: node scripts/test-mediaplayer.mjs
import fs from 'node:fs';
import path from 'node:path';
import vm from 'node:vm';
import { fileURLToPath } from 'node:url';

const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..');
const src = fs.readFileSync(path.join(root, 'src', 'main.rs'), 'utf8');
const start = src.indexOf('// Eigene Video-/Audio-Steuerung');
const end = src.indexOf('// Strg + Mausrad (auch Touchpad-Pinch)', start);
if (start < 0 || end < 0) {
  console.error('Mediaplayer-Block nicht in src/main.rs gefunden');
  process.exit(2);
}
const js = src.slice(start, end).replace(/\r\n/g, '\n');

let failed = 0;
let passed = 0;
const check = (cond, msg) => {
  if (cond) { passed++; return; }
  failed++;
  console.error('FAIL: ' + msg);
};
const near = (a, b) => Math.abs(a - b) < 1e-9;

const matches = (el, sel) => sel.split(',').map((s) => s.trim()).some((part) => {
  if (!part) return false;
  if (part === '*') return true;
  if (part.startsWith('#')) return el.id === part.slice(1);
  if (part.startsWith('[contenteditable')) return false;
  return el.tagName === part.toUpperCase();
});

const makeNode = (tag, doc) => {
  const el = {
    tagName: String(tag).toUpperCase(),
    children: [],
    parentElement: null,
    attrs: {},
    listeners: {},
    className: '',
    id: '',
    title: '',
    type: '',
    min: '',
    max: '',
    step: '',
    value: '',
    _text: '',
    _html: '',
    style: {
      _vars: {},
      setProperty(k, v) { this[k] = v; this._vars[k] = v; },
      getPropertyValue(k) { return this._vars[k] || ''; },
    },
    addEventListener(type, fn) { (this.listeners[type] = this.listeners[type] || []).push(fn); },
    removeEventListener(type, fn) {
      const list = this.listeners[type];
      if (!list) return;
      const i = list.indexOf(fn);
      if (i >= 0) list.splice(i, 1);
    },
    dispatchEvent(ev) {
      if (!ev.target) ev.target = this;
      for (const fn of (this.listeners[ev.type] || []).slice()) fn(ev);
    },
    click() {
      this.dispatchEvent({ type: 'click', preventDefault() { this.prevented = true; } });
    },
    setAttribute(k, v) { this.attrs[k] = String(v); },
    getAttribute(k) { return Object.prototype.hasOwnProperty.call(this.attrs, k) ? this.attrs[k] : null; },
    removeAttribute(k) { delete this.attrs[k]; },
    appendChild(child) { child.parentElement = this; this.children.push(child); return child; },
    append(...nodes) { for (const n of nodes) this.appendChild(n); },
    remove() {
      if (!this.parentElement) return;
      const i = this.parentElement.children.indexOf(this);
      if (i >= 0) this.parentElement.children.splice(i, 1);
      this.parentElement = null;
    },
    contains(node) {
      let cur = node;
      while (cur) { if (cur === this) return true; cur = cur.parentElement; }
      return false;
    },
    closest(sel) {
      let cur = this;
      while (cur) { if (matches(cur, sel)) return cur; cur = cur.parentElement; }
      return null;
    },
    querySelectorAll(sel) {
      const out = [];
      const walk = (n) => {
        for (const c of n.children) { if (matches(c, sel)) out.push(c); walk(c); }
      };
      walk(this);
      return out;
    },
    querySelector(sel) { return this.querySelectorAll(sel)[0] || null; },
    attachShadow() {
      const sr = makeNode('#shadow-root', doc);
      sr.host = this;
      this.shadowRoot = sr;
      return sr;
    },
    get textContent() {
      if (this.children.length) return this.children.map((c) => c.textContent).join('') + this._text;
      return this._text;
    },
    set textContent(v) { this._text = String(v); this.children = []; },
    get innerHTML() { return this._html; },
    set innerHTML(v) { this._html = String(v); },
    get isContentEditable() { return false; },
    focus() { doc.activeElement = this; },
  };
  return el;
};

const makeMedia = (doc, tag = 'video', opts = {}) => {
  const el = makeNode(tag, doc);
  el.paused = opts.paused !== undefined ? opts.paused : true;
  el.ended = false;
  el.duration = opts.duration !== undefined ? opts.duration : 100;
  el.currentTime = opts.currentTime || 0;
  el.volume = 1;
  el.muted = false;
  el.playbackRate = 1;
  el.controls = true;
  el.setAttribute('controls', '');
  el.playCalls = 0;
  el.pauseCalls = 0;
  el.pipCalls = 0;
  el.play = () => { el.playCalls++; el.paused = false; return Promise.resolve(); };
  el.pause = () => { el.pauseCalls++; el.paused = true; };
  el.requestPictureInPicture = () => { el.pipCalls++; return Promise.resolve(); };
  return el;
};

const makeEnv = (opts = {}) => {
  const timers = { now: 0, seq: 1, map: new Map() };
  const setTimeout = (fn, ms) => {
    const id = timers.seq++;
    timers.map.set(id, { fn, at: timers.now + (Number(ms) || 0), interval: 0 });
    return id;
  };
  const clearTimeout = (id) => { timers.map.delete(id); };
  const setInterval = (fn, ms) => {
    const id = timers.seq++;
    timers.map.set(id, { fn, at: timers.now + (Number(ms) || 1), interval: Number(ms) || 1 });
    return id;
  };
  const clearInterval = (id) => { timers.map.delete(id); };
  const advance = (ms) => {
    const target = timers.now + ms;
    for (;;) {
      let nextId = null;
      let next = null;
      for (const [id, t] of timers.map) {
        if (t.at <= target && (!next || t.at < next.at)) { next = t; nextId = id; }
      }
      if (nextId === null) break;
      timers.now = next.at;
      if (next.interval) next.at = timers.now + next.interval;
      else timers.map.delete(nextId);
      next.fn();
    }
    timers.now = target;
  };

  const doc = {
    contentType: opts.contentType || 'text/html',
    readyState: 'complete',
    pictureInPictureEnabled: !!opts.pip,
    pictureInPictureElement: null,
    fullscreenElement: null,
    activeElement: null,
    listeners: {},
    createElement(tag) { return makeNode(tag, doc); },
    createElementNS(ns, tag) { return makeNode(tag, doc); },
    addEventListener(type, fn) { (doc.listeners[type] = doc.listeners[type] || []).push(fn); },
    removeEventListener() {},
    dispatchEvent(ev) {
      for (const fn of (doc.listeners[ev.type] || []).slice()) fn(ev);
    },
    getElementById(id) {
      const walk = (n) => {
        if (n.id === id) return n;
        for (const c of n.children) { const r = walk(c); if (r) return r; }
        return null;
      };
      return (doc.body && walk(doc.body)) || (doc.documentElement && walk(doc.documentElement)) || null;
    },
    querySelectorAll(sel) {
      const out = [];
      const walk = (n) => {
        for (const c of n.children) { if (matches(c, sel)) out.push(c); walk(c); }
      };
      if (doc.documentElement) walk(doc.documentElement);
      return out;
    },
    exitFullscreen() { doc.fullscreenElement = null; return Promise.resolve(); },
    exitPictureInPicture() { doc.pictureInPictureElement = null; return Promise.resolve(); },
  };
  doc.documentElement = makeNode('html', doc);
  doc.head = makeNode('head', doc);
  doc.body = makeNode('body', doc);
  doc.documentElement.appendChild(doc.head);
  doc.documentElement.appendChild(doc.body);

  const win = {
    listeners: {},
    matchMedia(q) { return { matches: q.includes('light') ? !!opts.light : false }; },
    addEventListener(type, fn) { (win.listeners[type] = win.listeners[type] || []).push(fn); },
    removeEventListener() {},
    ipc: { postMessage() {} },
  };
  if (opts.accent) win.__profoxAccent = opts.accent;
  if (opts.before) opts.before({ doc, win });

  const ctx = vm.createContext({
    window: win, document: doc,
    setTimeout, clearTimeout, setInterval, clearInterval,
  });
  vm.runInContext(js, ctx);

  const key = (k, target, extra = {}) => {
    const ev = {
      key: k, target: target || doc.body, ctrlKey: false, altKey: false, metaKey: false,
      prevented: false,
      preventDefault() { this.prevented = true; },
      ...extra,
    };
    for (const fn of (win.listeners.keydown || []).slice()) fn(ev);
    return ev;
  };
  const host = () => doc.getElementById('__profoxMediaBar');
  const wrap = () => { const h = host(); return h && h.shadowRoot ? h.shadowRoot.children.find((c) => c.className === 'wrap') : null; };
  const all = (root, pred) => {
    const out = [];
    const walk = (n) => { for (const c of n.children || []) { if (pred(c)) out.push(c); walk(c); } };
    if (root) walk(root);
    return out;
  };
  const btn = (labelPart) => all(wrap(), (n) => n.tagName === 'BUTTON' && (n.getAttribute('aria-label') || '').includes(labelPart))[0];
  const range = (labelPart) => all(wrap(), (n) => n.tagName === 'INPUT' && (n.getAttribute('aria-label') || '').includes(labelPart))[0];
  const time = () => all(wrap(), (n) => n.className === 'time')[0];
  const activeIntervals = () => Array.from(timers.map.values()).filter((t) => t.interval > 0).length;
  return { doc, win, timers, advance, key, host, wrap, all, btn, range, time, activeIntervals, makeMedia };
};

// 1. Zeitformat und Seek-Prozentrechnung.
{
  const e = makeEnv();
  const f = e.win.__profoxMediaFmtTime;
  check(f(0) === '00:00', 'fmt 0 -> 00:00');
  check(f(5) === '00:05', 'fmt 5 -> 00:05');
  check(f(65) === '01:05', 'fmt 65 -> 01:05');
  check(f(3600) === '60:00', 'fmt 3600 -> 60:00');
  check(f(59.9) === '00:59', 'fmt rundet ab (59.9 -> 00:59)');
  check(f(-3) === '00:00' && f(NaN) === '00:00' && f(Infinity) === '00:00', 'fmt ungültig -> 00:00');

  const tp = e.win.__profoxMediaTimeToPct;
  check(near(tp(50, 100), 50), 'timeToPct 50/100 = 50');
  check(tp(0, 100) === 0 && tp(-5, 100) === 0, 'timeToPct 0/negativ = 0');
  check(tp(120, 100) === 100, 'timeToPct klemmt auf 100');
  check(tp(10, 0) === 0 && tp(10, NaN) === 0, 'timeToPct ohne Dauer = 0');

  const pt = e.win.__profoxMediaPctToTime;
  check(near(pt(25, 100), 25), 'pctToTime 25% von 100 = 25');
  check(pt(150, 100) === 100, 'pctToTime klemmt auf Dauer');
  check(pt(-1, 100) === 0 && pt(50, 0) === 0 && pt(50, Infinity) === 0, 'pctToTime ungültig = 0');
  check(near(tp(pt(33.3, 180), 180), 33.3), 'Hin- und Rückrechnung stabil');
}

// 2. Erkennung: Mediendokument per Content-Type oder minimale Seite mit genau einem Medium.
{
  const e = makeEnv({
    contentType: 'video/mp4',
    before({ doc }) { doc.body.appendChild(makeMedia(doc, 'video')); },
  });
  check(!!e.host(), 'video/mp4 mit einem <video> wird umgebaut');
  const v = e.doc.querySelectorAll('video')[0];
  check(v.controls === false && v.getAttribute('controls') === null, 'natives controls-Attribut entfernt');
}

{
  const e = makeEnv({
    contentType: 'audio/mpeg',
    pip: true,
    before({ doc }) { doc.body.appendChild(makeMedia(doc, 'audio')); },
  });
  check(!!e.host(), 'audio/mpeg mit einem <audio> wird umgebaut');
  check(!e.btn('Bild-in-Bild'), 'kein PiP-Button für Audio');
}

{
  const e = makeEnv({
    contentType: 'text/html',
    before({ doc }) { doc.body.appendChild(makeMedia(doc, 'video')); },
  });
  check(!!e.host(), 'text/html mit nur einem <video> im body wird umgebaut');
}

{
  const e = makeEnv({
    contentType: 'text/html',
    before({ doc }) {
      const wrap = makeNode('div', doc);
      wrap.appendChild(makeMedia(doc, 'video'));
      doc.body.appendChild(wrap);
    },
  });
  check(!!e.host(), 'text/html mit Wrapper-Div um genau ein <video> wird umgebaut');
}

{
  const e = makeEnv({
    contentType: 'text/html',
    before({ doc }) {
      doc.body.appendChild(makeMedia(doc, 'video'));
      doc.body.appendChild(makeMedia(doc, 'video'));
    },
  });
  check(!e.host(), 'text/html mit zwei Videos wird nicht umgebaut');
}

{
  const e = makeEnv({
    contentType: 'text/html',
    before({ doc }) {
      doc.body.appendChild(makeMedia(doc, 'video'));
      const p = makeNode('p', doc);
      p.textContent = 'Artikeltext';
      doc.body.appendChild(p);
    },
  });
  check(!e.host(), 'text/html mit Video plus weiterer Struktur wird nicht umgebaut');
}

{
  const e = makeEnv({
    contentType: 'text/html',
    before({ doc }) {
      const wrap = makeNode('div', doc);
      wrap.appendChild(makeMedia(doc, 'video'));
      const p = makeNode('p', doc);
      p.textContent = 'x'.repeat(300);
      wrap.appendChild(p);
      doc.body.appendChild(wrap);
    },
  });
  check(!e.host(), 'Wrapper mit viel Text wird nicht umgebaut');
}

{
  const e = makeEnv({ contentType: 'video/mp4' });
  check(!e.host(), 'ohne Medium initially keine Leiste');
  e.doc.body.appendChild(e.makeMedia(e.doc, 'video'));
  e.advance(150);
  check(!!e.host(), 'nachgeladenes <video> im Mediendokument wird per Beobachtung erkannt');
  check(e.activeIntervals() === 0, 'Beobachtungs-Interval nach dem Einhängen gestoppt');
}

{
  const e = makeEnv({ contentType: 'text/html' });
  e.doc.body.appendChild(e.makeMedia(e.doc, 'video'));
  e.advance(1000);
  check(!e.host(), 'normale HTML-Seite bekommt kein nachträgliches Overlay');
  check(e.activeIntervals() === 0, 'kein Interval auf normalen Seiten');
}

{
  const e = makeEnv({
    contentType: 'video/mp4',
    before({ doc }) { doc.body.appendChild(makeMedia(doc, 'video')); },
  });
  const before = e.doc.body.children.length;
  e.win.__profoxMediaBoot();
  e.win.__profoxMediaBoot();
  check(e.doc.body.children.length === before, 'Boot ist idempotent (nur eine Leiste)');
}

// 3. Controls: Play/Pause, Seek, Zeit, Volume/Mute, Speed, PiP.
{
  const e = makeEnv({
    contentType: 'video/mp4',
    pip: true,
    before({ doc }) {
      doc.body.appendChild(makeMedia(doc, 'video', { paused: true, duration: 100, currentTime: 10 }));
    },
  });
  const v = e.doc.querySelectorAll('video')[0];
  const play = e.btn('Wiedergabe');
  const seek = e.range('Wiedergabeposition');
  const vol = e.range('Lautstärke');
  const speed = e.btn('Wiedergabegeschwindigkeit');
  check(!!play && !!seek && !!vol && !!speed, 'Play/Seek/Volume/Speed vorhanden');
  check(seek.value === '10', 'Seek startet bei 10 % (10/100), got ' + seek.value);
  check(e.time().textContent === '00:10 / 01:40', 'Zeit startet bei 00:10 / 01:40, got ' + e.time().textContent);
  check(play.getAttribute('aria-label').includes('Wiedergabe'), 'Play-Button beschriftet');

  play.click();
  check(v.playCalls === 1 && !v.paused, 'Play-Button startet Wiedergabe');
  v.dispatchEvent({ type: 'play' });
  check(e.btn('Pause'), 'Play-Event wechselt Button auf Pause');
  e.btn('Pause').click();
  check(v.pauseCalls === 1 && v.paused, 'Pause-Button pausiert');
  v.dispatchEvent({ type: 'pause' });
  check(e.btn('Wiedergabe'), 'Pause-Event wechselt Button auf Wiedergabe');

  v.currentTime = 30;
  v.dispatchEvent({ type: 'timeupdate' });
  check(seek.value === '30', 'timeupdate setzt Seek-Slider, got ' + seek.value);
  check(e.time().textContent === '00:30 / 01:40', 'timeupdate aktualisiert Zeit, got ' + e.time().textContent);

  seek.value = '50';
  seek.dispatchEvent({ type: 'input' });
  check(v.currentTime === 50, 'Seek-Slider setzt currentTime=50, got ' + v.currentTime);
  seek.dispatchEvent({ type: 'change' });

  vol.value = '50';
  vol.dispatchEvent({ type: 'input' });
  check(near(v.volume, 0.5) && !v.muted, 'Lautstärke-Slider setzt volume=0.5');
  vol.dispatchEvent({ type: 'change' });
  const mute = e.btn('Ton ausschalten');
  check(!!mute, 'Mute-Button vorhanden');
  mute.click();
  check(v.muted === true, 'Mute-Button stummt');
  check(!!e.btn('Ton einschalten'), 'Mute-Button wechselt Beschriftung');
  e.btn('Ton einschalten').click();
  check(v.muted === false, 'Mute-Button hebt Stummschaltung auf');

  speed.click();
  check(v.playbackRate === 1.5 && speed.textContent === '1,5×', 'Speed 1 -> 1,5×');
  speed.click();
  check(v.playbackRate === 2 && speed.textContent === '2×', 'Speed 1,5 -> 2×');
  speed.click();
  check(v.playbackRate === 1 && speed.textContent === '1×', 'Speed 2 -> 1×');

  const pip = e.btn('Bild-in-Bild');
  check(!!pip, 'PiP-Button bei pictureInPictureEnabled + Video vorhanden');
  let toggles = 0;
  e.win.__profoxTogglePip = () => { toggles++; };
  pip.click();
  check(toggles === 1, 'PiP-Button nutzt vorhandenes window.__profoxTogglePip');
}

{
  const e = makeEnv({
    contentType: 'video/mp4',
    pip: false,
    before({ doc }) { doc.body.appendChild(makeMedia(doc, 'video')); },
  });
  check(!e.btn('Bild-in-Bild'), 'ohne pictureInPictureEnabled kein PiP-Button');
}

// 4. Tastatur: Space, ←/→, ↑/↓, M, F – nicht in Eingabefeldern.
{
  const e = makeEnv({
    contentType: 'video/mp4',
    before({ doc }) {
      doc.body.appendChild(makeMedia(doc, 'video', { paused: true, duration: 100, currentTime: 20 }));
      doc.documentElement.requestFullscreen = () => { doc.fullscreenElement = doc.documentElement; return Promise.resolve(); };
    },
  });
  const v = e.doc.querySelectorAll('video')[0];
  const sp = e.key(' ');
  check(v.playCalls === 1 && sp.prevented, 'Leertaste startet Wiedergabe');
  v.paused = false;
  v.dispatchEvent({ type: 'play' });
  e.key(' ');
  check(v.pauseCalls === 1 && v.paused, 'Leertaste pausiert');
  v.dispatchEvent({ type: 'pause' });
  v.currentTime = 20;
  e.key('ArrowRight');
  check(v.currentTime === 25, 'ArrowRight springt +5 s, got ' + v.currentTime);
  e.key('ArrowLeft');
  check(v.currentTime === 20, 'ArrowLeft springt -5 s, got ' + v.currentTime);
  v.volume = 0.5;
  e.key('ArrowUp');
  check(near(v.volume, 0.55), 'ArrowUp erhöht Lautstärke um 0,05, got ' + v.volume);
  e.key('ArrowDown');
  check(near(v.volume, 0.5), 'ArrowDown senkt Lautstärke um 0,05, got ' + v.volume);
  e.key('m');
  check(v.muted === true, 'M schaltet stumm');
  e.key('m');
  check(v.muted === false, 'M hebt Stummschaltung auf');
  e.key('f');
  check(e.doc.fullscreenElement === e.doc.documentElement, 'F aktiviert Vollbild');

  const field = makeNode('input', e.doc);
  e.doc.body.appendChild(field);
  v.paused = true;
  e.key(' ', field);
  check(v.playCalls === 1, 'Leertaste in Eingabefeld startet nicht');
  e.key(' ', e.doc.body, { ctrlKey: true });
  check(v.playCalls === 1, 'Strg+Leertaste bleibt unberührt');
}

// 5. Auto-Hide: nach 2,5 s bei Wiedergabe, immer sichtbar bei Pause/Hover/Fokus.
{
  const e = makeEnv({
    contentType: 'video/mp4',
    before({ doc }) {
      doc.body.appendChild(makeMedia(doc, 'video', { paused: true, duration: 100 }));
    },
  });
  const v = e.doc.querySelectorAll('video')[0];
  const wrap = e.wrap();
  check(wrap.style.opacity === '1', 'Leiste initial sichtbar');
  e.advance(5000);
  check(wrap.style.opacity === '1', 'bei Pause bleibt Leiste sichtbar');

  v.paused = false;
  v.dispatchEvent({ type: 'play' });
  e.advance(2499);
  check(wrap.style.opacity === '1', 'vor 2,5 s noch sichtbar');
  e.advance(1);
  check(wrap.style.opacity === '0', 'nach 2,5 s Inaktivität ausgeblendet');
  e.doc.dispatchEvent({ type: 'mousemove' });
  check(wrap.style.opacity === '1', 'Mausbewegung blendet wieder ein');
  e.wrap().dispatchEvent({ type: 'pointerenter' });
  e.advance(4000);
  check(wrap.style.opacity === '1', 'Hover über Leiste hält sie sichtbar');
  e.wrap().dispatchEvent({ type: 'pointerleave' });
  e.advance(2500);
  check(wrap.style.opacity === '0', 'nach Verlassen wieder ausgeblendet');
  v.paused = true;
  v.dispatchEvent({ type: 'pause' });
  check(wrap.style.opacity === '1', 'Pause blendet Leiste sofort ein');
  e.advance(5000);
  check(wrap.style.opacity === '1', 'Pause bleibt dauerhaft sichtbar');
}

// 6. Hell/Dunkel und Akzent: Theme-Tokens landen im Shadow-Style.
{
  const darkEnv = makeEnv({
    contentType: 'video/mp4',
    before({ doc }) { doc.body.appendChild(makeMedia(doc, 'video')); },
  });
  const darkStyle = darkEnv.host().shadowRoot.children.find((c) => c.tagName === 'STYLE').textContent;
  check(darkStyle.includes('rgba(28,28,30,.99)'), 'dunkles Theme nutzt dunkle Glasfläche');
  check(darkStyle.includes('#60cdff'), 'Standard-Akzent #60cdff');

  const lightEnv = makeEnv({
    contentType: 'video/mp4',
    light: true,
    accent: '#ff8800',
    before({ doc }) { doc.body.appendChild(makeMedia(doc, 'video')); },
  });
  const lightStyle = lightEnv.host().shadowRoot.children.find((c) => c.tagName === 'STYLE').textContent;
  check(lightStyle.includes('rgba(249,249,249,.99)'), 'helles Theme nutzt helle Glasfläche');
  check(lightStyle.includes('#ff8800'), 'window.__profoxAccent überschreibt Akzent');
}

if (failed) {
  console.error(`${failed} von ${passed + failed} Fällen fehlgeschlagen`);
  process.exit(1);
}
console.log(`OK: ${passed} Mediaplayer-Fälle bestanden`);
