'use strict';
const store = { get: () => { try { return localStorage.kazobi } catch { return null } }, set: v => { try { v ? localStorage.kazobi = v : localStorage.removeItem('kazobi') } catch {} } };
const H = new URLSearchParams(location.hash.slice(1));
let key = H.get('p'), pin = null, S = null, up = false, loud = false, me = {}, ms = null;
if (H.get('d') && !store.get()) store.set(H.get('d'));
const ua = navigator.userAgent, model = /Android [^;]+; ([^;)]{2,24}?)( Build|\)|;)/.exec(ua)?.[1], myName = /iPhone/.test(ua) ? 'iPhone' : /iPad/.test(ua) ? 'iPad' : model && model !== 'K' ? model : /Android/.test(ua) ? 'Android phone' : 'Phone';

const volume = ruler({ label: 'Sound volume', text: percent, bare: true, on: v => net.send({ t: 'master', v }) });
$('#mic').after(volume);

const net = link('/ws', {
  open: w => { w.send(JSON.stringify({ t: 'hi', tok: store.get(), key, pin, name: myName })); if (document.hidden) w.send('{"t":"vis","v":false}'); },
  lost: () => { up = false; ms = null; document.body.classList.add('lost'); paintLink(); },
  message: m => {
    if (m.t === 'hi') {
      store.set(m.tok); me = m; key = pin = null; up = true;
      // The token stays in the address so an iPhone home screen icon is still recognised
      history.replaceState(null, '', '#d=' + m.tok);
      $('#pair').hidden = true; $('#main').hidden = $('#link').hidden = false;
    } else if (m.t === 'deny') {
      const p = pin; net.stop(); up = false; pin = key = S = null; store.set(null); history.replaceState(null, '', location.pathname);
      $('#main').hidden = $('#bar').hidden = $('#link').hidden = true; $('#pair').hidden = false; $('#state').replaceChildren(); if ($('#conn').open) $('#conn').close();
      $('#wrong').textContent = !p ? '' : m.why === 'wait' ? 'Too many tries. Wait 30 seconds, then use the new PIN on your laptop.' : 'Wrong PIN. Check the number on your laptop.';
      $('#pin').value = '';
    } else if (m.t === 'state') { if (S && S.ver !== m.ver) return location.reload(); S = m; up = true; document.body.classList.remove('lost'); paint(); net.send({ t: 'ack', rev: m.rev }); check(); }
    else if (m.t === 'th') { shots.set(m.n, m.i); const e = $('#scenes')._m?.get(m.n); if (e) fillScene(e, e._s, S); }
    else if (m.t === 'pl') { progress($('#pads'), m.v); $('#stop').disabled = !(loud = m.v.length > 0); if (S && !S.sounds.length) paint(); }
    else if (m.t === 'ms') { if (m.d === me.id) { ms = m.v; if ($('#conn').open) paintLink(); } }
    else if (m.t === 'err') { toast(m.m); clearWait(); }
  },
});
const allUp = () => up && S?.obs === 'ok';
const check = refresher(net, allUp, () => paintLink());

$('#pin').addEventListener('input', e => { e.target.value = e.target.value.replace(/\D/g, ''); $('#wrong').textContent = ''; if (e.target.value.length === 6) $('#pair').requestSubmit(); });
$('#pair').addEventListener('submit', e => { e.preventDefault(); const v = $('#pin').value; if (v.length !== 6) { $('#wrong').textContent = 'The PIN has 6 digits.'; return; } pin = v; net.again(); });

const buzz = n => navigator.vibrate?.(n), clearWait = () => document.querySelectorAll('.wait').forEach(e => e.classList.remove('wait'));
function tapScene(s, e) { if (s.n === S.cur) return; buzz(12); clearWait(); e.classList.add('wait'); net.send({ t: 'scene', n: s.n }); }
function tapPad(s) { if (s.broken) return toast('This sound file is damaged. Add it again on the laptop.'); buzz(8); net.send({ t: 'play', id: s.id }); }
$('#stop').disabled = true;
$('#stop').addEventListener('click', () => { buzz(20); net.send({ t: 'stopall' }); });
$('#mic').addEventListener('click', () => { buzz(12); net.send({ t: 'mic' }); });
$('#link').addEventListener('click', () => { paintLink(); $('#conn').showModal(); });
if (document.fullscreenEnabled && !matchMedia('(display-mode:standalone)').matches) {
  const f = $('#full'); f.hidden = false;
  f.addEventListener('click', () => { document.fullscreenElement ? document.exitFullscreen() : document.documentElement.requestFullscreen().catch(() => {}); $('#conn').close(); });
  document.addEventListener('fullscreenchange', () => f.textContent = document.fullscreenElement ? 'Exit full screen' : 'Full screen');
}

function paintLink() {
  const ok = S?.obs === 'ok', b = $('#link');
  b.replaceChildren(links([up, up, up && ok])); b.setAttribute('aria-label', 'Connection: ' + (up && ok ? 'all connected' : up ? 'OBS not connected' : 'laptop not reachable'));
  const why = S && WHY[S.obs];
  $('#chain').replaceChildren(
    node(up ? '' : 'idle', me.name ?? myName, 'This phone'),
    up ? node('', S?.host ?? 'Laptop', [`Connected at ${location.hostname}`, ms != null && `${ms} ms`].filter(Boolean).join(', ')) : node('down', S?.host ?? 'Laptop', 'Not reachable. Check that Kazobi is open and both devices use the same Wi-Fi.'),
    !up ? node('idle', 'OBS', 'Waiting for the laptop') : ok ? node('', 'OBS', `Connected, version ${S.obs_ver}`) : node('down', why[0], null, steps(why[1])));
}
function paint() {
  const ok = S.obs === 'ok';
  $('#state').replaceChildren(...[S.stream && 'LIVE', S.rec && 'REC'].filter(Boolean).map(t => el('span', { class: 'live px' }, t)));
  $('#scenes').classList.toggle('few', S.scenes.length < 5);
  list($('#scenes'), ok ? S.scenes : [], s => s.n, () => makeScene(tapScene), (e, s, i) => fillScene(e, s, S, i));
  const n = $('#noscene'), k = !ok ? S.obs : S.scenes.length ? '' : 'none'; n.hidden = !k;
  if (k && n._k !== k) n.replaceChildren(el('b', {}, ok ? 'No scenes to show' : WHY[k][0]), ok ? 'Add a scene in OBS, or unhide one in Kazobi on your laptop.' : 'Open OBS on the laptop. Scenes appear here by themselves.'); n._k = k;
  list($('#pads'), S.sounds, s => s.id, () => makePad(tapPad), fillPad);
  const has = S.sounds.length > 0; $('#nosound').hidden = has; volume.hidden = $('#stop').hidden = !has && !loud; volume.set(S.master);
  const m = $('#mic'), off = S.mic?.muted; m.hidden = !S.mic; $('#bar').hidden = m.hidden && !has && !loud;
  $('#bar').style.width = has || loud ? '' : '84px';
  if (S.mic && m._o !== off) { m._o = off; m.replaceChildren(icon(off ? 'micoff' : 'mic')); m.classList.toggle('off', off); m.setAttribute('aria-label', off ? 'Microphone is off. Turn on' : 'Microphone is on. Turn off'); }
  paintLink();
}
paintLink();
