//! Tepsi: simge, menü, gizli ileti penceresi, panelden gelen istekler (`WM_COPYDATA`) ve güncelleme
//! akışı. Karartmanın kendisi `yonetici`dedir; burası yalnız `WM_*` yönlendirir.

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use cekirdek::{sure_metni, Ayar};
use sistem::guncelleyici::{self, DenetimSonucu, KurulumKarari, Surum};
use sistem::ipc::{self, CanliDurum, Engel};
use sistem::{ayar_dosyasi, gunluk};
use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::{HINSTANCE, HWND, LPARAM, LRESULT, POINT, WPARAM};
use windows::Win32::System::DataExchange::COPYDATASTRUCT;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Shell::{
    Shell_NotifyIconW, NIF_ICON, NIF_INFO, NIF_MESSAGE, NIF_TIP, NIIF_ERROR, NIIF_INFO, NIM_ADD, NIM_DELETE,
    NIM_MODIFY, NIN_BALLOONHIDE, NIN_BALLOONTIMEOUT, NIN_BALLOONUSERCLICK, NOTIFYICONDATAW,
};
use windows::Win32::UI::WindowsAndMessaging::*;

use crate::yonetici::Yonetici;

const WM_TEPSI: u32 = WM_APP + 1;
/// Güncelleme denetimi bitti.
const WM_GUNCELLEME: u32 = WM_APP + 2;
/// Onaylanacak güncellemeyi kur (`WM_COPYDATA` içinde pencere yok edilmesin diye ertelenir).
const WM_GUNCELLEME_KUR: u32 = WM_APP + 3;
/// Karartma iş parçacığından sonuç var.
const WM_ISCI: u32 = WM_APP + 4;

const SIMGE_NO: u32 = 1;
const SURE_ZAMANLAYICI: usize = 1;
const SIMGE_ZAMANLAYICI: usize = 2;
const GUNCELLEME_ZAMANLAYICI: usize = 3;
const GUNCELLEME_ILK_MS: u32 = 60_000;
/// Sonraki tetiklenişler saatlik; denetim kararı son denetime göre (24 saat).
const GUNCELLEME_SAATLIK_MS: u32 = 60 * 60 * 1000;
const SIMGE_DENEME_ARALIGI_MS: u32 = 2000;
const SIMGE_EN_COK_DENEME: u32 = 5;

/// Kuru örnek ayrı sınıf kullanır: kuru sınama gerçek örneğe ulaşmaz.
const SINIF_GERCEK: PCWSTR = w!("Echora.Tepsi");
const SINIF_KURU: PCWSTR = w!("Echora.Tepsi.Kuru");

const KOMUT_PANEL: usize = 1;
const KOMUT_KARART: usize = 2;
const KOMUT_ACIK: usize = 3;
const KOMUT_KUR: usize = 4;
const KOMUT_CIKIS: usize = 5;
/// `KOMUT_UYANIK + dakika`
const KOMUT_UYANIK: usize = 1000;
const UYANIK_SECENEKLERI: [(u32, &str); 4] =
    [(30, "30 dakika"), (60, "1 saat"), (120, "2 saat"), (240, "4 saat")];

/// Kaynak kimlikleri (`build.rs` `SIMGELER` ile aynı).
const SIMGE_NORMAL: u16 = 101;
const SIMGE_BEKLIYOR: u16 = 102;
const SIMGE_YOK: u16 = 103;
const SIMGE_KARANLIK: u16 = 104;

/// "TaskbarCreated" iletisi (Explorer yeniden başlayınca simge yeniden eklenir).
static TASKBAR_CREATED: AtomicU32 = AtomicU32::new(0);

/// Pencerenin `GWLP_USERDATA`'sındaki durum; sahibi `main`'dir.
pub struct Uygulama {
    pub ayar: Ayar,
    pub ayar_yolu: PathBuf,
    /// `--ayar` ile verilen yol; panel aynısıyla başlatılır.
    pub ayar_arg: Option<PathBuf>,
    pub kuru: bool,
    pub yonetici: Yonetici,
    pub oturum_bitiyor: bool,
    kapaniyor: bool,
    hwnd: HWND,
    simgeler: Simgeler,
    simge_ekli: bool,
    simge_deneme: u32,
    /// Tepside gösterilen (simge, ipucu): değişmediyse kabuğa gidilmez.
    gosterilen: (u16, String),
    guncelleme_klasoru: PathBuf,
    denetim_suruyor: Arc<AtomicBool>,
    denetim_sonucu: Arc<Mutex<Option<(DenetimSonucu, bool)>>>,
    /// Bu süreçte doğrulanmış, kurulmayı bekleyen sürüm (beklenen özet bellekte).
    hazir: Option<guncelleyici::HazirSurum>,
    ilk_denetim_yapildi: bool,
    /// Son balon "indirildi, kurmak için tıklayın" balonu mu.
    guncelleme_balonu: bool,
}

/// Tepsi simgeleri: exe'ye gömülü `.ico` kaynaklarından, küçük simge boyutunda (DPI'ye göre)
/// yüklenir. Kaynak yoksa stok simgeye düşülür.
struct Simgeler {
    normal: Option<HICON>,
    bekliyor: Option<HICON>,
    yok: Option<HICON>,
    karanlik: Option<HICON>,
}

impl Simgeler {
    fn yukle() -> Self {
        // SAFETY: salt-okuma sorguları; modül tutamacı süreç boyunca geçerli.
        let (cx, cy, ornek) = unsafe {
            (GetSystemMetrics(SM_CXSMICON), GetSystemMetrics(SM_CYSMICON), GetModuleHandleW(None).ok().map(HINSTANCE::from))
        };
        let yukle = |kimlik: u16| -> Option<HICON> {
            // SAFETY: MAKEINTRESOURCE biçimi (kimlik işaretçi olarak); dönen simge Drop'ta yok edilir.
            let h = unsafe {
                LoadImageW(ornek, PCWSTR(kimlik as usize as *const u16), IMAGE_ICON, cx, cy, LR_DEFAULTCOLOR)
            }
            .ok()?;
            (!h.is_invalid()).then_some(HICON(h.0))
        };
        Simgeler {
            normal: yukle(SIMGE_NORMAL),
            bekliyor: yukle(SIMGE_BEKLIYOR),
            yok: yukle(SIMGE_YOK),
            karanlik: yukle(SIMGE_KARANLIK),
        }
    }
}

impl Drop for Simgeler {
    fn drop(&mut self) {
        for h in [self.normal, self.bekliyor, self.yok, self.karanlik].into_iter().flatten() {
            // SAFETY: LoadImageW ile (LR_SHARED olmadan) yüklenmiş simge.
            let _ = unsafe { DestroyIcon(h) };
        }
    }
}

impl Uygulama {
    pub fn new(
        ayar: Ayar,
        ayar_yolu: PathBuf,
        ayar_arg: Option<PathBuf>,
        kuru: bool,
        guncelleme_klasoru: PathBuf,
        isaret: PathBuf,
        gecmis: PathBuf,
    ) -> Self {
        Uygulama {
            ayar,
            ayar_yolu,
            ayar_arg,
            kuru,
            yonetici: Yonetici::new(WM_ISCI, kuru, isaret, gecmis),
            oturum_bitiyor: false,
            kapaniyor: false,
            hwnd: HWND::default(),
            simgeler: Simgeler::yukle(),
            simge_ekli: false,
            simge_deneme: 0,
            gosterilen: (0, String::new()),
            guncelleme_klasoru,
            denetim_suruyor: Arc::new(AtomicBool::new(false)),
            denetim_sonucu: Arc::new(Mutex::new(None)),
            hazir: None,
            ilk_denetim_yapildi: false,
            guncelleme_balonu: false,
        }
    }
}

fn genis(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

/// `dizi`'ye NUL'lu kopyalar, sığmayanı keser.
fn dizi_doldur(dizi: &mut [u16], metin: &str) {
    let mut i = 0;
    for u in metin.encode_utf16() {
        if i + 1 >= dizi.len() {
            break;
        }
        dizi[i] = u;
        i += 1;
    }
    // Kesim bir vekil ciftinin ortasina denk geldiyse (yuksek vekil yazildi, dusuk sigmadi) yarim
    // cift gecersiz UTF-16 olur; o birimi geri al.
    if i > 0 && (0xD800..=0xDBFF).contains(&dizi[i - 1]) {
        i -= 1;
    }
    dizi[i] = 0;
}

/// Tepsi simgesi ve ipucu. Saniye saniye değişen değer YAZILMAZ: ipucu yalnız durum değişince yenilenir.
fn gorunum(d: CanliDurum, bekleme_sn: u32) -> (u16, String) {
    match d {
        CanliDurum::Kapali => (SIMGE_BEKLIYOR, "Echora — karartma kapalı".into()),
        CanliDurum::MonitorYok => (SIMGE_YOK, "Echora — XG27UCDMG bağlı değil".into()),
        CanliDurum::Izliyor { .. } | CanliDurum::Sayiyor { .. } => {
            (SIMGE_NORMAL, format!("Echora — {} hareketsizlikte kararır", sure_metni(bekleme_sn.into())))
        }
        CanliDurum::Engelli(e) => (SIMGE_BEKLIYOR, format!("Echora — bekliyor: {}", engel_metni(e))),
        CanliDurum::Karanlik => (SIMGE_KARANLIK, "Echora — ekran dinleniyor".into()),
        CanliDurum::UyanikKal { .. } => (SIMGE_BEKLIYOR, "Echora — uyanık kalıyor".into()),
    }
}

fn engel_metni(e: Engel) -> &'static str {
    match e {
        Engel::Medya => "medya çalıyor",
        Engel::Gorusme => "mikrofon kullanımda",
        Engel::TamEkran => "tam ekran uygulama",
        Engel::Kilit => "oturum kilitli",
    }
}

fn simge_sec(u: &Uygulama, no: u16) -> HICON {
    let s = match no {
        SIMGE_BEKLIYOR => u.simgeler.bekliyor,
        SIMGE_YOK => u.simgeler.yok,
        SIMGE_KARANLIK => u.simgeler.karanlik,
        _ => u.simgeler.normal,
    };
    // SAFETY: stok simge paylaşılır, serbest bırakılmaz.
    s.unwrap_or_else(|| unsafe { LoadIconW(None, IDI_APPLICATION).unwrap_or_default() })
}

fn bildirim_verisi(hwnd: HWND) -> NOTIFYICONDATAW {
    NOTIFYICONDATAW {
        cbSize: std::mem::size_of::<NOTIFYICONDATAW>() as u32,
        hWnd: hwnd,
        uID: SIMGE_NO,
        ..Default::default()
    }
}

fn simge_ekle(u: &mut Uygulama) {
    let g = gorunum(u.yonetici.canli_durum(), u.ayar.bekleme_sn);
    let mut v = bildirim_verisi(u.hwnd);
    v.uFlags = NIF_ICON | NIF_MESSAGE | NIF_TIP;
    v.uCallbackMessage = WM_TEPSI;
    v.hIcon = simge_sec(u, g.0);
    dizi_doldur(&mut v.szTip, &g.1);
    // SAFETY: v tam ve geçerli doldurulmuş bir NOTIFYICONDATAW.
    u.simge_ekli = unsafe { Shell_NotifyIconW(NIM_ADD, &v).as_bool() };
    u.gosterilen = g;
    if u.simge_ekli {
        u.simge_deneme = 0;
        // SAFETY: pencere bu iş parçacığına ait.
        let _ = unsafe { KillTimer(Some(u.hwnd), SIMGE_ZAMANLAYICI) };
    } else {
        gunluk::yaz("HATA: tepsi simgesi eklenemedi; yeniden denenecek");
        // SAFETY: pencere bu iş parçacığına ait; aynı kimlikli zamanlayıcı yenilenir.
        let _ = unsafe { SetTimer(Some(u.hwnd), SIMGE_ZAMANLAYICI, SIMGE_DENEME_ARALIGI_MS, None) };
    }
}

/// En çok `SIMGE_EN_COK_DENEME`; olmazsa temiz çıkış (simgesiz süreçten kullanıcı çıkamaz).
fn simge_yeniden_dene(hwnd: HWND) {
    let Some(u) = uyg(hwnd) else { return };
    if u.simge_ekli {
        // SAFETY: pencere bu iş parçacığına ait.
        let _ = unsafe { KillTimer(Some(hwnd), SIMGE_ZAMANLAYICI) };
        return;
    }
    u.simge_deneme += 1;
    simge_ekle(u);
    if !u.simge_ekli && u.simge_deneme >= SIMGE_EN_COK_DENEME {
        gunluk::yaz("HATA: tepsi simgesi eklenemedi; temiz çıkılıyor");
        cikis_yap(hwnd);
    }
}

/// Durum değiştiyse simgeyi ve ipucunu yeniler.
fn simge_guncelle(u: &mut Uygulama) {
    let g = gorunum(u.yonetici.canli_durum(), u.ayar.bekleme_sn);
    if !u.simge_ekli || g == u.gosterilen {
        return;
    }
    let mut v = bildirim_verisi(u.hwnd);
    v.uFlags = NIF_ICON | NIF_TIP;
    v.hIcon = simge_sec(u, g.0);
    dizi_doldur(&mut v.szTip, &g.1);
    // SAFETY: yukarıdakiyle aynı.
    let _ = unsafe { Shell_NotifyIconW(NIM_MODIFY, &v) };
    u.gosterilen = g;
}

fn simge_sil(u: &mut Uygulama) {
    if u.simge_ekli {
        let v = bildirim_verisi(u.hwnd);
        // SAFETY: yukarıdakiyle aynı.
        let _ = unsafe { Shell_NotifyIconW(NIM_DELETE, &v) };
        u.simge_ekli = false;
    }
}

fn balon(u: &mut Uygulama, baslik: &str, metin: &str, hata: bool) {
    if !u.simge_ekli {
        return;
    }
    u.guncelleme_balonu = false; // yeni balon öncekinin yerini alır
    let mut v = bildirim_verisi(u.hwnd);
    v.uFlags = NIF_INFO;
    v.dwInfoFlags = if hata { NIIF_ERROR } else { NIIF_INFO };
    dizi_doldur(&mut v.szInfoTitle, baslik);
    dizi_doldur(&mut v.szInfo, metin);
    // SAFETY: yukarıdakiyle aynı.
    let _ = unsafe { Shell_NotifyIconW(NIM_MODIFY, &v) };
}

/// Pencerenin durumu. Dönen başvuru yalnız kısa süre tutulmalı: menü ve ileti kutusu gibi iç içe ileti
/// döngüleri aynı duruma yeniden ulaşabilir.
fn uyg<'a>(hwnd: HWND) -> Option<&'a mut Uygulama> {
    // SAFETY: GWLP_USERDATA yalnız `pencere_olustur`un verdiği, `main`in sahip olduğu ve pencere
    // yaşadığı sürece geçerli olan işaretçiyi (ya da 0'ı) taşır.
    let p = unsafe { GetWindowLongPtrW(hwnd, GWLP_USERDATA) } as *mut Uygulama;
    if p.is_null() { None } else { Some(unsafe { &mut *p }) }
}

/// Yöneticide bir iş yapar; sonra balonları gösterir ve simgeyi yeniler.
fn yonet<R>(hwnd: HWND, f: impl FnOnce(&mut Yonetici) -> R) -> Option<R> {
    let u = uyg(hwnd)?;
    let r = f(&mut u.yonetici);
    for m in u.yonetici.balonlari_al() {
        balon(u, "Echora", &m, true);
    }
    simge_guncelle(u);
    Some(r)
}

/// Paneli ayrı süreç olarak açar (tek örnek; açıksa öne gelir).
fn panel_ac(u: &mut Uygulama) {
    let sonuc = std::env::current_exe().and_then(|exe| {
        let mut k = std::process::Command::new(exe);
        k.arg("--panel");
        if let Some(a) = &u.ayar_arg {
            k.arg("--ayar").arg(a);
        }
        if u.kuru {
            k.env("ECHORA_KURU", "1");
        }
        k.spawn()
    });
    if let Err(h) = sonuc {
        gunluk::yaz(&format!("HATA: panel açılamadı: {h}"));
        balon(u, "Echora", &format!("Panel açılamadı: {h}"), true);
    }
}

fn menu_goster(hwnd: HWND) {
    let Some(u) = uyg(hwnd) else { return };
    let durum = u.yonetici.canli_durum();
    let (baslik, hazir, acik) = (gorunum(durum, u.ayar.bekleme_sn).1, u.hazir.map(|h| h.surum), u.ayar.acik);
    let kosul = |acik: bool, b: MENU_ITEM_FLAGS| if acik { b } else { MENU_ITEM_FLAGS(0) };
    let kullanilabilir = !matches!(durum, CanliDurum::Kapali | CanliDurum::MonitorYok);
    // SAFETY: menü bu iş parçacığında yaratılıp yok edilir; metinler çağrılar süresince yaşar.
    let secim = unsafe {
        let (Ok(m), Ok(alt)) = (CreatePopupMenu(), CreatePopupMenu()) else { return };
        let ekle = |m: HMENU, b: MENU_ITEM_FLAGS, no: usize, metin: &str| {
            let g = genis(metin);
            let _ = AppendMenuW(m, MF_STRING | b, no, PCWSTR(g.as_ptr()));
        };
        let ayrac = |m: HMENU| {
            let _ = AppendMenuW(m, MF_SEPARATOR, 0, PCWSTR::null());
        };
        ekle(m, MF_GRAYED, 0, baslik.trim_start_matches("Echora — "));
        ayrac(m);
        ekle(m, MENU_ITEM_FLAGS(0), KOMUT_PANEL, "Paneli aç");
        ekle(m, kosul(!kullanilabilir, MF_GRAYED), KOMUT_KARART, "Şimdi karart");
        for (dk, ad) in UYANIK_SECENEKLERI {
            ekle(alt, MENU_ITEM_FLAGS(0), KOMUT_UYANIK + dk as usize, ad);
        }
        if let CanliDurum::UyanikKal { kalan_sn } = durum {
            ayrac(alt);
            let kalan = sure_metni(u64::from(kalan_sn).div_ceil(60) * 60);
            ekle(alt, MENU_ITEM_FLAGS(0), KOMUT_UYANIK, &format!("Bitir ({kalan} kaldı)"));
        }
        let g = genis("Uyanık kal");
        let _ = AppendMenuW(m, MF_POPUP | kosul(!kullanilabilir, MF_GRAYED), alt.0 as usize, PCWSTR(g.as_ptr()));
        ekle(m, kosul(acik, MF_CHECKED), KOMUT_ACIK, "Karartma açık");
        if let Some(s) = hazir {
            ayrac(m);
            ekle(m, MENU_ITEM_FLAGS(0), KOMUT_KUR, &format!("Echora {s} sürümünü kur…"));
        }
        ayrac(m);
        ekle(m, MENU_ITEM_FLAGS(0), KOMUT_CIKIS, "Çık");
        let _ = SetMenuDefaultItem(m, KOMUT_PANEL as u32, 0);

        let mut p = POINT::default();
        let _ = GetCursorPos(&mut p);
        // Menü dışına tıklayınca kapansın diye pencere öne alınır (belgelenmiş gereklilik).
        let _ = SetForegroundWindow(hwnd);
        let r = TrackPopupMenu(m, TPM_RETURNCMD | TPM_RIGHTBUTTON | TPM_NONOTIFY, p.x, p.y, None, hwnd, None);
        let _ = PostMessageW(Some(hwnd), WM_NULL, WPARAM(0), LPARAM(0));
        let _ = DestroyMenu(m); // alt menü de birlikte yok edilir
        r.0 as usize
    };
    // İç içe döngüden sonra durum yeniden alınır.
    let Some(u) = uyg(hwnd) else { return };
    match secim {
        KOMUT_PANEL => panel_ac(u),
        KOMUT_KARART => {
            yonet(hwnd, |y| y.simdi_karart());
        }
        KOMUT_ACIK => acik_degistir(u),
        KOMUT_KUR => {
            guncellemeyi_kur(hwnd);
        }
        KOMUT_CIKIS => cikis_yap(hwnd),
        n if n >= KOMUT_UYANIK => {
            yonet(hwnd, |y| y.uyanik_kal((n - KOMUT_UYANIK) as u32));
        }
        _ => {}
    }
}

fn acik_degistir(u: &mut Uygulama) {
    let yeni = Ayar { acik: !u.ayar.acik, ..u.ayar.clone() };
    match ayar_dosyasi::degistir(&u.ayar_yolu, &u.ayar, &yeni) {
        Ok(a) => ayari_uygula(u, a),
        Err(h) => {
            gunluk::yaz(&format!("HATA: {h}"));
            balon(u, "Echora: ayar yazılamadı", &h, true);
        }
    }
}

fn ayari_uygula(u: &mut Uygulama, a: Ayar) {
    let otomatik_acildi = a.guncelleme_otomatik && !u.ayar.guncelleme_otomatik;
    u.ayar = a;
    if otomatik_acildi && !u.kuru {
        // SAFETY: pencere bu iş parçacığına ait; aynı kimlikli zamanlayıcı yenilenir.
        let _ = unsafe { SetTimer(Some(u.hwnd), GUNCELLEME_ZAMANLAYICI, GUNCELLEME_ILK_MS, None) };
    }
    let a = u.ayar.clone();
    yonet(u.hwnd, |y| y.ayar_uygula(&a));
}

/// Panel dosyayı yazdı: yeniden okunur. Bozuksa eski ayarla sürülür.
fn ayari_yeniden_yukle(u: &mut Uygulama) -> bool {
    match ayar_dosyasi::yeniden_oku(&u.ayar_yolu) {
        Ok(a) => {
            if a != u.ayar {
                ayari_uygula(u, a);
            }
            true
        }
        Err(h) => {
            gunluk::yaz(&format!("HATA: ayar okunamadı, eskisiyle sürülüyor: {h}"));
            false
        }
    }
}

/// Panelden gelen istek. 0: reddedildi.
fn ipc_al(hwnd: HWND, lp: LPARAM) -> usize {
    if lp.0 == 0 {
        return 0;
    }
    // SAFETY: WM_COPYDATA'nın lParam'ı bu çağrı boyunca geçerli bir COPYDATASTRUCT'tır.
    let c = unsafe { &*(lp.0 as *const COPYDATASTRUCT) };
    let veri: &[u8] = if c.cbData == 4 && !c.lpData.is_null() {
        // SAFETY: sistem `cbData` baytı kopyaladı; yalnız 4 baytlık veri beklenir.
        unsafe { std::slice::from_raw_parts(c.lpData as *const u8, 4) }
    } else {
        &[]
    };
    let Some(u) = uyg(hwnd) else { return 0 };
    if u.kapaniyor {
        return 0;
    }
    let evet = |b: Option<bool>| usize::from(b == Some(true));
    match c.dwData {
        ipc::DURUM => u.yonetici.canli_durum().paketle(),
        ipc::YENIDEN_YUKLE => usize::from(ayari_yeniden_yukle(u)),
        ipc::ONIZLE => evet(yonet(hwnd, |y| y.onizle())),
        ipc::SIMDI_KARART => evet(yonet(hwnd, |y| y.simdi_karart())),
        ipc::UYANIK_KAL => match veri.try_into().map(u32::from_le_bytes) {
            Ok(dk) => evet(yonet(hwnd, |y| y.uyanik_kal(dk))),
            Err(_) => 0,
        },
        ipc::GUNCELLEME_DENETLE => {
            guncelleme_baslat(u, true);
            1
        }
        ipc::GUNCELLEME_KUR if u.hazir.is_some() => {
            // SAFETY: kendi penceremize.
            let _ = unsafe { PostMessageW(Some(hwnd), WM_GUNCELLEME_KUR, WPARAM(0), LPARAM(0)) };
            1
        }
        _ => 0,
    }
}

/// Karanlık ekran açılır, bekleyen işler bırakılır. Yinelenmesi zararsız.
fn cikis_hazirla(u: &mut Uygulama) {
    if !std::mem::replace(&mut u.kapaniyor, true) {
        u.yonetici.cikis(u.oturum_bitiyor);
    }
}

fn cikis_yap(hwnd: HWND) {
    if let Some(u) = uyg(hwnd) {
        cikis_hazirla(u);
    }
    // SAFETY: pencere bu iş parçacığına ait.
    let _ = unsafe { DestroyWindow(hwnd) };
}

// --- Güncelleme ---

/// Açılışta: kuru kipte hiçbir şey yapılmaz (ağa çıkılmaz). Aksi halde durum dosyası toparlanır
/// (yarım "indiriliyor" ve bu süreçte doğrulanmamış "hazır" güncel'e döner; hazır zip bir sonraki
/// denetimde GitHub'daki SHA256SUMS ile yeniden doğrulanır), önceki kurulum hatası bir kez
/// bildirilir ve ilk denetim 60 sn sonraya kurulur.
pub fn guncelleme_zamanla(hwnd: HWND) {
    let Some(u) = uyg(hwnd) else { return };
    if u.kuru {
        gunluk::yaz("[kuru] güncelleyici kapalı: kuru kipte ağa çıkılmaz");
        return;
    }
    if let Some(h) = guncelleyici::baslangic_durumu(&u.guncelleme_klasoru) {
        gunluk::yaz(&format!("UYARI: önceki güncelleme uygulanamadı: {h}"));
        balon(u, "Echora: güncelleme uygulanamadı", &h, true);
    }
    // SAFETY: pencere bu iş parçacığına ait.
    let _ = unsafe { SetTimer(Some(hwnd), GUNCELLEME_ZAMANLAYICI, GUNCELLEME_ILK_MS, None) };
}

/// Zamanlayıcı (ilk: 60 sn, sonra saatlik) ve uyku dönüşü. İlk tetiklenişte otomatik açıksa
/// denetlenir; sonrakilerde yalnız son denetimden 24 saat geçtiyse (uyku/hazırda bekletmede
/// zamanlayıcı saymaz; karar `son_denetim`e göre verilir). Otomatik kapalıysa yalnız eski indirmeler
/// temizlenir.
fn guncelleme_zamani(hwnd: HWND) {
    let Some(u) = uyg(hwnd) else { return };
    if u.kuru || u.kapaniyor {
        // SAFETY: pencere bu iş parçacığına ait.
        let _ = unsafe { KillTimer(Some(hwnd), GUNCELLEME_ZAMANLAYICI) };
        return;
    }
    let ilk = !std::mem::replace(&mut u.ilk_denetim_yapildi, true);
    // SAFETY: pencere bu iş parçacığına ait; aynı kimlikli zamanlayıcı yenilenir.
    let _ = unsafe { SetTimer(Some(hwnd), GUNCELLEME_ZAMANLAYICI, GUNCELLEME_SAATLIK_MS, None) };
    if u.ayar.guncelleme_otomatik {
        let zamani = ilk
            || guncelleyici::denetim_zamani_mi(guncelleyici::son_denetim(&u.guncelleme_klasoru), sistem::guncelleme::simdi_unix());
        if zamani {
            guncelleme_baslat(u, false);
        }
    } else if ilk {
        let klasor = u.guncelleme_klasoru.clone();
        if klasor.is_dir() {
            let _ = std::thread::Builder::new()
                .name("guncelleme-temizlik".into())
                .spawn(move || guncelleyici::surum_klasorlerini_temizle(&klasor, Surum::simdiki(), None));
        }
    }
}

/// Uykudan/hazırda beklemeden dönüş: ağ hazır olsun diye karar 60 sn sonra aynı kuralla verilir.
fn uyku_donusu(hwnd: HWND) {
    let Some(u) = uyg(hwnd) else { return };
    if u.kuru || u.kapaniyor || !u.ayar.guncelleme_otomatik {
        return;
    }
    // SAFETY: pencere bu iş parçacığına ait; aynı kimlikli zamanlayıcı yenilenir.
    let _ = unsafe { SetTimer(Some(hwnd), GUNCELLEME_ZAMANLAYICI, GUNCELLEME_ILK_MS, None) };
}

/// Denetimi ayrı iş parçacığında başlatır (aynı anda tek denetim). `elle`: menü ya da panel
/// istedi; sonuç her durumda balonla bildirilir. Kuru kipte AĞA ÇIKILMAZ.
fn guncelleme_baslat(u: &mut Uygulama, elle: bool) {
    if u.kuru {
        gunluk::yaz("[kuru] güncelleme denetimi istendi; kuru kipte ağa çıkılmaz");
        if elle {
            balon(u, "Echora", "Kuru kipte güncelleme denetlenmez.", false);
        }
        return;
    }
    if u.denetim_suruyor.swap(true, Ordering::SeqCst) {
        if elle {
            balon(u, "Echora", "Güncelleme denetimi zaten sürüyor.", false);
        }
        return;
    }
    gunluk::yaz(if elle { "güncelleme denetimi başladı (elle)" } else { "güncelleme denetimi başladı" });
    let klasor = u.guncelleme_klasoru.clone();
    let mevcut = u.hazir;
    let bayrak = Arc::clone(&u.denetim_suruyor);
    let kutu = Arc::clone(&u.denetim_sonucu);
    let hedef = u.hwnd.0 as isize;
    let r = std::thread::Builder::new().name("guncelleme".into()).spawn(move || {
        let s = guncelleyici::denetle(&klasor, mevcut);
        if let Ok(mut k) = kutu.lock() {
            *k = Some((s, elle));
        }
        bayrak.store(false, Ordering::SeqCst);
        // SAFETY: PostMessageW her iş parçacığından çağrılabilir; pencere yoksa hata döner.
        let _ = unsafe { PostMessageW(Some(HWND(hedef as *mut _)), WM_GUNCELLEME, WPARAM(0), LPARAM(0)) };
    });
    if let Err(h) = r {
        u.denetim_suruyor.store(false, Ordering::SeqCst);
        gunluk::yaz(&format!("HATA: güncelleme iş parçacığı başlatılamadı: {h}"));
    }
}

fn guncelleme_sonucu(hwnd: HWND) {
    let Some(u) = uyg(hwnd) else { return };
    let Some((s, elle)) = u.denetim_sonucu.lock().ok().and_then(|mut k| k.take()) else { return };
    if u.kapaniyor {
        return;
    }
    match s {
        DenetimSonucu::Guncel => {
            u.hazir = None;
            gunluk::yaz(&format!("güncelleme: Echora güncel ({})", guncelleyici::SURUM));
            if elle {
                balon(u, "Echora güncel", &format!("Echora {} en son sürüm.", guncelleyici::SURUM), false);
            }
        }
        DenetimSonucu::Hazir { hazir, bildir } => {
            let surum = hazir.surum;
            u.hazir = Some(hazir);
            gunluk::yaz(&format!("güncelleme: Echora {surum} indirildi ve doğrulandı; kurulum onay bekliyor"));
            if bildir || elle {
                balon(u, "Echora güncellemesi", &format!("Echora {surum} indirildi — kurmak için tıklayın"), false);
                u.guncelleme_balonu = true;
            }
        }
        // Önceden hazır olan sürüm (varsa) hazır kalır.
        DenetimSonucu::Hata(h) => {
            gunluk::yaz(&format!("UYARI: güncelleme denetlenemedi: {h}"));
            if elle {
                balon(u, "Echora: güncelleme denetlenemedi", &h, true);
            }
        }
    }
}

/// Kurulum ön koşulları: bu süreçte doğrulanmış hazır sürüm ve kurulu konumdan çalışma. Dönen:
/// (hazır sürüm, kurulum klasörü).
fn kurulum_hazirligi(u: &Uygulama) -> Result<(guncelleyici::HazirSurum, PathBuf), String> {
    if u.kuru {
        return Err("kuru kipte güncelleme kurulmaz".into());
    }
    let h = u.hazir.ok_or("Kuruluma hazır (bu oturumda doğrulanmış) güncelleme yok; güncellemeleri denetleyin.")?;
    let exe = std::env::current_exe().map_err(|x| format!("exe yolu alınamadı: {x}"))?;
    let hedef = match guncelleyici::kurulum_karari(&exe, sistem::kurulum::kurulum_klasoru().as_deref()) {
        KurulumKarari::Kurulu(k) => k,
        KurulumKarari::Gelistirme => return Err("Geliştirme sürümü güncellenmez (target klasöründen çalışıyor).".into()),
        KurulumKarari::KuruluDegil => {
            return Err("Güncelleme yalnız kurulu Echora'ya (%LOCALAPPDATA%\\Programs\\Echora) uygulanır.".into());
        }
    };
    Ok((h, hedef))
}

/// Kurulum onayı (evet/hayır). Menü, balon ve panel yolunun TEK onay kapısı. İç içe ileti
/// döngüsü çalıştırır: çağıran `Uygulama` başvurusunu bundan sonra yeniden almalıdır.
fn kurulum_onayi(hwnd: HWND, s: Surum) -> bool {
    let metin = genis(&format!(
        "Echora {s} kurulsun mu?\n\nEchora kapanır, yeni sürüm kurulu klasöre kopyalanır ve Echora yeniden açılır. Karanlık ekran önce açılır. Kurulum başarısız olursa eski sürüm yerinde kalır."
    ));
    let baslik = genis("Echora güncellemesi");
    // SAFETY: metinler NUL'lu ve çağrı boyunca yaşar.
    let r = unsafe {
        MessageBoxW(Some(hwnd), PCWSTR(metin.as_ptr()), PCWSTR(baslik.as_ptr()), MB_YESNO | MB_ICONQUESTION | MB_SETFOREGROUND | MB_TOPMOST)
    };
    r == IDYES
}

/// Aynı exe'den açılmış panel süreçlerinin pencerelerine `WM_CLOSE` gönderir ve en çok 5 sn
/// kapanmalarını bekler. 
fn paneli_kapat() -> Result<(), String> {
    let Ok(exe) = std::env::current_exe() else { return Ok(()) };
    let surecler = sistem::kurulum::calisan_surecler(&exe);
    if surecler.is_empty() {
        return Ok(());
    }
    unsafe extern "system" fn kapat(h: HWND, l: LPARAM) -> windows::core::BOOL {
        // SAFETY: `l`, aşağıda bu çağrı boyunca yaşayan süreç listesini gösterir.
        let liste = unsafe { &*(l.0 as *const Vec<u32>) };
        let mut pid = 0u32;
        // SAFETY: salt okuma; kapatma iletisi yalnız listedeki süreçlerin pencerelerine.
        unsafe {
            GetWindowThreadProcessId(h, Some(&mut pid));
            if liste.contains(&pid) && IsWindowVisible(h).as_bool() {
                let _ = PostMessageW(Some(h), WM_CLOSE, WPARAM(0), LPARAM(0));
            }
        }
        windows::core::BOOL(1)
    }
    // SAFETY: liste EnumWindows boyunca yaşar; geri çağrı yalnız okur.
    let _ = unsafe { EnumWindows(Some(kapat), LPARAM(&surecler as *const Vec<u32> as isize)) };
    let bitis = Instant::now() + Duration::from_secs(5);
    for pid in surecler {
        let kalan = bitis.saturating_duration_since(Instant::now());
        if !guncelleyici::bitmesini_bekle(pid, kalan) {
            return Err("Echora paneli kapanmadı. Paneli kapatıp yeniden deneyin.".into());
        }
    }
    Ok(())
}

/// Hazır güncellemeyi kurar. Kurulum ASLA onaysız başlamaz: menü, balon ve panel isteği aynı
/// evet/hayır kutusundan geçer. Onaydan sonra zip'in özeti bellekteki özetle yeniden denetlenir ve
/// yeni bir klasöre açılır; açık panel kapatılır; güncelleyici süreç başlatılır ve bu süreç temiz
/// çıkar (karanlık ekran önce açılır).
fn guncellemeyi_kur(hwnd: HWND) -> bool {
    let Some(u) = uyg(hwnd) else { return false };
    let (h, hedef) = match kurulum_hazirligi(u) {
        Ok(x) => x,
        Err(x) => {
            gunluk::yaz(&format!("güncelleme kurulmadı: {x}"));
            balon(u, "Echora", &x, false);
            return false;
        }
    };
    if !kurulum_onayi(hwnd, h.surum) {
        gunluk::yaz(&format!("güncelleme: Echora {} kurulumu ertelendi (kullanıcı)", h.surum));
        return false;
    }
    let Some(u) = uyg(hwnd) else { return false };
    if u.kapaniyor {
        return false;
    }
    let sonuc = guncelleyici::kurulum_kaynagini_hazirla(&u.guncelleme_klasoru, h)
        .and_then(|kaynak| paneli_kapat().map(|()| kaynak))
        .and_then(|kaynak| guncelleyici::guncelleyiciyi_baslat(&kaynak, &hedef));
    match sonuc {
        Ok(()) => {
            gunluk::yaz(&format!("güncelleme: Echora {} kuruluyor; uygulama yeniden açılacak", h.surum));
            cikis_hazirla(u);
            // SAFETY: pencere bu iş parçacığına ait.
            let _ = unsafe { DestroyWindow(hwnd) };
            true
        }
        Err(x) => {
            gunluk::yaz(&format!("HATA: güncelleme kurulamadı: {x}"));
            if x.contains("değişmiş") {
                // Doğrulanmış dosya değişti: hazır sayılmaz, bir sonraki denetim yeniden indirir.
                u.hazir = None;
            }
            balon(u, "Echora: güncelleme kurulamadı", &x, true);
            false
        }
    }
}

unsafe extern "system" fn pencere_proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match msg {
        WM_TEPSI => match (lp.0 as u32) & 0xFFFF {
            WM_LBUTTONUP => {
                if let Some(u) = uyg(hwnd) {
                    panel_ac(u);
                }
            }
            WM_RBUTTONUP => menu_goster(hwnd),
            NIN_BALLOONUSERCLICK => {
                if uyg(hwnd).is_some_and(|u| std::mem::take(&mut u.guncelleme_balonu)) {
                    guncellemeyi_kur(hwnd);
                }
            }
            NIN_BALLOONTIMEOUT | NIN_BALLOONHIDE => {
                if let Some(u) = uyg(hwnd) {
                    u.guncelleme_balonu = false;
                }
            }
            _ => {}
        },
        WM_GUNCELLEME => guncelleme_sonucu(hwnd),
        WM_GUNCELLEME_KUR => {
            guncellemeyi_kur(hwnd);
        }
        WM_ISCI => {
            yonet(hwnd, |y| y.isci_sonuclari());
        }
        WM_TIMER if Yonetici::zamanlayici_mi(wp.0) => {
            yonet(hwnd, |y| y.zamanlayici(wp.0));
        }
        WM_TIMER => match wp.0 {
            GUNCELLEME_ZAMANLAYICI => guncelleme_zamani(hwnd),
            SIMGE_ZAMANLAYICI => simge_yeniden_dene(hwnd),
            SURE_ZAMANLAYICI => cikis_yap(hwnd),
            _ => {}
        },
        // Arka plan ham girdisi ve sistem yayınları DefWindowProc'a da gitmeli.
        WM_INPUT => {
            yonet(hwnd, |y| y.ham_girdi(lp));
            return DefWindowProcW(hwnd, msg, wp, lp);
        }
        WM_DISPLAYCHANGE => {
            yonet(hwnd, |y| y.ekran_degisti());
            return DefWindowProcW(hwnd, msg, wp, lp);
        }
        WM_WTSSESSION_CHANGE => {
            yonet(hwnd, |y| y.oturum_degisti(wp.0));
        }
        WM_POWERBROADCAST => {
            let olay = wp.0 as u32;
            if matches!(olay, PBT_APMSUSPEND | PBT_APMRESUMEAUTOMATIC | PBT_APMRESUMESUSPEND) {
                yonet(hwnd, |y| y.zorla_ac());
            }
            if olay == PBT_APMRESUMEAUTOMATIC {
                uyku_donusu(hwnd);
            }
            return LRESULT(1);
        }
        WM_COPYDATA => return LRESULT(ipc_al(hwnd, lp) as isize),
        WM_QUERYENDSESSION => return LRESULT(1),
        WM_ENDSESSION => {
            if wp.0 != 0 {
                if let Some(u) = uyg(hwnd) {
                    u.oturum_bitiyor = true;
                }
                cikis_yap(hwnd);
            }
        }
        WM_DESTROY => {
            if let Some(u) = uyg(hwnd) {
                cikis_hazirla(u);
                simge_sil(u);
            }
            PostQuitMessage(0);
        }
        m if m != 0 && m == TASKBAR_CREATED.load(Ordering::Relaxed) => {
            if let Some(u) = uyg(hwnd) {
                simge_ekle(u);
            }
        }
        _ => return DefWindowProcW(hwnd, msg, wp, lp),
    }
    LRESULT(0)
}

/// Gizli pencereyi oluşturur, durumu bağlar, simgeyi ekler ve karartmayı başlatır. `u` pencere
/// yaşadığı sürece geçerli kalmalıdır.
pub fn pencere_olustur(u: *mut Uygulama) -> Result<HWND, String> {
    // SAFETY: sınıf adı ve metinler 'static; işaretçi çağıranın sözleşmesiyle geçerli.
    unsafe {
        let ornek = GetModuleHandleW(None).map_err(|h| h.to_string())?;
        TASKBAR_CREATED.store(RegisterWindowMessageW(w!("TaskbarCreated")), Ordering::Relaxed);
        let sinif_adi = if (*u).kuru { SINIF_KURU } else { SINIF_GERCEK };
        let sinif = WNDCLASSW {
            lpfnWndProc: Some(pencere_proc),
            hInstance: ornek.into(),
            lpszClassName: sinif_adi,
            ..Default::default()
        };
        if RegisterClassW(&sinif) == 0 {
            return Err("pencere sınıfı kaydedilemedi".into());
        }
        // Üst düzey, görünmeyen pencere: ileti-yalnız pencereler "TaskbarCreated" yayınını almaz.
        let hwnd = CreateWindowExW(
            WINDOW_EX_STYLE(0),
            sinif_adi,
            w!("Echora"),
            WS_OVERLAPPED,
            0,
            0,
            0,
            0,
            None,
            None,
            Some(ornek.into()),
            None,
        )
        .map_err(|h| h.to_string())?;
        (*u).hwnd = hwnd;
        SetWindowLongPtrW(hwnd, GWLP_USERDATA, u as isize);
        (*u).yonetici.hedef_ayarla(hwnd);
        let a = (*u).ayar.clone();
        (*u).yonetici.baslangic(&a);
        simge_ekle(&mut *u);
        Ok(hwnd)
    }
}

/// `--sure` için tek seferlik zamanlayıcı; dolunca pencere yok edilir (temiz çıkış).
pub fn sure_ayarla(hwnd: HWND, saniye: u32) {
    // SAFETY: pencere bu iş parçacığına ait; zamanlayıcı WM_TIMER olarak ona düşer.
    let _ = unsafe { SetTimer(Some(hwnd), SURE_ZAMANLAYICI, saniye.saturating_mul(1000), None) };
}

/// Pencere yok edilene kadar mesajları işler. Bloklayıcıdır: boşta uyanma yoktur.
pub fn mesaj_dongusu() {
    let mut m = MSG::default();
    // SAFETY: standart Win32 mesaj döngüsü.
    unsafe {
        while GetMessageW(&mut m, None, 0, 0).as_bool() {
            let _ = TranslateMessage(&m);
            DispatchMessageW(&m);
        }
    }
}

/// Mesaj döngüsünden önce balon göstermek için.
pub fn bildirim_balonu(hwnd: HWND, metin: &str) {
    if let Some(u) = uyg(hwnd) {
        balon(u, "Echora", metin, true);
    }
}

#[cfg(test)]
mod testler {
    use super::*;

    #[test]
    fn dizi_doldur_keser_ve_vekil_ciftini_bolmez() {
        let metin = |d: &[u16]| String::from_utf16(&d[..d.iter().position(|&u| u == 0).unwrap()]).unwrap();
        let mut d = [0xFFFFu16; 3];
        dizi_doldur(&mut d, "abcdef");
        assert_eq!(metin(&d), "ab");
        // "a" + U+1F600 (iki birim) 3 yuvaya sığmaz: yarım çift atılır.
        let mut d = [0xFFFFu16; 3];
        dizi_doldur(&mut d, "a\u{1F600}");
        assert_eq!(metin(&d), "a");
    }

    #[test]
    fn ipucu_sinira_sigar_ve_saniyeyle_degismez() {
        for d in [
            CanliDurum::Kapali,
            CanliDurum::MonitorYok,
            CanliDurum::Izliyor { bosta_ms: 1 },
            CanliDurum::Engelli(Engel::Gorusme),
            CanliDurum::Karanlik,
            CanliDurum::UyanikKal { kalan_sn: 9 },
        ] {
            assert!(gorunum(d, 3540).1.encode_utf16().count() < 128);
        }
        assert_eq!(gorunum(CanliDurum::Izliyor { bosta_ms: 1 }, 60), gorunum(CanliDurum::Sayiyor { kalan_ms: 5 }, 60));
        assert_eq!(gorunum(CanliDurum::UyanikKal { kalan_sn: 9 }, 60), gorunum(CanliDurum::UyanikKal { kalan_sn: 8 }, 60));
    }
}
