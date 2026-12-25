//! Memilih alamat Wi-Fi yang benar. OBS sendiri kadang menampilkan alamat Wi-Fi Direct yang tidak bisa dibuka HP.
use crate::app::App;
use std::{net::{IpAddr, UdpSocket}, sync::Arc, time::Duration};

fn default_ip() -> Option<String> {
    let s = UdpSocket::bind("0.0.0.0:0").ok()?;
    s.connect("8.8.8.8:53").ok()?; // hanya memilih rute, tidak ada data yang dikirim
    Some(s.local_addr().ok()?.ip().to_string())
}

fn score(name: &str, ip: std::net::Ipv4Addr, def: Option<&String>) -> i32 {
    let n = name.to_lowercase();
    if ip.is_loopback() || ip.is_link_local() || ip.is_unspecified() { return -100; }
    let mut s = if def == Some(&ip.to_string()) { 50 } else { 0 };
    if ["vethernet", "virtualbox", "vmware", "wsl", "docker", "hyper-v", "bluetooth"].iter().any(|x| n.contains(x)) { s -= 60; }
    if n.contains("local area connection*") || n.contains("sambungan area lokal*") { s -= 40; } // Wi-Fi Direct
    if n.contains("wi-fi") || n.contains("wlan") || n.contains("wireless") { s += 20; }
    if ip.is_private() { s += 10; }
    s
}

pub fn addresses() -> Vec<(String, String)> {
    let def = default_ip();
    let mut v: Vec<(i32, String, String)> = if_addrs::get_if_addrs().unwrap_or_default().into_iter().filter_map(|i| match i.ip() {
        IpAddr::V4(ip) => Some((score(&i.name, ip, def.as_ref()), ip.to_string(), i.name)),
        _ => None,
    }).filter(|x| x.0 > -100).collect();
    v.sort_by(|a, b| b.0.cmp(&a.0));
    let mut v: Vec<(String, String)> = v.into_iter().map(|x| (x.1, x.2)).collect();
    // Jika Windows gagal memberi daftar adaptor, rute default tetap cukup untuk membuat QR
    if v.is_empty() { if let Some(d) = def.filter(|d| d != "127.0.0.1" && d != "0.0.0.0") { v.push((d, "Main network".into())); } }
    v
}

/// Alamat bisa berubah saat router memberi IP baru: QR ikut diperbarui otomatis.
pub async fn watch(app: Arc<App>) {
    let mdns = mdns_sd::ServiceDaemon::new().ok();
    if let Some(m) = &mdns {
        if let Ok(i) = mdns_sd::ServiceInfo::new("_http._tcp.local.", "Kazobi", "kazobi.local.", "", app.port, None) { let _ = m.register(i.enable_addr_auto()); }
    }
    loop {
        let a = tokio::task::spawn_blocking(addresses).await.unwrap_or_default();
        let diff = { let mut g = app.addrs.lock().unwrap(); let d = *g != a; *g = a; d };
        if diff { app.bump(); }
        tokio::time::sleep(Duration::from_secs(4)).await;
    }
}

#[cfg(test)]
mod tests {
    use super::score;
    #[test]
    fn prefers_real_wifi() {
        let d = Some("192.168.1.7".to_string());
        let wifi = score("Wi-Fi", "192.168.1.7".parse().unwrap(), d.as_ref());
        assert!(wifi > score("Local Area Connection* 10", "192.168.137.1".parse().unwrap(), d.as_ref()));
        assert!(wifi > score("vEthernet (WSL)", "172.20.0.1".parse().unwrap(), d.as_ref()));
        assert!(score("Wi-Fi", "169.254.3.4".parse().unwrap(), d.as_ref()) == -100);
    }
}
