//! Kurulum: dosyaları `%LOCALAPPDATA%\Programs\Echora`'ya kopyalama (yedekli, geri alınabilir),
//! Başlat menüsü kısayolları, 0.3 sürümünün artık kullanılmayan dosyalarının ve eski "Yankı"
//! kurulumunun temizliği.
//!
//! Hem kurulum sihirbazı (panel) hem güncelleyici (`echora.exe --guncelle-uygula`) aynı
//! `dosyalari_kur`'u kullanır. Saf kararlar (`konum`, `kopyalanacaklar`) birim testlidir.

use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use windows::core::{w, Interface, PCWSTR, PWSTR};
use windows::Win32::Foundation::{CloseHandle, HANDLE};
use windows::Win32::System::Com::{
    CoCreateInstance, CoInitializeEx, CoTaskMemFree, CoUninitialize, IPersistFile, CLSCTX_INPROC_SERVER,
    COINIT_APARTMENTTHREADED,
};
use windows::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W, TH32CS_SNAPPROCESS,
};
use windows::Win32::System::Threading::{
    OpenProcess, QueryFullProcessImageNameW, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION,
};
use windows::Win32::UI::Shell::{
    FOLDERID_Programs, IShellLinkW, SHGetKnownFolderPath, ShellExecuteW, ShellLink, KF_FLAG_DEFAULT,
};
use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;

use crate::ipc::ayni_yol;

pub const EXE_ADI: &str = "echora.exe";
/// Varsa kopyalanan belgeler.
pub const BELGELER: [&str; 2] = ["README.md", "UCUNCU-TARAF.txt"];
/// 0.3'ün exe yanına koyduğu, artık kullanılmayan kütüphaneler (başarılı kurulumdan sonra silinir).
pub const ESKI_DOSYALAR: [&str; 4] = ["libvosk.dll", "libstdc++-6.dll", "libgcc_s_seh-1.dll", "libwinpthread-1.dll"];
/// 0.3'ün exe'ye göre tanıma modeli klasörü (artık kullanılmıyor; silinir).
pub const ESKI_MODEL: &str = r"modeller\vosk-model-small-tr-0.3";
/// `%LOCALAPPDATA%` altındaki kurulum klasörü.
pub const KURULUM_GORELI: &str = r"Programs\Echora";
/// Eski adla kurulum klasörü ve exe'si.
pub const ESKI_KURULUM_GORELI: &str = r"Programs\Yanki";
pub const ESKI_EXE_ADI: &str = "yanki.exe";
/// Başlat menüsü klasör adları.
pub const MENU_KLASORU: &str = "Echora";
pub const ESKI_MENU_KLASORU: &str = "Yankı";

/// Örnek/duman sınaması kipinde kurulum hiçbir koşulda dosya yazmaz (iç bayrak).
static YAZMA_KAPALI: AtomicBool = AtomicBool::new(false);

pub fn yazmayi_kapat() {
    YAZMA_KAPALI.store(true, Ordering::SeqCst);
}

pub fn yazma_kapali_mi() -> bool {
    YAZMA_KAPALI.load(Ordering::SeqCst)
}

fn yerel() -> Option<PathBuf> {
    std::env::var_os("LOCALAPPDATA").map(PathBuf::from).filter(|p| p.is_absolute())
}

/// `%LOCALAPPDATA%\Programs\Echora`.
pub fn kurulum_klasoru() -> Option<PathBuf> {
    yerel().map(|l| l.join(KURULUM_GORELI))
}

/// `%LOCALAPPDATA%\Programs\Yanki`.
pub fn eski_kurulum_klasoru() -> Option<PathBuf> {
    yerel().map(|l| l.join(ESKI_KURULUM_GORELI))
}

/// Çalışan exe'nin konumu.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Konum {
    /// Kurulum klasöründen çalışıyor.
    Kurulu,
    /// `cargo` derleme klasöründen (`\target\`) çalışıyor: kurulmaz, güncellenmez.
    Gelistirme,
    /// Başka bir yerden (ör. açılmış sürüm zip'i): kurulum sihirbazı açılır.
    Kurulmamis,
}

/// Saf karar. `kurulum`: `kurulum_klasoru()`.
pub fn konum(exe: &Path, kurulum: Option<&Path>) -> Konum {
    if let (Some(k), Some(ust)) = (kurulum, exe.parent()) {
        if ayni_yol(ust, k) {
            return Konum::Kurulu;
        }
    }
    let e = exe.to_string_lossy().replace('/', "\\").to_lowercase();
    if e.contains(r"\target\") {
        return Konum::Gelistirme;
    }
    Konum::Kurulmamis
}

/// Kaynak klasörde kurulum için gereken dosya (yalnız exe) var mı?
pub fn kaynak_dogrula(kaynak: &Path) -> Result<(), String> {
    if !kaynak.join(EXE_ADI).is_file() {
        return Err(format!("{} içinde {EXE_ADI} yok", kaynak.display()));
    }
    Ok(())
}

/// Kopyalanacak dosyalar, kopyalanma sırasıyla: kaynakta bulunan belgeler, EN SON exe.
pub fn kopyalanacaklar(kaynak: &Path) -> Vec<&'static str> {
    let mut v: Vec<&'static str> = BELGELER.into_iter().filter(|b| kaynak.join(b).is_file()).collect();
    v.push(EXE_ADI);
    v
}

/// Dosya kilidi (çalışan exe, virüs tarayıcısı) geçici olabilir: paylaşım/erişim hatalarında
/// kısa aralıklarla yeniden denenir.
fn yeniden_dene<T>(mut is: impl FnMut() -> io::Result<T>) -> io::Result<T> {
    const DENEME: u32 = 10;
    let mut son = None;
    for i in 0..DENEME {
        match is() {
            Ok(t) => return Ok(t),
            Err(h) => {
                // 5 erişim engellendi, 32 paylaşım ihlali, 33 kilit ihlali.
                let gecici = matches!(h.raw_os_error(), Some(5 | 32 | 33)) || h.kind() == io::ErrorKind::PermissionDenied;
                if !gecici || i + 1 == DENEME {
                    return Err(h);
                }
                son = Some(h);
                std::thread::sleep(Duration::from_millis(500));
            }
        }
    }
    Err(son.unwrap_or_else(|| io::Error::other("yeniden deneme")))
}

/// Adın sonuna ek koyar (`with_extension` "0.3" gibi noktalı adlarda uzantıyı değiştirirdi).
fn ekli(p: &Path, ek: &str) -> PathBuf {
    let mut ad = p.file_name().map(|a| a.to_os_string()).unwrap_or_default();
    ad.push(ek);
    p.with_file_name(ad)
}

fn eski_yolu(p: &Path) -> PathBuf {
    ekli(p, ".eski")
}

/// Kurulumun sonucu.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KurulumOzeti {
    /// Kopyalanan dosya adları.
    pub dosyalar: Vec<String>,
    /// Eski sürüm dosyalarının temizliğine ilişkin notlar (silinenler / silinemeyenler).
    pub notlar: Vec<String>,
}

/// Geri alma kaydı: (hedefteki yol, kenara alınan eski kopya varsa yolu).
type Yapilanlar = Vec<(PathBuf, Option<PathBuf>)>;

fn dosyalari_geri_al(yapilanlar: &[(PathBuf, Option<PathBuf>)]) {
    for (yeni, eski) in yapilanlar.iter().rev() {
        let _ = yeniden_dene(|| match std::fs::remove_file(yeni) {
            Err(h) if h.kind() == io::ErrorKind::NotFound => Ok(()),
            r => r,
        });
        if let Some(e) = eski {
            let _ = yeniden_dene(|| std::fs::rename(e, yeni));
        }
    }
}

/// Tek dosyayı değiştirir: var olan `<ad>.eski` olarak kenara alınır, yenisi kopyalanır.
fn dosya_degistir(k: &Path, h: &Path, yapilanlar: &mut Yapilanlar) -> Result<(), String> {
    // Önce yanına tam kopya: exe'nin yerinde olmadığı an iki yeniden adlandırma arası kadar kısa olsun.
    let yeni = ekli(h, ".yeni");
    if let Err(x) = yeniden_dene(|| std::fs::copy(k, &yeni)) {
        let _ = std::fs::remove_file(&yeni);
        return Err(format!("{} kopyalanamadı: {x}", h.display()));
    }
    let eski = if h.exists() {
        let e = eski_yolu(h);
        let _ = std::fs::remove_file(&e);
        if let Err(x) = yeniden_dene(|| std::fs::rename(h, &e)) {
            let _ = std::fs::remove_file(&yeni);
            return Err(format!("{} kenara alınamadı (Echora çalışıyor olabilir): {x}", h.display()));
        }
        Some(e)
    } else {
        None
    };
    yapilanlar.push((h.to_path_buf(), eski));
    yeniden_dene(|| std::fs::rename(&yeni, h)).map_err(|x| {
        let _ = std::fs::remove_file(&yeni);
        format!("{} yerine konamadı: {x}", h.display())
    })
}

/// Yol, bağ (sembolik bağ / junction) olmayan gerçek bir klasör mü?
fn gercek_klasor(p: &Path) -> bool {
    std::fs::symlink_metadata(p).is_ok_and(|m| m.is_dir())
}

/// 0.3'ten kalan kütüphaneleri ve tanıma modelini siler: yalnız tam bu adlar, bağlar izlenmez.
/// `modeller` yalnız boş kaldıysa silinir. Silinemeyen kurulumu başarısız SAYDIRMAZ, not edilir.
///
/// `sabirli`: kilitli dosya kısa süre yeniden denenir (kurulumda); açılışta tek deneme yapılır.
fn eskileri_sil(hedef: &Path, sabirli: bool) -> Vec<String> {
    let dene = |mut is: Box<dyn FnMut() -> io::Result<()> + '_>| if sabirli { yeniden_dene(is) } else { is() };
    let mut notlar = Vec::new();
    let mut not_et = |ad: &str, sonuc: io::Result<()>| {
        notlar.push(match sonuc {
            Ok(()) => format!("eski sürümden kalan {ad} silindi"),
            Err(h) => format!("eski sürümden kalan {ad} silinemedi: {h}"),
        });
    };
    for ad in ESKI_DOSYALAR {
        let p = hedef.join(ad);
        if std::fs::symlink_metadata(&p).is_ok_and(|m| m.is_file()) {
            not_et(ad, dene(Box::new(|| std::fs::remove_file(&p))));
        }
    }
    let model = hedef.join(ESKI_MODEL);
    let Some(modeller) = model.parent() else { return notlar };
    if !gercek_klasor(modeller) {
        return notlar;
    }
    // `.eski` / `.yeni`: 0.3 kurulumu yarıda kesildiyse kalan model kopyaları.
    for ek in ["", ".eski", ".yeni"] {
        let p = ekli(&model, ek);
        if gercek_klasor(&p) {
            // `remove_dir_all` içerideki bağları izlemez, yalnız bağın kendisini siler.
            not_et(&format!("{ESKI_MODEL}{ek}"), dene(Box::new(|| std::fs::remove_dir_all(&p))));
        }
    }
    // Özyinelemesiz: klasörde başka bir şey varsa olduğu gibi kalır.
    let _ = std::fs::remove_dir(modeller);
    notlar
}

/// `kaynak`taki belgeleri ve exe'yi `hedef`e kopyalar, ardından 0.3'ten kalan dosyaları siler.
///
/// EXE EN SON değişir: yarıda kesilirse eski exe yerinde kalır. Var olan her dosya önce `<ad>.eski`
/// olarak kenara alınır; bir adım başarısız olursa yapılanlar geri alınır ve hata döner. Başarıda
/// `.eski`ler silinir. Süreç bu arada ölürse kalan `.eski`ler bir sonraki açılışta
/// `yarim_kalanlari_onar` ile toparlanır.
pub fn dosyalari_kur(kaynak: &Path, hedef: &Path) -> Result<KurulumOzeti, String> {
    if yazma_kapali_mi() {
        return Err("örnek kipinde kurulum yapılmaz".into());
    }
    kaynak_dogrula(kaynak)?;
    if ayni_yol(kaynak, hedef) {
        return Err("kaynak ve hedef aynı klasör".into());
    }
    std::fs::create_dir_all(hedef).map_err(|h| format!("{} oluşturulamadı: {h}", hedef.display()))?;

    let mut yapilanlar: Yapilanlar = Vec::new();
    let dosyalar = kopyalanacaklar(kaynak);
    for ad in &dosyalar {
        if let Err(h) = dosya_degistir(&kaynak.join(ad), &hedef.join(ad), &mut yapilanlar) {
            dosyalari_geri_al(&yapilanlar);
            return Err(h);
        }
    }

    // Başarı: kenara alınanlar silinir (silinemezse zararsız; açılışta toparlanır).
    for (_, eski) in &yapilanlar {
        if let Some(e) = eski {
            let _ = std::fs::remove_file(e);
        }
    }
    let notlar = eskileri_sil(hedef, true);
    Ok(KurulumOzeti { dosyalar: dosyalar.into_iter().map(String::from).collect(), notlar })
}

/// Yarıda kesilmiş bir kurulumun artıklarını toparlar (açılışta, kurulu klasör için): bir
/// `<ad>.eski` dosyasının karşılığı yoksa ya da 0 baytsa eski dosya geri konur, değilse `.eski`
/// silinir. Artık kullanılmayan kütüphanelerin `.eski`leri geri konmaz, silinir. Dönen: yapılanların
/// notları.
pub fn yarim_kalanlari_onar(hedef: &Path) -> Vec<String> {
    let mut notlar = Vec::new();
    if yazma_kapali_mi() {
        return notlar;
    }
    if let Ok(liste) = std::fs::read_dir(hedef) {
        for g in liste.flatten() {
            let yol = g.path();
            let ad = g.file_name().to_string_lossy().into_owned();
            let Some(asil_ad) = ad.strip_suffix(".eski") else { continue };
            if !yol.is_file() || asil_ad.is_empty() {
                continue;
            }
            let asil = hedef.join(asil_ad);
            let kullanilmiyor = ESKI_DOSYALAR.iter().any(|e| e.eq_ignore_ascii_case(asil_ad));
            let bozuk = std::fs::metadata(&asil).map(|m| m.len() == 0).unwrap_or(true);
            if bozuk && !kullanilmiyor {
                let _ = std::fs::remove_file(&asil);
                if std::fs::rename(&yol, &asil).is_ok() {
                    notlar.push(format!("yarım kalan kurulumdan {asil_ad} geri yüklendi"));
                }
            } else if std::fs::remove_file(&yol).is_ok() {
                notlar.push(format!("artık {ad} silindi"));
            }
        }
    }
    let _ = std::fs::remove_file(ekli(&hedef.join(EXE_ADI), ".yeni"));
    // Kurulumda kilitli olduğu için kalmış 0.3 dosyaları.
    notlar.extend(eskileri_sil(hedef, false));
    notlar
}

// --- Süreçler ---

fn surec_yolu(pid: u32) -> Option<PathBuf> {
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

struct Anlik(HANDLE);
impl Drop for Anlik {
    fn drop(&mut self) {
        // SAFETY: CreateToolhelp32Snapshot'ın döndürdüğü tutamaç.
        unsafe {
            let _ = CloseHandle(self.0);
        }
    }
}

/// Görüntüsü tam olarak `exe` olan çalışan süreçlerin kimlikleri (salt okuma; bu süreç hariç).
pub fn calisan_surecler(exe: &Path) -> Vec<u32> {
    let ad = exe.file_name().map(|a| a.to_string_lossy().to_lowercase()).unwrap_or_default();
    let kendi = std::process::id();
    let mut v = Vec::new();
    // SAFETY: salt-okuma anlık görüntüsü; tutamaç `Anlik` düşerken kapanır.
    let Ok(h) = (unsafe { CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) }) else { return v };
    let anlik = Anlik(h);
    let mut g = PROCESSENTRY32W { dwSize: std::mem::size_of::<PROCESSENTRY32W>() as u32, ..Default::default() };
    // SAFETY: `g` doğru boyutla başlatıldı.
    let mut var = unsafe { Process32FirstW(anlik.0, &mut g) }.is_ok();
    while var {
        let son = g.szExeFile.iter().position(|&c| c == 0).unwrap_or(g.szExeFile.len());
        let surec_adi = String::from_utf16_lossy(&g.szExeFile[..son]).to_lowercase();
        if surec_adi == ad && g.th32ProcessID != kendi {
            if surec_yolu(g.th32ProcessID).is_some_and(|y| ayni_yol(&y, exe)) {
                v.push(g.th32ProcessID);
            }
        }
        // SAFETY: yukarıdakiyle aynı.
        var = unsafe { Process32NextW(anlik.0, &mut g) }.is_ok();
    }
    v
}

// --- Başlat menüsü ---

fn genis(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

fn genis_yol(p: &Path) -> Vec<u16> {
    genis(&p.to_string_lossy())
}

/// Kullanıcının Başlat menüsü "Programlar" klasörü.
pub fn programlar_klasoru() -> Result<PathBuf, String> {
    // SAFETY: dönen PWSTR CoTaskMemFree ile bırakılır.
    unsafe {
        let p = SHGetKnownFolderPath(&FOLDERID_Programs, KF_FLAG_DEFAULT, None).map_err(|h| format!("Başlat menüsü klasörü bulunamadı: {h}"))?;
        let yol = p.to_string().map_err(|h| h.to_string());
        CoTaskMemFree(Some(p.0 as *const _));
        yol.map(PathBuf::from)
    }
}

/// Bu iş parçacığında COM'u açar; düşerken kapatır (yalnız açılış başarılıysa).
struct Com(bool);
impl Com {
    fn ac() -> Self {
        // SAFETY: iş parçacığı başına; eşleşen CoUninitialize Drop'ta.
        Com(unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) }.is_ok())
    }
}
impl Drop for Com {
    fn drop(&mut self) {
        if self.0 {
            // SAFETY: başarılı CoInitializeEx ile eşleşir.
            unsafe { CoUninitialize() };
        }
    }
}

fn kisayol_yaz(lnk: &Path, hedef: &Path, arguman: &str, aciklama: &str) -> Result<(), String> {
    let calisma = hedef.parent().unwrap_or(Path::new("."));
    let (h, a, c, d, l) = (genis_yol(hedef), genis(arguman), genis_yol(calisma), genis(aciklama), genis_yol(lnk));
    // SAFETY: tüm metinler NUL'lu ve çağrı boyunca yaşar; COM nesnesi bu iş parçacığında.
    unsafe {
        let k: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER).map_err(|x| format!("kısayol nesnesi: {x}"))?;
        k.SetPath(PCWSTR(h.as_ptr())).map_err(|x| x.to_string())?;
        k.SetArguments(PCWSTR(a.as_ptr())).map_err(|x| x.to_string())?;
        k.SetWorkingDirectory(PCWSTR(c.as_ptr())).map_err(|x| x.to_string())?;
        k.SetDescription(PCWSTR(d.as_ptr())).map_err(|x| x.to_string())?;
        k.SetIconLocation(PCWSTR(h.as_ptr()), 0).map_err(|x| x.to_string())?;
        let p: IPersistFile = k.cast().map_err(|x| x.to_string())?;
        p.Save(PCWSTR(l.as_ptr()), true).map_err(|x| format!("{} yazılamadı: {x}", lnk.display()))
    }
}

const ACIKLAMA: &str = "Hareketsizlikte ekranı karartır";

/// `menu` klasörüne "Echora" ve "Echora Paneli" kısayollarını yazar; 0.3'ün "Echora Stüdyo"
/// kısayolunu siler.
fn kisayollari_yaz(menu: &Path, exe: &Path) -> Result<(), String> {
    let _com = Com::ac();
    std::fs::create_dir_all(menu).map_err(|h| format!("{} oluşturulamadı: {h}", menu.display()))?;
    kisayol_yaz(&menu.join("Echora.lnk"), exe, "", ACIKLAMA)?;
    kisayol_yaz(&menu.join("Echora Paneli.lnk"), exe, "--panel", "Echora ayarları")?;
    let _ = std::fs::remove_file(menu.join("Echora Stüdyo.lnk"));
    Ok(())
}

/// Başlat menüsünde Echora klasörü var mı.
pub fn menu_klasoru_var_mi() -> bool {
    programlar_klasoru().is_ok_and(|p| p.join(MENU_KLASORU).is_dir())
}

/// Başlat menüsü kısayollarını oluşturur; klasörü döner.
pub fn kisayollari_olustur(exe: &Path) -> Result<PathBuf, String> {
    if yazma_kapali_mi() {
        return Err("örnek kipinde kısayol yazılmaz".into());
    }
    let menu = programlar_klasoru()?.join(MENU_KLASORU);
    kisayollari_yaz(&menu, exe)?;
    Ok(menu)
}

/// Eski "Yankı" kurulumunu (çalışmıyorsa) kaldırır: kurulum klasörü, Başlat menüsü klasörü ve
/// eski kurulumu gösteren `Run\Yanki` değeri. Ayar klasörleri silinmez (Echora ilk açılışta
/// taşır). Dönen: kullanıcıya gösterilecek notlar.
pub fn eski_yanki_temizle() -> Result<Vec<String>, String> {
    if yazma_kapali_mi() {
        return Err("örnek kipinde eski kurulum temizlenmez".into());
    }
    let mut notlar = Vec::new();
    let Some(eski) = eski_kurulum_klasoru() else { return Ok(notlar) };
    let eski_exe = eski.join(ESKI_EXE_ADI);
    // Yalnız gerçekten eski Yankı kurulumu olan klasör silinir (yanki.exe yoksa dokunulmaz).
    if !eski_exe.is_file() {
        return Ok(notlar);
    }
    if !calisan_surecler(&eski_exe).is_empty() {
        notlar.push("Eski Yankı çalışıyor; kaldırılmadı. Tepsi menüsünden çıkıp kurulumu yeniden çalıştırın.".into());
        return Ok(notlar);
    }
    if eski.exists() {
        std::fs::remove_dir_all(&eski).map_err(|h| format!("{} silinemedi: {h}", eski.display()))?;
        notlar.push(format!("Eski Yankı kurulumu kaldırıldı: {}", eski.display()));
    }
    if let Ok(p) = programlar_klasoru() {
        let menu = p.join(ESKI_MENU_KLASORU);
        if menu.exists() && std::fs::remove_dir_all(&menu).is_ok() {
            notlar.push("Eski Başlat menüsü girdileri silindi.".into());
        }
    }
    if crate::kayit::eski_degeri_temizle(&eski_exe)? {
        notlar.push("Eski \"Windows ile başlat\" kaydı silindi.".into());
    }
    Ok(notlar)
}

/// Eski kurulum klasörü var mı (bilgi için).
pub fn eski_yanki_var_mi() -> bool {
    eski_kurulum_klasoru().is_some_and(|e| e.join(ESKI_EXE_ADI).is_file())
}

// --- Tarayıcı ---

/// Sabit bir https adresini varsayılan tarayıcıda açar (ör. sürüm notları).
pub fn adresi_ac(url: &str) -> Result<(), String> {
    if !url.starts_with("https://") {
        return Err("yalnız https adresleri açılır".into());
    }
    let u = genis(url);
    // SAFETY: metin NUL'lu ve çağrı boyunca yaşar.
    let r = unsafe { ShellExecuteW(None, w!("open"), PCWSTR(u.as_ptr()), PCWSTR::null(), PCWSTR::null(), SW_SHOWNORMAL) };
    if (r.0 as isize) <= 32 {
        return Err("tarayıcı açılamadı".into());
    }
    Ok(())
}

#[cfg(test)]
mod testler {
    use super::*;

    struct Gecici(PathBuf);
    impl Gecici {
        fn yeni(ad: &str) -> Self {
            let k = std::env::temp_dir().join(format!("echora-test-kurulum-{ad}-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&k);
            std::fs::create_dir_all(&k).unwrap();
            Gecici(k)
        }
    }
    impl Drop for Gecici {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    /// Sahte sürüm klasörü (gerçek exe değil; yalnız dosya kopyalama sınanır).
    fn sahte_kaynak(k: &Path, surum: &str) {
        std::fs::create_dir_all(k).unwrap();
        std::fs::write(k.join(EXE_ADI), format!("exe {surum}")).unwrap();
        std::fs::write(k.join("README.md"), format!("oku {surum}")).unwrap();
    }

    /// 0.3 kurulumundan kalan kütüphaneler ve tanıma modeli.
    fn eski_surum_dosyalari(h: &Path) {
        std::fs::create_dir_all(h.join(ESKI_MODEL).join("ivector")).unwrap();
        for d in ESKI_DOSYALAR {
            std::fs::write(h.join(d), d).unwrap();
        }
        std::fs::write(h.join(ESKI_MODEL).join("final.mdl"), "model").unwrap();
        std::fs::write(h.join(ESKI_MODEL).join("ivector").join("final.ie"), "ie").unwrap();
    }

    fn metin(p: &Path) -> String {
        std::fs::read_to_string(p).unwrap()
    }

    #[test]
    fn konum_karari() {
        let k = PathBuf::from(r"C:\Users\x\AppData\Local\Programs\Echora");
        assert_eq!(konum(&k.join("echora.exe"), Some(&k)), Konum::Kurulu);
        assert_eq!(konum(Path::new(r"c:\users\X\appdata\local\programs\echora\ECHORA.exe"), Some(&k)), Konum::Kurulu);
        assert_eq!(konum(Path::new(r"C:\kod\ekran\target\release\echora.exe"), Some(&k)), Konum::Gelistirme);
        assert_eq!(konum(Path::new(r"C:\kod\Target\Debug\echora.exe"), Some(&k)), Konum::Gelistirme);
        assert_eq!(konum(Path::new(r"C:\Users\x\Downloads\Echora-0.1.0-win64\echora.exe"), Some(&k)), Konum::Kurulmamis);
        // Kurulum klasörünün alt klasörü kurulu sayılmaz.
        assert_eq!(konum(&k.join("alt").join("echora.exe"), Some(&k)), Konum::Kurulmamis);
        assert_eq!(konum(Path::new(r"C:\x\echora.exe"), None), Konum::Kurulmamis);
    }

    #[test]
    fn kopyalanacaklar_belgeleri_varsa_ekler_exe_en_sonda() {
        let t = Gecici::yeni("liste");
        sahte_kaynak(&t.0, "1");
        assert_eq!(kopyalanacaklar(&t.0), ["README.md", EXE_ADI]);
    }

    #[test]
    fn kurulum_yalniz_exe_ve_belgeleri_kopyalar() {
        let t = Gecici::yeni("kur");
        let (k1, k2, h) = (t.0.join("k1"), t.0.join("k2"), t.0.join("hedef"));
        sahte_kaynak(&k1, "1");
        sahte_kaynak(&k2, "2");
        // Kaynaktaki köprü dosyaları (0.3 güncelleyicisi için) kopyalanmaz.
        eski_surum_dosyalari(&k1);
        let o = dosyalari_kur(&k1, &h).unwrap();
        assert_eq!(o.dosyalar, ["README.md", EXE_ADI]);
        assert!(o.notlar.is_empty());
        assert!(!h.join("modeller").exists() && !h.join(ESKI_DOSYALAR[0]).exists());
        assert!(k1.join(ESKI_DOSYALAR[0]).is_file());
        dosyalari_kur(&k2, &h).unwrap();
        assert_eq!(metin(&h.join(EXE_ADI)), "exe 2");
        assert!(!h.join("echora.exe.eski").exists());
        // Kaynak = hedef reddedilir.
        assert!(dosyalari_kur(&h, &h).is_err());
    }

    #[test]
    fn basarili_kurulum_eski_surum_dosyalarini_siler() {
        let t = Gecici::yeni("eski");
        let (k, h) = (t.0.join("k"), t.0.join("hedef"));
        sahte_kaynak(&k, "2");
        std::fs::create_dir_all(&h).unwrap();
        eski_surum_dosyalari(&h);
        std::fs::write(h.join("baska.dll"), "x").unwrap();
        let o = dosyalari_kur(&k, &h).unwrap();
        assert_eq!(o.notlar.len(), ESKI_DOSYALAR.len() + 1);
        assert!(ESKI_DOSYALAR.iter().all(|d| !h.join(d).exists()));
        assert!(!h.join("modeller").exists());
        assert!(h.join("baska.dll").is_file());
    }

    #[test]
    fn modeller_klasorunde_baska_sey_varsa_kalir_ve_bag_izlenmez() {
        let t = Gecici::yeni("bag");
        let (k, h, disari) = (t.0.join("k"), t.0.join("hedef"), t.0.join("disari"));
        sahte_kaynak(&k, "2");
        eski_surum_dosyalari(&h);
        std::fs::write(h.join("modeller").join("benim.txt"), "x").unwrap();
        dosyalari_kur(&k, &h).unwrap();
        assert!(!h.join(ESKI_MODEL).exists());
        assert!(h.join("modeller").join("benim.txt").is_file());
        // `modeller` bir junction ise içindekilere dokunulmaz.
        std::fs::remove_dir_all(h.join("modeller")).unwrap();
        eski_surum_dosyalari(&disari);
        let durum = std::process::Command::new("cmd")
            .args(["/c", "mklink", "/J"])
            .arg(h.join("modeller"))
            .arg(disari.join("modeller"))
            .output()
            .unwrap();
        assert!(durum.status.success());
        dosyalari_kur(&k, &h).unwrap();
        assert!(disari.join(ESKI_MODEL).join("final.mdl").is_file());
        std::fs::remove_dir(h.join("modeller")).unwrap();
    }

    #[test]
    fn silinemeyen_eski_dosya_kurulumu_basarisiz_saymaz() {
        use std::os::windows::fs::OpenOptionsExt;
        let t = Gecici::yeni("kilit");
        let (k, h) = (t.0.join("k"), t.0.join("hedef"));
        sahte_kaynak(&k, "2");
        std::fs::create_dir_all(&h).unwrap();
        std::fs::write(h.join(ESKI_DOSYALAR[0]), "x").unwrap();
        let kilit = std::fs::File::options().read(true).share_mode(0).open(h.join(ESKI_DOSYALAR[0])).unwrap();
        let o = dosyalari_kur(&k, &h).unwrap();
        drop(kilit);
        assert!(o.notlar.iter().any(|n| n.contains("silinemedi")));
        assert_eq!(metin(&h.join(EXE_ADI)), "exe 2");
    }

    #[test]
    fn kurulum_hatasinda_eskiler_geri_doner() {
        let t = Gecici::yeni("geri");
        let (k1, k2, h) = (t.0.join("k1"), t.0.join("k2"), t.0.join("hedef"));
        sahte_kaynak(&k1, "1");
        sahte_kaynak(&k2, "2");
        dosyalari_kur(&k1, &h).unwrap();
        eski_surum_dosyalari(&h);
        // Exe adımı başarısız ("echora.exe.eski" adında dolu bir klasör var → kenara alınamaz):
        // o ana dek değiştirilen belge geri alınır, eski sürüm dosyalarına dokunulmaz.
        let engel = h.join("echora.exe.eski");
        std::fs::create_dir_all(engel.join("dolu")).unwrap();
        assert!(dosyalari_kur(&k2, &h).is_err());
        assert_eq!(metin(&h.join(EXE_ADI)), "exe 1");
        assert_eq!(metin(&h.join("README.md")), "oku 1");
        assert!(!h.join("README.md.eski").exists());
        assert!(h.join(ESKI_DOSYALAR[0]).is_file() && h.join(ESKI_MODEL).join("final.mdl").is_file());
        // Engel kalkınca aynı kurulum başarılı.
        std::fs::remove_dir_all(&engel).unwrap();
        dosyalari_kur(&k2, &h).unwrap();
        assert_eq!(metin(&h.join(EXE_ADI)), "exe 2");
    }

    #[test]
    fn yarim_kalan_kurulum_onarilir() {
        let t = Gecici::yeni("onar");
        let h = t.0.join("hedef");
        sahte_kaynak(&h, "1");
        // exe yarım kaldı (0 bayt) → eskisi geri gelir; asıl yoksa geri gelir; kullanılmayan
        // kütüphanenin `.eski`si geri konmaz.
        std::fs::write(h.join("echora.exe.eski"), "exe eski").unwrap();
        std::fs::write(h.join(EXE_ADI), "").unwrap();
        std::fs::write(h.join("libvosk.dll.eski"), "dll eski").unwrap();
        std::fs::write(h.join("README.md.eski"), "oku eski").unwrap();
        std::fs::remove_file(h.join("README.md")).unwrap();
        let notlar = yarim_kalanlari_onar(&h);
        assert_eq!(notlar.len(), 3);
        assert_eq!(metin(&h.join(EXE_ADI)), "exe eski");
        assert_eq!(metin(&h.join("README.md")), "oku eski");
        assert!(!h.join("libvosk.dll").exists());
        assert!(!h.join("libvosk.dll.eski").exists() && !h.join("echora.exe.eski").exists());
        assert!(yarim_kalanlari_onar(&h).is_empty());
    }

    #[test]
    fn eksik_kaynak_reddedilir_hedefe_dokunulmaz() {
        let t = Gecici::yeni("eksik");
        let (k, h) = (t.0.join("k"), t.0.join("h"));
        sahte_kaynak(&k, "1");
        std::fs::remove_file(k.join(EXE_ADI)).unwrap();
        assert!(dosyalari_kur(&k, &h).unwrap_err().contains(EXE_ADI));
        assert!(!h.exists());
    }

    #[test]
    fn kisayollar_yazilir_studyo_silinir() {
        let t = Gecici::yeni("menu");
        let menu = t.0.join("menu");
        std::fs::create_dir_all(&menu).unwrap();
        std::fs::write(menu.join("Echora Stüdyo.lnk"), "eski").unwrap();
        kisayollari_yaz(&menu, &std::env::current_exe().unwrap()).unwrap();
        assert!(menu.join("Echora.lnk").is_file() && menu.join("Echora Paneli.lnk").is_file());
        assert!(!menu.join("Echora Stüdyo.lnk").exists());
    }

    #[test]
    fn kendi_surecimiz_listelenmez() {
        let exe = std::env::current_exe().unwrap();
        assert!(calisan_surecler(&exe).is_empty());
    }
}
