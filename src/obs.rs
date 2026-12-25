//! Klien obs-websocket v5. Hanya berjalan di laptop, sehingga password OBS tidak pernah keluar ke jaringan.
use crate::app::{App, Scene};
use base64::{engine::general_purpose::STANDARD as B64, Engine as _};
use futures_util::{SinkExt, StreamExt};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::{collections::HashMap, path::PathBuf, sync::atomic::{AtomicU64, Ordering::Relaxed}, sync::{Arc, Mutex}, time::{Duration, Instant}};
use tokio::sync::{mpsc, oneshot, Notify};
use tokio_tungstenite::tungstenite::Message;

pub struct Creds { pub port: u16, pub password: String, pub enabled: Option<bool> }

fn obs_dir() -> Option<PathBuf> {
    if let Ok(p) = std::env::var("KAZOBI_OBS_DIR") { return Some(p.into()); }
    #[cfg(windows)]
    { std::env::var_os("APPDATA").map(|p| PathBuf::from(p).join("obs-studio")) }
    #[cfg(not(windows))]
    { std::env::var_os("HOME").map(|p| PathBuf::from(p).join(".config/obs-studio")) }
}

/// Membaca port dan password langsung dari setelan OBS di laptop ini, jadi pengguna tidak perlu mengetiknya.
pub fn find_creds() -> Option<Creds> {
    let dir = obs_dir()?;
    if let Some(v) = std::fs::read_to_string(dir.join("plugin_config/obs-websocket/config.json")).ok().and_then(|s| serde_json::from_str::<Value>(&s).ok()) {
        let auth = v["auth_required"].as_bool().unwrap_or(true);
        return Some(Creds {
            port: v["server_port"].as_u64().unwrap_or(4455) as u16,
            password: if auth { v["server_password"].as_str().unwrap_or("").into() } else { String::new() },
            enabled: v["server_enabled"].as_bool(),
        });
    }
    // OBS lama menyimpannya di global.ini
    let ini = std::fs::read_to_string(dir.join("global.ini")).ok()?;
    let mut m = HashMap::new();
    let mut on = false;
    for l in ini.lines().map(|l| l.trim_start_matches('\u{feff}').trim()) {
        if l.starts_with('[') { on = l == "[OBSWebSocket]"; } else if on { if let Some((k, v)) = l.split_once('=') { m.insert(k.to_string(), v.to_string()); } }
    }
    if m.is_empty() { return None; }
    let auth = m.get("AuthRequired").is_none_or(|v| v != "false");
    Some(Creds {
        port: m.get("ServerPort").and_then(|v| v.parse().ok()).unwrap_or(4455),
        password: if auth { m.remove("ServerPassword").unwrap_or_default() } else { String::new() },
        enabled: m.get("ServerEnabled").map(|v| v == "true"),
    })
}

pub fn auth_string(password: &str, salt: &str, challenge: &str) -> String {
    let secret = B64.encode(Sha256::digest(format!("{password}{salt}")));
    B64.encode(Sha256::digest(format!("{secret}{challenge}")))
}

type Pending = Arc<Mutex<HashMap<String, oneshot::Sender<Result<Value, String>>>>>;

#[derive(Clone)]
pub struct Obs { tx: mpsc::UnboundedSender<Message>, pending: Pending, next: Arc<AtomicU64> }
impl Obs {
    pub async fn call(&self, kind: &str, data: Value) -> Result<Value, String> {
        let id = self.next.fetch_add(1, Relaxed).to_string();
        let (tx, rx) = oneshot::channel();
        self.pending.lock().unwrap().insert(id.clone(), tx);
        let m = json!({"op":6,"d":{"requestType":kind,"requestId":id,"requestData":data}}).to_string();
        self.tx.send(Message::Text(m.into())).map_err(|_| "OBS disconnected".to_string())?;
        match tokio::time::timeout(Duration::from_secs(5), rx).await {
            Ok(Ok(r)) => r,
            Ok(Err(_)) => Err("OBS disconnected".into()),
            Err(_) => { self.pending.lock().unwrap().remove(&id); Err("OBS is not responding".into()) }
        }
    }
}

pub async fn run(app: Arc<App>) {
    let mut wait;
    loop {
        let found = find_creds();
        let (man_port, man_pass) = { let c = app.cfg.lock().unwrap(); (c.obs_port, c.obs_password.clone()) };
        let port = man_port.or(found.as_ref().map(|c| c.port)).unwrap_or(4455);
        let pass = man_pass.or(found.as_ref().map(|c| c.password.clone())).unwrap_or_default();
        let why = session(&app, port, &pass).await;
        *app.obs.lock().unwrap() = None;
        let status = match why {
            End::Auth => "auth",
            End::Version => "version",
            End::Refused => match &found { Some(c) if c.enabled == Some(false) => "disabled", _ => "closed" },
            End::Lost => "closed",
        };
        // Password salah: jangan mencoba terus-menerus
        wait = if status == "auth" { 10 } else { 2 };
        app.live(|l| { if l.obs != status { l.obs = status; true } else { false } });
        app.live(|l| { l.stream = false; l.rec = false; l.obs_ms = None; false });
        tokio::select! { _ = tokio::time::sleep(Duration::from_secs(wait)) => {}, _ = app.obs_retry.notified() => {} }
    }
}

enum End { Refused, Auth, Version, Lost }

async fn session(app: &Arc<App>, port: u16, pass: &str) -> End {
    let conn = tokio_tungstenite::connect_async(format!("ws://127.0.0.1:{port}"));
    let ws = match tokio::time::timeout(Duration::from_secs(4), conn).await { Ok(Ok((w, _))) => w, _ => return End::Refused };
    let (mut sink, mut stream) = ws.split();
    let (tx, mut rx) = mpsc::unbounded_channel::<Message>();
    let obs = Obs { tx, pending: Default::default(), next: Default::default() };
    let refresh = Arc::new(Notify::new());
    let mut jobs = tokio::task::JoinSet::new();
    let mut ready = false;
    let end = loop {
        tokio::select! {
            Some(m) = rx.recv() => if sink.send(m).await.is_err() { break End::Lost },
            _ = tokio::time::sleep(Duration::from_secs(8)), if !ready => break End::Refused,
            Some(r) = jobs.join_next(), if ready => { let _ = r; break End::Lost }
            m = stream.next() => {
                let text = match m {
                    Some(Ok(Message::Text(t))) => t,
                    Some(Ok(Message::Close(Some(c)))) => break match u16::from(c.code) { 4009 => End::Auth, 4010 => End::Version, _ => End::Lost },
                    Some(Ok(Message::Close(None))) | Some(Err(_)) | None => break End::Lost,
                    _ => continue,
                };
                let Ok(v) = serde_json::from_str::<Value>(&text) else { continue };
                let d = &v["d"];
                match v["op"].as_u64() {
                    Some(0) => {
                        // General, Config, Scenes, Inputs, Outputs, Ui
                        let mut id = json!({"rpcVersion":1,"eventSubscriptions":1|2|4|8|64|1024});
                        if let (Some(c), Some(s)) = (d["authentication"]["challenge"].as_str(), d["authentication"]["salt"].as_str()) { id["authentication"] = auth_string(pass, s, c).into(); }
                        if sink.send(Message::Text(json!({"op":1,"d":id}).to_string().into())).await.is_err() { break End::Lost }
                    }
                    Some(2) => {
                        ready = true;
                        *app.obs.lock().unwrap() = Some(obs.clone());
                        *app.resync.lock().unwrap() = Some(refresh.clone());
                        jobs.spawn(sync_loop(app.clone(), obs.clone(), refresh.clone()));
                        jobs.spawn(heartbeat(app.clone(), obs.clone()));
                        jobs.spawn(thumbs(app.clone(), obs.clone()));
                    }
                    Some(5) => event(app, d, &refresh),
                    Some(7) => if let Some(t) = d["requestId"].as_str().and_then(|i| obs.pending.lock().unwrap().remove(i)) {
                        let ok = d["requestStatus"]["result"].as_bool().unwrap_or(false);
                        let _ = t.send(if ok { Ok(d["responseData"].clone()) } else { Err(d["requestStatus"]["comment"].as_str().unwrap_or("OBS refused the request").to_string()) });
                    },
                    _ => {}
                }
            }
        }
    };
    jobs.abort_all();
    end
}

fn event(app: &Arc<App>, d: &Value, refresh: &Notify) {
    let e = &d["eventData"];
    match d["eventType"].as_str().unwrap_or("") {
        "CurrentProgramSceneChanged" => { let n = e["sceneName"].as_str().unwrap_or("").to_string(); app.live(|l| if l.cur != n { l.cur = n; true } else { false }); app.thumb_now.notify_one(); }
        "SceneListChanged" | "SceneCreated" | "SceneRemoved" | "CurrentSceneCollectionChanged" | "InputCreated" | "InputRemoved" | "InputNameChanged" | "InputSettingsChanged" => refresh.notify_one(),
        "SceneNameChanged" => {
            // Ganti nama tetap membawa setelan "sembunyikan dari HP"
            if let (Some(o), Some(n)) = (e["oldSceneName"].as_str(), e["sceneName"].as_str()) {
                { let mut c = app.cfg.lock().unwrap(); if c.hidden.remove(o) { c.hidden.insert(n.into()); } if c.faded.remove(o) { c.faded.insert(n.into()); } }
                app.save();
            }
            refresh.notify_one();
        }
        "InputMuteStateChanged" => {
            let (n, m) = (e["inputName"].as_str().unwrap_or("").to_string(), e["inputMuted"].as_bool().unwrap_or(false));
            if app.mic_name().as_deref() == Some(n.as_str()) { app.engine().voice.mute.store(m, Relaxed); }
            app.live(|l| match l.mics.iter_mut().find(|x| x.0 == n) { Some(x) => { x.1 = m; true } None => { if l.desktop.as_ref().is_some_and(|x| x.0 == n) { l.desktop = Some((n, m)); true } else { false } } });
        }
        "StreamStateChanged" => { let a = e["outputActive"].as_bool().unwrap_or(false); app.live(|l| { l.stream = a; true }); }
        "RecordStateChanged" => { let a = e["outputActive"].as_bool().unwrap_or(false); app.live(|l| { l.rec = a; true }); }
        _ => {}
    }
}

/// Membaca ulang seluruh daftar scene setiap kali ada perubahan di OBS.
async fn sync_loop(app: Arc<App>, obs: Obs, refresh: Arc<Notify>) {
    loop {
        // Saat OBS baru dibuka atau berganti koleksi, permintaan bisa ditolak sebentar: ulangi.
        let mut tries = 0;
        while let Err(e) = sync(&app, &obs).await {
            tries += 1;
            if tries > 30 || e == "OBS disconnected" { return; }
            tokio::time::sleep(Duration::from_millis(500)).await;
        }
        refresh.notified().await;
        tokio::time::sleep(Duration::from_millis(60)).await; // gabungkan rentetan event
    }
}

async fn sync(app: &Arc<App>, obs: &Obs) -> Result<(), String> {
    let ver = obs.call("GetVersion", json!({})).await?;
    let s = obs.call("GetSceneList", json!({})).await?;
    // OBS mengirim urutan dari bawah ke atas
    let mut scenes: Vec<Scene> = s["scenes"].as_array().ok_or("no scenes")?.iter().filter_map(|x| x["sceneName"].as_str()).map(|n| Scene { name: n.into() }).collect();
    scenes.reverse();
    let cur = s["currentProgramSceneName"].as_str().unwrap_or("").to_string();
    let sp = obs.call("GetSpecialInputs", json!({})).await?;
    let inputs = obs.call("GetInputList", json!({})).await?;
    // Apakah OBS menangkap suara Kazobi lewat "Application Audio Capture", dan apakah program yang dipilih benar?
    let exe = std::env::current_exe().ok().and_then(|p| p.file_name().map(|n| n.to_string_lossy().to_lowercase())).unwrap_or_default();
    let mut heard = "";
    for i in inputs["inputs"].as_array().into_iter().flatten().filter(|i| i["unversionedInputKind"] == "wasapi_process_output_capture") {
        let w = obs.call("GetInputSettings", json!({"inputName": i["inputName"]})).await.ok().and_then(|r| r["inputSettings"]["window"].as_str().map(|s| s.to_lowercase())).unwrap_or_default();
        if w.ends_with(&format!(":{exe}")) { heard = "app"; } else if heard.is_empty() && w.starts_with("kazobi:") { heard = "wrong"; }
    }
    let mut names: Vec<String> = ["mic1", "mic2", "mic3", "mic4"].iter().filter_map(|k| sp[*k].as_str().map(Into::into)).collect();
    for i in inputs["inputs"].as_array().into_iter().flatten() {
        if matches!(i["unversionedInputKind"].as_str(), Some("wasapi_input_capture" | "pulse_input_capture" | "coreaudio_input_capture")) {
            if let Some(n) = i["inputName"].as_str() { if !names.iter().any(|x| x == n) { names.push(n.into()); } }
        }
    }
    let muted = |n: String| async move { obs.call("GetInputMute", json!({"inputName": n})).await.ok().and_then(|r| r["inputMuted"].as_bool()) };
    let mut mics = vec![];
    for n in names { if let Some(m) = muted(n.clone()).await { mics.push((n, m)); } }
    let mut desktop = None;
    for k in ["desktop1", "desktop2"] { if desktop.is_none() { if let Some(n) = sp[k].as_str() { desktop = muted(n.into()).await.map(|m| (n.to_string(), m)); } } }
    let st = obs.call("GetStreamStatus", json!({})).await?["outputActive"].as_bool().unwrap_or(false);
    let rec = obs.call("GetRecordStatus", json!({})).await.ok().and_then(|r| r["outputActive"].as_bool()).unwrap_or(false);
    app.live(|l| {
        l.obs = "ok"; l.obs_ver = ver["obsVersion"].as_str().unwrap_or("").into();
        l.thumbs.retain(|k, _| scenes.iter().any(|s| &s.name == k));
        l.scenes = scenes; l.cur = cur; l.mics = mics; l.desktop = desktop; l.heard = heard; l.stream = st; l.rec = rec;
        true
    });
    // Mute selalu menang: jika salah satu sisi sedang dibisukan, sisi lain ikut
    if let Some(n) = app.mic_name() {
        let v = &app.engine().voice;
        let obs_muted = app.live.lock().unwrap().mics.iter().any(|m| m.0 == n && m.1);
        if obs_muted { v.mute.store(true, Relaxed); } else if v.mute.load(Relaxed) { if app.cfg.lock().unwrap().voice { let _ = obs.call("SetInputMute", json!({"inputName":n,"inputMuted":true})).await; } else { v.mute.store(false, Relaxed); } }
    }
    // Versi 1.3 sempat memasang transisi fade per scene. Kembalikan ke setelan asli OBS, sekali saja.
    let old: Vec<String> = app.cfg.lock().unwrap().faded.iter().cloned().collect();
    for s in old {
        if obs.call("SetSceneSceneTransitionOverride", json!({"sceneName":s,"transitionName":null,"transitionDuration":null})).await.is_ok() || !app.live.lock().unwrap().scenes.iter().any(|x| x.name == s) { app.cfg.lock().unwrap().faded.remove(&s); app.save(); }
    }
    app.thumb_now.notify_one();
    Ok(())
}

async fn heartbeat(app: Arc<App>, obs: Obs) {
    loop {
        tokio::time::sleep(Duration::from_secs(4)).await;
        let t = Instant::now();
        if obs.call("GetVersion", json!({})).await.is_err() { return; } // OBS macet atau tertutup: sambung ulang
        let ms = t.elapsed().as_millis() as u32;
        app.live(|l| { l.obs_ms = Some(ms); false });
    }
}

/// Gambar kecil tiap scene. Hanya diambil saat ada layar yang melihatnya, supaya OBS tetap ringan.
async fn thumbs(app: Arc<App>, obs: Obs) {
    let mut round = 0usize;
    loop {
        let on = app.cfg.lock().unwrap().previews && app.viewers() > 0;
        if on {
            let (scenes, cur, missing) = { let l = app.live.lock().unwrap(); let n: Vec<String> = l.scenes.iter().map(|s| s.name.clone()).collect(); let m: Vec<String> = n.iter().filter(|x| !l.thumbs.contains_key(*x)).cloned().collect(); (n, l.cur.clone(), m) };
            let mut list = missing;
            if !list.contains(&cur) && !cur.is_empty() { list.push(cur); }
            // Scene lain disegarkan bergiliran, satu per putaran
            if !scenes.is_empty() { round += 1; let n = scenes[round % scenes.len()].clone(); if !list.contains(&n) { list.push(n); } }
            for n in list {
                let r = obs.call("GetSourceScreenshot", json!({"sourceName": n, "imageFormat":"jpg","imageWidth":320,"imageCompressionQuality":60})).await;
                match r {
                    Ok(v) => if let Some(i) = v["imageData"].as_str() { app.set_thumb(&n, i); },
                    Err(e) if e == "OBS disconnected" => return,
                    Err(_) => {}
                }
            }
        }
        tokio::select! { _ = tokio::time::sleep(Duration::from_secs(4)) => {}, _ = app.thumb_now.notified() => tokio::time::sleep(Duration::from_millis(350)).await }
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn auth_matches_reference() {
        // Dihitung terpisah dengan Python hashlib dari contoh dokumentasi protokol
        let a = super::auth_string("supersecretpassword", "lM1GncleQOaCu9lT1yeUZhFYnqhsLLP1G5lAGo3ixaI=", "+IxH4CnCiqpX1rM9scsNynZzbOe4KhDeYcTNS3PDaeY=");
        assert_eq!(a, "1Ct943GAT+6YQUUX47Ia/ncufilbe6+oD6lY+5kaCu4=");
    }
}
