//! Ayar dosyasının okunması ve yazılması; arka plan ve panel aynı yolu kullanır.

use std::io::ErrorKind;
use std::path::Path;

use cekirdek::{ayar, Ayar};

use crate::dosya::atomik_yaz;
use crate::gunluk;

fn oku(yol: &Path) -> Result<Option<Ayar>, String> {
    match std::fs::read(yol) {
        Ok(b) => {
            let m = String::from_utf8(b).map_err(|_| "metin UTF-8 değil".to_string())?;
            Ayar::coz(&m).map(Some)
        }
        Err(h) if h.kind() == ErrorKind::NotFound => Ok(None),
        Err(h) => Err(h.to_string()),
    }
}

/// Dosya yoksa 0.3'ün ayarından göçülür, o da yoksa varsayılan kullanılır ve yazılır. Okunamayan dosyaya
/// dokunulmaz: varsayılanla sürülür ve uyarı döner.
pub fn yukle(yol: &Path) -> (Ayar, Option<String>) {
    match oku(yol) {
        Ok(Some(a)) => (a, None),
        Ok(None) => {
            let eski = std::fs::read_to_string(yol.with_file_name(ayar::ESKI_DOSYA)).ok();
            let gocen = eski.as_deref().and_then(Ayar::eski_ayardan);
            if gocen.is_some() {
                gunluk::yaz("ayarlar 0.3'ten taşındı (eski dosya yerinde)");
            }
            let a = gocen.unwrap_or_default();
            let hata = atomik_yaz(yol, &a.yaz()).err();
            (a, hata)
        }
        Err(h) => (Ayar::default(), Some(format!("Ayar dosyası okunamadı, varsayılanlar kullanılıyor: {h}"))),
    }
}

/// Diskteki güncel ayarı yeniden okur; bozuksa hata (eski ayarla sürülmeli).
pub fn yeniden_oku(yol: &Path) -> Result<Ayar, String> {
    oku(yol)?.ok_or_else(|| "ayar dosyası yok".into())
}

/// `eski` → `yeni` farkını DİSKTEKİ güncel ayara uygulayıp yazar; sonucu döndürür. Diskteki dosya
/// okunamıyorsa önce `<ad>.bozuk` olarak yedeklenir.
pub fn degistir(yol: &Path, eski: &Ayar, yeni: &Ayar) -> Result<Ayar, String> {
    let sonuc = match oku(yol) {
        Ok(Some(mut a)) => {
            a.farki_uygula(eski, yeni);
            a
        }
        Ok(None) => yeni.clone(),
        Err(h) => {
            let mut ad = yol.file_name().unwrap_or_default().to_os_string();
            ad.push(".bozuk");
            std::fs::copy(yol, yol.with_file_name(ad))
                .map_err(|k| format!("Ayar dosyası okunamadı ({h}) ve yedeklenemedi ({k}); üzerine yazılmadı"))?;
            yeni.clone()
        }
    };
    atomik_yaz(yol, &sonuc.yaz())?;
    Ok(sonuc)
}

#[cfg(test)]
mod testler {
    use super::*;
    use crate::yollar::test_yardimci::GeciciKlasor;

    #[test]
    fn yoksa_goc_eder_bozuksa_dokunmaz() {
        let t = GeciciKlasor::yeni();
        let y = t.0.join(ayar::DOSYA);
        std::fs::write(t.0.join(ayar::ESKI_DOSYA), "[yakinlik]\nacik = true\nbekleme_sn = 60\n").unwrap();
        let (a, h) = yukle(&y);
        assert_eq!((a.bekleme_sn, h), (60, None));
        assert_eq!(yeniden_oku(&y).unwrap(), a);
        for bozuk in [&b"bozuk ="[..], b"bekleme_sn = \"60\"", b"\xff\xfe"] {
            std::fs::write(&y, bozuk).unwrap();
            assert!(yukle(&y).1.is_some() && yeniden_oku(&y).is_err());
            assert_eq!(std::fs::read(&y).unwrap(), bozuk);
        }
    }

    #[test]
    fn degistir_obur_tarafin_yazdigini_korur_ve_bozugu_yedekler() {
        let t = GeciciKlasor::yeni();
        let y = t.0.join(ayar::DOSYA);
        let eski = yukle(&y).0;
        // Tepsi kapattı; panelin belleğinde hâlâ açık.
        degistir(&y, &eski, &Ayar { acik: false, ..eski.clone() }).unwrap();
        let a = degistir(&y, &eski, &Ayar { bekleme_sn: 300, ..eski.clone() }).unwrap();
        assert_eq!((a.acik, a.bekleme_sn), (false, 300));
        assert_eq!(yeniden_oku(&y).unwrap(), a);
        std::fs::write(&y, "bozuk =").unwrap();
        degistir(&y, &eski, &eski).unwrap();
        assert_eq!(std::fs::read_to_string(t.0.join("karartma.toml.bozuk")).unwrap(), "bozuk =");
    }
}
