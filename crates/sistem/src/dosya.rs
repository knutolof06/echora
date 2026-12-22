//! Atomik dosya yazımı: aynı klasörde geçici dosyaya yazılır, sonra `rename` ile yerine konur
//! (yarım dosya kalmaz; öbür süreç yarım metin görmez).

use std::path::{Path, PathBuf};

/// Aynı klasördeki geçici dosya yolu: `<ad>.<pid>.tmp`. Süreç numarası, panel ile tepsi süreci
/// (efekt anahtarı) aynı anda yazarsa birbirinin geçici dosyasını ezmesin diye.
fn gecici_yol(yol: &Path) -> PathBuf {
    let mut ad = yol.file_name().map(|a| a.to_os_string()).unwrap_or_else(|| "ayarlar.toml".into());
    ad.push(format!(".{}.tmp", std::process::id()));
    yol.with_file_name(ad)
}

/// Metni atomik olarak yazar (geçici dosya + `rename`). Klasör yoksa oluşturur.
pub fn atomik_yaz(yol: &Path, metin: &str) -> Result<(), String> {
    if let Some(k) = yol.parent() {
        if !k.as_os_str().is_empty() {
            std::fs::create_dir_all(k).map_err(|h| format!("{} oluşturulamadı: {h}", k.display()))?;
        }
    }
    let gecici = gecici_yol(yol);
    let yaz = || -> std::io::Result<()> {
        use std::io::Write;
        let mut f = std::fs::File::create(&gecici)?;
        f.write_all(metin.as_bytes())?;
        // Yeniden adlandırmadan önce diske: güç kesilirse yarım/boş dosya yerine geçmesin.
        f.sync_all()?;
        drop(f);
        std::fs::rename(&gecici, yol)
    };
    let sonuc = yaz();
    if let Err(h) = sonuc {
        let _ = std::fs::remove_file(&gecici);
        return Err(format!("{} yazılamadı: {h}", yol.display()));
    }
    Ok(())
}

#[cfg(test)]
mod testler {
    use super::*;

    #[test]
    fn yazar_ve_uzerine_yazar() {
        let t = crate::yollar::test_yardimci::GeciciKlasor::yeni();
        let y = t.0.join("alt").join("a.txt");
        atomik_yaz(&y, "bir").unwrap();
        atomik_yaz(&y, "iki").unwrap();
        assert_eq!(std::fs::read_to_string(&y).unwrap(), "iki");
        assert_eq!(std::fs::read_dir(y.parent().unwrap()).unwrap().count(), 1, "geçici dosya kalmamalı");
    }
}
