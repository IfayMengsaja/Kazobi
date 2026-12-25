'use strict';
let S = null, up = false, sel = null, busy = 0, first = true;
const send = m => { if (!net.send(m)) toast('Kazobi is closed. Open Kazobi.exe again.'); };
const net = link('/admin', {
  open: () => { up = true; if (!document.hidden) setTimeout(() => net.send({ t: 'vis', v: true }), 50); },
  lost: () => { up = false; if (S) paintLink(); },
  message: m => {
    if (m.t === 'state') { if (S && S.ver !== m.ver) return location.reload(); const o = S; S = m; up = true; if (o) for (const d of S.devices) if (d.on && !o.devices.find(x => x.id === d.id)?.on) toast(`${d.name} connected`); paint(); check(); }
    else if (m.t === 'th') { shots.set(m.n, m.i); const e = $('#scenes')._m?.get(m.n); if (e) fillScene(e.firstChild, e.firstChild._s, S); }
    else if (m.t === 'ack' || m.t === 'ms') { const d = S?.devices.find(x => x.id === m.d); if (d) { if (m.t === 'ms') d.ms = m.v; else d.synced = m.rev >= S.rev; paintSync(); if ($('#conn').open) paintChain(); } }
    else if (m.t === 'mv') meter(m.v);
    else if (m.t === 'pl') progress($('#pads'), m.v);
    else if (m.t === 'err') toast(m.m);
  },
});
const phones = () => S.devices.filter(d => d.on);
const check = refresher(net, () => up && S?.obs === 'ok', () => paintLink());

// ---- Connection
function paintLink() { $('#linkicon').replaceChildren(links([up && phones().length > 0, up, up && S.obs === 'ok'])); if ($('#conn').open) paintChain(); }
function paintChain() {
  const on = phones(), box = $('#chain'); if (box.contains(document.activeElement) && document.activeElement.tagName === 'INPUT') return;
  const n = S.scenes.filter(s => !s.hidden).length;
  const rows = el('div', { class: 'phones' }, ...S.devices.map(d => el('div', {}, el('span', { class: d.on ? '' : 'soft' }, d.on ? `${d.name}, ${[d.ms != null && d.ms + ' ms', S.obs === 'ok' && (d.synced ? `${n} scenes in sync` : 'syncing')].filter(Boolean).join(', ')}` : `${d.name}, not connected`), el('button', { 'aria-label': 'Remove ' + d.name, onclick: () => send({ t: 'rmdev', id: d.id }) }, 'Remove'))));
  let fix = null;
  if (S.obs === 'auth') { const i = el('input', { class: 'field', type: 'password', 'aria-label': 'OBS Server Password', placeholder: 'Server Password', autocomplete: 'off' }); fix = el('form', { class: 'row', style: 'margin-top:10px', onsubmit: e => { e.preventDefault(); i.blur(); send({ t: 'obs', pass: i.value }); } }, i, el('button', { class: 'btn' }, 'Connect')); }
  const auto = S.manual && S.obs !== 'ok' && el('button', { class: 'btn', style: 'margin-top:10px', onclick: () => send({ t: 'obs', pass: null }) }, 'Use the password saved in OBS');
  box.replaceChildren(
    node(on.length ? '' : 'idle', on.length === 1 ? '1 phone' : on.length ? `${on.length} phones` : 'No phone connected', S.devices.length ? null : 'Scan the QR code to add one.', S.devices.length ? rows : null),
    !up ? node('down', S.host, 'Kazobi is closed. Open Kazobi.exe again.') : node(S.ip ? '' : 'down', S.host, S.ip ? `This laptop, ${S.ip}` : 'No network. Connect to Wi-Fi first.'),
    S.obs === 'ok' ? node('', 'OBS', `Connected, version ${S.obs_ver}`) : node('down', WHY[S.obs][0], null, [steps(WHY[S.obs][1]), fix, auto].filter(Boolean)));
}
function choose(s, o, v) { const k = JSON.stringify(o); if (s._k !== k) { s._k = k; s.replaceChildren(...o.map(([a, b]) => el('option', { value: a }, b))); } if (document.activeElement !== s) s.value = v ?? ''; }
function paintConn() {
  paintLink();
  $('#url').textContent = S.url ?? 'No network'; $('#pinbig').textContent = S.pin.slice(0, 3) + ' ' + S.pin.slice(3);
  const q = $('#qr'); if (S.qr && q._d !== S.qr.d) { const { w, d } = S.qr; q._d = d; q.setAttribute('viewBox', `-3 -3 ${w + 6} ${w + 6}`); q.setAttribute('shape-rendering', 'crispEdges'); const p = document.createElementNS(NS, 'path'); p.style.fill = 'var(--ai)'; p.setAttribute('d', runs(d.match(new RegExp(`.{${w}}`, 'g')), '1')); q.replaceChildren(p); }
  choose($('#out'), [['', 'Windows default'], ...S.audio.devices.map(d => [d, d])], S.out ?? '');
  choose($('#micsel'), S.mics.map(m => [m, m]), S.mic?.n); choose($('#addr'), S.addrs.map(a => [a[0], `${a[1]}, ${a[0]}`]), S.ip);
  for (const [id, show] of [['micsel', S.mics.length > 1], ['addr', S.addrs.length > 1]]) $('#' + id).hidden = $(`label[for=${id}]`).hidden = !show;
}
const openConn = () => { if (!$('#conn').open) $('#conn').showModal(); paintConn(); $('#refresh').focus({ focusVisible: false }); };
$('#link').addEventListener('click', openConn);
for (const [id, t] of [['out', 'out'], ['micsel', 'micsel'], ['addr', 'addr']]) $('#' + id).addEventListener('change', e => { send({ t, n: e.target.value }); e.target.blur(); });
$('#fw').addEventListener('click', () => send({ t: 'firewall' }));
$('#quit').addEventListener('click', () => { net.send({ t: 'quit' }); toast('Kazobi is closed. You can close this window.'); });

// ---- Scenes
function paintSync() {
  const on = phones(), ok = on.length && on.every(d => d.synced);
  $('#sync').textContent = S.obs !== 'ok' || !on.length ? '' : ok ? (on.length === 1 ? `In sync with ${on[0].name}` : `In sync with ${on.length} phones`) : 'Syncing';
}
function paintScenes() {
  const ok = S.obs === 'ok'; paintSync();
  list($('#scenes'), ok ? S.scenes : [], s => s.n, s => el('div', { class: 'cell' }, makeScene(x => send({ t: 'scene', n: x.n })), el('button', { class: 'corner', onclick: e => send({ t: 'hide', n: s.n, v: !e.currentTarget.parentNode.classList.contains('hid') }) })), (e, s, i) => {
    fillScene(e.firstChild, s, S, i); const b = e.lastChild; e.classList.toggle('hid', s.hidden);
    if (b._h !== s.hidden) { b._h = s.hidden; b.replaceChildren(icon(s.hidden ? 'eyeoff' : 'eye')); b.title = s.hidden ? 'Hidden on phone. Click to show' : 'Hide on phone'; b.setAttribute('aria-label', `${s.hidden ? 'Show' : 'Hide'} ${s.n} on phone`); }
  });
  const h = $('#noscene'); h.hidden = ok; if (!ok && h._k !== S.obs) { h._k = S.obs; h.replaceChildren(el('b', {}, WHY[S.obs][0]), steps(WHY[S.obs][1]), el('button', { class: 'btn', onclick: openConn }, 'Open connection')); }
}

// ---- Sounds
const volume = ruler({ label: 'Main volume', text: percent, bare: true, on: v => send({ t: 'master', v }) }); $('#vol').append(volume);
$('#stop').addEventListener('click', () => send({ t: 'stopall' }));
let drag = null;
function soundCell(s) {
  const c = el('div', { class: 'cell', draggable: 'true' }, makePad(x => x.broken ? toast('This sound file is damaged. Delete it and add it again.') : send({ t: 'play', id: x.id })), el('button', { class: 'corner', title: 'Edit', onclick: () => openEdit(s.id) }, icon('edit')));
  c.addEventListener('dragstart', e => { drag = s.id; e.dataTransfer.setData('text/plain', s.name); c.classList.add('drag'); });
  c.addEventListener('dragend', () => { drag = null; c.classList.remove('drag'); });
  c.addEventListener('dragover', e => { if (drag != null || e.dataTransfer.types.includes('Files')) { e.preventDefault(); c.classList.add('over'); } });
  c.addEventListener('dragleave', () => c.classList.remove('over'));
  c.addEventListener('drop', e => {
    c.classList.remove('over'); const f = e.dataTransfer.files[0];
    if (f?.type.startsWith('image/')) { e.preventDefault(); e.stopPropagation(); document.body.classList.remove('dropping'); return setImage(s.id, f); }
    if (drag == null) return; e.preventDefault(); const a = S.sounds.map(x => x.id), to = a.indexOf(s.id); a.splice(a.indexOf(drag), 1); a.splice(to, 0, drag); send({ t: 'order', ids: a });
  });
  return c;
}
const addCell = el('div', { class: 'cell' }, el('button', { id: 'add', onclick: () => $('#file').click() }));
const sample = el('button', { class: 'btn', onclick: () => send({ t: 'demo' }) }, 'Try 3 sample sounds');
function paintAdd() {
  const none = !S?.sounds.length, k = none + '|' + busy, b = addCell.firstChild; if (b._k === k) return; b._k = k;
  b.replaceChildren(...busy ? [bell('load'), `Adding ${busy}...`] : none ? [el('span', { id: 'show' }, ...[0, 6, 1, 4].map(art)), el('span', {}, 'Drop sound files here, or click to choose')] : [icon('plus'), 'Add sounds']);
}
function paintSounds() {
  const none = !S.sounds.length; $('#sounds').classList.toggle('none', none);
  list($('#pads'), [...S.sounds, { id: 'add' }], s => s.id, s => s.id === 'add' ? addCell : soundCell(s), (e, s) => { if (s.id === 'add') return; fillPad(e.firstChild, s); e.lastChild.setAttribute('aria-label', 'Edit ' + s.name); });
  paintAdd(); if (none && !sample.isConnected) $('#pads').after(sample); if (!none) sample.remove();
  volume.set(S.master); $('#vol').hidden = $('#stop').hidden = none;
  const cable = !S.out && /cable|voicemeeter|vb-audio/i.test(S.audio.active);
  const w = S.audio.error || (!none && cable ? 'Windows is sending all sound into the virtual cable. Open Connection and set "Play sounds on" to your speakers.' : '') || (none || S.obs !== 'ok' ? '' : S.heard === 'wrong' ? 'OBS is listening to the Kazobi window, which has no sound. In OBS open Application Audio Capture and pick [Kazobi.exe]: Kazobi Sound.' : S.heard === 'app' ? (S.desktop && !S.desktop.muted ? `Viewers may hear your sounds twice. In OBS, mute "${S.desktop.n}" or remove the Application Audio Capture for Kazobi.` : '') : !S.desktop ? "Viewers can't hear your sounds yet. In OBS choose Settings, Audio, and set Desktop Audio to Default." : S.desktop.muted ? `Viewers can't hear your sounds because "${S.desktop.n}" is muted in OBS.` : '');
  $('#warn').hidden = !w; $('#warn').textContent = w;
}
async function post(url, body) { const r = await fetch(url, { method: 'POST', headers: { 'x-kazobi': '1' }, body }); if (!r.ok) throw Error(await r.text()); return r; }
async function addFiles(files) {
  const l = [...files]; busy += l.length; paintAdd(); let ok = 0;
  for (const f of l) {
    try { if (f.size > 80e6) throw Error('The limit is 80 MB.'); await post('/api/sound?name=' + encodeURIComponent(f.name), f); ok++; }
    catch (e) { toast(`${f.name}: ${e.message === 'Failed to fetch' ? 'could not be added' : e.message}`); if (l.length > 1) await new Promise(r => setTimeout(r, 1800)); }
    busy--; paintAdd();
  }
  if (ok && ok === l.length) toast(ok === 1 ? 'Sound added' : `${ok} sounds added`);
}
$('#file').addEventListener('change', e => { addFiles(e.target.files); e.target.value = ''; });
addEventListener('dragover', e => { if (e.dataTransfer.types.includes('Files')) { e.preventDefault(); document.body.classList.add('dropping'); } });
addEventListener('dragleave', e => { if (!e.relatedTarget) document.body.classList.remove('dropping'); });
addEventListener('drop', e => { document.body.classList.remove('dropping'); const f = [...e.dataTransfer.files]; if (!f.length) return; e.preventDefault(); if (f[0].type.startsWith('image/')) return sel && $('#edit').open ? setImage(sel, f[0]) : toast('Drop an image onto a sound to use it as its picture.'); addFiles(f); });

// ---- Edit sound
/** Any image is cropped to a 320 px square here, so phones only ever load a few KB. */
async function setImage(id, file) {
  try {
    const b = await createImageBitmap(file), n = Math.min(b.width, b.height), c = el('canvas', { width: 320, height: 320 }), x = c.getContext('2d');
    x.imageSmoothingEnabled = n > 96; x.imageSmoothingQuality = 'high'; x.drawImage(b, (b.width - n) / 2, (b.height - n) / 2, n, n, 0, 0, 320, 320);
    await post('/api/art?id=' + id, await new Promise(r => c.toBlob(r, 'image/webp', .86)));
  } catch (e) { toast(e.name === 'InvalidStateError' || e.name === 'EncodingError' ? 'This image could not be read. Try a PNG or JPG.' : e.message); }
}
const edit = o => send({ t: 'sound', id: sel, ...o });
const log = (a, b) => ({ to: v => Math.log(v / a) / Math.log(b / a), from: x => x <= 0 ? a : x >= 1 ? b : a * (b / a) ** x });
const hz = v => v >= 1000 ? (v / 1000).toFixed(v < 9950 ? 1 : 0) + ' kHz' : Math.round(v) + ' Hz';
const E = {
  name: el('input', { class: 'field', 'aria-label': 'Sound name', maxlength: 40, onchange: e => edit({ name: e.target.value }), onkeydown: e => { if (e.key === 'Enter') e.target.blur(); } }),
  volume: ruler({ label: 'Volume', text: percent, to: v => v / 2, from: x => x * 2, on: v => edit({ volume: v }) }),
  reverb: ruler({ label: 'Reverb', text: v => v < .005 ? 'Off' : percent(v), on: v => edit({ reverb: v }) }),
  hp: ruler({ label: 'High pass', hint: 'cuts bass', ...log(20, 4000), rev: true, text: v => v <= 21 ? 'Off' : hz(v), on: v => edit({ hp: v }) }),
  lp: ruler({ label: 'Low pass', hint: 'cuts treble', ...log(200, 20000), text: v => v >= 19900 ? 'Off' : hz(v), on: v => edit({ lp: v }) }),
};
const pair = (label, a, b, on) => { const p = el('div', { class: 'pick', role: 'group', 'aria-label': label }, el('button', { onclick: () => on(true) }, a), el('button', { onclick: () => on(false) }, b)); p.set = v => [...p.children].forEach((x, i) => x.setAttribute('aria-pressed', (i === 0) === v)); return p; };
E.again = pair('When pressed again', 'Press again: restart', 'Press again: stop', v => edit({ retrigger: v }));
E.loop = pair('Repeat', 'Play once', 'Loop', v => edit({ looped: !v }));
$('#knobs').append(E.name, E.volume, E.reverb, E.hp, E.lp, E.again, E.loop);
$('#stock').append(...ART.map(([n], i) => el('button', { 'aria-label': n, title: n, onclick: () => edit({ icon: i }) }, art(i))));
$('#pick').addEventListener('click', () => $('#image').click());
$('#image').addEventListener('change', e => { if (e.target.files[0]) setImage(sel, e.target.files[0]); e.target.value = ''; });
$('#try').addEventListener('click', () => send({ t: 'play', id: sel }));
let sure = 0; const delText = t => { $('#del').textContent = t; };
$('#del').addEventListener('click', () => { if (Date.now() - sure < 3000) { send({ t: 'del', id: sel }); $('#edit').close(); } else { sure = Date.now(); delText('Click again to delete'); setTimeout(() => delText('Delete sound'), 3000); } });
function openEdit(id) { sel = id; sure = 0; delText('Delete sound'); paintEdit(); $('#edit').showModal(); $('#try').focus({ focusVisible: false }); }
function paintEdit() {
  const s = S.sounds.find(x => x.id === sel); if (!s) { if ($('#edit').open) $('#edit').close(); return; }
  if (document.activeElement !== E.name) E.name.value = s.name;
  for (const k of ['volume', 'reverb', 'hp', 'lp']) E[k].set(s[k]); E.again.set(s.retrigger); E.loop.set(!s.looped);
  const k = s.art || s.icon, p = $('#pic'); if (p._k !== k) { p._k = k; p.replaceChildren(picture(s)); }
  [...$('#stock').children].forEach((b, i) => b.setAttribute('aria-pressed', !s.art && i === s.icon % 12));
}

/** Pick the largest tile size that shows everything without scrolling; fall back to small tiles that scroll. */
function fit(box, n, ratio, gap, min, max) {
  const wide = innerWidth > 900, W = box.clientWidth, room = box.parentNode.clientHeight - 24 - (box.id === 'pads' && !$('#warn').hidden ? $('#warn').offsetHeight + 14 : 0);
  let best = 0, cols = 1;
  for (let c = 1; c <= n; c++) { const r = Math.ceil(n / c), w = Math.floor(Math.min(max, (W - gap * (c - 1)) / c, ((room - gap * (r - 1)) / r - 46) / ratio)); if (w > best) { best = w; cols = c; } }
  box.style.gridTemplateColumns = wide && best >= min ? `repeat(${cols},${best}px)` : '';
}
function fitAll() { if (!S) return; fit($('#scenes'), S.obs === 'ok' ? S.scenes.length : 0, 9 / 16, 18, 150, 380); if (S.sounds.length) fit($('#pads'), S.sounds.length + 1, .8, 16, 112, 210); else $('#pads').style.gridTemplateColumns = ''; }
addEventListener('resize', fitAll);
// ---- Microphone for Discord
const mvol = ruler({ label: 'Voice volume', text: percent, to: v => v / 2, from: x => x * 2, on: v => send({ t: 'voice', vol: v }) });
const mbar = el('div', { id: 'meter', 'aria-hidden': 'true' }, ...Array.from({ length: 24 }, () => el('i')));
const micSel = el('select', { class: 'field', 'aria-label': 'Microphone', onchange: e => { send({ t: 'voice', mic: e.target.value }); e.target.blur(); } });
const cabSel = el('select', { class: 'field', 'aria-label': 'Virtual cable', onchange: e => { send({ t: 'voice', cable: e.target.value }); e.target.blur(); } });
let peak = 0, silent = 0;
function meter(v) { peak = Math.max(v, peak * .75); silent = v === 0 ? silent + 1 : 0; const n = peak < .003 ? 0 : Math.round((20 * Math.log10(peak) + 50) / 50 * 24); [...mbar.children].forEach((e, i) => e.classList.toggle('on', i < n)); if (silent === 40 || (silent === 0 && mbar._q)) { mbar._q = silent === 40; paintMic(); } }
const unmute = el('button', { class: 'btn', style: 'margin-top:8px', onclick: () => send({ t: 'mic' }) }, 'Unmute');
const micNodes = { a: node('', 'Your microphone', null, [unmute, micSel, mbar, mvol]), b: node('', 'Kazobi', 'Mixes your voice with the sounds you play'), c: node('', 'Discord') };
micNodes.a.querySelector('b').after(el('p')); $('#mchain').append(...Object.values(micNodes));
function paintMic() {
  const v = S.voice, i = v.info, off = S.mic?.muted && v.on; const b = $('#micbtn');
  b.classList.toggle('off', !!off); if (b._o !== !!off) { b._o = !!off; b.firstChild.replaceWith(icon(off ? 'micoff' : 'mic')); }
  if (!$('#micd').open) return;
  choose(micSel, i.inputs.map(x => [x, x]), i.mic); choose(cabSel, i.cables.map(x => [x, x]), i.cable); mvol.set(v.vol);
  const st = (n, up, bad) => n.className = 'node ' + (up ? '' : bad ? 'down' : 'idle');
  st(micNodes.a, i.running && !mbar._q, !i.inputs.length || (v.on && (i.error || mbar._q))); st(micNodes.b, i.running); st(micNodes.c, i.running && i.cable, !i.cable);
  unmute.hidden = !off; micSel.hidden = !i.inputs.length; mbar.hidden = !i.running;
  micNodes.a.querySelector('p').textContent = !i.inputs.length ? 'No microphone found. Plug one in, then open this again.' : i.error ? i.error : v.on && mbar._q ? 'No sound is coming in. Check the mute switch, and Windows Settings, Privacy, Microphone.' : off ? 'Muted in OBS and Discord.' : '';
  const c = micNodes.c.lastChild, k = i.cable + '|' + (i.cables.length > 1); if (c._k !== k) {
    c._k = k; const out = i.cable?.replace(/input/i, 'Output').replace(/ In /, ' Out ');
    c.replaceChildren(el('b', {}, i.cable ? 'Discord' : 'Discord needs VB-CABLE'), ...i.cable ? [el('p', {}, 'In Discord, open Voice & Video and set Input Device to ', el('b', {}, out), '. Set Noise Suppression to Standard or None, because Krisp removes the sounds.'), i.cables.length > 1 && cabSel].filter(Boolean)
      : [el('p', {}, 'Windows only lets apps pick microphones that come from a driver. VB-CABLE is a free one. Install it, restart the laptop, then open this again.'), el('a', { class: 'btn', style: 'margin-top:10px;text-decoration:none', href: 'https://vb-audio.com/Cable/', target: '_blank', rel: 'noopener' }, 'Get VB-CABLE')]);
  }
  const m = $('#mon'); m.textContent = v.on ? 'Turn off' : 'Turn on'; m.classList.toggle('main', !v.on); m.disabled = !v.on && (!i.cable || !i.inputs.length); m.style.opacity = m.disabled ? .4 : '';
}
$('#mon').addEventListener('click', () => send({ t: 'voice', on: !S.voice.on }));
$('#micbtn').addEventListener('click', () => { silent = 0; mbar._q = false; $('#micd').showModal(); send({ t: 'meter', v: true }); paintMic(); $('#mon').focus({ focusVisible: false }); });
$('#micd').addEventListener('close', () => net.send({ t: 'meter', v: false }));

function paint() {
  $('#state').replaceChildren(...[S.stream && 'LIVE', S.rec && 'REC'].filter(Boolean).map(t => el('span', { class: 'live px' }, t)));
  paintScenes(); paintSounds(); fitAll(); paintConn(); paintMic(); if (sel) paintEdit();
  if (first) { first = false; if (!S.devices.length) openConn(); }
}
