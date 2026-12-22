//! Echora paneli: tek pencere. Arka plandan AYRI bir süreçtir (`echora.exe --panel`); kapanınca
//! arayüz belleği de gider.
//!
//! Değişiklikler kaydet düğmesi olmadan uygulanır: kısa bir duraksamadan sonra ayar dosyası atomik
//! yazılır ve arka plana "yeniden yükle" denir. Kurulmamış exe'den açılınca aynı pencere kurulum
//! ekranı olur.

mod baglanti;
mod kur;
mod renk;
mod ufuk;
mod zaman;

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime};

use cekirdek::gecmis::{self, An, Gun, Olay, Oneri};
use cekirdek::{ayar, sure_metni, Ayar};
use eframe::egui::{self, Color32, Margin, Rect, RichText, Ui, Vec2, ViewportCommand};
use sistem::guncelleme::{self, DurumTuru, GuncellemeDurumu};
use sistem::ipc::{self, CanliDurum};
use sistem::{ayar_dosyasi, kayit, kurulum};

use baglanti::{Baglanti, Istek};
use renk::*;

/// Pencere başlığı; ikinci `--panel` açılan pencereyi bununla bulur.
pub const BASLIK: &str = "Echora Paneli";

pub struct Secenekler {
    pub ayar_yolu: PathBuf,
    pub gecmis_yolu: PathBuf,
    pub gunluk_yolu: PathBuf,
    pub guncelleme_klasoru: PathBuf,
    pub exe: PathBuf,
    /// Kurulum ekranı.
    pub kurulum: bool,
}

const LOGO: &[u8] = include_bytes!("../../../uygulama/echora/kaynak/logo.png");
/// Son değişiklikten bu kadar sonra kaydedilir (sürüklerken her durakta diske yazılmasın).
const KAYIT_GECIKMESI: Duration = Duration::from_millis(300);
const DOSYA_ARALIGI: Duration = Duration::from_secs(1);

fn logo() -> Option<egui::IconData> {
    let mut d = png::Decoder::new(std::io::Cursor::new(LOGO));
    d.set_transformations(png::Transformations::normalize_to_color8() | png::Transformations::ALPHA);
    let mut o = d.read_info().ok()?;
    let mut rgba = vec![0; o.output_buffer_size()?];
    let b = o.next_frame(&mut rgba).ok()?;
    rgba.truncate(b.buffer_size());
    (b.color_type == png::ColorType::Rgba).then_some(egui::IconData { rgba, width: b.width, height: b.height })
}

/// Paneli açar; pencere kapanınca döner.
pub fn calistir(s: Secenekler) -> Result<(), String> {
    let mut v = egui::ViewportBuilder::default()
        .with_title(BASLIK)
        .with_inner_size([480.0, 780.0])
        .with_min_inner_size([400.0, 560.0])
        .with_max_inner_size([680.0, 1400.0])
        .with_maximize_button(false);
    if let Some(l) = logo() {
        v = v.with_icon(Arc::new(l));
    }
    let o = eframe::NativeOptions { viewport: v, centered: true, ..Default::default() };
    eframe::run_native(BASLIK, o, Box::new(move |cc| {
        gorunumu_kur(&cc.egui_ctx);
        Ok(Box::new(Panel::new(s, &cc.egui_ctx)))
    }))
    .map_err(|h| format!("panel penceresi açılamadı: {h}"))
}

fn simdi_yerel() -> An {
    // SAFETY: yalnız dönen yapıyı doldurur.
    let t = unsafe { windows::Win32::System::SystemInformation::GetLocalTime() };
    An::yeni(t.wYear.into(), t.wMonth.into(), t.wDay.into(), t.wHour.into(), t.wMinute.into(), t.wSecond.into())
}

/// Dosyanın değişip değişmediğini anlamak için (değişme zamanı, boyut).
type Iz = Option<(SystemTime, u64)>;

fn iz(y: &Path) -> Iz {
    let m = std::fs::metadata(y).ok()?;
    Some((m.modified().ok()?, m.len()))
}

#[derive(Default)]
struct Gecmis {
    iz: Iz,
    gun: i64,
    gunler: Vec<Gun>,
    olaylar: Vec<Olay>,
}

struct Panel {
    s: Secenekler,
    kuru: bool,
    ayar: Ayar,
    kayitli: Ayar,
    ayar_izi: Iz,
    degisti: Option<Instant>,
    baglanti: Baglanti,
    gecmis: Gecmis,
    oneri_gizli: bool,
    guncelleme: GuncellemeDurumu,
    /// "Windows ile başlat": `None` geliştirme derlemesi gibi uygunsuz exe.
    baslangic: Option<bool>,
    dosya_bakildi: Option<Instant>,
    hata: Option<String>,
    kur: kur::Kur,
}

impl Panel {
    fn new(s: Secenekler, ctx: &egui::Context) -> Self {
        // Kurulum ekranında ayar dosyasına dokunulmaz.
        let (ayar, hata) = if s.kurulum { (Ayar::default(), None) } else { ayar_dosyasi::yukle(&s.ayar_yolu) };
        let uygun = kayit::uygunsuz_yol_nedeni(&s.exe, &std::env::temp_dir()).is_none();
        let baslangic = uygun.then(|| kayit::oku().ok().flatten().is_some_and(|d| kayit::ayni_exe_mi(&d, &s.exe)));
        Panel {
            kuru: ipc::kuru_mu(),
            kayitli: ayar.clone(),
            ayar,
            ayar_izi: iz(&s.ayar_yolu),
            degisti: None,
            baglanti: Baglanti::kur(ctx.clone()),
            gecmis: Gecmis::default(),
            oneri_gizli: false,
            guncelleme: GuncellemeDurumu::default(),
            baslangic,
            dosya_bakildi: None,
            hata,
            kur: kur::Kur::new(),
            s,
        }
    }

    /// Saniyede bir: geçmiş, güncelleme durumu ve (tepsiden değişmişse) ayar yeniden okunur.
    fn dosyalara_bak(&mut self) {
        if self.dosya_bakildi.is_some_and(|b| b.elapsed() < DOSYA_ARALIGI) {
            return;
        }
        self.dosya_bakildi = Some(Instant::now());
        let (g_iz, gun) = (iz(&self.s.gecmis_yolu), simdi_yerel().gun);
        if g_iz != self.gecmis.iz || gun != self.gecmis.gun {
            let olaylar = std::fs::read_to_string(&self.s.gecmis_yolu).map(|m| gecmis::coz(&m)).unwrap_or_default();
            self.gecmis = Gecmis { iz: g_iz, gun, gunler: gecmis::gunler(&olaylar, gun, 7), olaylar };
        }
        if let Ok(Some(d)) = GuncellemeDurumu::oku(&guncelleme::durum_yolu(&self.s.guncelleme_klasoru)) {
            self.guncelleme = d;
        }
        let a_iz = iz(&self.s.ayar_yolu);
        if self.degisti.is_none() && a_iz != self.ayar_izi {
            self.ayar_izi = a_iz;
            if let Ok(a) = ayar_dosyasi::yeniden_oku(&self.s.ayar_yolu) {
                self.ayar = a.clone();
                self.kayitli = a;
            }
        }
    }

    fn kaydet(&mut self) {
        self.degisti = None;
        match ayar_dosyasi::degistir(&self.s.ayar_yolu, &self.kayitli, &self.ayar) {
            Ok(a) => {
                self.ayar = a.clone();
                self.kayitli = a;
                self.ayar_izi = iz(&self.s.ayar_yolu);
                self.baglanti.iste(Istek::YenidenYukle);
            }
            Err(h) => self.hata = Some(h),
        }
    }

    fn ufuk(&mut self, ui: &mut Ui, durum: Option<CanliDurum>) {
        let ust = ui.cursor().min;
        let gen = ui.available_width();
        ufuk::goster(ui, &mut self.ayar.bekleme_sn, self.ayar.sayac_sn, durum, self.ayar.acik, None);
        ui.painter().text(ust + Vec2::new(24.0, 26.0), egui::Align2::LEFT_CENTER, "Echora", kalin(16.0), Color32::WHITE);
        let r = Rect::from_center_size(ust + Vec2::new(gen - 46.0, 26.0), Vec2::new(44.0, 25.0));
        let mut acik = self.ayar.acik;
        if anahtar(ui, r, &mut acik, "Karartma").on_hover_text(if acik { "Karartmayı kapat" } else { "Karartmayı aç" }).changed() {
            self.ayar.acik = acik;
        }
    }

    fn eylemler(&mut self, ui: &mut Ui, durum: Option<CanliDurum>) {
        ui.add_space(14.0);
        if durum.is_none() {
            ui.horizontal(|ui| {
                if dugme(ui, "Echora'yı başlat", true, true).clicked() {
                    if let Err(h) = std::process::Command::new(&self.s.exe).spawn() {
                        self.hata = Some(format!("Echora başlatılamadı: {h}"));
                    }
                }
            });
            return;
        }
        let hazir = !matches!(durum, Some(CanliDurum::Kapali | CanliDurum::MonitorYok | CanliDurum::Karanlik));
        ui.horizontal(|ui| {
            let sayiyor = matches!(durum, Some(CanliDurum::Sayiyor { .. }));
            if dugme(ui, "Şimdi karart", true, hazir && !sayiyor)
                .on_hover_text("4 saniye içinde kararır. Elini fareden çek.")
                .clicked()
            {
                self.baglanti.iste(Istek::SimdiKarart);
            }
            if let Some(CanliDurum::UyanikKal { .. }) = durum {
                if dugme(ui, "Uyanık kalmayı bitir", false, true).clicked() {
                    self.baglanti.iste(Istek::UyanikKal(0));
                }
                return;
            }
            let d = dugme(ui, "Uyanık kal", false, hazir);
            egui::Popup::menu(&d).show(|ui| {
                ui.set_min_width(150.0);
                for (dk, ad) in [(30, "30 dakika"), (60, "1 saat"), (120, "2 saat"), (240, "4 saat")] {
                    if ui.button(ad).clicked() {
                        self.baglanti.iste(Istek::UyanikKal(dk));
                    }
                }
            });
        });
    }

    fn oneri(&mut self, ui: &mut Ui) {
        if self.oneri_gizli || !self.ayar.acik {
            return;
        }
        let Some(Oneri { iptal_yuzde, bekleme_sn }) = gecmis::oneri(&self.gecmis.olaylar, self.gecmis.gun, self.ayar.bekleme_sn) else {
            return;
        };
        ui.add_space(18.0);
        let yeni = sure_metni(bekleme_sn.into());
        egui::Frame::new().fill(YUZEY).corner_radius(14).inner_margin(Margin::symmetric(16, 14)).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.label(format!(
                "Bu hafta geri sayımların %{iptal_yuzde}'i yarıda kesildi. Süre {yeni} olsaydı çoğu hiç başlamazdı."
            ));
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                if dugme(ui, &format!("{yeni} yap"), true, true).clicked() {
                    self.ayar.bekleme_sn = bekleme_sn;
                    self.oneri_gizli = true;
                }
                if dugme(ui, "Böyle kalsın", false, true).clicked() {
                    self.oneri_gizli = true;
                }
            });
        });
    }

    fn ayarlar(&mut self, ui: &mut Ui, durum: Option<CanliDurum>) {
        let a = &mut self.ayar;
        baslik(ui, "Nasıl kararsın");
        ui.horizontal(|ui| {
            ui.label(RichText::new("Geri sayım").size(14.5));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.label(RichText::new(format!("{} sn", a.sayac_sn)).font(kalin(14.0)));
                let gen = (ui.available_width() - 90.0).clamp(80.0, 220.0);
                kaydirici(ui, gen, &mut a.sayac_sn, ayar::EN_KISA_SAYAC..=ayar::EN_UZUN_SAYAC, "Geri sayım (saniye)");
            });
        });
        satir(ui, &mut a.gun_batimi, "Gün batımı", "Geri sayım boyunca ekran yavaşça kararır");
        satir(ui, &mut a.gun_dogumu, "Gün doğumu", "Döndüğünde ekran yumuşakça aydınlanır ve seni karşılar");
        satir(ui, &mut a.medya_duraklat, "Medyayı duraklat", "Kararırken çalan durur, dönünce sürer");
        ui.add_space(6.0);
        let olur = matches!(durum, Some(CanliDurum::Izliyor { .. } | CanliDurum::Engelli(_) | CanliDurum::UyanikKal { .. }));
        if dugme(ui, "Önizle", false, olur).on_hover_text("5 saniyelik deneme. Ekran kapanmaz.").clicked() {
            self.baglanti.iste(Istek::Onizle);
        }

        let a = &mut self.ayar;
        baslik(ui, "Ne zaman beklesin");
        satir(ui, &mut a.medya_caliyorken, "Medya çalarken", "Film izlerken ya da müzik dinlerken kararmaz");
        satir(ui, &mut a.gorusmede, "Görüşmedeyken", "Bir uygulama mikrofonu kullanıyorsa kararmaz. Echora mikrofonu açmaz");
        satir(ui, &mut a.tam_ekranda, "Tam ekranda", "Oyun ya da sunum açıkken kararmaz");
        satir(ui, &mut a.oyun_kolu, "Oyun kolu oynarken", "Kolun hareketi fare hareketi gibi sayılır");
    }

    fn uygulama(&mut self, ui: &mut Ui) {
        baslik(ui, "Uygulama");
        if let Some(mut acik) = self.baslangic {
            if satir(ui, &mut acik, "Windows ile başlat", "Oturum açınca tepside hazır olur").changed() {
                match if acik { kayit::yaz(&self.s.exe) } else { kayit::sil() } {
                    Ok(()) => self.baslangic = Some(acik),
                    Err(h) => self.hata = Some(h),
                }
            }
        }
        satir(ui, &mut self.ayar.guncelleme_otomatik, "Güncellemeleri denetle", "Günde bir kez. Kurmadan önce sorar");
        ui.add_space(6.0);
        let g = &self.guncelleme;
        let surum = g.surum.clone().unwrap_or_default();
        let (metin, kur) = match g.durum {
            DurumTuru::Hazir => (format!("Echora {surum} indirildi"), true),
            DurumTuru::Indiriliyor => (format!("Echora {surum} indiriliyor"), false),
            DurumTuru::Hata => (format!("Son denetim başarısız: {}", g.hata.as_deref().unwrap_or("bilinmiyor")), false),
            DurumTuru::Guncel => match g.son_denetim {
                Some(z) => (format!("Sürüm {} güncel, {} bakıldı", guncelleme::SURUM, guncelleme::ne_zaman_once(z, guncelleme::simdi_unix())), false),
                None => (format!("Sürüm {}", guncelleme::SURUM), false),
            },
        };
        soluk(ui, metin);
        ui.horizontal(|ui| {
            if kur {
                if dugme(ui, "Kur", true, true).clicked() {
                    self.baglanti.iste(Istek::GuncellemeKur);
                }
            } else if dugme(ui, "Şimdi denetle", false, !self.kuru).clicked() {
                self.baglanti.iste(Istek::GuncellemeDenetle);
            }
        });
        ui.add_space(8.0);
        ui.horizontal(|ui| {
            if ui.link(RichText::new("Sürüm notları").size(13.0)).clicked() {
                self.hata = kurulum::adresi_ac(&guncelleme::surumler_sayfasi()).err();
            }
            ui.add_space(8.0);
            if ui.link(RichText::new("Günlük").size(13.0)).clicked() {
                let r = std::process::Command::new("notepad.exe").arg(&self.s.gunluk_yolu).spawn();
                self.hata = r.err().map(|h| format!("Günlük açılamadı: {h}"));
            }
        });
    }

    fn hata_seridi(&mut self, ui: &mut Ui) {
        let Some(h) = self.hata.clone() else { return };
        egui::Panel::bottom("hata")
            .frame(egui::Frame::new().fill(karistir(ZEMIN, MERCAN, 0.28)).inner_margin(Margin::symmetric(24, 12)))
            .show(ui, |ui| {
                ui.horizontal_wrapped(|ui| {
                    ui.label(h);
                    if ui.link("Kapat").clicked() {
                        self.hata = None;
                    }
                });
            });
    }
}

impl eframe::App for Panel {
    fn ui(&mut self, ui: &mut Ui, _: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        let bos = egui::Frame::new().fill(ZEMIN);
        if self.s.kurulum {
            egui::CentralPanel::default().frame(bos).show(ui, |ui| {
                if let Some(exe) = self.kur.goster(ui, &self.s.exe) {
                    match std::process::Command::new(&exe).current_dir(exe.parent().unwrap_or(Path::new("."))).spawn() {
                        Ok(_) => ctx.send_viewport_cmd(ViewportCommand::Close),
                        Err(h) => self.kur.hata(format!("Kuruldu ama başlatılamadı: {h}. Başlat menüsünden açabilirsin.")),
                    }
                }
            });
            return;
        }
        self.baglanti.gizli(ctx.input(|i| i.viewport().minimized.unwrap_or(false)));
        self.dosyalara_bak();
        if let Some(h) = self.baglanti.hata_al() {
            self.hata = Some(h);
        }
        let durum = self.baglanti.durum();
        let once = self.ayar.clone();

        self.hata_seridi(ui);
        egui::CentralPanel::default().frame(bos).show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            self.ufuk(ui, durum);
            ui.spacing_mut().item_spacing.y = 6.0;
            egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
                egui::Frame::new().inner_margin(Margin { left: 24, right: 24, top: 0, bottom: 28 }).show(ui, |ui| {
                    self.eylemler(ui, durum);
                    self.oneri(ui);
                    zaman::goster(ui, &self.gecmis.gunler, simdi_yerel());
                    self.ayarlar(ui, durum);
                    self.uygulama(ui);
                });
            });
        });

        if self.ayar != once {
            self.degisti = Some(Instant::now());
        }
        match self.degisti {
            Some(d) if d.elapsed() >= KAYIT_GECIKMESI && !ctx.input(|i| i.pointer.any_down()) => {
                if self.ayar == self.kayitli { self.degisti = None } else { self.kaydet() }
            }
            Some(_) => ctx.request_repaint_after(KAYIT_GECIKMESI),
            None => {}
        }
        ctx.request_repaint_after(DOSYA_ARALIGI);
    }

    fn on_exit(&mut self, _: Option<&eframe::glow::Context>) {
        if self.ayar != self.kayitli && !self.s.kurulum {
            self.kaydet();
            // İstek iş parçacığına ulaşmadan süreç bitebilir: burada doğrudan söylenir.
            let _ = ipc::yeniden_yukle();
        }
    }
}

#[cfg(test)]
mod testler {
    #[test]
    fn logo_acilir() {
        let l = super::logo().expect("logo.png");
        assert_eq!((l.width, l.rgba.len()), (l.height, (l.width * l.height * 4) as usize));
    }
}
