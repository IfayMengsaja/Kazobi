#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]
//! Kazobi: remote scene OBS dan soundboard dari HP, lewat Wi-Fi yang sama.
mod app; mod audio; mod demo; mod net; mod obs; mod web; mod win;
use app::App;
use std::{io::{Read, Write}, net::{SocketAddr, TcpStream}, time::Duration};

fn ask(port: u16, path: &str) -> Option<String> {
    let mut s = TcpStream::connect_timeout(&SocketAddr::from(([127, 0, 0, 1], port)), Duration::from_millis(400)).ok()?;
    s.set_read_timeout(Some(Duration::from_millis(1500))).ok()?;
    write!(s, "GET {path} HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nConnection: close\r\n\r\n").ok()?;
    let mut b = String::new(); let _ = s.read_to_string(&mut b); Some(b)
}

fn main() {
    if std::env::args().any(|a| a == win::FW_ARG) { win::firewall_rules(); return; }
    let quiet = std::env::args().any(|a| a == "--quiet");
    let dir = app::data_dir();
    let _ = std::fs::create_dir_all(dir.join("sounds"));
    let log = dir.join("kazobi.log");
    std::panic::set_hook(Box::new(move |i| { let _ = std::fs::write(&log, format!("{i}\n")); eprintln!("{i}"); }));
    let mut cfg = app::load_config(&dir);

    // Sudah berjalan? Cukup tampilkan panelnya.
    if ask(cfg.port, "/ping").is_some_and(|r| r.ends_with("kazobi")) { ask(cfg.port, "/show"); return; }

    let rt = tokio::runtime::Builder::new_multi_thread().worker_threads(2).enable_all().build().expect("runtime");
    let first = cfg.port;
    let sock = std::iter::once(first).chain(7373..7393).find_map(|p| std::net::TcpListener::bind(("0.0.0.0", p)).ok()).expect("no free port");
    let port = sock.local_addr().unwrap().port();
    let moved = port != cfg.port;
    cfg.port = port;
    let (out, master, want, mic_vol) = (cfg.out.clone(), cfg.master, App::voice_want(&cfg), cfg.voice_vol);
    let app = App::new(dir, port, cfg);
    if moved { app.save(); }
    let a = app.clone();
    let _ = app.engine.set(audio::Engine::start(out, master, want, mic_vol, move || a.bump()));

    let a = app.clone();
    std::thread::spawn(move || a.load_sounds());
    rt.spawn(obs::run(app.clone()));
    rt.spawn(net::watch(app.clone()));
    let a = app.clone();
    rt.spawn(async move { loop { tokio::time::sleep(Duration::from_secs(1)).await; a.flush(); } });
    let a = app.clone();
    rt.spawn(async move {
        let mut last: Vec<u32> = vec![];
        loop {
            tokio::time::sleep(Duration::from_millis(100)).await;
            let v = a.engine().status();
            let ids: Vec<u32> = v.iter().map(|x| x.0).collect();
            if ids != last || !ids.is_empty() { a.raw(serde_json::json!({"t":"pl","v":v})); }
            last = ids;
            if a.meter.load(std::sync::atomic::Ordering::Relaxed) { let l = &a.engine().voice.level; let x = l.get(); l.set(0.0); a.raw(serde_json::json!({"t":"mv","v":x})); }
        }
    });
    let a = app.clone();
    rt.spawn(async move {
        sock.set_nonblocking(true).unwrap();
        let l = tokio::net::TcpListener::from_std(sock).unwrap();
        axum::serve(l, web::router(a).into_make_service_with_connect_info::<SocketAddr>()).await.unwrap();
    });
    if !quiet { win::open_panel(port); }
    win::tray(app);
}
