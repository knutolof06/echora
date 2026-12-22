//! Kartları JSON olarak verilen klasöre yazar (geliştirme: tarayıcıda önizleme için).
use cekirdek::gecmis::Gun;
use pencere_ogesi::kart::{gorunum, kart, Boyut};
use sistem::ipc::{CanliDurum, Engel, IpcHatasi};

fn main() {
    let k = std::path::PathBuf::from(std::env::args().nth(1).expect("klasör"));
    let sureler = [5820, 9900, 4260, 9000, 7560, 7680, 8520];
    let gunler: Vec<Gun> = (0..7).map(|i| Gun { gun: 20_803 + i as i64, kez: 4, toplam_sn: sureler[i], ..Default::default() }).collect();
    let ayar = cekirdek::Ayar { bekleme_sn: 300, ..Default::default() };
    for (ad, d) in [
        ("izliyor", Ok(CanliDurum::Izliyor { bosta_ms: 0 })),
        ("medya", Ok(CanliDurum::Engelli(Engel::Medya))),
        ("uyanik", Ok(CanliDurum::UyanikKal { kalan_sn: 3000 })),
        ("kapali", Err(IpcHatasi::Calismiyor)),
    ] {
        for (b, boyut) in [("kucuk", Boyut::Kucuk), ("orta", Boyut::Orta), ("buyuk", Boyut::Buyuk)] {
            let j = kart(&gorunum(d.clone(), &ayar, &gunler), boyut);
            println!("{ad}-{b}: {} KB", j.len() / 1024);
            std::fs::write(k.join(format!("{ad}-{b}.json")), j).unwrap();
        }
    }
}
