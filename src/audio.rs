//! Mesin soundboard: decode, mixer, filter high/low pass, reverb, limiter.
use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering::Relaxed};
use std::collections::VecDeque;
use std::sync::{mpsc, Arc, Mutex};
use std::time::Duration;

pub const HP_OFF: f32 = 20.0;
pub const LP_OFF: f32 = 20000.0;
const MAX_SECONDS: usize = 600;
const MAX_VOICES: usize = 32;

/// f32 yang bisa diubah dari UI saat suara sedang diputar.
pub struct AF(AtomicU32);
impl AF {
    pub fn new(v: f32) -> Self { Self(AtomicU32::new(v.to_bits())) }
    pub fn get(&self) -> f32 { f32::from_bits(self.0.load(Relaxed)) }
    pub fn set(&self, v: f32) { self.0.store(v.to_bits(), Relaxed) }
}

pub struct Params {
    pub volume: AF, // 0..2
    pub hp: AF,     // Hz
    pub lp: AF,     // Hz
    pub reverb: AF, // 0..1
    pub room: AF,   // 0 kamar, 1 aula, 2 gua
    pub looped: AtomicBool,
}

pub struct Clip {
    pub rate: u32,
    pub pcm: Vec<i16>, // stereo interleaved
}
impl Clip {
    pub fn frames(&self) -> usize { self.pcm.len() / 2 }
    pub fn seconds(&self) -> f32 { self.frames() as f32 / self.rate as f32 }
}

pub fn decode(bytes: Vec<u8>, ext: &str) -> Result<Clip, String> {
    let (mut pcm, mut rate, mut long) = (Vec::<i16>::new(), 0u32, false);
    decode_into(bytes, ext, |r, f| {
        rate = r;
        pcm.extend(f.iter().flatten().map(|x| (x.clamp(-1.0, 1.0) * 32767.0) as i16));
        long = pcm.len() / 2 > MAX_SECONDS * r as usize;
        !long
    })?;
    if long { return Err("Sounds can be up to 10 minutes long.".into()); }
    if pcm.is_empty() { return Err("There is no readable audio in this file.".into()); }
    pcm.shrink_to_fit();
    Ok(Clip { rate, pcm })
}

/// Decode bertahap; `sink` mengembalikan false untuk berhenti.
fn decode_into(bytes: Vec<u8>, ext: &str, mut sink: impl FnMut(u32, &[[f32; 2]]) -> bool) -> Result<(), String> {
    use symphonia::core::{audio::SampleBuffer, codecs::*, errors::Error, formats::FormatOptions, io::*, meta::MetadataOptions, probe::Hint};
    let bad = "This isn't a sound file Kazobi can read. Use MP3, WAV, OGG, FLAC or M4A.";
    let mss = MediaSourceStream::new(Box::new(std::io::Cursor::new(bytes)), Default::default());
    let mut hint = Hint::new();
    hint.with_extension(ext);
    let opt = FormatOptions { enable_gapless: true, ..Default::default() };
    let mut fmt = symphonia::default::get_probe().format(&hint, mss, &opt, &MetadataOptions::default()).map_err(|_| bad)?.format;
    let track = fmt.tracks().iter().find(|t| t.codec_params.codec != CODEC_TYPE_NULL && t.codec_params.sample_rate.is_some()).ok_or(bad)?;
    let id = track.id;
    let mut dec = symphonia::default::get_codecs().make(&track.codec_params, &DecoderOptions::default()).map_err(|_| bad)?;
    let mut frames: Vec<[f32; 2]> = vec![];
    let mut buf: Option<SampleBuffer<f32>> = None;
    while let Ok(p) = fmt.next_packet() {
        if p.track_id() != id { continue; }
        let a = match dec.decode(&p) { Ok(a) => a, Err(Error::DecodeError(_)) => continue, Err(_) => break };
        let spec = *a.spec();
        let ch = spec.channels.count();
        if buf.as_ref().is_none_or(|b| b.capacity() < a.capacity() * ch) {
            buf = Some(SampleBuffer::new(a.capacity() as u64, spec));
        }
        let b = buf.as_mut().unwrap();
        b.copy_interleaved_ref(a);
        frames.clear();
        frames.extend(b.samples().chunks_exact(ch).map(|f| if ch == 1 { [f[0], f[0]] } else { [f[0], f[1]] }));
        if !sink(spec.rate, &frames) { break; }
    }
    Ok(())
}

fn cubic(h: &[f32; 4], t: f32) -> f32 {
    let [a, b, c, d] = *h;
    (((0.5 * (d - a) + 1.5 * (b - c)) * t + (a - 2.5 * b + 2.0 * c - 0.5 * d)) * t + 0.5 * (c - a)) * t + b
}

#[derive(Default, Clone, Copy)]
struct Biquad { b0: f32, b1: f32, b2: f32, a1: f32, a2: f32, z: [[f32; 2]; 2] }
impl Biquad {
    fn tune(&mut self, high: bool, hz: f32, rate: f32) {
        let w = std::f32::consts::TAU * hz.clamp(10.0, rate * 0.45) / rate;
        let (s, c) = w.sin_cos();
        let al = s * std::f32::consts::FRAC_1_SQRT_2;
        let a0 = 1.0 + al;
        let k = if high { 1.0 + c } else { 1.0 - c };
        self.b0 = k * 0.5 / a0;
        self.b1 = if high { -k } else { k } / a0;
        self.b2 = self.b0;
        self.a1 = -2.0 * c / a0;
        self.a2 = (1.0 - al) / a0;
    }
    #[inline]
    fn run(&mut self, ch: usize, x: f32) -> f32 {
        let z = &mut self.z[ch];
        let y = self.b0 * x + z[0];
        z[0] = self.b1 * x - self.a1 * y + z[1];
        z[1] = self.b2 * x - self.a2 * y;
        y
    }
}

/// Reverb gaya Schroeder/Freeverb: 8 comb paralel + 4 allpass per kanal.
struct Reverb { comb: Vec<(Vec<f32>, usize, f32)>, all: Vec<(Vec<f32>, usize)> }
impl Reverb {
    fn new(rate: f32) -> Self {
        const C: [usize; 8] = [1116, 1188, 1277, 1356, 1422, 1491, 1557, 1617];
        const A: [usize; 4] = [556, 441, 341, 225];
        let n = |v: usize| ((v as f32) * rate / 44100.0) as usize;
        let (mut comb, mut all) = (vec![], vec![]);
        for ch in 0..2 {
            for c in C { comb.push((vec![0.0; n(c + ch * 23)], 0, 0.0)); }
            for a in A { all.push((vec![0.0; n(a + ch * 23)], 0)); }
        }
        Self { comb, all }
    }
    #[inline]
    fn run(&mut self, ch: usize, x: f32, fb: f32, damp: f32) -> f32 {
        let mut out = 0.0;
        for (b, i, lp) in &mut self.comb[ch * 8..ch * 8 + 8] {
            let y = b[*i];
            out += y;
            *lp = y * (1.0 - damp) + *lp * damp;
            if lp.abs() < 1e-15 { *lp = 0.0; } // cegah angka denormal yang membebani CPU
            b[*i] = x + *lp * fb;
            *i += 1;
            if *i == b.len() { *i = 0; }
        }
        for (b, i) in &mut self.all[ch * 4..ch * 4 + 4] {
            let d = b[*i];
            b[*i] = out + d * 0.5;
            out = d - out;
            *i += 1;
            if *i == b.len() { *i = 0; }
        }
        out
    }
}

pub struct Voice {
    id: u32,
    clip: Arc<Clip>,
    par: Arc<Params>,
    pos: f64,
    src_done: bool,
    hp: Biquad,
    lp: Biquad,
    cur: [f32; 4], // hp, lp, gain, wet (dihaluskan)
    rev: Reverb,
    quiet: u32,
    stopping: bool,
    fade: f32,
    dead: bool,
}
impl Voice {
    fn new(id: u32, clip: Arc<Clip>, par: Arc<Params>, rate: f32) -> Self {
        let cur = [par.hp.get(), par.lp.get(), par.volume.get(), par.reverb.get()];
        Self { id, clip, par, pos: 0.0, src_done: false, hp: Default::default(), lp: Default::default(), cur, rev: Reverb::new(rate), quiet: 0, stopping: false, fade: 1.0, dead: false }
    }
    #[inline]
    fn sample(&self, ch: usize) -> f32 {
        // Interpolasi kubik Hermite
        let (n, i) = (self.clip.frames() as i64, self.pos as i64);
        let t = (self.pos - i as f64) as f32;
        let g = |k: i64| if k < 0 || k >= n { 0.0 } else { self.clip.pcm[(k as usize) * 2 + ch] as f32 / 32768.0 };
        if t == 0.0 { return g(i); }
        let (a, b, c, d) = (g(i - 1), g(i), g(i + 1), g(i + 2));
        let c1 = 0.5 * (c - a);
        let c2 = a - 2.5 * b + 2.0 * c - 0.5 * d;
        let c3 = 0.5 * (d - a) + 1.5 * (b - c);
        ((c3 * t + c2) * t + c1) * t + b
    }
    fn render(&mut self, out: &mut [[f32; 2]], rate: f32) {
        let step = self.clip.rate as f64 / rate as f64;
        let end = self.clip.frames() as f64;
        let (fb, damp) = match self.par.room.get() as i32 { 0 => (0.70, 0.45), 1 => (0.86, 0.30), _ => (0.94, 0.15) };
        let fade_step = 1.0 / (0.06 * rate);
        for chunk in out.chunks_mut(32) {
            // Dihaluskan per 32 sampel supaya geseran slider tidak berbunyi "klik"
            let k = 1.0 - (-(chunk.len() as f32) / (0.02 * rate)).exp();
            let tgt = [self.par.hp.get(), self.par.lp.get(), self.par.volume.get(), self.par.reverb.get()];
            let g0 = self.cur[2];
            for (c, t) in self.cur.iter_mut().zip(tgt) { *c += (t - *c) * k; }
            let [hp, lp, g1, wet] = self.cur;
            let (use_hp, use_lp, use_rev) = (hp > HP_OFF + 1.0, lp < LP_OFF - 100.0, wet > 0.001);
            if use_hp { self.hp.tune(true, hp, rate) }
            if use_lp { self.lp.tune(false, lp, rate) }
            let n = chunk.len() as f32;
            let mut peak = 0f32;
            for (j, o) in chunk.iter_mut().enumerate() {
                if !self.src_done && self.pos >= end {
                    if self.par.looped.load(Relaxed) { self.pos -= end; } else { self.src_done = true; }
                }
                if self.stopping { self.fade = (self.fade - fade_step).max(0.0); }
                let gain = (g0 + (g1 - g0) * j as f32 / n) * self.fade;
                for ch in 0..2 {
                    let mut x = if self.src_done { 0.0 } else { self.sample(ch) };
                    if use_hp { x = self.hp.run(ch, x) }
                    if use_lp { x = self.lp.run(ch, x) }
                    if use_rev { x = x * (1.0 - wet * 0.45) + self.rev.run(ch, x * 0.03, fb, damp) * wet * 1.6; }
                    peak = peak.max(x.abs());
                    o[ch] += x * gain;
                }
                if !self.src_done { self.pos += step; }
            }
            if self.src_done {
                self.quiet = if peak < 0.0005 { self.quiet + chunk.len() as u32 } else { 0 };
                if !use_rev || self.quiet as f32 > 0.2 * rate { self.dead = true; }
            }
            if self.fade <= 0.0 { self.dead = true; }
            if self.dead { return; }
        }
    }
}

pub struct Mixer { rate: f32, voices: Vec<Voice>, trash: Vec<Voice>, scratch: Vec<[f32; 2]>, limit: f32 }
impl Mixer {
    fn new(rate: f32) -> Self { Self { rate, voices: Vec::with_capacity(MAX_VOICES), trash: Vec::with_capacity(MAX_VOICES * 4), scratch: vec![], limit: 1.0 } }
    /// `mic` kosong, atau satu nilai per frame yang ditambahkan setelah volume utama.
    fn render(&mut self, frames: usize, master: f32, mic: &[f32]) -> &[[f32; 2]] {
        self.scratch.clear();
        self.scratch.resize(frames, [0.0; 2]);
        for v in &mut self.voices { v.render(&mut self.scratch, self.rate); }
        for f in &mut self.scratch { f[0] *= master; f[1] *= master; }
        for (f, m) in self.scratch.iter_mut().zip(mic) { f[0] += m; f[1] += m; }
        let mut i = 0;
        while i < self.voices.len() {
            if self.voices[i].dead { let v = self.voices.swap_remove(i); self.trash.push(v); } else { i += 1; }
        }
        // Limiter: banyak suara bersamaan tidak akan pecah
        let rel = 1.0 - (-1.0 / (0.15 * self.rate)).exp();
        for f in &mut self.scratch {
            let p = f[0].abs().max(f[1].abs());
            let want = if p > 0.95 { 0.95 / p } else { 1.0 };
            self.limit = if want < self.limit { want } else { self.limit + (want - self.limit) * rel };
            f[0] *= self.limit;
            f[1] *= self.limit;
        }
        &self.scratch
    }
}

#[derive(Clone, serde::Serialize, Default, PartialEq)]
pub struct AudioInfo { pub devices: Vec<String>, pub active: String, pub error: Option<String> }

pub struct Engine { pub voice: VoiceBus, mix: Arc<Mutex<Mixer>>, pub master: Arc<AF>, pub info: Arc<Mutex<AudioInfo>>, tx: Mutex<mpsc::Sender<Option<String>>> }

impl Engine {
    /// `device` None = ikut perangkat output default Windows.
    pub fn start(device: Option<String>, master: f32, want: VoiceWant, mic_vol: f32, changed: impl Fn() + Send + Clone + 'static) -> Self {
        let mix = Arc::new(Mutex::new(Mixer::new(48000.0)));
        let master = Arc::new(AF::new(master));
        let info = Arc::new(Mutex::new(AudioInfo::default()));
        let (tx, rx) = mpsc::channel();
        let voice = VoiceBus::start(want, mic_vol, master.clone(), changed.clone());
        let (m, g, inf) = (mix.clone(), master.clone(), info.clone());
        std::thread::Builder::new().name("audio".into()).spawn(move || device_loop(device, rx, m, g, inf, changed)).unwrap();
        Self { voice, mix, master, info, tx: Mutex::new(tx) }
    }
    pub fn set_device(&self, d: Option<String>) { let _ = self.tx.lock().unwrap().send(d); }
    pub fn play(&self, id: u32, clip: Arc<Clip>, par: Arc<Params>) {
        // Discord mendengar suara yang sama lewat mixer terpisah
        if self.voice.live.load(Relaxed) { push(&self.voice.mix, id, clip.clone(), par.clone()); }
        push(&self.mix, id, clip, par);
    }
    pub fn stop(&self, id: Option<u32>) {
        for m in [&self.mix, &self.voice.mix] { for v in m.lock().unwrap().voices.iter_mut() { if id.is_none_or(|i| i == v.id) { v.stopping = true; } } }
    }
    pub fn is_playing(&self, id: u32) -> bool { self.mix.lock().unwrap().voices.iter().any(|v| v.id == id && !v.stopping && !v.src_done) }
    /// Daftar (id, posisi detik).
    pub fn status(&self) -> Vec<(u32, f32)> {
        let (list, trash) = {
            let mut m = self.mix.lock().unwrap();
            let l: Vec<(u32, f32)> = m.voices.iter().filter(|v| !v.stopping && !v.src_done).map(|v| (v.id, (v.pos / v.clip.rate as f64) as f32)).collect();
            (l, m.trash.drain(..).collect::<Vec<_>>())
        };
        drop(trash); // memori dibebaskan di sini, bukan di thread audio
        let t: Vec<Voice> = self.voice.mix.lock().unwrap().trash.drain(..).collect();
        drop(t);
        list
    }
}

fn device_loop(mut want: Option<String>, rx: mpsc::Receiver<Option<String>>, mix: Arc<Mutex<Mixer>>, master: Arc<AF>, info: Arc<Mutex<AudioInfo>>, changed: impl Fn()) {
    let host = cpal::default_host();
    let mut stream: Option<cpal::Stream> = None;
    let mut open_name = String::new();
    let failed = Arc::new(AtomicBool::new(false));
    loop {
        let names: Vec<String> = host.output_devices().map(|d| d.filter_map(|d| d.name().ok()).collect()).unwrap_or_default();
        let default = host.default_output_device().and_then(|d| d.name().ok()).unwrap_or_default();
        // Perangkat pilihan dicabut? Kembali ke default supaya soundboard tetap berbunyi.
        let target = match &want { Some(w) if names.contains(w) => w.clone(), _ => default };
        let mut err = info.lock().unwrap().error.clone();
        if stream.is_none() || failed.swap(false, Relaxed) || target != open_name {
            drop(stream.take());
            let dev = if want.as_ref() == Some(&target) { host.output_devices().ok().and_then(|mut d| d.find(|d| d.name().ok().as_ref() == Some(&target))) } else { host.default_output_device() };
            match dev.ok_or_else(|| "No speaker or sound device is available.".to_string()).and_then(|d| open(&d, &mix, &master, &failed)) {
                Ok(s) => { stream = Some(s); err = None; }
                Err(e) => { err = Some(e); mix.lock().unwrap().voices.clear(); }
            }
            open_name = target;
        }
        let new = AudioInfo { devices: names, active: if stream.is_some() { open_name.clone() } else { String::new() }, error: err };
        let diff = { let mut i = info.lock().unwrap(); let d = *i != new; *i = new; d };
        if diff { changed(); }
        match rx.recv_timeout(Duration::from_secs(3)) {
            Ok(w) => want = w,
            Err(mpsc::RecvTimeoutError::Disconnected) => return,
            Err(_) => {}
        }
    }
}

fn open(dev: &cpal::Device, mix: &Arc<Mutex<Mixer>>, master: &Arc<AF>, failed: &Arc<AtomicBool>) -> Result<cpal::Stream, String> {
    use cpal::{FromSample, SampleFormat as F, SizedSample};
    let cfg = dev.default_output_config().map_err(|e| format!("The sound device could not be opened: {e}"))?;
    {
        let mut m = mix.lock().unwrap();
        let r = cfg.sample_rate().0 as f32;
        if m.rate != r { m.voices.clear(); m.rate = r; }
    }
    fn build<T: SizedSample + FromSample<f32>>(dev: &cpal::Device, c: &cpal::StreamConfig, mix: Arc<Mutex<Mixer>>, master: Arc<AF>, failed: Arc<AtomicBool>) -> Result<cpal::Stream, cpal::BuildStreamError> {
        let ch = c.channels as usize;
        dev.build_output_stream(c, move |out: &mut [T], _: &_| {
            let mut m = mix.lock().unwrap();
            let r = m.render(out.len() / ch, master.get(), &[]);
            for (o, s) in out.chunks_mut(ch).zip(r) {
                if ch == 1 { o[0] = T::from_sample((s[0] + s[1]) * 0.5); continue; }
                for (i, x) in o.iter_mut().enumerate() { *x = T::from_sample(if i < 2 { s[i] } else { 0.0 }); }
            }
        }, move |_| failed.store(true, Relaxed), None)
    }
    let c: cpal::StreamConfig = cfg.config();
    let (m, g, f) = (mix.clone(), master.clone(), failed.clone());
    let s = match cfg.sample_format() {
        F::F32 => build::<f32>(dev, &c, m, g, f),
        F::I16 => build::<i16>(dev, &c, m, g, f),
        F::I32 => build::<i32>(dev, &c, m, g, f),
        F::U16 => build::<u16>(dev, &c, m, g, f),
        F::U8 => build::<u8>(dev, &c, m, g, f),
        o => return Err(format!("Sound device format {o} is not supported.")),
    }.map_err(|e| format!("The sound device could not be opened: {e}"))?;
    s.play().map_err(|e| format!("Sound could not start: {e}"))?;
    Ok(s)
}

fn push(mix: &Mutex<Mixer>, id: u32, clip: Arc<Clip>, par: Arc<Params>) {
    let rate = mix.lock().unwrap().rate;
    let v = Voice::new(id, clip, par, rate);
    let mut m = mix.lock().unwrap();
    for o in m.voices.iter_mut().filter(|o| o.id == id) { o.stopping = true; }
    if m.voices.len() < MAX_VOICES { m.voices.push(v); }
}

// ---------- Mikrofon + soundboard -> kabel virtual -> Discord ----------
#[derive(Clone, Default, PartialEq)]
pub struct VoiceWant { pub on: bool, pub mic: Option<String>, pub cable: Option<String> }
#[derive(Clone, serde::Serialize, Default, PartialEq)]
pub struct VoiceInfo { pub inputs: Vec<String>, pub cables: Vec<String>, pub mic: Option<String>, pub cable: Option<String>, pub running: bool, pub error: Option<String> }

/// Penampung mikrofon. Dua perangkat punya jam berbeda, jadi kecepatan baca disetel halus agar tidak pernah macet.
#[derive(Default)]
struct Ring { q: VecDeque<f32>, rate: f32, hist: [f32; 4], frac: f64, primed: bool }
impl Ring {
    fn pull(&mut self, out: &mut [f32], rate: f32) {
        let step = self.rate as f64 / rate as f64;
        let target = self.rate as f64 * 0.018 + out.len() as f64 * step;
        if !self.primed { if (self.q.len() as f64) < target { out.fill(0.0); return; } self.primed = true; }
        let late = self.q.len() as f64 - target;
        if late > self.rate as f64 * 0.12 { self.q.drain(..late as usize); }
        let step = step * (1.0 + (late / target * 0.01).clamp(-0.004, 0.004));
        for o in out {
            while self.frac >= 1.0 {
                let x = match self.q.pop_front() { Some(x) => x, None => { self.primed = false; 0.0 } };
                self.hist.rotate_left(1); self.hist[3] = x; self.frac -= 1.0;
            }
            *o = cubic(&self.hist, self.frac as f32);
            self.frac += step;
        }
    }
}

pub struct VoiceBus { mix: Arc<Mutex<Mixer>>, pub live: Arc<AtomicBool>, pub mute: Arc<AtomicBool>, pub vol: Arc<AF>, pub level: Arc<AF>, pub info: Arc<Mutex<VoiceInfo>>, tx: Mutex<mpsc::Sender<Option<VoiceWant>>> }
pub fn is_virtual(n: &str) -> bool { let n = n.to_lowercase(); ["cable", "voicemeeter", "virtual", "vb-audio"].iter().any(|k| n.contains(k)) }

impl VoiceBus {
    fn start(want: VoiceWant, vol: f32, master: Arc<AF>, changed: impl Fn() + Send + 'static) -> Self {
        let (tx, rx) = mpsc::channel();
        let b = Self { mix: Arc::new(Mutex::new(Mixer::new(48000.0))), live: Default::default(), mute: Default::default(), vol: Arc::new(AF::new(vol)), level: Arc::new(AF::new(0.0)), info: Default::default(), tx: Mutex::new(tx) };
        let c = VoiceBus { mix: b.mix.clone(), live: b.live.clone(), mute: b.mute.clone(), vol: b.vol.clone(), level: b.level.clone(), info: b.info.clone(), tx: Mutex::new(mpsc::channel().0) };
        std::thread::Builder::new().name("mic".into()).spawn(move || c.run(want, rx, master, changed)).unwrap();
        b
    }
    /// None = hanya periksa ulang daftar perangkat.
    pub fn set(&self, w: Option<VoiceWant>) { let _ = self.tx.lock().unwrap().send(w); }

    fn run(&self, mut want: VoiceWant, rx: mpsc::Receiver<Option<VoiceWant>>, master: Arc<AF>, changed: impl Fn()) {
        let host = cpal::default_host();
        let failed = Arc::new(AtomicBool::new(false));
        let mut open: Option<(String, String, cpal::Stream, cpal::Stream)> = None;
        let mut look = true;
        loop {
            if want.on || look {
                let names = |d: Result<Vec<String>, ()>| d.unwrap_or_default();
                let inputs = names(host.input_devices().map(|d| d.filter_map(|d| d.name().ok()).filter(|n| !is_virtual(n)).collect()).map_err(|_| ()));
                let mut cables = names(host.output_devices().map(|d| d.filter_map(|d| d.name().ok()).filter(|n| is_virtual(n)).collect()).map_err(|_| ()));
                cables.sort_by_key(|n| !n.to_lowercase().starts_with("cable input"));
                let default = host.default_input_device().and_then(|d| d.name().ok()).filter(|n| inputs.contains(n));
                let mic = want.mic.clone().filter(|m| inputs.contains(m)).or(default).or(inputs.first().cloned());
                let cable = want.cable.clone().filter(|m| cables.contains(m)).or(cables.first().cloned());
                let mut error = None;
                match (want.on, &mic, &cable) {
                    (true, Some(m), Some(c)) => {
                        if failed.swap(false, Relaxed) || open.as_ref().is_none_or(|o| &o.0 != m || &o.1 != c) {
                            open = None;
                            self.live.store(false, Relaxed);
                            match self.open(&host, m, c, &master, &failed) {
                                Ok((i, o)) => { open = Some((m.clone(), c.clone(), i, o)); self.live.store(true, Relaxed); }
                                Err(e) => error = Some(e),
                            }
                        }
                    }
                    _ => { open = None; self.live.store(false, Relaxed); self.level.set(0.0); self.mix.lock().unwrap().voices.clear(); }
                }
                let new = VoiceInfo { inputs, cables, mic, cable, running: open.is_some(), error };
                let diff = { let mut i = self.info.lock().unwrap(); let d = *i != new; *i = new; d };
                if diff { changed(); }
            }
            look = false;
            // Saat dimatikan, thread ini tidur total tanpa memakai CPU
            let r = if want.on { rx.recv_timeout(Duration::from_secs(3)) } else { rx.recv().map_err(|_| mpsc::RecvTimeoutError::Disconnected) };
            match r { Ok(Some(w)) => { want = w; look = true; } Ok(None) => look = true, Err(mpsc::RecvTimeoutError::Disconnected) => return, Err(_) => {} }
        }
    }

    fn open(&self, host: &cpal::Host, mic: &str, cable: &str, master: &Arc<AF>, failed: &Arc<AtomicBool>) -> Result<(cpal::Stream, cpal::Stream), String> {
        use cpal::{FromSample, Sample, SampleFormat as F, SizedSample};
        let no = |w: &str, e: String| format!("{w} could not be opened: {e}");
        let i = host.input_devices().ok().and_then(|mut d| d.find(|d| d.name().is_ok_and(|n| n == mic))).ok_or("That microphone was unplugged")?;
        let o = host.output_devices().ok().and_then(|mut d| d.find(|d| d.name().is_ok_and(|n| n == cable))).ok_or("The virtual cable is missing")?;
        let ic = i.default_input_config().map_err(|e| no("Microphone", e.to_string()))?;
        let oc = o.default_output_config().map_err(|e| no("Virtual cable", e.to_string()))?;
        let ring = Arc::new(Mutex::new(Ring { rate: ic.sample_rate().0 as f32, ..Default::default() }));

        fn rec<T: SizedSample>(d: &cpal::Device, c: &cpal::StreamConfig, ring: Arc<Mutex<Ring>>, level: Arc<AF>, failed: Arc<AtomicBool>) -> Result<cpal::Stream, cpal::BuildStreamError> where f32: FromSample<T> {
            let ch = c.channels as usize;
            d.build_input_stream(c, move |x: &[T], _: &_| {
                let mut r = ring.lock().unwrap();
                let mut peak = 0f32;
                for f in x.chunks_exact(ch) { let s = f.iter().map(|v| f32::from_sample(*v)).sum::<f32>() / ch as f32; peak = peak.max(s.abs()); r.q.push_back(s); }
                let cap = r.rate as usize / 2;
                if r.q.len() > cap { let n = r.q.len() - cap; r.q.drain(..n); }
                level.set(level.get().max(peak));
            }, move |_| failed.store(true, Relaxed), None)
        }
        struct Out { ring: Arc<Mutex<Ring>>, mix: Arc<Mutex<Mixer>>, master: Arc<AF>, vol: Arc<AF>, mute: Arc<AtomicBool>, failed: Arc<AtomicBool> }
        fn play<T: SizedSample + FromSample<f32>>(d: &cpal::Device, c: &cpal::StreamConfig, x: Out) -> Result<cpal::Stream, cpal::BuildStreamError> {
            let ch = c.channels as usize;
            let (mut mic, mut gain) = (Vec::<f32>::new(), 0f32);
            let Out { ring, mix, master, vol, mute, failed } = x;
            d.build_output_stream(c, move |out: &mut [T], _: &_| {
                let n = out.len() / ch;
                mic.resize(n, 0.0);
                let mut m = mix.lock().unwrap();
                ring.lock().unwrap().pull(&mut mic, m.rate);
                let want = if mute.load(Relaxed) { 0.0 } else { vol.get() };
                for s in &mut mic { gain += (want - gain) * 0.002; *s *= gain; }
                if want == 0.0 && gain < 1e-4 { mic.fill(0.0); }
                let r = m.render(n, master.get(), &mic);
                for (o, s) in out.chunks_mut(ch).zip(r) { for (i, x) in o.iter_mut().enumerate() { *x = T::from_sample(if i < 2 { s[i] } else { 0.0 }); } }
            }, move |_| failed.store(true, Relaxed), None)
        }
        { let mut m = self.mix.lock().unwrap(); m.voices.clear(); m.rate = oc.sample_rate().0 as f32; }
        let (c, r, l, f) = (ic.config(), ring.clone(), self.level.clone(), failed.clone());
        let is = match ic.sample_format() {
            F::F32 => rec::<f32>(&i, &c, r, l, f), F::I16 => rec::<i16>(&i, &c, r, l, f), F::I32 => rec::<i32>(&i, &c, r, l, f), F::U16 => rec::<u16>(&i, &c, r, l, f), F::U8 => rec::<u8>(&i, &c, r, l, f),
            x => return Err(format!("Microphone format {x} is not supported")),
        }.map_err(|e| no("Microphone", e.to_string()))?;
        let x = Out { ring, mix: self.mix.clone(), master: master.clone(), vol: self.vol.clone(), mute: self.mute.clone(), failed: failed.clone() };
        let c = oc.config();
        let os = match oc.sample_format() {
            F::F32 => play::<f32>(&o, &c, x), F::I16 => play::<i16>(&o, &c, x), F::I32 => play::<i32>(&o, &c, x), F::U16 => play::<u16>(&o, &c, x), F::U8 => play::<u8>(&o, &c, x),
            x => return Err(format!("Virtual cable format {x} is not supported")),
        }.map_err(|e| no("Virtual cable", e.to_string()))?;
        is.play().map_err(|e| no("Microphone", e.to_string()))?;
        os.play().map_err(|e| no("Virtual cable", e.to_string()))?;
        Ok((is, os))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn par(v: f32, hp: f32, lp: f32, rv: f32) -> Arc<Params> {
        Arc::new(Params { volume: AF::new(v), hp: AF::new(hp), lp: AF::new(lp), reverb: AF::new(rv), room: AF::new(1.0), looped: AtomicBool::new(false) })
    }
    fn tone(hz: f32, rate: u32, secs: f32) -> Arc<Clip> {
        let n = (rate as f32 * secs) as usize;
        Arc::new(Clip { rate, pcm: (0..n).flat_map(|i| { let s = ((i as f64 * hz as f64 * std::f64::consts::TAU / rate as f64).sin() * 9830.0) as i16; [s, s] }).collect() })
    }
    fn rms(hz: f32, src: u32, p: Arc<Params>) -> f32 {
        let mut m = Mixer::new(48000.0);
        m.voices.push(Voice::new(1, tone(hz, src, 1.0), p, 48000.0));
        m.render(9600, 1.0, &[]);
        let o = m.render(19200, 1.0, &[]);
        (o.iter().map(|f| f[0] * f[0]).sum::<f32>() / o.len() as f32).sqrt()
    }
    fn db(a: f32, b: f32) -> f32 { 20.0 * (a / b).log10() }
    #[test]
    fn filters_and_volume() {
        let base = rms(1000.0, 48000, par(1.0, HP_OFF, LP_OFF, 0.0));
        assert!((base - 0.3 / 2f32.sqrt()).abs() < 0.003, "{base}");
        assert!(db(rms(1000.0, 44100, par(1.0, HP_OFF, LP_OFF, 0.0)), base).abs() < 0.2);
        assert!((db(rms(1000.0, 48000, par(0.5, HP_OFF, LP_OFF, 0.0)), base) + 6.0).abs() < 0.2);
        assert!((db(rms(1000.0, 48000, par(1.0, 1000.0, LP_OFF, 0.0)), base) + 3.0).abs() < 0.3);
        assert!((db(rms(250.0, 48000, par(1.0, 1000.0, LP_OFF, 0.0)), base) + 24.0).abs() < 1.0);
        assert!((db(rms(4000.0, 48000, par(1.0, HP_OFF, 1000.0, 0.0)), base) + 24.0).abs() < 1.6);
    }
    fn tail(rv: f32) -> f32 {
        let mut m = Mixer::new(48000.0);
        m.voices.push(Voice::new(1, tone(500.0, 48000, 0.2), par(1.0, HP_OFF, LP_OFF, rv), 48000.0));
        let mut t = 0;
        while !m.voices.is_empty() && t < 48000 * 30 { m.render(480, 1.0, &[]); t += 480; }
        t as f32 / 48000.0
    }
    #[test]
    fn reverb_tail_ends() {
        assert!(tail(0.0) < 0.25);
        let t = tail(0.8);
        assert!(t > 0.7 && t < 10.0, "{t}");
    }
    #[test]
    fn limiter_holds() {
        let mut m = Mixer::new(48000.0);
        for i in 0..20 { m.voices.push(Voice::new(i, tone(440.0, 48000, 1.0), par(2.0, HP_OFF, LP_OFF, 0.0), 48000.0)); }
        let p = m.render(24000, 1.0, &[]).iter().map(|f| f[0].abs()).fold(0.0, f32::max);
        assert!(p <= 0.951 && p > 0.9, "{p}");
    }
    #[test]
    fn stop_fades() {
        let mut m = Mixer::new(48000.0);
        m.voices.push(Voice::new(1, tone(440.0, 48000, 5.0), par(1.0, HP_OFF, LP_OFF, 0.9), 48000.0));
        m.render(4800, 1.0, &[]);
        m.voices[0].stopping = true;
        m.render(4800, 1.0, &[]);
        assert!(m.voices.is_empty());
    }
    #[test]
    fn mic_survives_clock_drift() {
        // Mik 44,1 kHz yang jamnya 0,2% lebih cepat, dibaca pada 48 kHz selama 20 detik
        let mut r = Ring { rate: 44100.0, ..Default::default() };
        let (mut k, mut owed, mut bad, mut worst) = (0u32, 0f64, 0, 0usize);
        for b in 0..2000 {
            owed += 480.0 * 44100.0 * 1.002 / 48000.0;
            while owed >= 1.0 { r.q.push_back((k as f32 * 440.0 * std::f32::consts::TAU / 44100.0).sin() * 0.5); k += 1; owed -= 1.0; }
            let mut o = [0f32; 480];
            r.pull(&mut o, 48000.0);
            if b > 50 { worst = worst.max(r.q.len()); bad += o.windows(2).filter(|w| (w[1] - w[0]).abs() > 0.04).count(); }
        }
        assert_eq!(bad, 0);
        assert!((worst as f32) < 44100.0 * 0.06, "{worst}");
    }
}
