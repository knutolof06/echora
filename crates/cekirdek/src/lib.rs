//! Echora'nın saf mantığı: ayarlar (`ayar`) ve karanlık geçmişi (`gecmis`). İşletim sistemi çağrısı
//! yoktur; saat dışarıdan verilir. Arka plan ve panel aynı kuralları buradan kullanır.

pub mod ayar;
pub mod gecmis;

pub use ayar::Ayar;

/// Kısa süre metni: "45 sn", "2 dk", "1 dk 15 sn", "1 sa", "1 sa 5 dk" (saatli sürede saniye yazılmaz).
pub fn sure_metni(sn: u64) -> String {
    let (sa, dk, s) = (sn / 3600, sn % 3600 / 60, sn % 60);
    match (sa, dk, s) {
        (0, 0, s) => format!("{s} sn"),
        (0, d, 0) => format!("{d} dk"),
        (0, d, s) => format!("{d} dk {s} sn"),
        (h, 0, _) => format!("{h} sa"),
        (h, d, _) => format!("{h} sa {d} dk"),
    }
}

#[cfg(test)]
mod testler {
    #[test]
    fn sure_metinleri() {
        for (sn, m) in [
            (0, "0 sn"),
            (45, "45 sn"),
            (120, "2 dk"),
            (75, "1 dk 15 sn"),
            (3600, "1 sa"),
            (3905, "1 sa 5 dk"),
            (3659, "1 sa"),
        ] {
            assert_eq!(super::sure_metni(sn), m);
        }
    }
}
