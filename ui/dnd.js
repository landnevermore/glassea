// Gemeinsame Pointer-DnD-Engine für Leiste und Startseite.
// Semantik: Rand = einsetzen, Mitte = tauschen. Ghost folgt dem Cursor per Feder.
// Wird über den Platzhalter __DND__ in ui/start.html und ui/chrome.html eingebettet.
let dnd = null;
const dndByType = new Map(); // type -> registrierte Elemente (für FLIP ohne Voll-DOM-Scan)
let hitRaf = 0, hitLast = null;
const DND_REDUCE = matchMedia('(prefers-reduced-motion: reduce)').matches;
const dndLine = document.createElement('div');
dndLine.className = 'dropline';
dndLine.style.display = 'none';

// Ghost-Feder: kurzer Euler-Integrator auf requestAnimationFrame.
let dndSpring = null, dndRaf = 0;
const dndSpringTick = () => {
  const s = dndSpring;
  if (!s) return;
  const dt = 1 / 60;
  s.xv += ((s.tx - s.x) * s.k - s.xv * s.d) * dt;
  s.yv += ((s.ty - s.y) * s.k - s.yv * s.d) * dt;
  s.x += s.xv * dt;
  s.y += s.yv * dt;
  s.el.style.transform = 'translate(' + s.x.toFixed(1) + 'px,' + s.y.toFixed(1) + 'px) scale(1.03) rotate(' +
    Math.max(-5, Math.min(5, s.xv * 0.012)).toFixed(2) + 'deg)';
  dndRaf = requestAnimationFrame(dndSpringTick);
};

/* opt = { type, id, get, set, apply, axis: 'x'|'y', handle?, keys?, commit? } */
function stdDnd(el, opt) {
  const src = opt.handle || el;
  const keys = opt.keys || el;
  // Achse kann fest ('x'/'y') oder eine Funktion sein.
  const axisOf = () => (typeof opt.axis === 'function' ? opt.axis() : opt.axis);
  if (!opt.keys && !el.hasAttribute('tabindex') && !/^(A|BUTTON)$/.test(el.tagName)) el.tabIndex = 0;
  keys.setAttribute('aria-keyshortcuts', axisOf() === 'y' ? 'Alt+ArrowUp Alt+ArrowDown' : 'Alt+ArrowLeft Alt+ArrowRight');
  el.__dnd = { type: opt.type, id: opt.id, get: opt.get, set: opt.set, apply: opt.apply, onSwap: opt.onSwap };
  if (!dndByType.has(opt.type)) dndByType.set(opt.type, new Set());
  dndByType.get(opt.type).add(el);
  src.draggable = false;
  src.style.touchAction = 'none';
  src.addEventListener('dragstart', (ev) => ev.preventDefault());
  const move = (dir) => {
    const order = opt.get().slice();
    const i = order.indexOf(opt.id());
    const j = i + dir;
    if (i < 0 || j < 0 || j >= order.length) return false;
    order.splice(i, 1); order.splice(j, 0, opt.id());
    opt.set(order); opt.commit?.(); opt.apply(order, opt.id()); keys.focus();
    return true;
  };
  // Pfeiltasten: auf dem Griff direkt, sonst mit Alt (der Fokus-Engine gehört die reine Pfeiltaste).
  const plainArrows = !!opt.handle && keys === opt.handle;
  keys.addEventListener('keydown', (ev) => {
    if (ev.target.matches && ev.target.matches('input, textarea, select')) return;
    if (!ev.altKey && !plainArrows) return;
    const back = axisOf() === 'y' ? ev.key === 'ArrowUp' : ev.key === 'ArrowLeft';
    const fwd = axisOf() === 'y' ? ev.key === 'ArrowDown' : ev.key === 'ArrowRight';
    if (!back && !fwd) return;
    ev.preventDefault(); ev.stopPropagation();
    if (move(fwd ? 1 : -1)) {
      el.classList.add('droptarget');
      setTimeout(() => el.classList.remove('droptarget'), 240);
    }
  });

  const onEsc = (e) => {
    if (e.key !== 'Escape' || !dnd) return;
    e.preventDefault(); e.stopPropagation();
    settle(null);
  };
  /* Gemeinsamer Abschluss: Ghost zum Ziel (oder zurück) federn lassen, alles aufräumen. */
  const settle = (to) => {
    const { ghost, src: from, rect, target } = dnd;
    const final = to || rect;
    if (dndRaf) cancelAnimationFrame(dndRaf);
    if (hitRaf) { cancelAnimationFrame(hitRaf); hitRaf = 0; }
    dndSpring = null; dndRaf = 0;
    ghost.style.transition = 'transform .2s cubic-bezier(.2,0,0,1), opacity .2s';
    ghost.style.transform = 'translate(' + (final.left - rect.left) + 'px,' + (final.top - rect.top) + 'px)';
    ghost.style.opacity = '0';
    setTimeout(() => ghost.remove(), 220);
    from.classList.remove('dragging');
    if (target) target.classList.remove('droptarget');
    dndLine.style.display = 'none';
    document.body.style.userSelect = '';
    document.removeEventListener('keydown', onEsc, true);
    dnd = null;
  };
  const start = (e) => {
    const r = el.getBoundingClientRect();
    const ghost = el.cloneNode(true);
    ghost.removeAttribute('id');
    ghost.querySelectorAll('[id]').forEach((n) => n.removeAttribute('id'));
    ghost.querySelectorAll('.secgrip,.dropline').forEach((n) => n.remove());
    Object.assign(ghost.style, { position: 'fixed', left: r.left + 'px', top: r.top + 'px',
      width: r.width + 'px', height: r.height + 'px', margin: '0', zIndex: '2147483645',
      pointerEvents: 'none', transition: 'none', transformOrigin: 'center',
      boxShadow: '0 24px 48px rgba(0,0,0,.45)', borderRadius: getComputedStyle(el).borderRadius });
    ghost.classList.add('dnd-ghost');
    document.body.append(ghost);
    document.body.style.userSelect = 'none';
    el.classList.add('dragging');
    dnd = { type: opt.type, src: el, ghost, dx: e.clientX - r.left, dy: e.clientY - r.top, rect: r,
      target: null, pos: null, scroller: (() => {
        for (let p = el.parentElement; p; p = p.parentElement) {
          const st = getComputedStyle(p);
          if (/(auto|scroll)/.test(st.overflowY) && p.scrollHeight > p.clientHeight + 4) return p;
        }
        return document.scrollingElement || document.documentElement;
      })() };
    if (!DND_REDUCE) {
      if (dndRaf) cancelAnimationFrame(dndRaf);
      dndSpring = { el: ghost, x: 0, y: 0, xv: 0, yv: 0, tx: 0, ty: 0, k: 1000, d: 60 };
      dndRaf = requestAnimationFrame(dndSpringTick);
    }
    document.addEventListener('keydown', onEsc, true);
  };
  const follow = (e) => {
    // Letzte echte Position merken: pointercancel liefert oft geklemmte Koordinaten.
    dnd.px = e.clientX; dnd.py = e.clientY; dnd.sx = e.screenX; dnd.sy = e.screenY;
    const tx = e.clientX - dnd.dx - dnd.rect.left;
    const ty = e.clientY - dnd.dy - dnd.rect.top;
    if (dndSpring) { dndSpring.tx = tx; dndSpring.ty = ty; }
    else dnd.ghost.style.transform = 'translate(' + tx + 'px,' + ty + 'px) scale(1.03)';
    // Zielsuche höchstens einmal pro Frame: elementsFromPoint + Layout sind teuer.
    hitLast = e;
    if (hitRaf) return;
    hitRaf = requestAnimationFrame(() => { hitRaf = 0; if (dnd && hitLast) hitTest(hitLast); });
  };
  const hitTest = (e) => {
    const stack = document.elementsFromPoint(e.clientX, e.clientY);
    let hit = null;
    outer: for (const n of stack) {
      for (let p = n; p; p = p.parentElement) {
        if (p.__dnd && p.__dnd.type === dnd.type && p !== dnd.src) { hit = p; break outer; }
      }
    }
    if (hit !== dnd.target) {
      if (dnd.target) dnd.target.classList.remove('droptarget');
      dnd.target = hit; dnd.pos = null;
      dndLine.style.display = 'none';
      if (hit) hit.append(dndLine);
    }
    // Auto-Scroll nahe dem Rand des Scroll-Containers (nicht des Fensters).
    const edge = 60, max = 14;
    const sc = dnd.scroller;
    const sr = sc.getBoundingClientRect();
    const scTop = sc === document.scrollingElement || sc === document.documentElement ? 0 : sr.top;
    const scBot = sc === document.scrollingElement || sc === document.documentElement ? innerHeight : sr.bottom;
    if (e.clientY < scTop + edge) sc.scrollTop -= (scTop + edge - e.clientY) / edge * max;
    else if (e.clientY > scBot - edge) sc.scrollTop += (e.clientY - (scBot - edge)) / edge * max;
    if (!hit) return;
    const r = hit.getBoundingClientRect();
    const axis = axisOf();
    const p = axis === 'y' ? (e.clientY - r.top) / r.height : (e.clientX - r.left) / r.width;
    dnd.pos = p < 0.3 ? 'before' : p > 0.7 ? 'after' : 'swap';
    dndLine.className = 'dropline' + (axis === 'y' ? ' h' : '');
    dndLine.style.display = dnd.pos === 'swap' ? 'none' : 'block';
    // Alle vier Kanten zurücksetzen: beim Achsenwechsel bleiben sonst alte Inline-Werte stehen.
    dndLine.style.left = dndLine.style.right = dndLine.style.top = dndLine.style.bottom = '';
    if (axis === 'y') {
      dndLine.style.top = dnd.pos === 'before' ? '0' : 'auto';
      dndLine.style.bottom = dnd.pos === 'after' ? '0' : 'auto';
    } else {
      dndLine.style.left = dnd.pos === 'before' ? '0' : 'auto';
      dndLine.style.right = dnd.pos === 'after' ? '0' : 'auto';
    }
    hit.classList.toggle('droptarget', dnd.pos === 'swap');
  };
  const finish = () => {
    const { target, pos, src: from } = dnd;
    if (target && pos) {
      const to = target.__dnd;
      const order = to.get().slice();
      const srcId = from.__dnd.id(), targetId = to.id();
      const i = order.indexOf(srcId), j = order.indexOf(targetId);
      if (i >= 0 && j >= 0 && srcId !== targetId) {
        if (pos === 'swap' && to.onSwap) { to.onSwap(srcId, targetId); }
        else if (pos === 'swap') { order[i] = targetId; order[j] = srcId; }
        else { order.splice(i, 1); order.splice(order.indexOf(targetId) + (pos === 'after' ? 1 : 0), 0, srcId); }
        if (!(pos === 'swap' && to.onSwap)) {
        // FLIP: Positionen vor dem Umsortieren merken, danach weich nachziehen.
        const els = DND_REDUCE ? [] : [...(dndByType.get(dnd.type) || [])].filter((n) => n.isConnected);
        const before = new Map(els.map((n) => [n, n.getBoundingClientRect()]));
        to.set(order); to.commit?.(); to.apply(order, srcId);
        for (const n of els) {
          const a = before.get(n), b = n.getBoundingClientRect();
          const dx = a.left - b.left, dy = a.top - b.top;
          if ((!dx && !dy) || !b.width) continue;
          n.style.transition = 'none';
          n.style.transform = 'translate(' + dx + 'px,' + dy + 'px)';
          requestAnimationFrame(() => {
            n.style.transition = 'transform .22s cubic-bezier(.2,0,0,1)';
            n.style.transform = '';
            setTimeout(() => { n.style.transition = ''; }, 240);
          });
        }
        }
      }
    }
    settle(from.getBoundingClientRect());
  };

  src.addEventListener('pointerdown', (ev) => {
    if (ev.button !== 0 || ev.altKey) return;
    if (ev.target !== src && ev.target.closest && ev.target.closest('button')) return;
    const sx = ev.clientX, sy = ev.clientY, pid = ev.pointerId;
    const onMove = (e) => {
      if (e.pointerId !== pid) return;
      if (!dnd && Math.hypot(e.clientX - sx, e.clientY - sy) < 4) return;
      if (!dnd) start(e); else follow(e);
      e.preventDefault();
    };
    const onUp = (e) => {
      if (e.pointerId !== pid) return;
      src.removeEventListener('pointermove', onMove);
      src.removeEventListener('pointerup', onUp);
      src.removeEventListener('pointercancel', onCancel);
      if (!dnd) return;
      // Außerhalb der Leisten-Webview losgelassen: Tab in ein anderes Fenster ziehen.
      // Rust entscheidet per WindowFromPoint zwischen Merge (über Glassea-Fenster)
      // und Tear-off (neues Fenster). Webviews lassen sich nicht umhängen.
      const cx = dnd.px ?? e.clientX, cy = dnd.py ?? e.clientY;
      const outside = cx < 0 || cy < 0 || cx > innerWidth || cy > innerHeight;
      if (dnd.type === 'tab' && outside) {
        const id = dnd.src.__dnd && dnd.src.__dnd.id();
        const sx = dnd.sx ?? e.screenX, sy = dnd.sy ?? e.screenY;
        // screenX/Y sind CSS-px; Rust rechnet auf physische Pixel um.
        if (id != null && window.ipc) window.ipc.postMessage('tabtear ' + id + ' ' + Math.round(sx) + ' ' + Math.round(sy));
        settle(dnd.src.getBoundingClientRect());
      } else {
        finish();
      }
      // Nach einem Drag den folgenden Klick schlucken (sonst aktiviert/öffnet das Element).
      const swallow = (c) => { c.stopPropagation(); c.preventDefault(); };
      document.addEventListener('click', swallow, { capture: true, once: true });
      setTimeout(() => document.removeEventListener('click', swallow, true), 300);
    };
    // Abbruch (Fokusverlust, App-Wechsel): außerhalb des Fensters zählt es als Tear-off.
    const onCancel = (e) => {
      if (e.pointerId !== pid) return;
      src.removeEventListener('pointermove', onMove);
      src.removeEventListener('pointerup', onUp);
      src.removeEventListener('pointercancel', onCancel);
      if (!dnd) return;
      const cx = dnd.px ?? e.clientX, cy = dnd.py ?? e.clientY;
      const outside = cx < 0 || cy < 0 || cx > innerWidth || cy > innerHeight;
      if (dnd.type === 'tab' && outside) {
        const id = dnd.src.__dnd && dnd.src.__dnd.id();
        const sx = dnd.sx ?? e.screenX, sy = dnd.sy ?? e.screenY;
        if (id != null && window.ipc) window.ipc.postMessage('tabtear ' + id + ' ' + Math.round(sx) + ' ' + Math.round(sy));
      }
      settle(dnd.src.getBoundingClientRect());
    };
    src.setPointerCapture?.(pid);
    src.addEventListener('pointermove', onMove);
    src.addEventListener('pointerup', onUp);
    src.addEventListener('pointercancel', onCancel);
  });
  return move;
}
