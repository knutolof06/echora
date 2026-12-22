//! Echora: hareketsizlikte ekranı karartan tepsi uygulaması.
//!
//! Argümansız: arka plan (tepsi). `--panel` (eski adıyla `--studyo`): paneli ayrı süreç olarak açar.
//! `--surum`: sürümü yazdırır. `--guncelle-uygula --hedef <klasör> --bekle <pid>`: indirilen yeni
//! sürümün exe'si olarak kurulumu günceller (yalnız onaylı kurulumda başlatılır). Kurulmamış bir
//! yerden argümansız açılınca kurulum ekranı gösterilir.
//!
//! Geliştirme: `--kuru` monitöre ve medyaya dokunmaz; `--sure N` N saniye sonra çıkar; `--ayar <dosya>`
//! tüm veriyi o dosyanın klasöründe tutar.
#![cfg_attr(not(test), windows_subsystem = "windows")]

mod isci;
mod karartma;
mod katman;
mod tepsi;
mod yonetici;

use std::path::{Path, PathBuf};

use cekirdek::{ayar, gecmis};
use sistem::{ayar_dosyasi, dosya, guncelleme, guncelleyici, gunluk, kurulum, yollar};
use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::{GetLastError, ERROR_ALREADY_EXISTS};
use windows::Win32::System::Threading::CreateMutexW;
use windows::Win32::UI::HiDpi::{SetProcessDpiAwarenessContext, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2};
use windows::Win32::UI::WindowsAndMessaging::{FindWindowW, IsIconic, SetForegroundWindow, ShowWindow, SW_RESTORE};

#[derive(Debug, Default, PartialEq)]
struct Secenekler {
    kuru: bool,
    panel: bool,
    surum: bool,
    sure: Option<u32>,
    ayar: Option<PathBuf>,
    guncelle_uygula: bool,
    hedef: Option<PathBuf>,
    bekle: Option<u32>,
}

fn secenekleri_coz(arg: &[String]) -> Result<Secenekler, String> {
    let mut s = Secenekler::default();
    let mut i = arg.iter();
    while let Some(ad) = i.next() {
        // `--ayar --kuru` gibi bir yazımda güvenlik bayrağı sessizce değer sayılmasın.
        let mut deger = || i.next().filter(|d| !d.starts_with("--")).ok_or(format!("{ad} bir değer ister"));
        let sayi = |d: &String| d.parse::<u32>().map_err(|_| format!("{ad} tam sayı ister: {d}"));
        match ad.as_str() {
            "--kuru" => s.kuru = true,
            "--panel" | "--studyo" => s.panel = true,
            "--surum" => s.surum = true,
            "--guncelle-uygula" => s.guncelle_uygula = true,
            "--sure" => s.sure = Some(sayi(deger()?)?),
            "--bekle" => s.bekle = Some(sayi(deger()?)?),
            "--ayar" => s.ayar = Some(PathBuf::from(deger()?)),
            "--hedef" => s.hedef = Some(PathBuf::from(deger()?)),
            _ => return Err(format!("bilinmeyen seçenek: {ad}")),
        }
    }
    Ok(s)
}

/// Çalışılan dosyalar. `--ayar` verilmişse hepsi o dosyanın klasöründedir (gerçek veri kirlenmesin).
struct Dosyalar {
    ayar: PathBuf,
    gunluk: PathBuf,
    gecmis: PathBuf,
    isaret: PathBuf,
    guncelleme: PathBuf,
}

impl Dosyalar {
    fn new(ayar: Option<&Path>) -> Self {
        let test = ayar.map(|a| a.parent().unwrap_or(Path::new(".")));
        let veri = test.map(Path::to_path_buf).unwrap_or_else(yollar::varsayilan_veri_klasoru);
        Dosyalar {
            ayar: ayar.map(Path::to_path_buf).unwrap_or_else(|| veri.join(ayar::DOSYA)),
            gunluk: veri.join("echora.log"),
            gecmis: yollar::gecmis_yolu(test),
            isaret: yollar::kurtarma_isareti(test),
            guncelleme: test.map(|t| t.join("guncelleme")).unwrap_or_else(guncelleme::varsayilan_klasor),
        }
    }
}

/// Geçmiş dosyası yoksa 0.3'ün günlüğünden çıkarılır (bir kez).
fn gecmisi_hazirla(gecmis_yolu: &Path, gunluk_yolu: &Path) {
    if gecmis_yolu.exists() {
        return;
    }
    let eski = [gunluk_yolu.with_extension("log.1"), gunluk_yolu.to_path_buf()]
        .iter()
        .filter_map(|y| std::fs::read(y).ok())
        .map(|b| String::from_utf8_lossy(&b).into_owned())
        .collect::<String>();
    let olaylar = gecmis::eski_gunlukten(&eski);
    let metin: String = olaylar.iter().map(gecmis::Olay::satir).collect();
    match dosya::atomik_yaz(gecmis_yolu, &metin) {
        Ok(()) => gunluk::yaz(&format!("karanlık geçmişi günlükten kuruldu ({} olay)", olaylar.len())),
        Err(h) => gunluk::yaz(&format!("UYARI: karanlık geçmişi kurulamadı: {h}")),
    }
}

/// Adlı kilidi alır; zaten varsa `false`. Tutamaç süreç sonuna dek bilerek açık kalır.
fn tek_ornek(ad: PCWSTR) -> bool {
    // SAFETY: NUL sonlu sabit ad; GetLastError hemen sonra, aynı iş parçacığında.
    unsafe {
        let _tutamac = CreateMutexW(None, false, ad);
        GetLastError() != ERROR_ALREADY_EXISTS
    }
}

fn konum() -> Option<(PathBuf, kurulum::Konum)> {
    let exe = std::env::current_exe().ok()?;
    let k = kurulum::konum(&exe, kurulum::kurulum_klasoru().as_deref());
    Some((exe, k))
}

fn main() {
    let arg: Vec<String> = std::env::args().skip(1).collect();
    let secenekler = secenekleri_coz(&arg);
    if secenekler.as_ref().is_ok_and(|s| s.surum) {
        surum_yazdir();
        return;
    }
    let ayar_arg = secenekler.as_ref().ok().and_then(|s| s.ayar.clone());
    let tasima = if ayar_arg.is_none() { yollar::eski_klasorleri_tasi() } else { None };
    let d = Dosyalar::new(ayar_arg.as_deref());
    gunluk::baslat(d.gunluk.clone());
    if let Some(n) = tasima {
        gunluk::yaz(&n);
    }
    let s = match secenekler {
        Ok(s) => s,
        Err(h) => {
            gunluk::yaz(&format!("HATA: komut satırı: {h}"));
            std::process::exit(2);
        }
    };

    // Tek örnek kilidi ALINMAZ: eski süreç kilidi tutarken başlar ve onun bitmesini bekler.
    if s.guncelle_uygula {
        let (Some(hedef), Some(bekle)) = (&s.hedef, s.bekle) else {
            gunluk::yaz("HATA: --guncelle-uygula, --hedef ve --bekle ister");
            std::process::exit(2);
        };
        std::process::exit(guncelleyici::uygula(hedef, bekle, &d.guncelleme));
    }

    // SAFETY: süreç genelinde, pencere oluşturulmadan önce bir kez.
    let _ = unsafe { SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2) };

    let konum = konum();
    let kurulmamis = arg.is_empty() && matches!(konum, Some((_, kurulum::Konum::Kurulmamis)));
    if s.panel || kurulmamis {
        std::process::exit(panel_kipi(&d, kurulmamis));
    }

    // Kuru örnek gerçek örneği engellemez, ondan etkilenmez.
    if !tek_ornek(if s.kuru { w!("Local\\Echora.TekOrnek.Kuru") } else { w!("Local\\Echora.TekOrnek") }) {
        return;
    }
    if let (false, None, Some((exe, kurulum::Konum::Kurulu))) = (s.kuru, &s.ayar, &konum) {
        for n in exe.parent().map(kurulum::yarim_kalanlari_onar).unwrap_or_default() {
            gunluk::yaz(&format!("kurulum: {n}"));
        }
    }
    if let Err(h) = calistir(s, d) {
        gunluk::yaz(&format!("HATA: {h}"));
        std::process::exit(1);
    }
}

fn panel_kipi(d: &Dosyalar, kurulum: bool) -> i32 {
    if !tek_ornek(w!("Local\\Echora.Panel")) {
        // SAFETY: salt pencere arama ve öne getirme.
        unsafe {
            if let Ok(h) = FindWindowW(None, w!("Echora Paneli")) {
                if IsIconic(h).as_bool() {
                    let _ = ShowWindow(h, SW_RESTORE);
                }
                let _ = SetForegroundWindow(h);
            }
        }
        return 0;
    }
    let secenekler = panel::Secenekler {
        ayar_yolu: d.ayar.clone(),
        gecmis_yolu: d.gecmis.clone(),
        gunluk_yolu: d.gunluk.clone(),
        guncelleme_klasoru: d.guncelleme.clone(),
        exe: std::env::current_exe().unwrap_or_else(|_| PathBuf::from("echora.exe")),
        kurulum,
    };
    match panel::calistir(secenekler) {
        Ok(()) => 0,
        Err(h) => {
            gunluk::yaz(&format!("HATA: panel: {h}"));
            1
        }
    }
}

fn calistir(s: Secenekler, d: Dosyalar) -> Result<(), String> {
    let (ayar, uyari) = ayar_dosyasi::yukle(&d.ayar);
    gunluk::yaz(&format!("başladı: Echora {}{}", guncelleyici::SURUM, if s.kuru { " (kuru kip)" } else { "" }));
    gecmisi_hazirla(&d.gecmis, &d.gunluk);
    // Kutu: pencere, durum işaretçisini mesaj döngüsü bitene dek tutar.
    let mut u =
        Box::new(tepsi::Uygulama::new(ayar, d.ayar, s.ayar, s.kuru, d.guncelleme, d.isaret, d.gecmis));
    let hwnd = tepsi::pencere_olustur(&mut *u)?;
    if let Some(m) = uyari {
        gunluk::yaz(&format!("HATA: {m}"));
        tepsi::bildirim_balonu(hwnd, &m);
    }
    if let Some(sn) = s.sure {
        tepsi::sure_ayarla(hwnd, sn);
    }
    tepsi::guncelleme_zamanla(hwnd);
    tepsi::mesaj_dongusu();
    gunluk::yaz(if u.oturum_bitiyor { "çıkıldı (oturum kapanıyor)" } else { "çıkıldı" });
    Ok(())
}

/// `echora --surum`: `windows_subsystem` olduğu için önce üst sürecin konsoluna bağlanılır
/// (yönlendirilmiş çıktıda, ör. `echora --surum | more`, bu gerekmez).
fn surum_yazdir() {
    use std::io::Write;
    // SAFETY: konsolu olmayan GUI sürecinde üst sürecin konsoluna bağlanma; başarısızlık zararsız.
    let _ = unsafe { windows::Win32::System::Console::AttachConsole(windows::Win32::System::Console::ATTACH_PARENT_PROCESS) };
    let mut o = std::io::stdout();
    let _ = writeln!(o, "Echora {}", env!("CARGO_PKG_VERSION"));
    let _ = o.flush();
}

#[cfg(test)]
mod testler {
    use super::*;

    fn coz(a: &[&str]) -> Result<Secenekler, String> {
        secenekleri_coz(&a.iter().map(|s| s.to_string()).collect::<Vec<_>>())
    }

    #[test]
    fn komut_satiri() {
        assert_eq!(coz(&[]).unwrap(), Secenekler::default());
        let s = coz(&["--kuru", "--sure", "8", "--ayar", "a.toml"]).unwrap();
        assert_eq!((s.kuru, s.sure, s.ayar), (true, Some(8), Some(PathBuf::from("a.toml"))));
        // Eski kısayollar ve 0.3'ün güncelleyicisi.
        assert!(coz(&["--studyo"]).unwrap().panel && coz(&["--panel"]).unwrap().panel);
        let s = coz(&["--guncelle-uygula", "--hedef", "C:\\x", "--bekle", "12"]).unwrap();
        assert_eq!((s.guncelle_uygula, s.hedef, s.bekle), (true, Some(PathBuf::from("C:\\x")), Some(12)));
        for kotu in [&["--sure"][..], &["--sure", "x"], &["--ayar", "--kuru"], &["--bilinmeyen"]] {
            assert!(coz(kotu).is_err(), "{kotu:?}");
        }
    }

    #[test]
    fn gecmis_eski_gunlukten_bir_kez_kurulur() {
        let t = std::env::temp_dir().join(format!("echora-ana-{}", std::process::id()));
        std::fs::create_dir_all(&t).unwrap();
        let g = t.join("echora.log");
        std::fs::write(&g, "2026-12-22 20:11:58.556 yakınlık: monitör kapatıldı\n2026-12-22 20:12:59.304 yakınlık: ekran açılıyor\n").unwrap();
        let c = t.join("gecmis.csv");
        gecmisi_hazirla(&c, &g);
        assert_eq!(std::fs::read_to_string(&c).unwrap(), "k,2026-12-22 20:11:58,61\n");
        std::fs::write(&g, "").unwrap();
        gecmisi_hazirla(&c, &g);
        assert!(std::fs::read_to_string(&c).unwrap().starts_with("k,"), "ikinci kez kurulmaz");
        let _ = std::fs::remove_dir_all(&t);
    }
}
