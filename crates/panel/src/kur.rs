//! Kurulum ekranı: sürüm zip'inden ya da kurulum exe'sinden açılınca gösterilir.

use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver};

use eframe::egui::{self, Margin, RichText, Ui};
use sistem::{kayit, kurulum};

use crate::renk::*;
use crate::ufuk;

pub struct Kur {
    baslat: bool,
    is: Option<Receiver<Result<PathBuf, String>>>,
    hata: Option<String>,
}

/// Dosyalar → kısayollar → başlangıç kaydı → eski ad temizliği. Kısayol ve kayıt hatası kurulumu
/// durdurmaz (uygulama onlarsız da çalışır).
fn kur(kaynak: &Path, hedef: &Path, baslat: bool) -> Result<PathBuf, String> {
    let exe = hedef.join(kurulum::EXE_ADI);
    if !kurulum::calisan_surecler(&exe).is_empty() {
        return Err("Kurulu Echora çalışıyor. Tepsi menüsünden çıkıp yeniden dene.".into());
    }
    kurulum::kaynak_dogrula(kaynak).map_err(|h| format!("Kurulum dosyaları eksik: {h}"))?;
    let mut notlar = kurulum::dosyalari_kur(kaynak, hedef)?.notlar;
    notlar.extend(kurulum::kisayollari_olustur(&exe).err());
    notlar.extend(if baslat { kayit::yaz(&exe) } else { kayit::sil() }.err());
    if kurulum::eski_yanki_var_mi() {
        notlar.extend(kurulum::eski_yanki_temizle().unwrap_or_else(|h| vec![h]));
    }
    for n in notlar {
        sistem::gunluk::yaz(&format!("kurulum: {n}"));
    }
    Ok(exe)
}

impl Kur {
    pub fn new() -> Self {
        Kur { baslat: true, is: None, hata: None }
    }

    pub fn hata(&mut self, h: String) {
        self.hata = Some(h);
    }

    /// Kurulum bittiyse başlatılacak exe'yi döndürür.
    pub fn goster(&mut self, ui: &mut Ui, exe: &Path) -> Option<PathBuf> {
        let mut bitti = None;
        match self.is.as_ref().map(|r| r.try_recv()) {
            Some(Ok(Ok(e))) => bitti = Some(e),
            Some(Ok(Err(h))) => self.hata = Some(h),
            Some(Err(mpsc::TryRecvError::Disconnected)) => self.hata = Some("Kurulum beklenmedik biçimde durdu.".into()),
            _ => {}
        }
        if bitti.is_some() || self.hata.is_some() {
            self.is = None;
        }
        ufuk::goster(ui, &mut 420, 10, None, false, Some(("Echora", "Sen yokken ekranını dinlendirir")));
        egui::Frame::new().inner_margin(Margin::symmetric(24, 24)).show(ui, |ui| {
            let hedef = kurulum::kurulum_klasoru();
            ui.label("Belirlediğin süre boyunca kıpırdamazsan ekran yavaşça kararır ve gerçekten kapanır. Fareyi oynatınca geri gelir.");
            ui.add_space(4.0);
            soluk(ui, "ASUS ROG Strix OLED XG27UCDMG ile çalışır. Yönetici izni istemez.");
            ui.add_space(14.0);
            satir(ui, &mut self.baslat, "Windows ile başlat", "Oturum açınca tepside hazır olur");
            ui.add_space(14.0);
            let suruyor = self.is.is_some();
            if dugme(ui, if suruyor { "Kuruluyor" } else { "Kur ve başlat" }, true, !suruyor && hedef.is_some()).clicked() {
                self.hata = None;
                let (tx, rx) = mpsc::channel();
                let (kaynak, hedef) = (exe.parent().unwrap_or(Path::new(".")).to_path_buf(), hedef.clone().unwrap_or_default());
                let (baslat, ctx) = (self.baslat, ui.ctx().clone());
                self.is = Some(rx);
                std::thread::spawn(move || {
                    let _ = tx.send(kur(&kaynak, &hedef, baslat));
                    ctx.request_repaint();
                });
            }
            ui.add_space(8.0);
            if let Some(h) = &self.hata {
                ui.label(RichText::new(h).color(MERCAN));
            } else if let Some(h) = &hedef {
                soluk(ui, format!("Kurulacağı yer: {}", h.display()));
            }
        });
        bitti
    }
}
