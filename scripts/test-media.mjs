// Testet den Media-/PiP-Block aus CONTENT_JS (src/main.rs) in Node mit minimalen DOM-Mocks.
// Aufruf: node scripts/test-media.mjs
import fs from 'node:fs';
import path from 'node:path';
import vm from 'node:vm';
import { fileURLToPath } from 'node:url';

const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..');
const src = fs.readFileSync(path.join(root, 'src', 'main.rs'), 'utf8');
const start = src.indexOf('// Medien: größtes sichtbares');
const end = src.indexOf('// Maus-Gesten (Rechtsklick-Ziehen)', start);
if (start < 0 || end < 0) {
  console.error('Media-/PiP-Block nicht in src/main.rs gefunden');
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
const tick = () => new Promise((resolve) => setTimeout(resolve, 0));

const makeEl = (tag, w, h, opts = {}) => ({
  tagName: tag.toUpperCase(),
  paused: opts.paused !== undefined ? opts.paused : true,
  ended: false,
  readyState: 4,
  duration: opts.duration !== undefined ? opts.duration : 60,
  currentTime: opts.currentTime || 0,
  width: w,
  height: h,
  plays: 0,
  pauses: 0,
  pipCalls: 0,
  canPip: !!opts.canPip,
  playError: opts.playError || '',
  deferPip: !!opts.deferPip,
  pipResolve: null,
  getBoundingClientRect() { return { width: this.width, height: this.height }; },
  play() {
    this.plays++;
    if (this.playError) return Promise.reject(new Error(this.playError));
    this.paused = false;
    return Promise.resolve();
  },
  pause() { this.pauses++; this.paused = true; },
  requestPictureInPicture() {
    this.pipCalls++;
    if (!this.canPip) return Promise.reject(new Error('nicht erlaubt'));
    if (this.deferPip) return new Promise((resolve) => { this.pipResolve = resolve; });
    return Promise.resolve();
  },
});

const env = () => {
  const videos = [];
  const audios = [];
  const doc = {
    pictureInPictureEnabled: true,
    pictureInPictureElement: null,
    exitCalls: 0,
    exitReject: false,
    querySelectorAll(sel) {
      if (sel === 'video') return videos.slice();
      return videos.concat(audios);
    },
    exitPictureInPicture() {
      doc.exitCalls++;
      doc.pictureInPictureElement = null;
      if (doc.exitReject) return Promise.reject(new Error('exit kaputt'));
      return Promise.resolve();
    },
  };
  const toasts = [];
  let keydown = null;
  const win = {
    addEventListener(type, fn) { if (type === 'keydown') keydown = fn; },
    __profoxToast(kind, title, text) { toasts.push({ kind, title, text }); },
  };
  const ctx = vm.createContext({ window: win, document: doc });
  vm.runInContext(js, ctx);
  const key = (k) => {
    const ev = {
      key: k,
      prevented: false,
      stopped: false,
      preventDefault() { this.prevented = true; },
      stopImmediatePropagation() { this.stopped = true; },
    };
    if (keydown) keydown(ev);
    return ev;
  };
  return { doc, videos, audios, toasts, win, key };
};

// 1. Größtes sichtbares <video>/<audio>; bei PiP größtes laufendes <video>.
{
  const e = env();
  const small = makeEl('video', 320, 180);
  const big = makeEl('video', 1280, 720);
  const audio = makeEl('audio', 0, 0, { paused: false });
  e.videos.push(small, big);
  e.audios.push(audio);
  check(e.win.__profoxLargestMedia(false) === big, 'großes Video gewinnt gegen kleines Video/Audio');
  check(e.win.__profoxLargestMedia(true) === big, 'PiP-Kandidat: größtes Video');
  small.paused = false;
  check(e.win.__profoxLargestMedia(true) === small, 'PiP bevorzugt laufendes Video');
  small.paused = true;
  big.paused = false;
  check(e.win.__profoxLargestMedia(true) === big, 'größtes laufendes Video gewinnt');
  e.videos.length = 0;
  check(e.win.__profoxLargestMedia(false) === audio, 'nur Audio -> Audio');
  check(e.win.__profoxLargestMedia(true) === null, 'ohne Video -> null');
}

// 2. Media-Tasten: Play/Pause, Stop, ±10 s, Clamping, OSD-Toasts, unbekannte Keys unberührt.
{
  const e = env();
  const v = makeEl('video', 640, 360, { paused: true, duration: 100, currentTime: 5 });
  e.videos.push(v);
  const ev = e.key('MediaPlayPause');
  check(v.plays === 1 && !v.paused, 'MediaPlayPause startet pausiertes Video');
  check(ev.prevented && ev.stopped, 'Media-Taste wird abgefangen');
  await tick();
  check(e.toasts.length === 1 && e.toasts[0].text === 'Wiedergabe', 'MediaPlayPause zeigt OSD "Wiedergabe"');
  e.key('MediaPlayPause');
  check(v.pauses === 1 && v.paused, 'MediaPlayPause pausiert laufendes Video');
  check(e.toasts[e.toasts.length - 1].text === 'Pause', 'MediaPlayPause zeigt OSD "Pause"');
  e.key('MediaTrackNext');
  check(v.currentTime === 15, 'MediaTrackNext = +10s, got ' + v.currentTime);
  check(e.toasts[e.toasts.length - 1].text === '+10 s', 'MediaTrackNext zeigt OSD "+10 s"');
  v.currentTime = 95;
  e.key('MediaTrackNext');
  check(v.currentTime === 100, 'MediaTrackNext klemmt auf duration');
  v.currentTime = 3;
  e.key('MediaTrackPrevious');
  check(v.currentTime === 0, 'MediaTrackPrevious klemmt auf 0');
  check(e.toasts[e.toasts.length - 1].text === '-10 s', 'MediaTrackPrevious zeigt OSD "-10 s"');
  v.currentTime = 40;
  e.key('MediaStop');
  check(v.paused && v.currentTime === 0, 'MediaStop pausiert und setzt auf 0');
  check(e.toasts[e.toasts.length - 1].text === 'Gestoppt', 'MediaStop zeigt OSD "Gestoppt"');

  // Play-Fehler wird als Fehler-Toast gemeldet, nicht verschluckt.
  const err = env();
  const blockedVideo = makeEl('video', 400, 200, { paused: true, playError: 'autoplay gesperrt' });
  err.videos.push(blockedVideo);
  err.key('MediaPlayPause');
  await tick();
  const last = err.toasts[err.toasts.length - 1];
  check(last && last.kind === 'error' && last.text.includes('autoplay gesperrt'),
    'Play-Fehler erscheint als Fehler-Toast');

  // Ohne Media-Element bleibt das Event unberührt.
  e.videos.length = 0;
  const none = e.key('MediaPlayPause');
  check(!none.prevented && !none.stopped, 'ohne Media-Element bleibt Event unberührt');
  const other = e.key('a');
  check(!other.prevented, 'normale Taste bleibt unberührt');
}

// 3. Bild-in-Bild: erst prüfen, dann größtes laufendes Video toggeln; pending-Guard.
{
  const e = env();
  const v = makeEl('video', 800, 450, { paused: false, canPip: true });
  e.videos.push(v);
  e.doc.pictureInPictureEnabled = false;
  e.win.__profoxTogglePip();
  check(v.pipCalls === 0, 'ohne pictureInPictureEnabled kein requestPictureInPicture');
  check(e.toasts.length === 1 && e.toasts[0].kind === 'info' &&
    e.toasts[0].text.includes('nicht unterstützt'), 'ohne PiP-Support Info-Toast');

  e.doc.pictureInPictureEnabled = true;
  e.toasts.length = 0;
  v.deferPip = true;
  e.win.__profoxTogglePip();
  e.win.__profoxTogglePip();
  check(v.pipCalls === 1, 'pending-Guard verhindert Doppelaufruf');
  v.pipResolve();
  await tick();
  check(e.toasts.length === 0, 'Erfolg ohne Toast');

  e.doc.pictureInPictureElement = v;
  e.win.__profoxTogglePip();
  await tick();
  check(e.doc.exitCalls === 1, 'aktives PiP wird per exitPictureInPicture beendet');

  const e2 = env();
  e2.doc.pictureInPictureEnabled = true;
  e2.win.__profoxTogglePip();
  check(e2.toasts.length === 1 && e2.toasts[0].text.includes('Kein Video'), 'ohne Video Info-Toast');

  const e3 = env();
  const bad = makeEl('video', 320, 180, { paused: true, canPip: false });
  e3.videos.push(bad);
  e3.win.__profoxTogglePip();
  await tick();
  check(e3.toasts.some((t) => t.kind === 'error' && t.text.includes('nicht erlaubt')),
    'requestPictureInPicture-Fehler erscheint als Fehler-Toast');
}

if (failed) {
  console.error(`${failed} von ${passed + failed} Fällen fehlgeschlagen`);
  process.exit(1);
}
console.log(`OK: ${passed} Media-/PiP-Fälle bestanden`);
