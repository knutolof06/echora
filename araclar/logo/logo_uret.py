"""Echora logosu: ufkun ardına inen güneş ve altındaki yansıması.

Üretilenler (uygulama/echora/kaynak/):
  echora.ico          - exe simgesi (16-256 px)
  tepsi.ico           - tepsi: izliyor (amber güneş)
  tepsi-duraklat.ico  - tepsi: bekliyor / kapalı (gri)
  tepsi-hata.ico      - tepsi: monitör yok (kırmızı)
  tepsi-karanlik.ico  - tepsi: ekran karanlık (hilal)
  logo.png            - 1024 px

Çalıştırma: python araclar/logo/logo_uret.py   (Pillow gerekir)
"""
import os
from PIL import Image, ImageDraw, ImageFilter

KOK = os.path.abspath(os.path.join(os.path.dirname(__file__), "..", ".."))
CIKTI = os.path.join(KOK, "uygulama", "echora", "kaynak")

GOK = [(0.0, (22, 20, 58)), (0.34, (74, 40, 98)), (0.62, (206, 84, 96)), (1.0, (255, 170, 96))]
DENIZ = [(0.0, (40, 24, 66)), (1.0, (10, 10, 26))]
GUNES = [(0.0, (255, 224, 140)), (1.0, (255, 128, 84))]
AMBER, MERCAN = (255, 196, 92), (244, 104, 88)
GRI, KIRMIZI, AY = (168, 174, 190), (255, 86, 86), (176, 180, 255)
KAT = 4  # üst örnekleme


def degrade(duraklar, t):
    for (a, ra), (b, rb) in zip(duraklar, duraklar[1:]):
        if t <= b:
            k = (t - a) / (b - a)
            return tuple(round(ra[i] + (rb[i] - ra[i]) * k) for i in range(3))
    return duraklar[-1][1]


def dikey(boyut, y0, y1, duraklar):
    """y0..y1 arasını dolduran dikey degrade şeridi."""
    r = Image.new("RGBA", (boyut, boyut), (0, 0, 0, 0))
    d = ImageDraw.Draw(r)
    for y in range(int(y0), int(y1)):
        d.line([(0, y), (boyut, y)], fill=degrade(duraklar, (y - y0) / max(1, y1 - y0 - 1)) + (255,))
    return r


def maskele(resim, ciz):
    m = Image.new("L", resim.size, 0)
    ciz(ImageDraw.Draw(m))
    cikti = Image.new("RGBA", resim.size, (0, 0, 0, 0))
    cikti.paste(resim, (0, 0), m)
    return cikti


def logo(boyut):
    S = boyut * (KAT if boyut <= 256 else 2)
    ufuk, cx, r = S * 0.60, S / 2, S * 0.255
    gy = ufuk - r * 0.36
    z = dikey(S, 0, ufuk, GOK)
    # Hale: küçük boyutta bulanıklaşmasın diye yalnız büyüklerde.
    if boyut >= 48:
        hale = Image.new("RGBA", (S, S), (0, 0, 0, 0))
        ImageDraw.Draw(hale).ellipse([cx - r * 1.35, gy - r * 1.35, cx + r * 1.35, gy + r * 1.35], fill=(255, 210, 140, 120))
        z.alpha_composite(hale.filter(ImageFilter.GaussianBlur(S * 0.05)))
    z.alpha_composite(maskele(dikey(S, gy - r, gy + r, GUNES), lambda d: d.ellipse([cx - r, gy - r, cx + r, gy + r], fill=255)))
    z.alpha_composite(dikey(S, ufuk, S, DENIZ))
    # Yansıma: aşağı indikçe daralan ve sönen çizgiler.
    d = ImageDraw.Draw(z)
    adet = 3 if boyut >= 32 else 2
    for i in range(adet):
        g, k = S * (0.23 - 0.065 * i), S * (0.030 if boyut >= 32 else 0.045)
        y = ufuk + S * (0.105 + 0.093 * i)
        renk = degrade([(0, AMBER), (1, MERCAN)], i / max(1, adet - 1))
        d.rounded_rectangle([cx - g, y - k / 2, cx + g, y + k / 2], radius=k / 2, fill=renk)
    z = maskele(z, lambda d: d.rounded_rectangle([0, 0, S - 1, S - 1], radius=S * 0.225, fill=255))
    return z.resize((boyut, boyut), Image.LANCZOS)


def tepsi(boyut, renk):
    """Zeminsiz: yarım güneş, ufuk, tek yansıma çizgisi. Açık ve koyu görev çubuğunda okunur."""
    S = boyut * 8
    z = Image.new("RGBA", (S, S), (0, 0, 0, 0))
    d = ImageDraw.Draw(z)
    ufuk, cx, r, k = S * 0.60, S / 2, S * 0.33, S * 0.105
    d.pieslice([cx - r, ufuk - r - k * 0.9, cx + r, ufuk + r - k * 0.9], 180, 360, fill=renk)
    d.rounded_rectangle([S * 0.05, ufuk - k / 2 + S * 0.02, S * 0.95, ufuk + k / 2 + S * 0.02], radius=k / 2, fill=renk)
    d.rounded_rectangle([S * 0.24, S * 0.80 - k / 2, S * 0.76, S * 0.80 + k / 2], radius=k / 2, fill=renk + (170,))
    return z.resize((boyut, boyut), Image.LANCZOS)


def hilal(boyut):
    S = boyut * 8
    m = Image.new("L", (S, S), 0)
    d = ImageDraw.Draw(m)
    d.ellipse([S * 0.10, S * 0.10, S * 0.90, S * 0.90], fill=255)
    d.ellipse([S * 0.36, S * 0.02, S * 1.06, S * 0.72], fill=0)
    z = Image.new("RGBA", (S, S), AY + (0,))
    z.putalpha(m)
    return z.resize((boyut, boyut), Image.LANCZOS)


def ico_yaz(ad, boyutlar, ciz):
    r = [ciz(b) for b in boyutlar]
    r[-1].save(os.path.join(CIKTI, ad), format="ICO", sizes=[(b, b) for b in boyutlar], append_images=r[:-1])


def main():
    kucuk = [16, 20, 24, 32, 40, 48]
    ico_yaz("echora.ico", kucuk + [64, 128, 256], logo)
    for ad, renk in [("tepsi.ico", AMBER), ("tepsi-duraklat.ico", GRI), ("tepsi-hata.ico", KIRMIZI)]:
        ico_yaz(ad, kucuk, lambda b, renk=renk: tepsi(b, renk))
    ico_yaz("tepsi-karanlik.ico", kucuk, hilal)
    logo(1024).save(os.path.join(CIKTI, "logo.png"), optimize=True)
    if os.environ.get("LOGO_PANO"):  # gözle denetim için
        p = Image.new("RGBA", (900, 330), (30, 32, 40, 255))
        ImageDraw.Draw(p).rectangle([0, 250, 900, 330], fill=(240, 240, 244, 255))
        p.alpha_composite(logo(200), (20, 20))
        for i, b in enumerate([64, 48, 32, 24, 16]):
            p.alpha_composite(logo(b), (240 + sum([64, 48, 32, 24, 16][:i]) + 16 * i, 20))
        for y in (170, 270):
            for i, z in enumerate([tepsi(32, AMBER), tepsi(32, GRI), tepsi(32, KIRMIZI), hilal(32), tepsi(16, AMBER), tepsi(16, GRI), tepsi(16, KIRMIZI), hilal(16)]):
                p.alpha_composite(z, (240 + 60 * i, y))
        p.save(os.environ["LOGO_PANO"])


if __name__ == "__main__":
    main()
