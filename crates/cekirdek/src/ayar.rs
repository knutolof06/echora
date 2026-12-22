//! `%APPDATA%\Echora\karartma.toml`: karartma ayarları.
//!
//! Dosya hoşgörülü okunur: eksik alan varsayılanı alır, bilinmeyen alan yok sayılır, aralık dışı süre
//! aralığa çekilir. Yalnız TOML olarak bozuk dosya hatadır. 0.3'ün `ayarlar.toml`'undan bir kez
//! `eski_ayardan` ile göçülür (eski dosya yerinde kalır).

use serde::{Deserialize, Serialize};

pub const DOSYA: &str = "karartma.toml";
pub const ESKI_DOSYA: &str = "ayarlar.toml";

pub const EN_KISA_BEKLEME: u32 = 30;
pub const EN_UZUN_BEKLEME: u32 = 3600;
pub const EN_KISA_SAYAC: u32 = 5;
pub const EN_UZUN_SAYAC: u32 = 60;

/// Paneldeki yayın durakları (saniye).
pub const ADIMLAR: [u32; 22] = [
    30, 45, 60, 75, 90, 120, 150, 180, 240, 300, 360, 420, 480, 600, 720, 900, 1200, 1500, 1800, 2400, 3000, 3600,
];

/// Yaydaki konum (0..1) → en yakın durak.
pub fn orandan_sure(oran: f32) -> u32 {
    let son = (ADIMLAR.len() - 1) as f32;
    ADIMLAR[(oran.clamp(0.0, 1.0) * son).round() as usize]
}

/// Süre → yaydaki konum (duraklar arasında doğrusal).
pub fn sureden_oran(sn: u32) -> f32 {
    let son = (ADIMLAR.len() - 1) as f32;
    let sn = sn.clamp(EN_KISA_BEKLEME, EN_UZUN_BEKLEME);
    let i = ADIMLAR.partition_point(|&a| a < sn);
    if i == 0 || ADIMLAR[i] == sn {
        return i as f32 / son;
    }
    let (a, b) = (ADIMLAR[i - 1] as f32, ADIMLAR[i] as f32);
    ((i - 1) as f32 + (sn as f32 - a) / (b - a)) / son
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Ayar {
    /// Karartma açık mı.
    pub acik: bool,
    /// Karartma süresi: bu kadar hareketsizlikten sonra geri sayım başlar (30 sn - 60 dk).
    pub bekleme_sn: u32,
    /// Geri sayım (5-60 sn).
    pub sayac_sn: u32,
    /// Geri sayım boyunca ekran yavaşça kararır.
    pub gun_batimi: bool,
    /// Dönüşte ekran yumuşakça aydınlanır ve karşılama yazısı çıkar.
    pub gun_dogumu: bool,
    /// Kararırken çalan medya duraklatılır, dönüşte sürer.
    pub medya_duraklat: bool,
    /// Medya çalarken karartma beklenir.
    pub medya_caliyorken: bool,
    /// Bir uygulama mikrofonu kullanırken (görüşme) karartma beklenir.
    pub gorusmede: bool,
    /// Tam ekran uygulama açıkken karartma beklenir.
    pub tam_ekranda: bool,
    /// Oyun kolu hareketi "buradayım" sayılır.
    pub oyun_kolu: bool,
    /// Günde bir güncelleme denetimi.
    pub guncelleme_otomatik: bool,
}

impl Default for Ayar {
    fn default() -> Self {
        Ayar {
            acik: true,
            bekleme_sn: 120,
            sayac_sn: 10,
            gun_batimi: true,
            gun_dogumu: true,
            medya_duraklat: true,
            medya_caliyorken: true,
            gorusmede: true,
            tam_ekranda: true,
            oyun_kolu: true,
            guncelleme_otomatik: true,
        }
    }
}

impl Ayar {
    pub fn coz(metin: &str) -> Result<Self, String> {
        toml::from_str::<Ayar>(metin).map(Ayar::araliga_cek).map_err(|h| h.to_string())
    }

    pub fn yaz(&self) -> String {
        let govde = toml::to_string(self).expect("ayar her zaman TOML'a yazılır");
        format!("# Echora karartma ayarları. Panel bu dosyayı yeniden yazar.\n{govde}")
    }

    fn araliga_cek(mut self) -> Self {
        self.bekleme_sn = self.bekleme_sn.clamp(EN_KISA_BEKLEME, EN_UZUN_BEKLEME);
        self.sayac_sn = self.sayac_sn.clamp(EN_KISA_SAYAC, EN_UZUN_SAYAC);
        self
    }

    /// `eski`den `yeni`ye değişen alanları bu ayara uygular. Panel ve tepsi aynı dosyayı yazar: her biri
    /// yalnız KENDİ değiştirdiğini yazmalı, öbürünün değişikliğini geri almamalı.
    pub fn farki_uygula(&mut self, eski: &Ayar, yeni: &Ayar) {
        macro_rules! alanlar {
            ($($a:ident),*) => {
                // Yeni alan eklenince burada unutulursa derlenmez.
                let Ayar { $($a: _),* } = eski;
                $(if eski.$a != yeni.$a { self.$a = yeni.$a; })*
            };
        }
        alanlar!(acik, bekleme_sn, sayac_sn, gun_batimi, gun_dogumu, medya_duraklat, medya_caliyorken, gorusmede,
            tam_ekranda, oyun_kolu, guncelleme_otomatik);
    }

    /// 0.3'ün `ayarlar.toml`'undan (`[yakinlik]` bölümü ve güncelleme anahtarı). Dosya bozuksa `None`.
    /// "Konuşma burada sayılır" anahtarı görüşme algılamasına karşılık gelir.
    pub fn eski_ayardan(metin: &str) -> Option<Self> {
        let kok: toml::Table = metin.parse().ok()?;
        let bos = toml::Table::new();
        let y = kok.get("yakinlik").and_then(|y| y.as_table()).unwrap_or(&bos);
        let v = Ayar::default();
        let b = |ad: &str, yoksa: bool| y.get(ad).and_then(|d| d.as_bool()).unwrap_or(yoksa);
        let n = |ad: &str, yoksa: u32| {
            y.get(ad).and_then(|d| d.as_integer()).and_then(|d| u32::try_from(d).ok()).unwrap_or(yoksa)
        };
        Some(
            Ayar {
                acik: b("acik", v.acik),
                bekleme_sn: n("bekleme_sn", v.bekleme_sn),
                sayac_sn: n("sayac_sn", v.sayac_sn),
                gun_batimi: v.gun_batimi,
                gun_dogumu: b("karsilama", v.gun_dogumu),
                medya_duraklat: b("medya_duraklat", v.medya_duraklat),
                // 0.3'te varsayılan kapalıydı: yazılmamışsa davranış değişmesin.
                medya_caliyorken: b("medya_caliyorken", y.is_empty()),
                gorusmede: b("mikrofon", v.gorusmede),
                tam_ekranda: b("tam_ekran", v.tam_ekranda),
                oyun_kolu: b("oyun_kolu", v.oyun_kolu),
                guncelleme_otomatik: kok
                    .get("guncelleme_otomatik")
                    .and_then(|d| d.as_bool())
                    .unwrap_or(v.guncelleme_otomatik),
            }
            .araliga_cek(),
        )
    }
}

#[cfg(test)]
mod testler {
    use super::*;

    #[test]
    fn gidis_donus_ve_bos_dosya() {
        let a = Ayar { bekleme_sn: 75, gorusmede: false, ..Ayar::default() };
        assert_eq!(Ayar::coz(&a.yaz()).unwrap(), a);
        assert_eq!(Ayar::coz("").unwrap(), Ayar::default());
    }

    #[test]
    fn hosgorulu_okuma() {
        let a = Ayar::coz("bekleme_sn = 1\nsayac_sn = 999\nyeni_alan = 3\n").unwrap();
        assert_eq!((a.bekleme_sn, a.sayac_sn), (EN_KISA_BEKLEME, EN_UZUN_SAYAC));
        assert!(Ayar::coz("bekleme_sn = ").is_err());
    }

    #[test]
    fn eski_ayardan_goc() {
        let eski = r#"
tetik = "atlas"
guncelleme_otomatik = false
[yakinlik]
acik = true
bekleme_sn = 60
sayac_sn = 10
oyun_kolu = false
mikrofon = true
tam_ekran = false
medya_caliyorken = true
karsilama = false
karsilama_efekti = "aurora"
[[komut]]
ifade = "x"
"#;
        let a = Ayar::eski_ayardan(eski).unwrap();
        assert_eq!((a.acik, a.bekleme_sn, a.sayac_sn), (true, 60, 10));
        assert!(!a.oyun_kolu && a.gorusmede && !a.tam_ekranda && a.medya_caliyorken && !a.gun_dogumu);
        assert!(!a.guncelleme_otomatik && a.medya_duraklat);
        let a = Ayar::eski_ayardan("guncelleme_otomatik = false").unwrap();
        assert_eq!(a, Ayar { guncelleme_otomatik: false, ..Ayar::default() });
        assert!(!Ayar::eski_ayardan("[yakinlik]\nbekleme_sn = 60").unwrap().medya_caliyorken);
        assert_eq!(Ayar::eski_ayardan("bozuk ="), None);
    }

    #[test]
    fn fark_yalniz_degisen_alanlari_yazar() {
        let eski = Ayar::default();
        let panel = Ayar { bekleme_sn: 60, ..eski.clone() };
        let mut disk = Ayar { acik: false, ..eski.clone() }; // tepsi bu arada kapattı
        disk.farki_uygula(&eski, &panel);
        assert_eq!(disk, Ayar { acik: false, bekleme_sn: 60, ..eski });
    }

    #[test]
    fn yay_duraklari() {
        assert!(ADIMLAR.windows(2).all(|p| p[0] < p[1]));
        assert_eq!((ADIMLAR[0], ADIMLAR[ADIMLAR.len() - 1]), (EN_KISA_BEKLEME, EN_UZUN_BEKLEME));
        for a in ADIMLAR {
            assert_eq!(orandan_sure(sureden_oran(a)), a);
        }
        assert_eq!((orandan_sure(-1.0), orandan_sure(2.0)), (30, 3600));
        let (o, alt, ust) = (sureden_oran(1000), sureden_oran(900), sureden_oran(1200));
        assert!(alt < o && o < ust);
    }
}
