//! Ufuk: panelin üstündeki sahne ve aynı zamanda süre ayarı.
//!
//! Güneş, yay üzerinde sürüklenir; konumu karartma süresidir (solda 30 sn, sağda 1 sa). Hareketsiz
//! kaldıkça bir ışık yayın solundan güneşe doğru ilerler ve gökyüzü kararır; ışık güneşe varınca geri
//! sayım başlar.

use std::f32::consts::PI;

use cekirdek::ayar::{orandan_sure, sureden_oran, ADIMLAR};
use cekirdek::sure_metni;
use eframe::egui::{self, Align2, Color32, CornerRadius, Key, Mesh, Painter, Pos2, Rect, Sense, Shape, Stroke, Ui, Vec2};
use sistem::ipc::{CanliDurum, Engel};

use crate::renk::*;

pub const YUKSEKLIK: f32 = 344.0;

const GUNDUZ: [Color32; 4] = [
    Color32::from_rgb(30, 27, 78),
    Color32::from_rgb(104, 55, 120),
    Color32::from_rgb(222, 98, 104),
    Color32::from_rgb(255, 178, 108),
];
const GECE: [Color32; 4] = [
    Color32::from_rgb(6, 7, 18),
    Color32::from_rgb(11, 13, 34),
    Color32::from_rgb(19, 22, 52),
    Color32::from_rgb(34, 38, 84),
];

/// Yay geometrisi (saf).
#[derive(Clone, Copy)]
pub struct Yay {
    merkez: Pos2,
    rx: f32,
    ry: f32,
}

impl Yay {
    fn nokta(&self, t: f32) -> Pos2 {
        let a = PI * (1.0 - t);
        self.merkez + Vec2::new(self.rx * a.cos(), -self.ry * a.sin())
    }

    /// İşaretçinin yaydaki izdüşümü (0..1). Ufkun altı en yakın uca gider.
    fn oran(&self, p: Pos2) -> f32 {
        let d = p - self.merkez;
        let y = (-d.y / self.ry).max(0.0);
        (1.0 - y.atan2(d.x / self.rx) / PI).clamp(0.0, 1.0)
    }
}

/// Gökyüzünün karanlığı (0 gündüz, 1 gece) ve ışığın güneşe yolculuğu (0..1).
pub fn sahne(d: Option<CanliDurum>, bekleme_sn: u32, sayac_sn: u32) -> (f32, f32) {
    match d {
        Some(CanliDurum::Izliyor { bosta_ms }) => {
            let t = (bosta_ms as f32 / (bekleme_sn as f32 * 1000.0)).clamp(0.0, 1.0);
            (0.10 + 0.45 * t, t)
        }
        Some(CanliDurum::Sayiyor { kalan_ms }) => {
            let k = (kalan_ms as f32 / (sayac_sn as f32 * 1000.0)).clamp(0.0, 1.0);
            (0.95 - 0.40 * k, 1.0)
        }
        Some(CanliDurum::Karanlik) => (1.0, 1.0),
        Some(CanliDurum::UyanikKal { .. } | CanliDurum::Engelli(_)) => (0.0, 0.0),
        Some(CanliDurum::Kapali | CanliDurum::MonitorYok) | None => (0.88, 0.0),
    }
}

/// Denizin üstündeki durum satırı.
pub fn durum_metni(d: Option<CanliDurum>, bekleme_sn: u32) -> String {
    match d {
        None => "Echora çalışmıyor".into(),
        Some(CanliDurum::Kapali) => "Karartma kapalı".into(),
        Some(CanliDurum::MonitorYok) => "XG27UCDMG bağlı değil".into(),
        Some(CanliDurum::Izliyor { bosta_ms }) => {
            let gecen = u64::from(bosta_ms / 1000);
            let kalan = u64::from(bekleme_sn).saturating_sub(gecen);
            if gecen < 3 {
                "Buradasın".into()
            } else {
                format!("{} kıpırdamadın, {} sonra kararır", sure_metni(gecen), sure_metni(kalan))
            }
        }
        Some(CanliDurum::Engelli(e)) => match e {
            Engel::Medya => "Medya çalıyor, bekliyor",
            Engel::Gorusme => "Bir uygulama mikrofonu kullanıyor, bekliyor",
            Engel::TamEkran => "Tam ekran uygulama açık, bekliyor",
            Engel::Kilit => "Oturum kilitli",
        }
        .into(),
        Some(CanliDurum::Sayiyor { kalan_ms }) => format!("{} sn sonra kararıyor", kalan_ms.div_ceil(1000)),
        Some(CanliDurum::Karanlik) => "Ekran dinleniyor".into(),
        Some(CanliDurum::UyanikKal { kalan_sn }) => {
            format!("{} daha uyanık kalacak", sure_metni(u64::from(kalan_sn).div_ceil(60) * 60))
        }
    }
}

/// Yatay renk şeritlerinden dikey degrade.
fn degrade(p: &Painter, r: Rect, renkler: &[Color32]) {
    let mut m = Mesh::default();
    let n = renkler.len() - 1;
    for (i, c) in renkler.iter().enumerate() {
        let y = egui::lerp(r.top()..=r.bottom(), i as f32 / n as f32);
        m.colored_vertex(Pos2::new(r.left(), y), *c);
        m.colored_vertex(Pos2::new(r.right(), y), *c);
        if i > 0 {
            let k = (i as u32) * 2;
            m.add_triangle(k - 2, k - 1, k);
            m.add_triangle(k - 1, k + 1, k);
        }
    }

    p.add(Shape::mesh(m));
}

/// Merkezden dışa sönen parıltı.
fn hale(p: &Painter, c: Pos2, r: f32, renk: Color32) {
    let mut m = Mesh::default();
    m.colored_vertex(c, renk);
    const N: u32 = 48;
    for i in 0..=N {
        let a = i as f32 / N as f32 * 2.0 * PI;
        m.colored_vertex(c + Vec2::new(a.cos(), a.sin()) * r, Color32::TRANSPARENT);
        if i > 0 {
            m.add_triangle(0, i, i + 1);
        }
    }
    p.add(Shape::mesh(m));
}

fn yildizlar(p: &Painter, r: Rect, karanlik: f32) {
    let guc = ((karanlik - 0.45) / 0.55).clamp(0.0, 1.0);
    if guc <= 0.0 {
        return;
    }
    // Sabit, tekrarlanabilir dağılım.
    let mut s = 0x9E37_79B9u32;
    let mut sonraki = || {
        s ^= s << 13;
        s ^= s >> 17;
        s ^= s << 5;
        (s % 10_000) as f32 / 10_000.0
    };
    for _ in 0..70 {
        let (x, y, b) = (sonraki(), sonraki(), sonraki());
        let c = Pos2::new(r.left() + x * r.width(), r.top() + y * y * r.height());
        p.circle_filled(c, 0.5 + b * 0.9, saydam(Color32::WHITE, guc * (0.25 + 0.6 * b)));
    }
}

/// Sahneyi çizer ve süreyi düzenletir. `ayarlanir`: yay sürüklenebilir. Süre değiştiyse `true`.
pub fn goster(
    ui: &mut Ui,
    bekleme_sn: &mut u32,
    sayac_sn: u32,
    durum: Option<CanliDurum>,
    ayarlanir: bool,
    metinler: Option<(&str, &str)>,
) -> bool {
    let (r, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), YUKSEKLIK), Sense::hover());
    let ufuk = r.bottom() - 74.0;
    let yay = Yay { merkez: Pos2::new(r.center().x, ufuk), rx: (r.width() / 2.0 - 44.0).min(240.0), ry: 178.0 };

    // Etkileşim: yayın tamamı tutulabilir; oklar bir durak kaydırır.
    let mut degisti = false;
    let mut etkin = false;
    let id = ui.scope_id().with("yay");
    if ayarlanir {
        let alan = Rect::from_min_max(Pos2::new(yay.merkez.x - yay.rx - 26.0, ufuk - yay.ry - 26.0), Pos2::new(yay.merkez.x + yay.rx + 26.0, ufuk + 14.0));
        let y = ui.interact(alan, id, Sense::click_and_drag());
        y.widget_info(|| egui::WidgetInfo::slider(true, f64::from(*bekleme_sn), "Karartma süresi (saniye)"));
        // Yalnız yayın yakını tutulur; ortadaki sayıya tıklamak süreyi sıçratmasın.
        let yakin = |p: Pos2| p.distance(yay.nokta(yay.oran(p))) < 30.0;
        // Bağlam kilidi yeniden girilebilir değil: okumalar `data_mut`un dışında kalmalı.
        let basili = y.is_pointer_button_down_on();
        if ui.input(|i| i.pointer.primary_pressed()) {
            let t = basili && y.interact_pointer_pos().is_some_and(yakin);
            ui.data_mut(|d| d.insert_temp(id, t));
        }
        let tutuldu = basili && ui.data(|d| d.get_temp::<bool>(id)).unwrap_or(false);
        if tutuldu {
            if let Some(p) = y.interact_pointer_pos() {
                let yeni = orandan_sure(yay.oran(p));
                degisti = yeni != *bekleme_sn;
                *bekleme_sn = yeni;
            }
        }
        if y.has_focus() {
            ui.memory_mut(|m| m.set_focus_lock_filter(id, egui::EventFilter { horizontal_arrows: true, ..Default::default() }));
            let adim = ui.input(|i| i32::from(i.key_pressed(Key::ArrowRight)) - i32::from(i.key_pressed(Key::ArrowLeft)));
            if adim != 0 {
                let i = ADIMLAR.partition_point(|&a| a < *bekleme_sn) as i32 + adim;
                *bekleme_sn = ADIMLAR[i.clamp(0, ADIMLAR.len() as i32 - 1) as usize];
                degisti = true;
            }
        }
        etkin = tutuldu || y.has_focus();
        if tutuldu || y.hover_pos().is_some_and(yakin) {
            ui.ctx().set_cursor_icon(if tutuldu { egui::CursorIcon::Grabbing } else { egui::CursorIcon::Grab });
            etkin = true;
        }
    }

    let ctx = ui.ctx().clone();
    let (hedef_k, hedef_y) = sahne(durum, *bekleme_sn, sayac_sn);
    let karanlik = ctx.animate_value_with_time(id.with("k"), hedef_k, 0.7);
    let yol = ctx.animate_value_with_time(id.with("y"), hedef_y, 0.35);
    let gunes_t = ctx.animate_value_with_time(id.with("g"), sureden_oran(*bekleme_sn), 0.12);

    let p = ui.painter().with_clip_rect(r);
    let gok: Vec<Color32> = (0..4).map(|i| karistir(GUNDUZ[i], GECE[i], karanlik)).collect();
    degrade(&p, Rect::from_min_max(r.min, Pos2::new(r.right(), ufuk)), &gok);
    yildizlar(&p, Rect::from_min_max(r.min, Pos2::new(r.right(), ufuk - 20.0)), karanlik);

    let gunes = yay.nokta(gunes_t);
    let gunes_renk = karistir(AMBER, AY, ((karanlik - 0.55) / 0.45).clamp(0.0, 1.0));
    hale(&p, gunes, 92.0, saydam(gunes_renk, 0.42));

    // Yay, duraklar ve güneşe yaklaşan ışık.
    let cizgi = |a: f32, b: f32| -> Vec<Pos2> { (0..=64).map(|i| yay.nokta(a + (b - a) * i as f32 / 64.0)).collect() };
    p.line(cizgi(0.0, 1.0), Stroke::new(1.5, saydam(Color32::WHITE, 0.24)));
    if etkin {
        for a in ADIMLAR {
            p.circle_filled(yay.nokta(sureden_oran(a)), 2.0, saydam(Color32::WHITE, 0.55));
        }
    }
    if yol > 0.005 {
        let bas = yay.nokta(gunes_t * yol);
        p.line(cizgi(0.0, gunes_t * yol), Stroke::new(2.5, saydam(Color32::WHITE, 0.85)));
        hale(&p, bas, 14.0, saydam(Color32::WHITE, 0.8));
        p.circle_filled(bas, 3.0, Color32::WHITE);
    }
    let gr = ctx.animate_value_with_time(id.with("r"), if etkin { 23.0 } else { 20.0 }, 0.12);
    p.circle_filled(gunes, gr, karistir(gunes_renk, Color32::WHITE, 0.18));

    // Deniz ve güneşin yansıması.
    let deniz = Rect::from_min_max(Pos2::new(r.left(), ufuk), r.max);
    degrade(&p, deniz, &[karistir(gok[2], Color32::from_rgb(20, 16, 46), 0.62), ZEMIN]);
    for i in 0..4 {
        let f = i as f32;
        let (y, g) = (ufuk + 8.0 + 11.0 * f, 34.0 - 7.0 * f);
        let x = gunes.x.clamp(r.left() + g, r.right() - g);
        p.rect_filled(
            Rect::from_center_size(Pos2::new(x, y), Vec2::new(g * 2.0, 2.4)),
            CornerRadius::same(1),
            saydam(gunes_renk, 0.55 - 0.12 * f),
        );
    }
    p.hline(r.x_range(), ufuk, Stroke::new(1.0, saydam(Color32::WHITE, 0.20)));

    // Metin. Büyük değer yayın içinde, açıklaması altında; durum satırı denizde.
    let golge = |p: &Painter, k: Pos2, h: Align2, m: &str, f: egui::FontId, c: Color32| {
        p.text(k + Vec2::new(0.0, 1.0), h, m, f.clone(), saydam(Color32::BLACK, 0.35));
        p.text(k, h, m, f, c);
    };
    let sure = sure_metni(u64::from(*bekleme_sn));
    let (buyuk, kucuk) = metinler.unwrap_or((&sure, "kıpırdamazsan ekran kararır"));
    let orta = Pos2::new(r.center().x, ufuk - 66.0);
    golge(&p, orta, Align2::CENTER_CENTER, buyuk, ince(if buyuk.len() > 11 { 40.0 } else { 54.0 }), Color32::WHITE);
    golge(&p, orta + Vec2::new(0.0, 42.0), Align2::CENTER_CENTER, kucuk, yazi(13.5), saydam(Color32::WHITE, 0.86));
    if ayarlanir {
        for (t, m) in [(0.0, "30 sn"), (1.0, "1 sa")] {
            // Güneş uca yaklaşınca etiket yansımasının altında kalmasın.
            let a = ((gunes_t - t).abs() * 6.0 - 0.6).clamp(0.0, 1.0);
            p.text(yay.nokta(t) + Vec2::new(0.0, 8.0), Align2::CENTER_TOP, m, yazi(11.5), saydam(Color32::WHITE, 0.66 * a));
        }
    }
    if metinler.is_none() {
        p.text(Pos2::new(r.center().x, r.bottom() - 14.0), Align2::CENTER_CENTER, durum_metni(durum, *bekleme_sn), yazi(13.5), METIN);
    }
    degisti
}

#[cfg(test)]
mod testler {
    use super::*;

    fn yay() -> Yay {
        Yay { merkez: Pos2::new(200.0, 300.0), rx: 160.0, ry: 178.0 }
    }

    #[test]
    fn yay_gidis_donus() {
        let y = yay();
        for i in 0..=20 {
            let t = i as f32 / 20.0;
            assert!((y.oran(y.nokta(t)) - t).abs() < 1e-3, "{t}");
        }
        // Yayın dışından ve ufkun altından da en yakın uca.
        assert!((y.oran(y.merkez + (y.nokta(0.3) - y.merkez) * 1.4) - 0.3).abs() < 1e-3);
        assert_eq!(y.oran(Pos2::new(20.0, 340.0)), 0.0);
        assert_eq!(y.oran(Pos2::new(390.0, 340.0)), 1.0);
    }

    #[test]
    fn sahne_hareketsizlikle_kararir() {
        let d = |ms| Some(CanliDurum::Izliyor { bosta_ms: ms });
        let (a, b, c) = (sahne(d(0), 60, 10), sahne(d(30_000), 60, 10), sahne(d(60_000), 60, 10));
        assert!(a.0 < b.0 && b.0 < c.0);
        assert_eq!((a.1, b.1, c.1), (0.0, 0.5, 1.0));
        let s = |ms| sahne(Some(CanliDurum::Sayiyor { kalan_ms: ms }), 60, 10).0;
        assert!((s(10_000) - c.0).abs() < 1e-3, "sayaç gökyüzünü sıçratmaz");
        assert!(s(0) < sahne(Some(CanliDurum::Karanlik), 60, 10).0);
    }

    #[test]
    fn durum_metinleri() {
        let i = |ms| durum_metni(Some(CanliDurum::Izliyor { bosta_ms: ms }), 60);
        assert_eq!(i(900), "Buradasın");
        assert_eq!(i(12_400), "12 sn kıpırdamadın, 48 sn sonra kararır");
        assert_eq!(durum_metni(Some(CanliDurum::Sayiyor { kalan_ms: 9_001 }), 60), "10 sn sonra kararıyor");
        assert_eq!(durum_metni(Some(CanliDurum::UyanikKal { kalan_sn: 1741 }), 60), "30 dk daha uyanık kalacak");
        assert_eq!(durum_metni(None, 60), "Echora çalışmıyor");
    }

    /// Olayları kare kare verip sahneyi işletir; sonuçtaki süreyi döndürür.
    fn isle(bas: u32, olaylar: Vec<Vec<egui::Event>>) -> u32 {
        let ctx = egui::Context::default();
        crate::renk::gorunumu_kur(&ctx);
        let mut sn = bas;
        let mut t = 0.0;
        // İlk iki kare yerleşim içindir (egui etkileşimi bir önceki karenin alanlarıyla eşler).
        for e in [vec![], vec![]].into_iter().chain(olaylar) {
            t += 0.05;
            let g = egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(480.0, 700.0))),
                time: Some(t),
                events: e,
                focused: true,
                ..Default::default()
            };
            let mut cikti = ctx.run_ui(g, |ui| {
                egui::CentralPanel::default().frame(egui::Frame::NONE).show(ui, |ui| {
                    goster(ui, &mut sn, 10, None, true, None);
                });
            });
            cikti.textures_delta.clear();
        }
        sn
    }

    fn ekrandaki_yay() -> Yay {
        Yay { merkez: Pos2::new(240.0, YUKSEKLIK - 74.0), rx: 196.0, ry: 178.0 }
    }

    fn dugme(p: Pos2, basili: bool) -> egui::Event {
        egui::Event::PointerButton { pos: p, button: egui::PointerButton::Primary, pressed: basili, modifiers: Default::default() }
    }

    #[test]
    fn gunes_suruklenince_sure_degisir() {
        let y = ekrandaki_yay();
        let (a, b) = (y.nokta(sureden_oran(60)), y.nokta(sureden_oran(600)));
        let mut o = vec![vec![egui::Event::PointerMoved(a)], vec![dugme(a, true)]];
        o.extend((1..=8).map(|i| vec![egui::Event::PointerMoved(y.nokta(egui::lerp(sureden_oran(60)..=sureden_oran(600), i as f32 / 8.0)))]));
        o.push(vec![dugme(b, false)]);
        assert_eq!(isle(60, o), 600);
        // Yayda bir noktaya tıklamak oraya götürür.
        assert_eq!(isle(60, vec![vec![egui::Event::PointerMoved(b)], vec![dugme(b, true)], vec![dugme(b, false)]]), 600);
    }

    #[test]
    fn ortadaki_sayiya_dokunmak_sureyi_degistirmez() {
        let p = Pos2::new(240.0, YUKSEKLIK - 140.0);
        let o = vec![
            vec![egui::Event::PointerMoved(p)],
            vec![dugme(p, true)],
            vec![egui::Event::PointerMoved(p + Vec2::new(60.0, 0.0))],
            vec![dugme(p + Vec2::new(60.0, 0.0), false)],
        ];
        assert_eq!(isle(60, o), 60);
    }

    #[test]
    fn oklar_bir_durak_kaydirir() {
        let tus = |k| egui::Event::Key { key: k, physical_key: None, pressed: true, repeat: false, modifiers: Default::default() };
        let o = vec![vec![tus(Key::Tab)], vec![], vec![tus(Key::ArrowRight)], vec![tus(Key::ArrowRight)], vec![tus(Key::ArrowLeft)]];
        assert_eq!(isle(60, o), 75);
    }
}
