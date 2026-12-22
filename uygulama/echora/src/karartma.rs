//! Karartma: "kimse yok" algısı ve ekranı kapatma/açma için SAF durum makinesi.
//!
//! Saat ve sinyaller dışarıdan verilir; burada OS çağrısı, zamanlayıcı ve iş parçacığı YOKTUR.
//! Makine bir `Cikti` listesi döndürür, `yonetici` uygular. Böylece her geçiş birim testlidir.
//!
//! Akış: `Izliyor` → (karartma süresi kadar hareketsizlik, engel yok) → `Sayiyor` → `EkranKapali`
//! → (girdi) → `Izliyor`. Sayaç sürerken ya da ekran kapalıyken her etkinlik geri döndürür.
//!
//! Belirsizlik kullanıcı lehine çözülür: DDC yazımı doğrulanamadıysa monitör "kapalı olabilir"
//! sayılır ve ilk girdi açma üretir; açma başarısızsa makine `EkranKapali`ya döner ve yeniden dener.

use std::time::{Duration, Instant};

use cekirdek::Ayar;
use sistem::ipc::Engel;

/// Engel sürerken yeniden denetim aralığı (en çok karartma süresi).
const ENGELLI_YENIDEN: Duration = Duration::from_secs(30);
/// `SonrakiDenetim` en az bu kadardır.
const EN_KISA_DENETIM: Duration = Duration::from_secs(1);
/// Medya cevabı gelmezse (ya da okunamadıysa) bu kadar sonra yeniden sorulur.
const MEDYA_CEVAP: Duration = Duration::from_secs(5);
/// Uyanık kalırken tek zamanlayıcı en çok bu kadar uzağa kurulur.
const UYANIK_DILIM: Duration = Duration::from_secs(3600);
/// "Şimdi karart" sayacı ve başındaki, elin fareden çekilmesi için girdinin sayılmadığı süre.
pub const SIMDI_SN: u32 = 4;
const SIMDI_PAY: Duration = Duration::from_millis(2500);
/// Açma başarısızsa yeniden deneme gecikmesi ve girdisiz otomatik deneme sayısı.
pub const ACMA_YENIDEN: Duration = Duration::from_secs(5);
pub const ACMA_OTOMATIK_EN_COK: u32 = 3;
/// Ardışık bu kadar kapatma hatasından sonra tek balon verilir ve denemeler seyrekleşir (durmaz).
const HATA_BALON: u32 = 2;
const HATA_BEKLEME: Duration = Duration::from_secs(300);

/// DDC kapatma işinin sonucu.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KapatmaSonucu {
    /// Yazıldı ve doğrulandı.
    Basarili,
    /// Yazıldı ama doğrulanamadı: monitör kapanmış OLABİLİR.
    Belirsiz,
    /// Hiçbir şey yazılmadı (hata ya da kullanıcı döndüğü için iptal).
    Yazilmadi { iptal: bool },
}

impl KapatmaSonucu {
    pub fn siniflandir(yazildi: bool, iptal: bool, tamam: bool) -> Self {
        match (yazildi, tamam) {
            (true, true) => KapatmaSonucu::Basarili,
            (true, false) => KapatmaSonucu::Belirsiz,
            (false, _) => KapatmaSonucu::Yazilmadi { iptal },
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Durum {
    /// Ayarda kapalı.
    Pasif,
    Izliyor,
    /// Geri sayım. `simdi`: kullanıcı "şimdi karart" dedi (engeller sayılmaz, ilk anlardaki girdi yok sayılır).
    Sayiyor { bitis: Instant, simdi: bool },
    /// Monitörü biz kapattık (ya da kapalı olabilir). `medya`: duraklatma da istendi.
    EkranKapali { baslangic: Instant, medya: bool },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Sinyaller {
    /// Son klavye/fare girdisinden beri geçen süre.
    pub bosta: Duration,
    /// Önceki denetimden beri oyun kolu kıpırdadı.
    pub kol_degisti: bool,
    pub tam_ekran: bool,
    pub gorusme: bool,
    /// `None`: taze değil. Makine yalnız sayaç başlatmak üzereyken `MedyaOku` ister ve cevabı bekler:
    /// bayat bilgiyle başlayan sayaç ekranda yanıp sönerdi.
    pub medya: Option<bool>,
    pub kilitli: bool,
    pub monitor_var: bool,
}

/// Makinenin istediği işler (sırayla uygulanır).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Cikti {
    SayacBaslat { sn: u32 },
    /// Geri sayım bırakıldı (kullanıcı döndü ya da engel çıktı).
    SayacIptal,
    /// Medya durumu tazelensin; cevap gelince yeniden `denetle`.
    MedyaOku,
    MedyaDuraklat,
    EkraniKapat,
    EkraniAc,
    MedyaSurdur,
    /// Dönüş karşılaması; `uzakta`: ekranın karanlık kaldığı süre.
    Karsilama { uzakta: Duration },
    SonrakiDenetim(Duration),
    AcmaYenidenDene(Duration),
    Balon(String),
}

#[derive(Debug)]
pub struct Karartma {
    ayar: Ayar,
    durum: Durum,
    /// Makinenin kendi gördüğü son etkinlik; `None`: henüz bilinmiyor.
    son_etkinlik: Option<Instant>,
    /// Çalışan sayacın süresi.
    sayac: Duration,
    /// Son denetimde karartmayı bekleten engel (panel gösterir).
    engel: Option<Engel>,
    /// Bu ana dek karartma beklenir.
    uyanik: Option<Instant>,
    /// Saatsiz çağrılar (`kapatma_sonucu`) için son bilinen an.
    son_simdi: Option<Instant>,
    /// Monitörü en son kapatışımız: açma başarısız olursa `EkranKapali`ya bununla dönülür.
    kapali_baslangic: Option<Instant>,
    acma_otomatik: u32,
    acma_balonu: bool,
    son_monitor_var: bool,
    /// Kapatma anındaki boşta süre: sonradan bundan KÜÇÜK bir değer girdi var demektir (raw input'tan
    /// bağımsız ikinci yol: touchpad, kalem, enjekte girdi).
    kapanis_bosta: Duration,
    son_bosta: Duration,
    /// Ardışık (iptal olmayan) kapatma hatası.
    kapatma_hata: u32,
}

impl Karartma {
    pub fn new() -> Self {
        Karartma {
            ayar: Ayar { acik: false, ..Ayar::default() },
            durum: Durum::Pasif,
            son_etkinlik: None,
            sayac: Duration::ZERO,
            engel: None,
            uyanik: None,
            son_simdi: None,
            kapali_baslangic: None,
            acma_otomatik: 0,
            acma_balonu: false,
            son_monitor_var: true,
            kapanis_bosta: Duration::ZERO,
            son_bosta: Duration::ZERO,
            kapatma_hata: 0,
        }
    }

    pub fn durum(&self) -> Durum {
        self.durum
    }

    pub fn ayari(&self) -> &Ayar {
        &self.ayar
    }

    pub fn engel(&self) -> Option<Engel> {
        self.engel
    }

    pub fn etkin_mi(&self) -> bool {
        self.durum != Durum::Pasif
    }

    pub fn sayiyor_mu(&self) -> bool {
        matches!(self.durum, Durum::Sayiyor { .. })
    }

    pub fn ekran_kapali_mi(&self) -> bool {
        matches!(self.durum, Durum::EkranKapali { .. })
    }

    /// Sayılan hareketsizlik (panel gösterir).
    pub fn sayilan(&self, simdi: Instant, bosta: Duration) -> Duration {
        self.son_etkinlik.map_or(bosta, |e| bosta.min(simdi.saturating_duration_since(e)))
    }

    /// Uyanık kalmanın bitişine kalan süre.
    pub fn uyanik_kalan(&self, simdi: Instant) -> Option<Duration> {
        self.uyanik.map(|b| b.saturating_duration_since(simdi)).filter(|k| !k.is_zero())
    }

    fn bekleme(&self) -> Duration {
        Duration::from_secs(u64::from(self.ayar.bekleme_sn))
    }

    /// Sayaca başlamadan önce gereken hareketsizlik (art arda kapatma hatasında uzar).
    fn gereken(&self) -> Duration {
        if self.kapatma_hata >= HATA_BALON {
            self.bekleme().max(HATA_BEKLEME)
        } else {
            self.bekleme()
        }
    }

    /// Yeni ayar. Kapanıyorsa süren sayaç bırakılır, ekranı biz kapattıysak geri açılır.
    pub fn ayar(&mut self, a: &Ayar) -> Vec<Cikti> {
        self.ayar = a.clone();
        self.kapatma_hata = 0;
        if a.acik {
            return match self.durum {
                Durum::Pasif => {
                    self.durum = Durum::Izliyor;
                    self.son_etkinlik = None;
                    self.kapali_baslangic = None;
                    self.acma_otomatik = 0;
                    self.acma_balonu = false;
                    vec![Cikti::SonrakiDenetim(EN_KISA_DENETIM)]
                }
                Durum::Izliyor => vec![Cikti::SonrakiDenetim(EN_KISA_DENETIM)],
                _ => vec![],
            };
        }
        self.engel = None;
        self.uyanik = None;
        match std::mem::replace(&mut self.durum, Durum::Pasif) {
            Durum::Pasif | Durum::Izliyor => vec![],
            Durum::Sayiyor { .. } => vec![Cikti::SayacIptal],
            Durum::EkranKapali { medya, .. } => {
                let mut c = vec![Cikti::EkraniAc];
                if medya {
                    c.push(Cikti::MedyaSurdur);
                }
                c
            }
        }
    }

    /// Karartmayı `sure` boyunca bekletir (sıfır: bekletmeyi bitirir).
    pub fn uyanik_kal(&mut self, simdi: Instant, sure: Duration) -> Vec<Cikti> {
        if self.durum == Durum::Pasif {
            return vec![];
        }
        self.uyanik = (!sure.is_zero()).then(|| simdi + sure);
        let mut c = self.etkinlik(simdi);
        c.push(Cikti::SonrakiDenetim(EN_KISA_DENETIM));
        c
    }

    /// Kullanıcı istedi: kısa bir geri sayımdan sonra ekran kararır (engeller ve bekletme sayılmaz).
    pub fn simdi_karart(&mut self, simdi: Instant) -> Vec<Cikti> {
        if self.durum != Durum::Izliyor || !self.son_monitor_var {
            return vec![];
        }
        self.saymaya_gec(simdi, SIMDI_SN, true)
    }

    fn saymaya_gec(&mut self, simdi: Instant, sn: u32, hemen: bool) -> Vec<Cikti> {
        self.engel = None;
        self.sayac = Duration::from_secs(u64::from(sn));
        self.durum = Durum::Sayiyor { bitis: simdi + self.sayac, simdi: hemen };
        vec![Cikti::SayacBaslat { sn }]
    }

    pub fn denetle(&mut self, simdi: Instant, s: &Sinyaller) -> Vec<Cikti> {
        self.son_simdi = Some(simdi);
        self.son_monitor_var = s.monitor_var;
        self.son_bosta = s.bosta;
        match self.durum {
            Durum::Pasif => vec![],
            // Yalnız girdi açar. Monitör sökülmüşse sahiplik bırakılır (en iyi çabayla açma denenir).
            Durum::EkranKapali { medya, .. } => {
                if s.monitor_var {
                    return vec![];
                }
                self.durum = Durum::Izliyor;
                self.son_etkinlik = Some(simdi);
                let mut c = vec![Cikti::EkraniAc];
                if medya {
                    c.push(Cikti::MedyaSurdur);
                }
                c.push(Cikti::SonrakiDenetim(self.bekleme()));
                c
            }
            Durum::Izliyor => self.izle(simdi, s),
            Durum::Sayiyor { bitis, simdi: hemen } => self.say(simdi, s, bitis, hemen),
        }
    }

    /// Son etkinlikten beri geçen süre.
    fn sessizlik(&mut self, simdi: Instant, s: &Sinyaller) -> Duration {
        if self.ayar.oyun_kolu && s.kol_degisti {
            self.son_etkinlik = Some(simdi);
        }
        match self.son_etkinlik {
            Some(e) => s.bosta.min(simdi.saturating_duration_since(e)),
            None => s.bosta,
        }
    }

    /// Medya dışındaki engeller.
    fn ucuz_engel(&self, s: &Sinyaller) -> Option<Engel> {
        if s.kilitli {
            Some(Engel::Kilit)
        } else if self.ayar.gorusmede && s.gorusme {
            Some(Engel::Gorusme)
        } else if self.ayar.tam_ekranda && s.tam_ekran {
            Some(Engel::TamEkran)
        } else {
            None
        }
    }

    fn engelle(&mut self, simdi: Instant, e: Engel) -> Vec<Cikti> {
        // Engel sürerken kullanıcı "var" sayılır; kalkınca süre baştan başlar.
        self.engel = Some(e);
        self.son_etkinlik = Some(simdi);
        vec![Cikti::SonrakiDenetim(ENGELLI_YENIDEN.min(self.bekleme()))]
    }

    fn izle(&mut self, simdi: Instant, s: &Sinyaller) -> Vec<Cikti> {
        if !s.monitor_var {
            self.engel = None;
            return vec![]; // monitör gelince WM_DISPLAYCHANGE denetler
        }
        // İlk denetimde geçmiş bilinmez: tam süre yeniden sayılır.
        self.son_etkinlik.get_or_insert(simdi);
        if let Some(kalan) = self.uyanik_kalan(simdi) {
            self.engel = None;
            self.son_etkinlik = Some(simdi);
            return vec![Cikti::SonrakiDenetim(kalan.clamp(EN_KISA_DENETIM, UYANIK_DILIM))];
        }
        self.uyanik = None;
        if let Some(e) = self.ucuz_engel(s) {
            return self.engelle(simdi, e);
        }
        let (sessiz, gereken) = (self.sessizlik(simdi, s), self.gereken());
        if sessiz < gereken {
            // Medya engeli ancak süre dolunca yeniden sorulur; o zamana dek son bilinen engel gösterilir.
            if self.engel != Some(Engel::Medya) || s.bosta <= sessiz {
                self.engel = None;
            }
            return vec![Cikti::SonrakiDenetim((gereken - sessiz).max(EN_KISA_DENETIM))];
        }
        if self.ayar.medya_caliyorken {
            match s.medya {
                None => return vec![Cikti::MedyaOku, Cikti::SonrakiDenetim(MEDYA_CEVAP)],
                Some(true) => return self.engelle(simdi, Engel::Medya),
                Some(false) => {}
            }
        }
        self.saymaya_gec(simdi, self.ayar.sayac_sn, false)
    }

    fn say(&mut self, simdi: Instant, s: &Sinyaller, bitis: Instant, hemen: bool) -> Vec<Cikti> {
        if !s.monitor_var || s.kilitli {
            return self.sayaci_birak(simdi);
        }
        let gecen = self.sayac.saturating_sub(bitis.saturating_duration_since(simdi));
        // "Şimdi karart"ta ilk anlardaki girdi (elin fareden çekilmesi) sayılmaz.
        let pay = if hemen { SIMDI_PAY } else { Duration::ZERO };
        let engelli = !hemen
            && (self.ucuz_engel(s).is_some() || (self.ayar.medya_caliyorken && s.medya == Some(true)));
        if engelli || self.sessizlik(simdi, s) < gecen.saturating_sub(pay) {
            return self.sayaci_birak(simdi);
        }
        if simdi < bitis {
            return vec![];
        }
        let medya = self.ayar.medya_duraklat;
        self.durum = Durum::EkranKapali { baslangic: simdi, medya };
        self.kapanis_bosta = s.bosta;
        self.kapali_baslangic = Some(simdi);
        self.acma_otomatik = 0;
        self.acma_balonu = false;
        let mut c = Vec::new();
        if medya {
            c.push(Cikti::MedyaDuraklat);
        }
        c.push(Cikti::EkraniKapat);
        c
    }

    fn sayaci_birak(&mut self, simdi: Instant) -> Vec<Cikti> {
        self.durum = Durum::Izliyor;
        self.son_etkinlik = Some(simdi);
        vec![Cikti::SayacIptal, Cikti::SonrakiDenetim(self.bekleme())]
    }

    fn acmaya_gec(&mut self, simdi: Instant, baslangic: Instant, medya: bool) -> Vec<Cikti> {
        self.durum = Durum::Izliyor;
        self.son_etkinlik = Some(simdi);
        let mut c = vec![Cikti::EkraniAc];
        if medya {
            c.push(Cikti::MedyaSurdur);
        }
        if self.ayar.gun_dogumu {
            c.push(Cikti::Karsilama { uzakta: simdi.saturating_duration_since(baslangic) });
        }
        c.push(Cikti::SonrakiDenetim(self.bekleme()));
        c
    }

    /// Girdi: sayaç bırakılır, kapalı ekran açılır.
    pub fn etkinlik(&mut self, simdi: Instant) -> Vec<Cikti> {
        self.son_simdi = Some(simdi);
        match self.durum {
            Durum::Pasif => vec![],
            Durum::Izliyor => {
                self.son_etkinlik = Some(simdi);
                vec![Cikti::SonrakiDenetim(self.bekleme())]
            }
            Durum::Sayiyor { bitis, simdi: hemen } => {
                let gecen = self.sayac.saturating_sub(bitis.saturating_duration_since(simdi));
                if hemen && gecen < SIMDI_PAY {
                    return vec![];
                }
                self.sayaci_birak(simdi)
            }
            Durum::EkranKapali { baslangic, medya } => {
                self.acma_otomatik = 0; // yeni girdi yeni deneme hakkıdır
                self.acmaya_gec(simdi, baslangic, medya)
            }
        }
    }

    /// Kilit/oturum/uyku olayı: kapalı ekran hemen açılır (kilit ekranında raw input gelmez; kullanıcı
    /// karanlığa parola yazmasın).
    pub fn zorla_ac(&mut self, simdi: Instant) -> Vec<Cikti> {
        if self.ekran_kapali_mi() { self.etkinlik(simdi) } else { vec![] }
    }

    /// Ekran kapalıyken saniyede bir: boşta süre kapatma anındakinden küçükse girdi olmuştur.
    pub fn bosta_yokla(&mut self, simdi: Instant, bosta: Duration) -> Vec<Cikti> {
        self.son_bosta = bosta;
        if !self.ekran_kapali_mi() || bosta >= self.kapanis_bosta {
            return vec![];
        }
        self.kapanis_bosta = bosta; // aynı girdi ikinci kez sayılmasın
        self.etkinlik(simdi)
    }

    /// Açma başarısızlığından sonra girdisiz yeniden deneme.
    pub fn otomatik_acma(&mut self, simdi: Instant) -> Vec<Cikti> {
        self.son_simdi = Some(simdi);
        let Durum::EkranKapali { baslangic, medya } = self.durum else { return vec![] };
        if self.acma_otomatik >= ACMA_OTOMATIK_EN_COK {
            return vec![];
        }
        self.acma_otomatik += 1;
        self.acmaya_gec(simdi, baslangic, medya)
    }

    /// DDC kapatma sonucu. Hatada `Izliyor`a dönülür ve denemeye DEVAM edilir: art arda hatada tek balon
    /// verilir ve denemeler seyrekleşir.
    pub fn kapatma_sonucu(&mut self, s: KapatmaSonucu) -> Vec<Cikti> {
        let iptal = match s {
            KapatmaSonucu::Basarili => {
                self.kapatma_hata = 0;
                return vec![];
            }
            KapatmaSonucu::Belirsiz => return vec![],
            KapatmaSonucu::Yazilmadi { iptal } => iptal,
        };
        let Durum::EkranKapali { medya, .. } = self.durum else { return vec![] };
        self.durum = Durum::Izliyor;
        self.son_etkinlik = self.son_simdi;
        self.kapali_baslangic = None;
        let mut c = Vec::new();
        if !iptal {
            self.kapatma_hata = self.kapatma_hata.saturating_add(1);
            if self.kapatma_hata == HATA_BALON {
                c.push(Cikti::Balon("Monitör kapatma komutunu almıyor; Echora denemeyi sürdürecek.".into()));
            }
        }
        if medya {
            c.push(Cikti::MedyaSurdur);
        }
        c.push(Cikti::SonrakiDenetim(self.gereken()));
        c
    }

    /// DDC açma sonucu. Başarısızsa `EkranKapali`ya dönülür: her girdide ve en çok
    /// `ACMA_OTOMATIK_EN_COK` kez girdisiz yeniden denenir; tek balon.
    pub fn acma_sonucu(&mut self, basarili: bool) -> Vec<Cikti> {
        if basarili {
            self.acma_otomatik = 0;
            self.acma_balonu = false;
            self.kapali_baslangic = None;
            return vec![];
        }
        let (Durum::Izliyor, Some(baslangic)) = (self.durum, self.kapali_baslangic) else { return vec![] };
        if !self.son_monitor_var {
            return vec![];
        }
        self.durum = Durum::EkranKapali { baslangic, medya: false };
        self.kapanis_bosta = self.son_bosta;
        let mut c = Vec::new();
        if !std::mem::replace(&mut self.acma_balonu, true) {
            c.push(Cikti::Balon("Monitör açılamadı; fareyi oynatınca ve birkaç saniye içinde yeniden denenecek.".into()));
        }
        if self.acma_otomatik < ACMA_OTOMATIK_EN_COK {
            c.push(Cikti::AcmaYenidenDene(ACMA_YENIDEN));
        }
        c
    }
}

/// Karşılama yazısı.
pub fn karsilama_metni(uzakta: Duration) -> String {
    match uzakta.as_secs() / 60 {
        0 => "Hoş geldin".to_string(),
        dk => format!("Hoş geldin · ekranın {} dinlendi", cekirdek::sure_metni(dk * 60)),
    }
}

#[cfg(test)]
mod testler {
    use super::*;

    fn sn(n: u64) -> Duration {
        Duration::from_secs(n)
    }

    fn ayar() -> Ayar {
        Ayar { bekleme_sn: 60, sayac_sn: 10, ..Ayar::default() }
    }

    fn sakin(bosta: Duration) -> Sinyaller {
        Sinyaller {
            bosta,
            kol_degisti: false,
            tam_ekran: false,
            gorusme: false,
            medya: Some(false),
            kilitli: false,
            monitor_var: true,
        }
    }

    fn hazir(a: Ayar) -> (Karartma, Instant) {
        let mut k = Karartma::new();
        let t0 = Instant::now() + sn(10_000);
        assert_eq!(k.ayar(&a), vec![Cikti::SonrakiDenetim(EN_KISA_DENETIM)]);
        k.denetle(t0, &sakin(sn(500)));
        (k, t0)
    }

    /// `t0 + 60`'ta sayacı başlatır.
    fn saydir(k: &mut Karartma, t0: Instant) -> Instant {
        assert_eq!(k.denetle(t0 + sn(60), &sakin(sn(560))), vec![Cikti::SayacBaslat { sn: 10 }]);
        t0 + sn(60)
    }

    fn karart(k: &mut Karartma, t0: Instant) -> Instant {
        let t = saydir(k, t0) + sn(10);
        assert_eq!(k.denetle(t, &sakin(sn(570))), vec![Cikti::MedyaDuraklat, Cikti::EkraniKapat]);
        t
    }

    #[test]
    fn kapali_ayar_hicbir_sey_yapmaz() {
        let mut k = Karartma::new();
        assert_eq!(k.ayar(&Ayar { acik: false, ..ayar() }), vec![]);
        let t = Instant::now();
        assert_eq!(k.denetle(t, &sakin(sn(9999))), vec![]);
        assert_eq!(k.simdi_karart(t), vec![]);
        assert_eq!(k.uyanik_kal(t, sn(60)), vec![]);
        assert!(!k.etkin_mi());
    }

    #[test]
    fn sure_dolmadan_sayac_baslamaz_ve_denetim_kalan_kadar_sonradir() {
        let (mut k, t0) = hazir(ayar());
        // İlk denetimde geçmiş bilinmez: 500 sn boşta olsa da tam süre sayılır.
        assert_eq!(k.durum(), Durum::Izliyor);
        assert_eq!(k.denetle(t0 + sn(50), &sakin(sn(550))), vec![Cikti::SonrakiDenetim(sn(10))]);
        // Girdi oldu: boşta 5 sn.
        assert_eq!(k.denetle(t0 + sn(60), &sakin(sn(5))), vec![Cikti::SonrakiDenetim(sn(55))]);
        assert_eq!(k.denetle(t0 + sn(114), &sakin(Duration::from_millis(59_900))), vec![Cikti::SonrakiDenetim(EN_KISA_DENETIM)]);
        assert_eq!(k.denetle(t0 + sn(115), &sakin(sn(60))), vec![Cikti::SayacBaslat { sn: 10 }]);
    }

    /// 0.3 hatası: medya durumu bayatken sayaç başlıyor, cevap gelince 18 ms sonra gizleniyordu.
    #[test]
    fn sayac_medya_cevabi_gelmeden_baslamaz() {
        let (mut k, t0) = hazir(ayar());
        let bilinmiyor = Sinyaller { medya: None, ..sakin(sn(560)) };
        assert_eq!(k.denetle(t0 + sn(60), &bilinmiyor), vec![Cikti::MedyaOku, Cikti::SonrakiDenetim(MEDYA_CEVAP)]);
        assert_eq!(k.durum(), Durum::Izliyor);
        let caliyor = Sinyaller { medya: Some(true), ..bilinmiyor };
        assert_eq!(k.denetle(t0 + sn(60), &caliyor), vec![Cikti::SonrakiDenetim(sn(30))]);
        assert_eq!(k.engel(), Some(Engel::Medya));
        // Medya durunca süre baştan sayılır; kullanıcı hâlâ kıpırdamadıysa engel gösterilmeye devam eder.
        assert_eq!(k.denetle(t0 + sn(90), &Sinyaller { bosta: sn(590), ..bilinmiyor }), vec![Cikti::SonrakiDenetim(sn(30))]);
        assert_eq!(k.engel(), Some(Engel::Medya));
        assert_eq!(k.denetle(t0 + sn(120), &sakin(sn(620))), vec![Cikti::SayacBaslat { sn: 10 }]);
        assert_eq!(k.engel(), None);
    }

    #[test]
    fn medya_ayari_kapaliysa_sorulmaz() {
        let (mut k, t0) = hazir(Ayar { medya_caliyorken: false, ..ayar() });
        assert_eq!(k.denetle(t0 + sn(60), &Sinyaller { medya: None, ..sakin(sn(560)) }), vec![Cikti::SayacBaslat { sn: 10 }]);
        // Sayaç sürerken çalan medya da bırakmaz.
        assert_eq!(k.denetle(t0 + sn(62), &Sinyaller { medya: Some(true), ..sakin(sn(562)) }), vec![]);
    }

    #[test]
    fn engeller_ayara_gore_bekletir_ve_sayaci_birakir() {
        type S = fn(&mut Sinyaller);
        type A = fn(&mut Ayar);
        let l: [(Engel, S, A); 2] = [
            (Engel::Gorusme, |s| s.gorusme = true, |a| a.gorusmede = false),
            (Engel::TamEkran, |s| s.tam_ekran = true, |a| a.tam_ekranda = false),
        ];
        for (engel, kur, kapat) in l {
            let mut s = sakin(sn(560));
            kur(&mut s);
            let (mut k, t0) = hazir(ayar());
            assert_eq!(k.denetle(t0 + sn(60), &s), vec![Cikti::SonrakiDenetim(sn(30))]);
            assert_eq!(k.engel(), Some(engel));
            let (mut k, t0) = hazir(ayar());
            let t = saydir(&mut k, t0);
            assert_eq!(k.denetle(t + sn(1), &s)[0], Cikti::SayacIptal);
            let mut a = ayar();
            kapat(&mut a);
            let (mut k, t0) = hazir(a);
            assert_eq!(k.denetle(t0 + sn(60), &s), vec![Cikti::SayacBaslat { sn: 10 }]);
        }
    }

    #[test]
    fn kilit_ve_monitor_yoklugu() {
        let (mut k, t0) = hazir(ayar());
        assert_eq!(k.denetle(t0 + sn(60), &Sinyaller { kilitli: true, ..sakin(sn(560)) }), vec![Cikti::SonrakiDenetim(sn(30))]);
        assert_eq!(k.engel(), Some(Engel::Kilit));
        assert_eq!(k.denetle(t0 + sn(61), &Sinyaller { monitor_var: false, ..sakin(sn(561)) }), vec![]);
        assert_eq!(k.simdi_karart(t0 + sn(62)), vec![], "monitör yokken karartılmaz");
        let (mut k, t0) = hazir(ayar());
        let t = saydir(&mut k, t0);
        assert_eq!(k.denetle(t + sn(1), &Sinyaller { monitor_var: false, ..sakin(sn(561)) })[0], Cikti::SayacIptal);
    }

    #[test]
    fn oyun_kolu_etkinliktir() {
        let kol = Sinyaller { kol_degisti: true, ..sakin(sn(560)) };
        let (mut k, t0) = hazir(ayar());
        assert_eq!(k.denetle(t0 + sn(60), &kol), vec![Cikti::SonrakiDenetim(sn(60))]);
        let (mut k, t0) = hazir(ayar());
        let t = saydir(&mut k, t0);
        assert_eq!(k.denetle(t + sn(2), &kol)[0], Cikti::SayacIptal);
        let (mut k, t0) = hazir(Ayar { oyun_kolu: false, ..ayar() });
        assert_eq!(k.denetle(t0 + sn(60), &kol), vec![Cikti::SayacBaslat { sn: 10 }]);
    }

    #[test]
    fn sayac_surerken_girdi_birakir() {
        for denetimle in [false, true] {
            let (mut k, t0) = hazir(ayar());
            let t = saydir(&mut k, t0);
            assert_eq!(k.denetle(t + sn(3), &sakin(sn(563))), vec![]);
            let c = if denetimle { k.denetle(t + sn(4), &sakin(sn(0))) } else { k.etkinlik(t + sn(4)) };
            assert_eq!(c, vec![Cikti::SayacIptal, Cikti::SonrakiDenetim(sn(60))]);
            assert_eq!(k.durum(), Durum::Izliyor);
        }
    }

    #[test]
    fn kararir_ve_girdiyle_acilir() {
        let (mut k, t0) = hazir(ayar());
        let t = karart(&mut k, t0);
        assert_eq!(k.kapatma_sonucu(KapatmaSonucu::Basarili), vec![]);
        assert_eq!(k.denetle(t + sn(100), &sakin(sn(670))), vec![], "yalnız girdi açar");
        assert_eq!(
            k.etkinlik(t + sn(120)),
            vec![
                Cikti::EkraniAc,
                Cikti::MedyaSurdur,
                Cikti::Karsilama { uzakta: sn(120) },
                Cikti::SonrakiDenetim(sn(60))
            ]
        );
        assert_eq!(k.acma_sonucu(true), vec![]);
        assert_eq!(k.durum(), Durum::Izliyor);
    }

    #[test]
    fn medya_ve_karsilama_ayarlari() {
        let (mut k, t0) = hazir(Ayar { medya_duraklat: false, gun_dogumu: false, ..ayar() });
        let t = saydir(&mut k, t0) + sn(10);
        assert_eq!(k.denetle(t, &sakin(sn(570))), vec![Cikti::EkraniKapat]);
        assert_eq!(k.etkinlik(t + sn(5)), vec![Cikti::EkraniAc, Cikti::SonrakiDenetim(sn(60))]);
    }

    #[test]
    fn simdi_karart_engel_ve_ilk_kipirdanmayi_saymaz() {
        let (mut k, t0) = hazir(ayar());
        k.uyanik_kal(t0, sn(3600));
        assert_eq!(k.simdi_karart(t0 + sn(1)), vec![Cikti::SayacBaslat { sn: SIMDI_SN }]);
        let t = t0 + sn(1);
        // El fareden çekiliyor: ilk 2,5 sn.
        assert_eq!(k.etkinlik(t + sn(2)), vec![]);
        let oynuyor = Sinyaller { medya: Some(true), gorusme: true, ..sakin(sn(0)) };
        assert_eq!(k.denetle(t + sn(2), &oynuyor), vec![]);
        // Son kıpırdanma 2. saniyede: 4. saniyede 2 sn sessizlik >= 1,5 sn → kararır.
        assert_eq!(k.denetle(t + sn(4), &Sinyaller { bosta: sn(2), ..oynuyor }), vec![Cikti::MedyaDuraklat, Cikti::EkraniKapat]);
        // Paydan sonraki girdi bırakır.
        let (mut k, t0) = hazir(ayar());
        k.simdi_karart(t0);
        assert_eq!(k.etkinlik(t0 + sn(3))[0], Cikti::SayacIptal);
    }

    #[test]
    fn uyanik_kal_bekletir_bitince_bastan_sayar() {
        let (mut k, t0) = hazir(ayar());
        let t = saydir(&mut k, t0);
        assert_eq!(k.uyanik_kal(t + sn(1), sn(1800))[0], Cikti::SayacIptal, "süren sayaç bırakılır");
        assert_eq!(k.uyanik_kalan(t + sn(1)), Some(sn(1800)));
        assert_eq!(k.denetle(t + sn(1000), &sakin(sn(1560))), vec![Cikti::SonrakiDenetim(sn(801))]);
        assert_eq!(k.denetle(t + sn(1801), &sakin(sn(2361))), vec![Cikti::SayacBaslat { sn: 10 }], "son denetimden beri 801 sn");
        k.etkinlik(t + sn(1802));
        assert_eq!(k.uyanik_kalan(t + sn(1802)), None);
        // Elle bitirme.
        k.uyanik_kal(t + sn(1802), sn(7200));
        k.uyanik_kal(t + sn(1803), Duration::ZERO);
        assert_eq!(k.uyanik_kalan(t + sn(1803)), None);
    }

    #[test]
    fn uzun_uyanik_kalma_dilimlenir() {
        let (mut k, t0) = hazir(ayar());
        k.uyanik_kal(t0, sn(7200));
        assert_eq!(k.denetle(t0 + sn(1), &sakin(sn(1))), vec![Cikti::SonrakiDenetim(UYANIK_DILIM)]);
    }

    /// 0.3 iki hatadan sonra oturum boyunca susuyordu.
    #[test]
    fn kapatma_hatasi_ozelligi_durdurmaz() {
        let (mut k, t0) = hazir(ayar());
        let mut t = t0;
        for i in 1..=4u32 {
            let bekle = if i > HATA_BALON { sn(300) } else { sn(60) };
            t += bekle;
            assert_eq!(k.denetle(t, &sakin(sn(100_000))), vec![Cikti::SayacBaslat { sn: 10 }], "{i}. deneme");
            t += sn(10);
            assert_eq!(k.denetle(t, &sakin(sn(100_010))).last(), Some(&Cikti::EkraniKapat));
            let c = k.kapatma_sonucu(KapatmaSonucu::Yazilmadi { iptal: false });
            assert_eq!(c.iter().filter(|c| matches!(c, Cikti::Balon(_))).count(), usize::from(i == HATA_BALON));
            assert!(c.contains(&Cikti::MedyaSurdur) && k.durum() == Durum::Izliyor);
        }
        // Başarı sayacı sıfırlar.
        t += sn(300);
        k.denetle(t, &sakin(sn(100_000)));
        k.denetle(t + sn(10), &sakin(sn(100_010)));
        k.kapatma_sonucu(KapatmaSonucu::Basarili);
        assert_eq!(k.gereken(), sn(60));
    }

    #[test]
    fn iptal_hata_sayilmaz_ve_gec_sonuc_etkisizdir() {
        let (mut k, t0) = hazir(ayar());
        let t = karart(&mut k, t0);
        k.kapatma_sonucu(KapatmaSonucu::Yazilmadi { iptal: true });
        assert_eq!((k.durum(), k.kapatma_hata), (Durum::Izliyor, 0));
        assert_eq!(k.kapatma_sonucu(KapatmaSonucu::Yazilmadi { iptal: false }), vec![], "zaten izliyor");
        assert_eq!(k.etkinlik(t + sn(1)), vec![Cikti::SonrakiDenetim(sn(60))]);
    }

    #[test]
    fn belirsiz_kapatma_kapali_sayilir() {
        let (mut k, t0) = hazir(ayar());
        let t = karart(&mut k, t0);
        assert_eq!(k.kapatma_sonucu(KapatmaSonucu::Belirsiz), vec![]);
        assert_eq!(k.etkinlik(t + sn(1))[0], Cikti::EkraniAc);
        assert_eq!(KapatmaSonucu::siniflandir(true, false, false), KapatmaSonucu::Belirsiz);
        assert_eq!(KapatmaSonucu::siniflandir(true, false, true), KapatmaSonucu::Basarili);
        assert_eq!(KapatmaSonucu::siniflandir(false, true, false), KapatmaSonucu::Yazilmadi { iptal: true });
    }

    #[test]
    fn acma_basarisizsa_yeniden_denenir() {
        let (mut k, t0) = hazir(ayar());
        let mut t = karart(&mut k, t0) + sn(100);
        k.etkinlik(t);
        for deneme in 0..=ACMA_OTOMATIK_EN_COK {
            let c = k.acma_sonucu(false);
            assert!(k.ekran_kapali_mi());
            assert_eq!(c.iter().any(|c| matches!(c, Cikti::Balon(_))), deneme == 0, "tek balon");
            assert_eq!(c.contains(&Cikti::AcmaYenidenDene(ACMA_YENIDEN)), deneme < ACMA_OTOMATIK_EN_COK);
            t += sn(5);
            assert_eq!(k.otomatik_acma(t).is_empty(), deneme == ACMA_OTOMATIK_EN_COK);
        }
        // Hak bitse de yeni girdi yeniden dener; karanlık ilk kapanıştan beri sayılır.
        assert!(k.etkinlik(t).contains(&Cikti::Karsilama { uzakta: sn(120) }));
        k.acma_sonucu(true);
        assert_eq!(k.acma_sonucu(false), vec![], "açıldıktan sonra gelen hata etkisiz");
    }

    #[test]
    fn bosta_yoklamasi_raw_inputsuz_acar() {
        let (mut k, t0) = hazir(ayar());
        let t = karart(&mut k, t0); // boşta 570 sn iken kapandı
        assert_eq!(k.bosta_yokla(t + sn(1), sn(571)), vec![]);
        assert_eq!(k.bosta_yokla(t + sn(2), sn(0))[0], Cikti::EkraniAc);
        // Açma başarısız: aynı girdi yeniden sayılmaz, yenisi sayılır.
        k.acma_sonucu(false);
        assert_eq!(k.bosta_yokla(t + sn(4), sn(2)), vec![]);
        assert_eq!(k.bosta_yokla(t + sn(9), Duration::ZERO), vec![], "0, son bilinen 0'dan küçük değil");
    }

    #[test]
    fn kilit_kapali_ekrani_acar() {
        let (mut k, t0) = hazir(ayar());
        assert_eq!(k.zorla_ac(t0), vec![]);
        let t = karart(&mut k, t0);
        assert_eq!(k.zorla_ac(t + sn(1))[0], Cikti::EkraniAc);
    }

    #[test]
    fn ekran_kapaliyken_monitor_sokulurse_birakilir() {
        let (mut k, t0) = hazir(ayar());
        let t = karart(&mut k, t0);
        let c = k.denetle(t + sn(1), &Sinyaller { monitor_var: false, ..sakin(sn(571)) });
        assert_eq!(c[..2], [Cikti::EkraniAc, Cikti::MedyaSurdur]);
        assert_eq!(k.acma_sonucu(false), vec![], "olmayan monitör yeniden denenmez");
    }

    #[test]
    fn ayar_kapaninca_toparlanir() {
        let kapali = Ayar { acik: false, ..ayar() };
        let (mut k, t0) = hazir(ayar());
        saydir(&mut k, t0);
        assert_eq!(k.ayar(&kapali), vec![Cikti::SayacIptal]);
        let (mut k, t0) = hazir(ayar());
        karart(&mut k, t0);
        assert_eq!(k.ayar(&kapali), vec![Cikti::EkraniAc, Cikti::MedyaSurdur]);
        assert!(!k.etkin_mi());
    }

    #[test]
    fn sure_degisince_hemen_uygulanir() {
        let (mut k, t0) = hazir(ayar());
        k.denetle(t0 + sn(40), &sakin(sn(540)));
        assert_eq!(k.ayar(&Ayar { bekleme_sn: 30, ..ayar() }), vec![Cikti::SonrakiDenetim(EN_KISA_DENETIM)]);
        assert_eq!(k.denetle(t0 + sn(41), &sakin(sn(541))), vec![Cikti::SayacBaslat { sn: 10 }]);
    }

    #[test]
    fn karsilama_metinleri() {
        assert_eq!(karsilama_metni(sn(59)), "Hoş geldin");
        assert_eq!(karsilama_metni(sn(12 * 60 + 40)), "Hoş geldin · ekranın 12 dk dinlendi");
        assert_eq!(karsilama_metni(sn(3900)), "Hoş geldin · ekranın 1 sa 5 dk dinlendi");
    }
}
