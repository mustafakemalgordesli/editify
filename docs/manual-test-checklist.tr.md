# Editify elle test listesi

[English](manual-test-checklist.md) · **Türkçe**

Otomatik testlerin göremediği şeyler: arayüz, ses çıkışı, kurulum. Her platformda bir kez baştan sona geç; sorun gördüğün maddenin yanına not ve mümkünse ekran görüntüsü ekle.

Test videosu olarak **telefonla çekilmiş bir konuşma videosu** kullan (iPhone'da HDR açık kalsın); ayrıca bir mp3 şarkı.

## 1. Kurulum ve ilk açılış
- [ ] **Windows:** `Editify-…-windows-x64-setup.exe` kurulur; SmartScreen'de "Ek bilgi → Yine de çalıştır" çalışır. Başlat menüsünde Editify görünür.
- [ ] **Windows:** kurulum yönetici izni ister (UAC) ve `C:\Program Files\Editify` klasörüne kurar; başka bir klasör seçmek (ör. `C:\Program Files\Başka`) de çalışır, "Error opening file for writing" hatası çıkmaz.
- [ ] **Windows:** `…-portable.zip` açılır, `Editify.exe` çift tıklayınca açılır (arkada siyah konsol penceresi **açılmamalı**).
- [ ] **macOS:** `.dmg` açılır, Uygulamalar'a sürüklenir; ilk açılışta "Yine de Aç" adımı çalışır.
- [ ] Uygulama İngilizce açılır; başlıkta "Untitled — Editify", üstte hata mesajı yok (özellikle "ffmpeg bulunamadı" çıkmamalı).

- [ ] Proje → Yardım sürümü gösterir; "Güncellemeleri kontrol et" güncel olduğunu (ya da yeni sürümü) söyler; "Günlük klasörünü aç" içinde editify.log olan klasörü açar.
- [ ] macOS: DMG'yi başka bir Mac'e tarayıcıyla indir (karantinaya alınsın): uyarı "hasarlı" değil, Sistem Ayarları'nda "Yine de Aç" seçeneği sunar.

## 2. Video ekleme ve oynatma
- [ ] "+ Medya Ekle" ile video medyaya eklenir (sürükle-bırak da çalışır); çift tıklayınca timeline'a gelir.
- [ ] Önizleme görüntüsü gelir; **renkler doğal** (soluk/gri değil — HDR videoda özellikle bak).
- [ ] Space ile oynat/duraklat; **ses duyulur**, görüntüyle senkron.
- [ ] Timeline'a tıklayınca playhead gider, önizleme güncellenir.
- [ ] Klipte dalga formu görünür.

## 2b. Medya ve kütüphane
- [ ] "+ Klasör" ile 20+ dosyalı bir klasör ekle: pencere donmaz, önizleme resimleri birer birer gelir.
- [ ] Bir dosyayı timeline'da iki klibin arasına sürükle: oraya eklenir. Çift tıklama sona ekler.
- [ ] Sağ tık → "Kütüphaneye taşı…": onay penceresi çıkar; dosya eski klasöründen kalkar, kütüphane klasöründe görünür, proje çalışmaya devam eder.
- [ ] Kütüphanede kullanılan bir dosyayı silmeye çalış: izin verilmez. Kullanılmayanı sil: diskten kalkar.
- [ ] Proje → Projeler… → başka bir projeyi "Sil…": yalnızca .editify dosyası silinir, videolar ve kütüphane yerinde kalır.

## 3. Düzenleme
- [ ] Bir klipte ⌘C / ⌘V: kopya, playhead'in altındaki klibin arkasına (ayarları ve altyazılarıyla) yapışır; ⌘X keser, ⌘D çoğaltır. Seçili yazı ya da PiP için de aynısı çalışır.
- [ ] M playhead'e işaret koyar (tekrar M kaldırır); [ ve ] işaretler arasında gezer; işaretler kaydedip yeniden açınca durur.
- [ ] J / K / L: 5 sn geri / duraklat / oynat; K basılıyken J ya da L bir kare adımlar.
- [ ] Klip paneli → Açılış / Kapanış (fade): klibin sesi başında ve sonunda yumuşar, önizlemede ve dışa aktarımda.
- [ ] S ile bölme, Delete ile silme, klipleri sürükleyerek sıralama.
- [ ] Klip kenarını sürükleyerek kırpma; önizleme kenar karesini gösterir.
- [ ] Ctrl (macOS'ta ⌘) + tekerlek ile yakınlaştırma, "Sığdır".
- [ ] Ctrl/⌘+Z geri al, Ctrl/⌘+Shift+Z yinele.

## 4. Altyazı
- [ ] Altyazı sekmesi → "Altyazı oluştur": ilk seferde model indirme çubuğu görünür (~550 MB), sonra yazıya dökme ilerler.
- [ ] **Süreyi not et:** 1 dakikalık video kaç saniyede yazıya döküldü? (Windows'ta özellikle önemli.)
- [ ] Türkçe karakterler (ğ, ş, ı, İ, ö, ü, ç) doğru; altyazı önizlemede renkli kelime vurgusuyla görünür.
- [ ] Satıra tıklayıp metin düzeltme, stil değiştirme (renk, boyut, konum).

- [ ] Stil: Söylenen kelime "Aynı" iken satır düz görünür. "Renkli": o anki kelime renklenir. "Kutulu": renkli kutunun üstünde durur. "Kelimeler söylendikçe yazılsın": kelimeler satır kaymadan tek tek belirir. Dışa aktarım önizlemeyle aynıdır.
- [ ] Ayrı konuşma: sadece müzik olan bir video ekle, sonra bir konuşma kaydı (m4a/wav) → "Konuşma / anlatım"ı seç. "Altyazı oluştur" (Kaynak: Otomatik) altyazıyı sadece konuşmadan yapar; videonun müziği yazıya dönmez. Satırlar "Konuşma kaydı satırları" altında görünür ve düzenlenebilir.
- [ ] Müzik olarak eklenmiş bir ses → Ses sekmesi → "Bu müzik değil, konuşma": turuncu şeride geçer ve "Altyazı oluştur" onu kullanır.

## 5. Otomatik kesme, ses, müzik, format
- [ ] Klip sekmesi → "✂ Bu klibi kes": sessizlikler kesilir, özet mesajı çıkar; Ctrl/⌘+Z geri alır.
- [ ] "Otomatik iyileştir" sesi temizler (önizlemede dinle).
- [ ] Ses sekmesi → şarkı ekle: konuşurken müzik kısılır, duraklamalarda yükselir.
- [ ] Format → 9:16: önizleme dikey olur; önizlemeyi sürükleyerek kadraj kayar; "Bulanık arka plan" çalışır.

## 5b. Yazılar ve geçişler
- [ ] Yazı sekmesi → "+ Yazı ekle": yazı önizlemede büyüyerek görünür; önizlemede sürükleyince yeri değişir.
- [ ] Metni değiştir (Türkçe karakterlerle), renk/kutu/boyut/animasyon değiştir; önizleme anında güncellenir.
- [ ] İki klip arasındaki "+" işaretine tıkla: çapraz geçiş eklenir. Oynatırken geçiş akıcı görünür, ses kesilmez.
- [ ] Geçiş türünü "Daire" ya da "Kaydırma" yap; duraklatıp playhead'i geçişin içinde gezdir: önizleme karışık kareyi gösterir.
- [ ] Dışa aktarılan videoda yazılar ve geçişler önizlemedeki gibi; toplam süre değişmemiş.

## 3a. Hız rampası, ters oynatma, kare dondurma
- [ ] Klip sekmesi → Hız rampası → "Kahraman": klip ortada yavaşlar, timeline uzar, ses perdesi değişmez.
- [ ] "Ters oynat": hazırlanma notu çıkar, sonra klip sesiyle birlikte tersten oynar; dışa aktarım da öyle.
- [ ] Klibin ortasında "❄ Kareyi dondur": klip bölünür ve araya o karenin 2 sn'lik durağanı gelir.

## 3b. Keyframe
- [ ] Bir yazı ekle; playhead başta iken "Yatay"da ◇, sonra playhead'i 2 sn ileri alıp yazıyı önizlemede sürükle: oynatınca yazı iki konum arasında yumuşakça kayar. Timeline'da elmaslar görünür; elması sürükleyince zamanlama değişir.
- [ ] Bir klipte "Ses (dB)" için iki keyframe (-40 ve 0): ses yavaşça açılır. Dışa aktarımda da aynı.

- [ ] Eşleme: kendi sesinde konuşma olan bir kamera videosu (müzikli ya da müziksiz) + aynı konuşmanın ayrı kaydı, 0'a konuşma olarak eklenmiş → "Video sesiyle eşle": kayıt konuşmanın olduğu yere taşınır (mesaj ne kadar kaydığını yazar); oynatınca iki ses üst üste oturur (yankı/çiftlenme yok).
- [ ] İlgisiz bir kayıtla eşleme: konuşmayı bulamadığını söyler, kaydı yerinde bırakır.
- [ ] Kaydın kenarlarını sürükle: kalan kısmın dalga formu kaymaz; "Playhead'de böl" (ve S) önceki gibi çalan iki kayıt yapar.

## 4a. Resim içinde resim
- [ ] Medyada bir videoya sağ tık → "Resim içinde resim olarak ekle": önizlemede sağ altta küçük pencere; oynatınca ana videoyla birlikte akıcı oynar.
- [ ] PiP'yi önizlemede sürükle; Klip sekmesinde boyut, "Daire", kenarlık ve ses seviyesini değiştir.
- [ ] Bir videoyu timeline'daki PiP şeridine sürükle: bıraktığın anda başlar. Dışa aktarılan videoda PiP önizlemedeki gibi.

## 4b. Seslendirme
- [ ] ● düğmesine bas: (macOS'ta ilk seferde mikrofon izni sorulur) video oynar, Ses sekmesinde süre ve seviye göstergesi hareket eder. Space ile durdur: turuncu şeritte kayıt görünür.
- [ ] Oynat: seslendirme duyulur, videonun kendi sesi kısılır. Ses seviyesi ve "Video sesini kıs" kaydırıcıları çalışır.
- [ ] "Altyazı oluştur": seslendirme altyazıya dökülür ve önizlemede görünür. Dışa aktarılan videoda seslendirme ve altyazı var.
- [ ] Windows'ta: Ayarlar → Gizlilik → Mikrofon'da masaüstü uygulamalarına izin açıkken kayıt çalışır.

## 5a. Fotoğraf ve logo
- [ ] Birkaç fotoğrafı medyaya ekle, timeline'a sürükle: her biri 3 sn; "Yakınlaş" seçince önizlemede yavaşça yakınlaşır.
- [ ] Fotoğraflar arasına geçiş koy, dışa aktar: slayt gösterisi önizlemedeki gibi.
- [ ] Yazı/Logo → "+ Logo / resim" ile saydam bir PNG ekle: köşede görünür, saydam yerlerde video görünür; Opaklık kaydırıcısı çalışır.

## 5a2. Efektler ve geçişler
- [ ] Bir klibe "VHS" ve "Sarsıntı" ekle: önizlemede hemen görünür; güç kaydırıcıları çalışır; dışa aktarımda da var.
- [ ] Geçiş türünü "Kaydırma" yapıp yönü ↑ seç, ardından "Daire kapanış", "Pikselleşme": önizlemede geçişin içinde gezinince doğru görünür.

## 5b1. Renk
- [ ] Klip sekmesi → Renk → "Sinematik": önizleme hemen değişir; Yoğunluk kaydırıcısı etkiyi azaltır.
- [ ] Parlaklık / Kontrast / Doygunluk / Sıcaklık / Vinyet kaydırıcıları önizlemede akıcı çalışır.
- [ ] Dışa aktarılan videonun renkleri önizlemeyle aynı.

## 5b2. Yeşil / mavi perde
- [ ] Yeşil perdeli bir video ekle → "Yeşil / mavi perdeyi kaldır": perde kaybolur, koyu arka plan gelir.
- [ ] Güç / Kenar kaydırıcıları ve "renk yansımasını temizle" sonucu önizlemede anında değiştirir.
- [ ] Arka plan olarak bir resim ve bir video seç; dışa aktarılan videoda önizlemedeki gibi görünür.

## 5c0. Tema
- [ ] Proje → Tema → Açık: paneller, timeline, medya listesi ve inspector açık renk olur; tüm yazılar okunur; önizleme siyah kalır.
- [ ] Tema → Sistem: işletim sisteminin açık/koyu modunu değiştirince uygulama da değişir.

## 5c. Dil
- [ ] Uygulama varsayılan olarak İngilizce açılır (Türkçe sistemde de).
- [ ] Project → Language / Dil → Türkçe: tüm menüler, düğmeler, ipuçları ve mesajlar anında Türkçe olur; uygulamayı kapatıp açınca da Türkçe kalır. "System language" seçince sistem diline uyar.

## 6. Dışa aktarma
- [ ] Format → MP4 (HEVC): aynı ayarlarla H.264'ten küçük dosya olur ve oynar (HEVC kodlayıcı yoksa gri). Format → GIF: sessiz, dönen bir GIF.
- [ ] "Dışa Aktar" ayar penceresini açar; "WhatsApp" seçince boyut tahmini küçülür; çıkan dosya 720p.
- [ ] "Dışa Aktar" → ilerleme çubuğu → "Tamamlandı" → "Klasörde göster / Finder'da göster" dosyayı açar.
- [ ] Çıkan MP4 telefonda ve bilgisayarda oynar; altyazı, müzik ve renkler önizlemedeki gibi.

## 6b. Sağlamlık
- [ ] Altyazı modeli inerken interneti kes, sonra tekrar "Altyazı oluştur": indirme baştan değil kaldığı yerden sürer.
- [ ] Bir projenin kullandığı videoyu başka klasöre taşı, projeyi aç: "Bulunamayan dosyalar" penceresi çıkar; "Klasörde ara…" ile bulup "Uygula": klip geri gelir.

## 7. Kaydetme ve kurtarma
- [ ] Ctrl/⌘+S ile kaydet, kapat, tekrar aç: her şey yerinde.
- [ ] Değişiklik yapıp pencereyi kapat → "Kaydedilmemiş değişiklikler" sorusu çıkar. Ctrl/⌘+Q ile de çıkar.
- [ ] Değişiklik yap, 30 sn bekle, uygulamayı Görev Yöneticisi / Etkinlik Monitörü'nden zorla kapat → tekrar açınca "Geri yükle" sorusu çıkar ve çalışma geri gelir.
- [ ] İki pencere aç, ikisinde de değişiklik yap, 30 sn bekle, birini zorla kapat ve yeni pencere aç: yalnızca kapanan pencerenin çalışması önerilir; diğeri çalışmaya ve kaydetmeye devam eder.
- [ ] Dışa aktarma sürerken çık (Ctrl/⌘+Q): önce sorar; "Durdur ve çık" yarım dosya bırakmaz.
- [ ] Windows: 100'den fazla klipli bir proje oynar ve dışa aktarılır.

## 8. Yapay zekâ kontrolü (MCP)
- [ ] Proje → Yapay zekâ kontrolü (MCP)… → aç: üst çubukta "● YZ" görünür; pencerede adres ve kurulum satırları vardır. Kapatınca "● YZ" kaybolur.
- [ ] Penceredeki satırla Claude Code'a ekle; bir video eklemesini, bölmesini, yazı eklemesini ve rengi değiştirmesini iste: her değişiklik pencerede görünür, ⌘Z / Ctrl+Z tek tek geri alır.
- [ ] Editify kapalıyken asistandan bir şey iste: Editify kendiliğinden açılır ve işi yapar.
- [ ] Bir anın resmini iste (render_frame): önizlemeyle aynıdır.
- [ ] Dışa aktarmasını iste: dışa aktarma ilerleme penceresi çıkar, dosya oynar.
- [ ] Editify'ı simge durumuna küçült ve bir değişiklik iste: yine yapılır (pencereyi açınca görünür).

## Ses efektleri ve zamanlı efektler (0.9.0)
- [ ] Ses → Ses efektleri: sağ tık her sesi çalar; tık oynatma çizgisine ekler. 16 sesin hepsi düzgün, hiçbiri konuşmanın yanında sert ya da fazla yüksek değil.
- [ ] Sarı şeritte sürükleme, ⌘D, Delete ve ⌘Z çalışıyor; ses önizlemede ve dışa aktarmada yerinde çalıyor.
- [ ] Bir geçiş, bir yazı ve bir Flaş varken Otomatik ekle: üç ses gelir, ikinci tık eklemez.
- [ ] Oynatma çizgisi klibin ortasındayken Ani yakınlaşma ekle: yalnızca orada görünür; ⏵| taşır; klibi içinden bölmek efekti baştan başlatmaz.
- [ ] Daktilo, Kelime kelime, Zıplayarak ve Titreyerek yazı animasyonları önizlemede akıcı, dışa aktarmada aynı.
- [ ] Altyazı: her hazır stil tek tıkla uygulanır, konum değişmez, ⌘Z ile geri alınır, dışa aktarmada aynı görünür.
- [ ] Hızlı savurma, Dönme, Hızlı zoom, Sarsıntı ve Glitch geçişleri önizlemede akıcı, dışa aktarmada aynı.
- [ ] Ritmi belirgin bir şarkı ekle: BPM ve vuruş çizgileri görünür; Kesimleri vuruşa oturt kesimleri çizgilere getirir, ⌘Z geri alır; klip kenarı kırparken çizgilere yapışır (Alt: serbest).
- [ ] Çıkartmalar: tıklayınca oynatma çizgisine eklenir; sürükle, döndür, aynala, rengini değiştir; ilerleme çubuğu sona kadar dolar; ikisi de dışa aktarmada aynı.
- [ ] Önizlemede bir yazıyı sürükle, sonra oynatma çizgisini taşı: kendiliğinden keyframe eklenmez.
