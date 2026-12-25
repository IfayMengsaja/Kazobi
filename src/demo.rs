//! Tiga suara contoh yang disintesis sendiri (bebas hak cipta).
use std::f32::consts::TAU;
const R: f32 = 44100.0;

fn wav(s: Vec<f32>) -> Vec<u8> {
    let n = (s.len() * 2) as u32;
    let mut b = Vec::with_capacity(44 + n as usize);
    b.extend(b"RIFF"); b.extend((36 + n).to_le_bytes()); b.extend(b"WAVEfmt "); b.extend(16u32.to_le_bytes());
    b.extend(1u16.to_le_bytes()); b.extend(1u16.to_le_bytes()); b.extend((R as u32).to_le_bytes()); b.extend((R as u32 * 2).to_le_bytes());
    b.extend(2u16.to_le_bytes()); b.extend(16u16.to_le_bytes()); b.extend(b"data"); b.extend(n.to_le_bytes());
    for x in s { b.extend(((x.clamp(-1.0, 1.0) * 32767.0) as i16).to_le_bytes()); }
    b
}
fn gen(secs: f32, mut f: impl FnMut(f32) -> f32) -> Vec<u8> {
    let n = (secs * R) as usize;
    let fade = 0.01 * R;
    wav((0..n).map(|i| f(i as f32 / R) * ((n - i) as f32 / fade).min(1.0)).collect())
}

/// Nama file, gambar default, isi WAV
pub fn all() -> Vec<(&'static str, u8, Vec<u8>)> {
    let furin = gen(1.8, |t| [(1870.0, 1.0, 3.2), (2512.0, 0.35, 4.5), (5080.0, 0.4, 6.0), (9400.0, 0.12, 11.0)].iter().map(|&(f, a, d): &(f32, f32, f32)| (TAU * f * t).sin() * a * (-(d * t) as f32).exp()).sum::<f32>() * 0.42 * (t * 900.0).min(1.0));
    let mut seed = 7u32;
    let mut noise = move || { seed ^= seed << 13; seed ^= seed >> 17; seed ^= seed << 5; seed as f32 / u32::MAX as f32 * 2.0 - 1.0 };
    let mut ph = 0.0f32; let mut lp = 0.0f32;
    let taiko = gen(1.1, |t| { ph += TAU * (62.0 + 95.0 * (-t * 24.0).exp()) / R; lp += (noise() - lp) * 0.12; (ph.sin() * (-t * 4.6).exp() + lp * 1.4 * (-t * 38.0).exp()) * 0.85 });
    let mut seed = 99u32;
    let mut noise = move || { seed ^= seed << 13; seed ^= seed >> 17; seed ^= seed << 5; seed as f32 / u32::MAX as f32 * 2.0 - 1.0 };
    let (mut lo, mut bd) = (0.0f32, 0.0f32);
    let kaze = gen(1.6, |t| { let e = (std::f32::consts::PI * t / 1.6).sin().powi(2); let f = 2.0 * (std::f32::consts::PI * (300.0 + 1500.0 * e) / R).sin(); let h = noise() - lo - 0.35 * bd; bd += f * h; lo += f * bd; bd * e * 0.55 });
    vec![("Wind bell.wav", 0, furin), ("Taiko.wav", 7, taiko), ("Breeze.wav", 9, kaze)]
}
