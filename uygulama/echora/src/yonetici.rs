//! Karartma yöneticisi: saf makinenin (`karartma`) çıktılarını uygular. Sinyalleri toplar; rozeti,
//! perdeyi, zamanlayıcıları, raw input / oturum bildirimini, DDC-medya iş parçacığını (`isci`), geçmişi
//! ve kurtarma/çıkış akışını yönetir. `tepsi` yalnız `WM_*` yönlendirir ve biriken balonları gösterir.
//!
//! Boşta maliyet: özellik kapalıyken zamanlayıcı, iş parçacığı, raw input ve oturum bildirimi YOKTUR.
//! Açıkken tek seyrek zamanlayıcı vardır (süre dolana kadar uyunur). Tik zamanlayıcısı, raw input ve
//! saniyelik yoklama yalnız sayaç sürerken, geçiş oynarken ya da ekranı biz kapatmışken vardır.

use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

use cekirdek::gecmis::{An, Olay};
use cekirdek::Ayar;
use donanim::{varlik, xg27, EkranBilgisi};
use sistem::gunluk;
use sistem::ipc::{CanliDurum, Engel};
use windows::Win32::Foundation::{HWND, LPARAM};
use windows::Win32::System::RemoteDesktop::{
    WTSRegisterSessionNotification, WTSUnRegisterSessionNotification, NOTIFY_FOR_THIS_SESSION,
};
use windows::Win32::UI::Input::{
    GetRawInputData, RegisterRawInputDevices, HRAWINPUT, RAWINPUT, RAWINPUTDEVICE, RAWINPUTHEADER, RAWMOUSE,
    RIDEV_INPUTSINK, RIDEV_REMOVE, RID_INPUT, RIM_TYPEMOUSE,
};
use windows::Win32::UI::WindowsAndMessaging::{
    KillTimer, SetTimer, WTS_CONSOLE_CONNECT, WTS_SESSION_LOCK, WTS_SESSION_UNLOCK,
};

use crate::isci::{Is, Isci, Sonuc};
use crate::karartma::{self, Cikti, Durum, KapatmaSonucu, Karartma, Sinyaller};
use crate::katman::{batim_koyulugu, dogum_koyulugu, Perde, Rozet, Tik};

/// İzleme: bir sonraki denetim anına tek atımlık.
const IZLEME: usize = 8;
/// Sayaç ve geçişlerin karesi.
const TIK: usize = 9;
/// Ekran kapalıyken saniyelik girdi yoklaması.
const YOKLAMA: usize = 10;
/// Açma başarısızlığından sonra yeniden deneme.
const ACMA: usize = 11;
const ZAMANLAYICILAR: [usize; 4] = [IZLEME, TIK, YOKLAMA, ACMA];

const TIK_SAYAC_MS: u32 = 100;
const TIK_GECIS_MS: u32 = 33;
const YOKLAMA_MS: u32 = 1000;
/// Oyun kolu en sık bu aralıkla okunur.
const KOL_ARALIK: Duration = Duration::from_millis(500);
/// Sayaç sürerken medya ve görüşme bu aralıkla tazelenir.
const ENGEL_ARALIK: Duration = Duration::from_secs(2);
/// Gün doğumu: monitör "açıldım" dedikten sonra panelin ışıması için kısa pay, sonra geçiş.
const DOGUM_PAYI: Duration = Duration::from_millis(600);
const DOGUM: Duration = Duration::from_millis(1400);
/// Sayaç bırakılınca perde bu sürede kalkar.
const ACILIVER: Duration = Duration::from_millis(280);
/// Monitörün cevabı gecikirse perde en geç bu kadar sonra kalkmaya başlar: siyah perde asla asılı kalmaz.
const PERDE_EN_COK: Duration = Duration::from_millis(2500);
const YAZI: Duration = Duration::from_secs(4);
const ONIZLEME_SN: u32 = 5;
/// Medya durumu art arda bu kadar okunamazsa "çalmıyor" sayılır (karartma sonsuza dek beklemesin).
const MEDYA_OKUNAMADI_EN_COK: u32 = 3;
/// Monitör listede görünmezken açma bu kadar kez (5 sn arayla) denenir: DDC ile kapatılan monitör ara sıra
/// listeden düşer.
const ACMA_MONITORSUZ_EN_COK: u32 = 24;
/// Çıkışta monitörü açma bütçesi; `WM_ENDSESSION`da Windows kısa süre tanır.
const CIKIS_BUTCESI: Duration = Duration::from_secs(5);
const OTURUM_BITIS_BUTCESI: Duration = Duration::from_secs(2);

fn ms(d: Duration) -> u32 {
    u32::try_from(d.as_millis()).unwrap_or(u32::MAX).max(1)
}

fn simdi_yerel() -> An {
    // SAFETY: yalnız dönen yapıyı doldurur.
    let t = unsafe { windows::Win32::System::SystemInformation::GetLocalTime() };
    An::yeni(t.wYear.into(), t.wMonth.into(), t.wDay.into(), t.wHour.into(), t.wMinute.into(), t.wSecond.into())
}

/// Perdenin ne yaptığı.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Isik {
    Yok,
    Batiyor { bas: Instant, sure: Duration },
    Karanlik,
    /// Monitör açılıyor; `son`da cevap gelmese de aydınlanma başlar.
    Aciliyor { son: Instant },
    Doguyor { bas: Instant, sure: Duration, ilk: f32 },
}

impl Isik {
    /// Bu andaki koyuluk; `None`: perde kalkmalı.
    fn koyuluk(self, simdi: Instant) -> Option<f32> {
        match self {
            Isik::Yok => None,
            Isik::Batiyor { bas, sure } => Some(batim_koyulugu(simdi.saturating_duration_since(bas), sure)),
            Isik::Karanlik | Isik::Aciliyor { .. } => Some(1.0),
            Isik::Doguyor { bas, sure, ilk } => {
                let gecen = simdi.saturating_duration_since(bas);
                (gecen < sure).then(|| dogum_koyulugu(gecen, sure, ilk))
            }
        }
    }

    fn oynuyor_mu(self) -> bool {
        !matches!(self, Isik::Yok | Isik::Karanlik)
    }
}

pub struct Yonetici {
    makine: Karartma,
    isci: Isci,
    rozet: Rozet,
    perde: Perde,
    isik: Isik,
    /// Açılınca gösterilecek yazı ve en erken anı.
    yazi: Option<(Instant, String)>,
    /// Dönüş karşılaması bekliyor (monitörün açılması).
    karsilama: Option<Duration>,
    onizleme: bool,
    hwnd: HWND,
    kuru: bool,
    isaret: PathBuf,
    gecmis: PathBuf,
    ekran: Option<EkranBilgisi>,
    kilitli: bool,
    wts: bool,
    raw: bool,
    /// Kayıt denemesi bu dönem için bırakıldı (saniyelik yoklama yine girdiyi yakalar).
    raw_hatali: bool,
    raw_hata_yazildi: bool,
    katman_hatasi_yazildi: bool,
    /// Makine yönetmezken (özellik kapandı) açma yeniden denemesi.
    bag_deneme: u32,
    bag_bekliyor: bool,
    /// Son açma başarısızdı: monitör aslında açık olabilir, sonraki denemelerde perde İNDİRİLMEZ.
    acma_basarisiz: bool,
    medya_okunamadi: u32,
    tik_ms: u32,
    yoklama_acik: bool,
    kol: Option<u64>,
    kol_okundu: Option<Instant>,
    gorusme: bool,
    engel_okundu: Option<Instant>,
    son_engel: Option<Engel>,
    kapaniyor: bool,
    /// Her etkinlikte artar; bekleyen kapatma işi bunu görünce iptal olur.
    nesil: Arc<AtomicU64>,
    /// Monitöre kapatma yazıldı ve henüz açıldığı görülmedi.
    kapali_olabilir: bool,
    is_no: u64,
    /// Geçmiş için: süren sayacın ve karanlığın başlangıcı.
    sayac_bas: Option<(An, Instant)>,
    karanlik_bas: Option<(An, Instant)>,
    balonlar: Vec<String>,
}

impl Yonetici {
    pub fn new(ileti: u32, kuru: bool, isaret: PathBuf, gecmis: PathBuf) -> Self {
        let nesil = Arc::new(AtomicU64::new(0));
        Yonetici {
            makine: Karartma::new(),
            isci: Isci::new(HWND::default(), ileti, kuru, isaret.clone(), Arc::clone(&nesil)),
            rozet: Rozet::new(),
            perde: Perde::default(),
            isik: Isik::Yok,
            yazi: None,
            karsilama: None,
            onizleme: false,
            hwnd: HWND::default(),
            kuru,
            isaret,
            gecmis,
            ekran: None,
            kilitli: false,
            wts: false,
            raw: false,
            raw_hatali: false,
            raw_hata_yazildi: false,
            katman_hatasi_yazildi: false,
            bag_deneme: 0,
            bag_bekliyor: false,
            acma_basarisiz: false,
            medya_okunamadi: 0,
            tik_ms: 0,
            yoklama_acik: false,
            kol: None,
            kol_okundu: None,
            gorusme: false,
            engel_okundu: None,
            son_engel: None,
            kapaniyor: false,
            nesil,
            kapali_olabilir: false,
            is_no: 0,
            sayac_bas: None,
            karanlik_bas: None,
            balonlar: Vec::new(),
        }
    }

    pub fn hedef_ayarla(&mut self, hwnd: HWND) {
        self.hwnd = hwnd;
        self.isci.hedef_ayarla(hwnd);
    }

    pub fn balonlari_al(&mut self) -> Vec<String> {
        std::mem::take(&mut self.balonlar)
    }

    pub fn zamanlayici_mi(kimlik: usize) -> bool {
        ZAMANLAYICILAR.contains(&kimlik)
    }

    pub fn canli_durum(&self) -> CanliDurum {
        let simdi = Instant::now();
        match self.makine.durum() {
            Durum::Pasif => CanliDurum::Kapali,
            _ if self.ekran.is_none() => CanliDurum::MonitorYok,
            Durum::EkranKapali { .. } => CanliDurum::Karanlik,
            Durum::Sayiyor { bitis, .. } => {
                CanliDurum::Sayiyor { kalan_ms: ms(bitis.saturating_duration_since(simdi)) }
            }
            Durum::Izliyor => {
                if let Some(k) = self.makine.uyanik_kalan(simdi) {
                    CanliDurum::UyanikKal { kalan_sn: ms(k).div_ceil(1000) }
                } else if let Some(e) = self.makine.engel() {
                    CanliDurum::Engelli(e)
                } else {
                    let bosta = Duration::from_millis(varlik::bosta_ms().into());
                    CanliDurum::Izliyor { bosta_ms: ms(self.makine.sayilan(simdi, bosta)) }
                }
            }
        }
    }

    // --- Yardımcılar ---

    fn zaman_kur(&self, kimlik: usize, sure_ms: u32) -> bool {
        // SAFETY: pencere bu iş parçacığına ait; aynı kimlikli zamanlayıcı yenilenir.
        let kuruldu = unsafe { SetTimer(Some(self.hwnd), kimlik, sure_ms, None) } != 0;
        if !kuruldu {
            gunluk::yaz(&format!("UYARI: karartma: zamanlayıcı {kimlik} kurulamadı"));
        }
        kuruldu
    }

    fn zaman_kes(&self, kimlik: usize) {
        // SAFETY: pencere bu iş parçacığına ait.
        let _ = unsafe { KillTimer(Some(self.hwnd), kimlik) };
    }

    fn gecmise(&self, o: Olay) {
        use std::io::Write;
        if self.kuru {
            return;
        }
        if let Some(k) = self.gecmis.parent() {
            let _ = std::fs::create_dir_all(k);
        }
        let r = std::fs::OpenOptions::new().create(true).append(true).open(&self.gecmis);
        if let Err(h) = r.and_then(|mut f| f.write_all(o.satir().as_bytes())) {
            gunluk::yaz(&format!("UYARI: geçmiş yazılamadı: {h}"));
        }
    }

    /// Oyun kolu son okumadan beri kıpırdadı mı? İlk okuma yalnız tabanı alır.
    fn kol_yokla(&mut self) -> bool {
        let simdi = Instant::now();
        if self.kol_okundu.is_some_and(|s| simdi.saturating_duration_since(s) < KOL_ARALIK) {
            return false;
        }
        self.kol_okundu = Some(simdi);
        let p = varlik::oyun_kolu_paketi();
        let degisti = matches!((self.kol, p), (Some(a), Some(b)) if a != b);
        self.kol = p;
        degisti
    }

    fn sinyaller(&mut self, medya: Option<bool>) -> Sinyaller {
        let a = self.makine.ayari().clone();
        // Sayaç sürerken görüşme 2 sn'de bir, izlerken her denetimde (seyrek) okunur.
        let simdi = Instant::now();
        let taze = self.makine.sayiyor_mu()
            && self.engel_okundu.is_some_and(|o| simdi.saturating_duration_since(o) < ENGEL_ARALIK);
        if !taze {
            self.engel_okundu = Some(simdi);
            self.gorusme = a.gorusmede && varlik::gorusme().is_some();
            if self.makine.sayiyor_mu() && a.medya_caliyorken {
                self.isci.medya_oku_iste();
            }
        }
        Sinyaller {
            bosta: Duration::from_millis(varlik::bosta_ms().into()),
            kol_degisti: a.oyun_kolu && self.kol_yokla(),
            // Windows kendi perdemizi de "tam ekran uygulama" sayar (ölçüldü): perde açıkken sorulmaz.
            tam_ekran: a.tam_ekranda && self.isik == Isik::Yok && varlik::tam_ekran_mi(),
            gorusme: self.gorusme,
            medya: if self.makine.sayiyor_mu() { Some(self.isci.medya_caliyor()) } else { medya },
            kilitli: self.kilitli,
            monitor_var: self.ekran.is_some(),
        }
    }

    fn is_gonder(&mut self, is: Is) {
        self.isci.gonder(is);
        // İşçi ölüp yeniden başladıysa kaybolan iş monitörü kapalı bırakmış olabilir.
        if self.isci.yeniden_basladi_mi()
            && self.kapali_olabilir
            && self.makine.durum() == Durum::Izliyor
            && !self.kapaniyor
            && !self.isci.ac_ucusta()
        {
            self.bagimsiz_ac();
        }
    }

    /// Makineden bağımsız açma (monitör listeye döndü, işçi öldü).
    fn bagimsiz_ac(&mut self) {
        self.bag_deneme = 0;
        self.bag_bekliyor = false;
        gunluk::yaz("karartma: monitör kapalı kalmış olabilir; açılıyor");
        self.uygula(vec![Cikti::EkraniAc]);
    }

    // --- Katmanlar ---

    fn perde_uygula(&mut self) {
        let simdi = Instant::now();
        if let Isik::Aciliyor { son } = self.isik {
            if simdi >= son {
                self.isik = Isik::Doguyor { bas: simdi, sure: DOGUM, ilk: 1.0 };
            }
        }
        let sonuc = match (self.isik.koyuluk(simdi), &self.ekran) {
            (Some(k), Some(e)) => self.perde.koyult(e, k, self.rozet.hwnd()),
            _ => {
                self.isik = Isik::Yok;
                self.perde.gizle();
                Ok(())
            }
        };
        if let Err(h) = sonuc {
            self.isik = Isik::Yok;
            self.perde.gizle();
            if !std::mem::replace(&mut self.katman_hatasi_yazildi, true) {
                gunluk::yaz(&format!("HATA: karartma: {h}"));
            }
        }
    }

    /// Perdeyi bulunduğu koyuluktan `sure`de kaldırır.
    fn aydinlat(&mut self, bas: Instant, sure: Duration) {
        let ilk = self.perde.koyuluk();
        self.isik = if ilk > 0.0 { Isik::Doguyor { bas, sure, ilk } } else { Isik::Yok };
        self.perde_uygula();
    }

    fn perdeyi_kaldir(&mut self) {
        self.isik = Isik::Yok;
        self.perde_uygula();
    }

    fn yazi_goster(&mut self, metin: &str) {
        let Some(e) = self.ekran.clone() else { return };
        if let Err(h) = self.rozet.mesaj_goster(&e, metin, YAZI) {
            gunluk::yaz(&format!("HATA: karartma: yazı gösterilemedi: {h}"));
        }
    }

    fn sayac_baslat(&mut self, sn: u32) {
        self.yazi = None;
        self.karsilama = None;
        self.onizleme = false;
        self.engel_okundu = Some(Instant::now());
        let sonuc = match self.ekran.clone() {
            Some(e) => self.rozet.sayac_goster(&e, sn),
            None => Err("monitör bulunamadı".to_string()),
        };
        if let Err(h) = sonuc {
            // Görünmeyen sayaçla ekran ASLA kapanmaz: makine etkinlik sayıp baştan bekler.
            gunluk::yaz(&format!("HATA: karartma: sayaç gösterilemedi, ekran kapatılmayacak: {h}"));
            self.sayaci_dusur();
            return;
        }
        let simdi = Instant::now();
        gunluk::yaz(&format!("karartma: sayaç başladı ({sn} sn)"));
        self.sayac_bas = Some((simdi_yerel(), simdi));
        if self.makine.ayari().gun_batimi {
            self.isik = Isik::Batiyor { bas: simdi, sure: Duration::from_secs(sn.into()) };
            self.perde_uygula();
        } else {
            self.perdeyi_kaldir();
        }
        // Kapatma yetenek okumasını (ilk seferde 1-2 sn) beklemesin.
        self.is_gonder(Is::Hazirla);
    }

    // --- Makineyi sürme ---

    fn denetle(&mut self, medya: Option<bool>) {
        if self.kapaniyor || !self.makine.etkin_mi() {
            return;
        }
        let s = self.sinyaller(medya);
        let c = self.makine.denetle(Instant::now(), &s);
        self.uygula(c);
        let e = self.makine.engel();
        if e != self.son_engel {
            self.son_engel = e;
            if let Some(e) = e {
                let neden = match e {
                    Engel::Medya => "medya çalıyor".to_string(),
                    Engel::Gorusme => format!("mikrofon kullanımda: {}", varlik::gorusme().unwrap_or_default()),
                    Engel::TamEkran => "tam ekran uygulama".to_string(),
                    Engel::Kilit => "oturum kilitli".to_string(),
                };
                gunluk::yaz(&format!("karartma: bekliyor ({neden})"));
            }
        }
    }

    pub fn etkinlik(&mut self) {
        if self.kapaniyor {
            return;
        }
        let c = self.makine.etkinlik(Instant::now());
        // Yok sayılan girdi ("şimdi karart" payı) bekleyen işi iptal etmez.
        if !c.is_empty() {
            self.nesil.fetch_add(1, Ordering::AcqRel);
        }
        self.uygula(c);
    }

    pub fn simdi_karart(&mut self) -> bool {
        if self.kapaniyor {
            return false;
        }
        let c = self.makine.simdi_karart(Instant::now());
        let oldu = !c.is_empty();
        if oldu {
            gunluk::yaz("karartma: şimdi karart (kullanıcı)");
        }
        self.uygula(c);
        oldu
    }

    /// `dakika` 0: bekletmeyi bitirir.
    pub fn uyanik_kal(&mut self, dakika: u32) -> bool {
        if self.kapaniyor || !self.makine.etkin_mi() {
            return false;
        }
        gunluk::yaz(&match dakika {
            0 => "karartma: uyanık kalma bitirildi".to_string(),
            d => format!("karartma: {d} dk uyanık kalınacak"),
        });
        self.nesil.fetch_add(1, Ordering::AcqRel);
        self.sayac_bas = None; // vazgeçme sayılmaz
        let c = self.makine.uyanik_kal(Instant::now(), Duration::from_secs(u64::from(dakika.min(24 * 60)) * 60));
        self.uygula(c);
        true
    }

    /// Geri sayımı ve gün batımını gösterir; ekran KAPATILMAZ.
    pub fn onizle(&mut self) -> bool {
        self.ekran = xg27::xg27_bul();
        let Some(e) = self.ekran.clone() else { return false };
        if self.makine.sayiyor_mu() || self.makine.ekran_kapali_mi() || self.kapaniyor {
            return false;
        }
        self.yazi = None;
        if let Err(h) = self.rozet.sayac_goster(&e, ONIZLEME_SN) {
            gunluk::yaz(&format!("HATA: karartma: önizleme gösterilemedi: {h}"));
            self.onizleme = false;
            self.perdeyi_kaldir();
            return false;
        }
        self.onizleme = true;
        if self.makine.ayari().gun_batimi {
            self.isik = Isik::Batiyor { bas: Instant::now(), sure: Duration::from_secs(ONIZLEME_SN.into()) };
            self.perde_uygula();
        }
        self.kaynaklar();
        true
    }

    fn uygula(&mut self, ciktilar: Vec<Cikti>) {
        let duraklat = ciktilar.contains(&Cikti::MedyaDuraklat);
        let surdur = ciktilar.contains(&Cikti::MedyaSurdur);
        let aciliyor = ciktilar.contains(&Cikti::EkraniAc);
        for c in ciktilar {
            match c {
                Cikti::SayacBaslat { sn } => self.sayac_baslat(sn),
                Cikti::SayacIptal => {
                    self.rozet.gizle();
                    self.aydinlat(Instant::now(), ACILIVER);
                    gunluk::yaz("karartma: sayaç bırakıldı");
                    if let Some((an, bas)) = self.sayac_bas.take() {
                        self.gecmise(Olay::Iptal { an, gecen_ms: ms(bas.elapsed()) });
                    }
                }
                Cikti::MedyaOku => self.isci.medya_oku_iste(),
                // Medya, ekran işiyle AYNI iş olarak sıraya girer (sıra korunur).
                Cikti::MedyaDuraklat => {}
                Cikti::MedyaSurdur => {
                    if !aciliyor {
                        self.is_gonder(Is::Surdur);
                    }
                }
                Cikti::EkraniKapat => {
                    gunluk::yaz("karartma: ekran kapatılıyor");
                    self.rozet.gizle();
                    self.sayac_bas = None;
                    if self.isik != Isik::Yok {
                        self.isik = Isik::Karanlik;
                        self.perde_uygula();
                    }
                    self.is_no += 1;
                    let nesil = self.nesil.load(Ordering::Acquire);
                    self.is_gonder(Is::Kapat { kimlik: self.is_no, medya: duraklat, nesil });
                }
                Cikti::EkraniAc => {
                    gunluk::yaz("karartma: ekran açılıyor");
                    if let Some((an, bas)) = self.karanlik_bas.take() {
                        let sure_sn = u32::try_from(bas.elapsed().as_secs()).unwrap_or(u32::MAX);
                        self.gecmise(Olay::Karanlik { an, sure_sn });
                    }
                    if self.makine.ayari().gun_dogumu && self.makine.etkin_mi() && self.ekran.is_some() && !self.acma_basarisiz {
                        self.isik = Isik::Aciliyor { son: Instant::now() + PERDE_EN_COK };
                        self.perde_uygula();
                    } else {
                        self.perdeyi_kaldir();
                    }
                    self.is_no += 1;
                    self.is_gonder(Is::Ac { kimlik: self.is_no, medya: surdur });
                }
                Cikti::Karsilama { uzakta } => self.karsilama = Some(uzakta),
                Cikti::SonrakiDenetim(d) => {
                    if self.makine.durum() == Durum::Izliyor {
                        self.zaman_kur(IZLEME, ms(d));
                    }
                }
                Cikti::AcmaYenidenDene(d) => {
                    self.zaman_kur(ACMA, ms(d));
                }
                Cikti::Balon(m) => {
                    gunluk::yaz(&format!("UYARI: karartma: {m}"));
                    self.balonlar.push(m);
                }
            }
        }
        self.kaynaklar();
    }

    /// Zamanlayıcıları, raw input kaydını, oturum bildirimini ve iş parçacığını duruma eşitler.
    fn kaynaklar(&mut self) {
        if self.kapaniyor {
            return;
        }
        let d = self.makine.durum();
        let etkin = d != Durum::Pasif;
        let sayiyor = matches!(d, Durum::Sayiyor { .. });
        let kapali = matches!(d, Durum::EkranKapali { .. });
        if d != Durum::Izliyor {
            self.zaman_kes(IZLEME);
        }
        if !kapali && !self.bag_bekliyor {
            self.zaman_kes(ACMA);
        }

        let gecis = matches!(self.isik, Isik::Aciliyor { .. } | Isik::Doguyor { .. })
            || self.yazi.is_some()
            || (self.rozet.gorunuyor_mu() && !self.rozet.sayac_kipinde_mi());
        let tik = if gecis {
            TIK_GECIS_MS
        } else if sayiyor || self.rozet.gorunuyor_mu() || self.isik.oynuyor_mu() {
            TIK_SAYAC_MS
        } else {
            0
        };
        if tik != self.tik_ms {
            self.tik_ms = tik;
            if tik == 0 {
                self.zaman_kes(TIK);
            } else if !self.zaman_kur(TIK, tik) {
                // Tik olmadan perde kalkamaz: hiç inmesin.
                self.tik_ms = 0;
                self.perdeyi_kaldir();
            }
        }

        let raw = sayiyor || kapali;
        if raw != self.raw && (!raw || !self.raw_hatali) {
            self.raw_kaydet(raw);
        }
        if !raw {
            self.raw_hatali = false;
        }
        if kapali != self.yoklama_acik {
            self.yoklama_acik = kapali;
            if kapali {
                self.kol = varlik::oyun_kolu_paketi();
                self.kol_okundu = Some(Instant::now());
                self.zaman_kur(YOKLAMA, YOKLAMA_MS);
            } else {
                self.zaman_kes(YOKLAMA);
            }
        }
        if etkin != self.wts {
            self.wts_ayarla(etkin);
        }
        if !etkin && self.isci.calisiyor_mu() && !self.bag_bekliyor {
            self.isci.kapat(); // sürmekte olan işi bitirip sona erer
        }
    }

    fn raw_kaydet(&mut self, ac: bool) {
        let (bayrak, hedef) = if ac { (RIDEV_INPUTSINK, self.hwnd) } else { (RIDEV_REMOVE, HWND::default()) };
        // Genel masaüstü denetimi: klavye (1/6) ve fare (1/2); pencere ön planda olmasa da gelir.
        let aygitlar = [
            RAWINPUTDEVICE { usUsagePage: 1, usUsage: 6, dwFlags: bayrak, hwndTarget: hedef },
            RAWINPUTDEVICE { usUsagePage: 1, usUsage: 2, dwFlags: bayrak, hwndTarget: hedef },
        ];
        // SAFETY: aygıt dizisi geçerli; pencere bu iş parçacığına ait (kaldırmada hedef boş olmalı).
        let r = unsafe { RegisterRawInputDevices(&aygitlar, std::mem::size_of::<RAWINPUTDEVICE>() as u32) };
        match r {
            Ok(()) => {
                self.raw = ac;
                if ac {
                    self.raw_hatali = false;
                }
            }
            Err(h) => {
                if !std::mem::replace(&mut self.raw_hata_yazildi, true) {
                    gunluk::yaz(&format!("HATA: karartma: raw input {} başarısız: {h}", if ac { "kaydı" } else { "kaldırma" }));
                }
                if ac {
                    // Kayıt yok: bayrak false; ekran kapalıyken 1 sn'lik boşta yoklaması yine girdiyi yakalar.
                    self.raw = false;
                    self.raw_hatali = true;
                }
                // Kaldırma başarısızsa kayıt hâlâ var: bayrak DEĞİŞMEZ (sonraki eşitlemede yeniden denenir).
            }
        }
    }

    fn wts_ayarla(&mut self, ac: bool) {
        // SAFETY: pencere bu iş parçacığına ait.
        let r = unsafe {
            if ac {
                WTSRegisterSessionNotification(self.hwnd, NOTIFY_FOR_THIS_SESSION)
            } else {
                WTSUnRegisterSessionNotification(self.hwnd)
            }
        };
        if let Err(h) = r {
            gunluk::yaz(&format!("UYARI: karartma: oturum bildirimi {} başarısız: {h}", if ac { "kaydı" } else { "kaldırma" }));
        }
        self.wts = ac;
        // Kayıt yokken kilit durumu bilinmez: açık varsayılır (kilitli sayılıp özellik susmasın).
        self.kilitli = false;
    }

    // --- Ayar, açılış, çıkış ---

    pub fn ayar_uygula(&mut self, a: &Ayar) {
        let onceki = self.makine.etkin_mi();
        if a.acik && !onceki {
            self.ekran = xg27::xg27_bul();
            gunluk::yaz(&format!(
                "karartma: açık (süre {} sn, sayaç {} sn; monitör: {})",
                a.bekleme_sn,
                a.sayac_sn,
                self.ekran.as_ref().map_or("bağlı değil", |e| &e.aygit_adi)
            ));
        } else if !a.acik && onceki {
            gunluk::yaz("karartma: kapalı");
        }
        if !a.acik {
            self.sayac_bas = None; // vazgeçme sayılmaz
        }
        let c = self.makine.ayar(a);
        self.uygula(c);
    }

    /// Önceki süreç monitörü kapalı bıraktıysa (işaret dosyası) arka planda açılır.
    pub fn baslangic(&mut self, a: &Ayar) {
        if !self.kuru && self.isaret.exists() {
            gunluk::yaz("karartma: önceki oturum monitörü kapalı bırakmış; açılıyor");
            self.is_gonder(Is::Kurtar);
        }
        self.ayar_uygula(a);
    }

    /// Çıkış: ekranı biz kapattıysak EŞZAMANLI açılır, sürmekte olan iş bitirilir. Yinelenmesi zararsız.
    pub fn cikis(&mut self, oturum_bitiyor: bool) {
        if std::mem::replace(&mut self.kapaniyor, true) {
            return;
        }
        self.nesil.fetch_add(1, Ordering::AcqRel);
        self.rozet.gizle();
        self.perde.gizle();
        for k in ZAMANLAYICILAR {
            self.zaman_kes(k);
        }
        let (ac, medya) = match self.makine.durum() {
            Durum::EkranKapali { medya, .. } => (true, medya),
            _ => (self.kapali_olabilir, false),
        };
        if let Some((an, bas)) = self.karanlik_bas.take() {
            self.gecmise(Olay::Karanlik { an, sure_sn: bas.elapsed().as_secs() as u32 });
        }
        let butce = if oturum_bitiyor { OTURUM_BITIS_BUTCESI } else { CIKIS_BUTCESI };
        if !self.isci.cikis(ac, medya, Instant::now() + butce) {
            gunluk::yaz("UYARI: karartma: çıkışta iş parçacığı zamanında bitmedi");
        }
        if self.raw {
            self.raw_kaydet(false);
        }
        if self.wts {
            self.wts_ayarla(false);
        }
    }

    // --- Zamanlayıcılar ---

    pub fn zamanlayici(&mut self, kimlik: usize) {
        if self.kapaniyor {
            return;
        }
        match kimlik {
            IZLEME => {
                self.zaman_kes(IZLEME);
                self.denetle(None);
            }
            TIK => self.tik(),
            YOKLAMA => self.yokla(),
            ACMA => {
                self.zaman_kes(ACMA);
                if self.makine.ekran_kapali_mi() {
                    let c = self.makine.otomatik_acma(Instant::now());
                    self.uygula(c);
                } else if std::mem::take(&mut self.bag_bekliyor) {
                    self.uygula(vec![Cikti::EkraniAc]);
                }
            }
            _ => {}
        }
    }

    fn tik(&mut self) {
        let simdi = Instant::now();
        if self.makine.sayiyor_mu() {
            if !self.rozet.sayac_kipinde_mi() {
                gunluk::yaz("UYARI: karartma: sayaç görünmüyor; geri sayım bırakıldı");
                self.sayaci_dusur();
            } else {
                self.denetle(None);
            }
        }
        if self.yazi.as_ref().is_some_and(|(an, _)| simdi >= *an) {
            // Süren geri sayımın rozeti yazıyla değiştirilmez.
            if let Some((_, m)) = self.yazi.take().filter(|_| !self.makine.sayiyor_mu()) {
                self.yazi_goster(&m);
            }
        }
        match self.rozet.tik(simdi) {
            Ok(Tik::Bitti) if !self.makine.sayiyor_mu() && self.rozet.gorunuyor_mu() => {
                self.rozet.gizle();
                if std::mem::take(&mut self.onizleme) {
                    self.aydinlat(simdi, DOGUM);
                    self.yazi = Some((simdi, "Gerçekte ekran burada kapanır".into()));
                }
            }
            Ok(_) => {}
            Err(h) => {
                gunluk::yaz(&format!("HATA: karartma: {h}"));
                if self.makine.sayiyor_mu() {
                    self.sayaci_dusur();
                } else {
                    self.onizleme = false;
                    self.perdeyi_kaldir();
                }
            }
        }
        self.perde_uygula();
        self.kaynaklar();
    }

    /// Sayaç çizilemiyor: kullanıcının görmediği bir geri sayımla ekran kapanmasın.
    fn sayaci_dusur(&mut self) {
        self.sayac_bas = None; // vazgeçme sayılmaz: süre önerisini bozmasın
        // "Şimdi karart" payı girdiyi yok sayabilir: pay geçmiş gibi bildirilir.
        let c = self.makine.etkinlik(Instant::now() + Duration::from_secs(karartma::SIMDI_SN.into()));
        self.nesil.fetch_add(1, Ordering::AcqRel);
        self.uygula(c);
    }

    fn yokla(&mut self) {
        if !self.makine.ekran_kapali_mi() {
            return;
        }
        // Kol uykudan sonra dönebilir: bağlı değilken de yoklanır (ilk okuma yalnız tabanı alır).
        if self.makine.ayari().oyun_kolu && self.kol_yokla() {
            self.etkinlik();
            return;
        }
        let c = self.makine.bosta_yokla(Instant::now(), Duration::from_millis(varlik::bosta_ms().into()));
        if !c.is_empty() {
            self.nesil.fetch_add(1, Ordering::AcqRel);
            self.uygula(c);
        }
    }

    // --- İş parçacığından sonuçlar ---

    pub fn isci_sonuclari(&mut self) {
        for s in self.isci.sonuclari_al() {
            match s {
                Sonuc::Kapatildi { kimlik, sonuc } => {
                    if sonuc.yazildi {
                        self.kapali_olabilir = true;
                    }
                    if !sonuc.yazildi {
                        // Ekran hiç kapanmadı: karşılama ve uzun gün doğumu anlamsız.
                        self.karsilama = None;
                        self.aydinlat(Instant::now(), ACILIVER);
                    }
                    if kimlik != self.is_no {
                        continue; // bayat: arada açma istendi
                    }
                    if sonuc.yazildi {
                        self.karanlik_bas = Some((simdi_yerel(), Instant::now()));
                        // Ekran karanlık: perdeye gerek kalmadı (monitör elle açılırsa altında kalınmasın).
                        self.perdeyi_kaldir();
                    }
                    let k = KapatmaSonucu::siniflandir(sonuc.yazildi, sonuc.iptal_edildi, sonuc.sonuc.is_ok());
                    let c = self.makine.kapatma_sonucu(k);
                    self.uygula(c);
                }
                Sonuc::Acildi { kimlik, sonuc } => {
                    if kimlik != self.is_no {
                        continue;
                    }
                    self.acildi(sonuc.is_ok());
                }
                Sonuc::Medya(c) => {
                    self.medya_okunamadi = if c.is_some() { 0 } else { self.medya_okunamadi + 1 };
                    // Okunamadıysa makine birazdan yeniden sorar; "çalmıyor" sayılıp film karartılmaz.
                    let c = c.or((self.medya_okunamadi >= MEDYA_OKUNAMADI_EN_COK).then_some(false));
                    if c.is_some() && self.makine.durum() == Durum::Izliyor {
                        self.denetle(c);
                    }
                }
                Sonuc::Kurtarildi(Ok(true)) => gunluk::yaz("karartma: kapalı kalan monitör açıldı"),
                Sonuc::Kurtarildi(Ok(false)) => {}
                Sonuc::Kurtarildi(Err(h)) => {
                    gunluk::yaz(&format!("HATA: karartma: kapalı kalan monitör açılamadı: {h}"));
                    self.balonlar.push(format!("Kapalı kalan monitör açılamadı: {h}"));
                }
            }
        }
    }

    fn acildi(&mut self, tamam: bool) {
        let simdi = Instant::now();
        let karsilama = self.karsilama.take();
        self.acma_basarisiz = !tamam;
        if tamam {
            self.bag_deneme = 0;
            self.bag_bekliyor = false;
            self.kapali_olabilir = false;
            if matches!(self.isik, Isik::Aciliyor { .. }) {
                self.isik = Isik::Doguyor { bas: simdi + DOGUM_PAYI, sure: DOGUM, ilk: 1.0 };
            }
            if let Some(uzakta) = karsilama.filter(|_| self.makine.etkin_mi() && !self.makine.sayiyor_mu() && !self.kapaniyor) {
                self.yazi = Some((simdi + DOGUM_PAYI + DOGUM / 3, karartma::karsilama_metni(uzakta)));
            }
            let c = self.makine.acma_sonucu(true);
            self.uygula(c);
            if self.ekran.is_none() {
                self.ekran_degisti(); // listeye geri dönmüş
            }
            return;
        }
        // Monitör aslında açık olabilir: siyah perde kalmasın.
        self.perdeyi_kaldir();
        let c = self.makine.acma_sonucu(false);
        if !self.makine.ekran_kapali_mi() && !self.kapaniyor {
            // Makine yönetmiyor: özellik kapandı ya da monitör listeden düştü.
            let en_cok = if self.ekran.is_some() { karartma::ACMA_OTOMATIK_EN_COK } else { ACMA_MONITORSUZ_EN_COK };
            if self.bag_deneme < en_cok {
                self.bag_deneme += 1;
                self.bag_bekliyor = true;
                self.zaman_kur(ACMA, ms(karartma::ACMA_YENIDEN));
                if self.bag_deneme == 1 {
                    self.balonlar.push("Monitör açılamadı; birkaç saniye içinde yeniden denenecek.".into());
                }
            }
        }
        self.uygula(c);
    }

    // --- Pencere iletileri ---

    /// Ham girdi (yalnız sayaç/kapalı ekranda kayıtlı).
    pub fn ham_girdi(&mut self, lp: LPARAM) {
        if !self.kapaniyor && (self.makine.sayiyor_mu() || self.makine.ekran_kapali_mi()) && ham_girdi_gercek_mi(lp) {
            self.etkinlik();
        }
    }

    pub fn oturum_degisti(&mut self, olay: usize) {
        match olay as u32 {
            WTS_SESSION_LOCK => self.kilitli = true,
            WTS_SESSION_UNLOCK => self.kilitli = false,
            WTS_CONSOLE_CONNECT => {}
            _ => return,
        }
        self.zorla_ac();
        self.denetle(None);
    }

    /// Kilit/uyku/uyanma: kapalı ekran hemen açılır.
    pub fn zorla_ac(&mut self) {
        if self.kapaniyor || !self.makine.ekran_kapali_mi() {
            return;
        }
        gunluk::yaz("karartma: kilit/güç olayı; ekran açılıyor");
        self.nesil.fetch_add(1, Ordering::AcqRel);
        let c = self.makine.zorla_ac(Instant::now());
        self.uygula(c);
    }

    pub fn ekran_degisti(&mut self) {
        if self.kapaniyor || !self.makine.etkin_mi() {
            return;
        }
        let onceki = std::mem::replace(&mut self.ekran, xg27::xg27_bul());
        let yer = |e: &EkranBilgisi| (e.sol, e.ust, e.genislik, e.yukseklik);
        if onceki.as_ref().map(yer) == self.ekran.as_ref().map(yer) {
            return;
        }
        gunluk::yaz(if self.ekran.is_some() { "karartma: monitör dizilimi değişti" } else { "karartma: monitör yok" });
        // Katmanlar eski yerde kaldı: sayaç bırakılır, perde kalkar.
        if self.makine.sayiyor_mu() {
            self.sayaci_dusur();
        }
        self.rozet.gizle();
        self.onizleme = false;
        self.perdeyi_kaldir();
        if onceki.is_none()
            && self.ekran.is_some()
            && !self.makine.ekran_kapali_mi()
            && (self.kapali_olabilir || (!self.kuru && self.isaret.exists()))
        {
            self.bagimsiz_ac();
        }
        self.denetle(None);
    }
}

/// `WM_INPUT` verisinden gerçek bir kullanıcı girdisi mi? Okunamazsa gerçek sayılır.
fn ham_girdi_gercek_mi(lp: LPARAM) -> bool {
    let baslik = std::mem::size_of::<RAWINPUTHEADER>() as u32;
    let mut boyut = 0u32;
    let h = HRAWINPUT(lp.0 as *mut _);
    // SAFETY: boyut sorgusu; sonra tampon en az `RAWINPUT` boyunda ve 8 bayt hizalı (`u64` dilimi) verilir,
    // sıfırla başlatıldığı için işletim sisteminin yazmadığı kuyruk baytları 0'dır. Fare verisine yalnız
    // okunan bayt sayısı `data.mouse` alanını kapsıyorsa bakılır.
    unsafe {
        if GetRawInputData(h, RID_INPUT, None, &mut boyut, baslik) != 0 || boyut == 0 || boyut > 4096 {
            return true;
        }
        let uzunluk = (boyut as usize).max(std::mem::size_of::<RAWINPUT>());
        let mut tampon = vec![0u64; uzunluk.div_ceil(8)];
        let okunan = GetRawInputData(h, RID_INPUT, Some(tampon.as_mut_ptr().cast()), &mut boyut, baslik);
        if okunan == u32::MAX || (okunan as usize) < std::mem::size_of::<RAWINPUTHEADER>() {
            return true;
        }
        let ri = &*(tampon.as_ptr() as *const RAWINPUT);
        if ri.header.dwType == RIM_TYPEMOUSE.0 {
            let fare_sonu = std::mem::offset_of!(RAWINPUT, data) + std::mem::size_of::<RAWMOUSE>();
            if (okunan as usize) < fare_sonu {
                return true;
            }
            let m = ri.data.mouse;
            return m.lLastX != 0 || m.lLastY != 0 || m.Anonymous.ulButtons != 0;
        }
        true
    }
}

#[cfg(test)]
mod testler {
    use super::*;

    #[test]
    fn perde_hicbir_kipte_asili_kalmaz() {
        let t = Instant::now();
        let s = Duration::from_secs(10);
        assert_eq!(Isik::Yok.koyuluk(t), None);
        assert_eq!(Isik::Batiyor { bas: t, sure: s }.koyuluk(t), Some(0.0));
        assert_eq!(Isik::Aciliyor { son: t }.koyuluk(t), Some(1.0));
        let d = Isik::Doguyor { bas: t + DOGUM_PAYI, sure: DOGUM, ilk: 1.0 };
        assert_eq!(d.koyuluk(t), Some(1.0), "monitör ışıyana dek");
        assert_eq!(d.koyuluk(t + DOGUM_PAYI + DOGUM), None);
        assert!(!Isik::Karanlik.oynuyor_mu() && Isik::Aciliyor { son: t }.oynuyor_mu());
    }

    #[test]
    fn sure_donusumu() {
        assert_eq!(ms(Duration::ZERO), 1);
        assert_eq!(ms(Duration::from_millis(2500)), 2500);
        assert_eq!(ms(Duration::from_secs(u64::MAX / 4)), u32::MAX);
    }
}
