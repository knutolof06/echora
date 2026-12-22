//! Kartın içeriği: durumdan görünüme (`Gorunum`, saf) ve görünümden Adaptive Card JSON'una.

use cekirdek::ayar::sureden_oran;
use cekirdek::gecmis::Gun;
use cekirdek::{sure_metni, Ayar};
use serde_json::{json, Value};
use sistem::ipc::{CanliDurum, Engel, IpcHatasi};

use crate::resim;

/// "Uyanık kal" düğmesinin süresi.
pub const UYANIK_DK: u32 = 60;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Boyut {
    Kucuk,
    Orta,
    Buyuk,
}

/// Karttaki düğmeler. `ad` panoya giden ve geri gelen fiildir.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Eylem {
    Karart,
    Uyanik,
    UyanikBitir,
    Panel,
    Baslat,
}

impl Eylem {
    const HEPSI: [Eylem; 5] = [Eylem::Karart, Eylem::Uyanik, Eylem::UyanikBitir, Eylem::Panel, Eylem::Baslat];

    pub fn ad(self) -> &'static str {
        match self {
            Eylem::Karart => "karart",
            Eylem::Uyanik => "uyanik",
            Eylem::UyanikBitir => "uyanik-bitir",
            Eylem::Panel => "panel",
            Eylem::Baslat => "baslat",
        }
    }

    pub fn coz(ad: &str) -> Option<Self> {
        Self::HEPSI.into_iter().find(|e| e.ad() == ad)
    }

    fn yazi(self) -> &'static str {
        match self {
            Eylem::Karart => "Şimdi karart",
            Eylem::Uyanik => "1 sa uyanık kal",
            Eylem::UyanikBitir => "Beklemeyi bitir",
            Eylem::Panel => "Paneli aç",
            Eylem::Baslat => "Echora'yı aç",
        }
    }
}

/// Kartta görünen her şey; değişmediyse kart yeniden gönderilmez.
#[derive(Debug, Clone, PartialEq)]
pub struct Gorunum {
    pub baslik: String,
    pub alt: String,
    /// Güneşin yaydaki yeri; `None`: gece.
    pub gunes: Option<f32>,
    pub eylemler: Vec<Eylem>,
    pub bugun: String,
    /// (gün adı, karanlık saniye), en sonda bugün.
    pub hafta: Vec<(&'static str, u32)>,
}

const GUNLER: [&str; 7] = ["Pzt", "Sal", "Çar", "Per", "Cum", "Cmt", "Paz"];

pub fn gorunum(durum: Result<CanliDurum, IpcHatasi>, ayar: &Ayar, gunler: &[Gun]) -> Gorunum {
    use Eylem::*;
    let gunes = Some(sureden_oran(ayar.bekleme_sn));
    let (baslik, alt, gunes, eylemler) = match durum {
        Ok(CanliDurum::Izliyor { .. }) => {
            (sure_metni(ayar.bekleme_sn.into()), "kıpırdamazsan ekran kararır".into(), gunes, vec![Karart, Uyanik])
        }
        Ok(CanliDurum::Engelli(e)) => {
            let neden = match e {
                Engel::Medya => "medya çalarken kararmaz",
                Engel::Gorusme => "görüşme bitince sayar",
                Engel::TamEkran => "tam ekranda kararmaz",
                Engel::Kilit => "oturum kilitli",
            };
            ("Bekliyor".into(), neden.into(), gunes, vec![Karart, Uyanik])
        }
        Ok(CanliDurum::Sayiyor { .. }) => {
            ("Kararıyor".into(), "vazgeçmek için fareyi oynat".into(), Some(1.0), vec![])
        }
        Ok(CanliDurum::Karanlik) => ("Karanlık".into(), "ekran dinleniyor".into(), None, vec![]),
        Ok(CanliDurum::UyanikKal { kalan_sn }) => {
            // Dakikaya yuvarlanır: kart her saniye yenilenmesin.
            let kalan = sure_metni(u64::from(kalan_sn.div_ceil(60).max(1)) * 60);
            ("Uyanık".into(), format!("{kalan} daha kararmaz"), Some(0.5), vec![Karart, UyanikBitir])
        }
        Ok(CanliDurum::Kapali) => ("Kapalı".into(), "karartma kapalı".into(), None, vec![Panel]),
        Ok(CanliDurum::MonitorYok) => ("Monitör yok".into(), "XG27UCDMG bağlı değil".into(), None, vec![Panel]),
        Err(IpcHatasi::Calismiyor) => ("Uyuyor".into(), "Echora çalışmıyor".into(), None, vec![Baslat]),
        Err(_) => ("Yanıt yok".into(), "Echora yanıt vermedi".into(), None, vec![Panel]),
    };
    let bugun = match gunler.last() {
        Some(g) if g.kez > 0 => format!("Bugün {} dinlendi, {} kez karardı", sure_metni(g.toplam_sn.into()), g.kez),
        _ => "Bugün henüz kararmadı".into(),
    };
    let hafta = gunler
        .iter()
        .map(|g| (GUNLER[cekirdek::gecmis::An { gun: g.gun, sn: 0 }.haftanin_gunu()], g.toplam_sn))
        .collect();
    Gorunum { baslik, alt, gunes, eylemler, bugun, hafta }
}

fn yazi(metin: &str, ek: Value) -> Value {
    // Zemin her temada koyu bir gökyüzüdür: yazı hep açık renk.
    let mut v = json!({ "type": "TextBlock", "text": metin, "color": "light", "spacing": "none" });
    if let (Some(h), Value::Object(e)) = (v.as_object_mut(), ek) {
        h.extend(e);
    }
    v
}

/// Adaptive Card 1.5 şablonu.
pub fn kart(g: &Gorunum, boyut: Boyut) -> String {
    let (boy, ufuk) = match boyut {
        Boyut::Kucuk => (146, 0.86),
        Boyut::Orta => (304, 0.50),
        Boyut::Buyuk => (462, 0.33),
    };
    let mut govde = vec![json!({
        "type": "Container",
        "selectAction": { "type": "Action.Execute", "verb": Eylem::Panel.ad(), "title": Eylem::Panel.yazi() },
        "items": [
            yazi(&g.baslik, json!({ "size": "extraLarge", "weight": "lighter" })),
            yazi(&g.alt, json!({ "size": "small", "wrap": true })),
        ]
    })];
    if boyut != Boyut::Kucuk {
        // Yazıyı ufkun altına iten boşluk.
        govde.push(json!({ "type": "Container", "minHeight": "82px", "spacing": "none", "items": [] }));
        govde.push(yazi(&g.bugun, json!({ "size": "small", "wrap": true })));
    }
    if boyut == Boyut::Buyuk && !g.hafta.is_empty() {
        let sureler: Vec<u32> = g.hafta.iter().map(|&(_, s)| s).collect();
        govde.push(json!({
            "type": "Image", "url": resim::adres(&resim::cubuklar(268, 84, &sureler)), "size": "stretch",
            "spacing": "medium", "altText": "Son yedi günün karanlık süreleri"
        }));
        let gunler: Vec<Value> = g.hafta.iter().map(|&(ad, _)| json!({
            "type": "Column", "width": "stretch", "spacing": "none",
            "items": [yazi(ad, json!({ "size": "small", "horizontalAlignment": "center", "isSubtle": true }))]
        })).collect();
        govde.push(json!({ "type": "ColumnSet", "spacing": "small", "columns": gunler }));
    }
    // Küçük kartta tek düğmelik yer var.
    let en_cok = if boyut == Boyut::Kucuk { 1 } else { 2 };
    let dugmeler: Vec<Value> = g.eylemler.iter().take(en_cok).map(|e| json!({
        "type": "Action.Execute", "title": e.yazi(), "verb": e.ad()
    })).collect();
    if !dugmeler.is_empty() {
        govde.push(json!({ "type": "ActionSet", "spacing": "medium", "actions": dugmeler }));
    }
    json!({
        "type": "AdaptiveCard",
        "$schema": "http://adaptivecards.io/schemas/adaptive-card.json",
        "version": "1.5",
        "backgroundImage": { "url": resim::adres(&resim::gokyuzu(300, boy, ufuk, g.gunes)), "fillMode": "cover" },
        "body": govde
    })
    .to_string()
}

#[cfg(test)]
mod testler {
    use super::*;

    fn gun(gun: i64, kez: u32, toplam_sn: u32) -> Gun {
        Gun { gun, kez, toplam_sn, ..Default::default() }
    }

    #[test]
    fn durumlar_ve_dugmeler() {
        let a = Ayar { bekleme_sn: 300, ..Ayar::default() };
        let g = gorunum(Ok(CanliDurum::Izliyor { bosta_ms: 10 }), &a, &[gun(0, 0, 0)]);
        assert_eq!((g.baslik.as_str(), g.bugun.as_str()), ("5 dk", "Bugün henüz kararmadı"));
        assert_eq!(g.hafta, [("Per", 0)]); // 1970-01-01 perşembe
        // Boşta süre değişince kart değişmez.
        assert_eq!(g, gorunum(Ok(CanliDurum::Izliyor { bosta_ms: 9_000 }), &a, &[gun(0, 0, 0)]));
        let g = gorunum(Ok(CanliDurum::UyanikKal { kalan_sn: 3541 }), &a, &[gun(0, 2, 8520)]);
        assert_eq!((g.alt.as_str(), g.bugun.as_str()), ("1 sa daha kararmaz", "Bugün 2 sa 22 dk dinlendi, 2 kez karardı"));
        assert_eq!(gorunum(Err(IpcHatasi::Calismiyor), &a, &[]).eylemler, [Eylem::Baslat]);
        assert_eq!(gorunum(Ok(CanliDurum::Kapali), &a, &[]).gunes, None);
    }

    #[test]
    fn fiiller_gidis_donus() {
        for e in Eylem::HEPSI {
            assert_eq!(Eylem::coz(e.ad()), Some(e));
        }
        assert_eq!(Eylem::coz("kapat"), None);
    }

    #[test]
    fn kart_gecerli_ve_boyuta_uyar() {
        let hafta: Vec<Gun> = (0..7).map(|i| gun(i, 1, 600 * i as u32)).collect();
        let g = gorunum(Ok(CanliDurum::Izliyor { bosta_ms: 0 }), &Ayar::default(), &hafta);
        let c = |b| serde_json::from_str::<Value>(&kart(&g, b)).unwrap();
        let dugme = |v: &Value| v["body"].as_array().unwrap().last().unwrap()["actions"].as_array().unwrap().len();
        assert_eq!((dugme(&c(Boyut::Kucuk)), dugme(&c(Boyut::Orta)), dugme(&c(Boyut::Buyuk))), (1, 2, 2));
        assert!(kart(&g, Boyut::Buyuk).len() < 300_000);
    }
}
