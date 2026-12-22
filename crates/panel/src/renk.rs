//! Panelin renkleri ve ortak küçük parçaları. Tek tema: gece. Renkler gökyüzünden gelir.

use eframe::egui::{self, Color32, FontFamily, FontId, Pos2, Rect, Response, RichText, Sense, Stroke, Ui, Vec2};

pub const ZEMIN: Color32 = Color32::from_rgb(11, 12, 26);
pub const YUZEY: Color32 = Color32::from_rgb(24, 26, 48);
pub const CIZGI: Color32 = Color32::from_rgb(38, 41, 70);
pub const METIN: Color32 = Color32::from_rgb(240, 236, 232);
pub const SOLUK: Color32 = Color32::from_rgb(158, 160, 190);
pub const AMBER: Color32 = Color32::from_rgb(255, 196, 92);
pub const MERCAN: Color32 = Color32::from_rgb(246, 112, 92);
pub const AY: Color32 = Color32::from_rgb(140, 146, 255);

pub fn karistir(a: Color32, b: Color32, t: f32) -> Color32 {
    let t = t.clamp(0.0, 1.0);
    let k = |x: u8, y: u8| (f32::from(x) + (f32::from(y) - f32::from(x)) * t).round() as u8;
    Color32::from_rgba_unmultiplied(k(a.r(), b.r()), k(a.g(), b.g()), k(a.b(), b.b()), 255)
}

pub fn saydam(c: Color32, a: f32) -> Color32 {
    c.gamma_multiply(a.clamp(0.0, 1.0))
}

pub fn kalin(boyut: f32) -> FontId {
    FontId::new(boyut, FontFamily::Name("kalin".into()))
}

pub fn ince(boyut: f32) -> FontId {
    FontId::new(boyut, FontFamily::Name("ince".into()))
}

pub fn yazi(boyut: f32) -> FontId {
    FontId::new(boyut, FontFamily::Proportional)
}

/// Segoe UI (metin), Semibold (başlık), Semilight (büyük sayılar); bulunamazsa egui yazı tipi.
pub fn gorunumu_kur(ctx: &egui::Context) {
    let mut t = egui::FontDefinitions::default();
    let klasor = std::env::var_os("WINDIR").map(std::path::PathBuf::from).unwrap_or_else(|| "C:\\Windows".into());
    let govde = t.families.get(&FontFamily::Proportional).cloned().unwrap_or_default();
    for (dosya, ad, aile) in [
        ("segoeui.ttf", "segoe", FontFamily::Proportional),
        ("seguisb.ttf", "segoe-kalin", FontFamily::Name("kalin".into())),
        ("segoeuisl.ttf", "segoe-ince", FontFamily::Name("ince".into())),
    ] {
        let mut liste = govde.clone();
        if let Ok(veri) = std::fs::read(klasor.join("Fonts").join(dosya)) {
            t.font_data.insert(ad.into(), std::sync::Arc::new(egui::FontData::from_owned(veri)));
            liste.insert(0, ad.into());
        }
        t.families.insert(aile, liste);
    }
    ctx.set_fonts(t);
    ctx.set_theme(egui::Theme::Dark);
    ctx.all_styles_mut(|s| {
        use egui::TextStyle::*;
        for (stil, boyut) in [(Body, 14.0), (Button, 14.0), (Small, 12.0), (Heading, 17.0)] {
            s.text_styles.insert(stil, yazi(boyut));
        }
        s.spacing.item_spacing = Vec2::new(8.0, 6.0);
        s.spacing.scroll.floating = true;
        let v = &mut s.visuals;
        v.panel_fill = ZEMIN;
        v.window_fill = YUZEY;
        v.window_stroke = Stroke::new(1.0, CIZGI);
        v.override_text_color = Some(METIN);
        v.hyperlink_color = AMBER;
        v.selection.bg_fill = AMBER;
        v.selection.stroke.color = Color32::from_rgb(38, 18, 20);
        v.widgets.inactive.weak_bg_fill = Color32::TRANSPARENT;
        v.widgets.hovered.weak_bg_fill = CIZGI;
        v.widgets.active.weak_bg_fill = CIZGI;
    });
}

/// Hap biçimli düğme. `ana`: tek vurgulu eylem.
pub fn dugme(ui: &mut Ui, metin: &str, ana: bool, etkin: bool) -> Response {
    let (yazi_rengi, dolgu) = if ana { (Color32::from_rgb(38, 18, 20), AMBER) } else { (METIN, YUZEY) };
    let d = egui::Button::new(RichText::new(metin).font(kalin(14.0)).color(yazi_rengi))
        .fill(dolgu)
        .corner_radius(20)
        .stroke(Stroke::NONE)
        .min_size(Vec2::new(0.0, 38.0));
    let y = ui
        .scope(|ui| {
            ui.spacing_mut().button_padding = Vec2::new(18.0, 6.0);
            ui.add_enabled(etkin, d)
        })
        .inner;
    if y.has_focus() {
        ui.painter().rect_stroke(y.rect.expand(3.0), 23.0, Stroke::new(1.5, METIN), egui::StrokeKind::Outside);
    }
    odakta_goster(y)
}

pub fn baslik(ui: &mut Ui, metin: &str) {
    ui.add_space(24.0);
    ui.label(RichText::new(metin).font(kalin(16.0)));
    ui.add_space(2.0);
}

pub fn soluk(ui: &mut Ui, metin: impl Into<String>) {
    ui.label(RichText::new(metin).color(SOLUK).size(13.0));
}

fn anahtar_ciz(ui: &Ui, r: Rect, acik: f32, odak: bool) {
    let p = ui.painter();
    p.rect_filled(r, r.height() / 2.0, karistir(CIZGI, AMBER, acik));
    if odak {
        p.rect_stroke(r.expand(3.0), r.height() / 2.0 + 3.0, Stroke::new(1.5, METIN), egui::StrokeKind::Outside);
    }
    let y = r.height() / 2.0;
    let x = egui::lerp(r.left() + y..=r.right() - y, acik);
    p.circle_filled(Pos2::new(x, r.center().y), y - 3.0, karistir(SOLUK, Color32::from_rgb(38, 18, 20), acik));
}

/// Klavyeyle odaklanan parça görünür alana kaydırılır.
fn odakta_goster(y: Response) -> Response {
    if y.gained_focus() {
        y.scroll_to_me(Some(egui::Align::Center));
    }
    y.on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// Yalnız anahtar (kahraman alanındaki ana anahtar).
pub fn anahtar(ui: &mut Ui, r: Rect, deger: &mut bool, ad: &str) -> Response {
    let mut y = ui.interact(r, ui.scope_id().with(ad), Sense::click());
    if y.clicked() {
        *deger = !*deger;
        y.mark_changed();
    }
    y.widget_info(|| egui::WidgetInfo::selected(egui::Role::CheckBox, true, *deger, ad));
    let t = ui.ctx().animate_bool(y.id, *deger);
    anahtar_ciz(ui, r, t, y.has_focus());
    y.on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// Tüm satırı tıklanabilir anahtar satırı.
pub fn satir(ui: &mut Ui, deger: &mut bool, ad: &str, aciklama: &str) -> Response {
    let gen = ui.available_width();
    let metin_gen = gen - 60.0;
    let a = ui.painter().layout(ad.into(), yazi(14.5), METIN, metin_gen);
    let b = ui.painter().layout(aciklama.into(), yazi(12.5), SOLUK, metin_gen);
    let yuk = a.size().y + b.size().y + 18.0;
    let (r, mut y) = ui.allocate_exact_size(Vec2::new(gen, yuk), Sense::click());
    if y.clicked() {
        *deger = !*deger;
        y.mark_changed();
    }
    y.widget_info(|| egui::WidgetInfo::selected(egui::Role::CheckBox, true, *deger, ad));
    if y.hovered() {
        ui.painter().rect_filled(r.expand2(Vec2::new(10.0, 0.0)), 10.0, saydam(YUZEY, 0.6));
    }
    let bas = r.min + Vec2::new(0.0, 8.0);
    let ay = a.size().y;
    ui.painter().galley(bas, a, METIN);
    ui.painter().galley(bas + Vec2::new(0.0, ay + 1.0), b, SOLUK);
    let s = Rect::from_center_size(Pos2::new(r.right() - 21.0, r.center().y), Vec2::new(42.0, 24.0));
    let t = ui.ctx().animate_bool(y.id, *deger);
    anahtar_ciz(ui, s, t, y.has_focus());
    odakta_goster(y)
}

/// Tam sayı kaydırıcı; odaktayken sağ/sol ok bir artırır/azaltır.
pub fn kaydirici(ui: &mut Ui, gen: f32, deger: &mut u32, aralik: std::ops::RangeInclusive<u32>, ad: &str) -> Response {
    let (r, mut y) = ui.allocate_exact_size(Vec2::new(gen, 28.0), Sense::click_and_drag());
    let (alt, ust) = (*aralik.start(), *aralik.end());
    let x = r.left() + 9.0..=r.right() - 9.0;
    let once = *deger;
    if let Some(p) = y.interact_pointer_pos() {
        *deger = egui::remap_clamp(p.x, x.clone(), alt as f32..=ust as f32).round() as u32;
    }
    if y.has_focus() {
        let f = egui::EventFilter { horizontal_arrows: true, ..Default::default() };
        ui.memory_mut(|m| m.set_focus_lock_filter(y.id, f));
        let adim = ui.input(|i| i64::from(i.key_pressed(egui::Key::ArrowRight)) - i64::from(i.key_pressed(egui::Key::ArrowLeft)));
        *deger = (i64::from(*deger) + adim).clamp(alt.into(), ust.into()) as u32;
    }
    if *deger != once {
        y.mark_changed();
    }
    y.widget_info(|| egui::WidgetInfo::slider(true, f64::from(*deger), ad));
    let p = ui.painter();
    let c = Pos2::new(egui::remap_clamp(*deger as f32, alt as f32..=ust as f32, x.clone()), r.center().y);
    let ray = |a: f32, b: f32| Rect::from_min_max(Pos2::new(a, c.y - 2.5), Pos2::new(b, c.y + 2.5));
    p.rect_filled(ray(*x.start(), *x.end()), 2.5, CIZGI);
    p.rect_filled(ray(*x.start(), c.x), 2.5, AMBER);
    if y.has_focus() {
        p.circle_stroke(c, 12.0, Stroke::new(1.5, METIN));
    }
    p.circle_filled(c, if y.hovered() || y.dragged() { 9.0 } else { 8.0 }, METIN);
    odakta_goster(y)
}
