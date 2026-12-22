//! Karanlık geçmişi: ekranın ne zaman, ne kadar karanlık kaldığı ve iptal edilen geri sayımlar.
//!
//! `%LOCALAPPDATA%\Echora\gecmis.csv`, satır başına bir olay (yalnız sona eklenir):
//! `k,2026-12-22 20:14:09,2723` karanlık başlangıcı ve süresi (sn);
//! `i,2026-12-22 20:06:39,6004` iptal edilen geri sayımın başlangıcı ve iptale dek geçen süre (ms).
//! Saatler yereldir. Dosya bu bilgisayardan çıkmaz.

/// Yerel takvim anı.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct An {
    /// 1970-01-01'den beri gün.
    pub gun: i64,
    /// Gün içi saniye (0..86400).
    pub sn: u32,
}

const GUN_SN: i64 = 86_400;

impl An {
    pub fn yeni(yil: i64, ay: u32, gun: u32, sa: u32, dk: u32, sn: u32) -> Self {
        // Howard Hinnant, days_from_civil.
        let y = if ay <= 2 { yil - 1 } else { yil };
        let cag = y.div_euclid(400);
        let yoe = y.rem_euclid(400);
        let ayk = (i64::from(ay) + 9) % 12;
        let doy = (153 * ayk + 2) / 5 + i64::from(gun) - 1;
        let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
        An { gun: cag * 146_097 + doe - 719_468, sn: sa * 3600 + dk * 60 + sn }
    }

    /// (yıl, ay, gün)
    pub fn tarih(self) -> (i64, u32, u32) {
        let z = self.gun + 719_468;
        let cag = z.div_euclid(146_097);
        let doe = z.rem_euclid(146_097);
        let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
        let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
        let ayk = (5 * doy + 2) / 153;
        let gun = (doy - (153 * ayk + 2) / 5 + 1) as u32;
        let ay = if ayk < 10 { ayk + 3 } else { ayk - 9 } as u32;
        (yoe + cag * 400 + i64::from(ay <= 2), ay, gun)
    }

    /// Pazartesi = 0.
    pub fn haftanin_gunu(self) -> usize {
        (self.gun + 3).rem_euclid(7) as usize
    }

    fn mutlak(self) -> i64 {
        self.gun * GUN_SN + i64::from(self.sn)
    }

    /// `YYYY-MM-DD HH:MM:SS` (fazlası yok sayılır).
    pub fn coz(s: &str) -> Option<Self> {
        let b = s.as_bytes();
        if b.len() < 19 || [4, 7].iter().any(|&i| b[i] != b'-') || b[10] != b' ' || [13, 16].iter().any(|&i| b[i] != b':') {
            return None;
        }
        let n = |a: usize, z: usize| s.get(a..z)?.parse::<u32>().ok();
        let (ay, gun, sa, dk, sn) = (n(5, 7)?, n(8, 10)?, n(11, 13)?, n(14, 16)?, n(17, 19)?);
        ((1..=12).contains(&ay) && (1..=31).contains(&gun) && sa < 24 && dk < 60 && sn < 60)
            .then(|| An::yeni(n(0, 4).unwrap_or(1970).into(), ay, gun, sa, dk, sn))
    }
}

impl std::fmt::Display for An {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let (y, a, g) = self.tarih();
        write!(f, "{y:04}-{a:02}-{g:02} {:02}:{:02}:{:02}", self.sn / 3600, self.sn / 60 % 60, self.sn % 60)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Olay {
    Karanlik { an: An, sure_sn: u32 },
    Iptal { an: An, gecen_ms: u32 },
}

impl Olay {
    pub fn satir(&self) -> String {
        match self {
            Olay::Karanlik { an, sure_sn } => format!("k,{an},{sure_sn}\n"),
            Olay::Iptal { an, gecen_ms } => format!("i,{an},{gecen_ms}\n"),
        }
    }
}

/// Bozuk satırlar atlanır.
pub fn coz(metin: &str) -> Vec<Olay> {
    metin
        .lines()
        .filter_map(|s| {
            let mut p = s.splitn(3, ',');
            let (tur, an, deger) = (p.next()?, An::coz(p.next()?)?, p.next()?.trim().parse().ok()?);
            match tur {
                "k" => Some(Olay::Karanlik { an, sure_sn: deger }),
                "i" => Some(Olay::Iptal { an, gecen_ms: deger }),
                _ => None,
            }
        })
        .collect()
}

/// 0.3'ün günlüğünden geçmiş çıkarır (ilk açılışta bir kez).
pub fn eski_gunlukten(metin: &str) -> Vec<Olay> {
    let ms = |s: &str| -> i64 { s.get(20..23).and_then(|m| m.parse().ok()).unwrap_or(0) };
    let mut olaylar = Vec::new();
    let mut sayac: Option<(An, i64)> = None;
    let mut iptal: Option<Olay> = None;
    let mut kapali: Option<An> = None;
    for s in metin.lines() {
        let Some(an) = An::coz(s) else { continue };
        let Some(m) = s.get(24..) else { continue };
        // "Gizlendi"den hemen sonra "kapatılıyor" gelirse sayaç iptal edilmemiş, bitmiştir.
        if m.starts_with("yakınlık: ekran kapatılıyor") {
            iptal = None;
        } else if let Some(i) = iptal.take() {
            olaylar.push(i);
        }
        if m.starts_with("yakınlık: sayaç başladı") {
            sayac = Some((an, ms(s)));
        } else if m.starts_with("yakınlık: sayaç gizlendi") {
            if let Some((bas, bms)) = sayac.take() {
                let gecen = (an.mutlak() - bas.mutlak()) * 1000 + ms(s) - bms;
                iptal = Some(Olay::Iptal { an: bas, gecen_ms: gecen.clamp(0, 600_000) as u32 });
            }
        } else if m.starts_with("yakınlık: monitör kapatıldı") {
            kapali = Some(an);
        } else if m.starts_with("yakınlık: ekran açılıyor") {
            if let Some(bas) = kapali.take() {
                let sure = an.mutlak() - bas.mutlak();
                if (1..=7 * GUN_SN).contains(&sure) {
                    olaylar.push(Olay::Karanlik { an: bas, sure_sn: sure as u32 });
                }
            }
        }
    }
    olaylar.extend(iptal);
    olaylar
}

/// Bir günün karanlığı. Gece yarısını aşan dönem iki güne bölünür; `kez` başladığı güne sayılır.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Gun {
    pub gun: i64,
    pub kez: u32,
    pub toplam_sn: u32,
    /// Karanlık dönemler: gün içi (başlangıç, bitiş) saniyeleri.
    pub donemler: Vec<(u32, u32)>,
}

/// `bugun` dahil son `adet` gün, eskiden yeniye.
pub fn gunler(olaylar: &[Olay], bugun: i64, adet: usize) -> Vec<Gun> {
    let ilk = bugun - adet as i64 + 1;
    let mut l: Vec<Gun> = (0..adet as i64).map(|i| Gun { gun: ilk + i, ..Default::default() }).collect();
    for o in olaylar {
        let Olay::Karanlik { an, sure_sn } = o else { continue };
        if let Some(g) = usize::try_from(an.gun - ilk).ok().and_then(|i| l.get_mut(i)) {
            g.kez += 1;
        }
        let (mut bas, son) = (an.mutlak(), an.mutlak() + i64::from(*sure_sn));
        while bas < son {
            let gun = bas.div_euclid(GUN_SN);
            let bit = son.min((gun + 1) * GUN_SN);
            if let Some(g) = usize::try_from(gun - ilk).ok().and_then(|i| l.get_mut(i)) {
                g.toplam_sn += (bit - bas) as u32;
                g.donemler.push(((bas - gun * GUN_SN) as u32, (bit - gun * GUN_SN) as u32));
            }
            bas = bit;
        }
    }
    l
}

/// Süre önerisi: son hafta geri sayımların önemli bir kısmı iptal edildiyse, iptallerin ~%80'ini hiç
/// başlatmayacak bir sonraki durak.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Oneri {
    /// İptal edilen geri sayımların oranı (%).
    pub iptal_yuzde: u32,
    pub bekleme_sn: u32,
}

/// Bundan kısa "iptal"ler 0.3'ün yanıp sönme hatasıdır, kullanıcı değildir.
const GERCEK_IPTAL_MS: u32 = 2_000;
const EN_AZ_IPTAL: usize = 10;
const EN_AZ_YUZDE: u32 = 20;

pub fn oneri(olaylar: &[Olay], bugun: i64, bekleme_sn: u32) -> Option<Oneri> {
    let son_hafta = |an: &An| (bugun - 6..=bugun).contains(&an.gun);
    let mut iptaller: Vec<u32> = Vec::new();
    let mut kapanis = 0usize;
    for o in olaylar {
        match o {
            Olay::Iptal { an, gecen_ms } if son_hafta(an) && *gecen_ms >= GERCEK_IPTAL_MS => iptaller.push(*gecen_ms),
            Olay::Karanlik { an, .. } if son_hafta(an) => kapanis += 1,
            _ => {}
        }
    }
    if iptaller.len() < EN_AZ_IPTAL {
        return None;
    }
    let yuzde = (iptaller.len() * 100 / (iptaller.len() + kapanis)) as u32;
    if yuzde < EN_AZ_YUZDE {
        return None;
    }
    iptaller.sort_unstable();
    let p80 = iptaller[(iptaller.len() * 8 / 10).min(iptaller.len() - 1)].div_ceil(1000);
    let hedef = bekleme_sn + p80;
    let yeni = crate::ayar::ADIMLAR.into_iter().find(|&a| a >= hedef && a > bekleme_sn)?;
    Some(Oneri { iptal_yuzde: yuzde, bekleme_sn: yeni })
}

#[cfg(test)]
mod testler {
    use super::*;

    fn an(s: &str) -> An {
        An::coz(s).unwrap()
    }

    #[test]
    fn takvim() {
        assert_eq!(An::yeni(1970, 1, 1, 0, 0, 0), An { gun: 0, sn: 0 });
        for s in ["2026-12-22 20:14:09", "2024-02-29 00:00:00", "2000-03-01 23:59:59", "1999-12-31 12:00:01"] {
            assert_eq!(an(s).to_string(), s);
        }
        // 2026-12-22 Salı.
        assert_eq!(an("2026-12-22 00:00:00").haftanin_gunu(), 1);
        assert_eq!(an("2026-03-01 00:00:00").gun - an("2026-02-28 00:00:00").gun, 1);
        for s in ["", "2026-13-01 00:00:00", "2026-12-22T20:14:09", "2026-12-22 24:00:00", "çöp çöp çöp çöp çöp"] {
            assert_eq!(An::coz(s), None, "{s}");
        }
    }

    #[test]
    fn satir_gidis_donus_ve_bozuk_satir() {
        let l = vec![
            Olay::Karanlik { an: an("2026-12-22 20:14:09"), sure_sn: 2723 },
            Olay::Iptal { an: an("2026-12-22 20:06:39"), gecen_ms: 6004 },
        ];
        let m: String = l.iter().map(Olay::satir).collect();
        assert_eq!(coz(&format!("bozuk\nk,2026,1\n{m}x,2026-12-22 20:06:39,1\nk,2026-12-22 20:06:39,\n")), l);
    }

    #[test]
    fn eski_gunluk_okunur() {
        let g = "\
2026-12-22 20:05:18.973 yakınlık: sayaç başladı (10 sn)
2026-12-22 20:05:18.991 yakınlık: sayaç gizlendi
2026-12-22 20:06:39.194 yakınlık: sayaç başladı (10 sn)
2026-12-22 20:06:45.198 yakınlık: sayaç gizlendi
2026-12-22 20:11:48.076 yakınlık: sayaç başladı (10 sn)
2026-12-22 20:11:57.962 yakınlık: sayaç gizlendi
2026-12-22 20:11:57.962 yakınlık: ekran kapatılıyor
2026-12-22 20:11:57.965 yakınlık: 0 medya oturumu duraklatıldı
2026-12-22 20:11:58.556 yakınlık: monitör kapatıldı
2026-12-22 20:12:59.304 yakınlık: ekran açılıyor
bozuk satır
2026-12-22 20:13:59.447 yakınlık: monitör kapatıldı
";
        assert_eq!(
            eski_gunlukten(g),
            vec![
                Olay::Iptal { an: an("2026-12-22 20:05:18"), gecen_ms: 18 },
                Olay::Iptal { an: an("2026-12-22 20:06:39"), gecen_ms: 6004 },
                Olay::Karanlik { an: an("2026-12-22 20:11:58"), sure_sn: 61 },
            ]
        );
    }

    #[test]
    fn gece_yarisi_bolunur() {
        let o = [
            Olay::Karanlik { an: an("2026-12-21 23:50:00"), sure_sn: 1800 },
            Olay::Karanlik { an: an("2026-12-22 10:00:00"), sure_sn: 60 },
            Olay::Karanlik { an: an("2026-12-01 10:00:00"), sure_sn: 60 },
            Olay::Iptal { an: an("2026-12-22 11:00:00"), gecen_ms: 5000 },
        ];
        let g = gunler(&o, an("2026-12-22 12:00:00").gun, 2);
        assert_eq!((g[0].kez, g[0].toplam_sn, &g[0].donemler[..]), (1, 600, &[(85_800, 86_400)][..]));
        assert_eq!((g[1].kez, g[1].toplam_sn, &g[1].donemler[..]), (1, 1260, &[(0, 1200), (36_000, 36_060)][..]));
    }

    #[test]
    fn oneri_yalniz_gercek_iptaller_coksa() {
        let bugun = an("2026-12-22 12:00:00").gun;
        let iptal = |ms: u32| Olay::Iptal { an: an("2026-12-20 12:00:00"), gecen_ms: ms };
        let karanlik = Olay::Karanlik { an: an("2026-12-20 12:00:00"), sure_sn: 60 };
        let mut o: Vec<Olay> = (0..10).map(|i| iptal(3000 + i * 500)).collect();
        o.extend([karanlik; 10]);
        assert_eq!(oneri(&o, bugun, 60), Some(Oneri { iptal_yuzde: 50, bekleme_sn: 75 }));
        // En uzun durakta öneri yok; yanıp sönmeler ve eski haftalar sayılmaz; az iptal öneri doğurmaz.
        assert_eq!(oneri(&o, bugun, 3600), None);
        assert_eq!(oneri(&vec![iptal(18); 50], bugun, 60), None);
        assert_eq!(oneri(&o, bugun + 30, 60), None);
        o.extend([karanlik; 60]);
        assert_eq!(oneri(&o, bugun, 60), None);
    }
}
