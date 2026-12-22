//! Karanlık geçmişinin görünümü: bugünün 24 saatlik şeridi ve son yedi gün.

use cekirdek::gecmis::{An, Gun};
use cekirdek::sure_metni;
use eframe::egui::{Align2, CornerRadius, Pos2, Rect, Sense, Stroke, Ui, Vec2};

use crate::renk::*;

const GUNLER: [&str; 7] = ["Pzt", "Sal", "Çar", "Per", "Cum", "Cmt", "Paz"];
const GUN_SN: f32 = 86_400.0;

fn saat(sn: u32) -> String {
    format!("{:02}:{:02}", sn / 3600 % 24, sn / 60 % 60)
}

/// Bugünün özeti: başlık ve alt satır.
pub fn ozet(gunler: &[Gun]) -> (String, String) {
    let [.., dun, bugun] = gunler else { return (String::new(), String::new()) };
    let baslik = match bugun.toplam_sn {
        0 => "Ekran bugün hiç dinlenmedi".to_string(),
        s => format!("Ekran bugün {} dinlendi", sure_metni(u64::from(s))),
    };
    let dun = match dun.toplam_sn {
        0 => "dün hiç dinlenmedi".to_string(),
        s => format!("dün {}", sure_metni(u64::from(s))),
    };
    (baslik, if bugun.kez == 0 { format!("D{}", &dun[1..]) } else { format!("{} kez karardı, {dun}", bugun.kez) })
}

/// `gunler`: son yedi gün, sonuncusu bugün.
pub fn goster(ui: &mut Ui, gunler: &[Gun], simdi: An) {
    let Some(bugun) = gunler.last() else { return };
    let (baslik_m, alt) = ozet(gunler);
    baslik(ui, &baslik_m);
    soluk(ui, alt);
    ui.add_space(8.0);

    // Şerit: iz tüm gün, dolu parçalar karanlık.
    let (r, y) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 40.0), Sense::hover());
    let serit = Rect::from_min_size(r.min, Vec2::new(r.width(), 18.0));
    let x = |sn: f32| serit.left() + serit.width() * sn / GUN_SN;
    let p = ui.painter();
    p.rect_filled(serit, 9.0, YUZEY);
    let isaret = y.hover_pos().filter(|h| h.y <= serit.bottom() + 4.0);
    let mut ipucu = None;
    for &(a, b) in &bugun.donemler {
        let mut d = Rect::from_x_y_ranges(x(a as f32)..=x(b as f32), serit.y_range());
        if d.width() < 3.0 {
            d = Rect::from_center_size(d.center(), Vec2::new(3.0, d.height()));
        }
        let ustunde = isaret.is_some_and(|h| d.expand2(Vec2::new(2.0, 6.0)).contains(h));
        p.rect_filled(d, CornerRadius::same(3), if ustunde { METIN } else { AY });
        if ustunde {
            ipucu = Some(format!("{}–{} · {}", saat(a), saat(b), sure_metni(u64::from(b - a))));
        }
    }
    let sx = x(simdi.sn as f32);
    p.vline(sx, serit.top() - 3.0..=serit.bottom() + 3.0, Stroke::new(2.0, AMBER));
    for (h, hiza) in [(0, Align2::LEFT_TOP), (6, Align2::CENTER_TOP), (12, Align2::CENTER_TOP), (18, Align2::CENTER_TOP), (24, Align2::RIGHT_TOP)] {
        p.text(Pos2::new(x(h as f32 * 3600.0), serit.bottom() + 5.0), hiza, format!("{h:02}"), yazi(11.0), SOLUK);
    }
    if let Some(m) = ipucu {
        y.on_hover_text_at_pointer(m);
    }

    // Son yedi gün.
    ui.add_space(10.0);
    let en_cok = gunler.iter().map(|g| g.toplam_sn).max().unwrap_or(0).max(1) as f32;
    let (r, y) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 92.0), Sense::hover());
    let p = ui.painter();
    let adim = r.width() / gunler.len() as f32;
    let (tavan, taban) = (r.top() + 18.0, r.bottom() - 20.0);
    for (i, g) in gunler.iter().enumerate() {
        let kol = Rect::from_min_size(Pos2::new(r.left() + adim * i as f32, r.top()), Vec2::new(adim, r.height()));
        let cx = kol.center().x;
        let ustunde = y.hover_pos().is_some_and(|h| kol.contains(h));
        let bu = i == gunler.len() - 1;
        let boy = if g.toplam_sn == 0 { 2.0 } else { ((taban - tavan) * g.toplam_sn as f32 / en_cok).max(4.0) };
        let c = Rect::from_x_y_ranges(cx - 13.0..=cx + 13.0, taban - boy..=taban);
        let renk = if g.toplam_sn == 0 { CIZGI } else if bu || ustunde { AY } else { saydam(AY, 0.5) };
        p.rect_filled(c, CornerRadius { nw: 5, ne: 5, sw: 0, se: 0 }, renk);
        let hafta = An { gun: g.gun, sn: 0 }.haftanin_gunu();
        p.text(Pos2::new(cx, taban + 6.0), Align2::CENTER_TOP, GUNLER[hafta], yazi(11.5), if bu { METIN } else { SOLUK });
        if ustunde || bu {
            p.text(Pos2::new(cx, taban - boy - 3.0), Align2::CENTER_BOTTOM, sure_metni(u64::from(g.toplam_sn / 60 * 60)), yazi(11.5), METIN);
        }
    }
    p.hline(r.x_range(), taban, Stroke::new(1.0, CIZGI));
}

#[cfg(test)]
mod testler {
    use super::*;

    #[test]
    fn ozet_metinleri() {
        let g = |kez, toplam_sn| Gun { kez, toplam_sn, ..Default::default() };
        assert_eq!(
            ozet(&[g(3, 4000), g(13, 7500)]),
            ("Ekran bugün 2 sa 5 dk dinlendi".into(), "13 kez karardı, dün 1 sa 6 dk".into())
        );
        assert_eq!(ozet(&[g(0, 0), g(0, 0)]), ("Ekran bugün hiç dinlenmedi".into(), "Dün hiç dinlenmedi".into()));
        assert_eq!(saat(73_449), "20:24");
    }
}
