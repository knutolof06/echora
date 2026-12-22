//! ASUS ROG Strix OLED XG27UCDMG: EDID ile bulma ve yalnız bu ekranın DDC güç kipi.
//!
//! Çağrılar bloklayıcıdır (yüzlerce ms - 3 sn): UI iş parçacığından çağırmayın. Hepsi
//! `ekran::ddc_kilidi` ile sıralanır (süreçler arası).

use std::ffi::OsString;
use std::os::windows::ffi::OsStringExt;

use windows::core::PCWSTR;
use windows::Win32::Graphics::Gdi::{EnumDisplayDevicesW, DISPLAY_DEVICEW};

use crate::ekran;
use crate::EkranBilgisi;

/// XG27UCDMG'nin EDID üretici+ürün kimliği.
pub const XG27_EDID: &str = "AUS27F6";

fn wide_den_string(w: &[u16]) -> String {
    let n = w.iter().position(|&c| c == 0).unwrap_or(w.len());
    OsString::from_wide(&w[..n]).to_string_lossy().into_owned()
}

/// Bir ekranın (aygıt adı `\\.\DISPLAY6`) bağlı monitörünün DeviceID'si; okunamazsa None.
fn monitor_kimligi(aygit_adi: &str) -> Option<String> {
    let mut ad: Vec<u16> = aygit_adi.encode_utf16().collect();
    ad.push(0);
    let mut d = DISPLAY_DEVICEW { cb: std::mem::size_of::<DISPLAY_DEVICEW>() as u32, ..Default::default() };
    // SAFETY: ad NUL sonlu ve çağrı boyunca canlı; d geçerli ve cb doldurulmuş.
    let tamam = unsafe { EnumDisplayDevicesW(PCWSTR(ad.as_ptr()), 0, &mut d, 0) };
    tamam.as_bool().then(|| wide_den_string(&d.DeviceID))
}

/// Bağlı ekranlar arasında EDID'i `AUS27F6` olanı (XG27UCDMG) bulur. Aygıt adı değişebilir
/// (`\\.\DISPLAYn`), bu yüzden her seferinde yeniden bulunur. Yalnız okur.
pub fn xg27_bul() -> Option<EkranBilgisi> {
    let aranan = format!("\\{XG27_EDID}\\").to_ascii_uppercase();
    ekran::ekranlari_listele().into_iter().find(|e| {
        monitor_kimligi(&e.aygit_adi).is_some_and(|k| k.to_ascii_uppercase().contains(&aranan))
    })
}

/// `tek_ekran_kapat` sonucu.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KapatSonucu {
    /// Monitöre güç-kapat komutu EN AZ BİR kez yazıldı. `sonuc` hata olsa bile monitör
    /// birkaç saniye içinde kapanabilir: çağıran bunu "kapalı olabilir" saymalı (kurtarma
    /// işaretini silmemeli, açma yolunu hazır tutmalı).
    pub yazildi: bool,
    /// Yazmadan önce `iptal` true döndü: HİÇBİR ŞEY yazılmadı.
    pub iptal_edildi: bool,
    pub sonuc: Result<(), String>,
}

/// Son okunan kapatma adayları (aygıt adı, değerler). Yetenek dizesi okuması 1-2 sn sürer ve
/// monitörün değeri değişmez; her kapatmada yeniden okumak sayaç bitişi ile kararma arasına
/// gecikme ekliyordu. Aygıt adı değişirse (yeniden numaralama) yeniden okunur. Yalnız gerçekten
/// okunmuş yetenek dizesinden çıkan, boş olmayan sonuç saklanır; kapatma başarısız olursa silinir.
/// Anahtar aygıt adıdır: bu önbellek YALNIZ XG27 yolunda (`xg27_bul` ile EDID doğrulanmış ad) kullanılır.
static ADAY_ONBELLEGI: std::sync::Mutex<Option<(String, Vec<u32>)>> = std::sync::Mutex::new(None);

fn onbellegi_temizle() {
    *ADAY_ONBELLEGI.lock().unwrap_or_else(|e| e.into_inner()) = None;
}

fn kapatma_adaylari_al(aygit_adi: &str, hmon: windows::Win32::Graphics::Gdi::HMONITOR) -> Vec<u32> {
    if let Some((ad, a)) = ADAY_ONBELLEGI.lock().unwrap_or_else(|e| e.into_inner()).as_ref() {
        if ad == aygit_adi {
            return a.clone();
        }
    }
    let (adaylar, okundu) = ekran::monitor_kapatma_adaylari(hmon);
    if okundu && !adaylar.is_empty() {
        *ADAY_ONBELLEGI.lock().unwrap_or_else(|e| e.into_inner()) = Some((aygit_adi.to_string(), adaylar.clone()));
    }
    adaylar
}

/// Kapatma adaylarını önceden okuyup önbelleğe alır (yalnız okur). Sayaç başlarken çağrılırsa
/// sayaç bitince kapatma yetenek okumasını beklemez.
pub fn kapatma_hazirla(aygit_adi: &str) -> Result<(), String> {
    let hmon = {
        let _kilit = ekran::ddc_kilidi();
        ekran::hmonitor_bul(aygit_adi)?
    };
    if kapatma_adaylari_al(aygit_adi, hmon).is_empty() {
        Err("monitör DDC/CI ile kapatmayı desteklemiyor".to_string())
    } else {
        Ok(())
    }
}

/// YALNIZ bu aygıtı DDC güç kipiyle kapatır (VCP 0xD6, mevcut `kapatma_adaylari` mantığıyla).
/// Diğer monitörlere dokunulmaz. `iptal`, ilk yazmadan HEMEN ÖNCE (yetenek okuması vb. bittikten
/// sonra) bir kez sorulur; true dönerse hiçbir şey yazılmaz (`iptal_edildi`). Kurtarma kaydı
/// TUTMAZ: çağıran, Echora kapanırken monitörü açmakla yükümlüdür.
pub fn tek_ekran_kapat(aygit_adi: &str, iptal: &dyn Fn() -> bool) -> KapatSonucu {
    let hmon = {
        let _kilit = ekran::ddc_kilidi();
        match ekran::hmonitor_bul(aygit_adi) {
            Ok(h) => h,
            Err(e) => return KapatSonucu { yazildi: false, iptal_edildi: false, sonuc: Err(e) },
        }
    };
    let adaylar = kapatma_adaylari_al(aygit_adi, hmon);
    let mut iptal_edildi = false;
    let r = ekran::ddc_kapat(hmon, &adaylar, &mut || {
        if iptal() {
            iptal_edildi = true;
            Err("iptal edildi (kullanıcı döndü)".to_string())
        } else {
            Ok(())
        }
    });
    if r.sonuc.is_err() && !iptal_edildi {
        // Adaylar işe yaramadıysa bir sonraki kapatma yetenek dizesini yeniden okusun.
        onbellegi_temizle();
    }
    KapatSonucu { yazildi: r.yazildi, iptal_edildi, sonuc: r.sonuc }
}

/// YALNIZ bu aygıtı DDC ile açar: 1 yazılır ve açıldığı doğrulanana dek en çok ~3,2 sn beklenir.
pub fn tek_ekran_ac(aygit_adi: &str) -> Result<(), String> {
    let hmon = {
        let _kilit = ekran::ddc_kilidi();
        ekran::hmonitor_bul(aygit_adi)?
    };
    ekran::ddc_ac_yaz(hmon)?;
    ekran::acildi_mi_bekle(hmon)
}
