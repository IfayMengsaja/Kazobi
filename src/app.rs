//! Keadaan bersama: setelan tersimpan, keadaan OBS terkini, dan HP yang tersambung.
use crate::audio::{decode, Clip, Engine, Params, AF, HP_OFF, LP_OFF};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::{BTreeSet, HashMap};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::Relaxed};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Instant;
use tokio::sync::{broadcast, Notify};

#[derive(Serialize, Deserialize, Clone)]
pub struct Device { pub id: u32, pub name: String, pub token: String }

#[derive(Serialize, Deserialize, Clone)]
#[serde(default)]
pub struct Sound { pub id: u32, pub name: String, pub icon: u8, pub art: Option<String>, pub file: String, pub volume: f32, pub hp: f32, pub lp: f32, pub reverb: f32, pub room: u8, pub looped: bool, pub retrigger: bool }
impl Default for Sound {
    fn default() -> Self { Self { id: 0, name: String::new(), icon: 0, art: None, file: String::new(), volume: 1.0, hp: HP_OFF, lp: LP_OFF, reverb: 0.0, room: 1, looped: false, retrigger: true } }
}

#[derive(Serialize, Deserialize, Clone)]
#[serde(default)]
pub struct Config {
    pub port: u16, pub next_id: u32, pub devices: Vec<Device>, pub hidden: BTreeSet<String>, pub previews: bool,
    pub obs_port: Option<u16>, pub obs_password: Option<String>, pub mic: Option<String>, pub out: Option<String>, pub addr: Option<String>, pub master: f32, pub sounds: Vec<Sound>,
    pub voice: bool, pub voice_mic: Option<String>, pub voice_cable: Option<String>, pub voice_vol: f32,
    pub faded: BTreeSet<String>, // sisa versi lama: scene yang transisinya perlu dikembalikan ke OBS
}
impl Default for Config {
    fn default() -> Self { Self { port: 7373, next_id: 1, devices: vec![], hidden: Default::default(), previews: true, obs_port: None, obs_password: None, mic: None, out: None, addr: None, master: 0.8, sounds: vec![], voice: false, voice_mic: None, voice_cable: None, voice_vol: 1.0, faded: Default::default() } }
}

#[derive(Clone)]
pub struct Scene { pub name: String }

#[derive(Default)]
pub struct Live {
    pub obs: &'static str, // ok | closed | disabled | auth | version
    pub obs_ver: String, pub obs_ms: Option<u32>, pub scenes: Vec<Scene>, pub cur: String,
    pub mics: Vec<(String, bool)>, pub desktop: Option<(String, bool)>, pub heard: &'static str, pub stream: bool, pub rec: bool,
    pub thumbs: HashMap<String, Arc<str>>,
}

pub struct Conn { pub dev: u32, pub ms: Option<u32>, pub ack: u64, pub vis: bool, pub admin: bool }

#[derive(Clone)]
pub enum Ev { State, Raw(Arc<str>), Kick(u32) }

pub struct App {
    pub dir: PathBuf, pub port: u16, pub cfg: Mutex<Config>, pub live: Mutex<Live>, pub obs: Mutex<Option<crate::obs::Obs>>,
    pub obs_retry: Notify, pub resync: Mutex<Option<Arc<Notify>>>, pub host: String, pub thumb_now: Notify, pub ev: broadcast::Sender<Ev>, pub rev: AtomicU64, pub conns: Mutex<HashMap<u64, Conn>>,
    pub engine: OnceLock<Engine>, pub clips: Mutex<HashMap<u32, (Arc<Clip>, Arc<Params>)>>, pub broken: Mutex<BTreeSet<u32>>,
    pub pair: Mutex<Pair>, pub dirty: AtomicBool, pub addrs: Mutex<Vec<(String, String)>>,
    pub meter: AtomicBool,
}
pub struct Pair { pub key: String, pub pin: String, fails: u32, until: Option<Instant> }

pub fn random_hex(n: usize) -> String {
    let mut b = vec![0u8; n];
    getrandom::fill(&mut b).expect("rng");
    b.iter().map(|x| format!("{x:02x}")).collect()
}
fn random_pin() -> String {
    let mut b = [0u8; 4];
    getrandom::fill(&mut b).expect("rng");
    format!("{:06}", u32::from_le_bytes(b) % 1_000_000)
}
fn same(a: &str, b: &str) -> bool { a.len() == b.len() && a.bytes().zip(b.bytes()).fold(0, |s, (x, y)| s | (x ^ y)) == 0 }
pub fn clean(s: &str, max: usize) -> String { s.chars().filter(|c| !c.is_control()).take(max).collect::<String>().trim().to_string() }

pub fn data_dir() -> PathBuf {
    if let Some(p) = std::env::var_os("KAZOBI_DATA_DIR") { return p.into(); }
    let base = std::env::var_os("APPDATA").map(PathBuf::from).or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".config"))).unwrap_or_else(|| ".".into());
    base.join("Kazobi")
}

pub fn load_config(dir: &std::path::Path) -> Config {
    let p = dir.join("config.json");
    match std::fs::read_to_string(&p) {
        Ok(s) => serde_json::from_str(&s).unwrap_or_else(|_| { let _ = std::fs::rename(&p, dir.join("config.broken.json")); Config::default() }),
        Err(_) => Config::default(),
    }
}

impl App {
    pub fn new(dir: PathBuf, port: u16, cfg: Config) -> Arc<Self> {
        let (ev, _) = broadcast::channel(512);
        Arc::new(Self {
            dir, port, cfg: Mutex::new(cfg), live: Mutex::new(Live { obs: "closed", ..Default::default() }), obs: Mutex::new(None), obs_retry: Notify::new(), resync: Mutex::new(None), host: std::env::var("COMPUTERNAME").unwrap_or_else(|_| "Laptop".into()), thumb_now: Notify::new(), ev,
            rev: AtomicU64::new(1), conns: Default::default(), engine: OnceLock::new(), clips: Default::default(), broken: Default::default(),
            pair: Mutex::new(Pair { key: random_hex(10), pin: random_pin(), fails: 0, until: None }), dirty: AtomicBool::new(false), addrs: Default::default(), meter: AtomicBool::new(false),
        })
    }
    pub fn bump(&self) { self.rev.fetch_add(1, Relaxed); let _ = self.ev.send(Ev::State); }
    pub fn raw(&self, v: Value) { let _ = self.ev.send(Ev::Raw(v.to_string().into())); }
    pub fn live(&self, f: impl FnOnce(&mut Live) -> bool) { let ch = f(&mut self.live.lock().unwrap()); if ch { self.bump(); } }
    pub fn save(&self) { self.dirty.store(true, Relaxed); }
    pub fn flush(&self) {
        if !self.dirty.swap(false, Relaxed) { return; }
        let s = serde_json::to_string_pretty(&*self.cfg.lock().unwrap()).unwrap();
        let tmp = self.dir.join("config.tmp");
        if std::fs::write(&tmp, s).and_then(|_| std::fs::rename(&tmp, self.dir.join("config.json"))).is_err() { self.dirty.store(true, Relaxed); }
    }
    pub fn viewers(&self) -> usize { self.conns.lock().unwrap().values().filter(|c| c.vis).count() }
    pub fn set_thumb(&self, n: &str, img: &str) {
        let m: Arc<str> = json!({"t":"th","n":n,"i":img}).to_string().into();
        { let mut l = self.live.lock().unwrap(); if l.thumbs.get(n) == Some(&m) { return; } l.thumbs.insert(n.into(), m.clone()); }
        let _ = self.ev.send(Ev::Raw(m));
    }
    pub fn engine(&self) -> &Engine { self.engine.get().expect("engine") }

    // ---------- pairing ----------
    /// Kunci dari QR atau PIN ditukar dengan token khusus untuk satu HP.
    pub fn try_pair(&self, key: Option<&str>, pin: Option<&str>, name: &str) -> Result<Device, &'static str> {
        {
            let mut p = self.pair.lock().unwrap();
            let by_key = key.is_some_and(|k| same(k, &p.key));
            if !by_key && pin.is_some() && p.until.is_some_and(|u| u > Instant::now()) { return Err("wait"); }
            let ok = by_key || pin.is_some_and(|k| same(k, &p.pin));
            if !ok {
                if pin.is_some() {
                    p.fails += 1;
                    if p.fails >= 5 { p.fails = 0; p.pin = random_pin(); p.until = Some(Instant::now() + std::time::Duration::from_secs(30)); drop(p); self.bump(); return Err("wait"); }
                }
                return Err("wrong");
            }
            p.fails = 0;
        }
        let d = {
            let mut c = self.cfg.lock().unwrap();
            let id = c.next_id; c.next_id += 1;
            let base = clean(name, 24); let base = if base.is_empty() { "Phone".to_string() } else { base };
            let mut nm = base.clone(); let mut n = 2;
            while c.devices.iter().any(|d| d.name == nm) { nm = format!("{base} {n}"); n += 1; }
            let d = Device { id, name: nm, token: random_hex(16) };
            c.devices.push(d.clone());
            d
        };
        self.save();
        Ok(d)
    }
    pub fn by_token(&self, t: &str) -> Option<Device> { self.cfg.lock().unwrap().devices.iter().find(|d| same(&d.token, t)).cloned() }
    pub fn new_pair(&self) { { let mut p = self.pair.lock().unwrap(); p.key = random_hex(10); p.pin = random_pin(); } self.bump(); }

    // ---------- soundboard ----------
    pub fn params(s: &Sound) -> Arc<Params> {
        Arc::new(Params { volume: AF::new(s.volume), hp: AF::new(s.hp), lp: AF::new(s.lp), reverb: AF::new(s.reverb), room: AF::new(s.room as f32), looped: AtomicBool::new(s.looped) })
    }
    pub fn load_sounds(&self) {
        let list = self.cfg.lock().unwrap().sounds.clone();
        for s in list {
            let ext = s.file.rsplit('.').next().unwrap_or("").to_string();
            match std::fs::read(self.dir.join("sounds").join(&s.file)).map_err(|e| e.to_string()).and_then(|b| decode(b, &ext)) {
                Ok(c) => { self.clips.lock().unwrap().insert(s.id, (Arc::new(c), Self::params(&s))); }
                Err(_) => { self.broken.lock().unwrap().insert(s.id); }
            }
            self.bump();
        }
    }
    pub fn add_sound(&self, name: &str, bytes: Vec<u8>) -> Result<u32, String> {
        let (stem, ext) = name.rsplit_once('.').unwrap_or((name, ""));
        let ext: String = ext.chars().filter(|c| c.is_ascii_alphanumeric()).take(5).collect::<String>().to_lowercase();
        let clip = decode(bytes.clone(), &ext)?;
        let stem = clean(&stem.replace('_', " "), 40);
        let s = {
            let mut c = self.cfg.lock().unwrap();
            let id = c.next_id; c.next_id += 1;
            let k = c.sounds.len();
            Sound { id, name: if stem.is_empty() { format!("Sound {id}") } else { stem }, icon: (k % 12) as u8, file: format!("{id}.{}", if ext.is_empty() { "audio" } else { &ext }), retrigger: clip.seconds() < 6.0, ..Default::default() }
        };
        let d = self.dir.join("sounds");
        std::fs::create_dir_all(&d).and_then(|_| std::fs::write(d.join(&s.file), bytes)).map_err(|e| format!("Could not save the file: {e}"))?;
        self.clips.lock().unwrap().insert(s.id, (Arc::new(clip), Self::params(&s)));
        let id = s.id;
        self.cfg.lock().unwrap().sounds.push(s);
        self.save(); self.bump();
        Ok(id)
    }
    pub fn set_art(&self, id: u32, b: &[u8]) -> Result<(), String> {
        let ext = if b.starts_with(b"RIFF") && b.get(8..12) == Some(b"WEBP") { "webp" } else if b.starts_with(b"\x89PNG") { "png" } else if b.starts_with(b"\xff\xd8\xff") { "jpg" } else { return Err("This image could not be read.".into()) };
        if b.len() > 1_000_000 { return Err("This image is too large.".into()); }
        let d = self.dir.join("sounds");
        let name = format!("{}.{ext}", random_hex(16));
        std::fs::write(d.join(&name), b).map_err(|e| format!("Could not save the image: {e}"))?;
        let mut c = self.cfg.lock().unwrap();
        let Some(s) = c.sounds.iter_mut().find(|s| s.id == id) else { let _ = std::fs::remove_file(d.join(name)); return Err("That sound no longer exists.".into()) };
        if let Some(o) = s.art.replace(name) { let _ = std::fs::remove_file(d.join(o)); }
        drop(c); self.save(); self.bump();
        Ok(())
    }
    pub fn del_sound(&self, id: u32) {
        self.engine().stop(Some(id));
        self.clips.lock().unwrap().remove(&id);
        self.broken.lock().unwrap().remove(&id);
        let mut c = self.cfg.lock().unwrap();
        if let Some(i) = c.sounds.iter().position(|s| s.id == id) { let s = c.sounds.remove(i); for f in std::iter::once(s.file).chain(s.art) { let _ = std::fs::remove_file(self.dir.join("sounds").join(f)); } }
        drop(c); self.save(); self.bump();
    }
    pub fn patch_sound(&self, v: &Value) {
        let Some(id) = v["id"].as_u64() else { return };
        let f = |k: &str, a: f32, b: f32| v[k].as_f64().map(|x| (x as f32).clamp(a, b));
        let mut c = self.cfg.lock().unwrap();
        let Some(s) = c.sounds.iter_mut().find(|s| s.id as u64 == id) else { return };
        if let Some(x) = v["name"].as_str() { let x = clean(x, 40); if !x.is_empty() { s.name = x; } }
        if let Some(x) = f("volume", 0.0, 2.0) { s.volume = x; }
        if let Some(x) = f("hp", HP_OFF, 4000.0) { s.hp = x; }
        if let Some(x) = f("lp", 200.0, LP_OFF) { s.lp = x; }
        if let Some(x) = f("reverb", 0.0, 1.0) { s.reverb = x; }
        if let Some(x) = f("room", 0.0, 2.0) { s.room = x as u8; }
        if let Some(x) = f("icon", 0.0, 11.0) { s.icon = x as u8; if let Some(o) = s.art.take() { let _ = std::fs::remove_file(self.dir.join("sounds").join(o)); } }
        if let Some(x) = v["looped"].as_bool() { s.looped = x; }
        if let Some(x) = v["retrigger"].as_bool() { s.retrigger = x; }
        let s = s.clone(); drop(c);
        if let Some((_, p)) = self.clips.lock().unwrap().get(&s.id) {
            p.volume.set(s.volume); p.hp.set(s.hp); p.lp.set(s.lp); p.reverb.set(s.reverb); p.room.set(s.room as f32); p.looped.store(s.looped, Relaxed);
        }
        self.save(); self.bump();
    }
    pub fn order_sounds(&self, ids: Vec<u64>) {
        self.cfg.lock().unwrap().sounds.sort_by_key(|s| ids.iter().position(|i| *i == s.id as u64).unwrap_or(usize::MAX));
        self.save(); self.bump();
    }
    pub fn play(&self, id: u32) {
        let re = self.cfg.lock().unwrap().sounds.iter().find(|s| s.id == id).map(|s| s.retrigger).unwrap_or(true);
        if !re && self.engine().is_playing(id) { return self.engine().stop(Some(id)); }
        let hit = self.clips.lock().unwrap().get(&id).cloned();
        if let Some((c, p)) = hit { self.engine().play(id, c, p); }
    }

    // ---------- isi layar ----------
    fn mic<'a>(l: &'a Live, c: &Config) -> Option<&'a (String, bool)> { if l.obs != "ok" { return None; } c.mic.as_ref().and_then(|m| l.mics.iter().find(|x| &x.0 == m)).or(l.mics.first()) }
    pub fn mic_name(&self) -> Option<String> { let c = self.cfg.lock().unwrap(); let l = self.live.lock().unwrap(); Self::mic(&l, &c).map(|m| m.0.clone()) }

    pub fn voice_want(c: &Config) -> crate::audio::VoiceWant { crate::audio::VoiceWant { on: c.voice, mic: c.voice_mic.clone(), cable: c.voice_cable.clone() } }
    /// Satu tombol mik mengatur OBS dan Discord sekaligus.
    pub fn mic_muted(&self) -> Option<bool> {
        let v = &self.engine().voice;
        if v.live.load(Relaxed) { return Some(v.mute.load(Relaxed)); }
        let c = self.cfg.lock().unwrap(); let l = self.live.lock().unwrap();
        Self::mic(&l, &c).map(|m| m.1)
    }

    pub fn state(&self, admin: bool) -> String {
        let rev = self.rev.load(Relaxed);
        let muted = self.mic_muted();
        let voice = self.engine().voice.info.lock().unwrap().clone();
        let c = self.cfg.lock().unwrap();
        let info = self.engine().info.lock().unwrap().clone();
        let clips = self.clips.lock().unwrap();
        let broken = self.broken.lock().unwrap();
        let sounds: Vec<Value> = c.sounds.iter().map(|s| {
            let dur = clips.get(&s.id).map(|x| x.0.seconds());
            let mut v = json!({"id":s.id,"name":s.name,"icon":s.icon,"art":s.art,"dur":dur,"broken":broken.contains(&s.id),"looped":s.looped});
            if admin { let m = v.as_object_mut().unwrap(); for (k, x) in [("volume", json!(s.volume)), ("hp", json!(s.hp)), ("lp", json!(s.lp)), ("reverb", json!(s.reverb)), ("room", json!(s.room)), ("retrigger", json!(s.retrigger))] { m.insert(k.into(), x); } }
            v
        }).collect();
        drop(clips); drop(broken);
        let l = self.live.lock().unwrap();
        let scenes: Vec<Value> = l.scenes.iter().filter(|s| admin || !c.hidden.contains(&s.name)).map(|s| json!({"n":s.name,"hidden":c.hidden.contains(&s.name)})).collect();
        let mut v = json!({"t":"state","rev":rev,"obs":l.obs,"scenes":scenes,"cur":l.cur,"stream":l.stream,"rec":l.rec,"mic":muted.map(|m| json!({"n":Self::mic(&l, &c).map(|m| &m.0),"muted":m})),
            "sounds":sounds,"master":self.engine().master.get(),"audio_ok":info.error.is_none(),"previews":c.previews,"obs_ver":l.obs_ver,"host":self.host,"ver":env!("CARGO_PKG_VERSION")});
        if admin {
            let conns = self.conns.lock().unwrap();
            let p = self.pair.lock().unwrap();
            let devs: Vec<Value> = c.devices.iter().map(|d| {
                let on: Vec<&Conn> = conns.values().filter(|x| !x.admin && x.dev == d.id).collect();
                json!({"id":d.id,"name":d.name,"on":!on.is_empty(),"ms":on.iter().filter_map(|x| x.ms).min(),"synced":on.iter().any(|x| x.ack >= rev),"vis":on.iter().any(|x| x.vis)})
            }).collect();
            let addrs = self.addrs.lock().unwrap().clone();
            let ip = c.addr.clone().filter(|a| addrs.iter().any(|x| &x.0 == a)).or(addrs.first().map(|a| a.0.clone()));
            let url = ip.as_ref().map(|i| format!("http://{i}:{}/", self.port));
            let qr = url.as_ref().and_then(|u| qrcode::QrCode::new(format!("{u}#p={}", p.key)).ok()).map(|q| json!({"w":q.width(),"d":q.to_colors().iter().map(|c| if *c == qrcode::Color::Dark { '1' } else { '0' }).collect::<String>()}));
            let o = v.as_object_mut().unwrap();
            for (k, x) in [("obs_ms", json!(l.obs_ms)), ("devices", json!(devs)), ("pin", json!(p.pin)), ("url", json!(url)), ("ip", json!(ip)), ("addrs", json!(addrs)), ("qr", json!(qr)), ("port", json!(self.port)),
                ("mics", json!(l.mics.iter().map(|m| &m.0).collect::<Vec<_>>())), ("desktop", json!(l.desktop.as_ref().map(|d| json!({"n":d.0,"muted":d.1})))), ("audio", json!(info)), ("out", json!(c.out)), ("manual", json!(c.obs_password.is_some())), ("heard", json!(l.heard)), ("voice", json!({"on":c.voice,"vol":c.voice_vol,"want_mic":c.voice_mic,"want_cable":c.voice_cable,"info":voice}))] { o.insert(k.into(), x); }
        }
        v.to_string()
    }
}
