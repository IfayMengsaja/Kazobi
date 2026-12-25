//! Server web. "/" dari laptop membuka panel laptop, dari perangkat lain membuka remote HP.
use crate::app::{clean, App, Conn, Ev};
use axum::{body::Bytes, extract::{ws::{Message, WebSocket, WebSocketUpgrade}, ConnectInfo, DefaultBodyLimit, Query, State}, http::{header, HeaderMap, StatusCode}, response::{IntoResponse, Response}, routing::{get, post}, Router};
use serde_json::{json, Value};
use std::{collections::HashMap, net::SocketAddr, sync::{atomic::{AtomicU64, Ordering::Relaxed}, Arc}, time::{Duration, Instant}};

type A = State<Arc<App>>;
static CONN: AtomicU64 = AtomicU64::new(1);

fn asset(kind: &'static str, body: &'static [u8], keep: bool) -> Response {
    ([(header::CONTENT_TYPE, kind), (header::CACHE_CONTROL, if keep { "max-age=604800" } else { "no-cache" }), (header::X_FRAME_OPTIONS, "DENY"), (header::X_CONTENT_TYPE_OPTIONS, "nosniff"), (header::REFERRER_POLICY, "no-referrer"),
      (header::CONTENT_SECURITY_POLICY, "default-src 'self'; img-src 'self' data:; style-src 'self' 'unsafe-inline'; connect-src 'self' ws:; frame-ancestors 'none'; base-uri 'none'; form-action 'none'")], body).into_response()
}
macro_rules! file { ($k:expr, $p:expr, $keep:expr) => { get(|| async { asset($k, include_bytes!(concat!("../", $p)), $keep) }) }; }

/// Panel laptop hanya boleh dibuka dari laptop itu sendiri, dan bukan oleh situs web lain di browser yang sama.
fn is_admin(app: &App, peer: SocketAddr, h: &HeaderMap) -> bool {
    let ok = |s: &str| s == format!("127.0.0.1:{}", app.port) || s == format!("localhost:{}", app.port);
    peer.ip().to_canonical().is_loopback()
        && h.get(header::HOST).and_then(|v| v.to_str().ok()).is_some_and(ok)
        && h.get(header::ORIGIN).is_none_or(|o| o.to_str().ok().and_then(|o| o.strip_prefix("http://")).is_some_and(ok))
}

pub fn router(app: Arc<App>) -> Router {
    Router::new()
        .route("/", get(|State(a): A, ConnectInfo(p): ConnectInfo<SocketAddr>, h: HeaderMap| async move {
            if is_admin(&a, p, &h) { asset("text/html; charset=utf-8", include_bytes!("../ui/laptop.html"), false) } else { asset("text/html; charset=utf-8", include_bytes!("../ui/phone.html"), false) }
        }))
        .route("/phone", file!("text/html; charset=utf-8", "ui/phone.html", false))
        .route("/base.css", file!("text/css; charset=utf-8", "ui/base.css", false))
        .route("/base.js", file!("text/javascript; charset=utf-8", "ui/base.js", false))
        .route("/phone.js", file!("text/javascript; charset=utf-8", "ui/phone.js", false))
        .route("/laptop.js", file!("text/javascript; charset=utf-8", "ui/laptop.js", false))
        .route("/pixel.woff2", file!("font/woff2", "assets/pixel.woff2", true))
        .route("/text.woff2", file!("font/woff2", "assets/text.woff2", true))
        .route("/icon.png", file!("image/png", "assets/icon.png", true))
        .route("/app.webmanifest", file!("application/manifest+json", "ui/app.webmanifest", false))
        .route("/ping", get(|| async { "kazobi" }))
        .route("/show", get(|State(a): A, ConnectInfo(p): ConnectInfo<SocketAddr>, h: HeaderMap| async move { if is_admin(&a, p, &h) { crate::win::open_panel(a.port); } "ok" }))
        .route("/ws", get(|w: WebSocketUpgrade, State(a): A| async move { w.max_message_size(64 * 1024).on_upgrade(move |s| phone(a, s)) }))
        .route("/admin", get(|w: WebSocketUpgrade, State(a): A, ConnectInfo(p): ConnectInfo<SocketAddr>, h: HeaderMap| async move {
            if !is_admin(&a, p, &h) { return StatusCode::FORBIDDEN.into_response(); }
            w.on_upgrade(move |s| talk(a, s, None))
        }))
        .route("/art/{name}", get(art))
        .route("/api/art", post(set_art))
        .route("/api/sound", post(upload)).layer(DefaultBodyLimit::max(80 * 1024 * 1024))
        .with_state(app)
}

async fn upload(State(a): A, ConnectInfo(p): ConnectInfo<SocketAddr>, h: HeaderMap, Query(q): Query<HashMap<String, String>>, body: Bytes) -> Response {
    if !is_admin(&a, p, &h) || !h.contains_key("x-kazobi") { return StatusCode::FORBIDDEN.into_response(); }
    let name = q.get("name").cloned().unwrap_or_default();
    match tokio::task::spawn_blocking(move || a.add_sound(&name, body.to_vec())).await {
        Ok(Ok(id)) => axum::Json(json!({"id":id})).into_response(),
        Ok(Err(e)) => (StatusCode::UNPROCESSABLE_ENTITY, e).into_response(),
        Err(_) => (StatusCode::INTERNAL_SERVER_ERROR, "This file could not be read.").into_response(),
    }
}

/// Gambar soundboard. Namanya acak 128-bit, jadi tidak bisa ditebak perangkat lain di jaringan.
async fn art(State(a): A, axum::extract::Path(name): axum::extract::Path<String>) -> Response {
    let kind = match name.split_once('.') {
        Some((h, e)) if h.len() == 32 && h.bytes().all(|b| b.is_ascii_hexdigit()) => match e { "webp" => "image/webp", "png" => "image/png", "jpg" => "image/jpeg", _ => return StatusCode::NOT_FOUND.into_response() },
        _ => return StatusCode::NOT_FOUND.into_response(),
    };
    match std::fs::read(a.dir.join("sounds").join(&name)) {
        Ok(b) => ([(header::CONTENT_TYPE, kind), (header::CACHE_CONTROL, "max-age=31536000, immutable"), (header::X_CONTENT_TYPE_OPTIONS, "nosniff")], b).into_response(),
        Err(_) => StatusCode::NOT_FOUND.into_response(),
    }
}

async fn set_art(State(a): A, ConnectInfo(p): ConnectInfo<SocketAddr>, h: HeaderMap, Query(q): Query<HashMap<String, String>>, body: Bytes) -> Response {
    if !is_admin(&a, p, &h) || !h.contains_key("x-kazobi") { return StatusCode::FORBIDDEN.into_response(); }
    match a.set_art(q.get("id").and_then(|i| i.parse().ok()).unwrap_or(0), &body) { Ok(()) => "ok".into_response(), Err(e) => (StatusCode::UNPROCESSABLE_ENTITY, e).into_response() }
}

async fn send(s: &mut WebSocket, v: Value) -> bool { s.send(Message::Text(v.to_string().into())).await.is_ok() }

async fn phone(app: Arc<App>, mut s: WebSocket) {
    // Pesan pertama harus perkenalan: token HP lama, kunci QR, atau PIN
    let Ok(Some(Ok(Message::Text(t)))) = tokio::time::timeout(Duration::from_secs(10), s.recv()).await else { return };
    let v: Value = serde_json::from_str(&t).unwrap_or_default();
    let known = v["tok"].as_str().and_then(|t| app.by_token(t));
    let dev = match known {
        Some(d) => d,
        None => match app.try_pair(v["key"].as_str(), v["pin"].as_str(), v["name"].as_str().unwrap_or("Phone")) {
            Ok(d) => d,
            Err(why) => { send(&mut s, json!({"t":"deny","why":if v["pin"].is_string() { why } else { "new" }})).await; let _ = s.recv().await; return; }
        },
    };
    if !send(&mut s, json!({"t":"hi","tok":dev.token,"name":dev.name,"id":dev.id})).await { return; }
    talk(app, s, Some(dev.id)).await;
}

async fn talk(app: Arc<App>, mut s: WebSocket, dev: Option<u32>) {
    let cid = CONN.fetch_add(1, Relaxed);
    let admin = dev.is_none();
    let mut ev = app.ev.subscribe();
    app.conns.lock().unwrap().insert(cid, Conn { dev: dev.unwrap_or(0), ms: None, ack: 0, vis: !admin, admin });
    app.bump();
    app.thumb_now.notify_one();
    let start = Instant::now();
    let mut heard = Instant::now();
    let mut tick = tokio::time::interval(Duration::from_secs(2));
    let mut alive = send_thumbs(&app, &mut s).await;
    while alive {
        alive = tokio::select! {
            e = ev.recv() => match e {
                Ok(Ev::State) => {
                    // Gabungkan perubahan beruntun supaya HP hanya menerima keadaan terakhir
                    let mut extra = vec![]; let mut gone = false;
                    while let Ok(x) = ev.try_recv() { match x { Ev::State => {} Ev::Raw(r) => extra.push(r), Ev::Kick(i) => gone |= Some(i) == dev } }
                    let mut ok = !gone && s.send(Message::Text(app.state(admin).into())).await.is_ok();
                    for r in extra { ok = ok && s.send(Message::Text(r.to_string().into())).await.is_ok(); }
                    if gone { let _ = send(&mut s, json!({"t":"deny","why":"new"})).await; }
                    ok
                }
                Ok(Ev::Raw(r)) => s.send(Message::Text(r.to_string().into())).await.is_ok(),
                Ok(Ev::Kick(i)) => if Some(i) == dev { send(&mut s, json!({"t":"deny","why":"new"})).await; false } else { true },
                Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => s.send(Message::Text(app.state(admin).into())).await.is_ok(),
                Err(_) => false,
            },
            _ = tick.tick() => heard.elapsed() < Duration::from_secs(9) && send(&mut s, json!({"t":"p","n":start.elapsed().as_millis() as u64})).await,
            m = s.recv() => match m {
                Some(Ok(Message::Text(t))) => {
                    heard = Instant::now();
                    let v: Value = serde_json::from_str(&t).unwrap_or_default();
                    match v["t"].as_str().unwrap_or("") {
                        "p" => { let ms = (start.elapsed().as_millis() as u64).saturating_sub(v["n"].as_u64().unwrap_or(0)) as u32; upd(&app, cid, |c| c.ms = Some(ms)); if !admin { app.raw(json!({"t":"ms","d":dev,"v":ms})); } true }
                        "ack" => { let r = v["rev"].as_u64().unwrap_or(0); upd(&app, cid, |c| c.ack = r); app.raw(json!({"t":"ack","d":dev,"rev":r})); true }
                        "vis" => { let x = v["v"].as_bool().unwrap_or(true); upd(&app, cid, |c| c.vis = x); if x { app.thumb_now.notify_one(); } true }
                        _ => match command(&app, admin, &v).await { Ok(()) => true, Err(e) => send(&mut s, json!({"t":"err","m":e})).await },
                    }
                }
                Some(Ok(Message::Close(_))) | Some(Err(_)) | None => false,
                _ => true,
            },
        };
    }
    app.conns.lock().unwrap().remove(&cid);
    app.bump();
}

fn upd(app: &App, id: u64, f: impl FnOnce(&mut Conn)) { if let Some(c) = app.conns.lock().unwrap().get_mut(&id) { f(c) } }

async fn send_thumbs(app: &App, s: &mut WebSocket) -> bool {
    let t: Vec<Arc<str>> = app.live.lock().unwrap().thumbs.values().cloned().collect();
    for i in t { if s.send(Message::Text(i.to_string().into())).await.is_err() { return false; } }
    true
}

async fn command(app: &Arc<App>, admin: bool, v: &Value) -> Result<(), String> {
    let id = v["id"].as_u64().unwrap_or(0) as u32;
    let obs = || app.obs.lock().unwrap().clone().ok_or_else(|| "OBS isn't connected".to_string());
    match v["t"].as_str().unwrap_or("") {
        "scene" => {
            let n = v["n"].as_str().unwrap_or("").to_string();
            obs()?.call("SetCurrentProgramScene", json!({"sceneName":n})).await.map_err(|e| if e.starts_with("OBS") { e } else { format!("Could not switch to \"{n}\"") })?;
            app.live(|l| if l.cur != n { l.cur = n; true } else { false });
        }
        "mic" => {
            let m = !app.mic_muted().ok_or("No microphone is connected")?;
            app.engine().voice.mute.store(m, Relaxed);
            app.bump();
            if let Some(n) = app.mic_name() { obs()?.call("SetInputMute", json!({"inputName":n,"inputMuted":m})).await?; }
        }
        "play" => { if app.engine().info.lock().unwrap().error.is_some() { return Err("The laptop has no working sound output".into()); } app.play(id) }
        "stop" => app.engine().stop(Some(id)),
        "refresh" => { app.obs_retry.notify_one(); if let Some(r) = &*app.resync.lock().unwrap() { r.notify_one(); } app.thumb_now.notify_one(); app.bump(); }
        "stopall" => app.engine().stop(None),
        "master" => { let m = v["v"].as_f64().unwrap_or(0.8).clamp(0.0, 1.0) as f32; app.engine().master.set(m); app.cfg.lock().unwrap().master = m; app.save(); app.bump(); }
        k if admin => return admin_command(app, k, v, id).await,
        _ => {}
    }
    Ok(())
}

async fn admin_command(app: &Arc<App>, k: &str, v: &Value, id: u32) -> Result<(), String> {
    let text = |k: &str| v[k].as_str().filter(|s| !s.is_empty()).map(|s| s.to_string());
    match k {
        "sound" => { app.patch_sound(v); return Ok(()); }
        "del" => { app.del_sound(id); return Ok(()); }
        "order" => { app.order_sounds(v["ids"].as_array().into_iter().flatten().filter_map(|x| x.as_u64()).collect()); return Ok(()); }
        "demo" => { let a = app.clone(); return tokio::task::spawn_blocking(move || { for (n, i, b) in crate::demo::all() { let id = a.add_sound(n, b)?; a.patch_sound(&json!({"id":id,"icon":i})); } Ok(()) }).await.map_err(|_| "Could not add the sample sounds".to_string())?; }
        "hide" => { let n = text("n").unwrap_or_default(); let mut c = app.cfg.lock().unwrap(); if v["v"].as_bool().unwrap_or(false) { c.hidden.insert(n); } else { c.hidden.remove(&n); } }
        "voice" => {
            {
                let mut c = app.cfg.lock().unwrap();
                if let Some(x) = v["on"].as_bool() { c.voice = x; }
                if let Some(x) = text("mic") { c.voice_mic = Some(x); }
                if let Some(x) = text("cable") { c.voice_cable = Some(x); }
                if let Some(x) = v["vol"].as_f64() { c.voice_vol = (x as f32).clamp(0.0, 3.0); app.engine().voice.vol.set(c.voice_vol); }
                if v["vol"].is_null() { app.engine().voice.set(Some(App::voice_want(&c))); }
            }
            if v["on"] == true { let m = { let c = app.cfg.lock().unwrap(); let l = app.live.lock().unwrap(); l.obs == "ok" && c.mic.as_ref().and_then(|m| l.mics.iter().find(|x| &x.0 == m)).or(l.mics.first()).is_some_and(|m| m.1) }; app.engine().voice.mute.store(m, Relaxed); }
        }
        "meter" => { let x = v["v"].as_bool().unwrap_or(false); app.meter.store(x, Relaxed); if x { app.engine().voice.set(None); } return Ok(()); }
        "previews" => { app.cfg.lock().unwrap().previews = v["v"].as_bool().unwrap_or(true); app.thumb_now.notify_one(); }
        "out" => { let o = text("n"); app.cfg.lock().unwrap().out = o.clone(); app.engine().set_device(o); }
        "micsel" => app.cfg.lock().unwrap().mic = text("n"),
        "addr" => app.cfg.lock().unwrap().addr = text("n"),
        "obs" => { { let mut c = app.cfg.lock().unwrap(); c.obs_password = v["pass"].as_str().map(|s| s.to_string()); c.obs_port = v["port"].as_u64().filter(|p| (1..65536).contains(p)).map(|p| p as u16); } app.obs_retry.notify_one(); }
        "retry" => { app.obs_retry.notify_one(); return Ok(()); }
        "rmdev" => { app.cfg.lock().unwrap().devices.retain(|d| d.id != id); let _ = app.ev.send(Ev::Kick(id)); }
        "rename" => { let n = clean(&text("n").unwrap_or_default(), 24); if n.is_empty() { return Ok(()); } if let Some(d) = app.cfg.lock().unwrap().devices.iter_mut().find(|d| d.id == id) { d.name = n; } }
        "newpin" => { app.new_pair(); return Ok(()); }
        "firewall" => return crate::win::allow_firewall(),
        "quit" => { app.save(); app.flush(); std::process::exit(0); }
        _ => return Ok(()),
    }
    app.save(); app.bump();
    Ok(())
}
