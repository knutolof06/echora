//! Kartın arka planı ve haftalık çubuklar: küçük PNG'ler, `data:` adresi olarak karta gömülür.

type Renk = [f32; 3];

const GUNDUZ: [Renk; 4] = [[30., 27., 78.], [104., 55., 120.], [222., 98., 104.], [255., 178., 108.]];
const GECE: [Renk; 4] = [[6., 7., 18.], [11., 13., 34.], [19., 22., 52.], [34., 38., 84.]];
const ZEMIN: Renk = [11., 12., 26.];
const GUNES: Renk = [255., 214., 130.];
const AY: Renk = [200., 206., 255.];
const CUBUK: Renk = [78., 82., 150.];
const CUBUK_BUGUN: Renk = [140., 146., 255.];

/// Çizim noktası başına piksel: kart yüksek DPI'da da pürüzsüz kalsın.
const OLCEK: usize = 2;

fn karis(a: Renk, b: Renk, t: f32) -> Renk {
    let t = t.clamp(0.0, 1.0);
    std::array::from_fn(|i| a[i] + (b[i] - a[i]) * t)
}

fn durak(r: &[Renk; 4], t: f32) -> Renk {
    let t = t.clamp(0.0, 1.0) * 3.0;
    let i = (t as usize).min(2);
    karis(r[i], r[i + 1], t - i as f32)
}

/// Gökyüzü: `gunes` 0..1 yay konumu (`None`: gece, ay görünür), `ufuk` yükseklik oranı.
pub fn gokyuzu(en: usize, boy: usize, ufuk: f32, gunes: Option<f32>) -> Vec<u8> {
    let (w, h) = (en * OLCEK, boy * OLCEK);
    let (wf, uf) = (w as f32, h as f32 * ufuk);
    let gok = if gunes.is_some() { GUNDUZ } else { GECE };
    // Yay kartın sağ yarısındadır: solda yazı durur.
    let aci = std::f32::consts::PI * (1.0 - gunes.unwrap_or(0.62));
    let r = 13.0 * OLCEK as f32;
    let (cx, cy) = (wf * (0.76 + 0.15 * aci.cos()), uf - r * 0.4 - (uf - 3.2 * r).max(0.0) * aci.sin());
    let (cisim, isik) = if gunes.is_some() { (GUNES, 0.55) } else { (AY, 0.22) };
    let mut p = Vec::with_capacity(w * h * 3);
    for y in 0..h {
        for x in 0..w {
            let (xf, yf) = (x as f32 + 0.5, y as f32 + 0.5);
            let c = if yf < uf {
                let mut c = durak(&gok, yf / uf);
                let m = ((xf - cx).powi(2) + (yf - cy).powi(2)).sqrt();
                c = karis(c, cisim, isik * (1.0 - m / (r * 4.5)).max(0.0).powi(2));
                karis(c, cisim, r - m + 0.5)
            } else {
                let t = (yf - uf) / (h as f32 - uf).max(1.0);
                let c = karis(karis(gok[2], [20., 16., 46.], 0.62), ZEMIN, t * 1.8);
                // Yansıma: ufkun altında kısalan çizgiler.
                let d = (yf - uf) / OLCEK as f32;
                let serit = (d % 7.0 > 3.0 && d % 7.0 < 4.6 && d < 28.0) as u8 as f32;
                let yari = r * (1.5 - d / 24.0);
                karis(c, cisim, serit * (yari - (xf - cx).abs()).clamp(0.0, 1.0) * 0.6 * (1.0 - d / 30.0))
            };
            p.extend(c.map(|k| k.round() as u8));
        }
    }
    png(w, h, png::ColorType::Rgb, &p)
}

/// Yedi günün çubukları (en sağdaki bugün), saydam zeminde.
pub fn cubuklar(en: usize, boy: usize, sureler: &[u32]) -> Vec<u8> {
    let (w, h) = (en * OLCEK, boy * OLCEK);
    let mut p = vec![0u8; w * h * 4];
    let enc = sureler.iter().copied().max().unwrap_or(0).max(1) as f32;
    let n = sureler.len().max(1);
    let (dilim, r) = (w as f32 / n as f32, 5.0 * OLCEK as f32);
    let yari = dilim * 0.21;
    for (i, &s) in sureler.iter().enumerate() {
        let ust = h as f32 - (h as f32 * s as f32 / enc).max(2.0 * OLCEK as f32);
        let orta = dilim * (i as f32 + 0.5);
        let renk = if i + 1 == n { CUBUK_BUGUN } else { CUBUK };
        for y in (ust as usize)..h {
            for x in ((orta - yari) as usize)..((orta + yari) as usize).min(w) {
                // Üst köşeler yuvarlak.
                let (dx, dy) = ((x as f32 + 0.5 - orta).abs() - (yari - r), ust + r - y as f32 - 0.5);
                let a = if dx > 0.0 && dy > 0.0 { (r - dx.hypot(dy) + 0.5).clamp(0.0, 1.0) } else { 1.0 };
                let k = (y * w + x) * 4;
                p[k..k + 3].copy_from_slice(&renk.map(|c| c as u8));
                p[k + 3] = (a * 255.0) as u8;
            }
        }
    }
    png(w, h, png::ColorType::Rgba, &p)
}

fn png(w: usize, h: usize, tur: png::ColorType, veri: &[u8]) -> Vec<u8> {
    let mut c = Vec::new();
    let mut k = png::Encoder::new(&mut c, w as u32, h as u32);
    k.set_color(tur);
    k.set_depth(png::BitDepth::Eight);
    k.set_compression(png::Compression::High);
    // Belleğe yazım; boyutlar veriyle uyumlu olduğu için hata beklenmez, olursa resim boş kalır.
    let yazildi = k.write_header().and_then(|mut y| y.write_image_data(veri));
    if yazildi.is_err() {
        return Vec::new();
    }
    c
}

/// `data:image/png;base64,…`
pub fn adres(png: &[u8]) -> String {
    const A: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut s = String::from("data:image/png;base64,");
    for p in png.chunks(3) {
        let n = (u32::from(p[0]) << 16) | (u32::from(*p.get(1).unwrap_or(&0)) << 8) | u32::from(*p.get(2).unwrap_or(&0));
        for i in 0..4 {
            s.push(if i <= p.len() { A[(n >> (18 - 6 * i)) as usize & 63] as char } else { '=' });
        }
    }
    s
}

#[cfg(test)]
mod testler {
    use super::*;

    #[test]
    fn base64_bilinen_degerler() {
        for (g, b) in [("f", "Zg=="), ("fo", "Zm8="), ("foo", "Zm9v"), ("foobar", "Zm9vYmFy")] {
            assert_eq!(adres(g.as_bytes()).rsplit(',').next(), Some(b));
        }
    }

    #[test]
    fn resimler_acilir_ve_kucuktur() {
        for r in [gokyuzu(300, 304, 0.5, Some(0.0)), gokyuzu(300, 146, 0.8, Some(1.0)), gokyuzu(300, 460, 0.3, None)] {
            let mut o = png::Decoder::new(std::io::Cursor::new(&r)).read_info().unwrap();
            let mut t = vec![0; o.output_buffer_size().unwrap()];
            assert_eq!(o.next_frame(&mut t).unwrap().width, 600);
            assert!(r.len() < 200_000, "{} bayt", r.len());
        }
        assert!(!cubuklar(268, 60, &[0; 7]).is_empty());
        assert!(!cubuklar(268, 60, &[u32::MAX, 1, 2, 3, 4, 5, 6]).is_empty());
        assert!(!cubuklar(268, 60, &[]).is_empty());
    }
}
