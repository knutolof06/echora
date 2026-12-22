# Echora sürüm notları

Her sürüm için bir `## vX.Y.Z` bölümü; sürüm hattı (`.github/workflows/surum.yml`) GitHub
Release notunu buradan alır.

## v0.4.0

Echora artık tek bir iş yapıyor: sen yokken ekranı karartmak.

- **Yeni panel.** Süreyi, güneşi yay üzerinde sürükleyerek ayarla. Bugünün karanlık dönemleri ve son
  yedi gün görünür; sık vazgeçiyorsan daha uygun bir süre önerir.
- **Gün batımı ve gün doğumu.** Geri sayımda ekran yavaşça kararır, dönüşte yumuşakça aydınlanır.
- **Şimdi karart** ve **Uyanık kal** (30 dakika - 4 saat): panelden ya da tepsiden.
- **Görüşmedeyken bekler.** Bir uygulama mikrofonu kullanıyorsa ekran kararmaz.
- **Windows 11 pencere öğesi (deneysel):** yalnız kaynaktan ve Geliştirici Modu açıkken; bkz. README.
- **Düzeltildi:** medya çalarken geri sayım bir an görünüp kayboluyordu.
- **Düzeltildi:** monitör iki kez yanıt vermezse karartma yeniden başlatılana dek susuyordu.
- **Kaldırıldı:** sesli komut, efektler, kısayollar, komut paleti, zamanlı komutlar, sahneler, çift alkış,
  uygulama açma ve monitörün kendi sensörünün ayarı. Kurulum yaklaşık 118 MB'tan 10 MB'ın altına indi.
- Ayarların ve karanlık geçmişin 0.3'ten kendiliğinden taşınır.

## v0.3.0

- **Yakınlık (yalnız ASUS ROG Strix OLED XG27UCDMG):** kimse yokken monitörün sağ alt köşesinde
  10 saniyelik sayaç çıkar, ardından yalnız bu monitör gerçekten kapanır ve çalan medya duraklar.
  Fare, tuş, konuşma ya da çift alkış sayacı iptal eder; dönüşte monitör açılır, medya sürer ve
  karşılama efekti oynar. Varsayılan kapalı: Stüdyo > Yakınlık ya da tepsi menüsünden açın.
- **Monitörün sensörü Stüdyo'dan:** yakınlık sensörünün mesafesi ve süresi monitör menüsüne girmeden
  ayarlanır.
- Mesafe göstergesi yoktur: monitör ölçtüğü mesafeyi dışarı vermiyor.

## v0.2.0

- **Tek dosyalık kurulum:** artık `Echora-Kurulum-X.Y.Z.exe`'yi indirip çalıştırmanız yeterli;
  zip'i çıkarmak gerekmez (zip hâlâ ikinci seçenek olarak duruyor).
- **Klavye kısayolları:** komutlara tuş atayabilirsiniz (Stüdyo > Kısayollar).
- **Bas-konuş dinleme kipi:** mikrofon yalnız dinleme tuşuna basınca dinler; o pencerede komutlar
  tetik kelimesi istemez.
- **Zamanlı komutlar:** "atlas yarım saat sonra bilgisayarı uyut", "zamanlayıcı iptal". Uygulama
  kapanınca zamanlayıcılar kaybolur.
- **Komut paleti:** `Ctrl+Alt+Shift+P` ile komut arayıp çalıştırın.
- **Çift alkış:** iki alkışla seçtiğiniz komutu çalıştırın (varsayılan kapalı).
- **Kolay efekt seçimi:** Stüdyo > Efektler > Komut efektleri ile her komutun efektini seçip
  önizleyin.

## v0.1.0

İlk herkese açık sürüm.

- Türkçe sesli komutla ekranları kapatma/açma, uygulama açma/kapatma, ses, pencere, medya ve
  oturum komutları; tetik kelimesi gerektiren riskli komutlar.
- 16 ekran efekti ve Stüdyo (komutlar, efektler, sahneler, ayarlar).
- İlk açılışta kurulum sihirbazı: tek tıkla kurulum, Başlat menüsü kısayolları, Windows ile
  başlatma, mikrofon izni denetimi ve mikrofon testi.
- Güncellemeler: GitHub'dan otomatik denetim (kapatılabilir), indirme ve SHA-256 doğrulaması;
  kurulum yalnız onayınızla.
- Tepsi menüsünden efektleri ve ipucu efektlerini açıp kapatma.

Uygulama imzasız olduğu için Windows SmartScreen ilk açılışta uyarı gösterebilir: "Ek bilgi →
Yine de çalıştır".
