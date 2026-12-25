//! Bagian khusus Windows: jendela panel, ikon tray, dan izin firewall.
pub const FW_ARG: &str = "--allow-firewall";

#[cfg(windows)]
fn wide(s: &str) -> Vec<u16> { s.encode_utf16().chain([0]).collect() }

#[cfg(windows)]
fn shell(verb: &str, file: &str, args: &str, show: i32) -> bool {
    use windows_sys::Win32::UI::Shell::ShellExecuteW;
    let (v, f, a) = (wide(verb), wide(file), wide(args));
    (unsafe { ShellExecuteW(std::ptr::null_mut(), v.as_ptr(), f.as_ptr(), a.as_ptr(), std::ptr::null(), show) }) as isize > 32
}

/// Edge ada di semua Windows 10/11. Mode --app membuatnya tampil seperti aplikasi biasa tanpa menambah ukuran program.
#[cfg(windows)]
pub fn open_panel(port: u16) {
    let url = format!("http://127.0.0.1:{port}/");
    for k in ["ProgramFiles(x86)", "ProgramFiles", "LocalAppData"] {
        if let Some(p) = std::env::var_os(k) {
            let e = std::path::Path::new(&p).join("Microsoft/Edge/Application/msedge.exe");
            if e.exists() && std::process::Command::new(e).args([format!("--app={url}"), "--window-size=1280,800".into()]).spawn().is_ok() { return; }
        }
    }
    shell("open", &url, "", 1);
}
#[cfg(not(windows))]
pub fn open_panel(port: u16) { println!("Panel laptop: http://127.0.0.1:{port}/"); }

/// Meminta izin Administrator (UAC), lalu menjalankan ulang program ini sebentar hanya untuk membuat aturan firewall.
#[cfg(windows)]
pub fn allow_firewall() -> Result<(), String> {
    let me = std::env::current_exe().map_err(|e| e.to_string())?;
    if shell("runas", &me.to_string_lossy(), FW_ARG, 0) { Ok(()) } else { Err("Permission was cancelled, so the firewall was not changed".into()) }
}
#[cfg(not(windows))]
pub fn allow_firewall() -> Result<(), String> { Err("This button only works on Windows".into()) }

/// Aturan hanya untuk program ini, dan hanya dari jaringan lokal (serta Tailscale), bukan dari internet.
pub fn firewall_rules() {
    #[cfg(windows)]
    if let Ok(me) = std::env::current_exe() {
        use std::os::windows::process::CommandExt;
        let p = format!("program={}", me.display());
        let run = |a: &[&str]| { let _ = std::process::Command::new("netsh").args(["advfirewall", "firewall"]).args(a).creation_flags(0x0800_0000).status(); };
        // Jika dulu menekan "Batal" di jendela firewall, Windows menyimpan aturan blokir. Hapus dulu.
        run(&["delete", "rule", "name=all", "dir=in", &p]);
        run(&["add", "rule", "name=Kazobi", "dir=in", "action=allow", &p, "enable=yes", "profile=any", "remoteip=localsubnet,100.64.0.0/10"]);
    }
}

/// "Application Audio Capture" di OBS hanya mendaftar program yang punya jendela terlihat (libobs window-helpers.c).
/// Jendela ini berukuran nol dan di-cloak: tidak tampak di layar, taskbar, maupun Alt+Tab, tetapi membuat Kazobi.exe muncul di daftar itu.
#[cfg(windows)]
fn obs_marker() {
    use windows_sys::Win32::{Graphics::Dwm::{DwmSetWindowAttribute, DWMWA_CLOAK}, System::LibraryLoader::GetModuleHandleW, UI::WindowsAndMessaging::*};
    unsafe {
        let (class, title, inst) = (wide("KazobiSound"), wide("Kazobi Sound"), GetModuleHandleW(std::ptr::null()));
        let mut c: WNDCLASSW = std::mem::zeroed();
        c.lpfnWndProc = Some(DefWindowProcW); c.hInstance = inst; c.lpszClassName = class.as_ptr();
        RegisterClassW(&c);
        let none = std::ptr::null_mut();
        let owner = CreateWindowExW(WS_EX_TOOLWINDOW, class.as_ptr(), std::ptr::null(), WS_POPUP, 0, 0, 0, 0, none, none, inst, std::ptr::null());
        let w = CreateWindowExW(WS_EX_NOACTIVATE, class.as_ptr(), title.as_ptr(), WS_POPUP, 0, 0, 0, 0, owner, none, inst, std::ptr::null());
        let on: i32 = 1;
        DwmSetWindowAttribute(w, DWMWA_CLOAK as _, &on as *const i32 as _, 4);
        ShowWindow(w, SW_SHOWNOACTIVATE);
    }
}

#[cfg(windows)]
pub fn tray(app: std::sync::Arc<crate::app::App>) {
    use tray_icon::{menu::{Menu, MenuEvent, MenuItem}, Icon, MouseButton, TrayIconBuilder, TrayIconEvent};
    use windows_sys::Win32::UI::WindowsAndMessaging::{DispatchMessageW, GetMessageW, TranslateMessage, MSG};
    obs_marker();
    let menu = Menu::new();
    let (open, quit) = (MenuItem::new("Open Kazobi", true, None), MenuItem::new("Quit", true, None));
    let _ = menu.append_items(&[&open, &quit]);
    let rgba = include_bytes!("../assets/tray.rgba").to_vec();
    let icon = Icon::from_rgba(rgba, 32, 32).expect("icon");
    let (open_id, quit_id, a) = (open.id().clone(), quit.id().clone(), app.clone());
    MenuEvent::set_event_handler(Some(move |e: MenuEvent| if e.id == open_id { open_panel(a.port) } else if e.id == quit_id { a.save(); a.flush(); std::process::exit(0) }));
    let port = app.port;
    TrayIconEvent::set_event_handler(Some(move |e: TrayIconEvent| if let TrayIconEvent::DoubleClick { button: MouseButton::Left, .. } = e { open_panel(port) }));
    let _tray = TrayIconBuilder::new().with_menu(Box::new(menu)).with_tooltip("Kazobi").with_icon(icon).build();
    unsafe { let mut m: MSG = std::mem::zeroed(); while GetMessageW(&mut m, std::ptr::null_mut(), 0, 0) > 0 { TranslateMessage(&m); DispatchMessageW(&m); } }
}
#[cfg(not(windows))]
pub fn tray(_: std::sync::Arc<crate::app::App>) { loop { std::thread::park(); } }
