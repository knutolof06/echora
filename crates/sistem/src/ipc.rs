//! Panel → arka plan süreci iletişimi: `WM_COPYDATA` (`dwData` ileti türü, `lpData` varsa veri).
//!
//! Alıcı iletiyi kabul ederse sıfırdan farklı, reddederse 0 döner; `DURUM` yanıtı paketlenmiş
//! `CanliDurum`dur.
//!
//! Güvenlik: aynı sınıf adlı bir pencereyi herhangi bir süreç açabilir. İleti yalnız sahibi sürecin
//! görüntüsü beklenen exe (panelde kendi exe'si, pencere öğesinde kurulu `echora.exe`) olan pencereye gönderilir.
//!
//! Kuru kipte (`ECHORA_KURU` dolu) sınıf `Echora.Tepsi.Kuru`'dur. Gönderim
//! `SendMessageTimeoutW(SMTO_ABORTIFHUNG, 2000 ms)` iledir: arka plan askıdaysa panel donmaz.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::OnceLock;

use windows::core::{w, PWSTR};
use windows::Win32::Foundation::{CloseHandle, HWND, LPARAM, WPARAM};
use windows::Win32::System::DataExchange::COPYDATASTRUCT;
use windows::Win32::System::Threading::{
    OpenProcess, QueryFullProcessImageNameW, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION,
};
use windows::Win32::UI::WindowsAndMessaging::{
    FindWindowExW, GetWindowThreadProcessId, SendMessageTimeoutW, HWND_MESSAGE, SMTO_ABORTIFHUNG, WM_COPYDATA,
};

/// Arka plan sürecinin ileti penceresinin sınıf adı.
pub const PENCERE_SINIFI: &str = "Echora.Tepsi";
/// Arka plan kuru kipte (`--kuru`) çalışırken pencere sınıfı; paneli `ECHORA_KURU=1` ile başlatır.
pub const PENCERE_SINIFI_KURU: &str = "Echora.Tepsi.Kuru";

/// Panel kuru kipte mi açıldı (`ECHORA_KURU` ortam değişkeni dolu)?
pub fn kuru_mu() -> bool {
    std::env::var_os("ECHORA_KURU").is_some_and(|d| !d.is_empty())
}

/// Veri yok. Arka plan ayar dosyasını yeniden okur.
pub const YENIDEN_YUKLE: usize = 2;
/// Veri yok. Arka plan güncellemeleri şimdi denetler (otomatik denetim kapalı olsa da).
pub const GUNCELLEME_DENETLE: usize = 3;
/// Veri yok. Arka plan hazır güncellemeyi kurmak için KENDİ onay kutusunu açar (panel onayı ayrı
/// bir güven kapısı sayılmaz); hazır güncelleme yoksa ya da kurulu konumdan çalışmıyorsa reddedilir (0).
pub const GUNCELLEME_KUR: usize = 4;
/// Veri yok. Geri sayımı ve gün batımını önizler; monitör KAPATILMAZ, medyaya dokunulmaz.
pub const ONIZLE: usize = 5;
/// Veri yok. Ekranı şimdi karart (kısa bir gün batımından sonra kapanır).
pub const SIMDI_KARART: usize = 6;
/// Veri: `u32` LE dakika. Bu süre boyunca karartma bekletilir; 0 = bekletmeyi bitir.
pub const UYANIK_KAL: usize = 7;
/// Veri yok. Yanıt: `CanliDurum::paketle`.
pub const DURUM: usize = 8;
/// Yanıt beklenecek en uzun süre.
pub const ZAMAN_ASIMI_MS: u32 = 2000;

/// Örnek kipinde (geliştirme denemesi) hiçbir ileti gönderilmez.
static KAPALI: AtomicBool = AtomicBool::new(false);

/// Echora'nın exe'si; verilmezse kendi exe'miz (panel aynı ikilidir, pencere öğesi değildir).
static ECHORA: OnceLock<PathBuf> = OnceLock::new();

/// İletilerin yalnız bu exe'nin penceresine gitmesini sağlar. İlk çağrı geçerlidir.
pub fn echora_exe(yol: PathBuf) {
    let _ = ECHORA.set(yol);
}

pub fn kapat() {
    KAPALI.store(true, Ordering::SeqCst);
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum IpcHatasi {
    /// Doğrulanmış `Echora.Tepsi` penceresi yok: arka plan süreci çalışmıyor.
    Calismiyor,
    /// Pencere var ama ileti zamanında işlenmedi (askıda ya da zaman aşımı).
    Yanitsiz,
    /// Alıcı 0 döndürdü: ifade eşleşmedi ya da ileti tanınmadı.
    Reddedildi,
    /// Veri `u32` sınırını aşıyor.
    CokBuyuk,
    /// Örnek kipi: ileti gönderimi kapalı.
    Kapali,
}

impl std::fmt::Display for IpcHatasi {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            IpcHatasi::Calismiyor => "Echora çalışmıyor",
            IpcHatasi::Yanitsiz => "Echora yanıt vermedi",
            IpcHatasi::Reddedildi => "Echora isteği kabul etmedi",
            IpcHatasi::CokBuyuk => "gönderilecek veri çok büyük",
            IpcHatasi::Kapali => "örnek kipinde Echora'ya ileti gönderilmez",
        })
    }
}

/// Yolu karşılaştırma için olağanlaştırır: `\\?\` öneki atılır, `/` → `\`, küçük harf. Dosya
/// varsa önce `canonicalize` edilir (kısa adlar, `..` çözülür).
pub fn yol_anahtari(yol: &Path) -> String {
    let tam = std::fs::canonicalize(yol).unwrap_or_else(|_| yol.to_path_buf());
    let s = tam.to_string_lossy().replace('/', "\\");
    let s = s.strip_prefix(r"\\?\UNC\").map(|k| format!(r"\\{k}")).unwrap_or(s);
    let s = s.strip_prefix(r"\\?\").map(str::to_string).unwrap_or(s);
    s.to_lowercase()
}

/// İki yol aynı dosyayı mı gösteriyor (büyük/küçük harf duyarsız, olağanlaştırılmış)?
pub fn ayni_yol(a: &Path, b: &Path) -> bool {
    yol_anahtari(a) == yol_anahtari(b)
}

/// Pencerenin sahibi sürecin tam görüntü yolu.
fn pencere_sureci_yolu(hwnd: HWND) -> Option<PathBuf> {
    let mut pid: u32 = 0;
    // SAFETY: salt-okuma sorgusu; `pid` çıktı parametresi.
    unsafe { GetWindowThreadProcessId(hwnd, Some(&mut pid)) };
    if pid == 0 {
        return None;
    }
    // SAFETY: yalnız sınırlı sorgu izniyle açılır, aşağıda kapatılır.
    let h = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) }.ok()?;
    let mut tampon = vec![0u16; 1024];
    let mut uzunluk = tampon.len() as u32;
    // SAFETY: tampon `uzunluk` karakter; çağrı süresince yaşar.
    let sonuc = unsafe { QueryFullProcessImageNameW(h, PROCESS_NAME_WIN32, PWSTR(tampon.as_mut_ptr()), &mut uzunluk) };
    // SAFETY: `OpenProcess` ile açılan tutamaç.
    unsafe {
        let _ = CloseHandle(h);
    }
    sonuc.ok()?;
    Some(PathBuf::from(String::from_utf16_lossy(&tampon[..uzunluk as usize])))
}

/// Sahibi beklenen exe olan ilk `Echora.Tepsi` penceresi.
fn dogrulanmis_pencere() -> Option<HWND> {
    let beklenen = ECHORA.get().cloned().or_else(|| std::env::current_exe().ok())?;
    let sinif = if kuru_mu() { w!("Echora.Tepsi.Kuru") } else { w!("Echora.Tepsi") };
    for ust in [None, Some(HWND_MESSAGE)] {
        let mut onceki: Option<HWND> = None;
        // Aynı sınıftan pencereler sırayla gezilir (sonsuz döngüye karşı üst sınır).
        for _ in 0..64 {
            // SAFETY: sabit sınıf adı; salt-okuma araması.
            let Ok(h) = (unsafe { FindWindowExW(ust, onceki, sinif, None) }) else { break };
            if pencere_sureci_yolu(h).is_some_and(|y| ayni_yol(&y, &beklenen)) {
                return Some(h);
            }
            onceki = Some(h);
        }
    }
    None
}

/// Arka plan sürecine bir ileti gönderir; alıcının sıfırdan farklı yanıtını döndürür.
pub fn sor(tur: usize, veri: &[u8]) -> Result<usize, IpcHatasi> {
    if KAPALI.load(Ordering::SeqCst) {
        return Err(IpcHatasi::Kapali);
    }
    let boyut = u32::try_from(veri.len()).map_err(|_| IpcHatasi::CokBuyuk)?;
    let hwnd = dogrulanmis_pencere().ok_or(IpcHatasi::Calismiyor)?;
    let cds = COPYDATASTRUCT {
        dwData: tur,
        cbData: boyut,
        // Alıcı yalnız okur; WM_COPYDATA verisi sistem tarafından kopyalanır.
        lpData: if veri.is_empty() { std::ptr::null_mut() } else { veri.as_ptr() as *mut _ },
    };
    let mut sonuc: usize = 0;
    // SAFETY: `cds` ve `veri` çağrı süresince yaşar; SendMessageTimeoutW eşzamanlıdır.
    let r = unsafe {
        SendMessageTimeoutW(
            hwnd,
            WM_COPYDATA,
            WPARAM(0),
            LPARAM(&cds as *const COPYDATASTRUCT as isize),
            SMTO_ABORTIFHUNG,
            ZAMAN_ASIMI_MS,
            Some(&mut sonuc),
        )
    };
    if r.0 == 0 {
        return Err(IpcHatasi::Yanitsiz);
    }
    if sonuc == 0 {
        return Err(IpcHatasi::Reddedildi);
    }
    Ok(sonuc)
}

/// `sor` gibi; yanıt değeri önemsizse.
pub fn gonder(tur: usize, veri: &[u8]) -> Result<(), IpcHatasi> {
    sor(tur, veri).map(drop)
}

/// Doğrulanmış Echora penceresi var mı (ileti gönderilmez; salt-okuma araması)?
pub fn echora_calisiyor() -> bool {
    dogrulanmis_pencere().is_some()
}

/// Arka plana ayarları yeniden yüklemesini söyler.
pub fn yeniden_yukle() -> Result<(), IpcHatasi> {
    gonder(YENIDEN_YUKLE, &[])
}

/// Arka plana "güncellemeleri şimdi denetle" der (denetim arka planda, eşzamansız sürer).
pub fn guncelleme_denetle() -> Result<(), IpcHatasi> {
    gonder(GUNCELLEME_DENETLE, &[])
}

/// Arka plana hazır güncellemeyi kurdurur: Echora onay kutusu açar; onaylanırsa kapanır ve yeni
/// sürümle yeniden açılır.
pub fn guncellemeyi_kur() -> Result<(), IpcHatasi> {
    gonder(GUNCELLEME_KUR, &[])
}

/// Arka planın o anki durumu.
pub fn canli_durum() -> Result<CanliDurum, IpcHatasi> {
    CanliDurum::coz(sor(DURUM, &[])?).ok_or(IpcHatasi::Reddedildi)
}

/// Karartmayı `dakika` boyunca bekletir (0: bekletmeyi bitirir).
pub fn uyanik_kal(dakika: u32) -> Result<(), IpcHatasi> {
    gonder(UYANIK_KAL, &dakika.to_le_bytes())
}

/// Karartmayı şu an engelleyen şey.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Engel {
    Medya,
    Gorusme,
    TamEkran,
    /// Oturum kilitli.
    Kilit,
}

/// Panelin canlı gösterdiği durum. Tek `usize` içinde taşınır (yanıt `LRESULT`tır): düşük bayt tür
/// (hiç 0 olmaz: 0 "reddedildi" demektir), üstü 32 bit değer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CanliDurum {
    /// Özellik kapalı.
    Kapali,
    /// Desteklenen monitör bağlı değil.
    MonitorYok,
    /// Hareketsizlik sayılıyor; bu kadar milisaniyedir hareketsiz.
    Izliyor { bosta_ms: u32 },
    Engelli(Engel),
    /// Geri sayım; kalan milisaniye.
    Sayiyor { kalan_ms: u32 },
    /// Ekran karartıldı.
    Karanlik,
    /// Karartma bekletiliyor; kalan saniye.
    UyanikKal { kalan_sn: u32 },
}

impl CanliDurum {
    pub fn paketle(self) -> usize {
        let (tur, deger): (u64, u32) = match self {
            CanliDurum::Kapali => (1, 0),
            CanliDurum::MonitorYok => (2, 0),
            CanliDurum::Izliyor { bosta_ms } => (3, bosta_ms),
            CanliDurum::Engelli(e) => (4, match e {
                Engel::Medya => 1,
                Engel::Gorusme => 2,
                Engel::TamEkran => 3,
                Engel::Kilit => 4,
            }),
            CanliDurum::Sayiyor { kalan_ms } => (5, kalan_ms),
            CanliDurum::Karanlik => (6, 0),
            CanliDurum::UyanikKal { kalan_sn } => (7, kalan_sn),
        };
        (tur | (u64::from(deger) << 8)) as usize
    }

    pub fn coz(p: usize) -> Option<Self> {
        let deger = (p as u64 >> 8) as u32;
        Some(match p & 0xFF {
            1 => CanliDurum::Kapali,
            2 => CanliDurum::MonitorYok,
            3 => CanliDurum::Izliyor { bosta_ms: deger },
            4 => CanliDurum::Engelli(match deger {
                1 => Engel::Medya,
                2 => Engel::Gorusme,
                3 => Engel::TamEkran,
                4 => Engel::Kilit,
                _ => return None,
            }),
            5 => CanliDurum::Sayiyor { kalan_ms: deger },
            6 => CanliDurum::Karanlik,
            7 => CanliDurum::UyanikKal { kalan_sn: deger },
            _ => return None,
        })
    }
}

#[cfg(test)]
mod testler {
    use super::*;

    #[test]
    fn yol_olaganlastirma() {
        assert!(ayni_yol(Path::new(r"C:\Program Files\Echora\echora.exe"), Path::new(r"c:\program files\echora\ECHORA.EXE")));
        assert!(ayni_yol(Path::new(r"\\?\C:\Yok\echora.exe"), Path::new("C:/Yok/echora.exe")));
        assert!(!ayni_yol(Path::new(r"C:\Yok\echora.exe"), Path::new(r"C:\Yok\baska.exe")));
        // Var olan dosyada canonicalize de devrede: kendi exe'miz kendisiyle aynı.
        let exe = std::env::current_exe().unwrap();
        assert!(ayni_yol(&exe, Path::new(&exe.to_string_lossy().to_uppercase())));
    }

    #[test]
    fn canli_durum_gidis_donus() {
        for d in [
            CanliDurum::Kapali,
            CanliDurum::MonitorYok,
            CanliDurum::Izliyor { bosta_ms: 0 },
            CanliDurum::Izliyor { bosta_ms: u32::MAX },
            CanliDurum::Engelli(Engel::Medya),
            CanliDurum::Engelli(Engel::Gorusme),
            CanliDurum::Engelli(Engel::TamEkran),
            CanliDurum::Engelli(Engel::Kilit),
            CanliDurum::Sayiyor { kalan_ms: 9_876 },
            CanliDurum::Karanlik,
            CanliDurum::UyanikKal { kalan_sn: 7200 },
        ] {
            assert_ne!(d.paketle(), 0, "0 yanıtı 'reddedildi' demektir");
            assert_eq!(CanliDurum::coz(d.paketle()), Some(d));
        }
        assert_eq!(CanliDurum::coz(0), None);
        assert_eq!(CanliDurum::coz(4 | (9 << 8)), None);
    }
}
