'use strict';
// Control icons, 12x12, one SVG path each
const ICON = {
mic:'....####....|....####....|....####....|....####....|.##.####.##.|.##.####.##.|.##.####.##.|.##..##..##.|..##....##..|...######...|.....##.....|...######...',
micoff:'#...####....|##..####....|.##.####....|..##.###....|.#.##.##.##.|.##.##.#.##.|.##.###...#.|.##..###....|..##..###...|...###.###..|.....#..###.|...######.##',
stop:'............|.##########.|.##########.|.##########.|.##########.|.##########.|.##########.|.##########.|.##########.|.##########.|.##########.|............',
play:'............|..##........|..####......|..######....|..########..|..#########.|..#########.|..########..|..######....|..####......|..##........|............',
edit:'............|..###.......|####.#######|####.#######|..###.......|............|.......###..|#######.####|#######.####|.......###..|............|............',
eye:'............|............|....####....|..########..|.###.##.###.|###..##..###|###..##..###|.###....###.|..########..|....####....|............|............',
eyeoff:'##..........|.##.........|..#######...|..########..|.######.###.|###.###..###|###..###.###|.###..#####.|..#######...|...#######..|.........##.|..........##',
close:'............|.##......##.|.###....###.|..###..###..|...######...|....####....|....####....|...######...|..###..###..|.###....###.|.##......##.|............',
plus:'............|.....##.....|.....##.....|.....##.....|.....##.....|.##########.|.##########.|.....##.....|.....##.....|.....##.....|.....##.....|............',
};
// Default sound pictures, original pixel drawings. Left half only: the right half is mirrored
const ART = [
  ['Furin', '.......s|.....www|...wwsss|..wwssss|..wsssss|..wssssr|..wsssrr|..wssssr|...wssss|..wwww.w|.......w|......ww|......rr|......ww|......ww|......rr'],
  ['Torii', 'w.......|wwwwwwww|.rrrrrrr|...rr..s|...rr..s|..rrrrrr|...rr...|...rr...|...rr...|...rr...|...rr...|...rr...|...rr...|...rr...|..ssss..|........'],
  ['Fuji', '......rr|.....rrr|.....rrr|......rr|........|.......w|......ww|.....www|....wwww|....wsww|...sssws|..ssssss|.sssssss|ssssssss|........|ww.ww.ww'],
  ['Lantern', '.......s|.....sss|...wwwww|..rrrrrr|.rrrrrrr|.wwwwwww|rrrrrrww|rrrrrrww|wwwwwwww|rrrrrrww|.rrrrrww|.wwwwwww|..rrrrrr|...wwwww|.......r|.......r'],
  ['Onigiri', '.......w|......ww|.....www|....wwww|....wwww|...wwwww|...wwdww|..wwwdww|..wwwwww|.wwrwwwd|.wwwwddd|.wwwwddd|wwwwwddd|wwwwwddd|.wwwwddd|........'],
  ['Daruma', '.....rrr|...rrrrr|..rrrrrr|.rrrwwww|.rrwwwww|rrwwwddw|rrwwwddw|rrwwwwww|rrwwwwwr|rrrwwwww|rrrrrwww|rrrrrrrr|.rrwrrrw|.rrrwwwr|..rrrrrr|....rrrr'],
  ['Neko', '........|.w......|.ww.....|.wrw....|.wrwwwww|.wwwwwww|wwwwwwww|wwwddwww|wwwddwww|wwwwwwwr|ssswwwwd|wwwwwwdw|ssswwwww|.wwwwwww|..rrrrrr|....rrrw'],
  ['Taiko', '........|....rrrr|..rrwwww|.rrwwwww|.rwwwwww|rrwwwwww|rwwwwwrr|rwwwwrrr|rwwwwrrr|rwwwwwrr|rrwwwwww|.rwwwwww|.rrwwwww|..rrwwww|.ss.rrrr|sss.....'],
  ['Sakura', '.......w|.....www|....wwww|....wwww|.ww.wwww|wwwwwwww|wwwwwwwr|wwwwwwrr|.wwwwwwr|...wwwww|..wwwwww|..wwwwww|..wwwww.|...www..|........|........'],
  ['Teru', '.......s|.......s|.....www|....wwww|...wwwww|...wwdww|...wwdww|...rwwww|....wwww|....rrrr|...wwrrr|...wwwww|..wwwwww|..wwwwww|.wwwwwww|.ww.ww.w'],
  ['Kinoko', '.....rrr|...rrrrr|..rrwwrr|.rrrwwrr|.rrrrrrr|rrrrrrrr|rwwrrrrw|rwwrrrrw|rrrrrrrr|.sssssss|....wwww|....wdww|....wdww|....wwww|....wwww|.....www'],
  ['Oni', '.w......|.ww.....|.sw.....|..swrrrr|..rrrrrr|.rrrrrrr|.rdddrrr|.rrwddrr|.rrwwrrr|rrrrrrrd|rrrrrrrr|.rrddddd|.rrdwddd|.rrwwddd|..rrrrrr|....rrrr'],
];
const TONE = { w: 'var(--washi)', s: 'var(--mid)', r: 'var(--shu)', d: 'var(--ai)' };
const BELL = '.....k.....|...ttttt...|..twwaaat..|.twwaaaaat.|.twaaaaaat.|.taaarraat.|.taarrrrat.|..taaraat..|..ttt.ttt..|.....k.....|....kkk....|....rrr....|....kkk....|....kkk....|....rrr....|....kkk....'.split('|');
const NS = 'http://www.w3.org/2000/svg';
const $ = s => document.querySelector(s);
/** Element builder. Text always goes through textContent, so a scene name can never inject HTML. */
function el(tag, attr = {}, ...kids) {
  const e = document.createElement(tag);
  for (const [k, v] of Object.entries(attr)) {
    if (k.startsWith('on')) e.addEventListener(k.slice(2), v);
    else if (k === 'class') e.className = v;
    else if (v === true) e.setAttribute(k, '');
    else if (v !== false && v != null) e.setAttribute(k, v);
  }
  e.append(...kids.filter(k => k != null && k !== false));
  return e;
}
function svg(w, h, cls, layers) {
  const s = document.createElementNS(NS, 'svg');
  s.setAttribute('viewBox', `0 0 ${w} ${h}`); s.setAttribute('class', cls); s.setAttribute('aria-hidden', 'true'); s.setAttribute('shape-rendering', 'crispEdges');
  for (const [fill, d] of layers) { const p = document.createElementNS(NS, 'path'); p.style.fill = fill; p.setAttribute('d', d); s.append(p); }
  return s;
}
const runs = (rows, c) => rows.map((r, y) => [...r.matchAll(new RegExp(c + '+', 'g'))].map(m => `M${m.index} ${y}h${m[0].length}v1h-${m[0].length}z`).join('')).join('');
const icon = n => svg(12, 12, 'i', [['currentColor', runs(ICON[n].split('|'), '#')]]);
function art(i) {
  const rows = ART[i % ART.length][1].split('|').map(r => r + [...r].reverse().join(''));
  return svg(16, 16, 'art', Object.entries(TONE).map(([c, f]) => [f, runs(rows, c)]));
}
function bell(cls = '') {
  const s = svg(11, 16, cls, []), t = { k: TONE.w, t: TONE.w, w: TONE.w, a: TONE.s, r: TONE.r }; let n = 0;
  BELL.forEach((r, y) => [...r].forEach((c, x) => {
    if (c === '.') return;
    const q = document.createElementNS(NS, 'rect');
    for (const [k, v] of [['x', x], ['y', y], ['width', 1], ['height', 1]]) q.setAttribute(k, v);
    q.style.fill = t[c]; q.style.setProperty('--n', n++); s.append(q);
  }));
  return s;
}
/** Three linked blocks: phone, laptop, OBS. */
function links(up) {
  const s = svg(46, 14, 'links', []);
  up.forEach((ok, i) => {
    const g = document.createElementNS(NS, 'g'), p = document.createElementNS(NS, 'path'), x = i * 17;
    p.setAttribute('d', `M${x} 1h12v12h-12z` + (ok ? '' : `M${x + 3} 4v6h6v-6z`) + (i < 2 ? `M${x + 13} 6h3v2h-3z` : ''));
    p.setAttribute('fill-rule', 'evenodd'); p.setAttribute('class', ok ? 'up' : 'down'); g.append(p); s.append(g);
  });
  return s;
}
document.querySelectorAll('[data-i]').forEach(e => e.prepend(icon(e.dataset.i)));
document.querySelectorAll('[data-bell]').forEach(e => e.prepend(bell()));
document.querySelectorAll('dialog').forEach(d => { d.addEventListener('click', e => { if (e.target === d) { const r = d.getBoundingClientRect(); if (e.clientX < r.left || e.clientX > r.right || e.clientY < r.top || e.clientY > r.bottom) d.close(); } }); d.querySelector('.x')?.addEventListener('click', () => d.close()); });

let toastT;
function toast(t) { const k = $('#toast'), top = document.querySelector('dialog[open]') ?? document.body; if (k.parentNode !== top) top.append(k); k.textContent = t; void k.offsetWidth; k.classList.add('show'); clearTimeout(toastT); toastT = setTimeout(() => k.classList.remove('show'), 3000); }

/** Ruler slider. `to`/`from` map the real value to 0..1 and back. */
function ruler({ label, hint, text, to = x => x, from = x => x, rev, bare, on }) {
  const inp = el('input', { type: 'range', min: 0, max: 1, step: .005, 'aria-label': label });
  const val = el('span', { class: 'val px' }), bar = el('div', { class: 'bar' + (rev ? ' rev' : '') }, el('span', { class: 'pin' }), inp);
  const e = el('div', { class: 'ruler' }, !bare && el('div', { class: 'top' }, el('span', {}, label, hint && el('small', {}, ' ' + hint)), val), bar);
  let drag = false, v = null, t = 0, wait = 0;
  const show = x => { v = x; bar.style.setProperty('--p', to(x)); val.textContent = text(x); inp.setAttribute('aria-valuetext', text(x)); };
  const send = () => { wait = 0; t = Date.now(); on(v); };
  inp.addEventListener('input', () => { show(from(+inp.value)); if (!wait) wait = setTimeout(send, Math.max(0, 40 - Date.now() + t)); });
  inp.addEventListener('pointerdown', () => drag = true);
  for (const k of ['pointerup', 'pointercancel', 'change']) inp.addEventListener(k, () => setTimeout(() => drag = false, 250));
  e.set = x => { if (!drag && x !== v) { inp.value = to(x); show(x); } };
  return e;
}
const percent = v => Math.round(v * 100) + '%';

/** Keyed list: elements that already exist are kept, never rebuilt. */
function list(box, items, key, make, update) {
  const m = box._m ??= new Map(), seen = new Set(); let at = 0;
  items.forEach((it, i) => {
    const k = key(it); seen.add(k);
    let e = m.get(k); if (!e) m.set(k, e = make(it));
    update(e, it, i);
    if (box.children[at] !== e) box.insertBefore(e, box.children[at] || null);
    at++;
  });
  for (const [k, e] of m) if (!seen.has(k)) { e.remove(); m.delete(k); }
}
const shots = new Map();
const makeScene = tap => el('button', { class: 'tile scene', onclick: e => tap(e.currentTarget._s, e.currentTarget) }, el('span', { class: 'face' }, el('span', { class: 'view' }, el('span', { class: 'no px' }), el('img', { alt: '', hidden: true, draggable: 'false' })), el('span', { class: 'name' }, el('span'))));
function fillScene(e, s, S, i) {
  e._s = s; if (i != null) e._i = i;
  const on = S.cur === s.n; e.classList.toggle('on', on); if (on) e.classList.remove('wait'); e.setAttribute('aria-pressed', on);
  const n = e.querySelector('.name span'); if (n.textContent !== s.n) n.textContent = s.n;
  e.querySelector('.no').textContent = e._i + 1;
  const g = shots.get(s.n), im = e.querySelector('img'); if (g && im.src !== g) im.src = g; im.hidden = !g;
}
const makePad = tap => el('button', { class: 'tile pad', onclick: e => tap(e.currentTarget._s) }, el('span', { class: 'face' }, el('span', { class: 'view' }), el('span', { class: 'name' }, el('span'), el('i', { class: 'run' }))));
function picture(s) { return s.art ? el('img', { src: '/art/' + s.art, alt: '', draggable: 'false', decoding: 'async' }) : art(s.icon); }
function fillPad(e, s) {
  e._s = s; e.classList.toggle('broken', s.broken);
  const k = s.art || s.icon; if (e._k !== k) { e._k = k; e.querySelector('.view').replaceChildren(picture(s)); }
  e.querySelector('.name span').textContent = s.name;
}
function progress(box, v) {
  const on = new Map(v);
  for (const c of box._m?.values() ?? []) { const e = c.matches('.pad') ? c : c.querySelector('.pad'); if (!e) continue; const p = on.get(e._s?.id); e.classList.toggle('on', p != null); e.querySelector('.run').style.transform = `scaleX(${p != null && e._s.dur ? Math.round(p / e._s.dur * 24) / 24 : 0})`; }
}

const WHY = {
  closed: ["OBS isn't connected", ['Open OBS on the laptop.', 'First time only: in OBS choose Tools, WebSocket Server Settings, tick Enable WebSocket server, then OK.']],
  disabled: ["OBS isn't connected", ['In OBS choose Tools, then WebSocket Server Settings.', 'Tick Enable WebSocket server, then OK. You only do this once.']],
  auth: ['OBS password is wrong', ['In OBS choose Tools, WebSocket Server Settings, Show Connect Info.', 'Copy the Server Password into Kazobi on the laptop.']],
  version: ['OBS is too old', ['Update OBS to version 28 or newer.']],
};
function node(state, title, text, extra) { return el('div', { class: 'node ' + state }, el('span', { class: 'dot' }), el('div', {}, el('b', {}, title), text && el('p', {}, text), ...(Array.isArray(extra) ? extra : extra ? [extra] : []))); }
const steps = l => el('ol', {}, ...l.map(x => el('li', {}, x)));

/** A socket that always tries to recover by itself. */
function link(path, { open, message, lost }) {
  let ws, tries = 0, last = 0, t, off = false;
  const go = () => {
    clearTimeout(t); if (off) return;
    const me = ws = new WebSocket(`ws://${location.host}${path}`); last = Date.now();
    me.onopen = () => open(me);
    me.onmessage = e => { if (me !== ws) return; last = Date.now(); const m = JSON.parse(e.data); if (m.t === 'p') return me.send(e.data); tries = 0; message(m); };
    me.onclose = () => { if (me !== ws) return; lost(); t = setTimeout(go, Math.min(3000, 300 * 1.7 ** tries++)); };
  };
  const again = () => { const o = ws; ws = null; if (o) { o.onclose = null; o.close(); } off = false; tries = 0; go(); };
  setInterval(() => { if (!off && ws && Date.now() - last > 7000 && !document.hidden) { lost(); again(); } }, 1000);
  const api = { send: m => { if (ws?.readyState !== 1) return false; ws.send(JSON.stringify(m)); return true; }, again, stop: () => { off = true; clearTimeout(t); } };
  document.addEventListener('visibilitychange', () => { if (document.hidden) return api.send({ t: 'vis', v: false }); if (!off && (ws?.readyState !== 1 || Date.now() - last > 4000)) again(); else api.send({ t: 'vis', v: true }); });
  addEventListener('online', () => { if (!off) again(); });
  go(); return api;
}

/** Refresh button: reconnect everything, then say what happened. */
function refresher(net, isUp, done) {
  const b = $('#refresh'); let from = 0, seen = false, t;
  const end = () => { clearTimeout(t); from = 0; document.body.classList.remove('checking'); b.disabled = false; b.textContent = 'Refresh connection'; done(); toast(isUp() ? 'Everything is connected' : 'Still not connected'); };
  b.addEventListener('click', () => { from = Date.now(); seen = false; b.disabled = true; b.textContent = 'Checking...'; document.body.classList.add('checking'); net.again(); t = setTimeout(end, 6000); });
  return () => { if (!from) return; if (!seen) { seen = true; net.send({ t: 'refresh' }); setTimeout(() => { if (from) isUp() ? end() : (clearTimeout(t), t = setTimeout(end, 1800)); }, 900); } };
}
