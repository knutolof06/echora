//! YALNIZ OKUMA denemesi: monitöre yazmaz, medyaya komut göndermez.

use donanim::{medya, varlik, xg27};

fn main() {
    let xg = xg27::xg27_bul();
    println!("xg27_bul: {xg:?}");
    println!("medya_caliyor_mu: {:?}", medya::medya_caliyor_mu());
    println!("gorusme: {:?}", varlik::gorusme());
    println!("bosta_ms: {}", varlik::bosta_ms());
    println!("oyun_kolu_paketi: {:?}", varlik::oyun_kolu_paketi());
    println!("tam_ekran_mi: {}", varlik::tam_ekran_mi());
}
