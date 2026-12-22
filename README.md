<img src="uygulama/echora/kaynak/logo.png" width="96" alt="">

# Echora

Belirlediğin süre boyunca kıpırdamazsan ekranını yavaşça karartır ve **gerçekten kapatır**. Fareyi
oynatınca geri gelir. Windows tepsisinde yaşar; OLED panelin sen yokken dinlenir.

<img src="gorsel/panel.png" width="360" alt="Echora paneli: süreyi belirleyen güneş, bugünün karanlık şeridi ve son yedi gün">

Şimdilik yalnız **ASUS ROG Strix OLED XG27UCDMG** ile çalışır (EDID `AUS27F6`). Diğer monitörlerine
dokunmaz, pencerelerin yerinde kalır.

## Kurulum

[Sürümler](https://github.com/knutolof06/echora/releases) sayfasından `Echora-Kurulum-X.Y.Z.exe`'yi
indirip çalıştır. Yönetici izni istemez; `%LOCALAPPDATA%\Programs\Echora` klasörüne kurulur. Exe imzalı
değildir: Windows uyarırsa "Ek bilgi > Yine de çalıştır".

0.3'ten geliyorsan ayarların ve karanlık geçmişin kendiliğinden taşınır, eski ses modeli silinir.

## Nasıl çalışır

1. **Süre dolar.** Klavye, fare ve oyun kolu, belirlediğin süre (30 sn - 1 sa) boyunca susar.
2. **Gün batar.** Köşede kısa bir geri sayım çıkar, ekran yavaşça kararır. Kıpırdarsan vazgeçer.
3. **Ekran kapanır.** Monitör DDC/CI ile kapatılır, çalan medya duraklar.
4. **Gün doğar.** Döndüğünde ekran yumuşakça aydınlanır, medya kaldığı yerden sürer.

Medya çalarken, bir uygulama mikrofonu kullanırken (görüşme) ya da tam ekran uygulama açıkken bekler;
her birini panelden kapatabilirsin.

## Panel

Tepsi simgesine tıkla. Güneşi yay üzerinde sürükleyerek süreyi değiştir; kaydet düğmesi yoktur.
Hareketsiz kaldıkça bir ışık yay boyunca güneşe yaklaşır, vardığında geri sayım başlar. Altta bugünün
karanlık dönemleri ve son yedi gün görünür. Geri sayımları sık yarıda kesiyorsan panel daha uygun bir
süre önerir.

- **Şimdi karart:** dört saniyede kararır.
- **Uyanık kal:** 30 dakikadan 4 saate kadar karartmayı bekletir.
- **Önizle:** gün batımını ekranı kapatmadan gösterir.

## Windows pencere öğesi (deneysel)

<img src="gorsel/pencere-ogesi.png" width="240" alt="Pencere öğesi: gün batımı üstünde karartma süresi, bugünkü karanlık ve iki düğme">

Echora, Windows 11'in "Pencere öğeleri" panosuna (Win+W) da eklenebilir: karartma süresi, bugünkü karanlık,
"Şimdi karart" ve "1 sa uyanık kal". Kurulum paketinde yoktur: öğe imzasız olduğu için Windows onu yalnız
**Geliştirici Modu** açıkken kabul eder. Kaynaktan, Echora kuruluyken:

```
.\araclar\pencere-ogesi.ps1
```

Sonra Win+W > + ile ekle. Echora listede yoksa oturumu kapatıp aç: Windows, sonradan açılan Geliştirici
Modu'nu pano hizmeti yeniden başlayınca görür.

Echora güncellenince betiği yeniden çalıştır: öğe kendiliğinden güncellenmez. Kaldırmak için `-Kaldir` ekle
(`kaldir.ps1` de kaldırır).

## Bir şey ters giderse

- Monitör karanlık kaldıysa: Echora yeniden açılınca onu açar. Son çare monitörün güç düğmesidir.
- "Görüşmede" yazıyor ama görüşmede değilsen: bir uygulama mikrofonu açık tutuyordur. Hangisi olduğu
  günlükte yazar (panelin altındaki "Günlük").
- Kıpırdamadan bir şey okuyorsan Echora bunu "yok" sayar. Süreyi uzat ya da "Uyanık kal"ı kullan.

## Gizlilik

Mikrofon ve kamera kullanılmaz. Görüşme bilgisi, Windows'un "mikrofonu kim kullanıyor" kaydından okunur.
Tuşların içeriği okunmaz, yalnız "girdi oldu" bilgisi alınır. Karanlık geçmişi bu bilgisayarda kalır. Ağa
yalnız GitHub'daki sürümü denetlemek için çıkılır (panelden kapatılabilir).

## Dosyalar

| Yer | İçerik |
|---|---|
| `%APPDATA%\Echora\karartma.toml` | ayarlar |
| `%APPDATA%\Echora\echora.log` | günlük |
| `%LOCALAPPDATA%\Echora\gecmis.csv` | karanlık geçmişi |

Kaldırmak için: panelden "Windows ile başlat"ı kapat, tepsiden çık, `kaldir.ps1`'i çalıştır ya da kurulum
klasörünü ve Başlat menüsündeki Echora klasörünü sil.

## Geliştirme

Rust `stable-x86_64-pc-windows-gnu` ve MinGW-w64 (`windres`) gerekir.

```
cargo test --workspace
cargo run -p echora -- --kuru --sure 120 --ayar deneme\karartma.toml
```

`--kuru` monitöre ve medyaya dokunmaz. Paket: `araclar\paketle.ps1`; kaynaktan kurulum: `kur.ps1`.

| Dizin | İş |
|---|---|
| `crates/cekirdek` | ayarlar ve geçmiş (saf mantık) |
| `crates/donanim` | DDC/CI, medya oturumları, etkinlik okuyucuları |
| `crates/sistem` | kurulum, güncelleme, panel iletişimi, günlük |
| `crates/panel` | panel penceresi |
| `uygulama/echora` | tepsi, karartma makinesi, geri sayım ve perde |
| `uygulama/kurulum` | tek dosyalık kurulum exe'si |
| `uygulama/pencere-ogesi` | Windows 11 pencere öğesi (ayrı, isteğe bağlı) |
