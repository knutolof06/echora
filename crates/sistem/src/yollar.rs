//! Veri dosyalarının yolları.

use std::path::{Path, PathBuf};

/// `%APPDATA%\Echora`; APPDATA yoksa geçici klasör altında.
pub fn varsayilan_veri_klasoru() -> PathBuf {
    std::env::var_os("APPDATA")
        .map(PathBuf::from)
        .unwrap_or_else(std::env::temp_dir)
        .join("Echora")
}

const KURTARMA_ISARETI: &str = "yakinlik-kapatti";

/// Uygulamanın eski adıyla veri klasörü adı.
const ESKI_AD: &str = "Yanki";

/// `taban\Yanki` varsa ve `taban\Echora` yoksa adını değiştirir. Saf değil ama klasör parametreli.
/// Dönen metin günlüğe yazılır (taşındıysa ya da taşınamadıysa); bir şey yapılmadıysa None.
fn klasoru_tasi(taban: &Path) -> Option<String> {
    let eski = taban.join(ESKI_AD);
    let yeni = taban.join("Echora");
    if !eski.is_dir() || yeni.exists() {
        return None;
    }
    // Eski günlük dosyası yeni adla devam etsin.
    let _ = std::fs::rename(eski.join("yanki.log"), eski.join("echora.log"));
    Some(match std::fs::rename(&eski, &yeni) {
        Ok(()) => format!("eski veri klasörü taşındı: {} -> {}", eski.display(), yeni.display()),
        Err(h) => format!("UYARI: eski veri klasörü taşınamadı ({}): {h}", eski.display()),
    })
}

/// `%APPDATA%\Yanki` ve `%LOCALAPPDATA%\Yanki` klasörlerini (varsa) yeni ada taşır.
pub fn eski_klasorleri_tasi() -> Option<String> {
    let notlar: Vec<String> = ["APPDATA", "LOCALAPPDATA"]
        .iter()
        .filter_map(|d| std::env::var_os(d))
        .filter_map(|t| klasoru_tasi(Path::new(&t)))
        .collect();
    (!notlar.is_empty()).then(|| notlar.join("; "))
}

/// `%LOCALAPPDATA%\Echora`: makineye özel (dolaşan profille başka makineye taşınmaz); yoksa geçici klasör.
pub fn yerel_veri_klasoru() -> PathBuf {
    std::env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)
        .unwrap_or_else(std::env::temp_dir)
        .join("Echora")
}

/// Dosyanın klasörü: `--ayar` verilmişse (`test`) o klasör, yoksa `%LOCALAPPDATA%\Echora`.
fn yerel(test: Option<&Path>, ad: &str) -> PathBuf {
    test.map(Path::to_path_buf).unwrap_or_else(yerel_veri_klasoru).join(ad)
}

/// Kurtarma işareti: monitör kapatılmadan önce yazılır, açılınca silinir; açılışta varsa monitör açılır.
/// Adı 0.3 ile aynıdır: güncelleme anında kapalı kalan monitör de kurtarılsın.
pub fn kurtarma_isareti(test: Option<&Path>) -> PathBuf {
    yerel(test, KURTARMA_ISARETI)
}

/// Karanlık geçmişi (yalnız bu bilgisayarda).
pub fn gecmis_yolu(test: Option<&Path>) -> PathBuf {
    yerel(test, "gecmis.csv")
}

#[cfg(test)]
pub(crate) mod test_yardimci {
    use std::path::PathBuf;
    use std::sync::atomic::{AtomicU32, Ordering};

    /// Süreç numarası + sayaçla benzersiz geçici klasör; düşünce silinir.
    pub struct GeciciKlasor(pub PathBuf);

    impl GeciciKlasor {
        pub fn yeni() -> Self {
            static SAYAC: AtomicU32 = AtomicU32::new(0);
            let yol = std::env::temp_dir().join(format!(
                "echora-test-{}-{}",
                std::process::id(),
                SAYAC.fetch_add(1, Ordering::SeqCst)
            ));
            std::fs::create_dir_all(&yol).unwrap();
            Self(yol)
        }
    }

    impl Drop for GeciciKlasor {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }
}

#[cfg(test)]
mod testler {
    use super::test_yardimci::GeciciKlasor;
    use super::*;

    #[test]
    fn eski_adli_klasor_bir_kez_tasinir() {
        let t = GeciciKlasor::yeni();
        // Eski klasör yoksa hiçbir şey yapılmaz.
        assert_eq!(klasoru_tasi(&t.0), None);
        std::fs::create_dir_all(t.0.join("Yanki")).unwrap();
        std::fs::write(t.0.join("Yanki").join("ayarlar.toml"), "tetik = \"atlas\"").unwrap();
        std::fs::write(t.0.join("Yanki").join("yanki.log"), "eski").unwrap();
        assert!(klasoru_tasi(&t.0).unwrap().contains("taşındı"));
        assert!(!t.0.join("Yanki").exists());
        assert!(t.0.join("Echora").join("ayarlar.toml").exists());
        assert!(t.0.join("Echora").join("echora.log").exists());
        // Yeni klasör varken eski klasör yeniden oluşursa dokunulmaz (veri ezilmez).
        std::fs::create_dir_all(t.0.join("Yanki")).unwrap();
        assert_eq!(klasoru_tasi(&t.0), None);
        assert!(t.0.join("Yanki").exists());
    }
}
