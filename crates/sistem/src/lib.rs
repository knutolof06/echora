//! Echora'nın karartmayla ilgisi olmayan sistem işleri: günlük, yollar, atomik dosya yazımı,
//! panel ↔ arka plan iletişimi, "Windows ile başlat", kurulum ve GitHub'dan güncelleme.

pub mod ayar_dosyasi;
pub mod dosya;
pub mod guncelleme;
pub mod guncelleyici;
pub mod gunluk;
pub mod ipc;
pub mod kayit;
pub mod kurulum;
pub mod yollar;
