//! Pencere öğesi sağlayıcısı: Windows'un "Pencere öğeleri" panosunun başlattığı COM sunucusu.
//!
//! Pano öğeyi eklerken bu exe'yi başlatır ve `IWidgetProvider` üzerinden konuşur. Program ayarı ve
//! geçmişi yalnız OKUR; "şimdi karart" ve "uyanık kal" Echora'ya `sistem::ipc` ile iletilir. Paket
//! kimliğiyle çalıştığı için AppData'ya YAZMAZ (yazılanlar pakete özel kopyaya giderdi).
//!
//! Kurulum yeri `<Echora>\pencere-ogesi\`dir; Echora bir üst klasördeki `echora.exe`'dir.

#![windows_subsystem = "windows"]

#[allow(clippy::all)]
mod bag;

use std::collections::HashMap;
use std::ffi::c_void;
use std::path::PathBuf;
use std::sync::{Condvar, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use bag::Microsoft::Windows::Widgets::Providers::{
    IWidgetProvider, IWidgetProvider_Impl, WidgetActionInvokedArgs, WidgetContext, WidgetContextChangedArgs,
    WidgetManager, WidgetUpdateRequestOptions,
};
use bag::Microsoft::Windows::Widgets::WidgetSize;
use cekirdek::gecmis::{self, An};
use cekirdek::Ayar;
use pencere_ogesi::kart::{self, Boyut, Eylem, Gorunum};
use sistem::{ayar_dosyasi, ipc, yollar};
use windows::core::{implement, Interface, Ref, Result, BOOL, GUID, HSTRING};
use windows::Win32::Foundation::{CLASS_E_NOAGGREGATION, E_POINTER};
use windows::Win32::System::Com::{
    CoRegisterClassObject, CoRevokeClassObject, IClassFactory, IClassFactory_Impl, CLSCTX_LOCAL_SERVER,
    REGCLS_MULTIPLEUSE,
};
use windows::Win32::System::WinRT::{RoInitialize, RO_INIT_MULTITHREADED};

/// `paket/AppxManifest.xml`'deki sınıf kimliğiyle AYNI olmalı.
const SINIF: GUID = GUID::from_u128(0x5e0f4c1b_7a52_4d0e_9b1c_3f6d2a81c7e4);
/// Pano açıkken yenileme aralığı.
const YENILE: Duration = Duration::from_secs(2);
/// Hiç öğe yokken bu kadar beklenir, sonra çıkılır (gerekince Windows yeniden başlatır).
const BOS_BEKLE: Duration = Duration::from_secs(60);

struct Oge {
    boyut: Boyut,
    /// Pano açık ve öğe görünüyor.
    gorunur: bool,
    son: Option<(Gorunum, Boyut)>,
}

static OGELER: Mutex<Option<HashMap<String, Oge>>> = Mutex::new(None);
static DEGISTI: Condvar = Condvar::new();
/// Kart gönderimi sıraya girer: yoksa geride kalan bir tur, yeni kartın üstüne eskisini yazardı.
/// `OGELER`den ÖNCE alınır, tersi yapılmaz.
static GONDERIM: Mutex<()> = Mutex::new(());

fn kilit() -> MutexGuard<'static, Option<HashMap<String, Oge>>> {
    OGELER.lock().unwrap_or_else(PoisonError::into_inner)
}

fn boyut(s: WidgetSize) -> Boyut {
    match s {
        WidgetSize::Small => Boyut::Kucuk,
        WidgetSize::Large => Boyut::Buyuk,
        _ => Boyut::Orta,
    }
}

fn bugun() -> i64 {
    // SAFETY: yalnız dönen yapıyı doldurur.
    let t = unsafe { windows::Win32::System::SystemInformation::GetLocalTime() };
    An::yeni(t.wYear.into(), t.wMonth.into(), t.wDay.into(), 0, 0, 0).gun
}

fn gorunum() -> Gorunum {
    let ayar = ayar_dosyasi::yeniden_oku(&yollar::varsayilan_veri_klasoru().join("karartma.toml")).unwrap_or_else(|_| Ayar::default());
    let olaylar = std::fs::read(yollar::gecmis_yolu(None))
        .map(|b| gecmis::coz(&String::from_utf8_lossy(&b)))
        .unwrap_or_default();
    kart::gorunum(ipc::canli_durum(), &ayar, &gecmis::gunler(&olaylar, bugun(), 7))
}

/// Verilen öğenin kartını her durumda, `None` ise görünen öğelerin yalnız değişen kartlarını gönderir.
fn yenile(yalniz: Option<&str>) {
    let _sira = GONDERIM.lock().unwrap_or_else(PoisonError::into_inner);
    let g = gorunum(); // kilitsiz: Echora'nın yanıtı 2 sn'ye kadar sürebilir
    let mut gidecek = Vec::new();
    if let Some(o) = kilit().as_mut() {
        for (id, o) in o.iter_mut() {
            // Pano istediyse aynı kart da gider: pano yeniden başlamış, elindekini yitirmiş olabilir.
            let degisti = || o.son.as_ref().is_none_or(|(s, b)| *s != g || *b != o.boyut);
            if yalniz.map_or_else(|| o.gorunur && degisti(), |y| y == id) {
                o.son = Some((g.clone(), o.boyut));
                gidecek.push((id.clone(), o.boyut));
            }
        }
    }
    for (id, b) in gidecek {
        if gonder(&id, &kart::kart(&g, b)).is_err() {
            // Gitmedi: sonraki turda yeniden denensin.
            if let Some(o) = kilit().as_mut().and_then(|o| o.get_mut(&id)) {
                o.son = None;
            }
        }
    }
}

fn gonder(id: &str, kart: &str) -> Result<()> {
    let s = WidgetUpdateRequestOptions::CreateInstance(&HSTRING::from(id))?;
    s.SetTemplate(&HSTRING::from(kart))?;
    s.SetData(&HSTRING::from("{}"))?;
    WidgetManager::GetDefault()?.UpdateWidget(&s)
}

/// Öğeyi (yoksa ekleyerek) günceller. `gorunur: None` eski değeri korur.
fn kaydet(c: &WidgetContext, gorunur: Option<bool>) -> Result<String> {
    let (id, b) = (c.Id()?.to_string(), boyut(c.Size()?));
    let mut k = kilit();
    let o = k.get_or_insert_default().entry(id.clone()).or_insert(Oge { boyut: b, gorunur: false, son: None });
    o.boyut = b;
    if let Some(g) = gorunur {
        o.gorunur = g;
    }
    DEGISTI.notify_all();
    Ok(id)
}

fn echora_klasoru() -> Option<PathBuf> {
    Some(std::env::current_exe().ok()?.parent()?.parent()?.to_path_buf())
}

/// Dosyayı Gezgin'e açtırır: doğrudan başlatılan süreç bu paketin kimliğini devralırdı.
fn gezginle_ac(yol: PathBuf) {
    if yol.is_file() {
        let gezgin = std::env::var_os("WINDIR").map_or_else(|| PathBuf::from(r"C:\Windows"), PathBuf::from).join("explorer.exe");
        let _ = std::process::Command::new(gezgin).arg(yol).spawn();
    }
}

fn uygula(e: Eylem) {
    match e {
        Eylem::Karart => drop(ipc::gonder(ipc::SIMDI_KARART, &[])),
        Eylem::Uyanik => drop(ipc::uyanik_kal(kart::UYANIK_DK)),
        Eylem::UyanikBitir => drop(ipc::uyanik_kal(0)),
        Eylem::Baslat => {
            if let Some(k) = echora_klasoru() {
                gezginle_ac(k.join("echora.exe"));
            }
        }
        Eylem::Panel => {
            if let Some(a) = std::env::var_os("APPDATA") {
                gezginle_ac(PathBuf::from(a).join(r"Microsoft\Windows\Start Menu\Programs\Echora\Echora Paneli.lnk"));
            }
        }
    }
}

#[implement(IWidgetProvider)]
struct Saglayici;

impl IWidgetProvider_Impl for Saglayici_Impl {
    fn CreateWidget(&self, c: Ref<WidgetContext>) -> Result<()> {
        yenile(Some(&kaydet(c.ok()?, None)?));
        Ok(())
    }

    fn DeleteWidget(&self, id: &HSTRING, _: &HSTRING) -> Result<()> {
        if let Some(o) = kilit().as_mut() {
            o.remove(&id.to_string());
        }
        DEGISTI.notify_all();
        Ok(())
    }

    fn OnActionInvoked(&self, a: Ref<WidgetActionInvokedArgs>) -> Result<()> {
        let a = a.ok()?;
        let id = kaydet(&a.WidgetContext()?, None)?;
        if let Some(e) = Eylem::coz(&a.Verb()?.to_string()) {
            uygula(e);
        }
        yenile(Some(&id));
        Ok(())
    }

    fn OnWidgetContextChanged(&self, a: Ref<WidgetContextChangedArgs>) -> Result<()> {
        yenile(Some(&kaydet(&a.ok()?.WidgetContext()?, None)?));
        Ok(())
    }

    fn Activate(&self, c: Ref<WidgetContext>) -> Result<()> {
        yenile(Some(&kaydet(c.ok()?, Some(true))?));
        Ok(())
    }

    fn Deactivate(&self, id: &HSTRING) -> Result<()> {
        if let Some(o) = kilit().as_mut().and_then(|o| o.get_mut(&id.to_string())) {
            o.gorunur = false;
        }
        Ok(())
    }
}

#[implement(IClassFactory)]
struct Fabrika;

impl IClassFactory_Impl for Fabrika_Impl {
    fn CreateInstance(&self, dis: Ref<windows::core::IUnknown>, iid: *const GUID, nesne: *mut *mut c_void) -> Result<()> {
        if iid.is_null() || nesne.is_null() {
            return Err(E_POINTER.into());
        }
        if !dis.is_null() {
            return Err(CLASS_E_NOAGGREGATION.into());
        }
        let s: IWidgetProvider = Saglayici.into();
        // SAFETY: işaretçiler yukarıda denetlendi; sözleşme gereği `iid` geçerli, `nesne` yazılabilirdir.
        unsafe { s.query(iid, nesne).ok() }
    }

    fn LockServer(&self, _: BOOL) -> Result<()> {
        Ok(())
    }
}

/// Önceki çalıştırmadan panoda kalan öğeler.
fn kalanlari_al() -> Result<()> {
    for b in WidgetManager::GetDefault()?.GetWidgetInfos()?.iter().flatten() {
        kaydet(&b.WidgetContext()?, None)?;
    }
    Ok(())
}

fn main() -> Result<()> {
    if let Some(k) = echora_klasoru() {
        ipc::echora_exe(k.join("echora.exe"));
    }
    // SAFETY: süreç başında bir kez; sınıf nesnesi `kayit` geri alınana dek yaşar.
    let kayit = unsafe {
        RoInitialize(RO_INIT_MULTITHREADED)?;
        let f: IClassFactory = Fabrika.into();
        CoRegisterClassObject(&SINIF, &f, CLSCTX_LOCAL_SERVER, REGCLS_MULTIPLEUSE)?
    };
    let _ = kalanlari_al();
    let mut bos: Option<Instant> = None;
    loop {
        let k = kilit();
        let var = k.as_ref().is_some_and(|o| !o.is_empty());
        let gorunen = k.as_ref().is_some_and(|o| o.values().any(|o| o.gorunur));
        if var {
            bos = None;
        } else if bos.get_or_insert_with(Instant::now).elapsed() >= BOS_BEKLE {
            break;
        }
        // Görünen öğe yokken uyunur; uyandırma `DEGISTI` ile gelir.
        let sure = if gorunen { YENILE } else if var { Duration::from_secs(3600) } else { BOS_BEKLE };
        drop(DEGISTI.wait_timeout(k, sure).unwrap_or_else(PoisonError::into_inner));
        if gorunen {
            yenile(None);
        }
    }
    // SAFETY: `kayit` yukarıdaki kaydın kimliği.
    unsafe { CoRevokeClassObject(kayit) }
}
