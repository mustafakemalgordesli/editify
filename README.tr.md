# Editify

[![İndir](https://img.shields.io/github/v/release/mustafakemalgordesli/editify?label=indir&color=2ea44f)](https://github.com/mustafakemalgordesli/editify/releases/latest)

**[⬇ Son sürümü indir](https://github.com/mustafakemalgordesli/editify/releases/latest)** · macOS (Apple Silicon): `.dmg` · Windows (x64): kurulum `.exe` ya da taşınabilir `.zip` · Linux (x64): `.AppImage`, `.deb` ya da `.tar.gz` · [Web sitesi](https://mustafakemalgordesli.github.io/editify/)

<a href="https://buymeacoffee.com/mustafakemalgordesli"><img src="https://cdn.buymeacoffee.com/buttons/v2/default-yellow.png" alt="Buy Me a Coffee" height="41" width="174"></a>

Editify işine yaradıysa geliştirilmesine destek olabilirsin: [buymeacoffee.com/mustafakemalgordesli](https://buymeacoffee.com/mustafakemalgordesli)

[English](README.md) · **Türkçe**

Rust + egui ile yazılmış basit, **ücretsiz ve açık kaynak**, **abonelik gerektirmeyen** bir video editörü. ffmpeg ve konuşma tanıma (Whisper) uygulamanın içinde gelir; Editify'ı kurduktan sonra ayrıca bir şey kurman gerekmez.

## İndirme ve ilk açılış
[GitHub Releases sayfasından](https://github.com/mustafakemalgordesli/editify/releases/latest) platformuna uygun dosyayı indir:

- **macOS (Apple Silicon):** `Editify-<sürüm>-macos-arm64.dmg`. Aç, Editify'ı Uygulamalar klasörüne sürükle.
  Uygulama Apple Developer ID ile imzalı olmadığı için ilk açılışta macOS engeller. Bir kez şunu yap: Editify'a çift tıkla, uyarıyı kapat, sonra Sistem Ayarları → Gizlilik ve Güvenlik → en altta "Editify engellendi" yanındaki **Yine de Aç** (parolanla onayla).
- **Windows (x64):** `Editify-<sürüm>-windows-x64-setup.exe` (kurulum) ya da `…-portable.zip` (zip'i aç, `Editify.exe`'yi çalıştır).
  SmartScreen uyarısında **Ek bilgi → Yine de çalıştır**.
- **Linux (x64):** `Editify-<sürüm>-linux-x64.AppImage` (tek dosya: `chmod +x` ile çalıştırılabilir yapıp aç), Debian, Ubuntu, Mint ve benzerleri için `…-linux-x64.deb` (`sudo apt install ./Editify-<sürüm>-linux-x64.deb`) ya da `…-linux-x64.tar.gz` (aç ve `./editify`'ı çalıştır). glibc 2.35 ya da daha yenisi gerekir (Ubuntu 22.04, Debian 12, Fedora 36 ve sonrası). AppImage açılmazsa `libfuse2` kurun ya da tar.gz'yi kullanın. Linux'ta dışa aktarma OpenH264 kodlayıcısını kullanır, bu yüzden HEVC gri görünür.

**Güncellemeler:** Editify günde bir kez yeni sürüm çıkıp çıkmadığına bakar (GitHub'dan sadece son sürüm numarasını okur) ve üst çubukta **Yeni sürüm: x.y.z** gösterir; tıklayınca indirme sayfası açılır. **Proje → Yardım** menüsünde **Güncellemeleri kontrol et** ve günlük kontrolü kapatma seçeneği var.

**Sorun bildirme:** **Proje → Yardım → Günlük klasörünü aç** ve `editify.log` dosyasını ekle. Dosyada sürüm, işletim sistemi, Editify'ın gösterdiği mesajlar ve çökme ayrıntıları olur; bilgisayarında kalır (dosya adları ve yollar görünebilir, göndermeden önce bir bak).

Başka hiçbir şey kurman gerekmez. Otomatik altyazıyı ilk kullandığında konuşma tanıma modeli uygulamanın içinden bir kez indirilir (~550 MB); sonrasında internetsiz çalışır.

## Özellikler
- Modern arayüz: Inter yazı tipi, Phosphor çizgi ikonları, düz ve yuvarlak köşeli kontroller, tek vurgu rengi olarak Editify'ın mercan rengi (Dışa Aktar'da dolu, seçili sekme ve seçeneklerde yumuşak bir ton).
  Düzen: soldaki menü (**Medya**, **Ses**, **Yazı**, **Altyazı**) her bölümün panelini yanında açar (açık olana tekrar tıklayınca kapanır ve önizlemeye yer açılır); seçili klibin ayarları sağdadır; timeline'ın üstündeki araç çubuğunda oynatma, Böl, Kareyi dondur, Sil, Geri al/Yinele ve yakınlaştırma vardır.
- Açık ve koyu tema: açık tema temiz, nötr ve neredeyse beyaz yüzeyler kullanır (hiçbiri saf beyaz değil); yazılar tam siyah değil koyu gri olduğu için göz yormaz. Varsayılan olarak sistemin açık/koyu moduna uyar; **Proje → Tema** menüsünden Sistem / Açık / Koyu seçilir ve hatırlanır. Önizleme alanı her iki temada da siyah kalır.
- Arayüz dili: varsayılan olarak İngilizce; **Project → Language / Dil** menüsünden Türkçe ya da sistem dili seçilir ve hatırlanır. Komut satırı da aynı dili kullanır.
- Proje medyası ve genel kütüphane: dosyaları önce medya alanına toplu ekle, sonra timeline'a al (aşağıya bakın)
- Proje yöneticisi: son projeleri aç, listeden kaldır ya da sil
- Video ekleme (buton ya da sürükle-bırak), önizleme, sesli oynatma, zaman çubuğunda gezinme. Oynatma kesintisizdir: klip geçişlerinde ses ve görüntü takılmaz, ses ile görüntü kaymaz.
- Kırpma: klip başına giriş/çıkış noktası
- Timeline: birden çok klibi sıralama (sürükle ya da ◀/▶), playhead'de bölme, silme
- Timeline yakınlaştırma, klip kenarını sürükleyerek kırpma, ses dalga formları (aşağıya bakın)
- Klip başına hız (0.25x–4x), **hız rampası** (klip içinde yumuşakça değişen hız, hazır ayarlarla), **ters oynatma**, **kare dondurma**, sesi kapatma, 90° döndürme
- Otomatik ses iyileştirme (klip başına, aşağıya bakın)
- Renkli otomatik altyazı, Türkçe ve İngilizce (aşağıya bakın)
- Keyframe animasyonu: yazı, logo ve PiP'lerin konumu, boyutu ve opaklığı; kliplerin ses seviyesi zaman içinde değişebilir (aşağıya bakın)
- Resim içinde resim (PiP): ana videonun üzerine ikinci bir video (webcam, ekran kaydı, yakın çekim); boyut, konum, şekil, kenarlık, ses (aşağıya bakın)
- Seslendirme kaydı: video oynarken mikrofondan anlatım kaydet; videonun sesi altında otomatik kısılır, ses otomatik iyileştirilir, altyazıya dökülebilir (aşağıya bakın)
- Arka plan müziği: konuşma olunca otomatik kısılır (aşağıya bakın)
- Çıktı formatı: Orijinal, 9:16 (Reels/Shorts/TikTok), 1:1, 16:9; kırpma ya da bulanık arka plan (aşağıya bakın)
- Otomatik kesme: uzun sessizlikleri ve "ııı, eee, um" gibi dolgu seslerini tek tıkla keser (aşağıya bakın)
- Fotoğraflar: timeline'da klip olarak (süre ayarlanır, yavaş yakınlaşma / kaydırma ile); fotoğraf slayt gösterisi yapılabilir (aşağıya bakın)
- Logo ve filigran: saydam PNG dahil resimleri videonun üzerine boyut, opaklık ve zamanla yerleştirme (aşağıya bakın)
- 22 hazır çıkartma ve ilerleme çubuğu (aşağıya bakın)
- Yazı ekleme: videonun istediğin yerine başlık ya da açıklama; 7 yazı tipi, renk, kutu, vurgulu kelimeler, hizalama, animasyon ve 8 hazır şablon (aşağıya bakın)
- Renk filtreleri ve ayarları: hazır görünümler, parlaklık, kontrast, doygunluk, sıcaklık, vinyet (aşağıya bakın)
- Yeşil / mavi perde kaldırma: arkaplanı renk, resim ya da videoyla değiştirir (aşağıya bakın)
- Klipler arası geçişler: 22 tür (hızlı savurma, dönme, hızlı zoom, sarsıntı, glitch, çapraz, siyah/beyaz/gri geçiş, çözülme, pikselleşme, yakınlaşma, silme/kaydırma/yumuşak silme 4 yönde, daire, maske, saat yönü, perde) (aşağıya bakın)
- Video efektleri: bulanıklık, keskinlik, RGB ayrışma, sarsıntı, nabız, film greni, VHS, pikselleştirme, ayna, negatif, hayalet iz, ani yakınlaşma, flaş, glitch, ışıma, ışık sızıntısı, el kamerası, sinema bantları, balık gözü, üçlü ekran; klip başına birden çok, klibin tamamında ya da tek bir anda (aşağıya bakın)
- Ses efektleri: 16 yerleşik ses (vuuş, pop, zil, darbe, yükselen gerilim…) ya da kendi dosyalarınız; elle veya tek tıkla kurguya uygun yerlere eklenir (aşağıya bakın)
- Geri al / yinele (100 adım). Bir sürükleme ya da kaydırıcı hareketi tek adım sayılır.
- Klip, yazı ve PiP'leri kopyalama, kesme, yapıştırma ve çoğaltma (⌘C / ⌘X / ⌘V / ⌘D). Yapıştırılan klip playhead'in altındaki klibin arkasına gelir; yazı ya da PiP playhead'den başlar. Ayarlar ve altyazılar da kopyalanır.
- Timeline işaretleri (M) ve J / K / L oynatma tuşları (Kısayollar'a bakın)
- Projeyi `.editify` dosyası olarak kaydetme ve açma. Kaydedilmemiş değişiklik varsa pencere başlığında `•` görünür; yeni proje açarken, başka proje açarken ya da çıkarken (pencereyi kapatma, ⌘Q / Ctrl+Q, Alt+F4) sorulur.
- Otomatik kaydetme ve çökme sonrası kurtarma (aşağıya bakın)
- iPhone ve diğer telefonların HDR (HLG/PQ) videoları otomatik olarak SDR'ye dönüştürülür; renkler soluk çıkmaz
- MP4 (H.264 ya da HEVC + AAC) ya da hareketli GIF olarak dışa aktarma. İlerleme çubuğu ve iptal düğmesi var.
  **Dışa Aktar** önce ayarları açar: çözünürlük (Orijinal, 720p, 1080p, 4K), kalite (Küçük dosya, Dengeli, Yüksek), kare hızı (Orijinal, 24, 30, 60), biçim ve hazır ayarlar (**WhatsApp**: 720p küçük dosya; **Instagram / TikTok**: 1080p yüksek; **YouTube**: 1080p yüksek, orijinal fps). Çıkacak boyut, süre ve en fazla dosya boyutu tahmini gösterilir. Ayarlar projeyle kaydedilir; önizlemeyi yavaşlatmaz.
  "Orijinal" boyut seçilen formattan ya da ilk klipten gelir; diğer klipler bu boyuta oturtulur.
  **Biçim:** **MP4 (H.264)** her yerde oynar. **MP4 (HEVC)** aynı kalitede yaklaşık %40 daha küçüktür ama eski cihazlar oynatamayabilir; bilgisayarda HEVC kodlayıcı yoksa soluk görünür. **GIF** sessiz, döngülü bir animasyondur; en fazla 15 fps, uzun kenarı Küçük / Dengeli / Yüksek için 480 / 640 / 800 px.

## Otomatik ses iyileştirme
Inspector'daki **Otomatik iyileştir** kutusunu işaretleyince klibin sesi arka planda analiz edilir. Ayarlar ölçüme göre seçilir ve aynı zincir hem önizlemede hem dışa aktarmada uygulanır:

1. **Gürültü azaltma:** `astats` ile gürültü tabanı ölçülür. Kayıt temizse (< -75 dB) ya da sinyalde sessiz an yoksa (müzik, sürekli ses) bu adım atlanır. Aksi halde `afftdn` gürültüye göre 6–20 dB azaltır, ardından gürültü tabanının 10 dB üstüne ayarlı yumuşak bir expander kelime aralarını sessizleştirir.
2. **EQ:** 80 Hz high-pass, 250 Hz'te -2 dB (boğukluk), 3.5 kHz'te +2.5 dB (netlik).
3. **Compressor:** -21 dB eşik, 3:1 oran.
4. **De-esser:** S/Ş sertliğini azaltır.
5. **Loudness:** iki geçişli, doğrusal `loudnorm` ile **-14 LUFS** (YouTube/Spotify standardı).
6. **Limiter:** -1.5 dBFS tavan.

Sabit kalan değerler (EQ, compressor) konuşma sesi için seçildi. Müzik ağırlıklı kliplerde kutuyu kapalı bırakmak daha doğru olur.

Komut satırından, editörü açmadan:
```bash
cargo run --release -- enhance konusma.mp4 -o konusma_temiz.mp4   # görüntü olduğu gibi kopyalanır
cargo run --release -- enhance kayit.wav -o kayit_temiz.wav        # wav / flac / mp3 / m4a çıktısı da olur
```

## Otomatik altyazı
Sağ paneldeki Sol menüdeki **Altyazı** bölümü:

1. Dili seç (İngilizce / Türkçe / Otomatik algıla; yeni projelerde varsayılan İngilizce) ve **Altyazı oluştur**'a tıkla: tüm proje yazıya dökülür. **Kaynak** konuşmanın nerede olduğunu söyler: **Otomatik**, konuşma kaydı varsa (seslendirmeler ve konuşma olarak eklenen ses dosyaları) onu, yoksa kliplerin kendi sesini kullanır; ya da **Konuşma kayıtları**, **Videonun kendi sesi** veya **İkisi de** seç. Altındaki satır neyin kullanılacağını yazar. Seçilmeyen kaynağın eski altyazıları kaldırılır (geri alınabilir), böylece videodaki müzik yazıya dönüşmez. Konuşma bilgisayarında, Whisper large-v3-turbo modeliyle yazıya dökülür; ses hiçbir sunucuya gönderilmez.
2. Kelimeler kısa satırlara otomatik bölünür (en fazla 5 kelime / 32 karakter; cümle sonunda ve duraklamalarda yeni satır).
3. Bir satıra tıklayıp metni düzeltebilir, ✕ ile silebilir, zamanına tıklayıp o ana gidebilirsin. Düzeltmeler de geri alınabilir.
4. **Stil:** bir **hazır stil** seçin (Klasik, Viral, Kutulu kelime, Tek kelime, Karaoke, Sade bant, Sarı bant, Neon; altyazının yeri değişmez) ya da kendiniz ayarlayın: **Söylenen kelime** (satırla aynı, renkli ve biraz büyük ya da renkli kutuda), **Aynı anda** (en çok kaç kelime görünsün: 1-6 ya da tüm satır), **Arka plan kutusu** ve **Kelimeler söylendikçe yazılsın** (satır kelime kelime belirir; kelimeler yerinde durur, kayma olmaz). Yazı, vurgu ve kenarlık renkleri; boyut; konum (alt/orta/üst); BÜYÜK HARF (Türkçe i/İ kurallarıyla).
5. Altyazılar dışa aktarılan videoya yakılır; önizlemede gördüğünle birebir aynıdır. **SRT kaydet** ile ayrı bir `.srt` dosyası da alabilirsin.

Model indirmesi yarıda kesilirse (bağlantı koparsa ya da iptal edilirse) bir sonraki denemede kaldığı yerden devam eder; kopan bağlantı birkaç kez otomatik olarak yeniden denenir.

Komut satırından `.srt` üretmek için: `editify subtitles video.mp4 -l tr -o video.srt` (`-l en|tr|auto`, varsayılan `en`).

Altyazılar klibe ya da konuşma kaydına bağlıdır: kırpar, hızlandırır ya da yerini değiştirirsen senkron kalır.

**Videodan ayrı kaydedilmiş konuşma** (kamera görüntüsünün yanında mikrofon/telefon kaydı ya da sadece müzik olan bir video): ses dosyasını ekle, Editify sorduğunda **Konuşma / anlatım**'ı seç. Playhead'den itibaren konuşma kaydı olur (hizalamak için turuncu şeritte kaydır), altyazı ondan oluşturulur ve videonun kendi sesi altında kısılır. Müzik olarak eklenmiş bir dosya **Ses** bölümünde **Bu müzik değil, konuşma** ile konuşmaya çevrilebilir.

## Timeline
- **Yakınlaştırma:** ⌘ (Windows'ta Ctrl) + kaydırma tekerleği ya da trackpad'de iki parmakla sıkıştırma; fare imlecinin altındaki an yerinde kalır. Sağ üstte yakınlaştırma kaydırıcısı ve **Sığdır** düğmesi var. Tekerlek yakınlaştırılmış timeline'ı yatay kaydırır; oynatırken timeline playhead'i takip eder.
- **Kenardan kırpma:** bir klibin sol ya da sağ kenarını tutup sürükle. Önizleme kenardaki kareyi gösterir. Altyazısı olan kliplerde kenar kelime sınırlarına yapışır (serbest kırpmak için Alt'a bas). Her sürükleme tek adımda geri alınır.
- **Dalga formu:** her klibin üstünde sesinin dalga formu görünür; konuşma ve sessizlikleri kesmeden önce görebilirsin.
- **Altyazı işaretleri:** klibin üst kenarındaki sarı çizgiler altyazı satırlarının başladığı yerleri gösterir.
- **İşaretler:** **M** playhead'e mavi bir işaret koyar (işaretin üstünde M onu kaldırır); **[** ve **]** önceki / sonraki işarete atlar. İşaretler, yazılar gibi klipler değişince aynı saniyede kalır ve projeyle kaydedilir.
- **Ses geçişleri:** klip denetçisi → **Ses girişi** / **Ses çıkışı** (saniye), klibin kendi sesini başında ve sonunda yumuşakça açar / kısar. Bölünce giriş ilk parçada, çıkış son parçada kalır.

## Yazılar
**Yazı** bölümü → **+ Yazı**: playhead'den başlayan 3 saniyelik bir yazı ekler. Ya da **Şablonlar**dan birini seç (her biri gerçek önizlemeyle görünür): Büyük başlık, Alt bant, Abone ol, Vurgulu, Alıntı, Sinematik, El yazısı, Neon. Şablon, düzenleyebileceğin hazır biçimli bir yazıdır.
- **Yazı tipleri:** Montserrat (kalın), Bebas Neue (başlık), Anton (dar, kalın), Oswald (dar), Playfair (serif), Pacifico (el yazısı), Caveat (el yazısı); hepsi Türkçe harfleri destekler. Altyazılar da bunlardan birini kullanabilir.
- **Vurgulu kelimeler:** bir kelimeyi yıldız içine al (`bu *çok* önemli`), vurgu renginde çizilir. **Hizalama** (sol / orta / sağ), **BÜYÜK HARF** ve **gölge** seçenekleri var.
- Metin birden çok satır olabilir (Enter ile yeni satır). Türkçe karakterler desteklenir.
- Başlangıç/bitiş süresi, boyut, yazı rengi (hazır renkler ya da renk seçici), kenarlık ya da **arka plan kutusu**.
- Konum: Üst / Orta / Alt düğmeleri ya da yazıyı **önizlemede sürükleyerek** istediğin yere taşı.
- Animasyon: Yok, Belirerek, Büyüyerek, Kayarak, **Daktilo** (harf harf), **Kelime kelime**, **Zıplayarak**, **Titreyerek**. Yazılar sonunda solarak kaybolur.
- Daktilo ve kelime kelime, yazının süresinin ilk %60'ında tamamlanır; okumaya zaman kalır.
- Timeline'ın üstündeki mor şeritte her yazının ne zaman göründüğü görülür; şeridi sürükleyerek yazıyı zamanda kaydırabilirsin.
- Seçili yazı, Yazı bölümü açıkken Delete ile silinir. Yazılar geri al/yinele ve proje dosyasına dahildir.

Yazılar timeline'a bağlıdır (kliplere değil): klipleri değiştirsen de yazı aynı saniyede kalır.

## Medya ve kütüphane
Soldaki **Medya** bölümü paneli iki bölümden oluşur:
- **Proje medyası:** dosyalar timeline'a girmeden önce burada toplanır. **Medya ekle** / **Dosyalar** ile birden çok dosya seç, **+ Klasör** ile bir klasördeki (alt klasörler dahil) tüm video ve ses dosyalarını al ya da dosyaları/klasörleri pencereye sürükleyip bırak. Dosyalar kopyalanmaz; proje yalnızca yerlerini hatırlar. Önizleme resmi, süre ve çözünürlük arka planda hazırlanır, yani yüzlerce dosya eklemek pencereyi dondurmaz.
  Bir dosyayı timeline'a **sürükle** (istediğin yere bırak) ya da **çift tıkla**. ⌘/Ctrl ile birden çok dosya seçip birlikte ekleyebilirsin. Ses dosyalarında Editify konuşma mı (altyazı alan konuşma kaydı) yoksa arka plan müziği mi olduğunu sorar. Sağ tık: timeline'a ekle, konuşma olarak ekle, müzik olarak kullan, kütüphaneye taşı, listeden kaldır, klasörde göster.
- **Kütüphane:** tüm projelerin ortak dosyaları. Kütüphaneye eklenen dosyalar Editify'ın kütüphane klasörüne **taşınır** (onaydan sonra) ve orada kalır: bir proje silinse de silinmezler, yalnızca kütüphaneden **Kalıcı olarak sil…** ile silinirler. Açık projede kullanılan bir dosya silinemez; başka projelerin kullandığı dosya silinirken uyarı çıkar.

## Projeler
**Proje → Projeler…** son açılan ve kaydedilen projeleri listeler: **Aç**, listeden kaldır (✕, dosya silinmez) ya da **Sil…**. Silme yalnızca `.editify` proje dosyasını kaldırır; projenin kullandığı video/ses dosyalarına ve kütüphane dosyalarına dokunmaz.

## Renk
Sağdaki klip ayarları → **Renk**:
- **Hazır görünümler:** Sıcak, Soğuk, Canlı, Siyah beyaz, Nostaljik, Sinematik. **Yoğunluk** ile ne kadar uygulanacağını ayarla.
- **Ayarlar:** Parlaklık, Kontrast, Doygunluk, Sıcaklık (-100…100) ve Vinyet (köşeleri karartma).
- **Sıfırla** ve **Tüm kliplere uygula**.

Görünüm ve ayarlar tek bir renk tablosunda (3D LUT) birleştirilip tek filtreyle uygulanır; önizleme ve dışa aktarma aynı tabloyu kullanır. Yeşil perdeli klipte renk ayarı kişiye uygulanır, yeni arka plana değil.

## Efektler
Sağdaki klip ayarları → **Efektler** → **+ Efekt ekle**: Bulanıklık, Keskinlik, RGB ayrışma, Sarsıntı, Nabız (zoom), Film greni, VHS, Pikselleştir, Ayna, Ayna (yarım), Negatif, Hayalet iz, Ani yakınlaşma, Flaş, Glitch, Işıma, Işık sızıntısı, El kamerası, Sinema bantları, Balık gözü, Üçlü ekran. Her efektin bir güç kaydırıcısı vardır; bir klibe birden çok efekt eklenebilir, ↓ ile sıraları değişir, ✕ ile kaldırılır. Efektler çerçevenin boyutuna göre ölçeklenir, bu yüzden önizleme dışa aktarmayla aynı görünür (film greni ve VHS doğası gereği her karede rastgeledir).

**Belirli an** efekti tek bir ana sınırlar: başlangıcı (klibin başından) ve süresi ayarlanır; **⏵|** onu oynatma çizgisine taşır. Ani yakınlaşma, Flaş ve Glitch kendiliğinden böyle, oynatma çizgisine eklenir. Klip bölününce efektler zamanında kalır.

## Ses efektleri
**Ses** bölümü → **Ses efektleri**: bir sese tıklayınca oynatma çizgisine eklenir, sağ tıklayınca yalnızca çalar. Vuuş, Hızlı vuuş, Pop, Tık, Zil, Başarı, Hata, Vurucu darbe, Bas düşüşü, Yükselen gerilim, Ters vuuş, Glitch, Fotoğraf makinesi, Klavye, Kalp atışı, Plak çizme. Sesleri Editify kendisi üretir; indirilecek ya da lisans gerektiren bir şey yoktur.
- **Dosyadan…** kendi sesinizi ekler.
- **Otomatik ekle** her geçişe uygun ses (vuuş, svış, darbe ya da glitch), her yazıya pop (daktilo yazısına klavye sesi), belirli ana ayarlı Ani yakınlaşma, Flaş ve Glitch efektlerine uygun ses koyar. Zaten sesi olan yerler atlanır; tek adımda geri alınır.
- Sesler kliplerin altındaki sarı şeritte görünür; sürükleyerek taşıyın, tıklayıp başlangıcını ve ses seviyesini ayarlayın, Delete siler, ⌘C / ⌘V / ⌘D kopyalar. Yazılar gibi, klipler değişse de kendi saniyesinde kalır.

## Yeşil / mavi perde (arka plan kaldırma)
Yeşil ya da mavi perde önünde çekilmiş bir klibi seç → Sağdaki klip ayarları → **Arka planı kaldır** → **Yeşil / mavi perdeyi kaldır**. Perde rengi o anki kareden otomatik ölçülür (gerçek perdeler hiçbir zaman tam yeşil değildir; ölçülen renk çok daha temiz sonuç verir).
- **Yeşil / Mavi** hazır renkleri, renk seçici ve **🎯 Algıla** (playhead'deki kareden yeniden ölçer).
- **Güç:** perde rengine ne kadar yakın tonların silineceği. Perde kalıyorsa artır, kişinin kenarları siliniyorsa azalt.
- **Kenar:** kenar yumuşaklığı; saç gibi ince detaylar için biraz artır.
- **Renk yansımasını temizle:** perdenin saça ve kenarlara vurduğu yeşil/mavi tonu giderir.
- **Yeni arka plan:** düz renk, resim (png, jpg, webp, bmp) ya da video. Arka plan çıktı karesini doldurur; video kısaysa başa sararak tekrar eder.

Önizleme ve dışa aktarma aynı ffmpeg filtrelerini (`chromakey` + `despill`) kullanır; önizlemede gördüğün sonuç dışa aktarılan sonuçtur. Arka plan dosyaları proje dosyasına kaydedilir; proje taşınırsa yanında aranır.

## Fotoğraflar
Fotoğrafları (png, jpg, jpeg, webp, bmp) video gibi medyaya ekleyip timeline'a sürükle. Bir fotoğraf 3 saniyelik bir klip olur.
- **Süre:** sağdaki klip ayarlarında (2 / 3 / 5 / 10 sn düğmeleri ya da elle) ya da timeline'da klibin kenarını sürükleyerek.
- **Hareket:** Yakınlaş, Uzaklaş, Sola kaydır, Sağa kaydır. Fotoğrafın donuk görünmemesi için yavaş bir hareket ekler. Video kliplerde de kullanılabilir.
- Geçişler, renk görünümleri, yeşil perde, yazılar ve altyazı katmanı fotoğraf kliplerinde de çalışır. Fotoğrafın sesi yoktur; müzik eklenebilir.
- Çok büyük fotoğraflar önce uygun boyuta küçültülür; 12 MP bir fotoğraf önizlemeyi yavaşlatmaz.

## Çıkartmalar ve ilerleme çubuğu
**Yazı** bölümü → **Çıkartmalar**: tıklayınca oynatma çizgisine 3 saniyelik eklenir. 22 tane var: oklar, daire, alt çizgi, onay, çarpı, soru işareti, ünlem, kalp, yıldız, ateş, şimşek, patlama, taç, zil, beğeni, oynat düğmesi ve beş yüz ifadesi. Hepsini Editify çizer; her boyutta nettir, lisans gerekmez.
- Önizlemede sürükleyerek yerleştirin; **boyut**, **döndürme**, **aynalama**, renk, kenarlık ve animasyonu listenin altından ayarlayın. Keyframe de kullanılabilir.
- **İlerleme çubuğu:** alt ya da üst kenarda, video oynadıkça dolan ince bir çubuk. Kalınlığı ve renkleri ayarlanır.

## Logo ve filigran
**Yazı** bölümü → **+ Logo / resim** (ya da medyada bir resme sağ tık → **Logo / filigran olarak ekle**). Resim varsayılan olarak sağ üst köşede, videonun tamamı boyunca görünür.
- **Genişlik** (çerçeve genişliğinin %'si), **Opaklık** (filigran için düşür), **Köşe** düğmeleri (↖ ↗ ↙ ↘) ya da önizlemede sürükleyerek konum.
- Başlangıç/bitiş zamanı ve animasyon (belirme, büyüyerek, kayarak) yazılardaki gibi. Saydam PNG'lerin saydamlığı korunur.
- Opaklık ayarı yazılar için de geçerlidir.

## Geçişler
Timeline'da iki klibin arasındaki noktanın üstüne gelip **+** işaretine tıkla: çapraz geçiş eklenir. sağdaki klip ayarlarındaki **Sonraki klibe geçiş** bölümünden türü ve süresini (0.2–2 sn) değiştir; **Tüm kesimlere uygula** aynı geçişi her klip arasına koyar.

Türler: çapraz geçiş, siyahtan / beyazdan / griden geçiş, çözülme, pikselleşme, yakınlaşma, silme, kaydırma, yumuşak silme (bu üçü ← → ↑ ↓ yönlerinde), daire açılış / kapanış, daire ve kutu maske, saat yönünde, yatay ve dikey perde; kısa ve hızlı videolar için **hızlı savurma** (← → ↑ ↓), **dönme**, **hızlı zoom**, **sarsıntı** ve **glitch** (bunlara 0.3–0.6 sn yakışır). Önizleme her geçişi ffmpeg'in xfade formülleriyle aynı şekilde çizer; bir test tüm türleri gerçek dışa aktarmayla karşılaştırır.

Geçiş kesim noktasının iki yanına eşit yayılır ve **videonun toplam süresini değiştirmez**: ilk yarıda giden klip oynamaya devam eder, gelen klip ilk karesinde bekler; ikinci yarıda tersi. Böylece altyazı, yazı ve müzik zamanlaması kaymaz. Ses geçişte kesintisiz devam eder. Klipler kısaysa geçiş otomatik olarak kısaltılır. Önizleme ve dışa aktarma aynı formülleri kullanır.

## Hız rampası, ters oynatma ve kare dondurma
Sağdaki klip ayarları:
- **Hız rampası:** hız klip içinde yumuşakça değişir (ör. normal → önemli anda ağır çekim → hızlı). Hazır ayarlar: **Montaj**, **Kahraman**, **Mermi**, **Hızlanan**, **Yavaşlayan**; ya da **Hız (x)** satırıyla kendi keyframe'lerinizi koyun. Keyframe'ler kaynak videonun anlarına bağlıdır; ses perdesi korunur, altyazılar senkron kalır.
- **Ters oynat:** klip sondan başa oynar (ses dahil). İlk seferde arka planda ters bir kopya hazırlanır; hazır olana kadar önizleme ileri oynatır, dışa aktarma bekler. Ters kliplerde altyazı gösterilmez.
- **❄ Kareyi dondur:** klibi playhead'de böler ve o kareyi 2 saniyelik durağan klip olarak araya ekler.

## Keyframe animasyonu
Yazı, logo ve PiP'lerin **yatay / dikey konumu, ölçeği ve opaklığı**, kliplerin **ses seviyesi** zaman içinde değişebilir.
- Playhead'i öğenin üzerine getirin; inspector'daki **Animasyon (keyframe)** bölümünde bir özelliğin yanındaki **◇** düğmesi o ana keyframe ekler. Bir özellikte keyframe varken kaydırıcıyı oynatmak ya da öğeyi önizlemede sürüklemek playhead'de keyframe ekler veya günceller. **✕** o anki keyframe'i siler.
- Keyframe'ler arasında değer yumuşakça (hızlanıp yavaşlayarak) değişir.
- Klibin ses keyframe'leri sağdaki klip ayarlarında **Ses (dB)** satırındadır: örneğin bir anda kısıp sonra geri açmak için.
- Timeline'da keyframe'ler küçük elmaslar olarak görünür: **tıklayınca** o ana gider, **sürükleyince** zamanını değiştirir, **sağ tıkla** silinir.
- Önizleme ve dışa aktarma aynı eğriyi kullanır (dışa aktarmada ffmpeg ifadesi olarak); bir test ikisinin aynı sonucu verdiğini doğrular.

## Resim içinde resim (PiP)
Medyada bir videoya sağ tık → **Resim içinde resim olarak ekle** (playhead'den başlar) ya da videoyu timeline'da kliplerin üstündeki **PiP şeridine** sürükleyip bırakın (sürüklerken şerit görünür).
- PiP önizlemede sağ altta küçük bir pencere olarak görünür; **sürükleyerek** yerini değiştirin. Timeline'daki camgöbeği şeridi sürükleyerek zamanda kaydırın.
- Seçince sağdaki klip ayarlarında PiP ayarları açılır: başlangıç, giriş/çıkış (kırpma), **boyut**, köşe düğmeleri (↖ ↗ ↙ ↘ ⊙), **şekil** (dikdörtgen, yuvarlak köşe, daire), **kenarlık** (kalınlık ve renk), **ses** (kapat ya da seviye), renk görünümü ve efektler. Delete ile silinir.
- PiP'nin sesi kliplerin sesine karışır; seslendirme sırasında onunla birlikte kısılır.
- PiP'ler altyazıların ve yazıların altında, videonun üstündedir. Önizleme ve dışa aktarma aynı filtre zincirini (şekil maskesi ve kenarlık dahil) kullanır.

## Seslendirme
Timeline'ın üstündeki araç çubuğunda bulunan kırmızı **●** düğmesi (ya da **R** tuşu, ya da **Ses** bölümü → **● Kayda başla**): video playhead'den oynar, siz mikrofona konuşursunuz. **Space**, **R** ya da **Esc** ile durdurun; kayıt başladığınız ana yerleşir. Ses bölümünde kayıt süresi ve seviye göstergesi görünür.
- Kayıtlar timeline'da kliplerin altındaki turuncu şeritte görünür (dalga formuyla); sürükleyerek zamanda kaydırın, tıklayıp Ses bölümünde düzenleyin (başlangıç, ses seviyesi), Delete ile silin.
- **Sesi otomatik iyileştir** (varsayılan açık): gürültü azaltma, EQ, kompresör, de-esser ve loudness zinciri her kayda uygulanır.
- **Video sesini kıs:** seslendirme sırasında videonun kendi sesi kısılır (varsayılan yaklaşık -12 dB); müzik de seslendirmenin altında kısılır.
- **Altyazı oluştur:** kaydı yazıya döker; altyazılar kliplerin altyazılarıyla aynı stilde görünür ve SRT'ye eklenir. Seslendirme altyazısı, aynı andaki klip altyazısının yerine geçer. Satırları Altyazı bölümünde (**Konuşma kaydı satırları**) düzenlenebilir.
- **Video sesiyle eşle:** ayrı kaydedilmiş konuşma için (kameranın yanında telefon ya da yaka mikrofonu) bu buton aynı konuşmayı kliplerin kendi sesinde bulur ve kaydı milisaniye hassasiyetle oraya taşır. Alkış gerekmez; kamera sesinde müzik olsa da çalışır. Kayıt cihazı kameradan önce başladıysa fazla kısım baştan kırpılır. Konuşma videonun sesinde yoksa tahmin etmek yerine bunu söyler. Sonra kamera sesini kısık tutmak için **Video sesini kıs**'ı artır.
- **Kırpma ve bölme:** timeline'da kaydın sol ya da sağ kenarını sürükle (ya da Ses bölümünde **Baştan kırp** / **Uzunluk**); kaydın geri kalanı yerinde kalır, altyazılar kelimelerinde kalır. **Playhead'de böl** (ya da kayıt Ses bölümünde seçiliyken **S**) iki kayıt yapar. Dosyadan hiçbir şey silinmez: kırpılan kısım geri getirilebilir.
- **Konuşma olarak eklenen ses dosyaları:** **Konuşma / anlatım** olarak eklenen dosya bir kayıt gibidir (aynı şerit, kısma, iyileştirme, altyazı); timeline'dan silmek dosyayı asla silmez.
- **Mikrofon** seçimi ve **Kayıtta videonun sesini kapat** (kulaklık yoksa açık bırakın, yoksa hoparlör sesi de kaydedilir).
- Kayıtlar Editify'ın kayıt klasörüne WAV olarak kaydedilir ve proje medyasına eklenir. İlk kayıtta macOS mikrofon izni ister.

## Arka plan müziği
Sağ paneldeki **Ses** bölümünden bir şarkı ekle (ya da mp3/m4a/wav/flac/ogg dosyasını pencereye sürükle). Müzik videonun tamamının altında çalar ve timeline'da yeşil bir şerit olarak görünür.

- **Konuşmada kıs (ducking):** biri konuşurken müzik otomatik kısılır, duraklamalarda geri gelir. Konuşmanın sesi müziği kontrol eder; elle ayar gerekmez. %100'de müzik konuşma sırasında ~20 dB düşer.
- **Kesimleri vuruşa oturt:** Editify şarkının vuruşlarını bulur; müzik şeridinde çizgi olarak, panelde BPM olarak gösterir. **Kesimleri vuruşa oturt** kliplerin sonunu kaydırıp kesimleri vuruşlara getirir: en yakın vuruşa ya da hızlı montaj için her 1, 2, 4 veya 8 vuruşta bir. Kırparken klip kenarları vuruşlara yapışır (serbest kırpmak için Alt). Yazılar ve sesler yerinde kalır; bu yüzden bunu onları yerleştirmeden önce yapın.
- **Ses seviyesi**, şarkının **başlangıç** noktası, **açılış/kapanış** (fade) süreleri, video daha uzunsa **başa sarma**.

Önizlemede de aynı karışım çalar. Müzik ayarları geri alınabilir ve projeyle kaydedilir.

## Çıktı formatı (9:16, 1:1, 16:9)
Üst çubuktaki **Format** menüsünden çıktının şeklini seç:

- **Orijinal:** ilk klibin şekli; farklı şekildeki klipler siyah kenarlıkla sığdırılır.
- **9:16 Dikey** (1080×1920), **1:1 Kare** (1080×1080), **16:9 Yatay** (1920×1080).

Klip çıktıdan farklı şekildeyse iki seçenek var:
- **Kırp ve doldur:** klip kareyi doldurur. Hangi bölgenin görüneceğini sağdaki klip ayarlarındaki **Kadraj** bölümünden (Sol/Orta/Sağ ya da kaydırıcı) veya **önizlemeyi fareyle sürükleyerek** seçersin. Kadraj her klip için ayrı tutulur.
- **Bulanık arka plan:** klibin tamamı görünür, boşluklar aynı videonun bulanık hâliyle dolar.

Önizleme dışa aktarmayla aynı filtreleri kullandığı için ne görüyorsan o çıkar. Altyazı boyutu da yeni kareye göre ayarlanır. Format, doldurma modu ve kadraj geri alınabilir ve projeyle birlikte kaydedilir.

## Otomatik kesme
sağdaki klip ayarlarındaki **Otomatik kesme** bölümü, konuşma videolarındaki boşlukları tek tıkla temizler:

- **Sessizlik:** bundan uzun duraklamalar kesilir (varsayılan 0.6 sn).
- **Kenar payı:** konuşmanın önünde ve arkasında bırakılan nefes payı (varsayılan 0.12 sn).
- **Dolgu seslerini de kes:** "ııı", "eee", "um", "uh" gibi tereddüt sesleri. "şey", "yani" gibi gerçek kelimelere dokunulmaz.

Nasıl çalışır: kesim noktaları sesin kendisinden (enerji seviyesinden) bulunur, bu yüzden kelimeler kırpılmaz. Klipte altyazı yoksa önce konuşma yazıya dökülür; Whisper'a dolgu seslerini de yazdıran bir yönlendirme verilir. Yalnızca dolgu sesinden oluşan ses parçaları kesilir; bir kelimeye yapışık dolgu güvenli tarafta kalıp korunur. Kesimler normal bölme/silme olarak uygulanır: tek adımda geri alınabilir (⌘Z / Ctrl+Z) ve altyazılar senkron kalır.

## Yapay zekâ kontrolü (MCP)
Yapay zekâ asistanları Editify'ı [Model Context Protocol](https://modelcontextprotocol.io) ile yönetebilir: medya ekleme, kesme, yazı ve altyazı, renk ve efekt, dışa aktarma… siz izlerken. Her değişiklik pencerede görünür ve geri alınabilir (⌘Z / Ctrl+Z), her komut bir adım.

**Açmak için:** **Proje → Yapay zekâ kontrolü (MCP)…** → "Yapay zekâ asistanlarının Editify'ı kontrol etmesine izin ver". Varsayılan olarak kapalıdır, seçim hatırlanır. Pencerede kopyalanmaya hazır kurulum satırları da vardır. Açıkken üst çubukta **● YZ** (ve çalışan komut) görünür.

**Asistanınıza ekleyin** (Editify'ın yolunu kullanın; tam satır yapay zekâ kontrolü penceresinde yazar):
- **Claude Code:** `claude mcp add editify -- "/Applications/Editify.app/Contents/MacOS/editify" mcp`
- **Claude Desktop / Cursor** (`claude_desktop_config.json` / `.cursor/mcp.json`):
  ```json
  {"mcpServers": {"editify": {"command": "C:\\Program Files\\Editify\\editify.exe", "args": ["mcp"]}}}
  ```

`editify mcp` asistanla stdin/stdout üzerinden konuşur ve komutları açık editöre iletir. Editify açık değilse ilk komut onu, o oturum için yapay zekâ kontrolü açık olarak başlatır. HTTP konuşan istemciler doğrudan `http://127.0.0.1:47160/mcp` adresine, pencerede gösterilen `Authorization: Bearer …` anahtarıyla bağlanabilir (her açılışta yeni anahtar).

**Güvenlik:** sunucu sadece bu bilgisayarda (127.0.0.1) dinler, anahtar ister ve web sayfalarından gelen istekleri reddeder. Editify'da bir pencere cevabınızı beklerken, siz kapatana kadar düzenlemeler reddedilir.

**Araçlar** (68): asistan için kurgu rehberi (zaman çizelgesinin işleyişi, iyi bir çalışma sırası, sık işler için tarifler ve çalışmayı silmeden önce sormak gibi kurallar); proje durumu ve işler; uygulama bilgisi (sürüm, kodlayıcılar, ayarlar, cevabınızı bekleyen pencereler); kabul edilen tüm seçenekler ve adları; eklemeden önce medya dosyasını okuma ve görüntülerden kareler; bir anda neyin oynadığı; dışa aktarma boyutu tahmini ve dışa aktarmayı neyin engellediği; bir klipte sesin ve duraklamaların nerede olduğu; Editify ayarlarını değiştirme; "bulunamayan dosyalar" penceresini cevaplama; yeni / aç / kaydet, geri al / yinele; medya ekleme, timeline'a video, resim içinde resim, konuşma, müzik veya logo olarak koyma; konuma gitme, oynatma, durdurma, seçme; bölme, silme, çoğaltma, taşıma, kare dondurma, işaretler; tüm klip ayarları (kırpma, hız, hız rampası ve ses keyframe'leri, ters oynatma, döndürme, ses geçişleri, ses iyileştirme, kadraj, renk, efektler, geçişler, yeşil perde); yazılar (şablonlar, tüm stil alanları, keyframe animasyonu); PiP, müzik ve konuşma kaydı ayarları, ses eşleme, seslendirme kaydı; altyazı (oluşturma, düzenleme, stil, .srt kaydetme); otomatik kesme; dışa aktarma ayarları, dışa aktarma ve iptal; arka plan işlerini bekleme; ve herhangi bir anın dışa aktarmadaki hâliyle resmini döndüren **render_frame** (asistan işini kontrol edebilsin diye).

Rehber, proje, altyazılar, işler ve uygulama durumu MCP **kaynakları** (resources) olarak da sunulur; ayrıca üç hazır **istem** (prompt) vardır: *Dikey kısa video yap*, *Konuşma videosunu temizle* ve *Kurguyu gözden geçir*.

## Kısayollar
| Tuş | İşlev |
|---|---|
| ⌘Z / ⇧⌘Z | Geri al / yinele |
| ⌘S / ⇧⌘S | Kaydet / farklı kaydet |
| ⌘O / ⌘N | Proje aç / yeni proje |
| Space | Oynat / duraklat |
| S | Playhead'de böl |
| I / O | Playhead'deki klibin giriş / çıkış noktasını ayarla |
| Delete / Backspace | Seçili klibi sil |
| ← / → | 1 kare geri / ileri (Shift ile 1 sn) |
| Home | Başa dön |
| J / K / L | 5 sn geri atla / duraklat / oynat. K basılıyken J ya da L: 1 kare geri / ileri |
| M | Playhead'e işaret koy (oradaki işareti kaldır) |
| [ / ] | Önceki / sonraki işaret |
| ⌘C / ⌘X / ⌘V | Seçili klibi (ya da kendi bölümünde seçili yazı veya PiP'i) kopyala / kes / yapıştır |
| ⌘D | Seçili klibi, yazıyı ya da PiP'i çoğalt |

## Otomatik kaydetme ve kurtarma
- Kaydedilmemiş değişiklik varsa çalışma **30 saniyede bir** otomatik saklanır. Üst çubukta "✓ otomatik kayıt: az önce" görünür.
- Daha önce kaydedilmiş projeler kendi dosyalarına kaydedilir. Bunu **Proje → Otomatik kaydet** ile kapatabilirsin; ayar hatırlanır.
- Henüz kaydedilmemiş projeler (ya da otomatik kaydetme kapalıysa her proje) uygulama veri klasöründeki bir kurtarma dosyasına yazılır. Editify çökerse, elektrik giderse ya da Dock'tan kapatılırsa, bir sonraki açılışta **"Kaydedilmemiş çalışma bulundu → Geri yükle / Sil"** sorulur. Geri yüklenen çalışma kaydedilene kadar "kaydedilmemiş" sayılır.
- Kaydedip ya da "Kaydetme" deyip çıktığında kurtarma dosyası silinir. Açık her pencerenin kendi dosyası vardır, bu yüzden iki pencere birbirininkine dokunmaz; birden fazlası yarım kaldıysa "Sil" sıradakine geçer, kalanlar sonraki açılışta sorulur.

## Taşınan dosyalar
Bir proje açıldığında bazı dosyaları bulunamazsa (taşınmış ya da silinmiş) **Bulunamayan dosyalar** penceresi açılır: her dosya için **Bul…** ile yerini gösterin ya da **Klasörde ara…** ile bir klasörde (alt klasörler dahil) aynı adlı dosyaları otomatik bulun, sonra **Uygula**. Proje bulunan dosyalarla yeniden açılır; yeni yolları dosyaya yazmak için projeyi kaydedin. Proje dosyasının yanındaki aynı adlı dosyalar zaten otomatik bulunur.

## Proje dosyası
`.editify` dosyası yalnızca düzenleme kararlarını tutan küçük bir JSON'dur: medya yolları, giriş/çıkış, hız, sessiz, döndürme, ses iyileştirme. Medya bilgisi açılışta yeniden okunur, ses analizi de otomatik olarak yeniden yapılır. Bir video kaydedilen yolda bulunamazsa proje dosyasının yanındaki aynı adlı dosya denenir; o da yoksa açılışta hangi kliplerin eksik olduğu gösterilir.

## Kaynaktan derleme
Gerekenler: Rust (rustup), cmake (whisper.cpp derlemesi için); macOS'ta Xcode Command Line Tools, Windows'ta Visual Studio Build Tools, Linux'ta clang ve ALSA başlıkları (Debian/Ubuntu: `sudo apt install build-essential cmake clang libclang-dev pkg-config libasound2-dev libxkbcommon-dev`).

```bash
# macOS
./scripts/build-ffmpeg-macos.sh      # LGPL ffmpeg'i vendor/ altına derler (bir kez)
cargo run --release
./scripts/package-macos.sh           # dist/Editify-<sürüm>-macos-arm64.dmg
```
```powershell
# Windows
./scripts/fetch-ffmpeg-windows.ps1   # LGPL ffmpeg'i vendor/ altına indirir (bir kez)
cargo run --release
./scripts/package-windows.ps1        # dist/ altına kurulum .exe ve portable .zip
```
```bash
# Linux
./scripts/fetch-ffmpeg-linux.sh      # statik LGPL ffmpeg'i vendor/ altına indirir (bir kez)
cargo run --release
./scripts/package-linux.sh           # dist/ altına .AppImage, .deb ve .tar.gz
```
Branch'ler: geliştirme `dev`'e gider (oraya push CI çalıştırmaz; elle derlemek için Actions → build → Run workflow). `dev`'den `main`'e pull request açın: üç platformda derlenip test edilir, paketler o çalıştırmadan indirilebilir. Merge edildiğinde GitHub Actions yeniden derleyip test eder ve `Cargo.toml`'daki sürüm için (etiket `v<sürüm>`) `docs/release-notes/v<sürüm>.md` notlarıyla bir Release yayınlar. O sürüm zaten yayınlandıysa hiçbir şey yayınlanmaz; önce `Cargo.toml`, `packaging/macos.toml`, `packaging/windows.toml` ve `packaging/linux.toml`'daki sürümü artırın.

Sadece web sitesini, dokümanları ya da README'leri değiştiren PR ve merge'lerde macOS/Windows/Linux derlemeleri atlanır (`scripts/app-changed.sh` karar verir; atlanan kontroller geçmiş sayılır).

Web sitesi: `site/` klasöründeki tanıtım sayfası (düz HTML, CSS ve JS, sunucu yok) `main`'de `site/` değiştiğinde `.github/workflows/pages.yml` ile GitHub Pages'e yayınlanır. Yerelde görmek için: `python3 -m http.server -d site`.

İmzalama: sertifikalar depoya secret olarak eklenene kadar macOS'ta ad hoc imzalı, Windows'ta imzasızdır; eklenince CI otomatik imzalar (ve notarize eder). Bkz. `docs/signing.md`.

## Lisanslar
Editify MIT lisanslıdır (`LICENSE`). Editify ile birlikte gelen üçüncü taraf bileşenler: FFmpeg (LGPL, GPL bileşen içermez), whisper.cpp (MIT), Whisper modeli (MIT), Montserrat fontu (OFL). Ayrıntılar `LICENSES/THIRD-PARTY.md` dosyasında; paketlerde `licenses/` klasöründe.

## Yapı
```
src/
  main.rs          pencere kurulumu
  app.rs           uygulama durumu, oynatma döngüsü, kısayollar, dışa aktarma penceresi
  project.rs       Clip/Project modeli, timeline ↔ kaynak zaman eşlemesi, bölme
  history.rs       geri al / yinele geçmişi
  project_file.rs  .editify kaydetme / açma
  file_actions.rs  yeni/aç/kaydet, geri al, otomatik kayıt, kaydedilmemiş değişiklik uyarısı
  autosave.rs      kurtarma dosyası ve kalıcı ayarlar
  library.rs       genel kütüphane: dosyaları taşıyarak saklama, listeleme, silme
  media_bin.rs     proje medyası ve kütüphane için arka planda bilgi + önizleme resmi
  ui/theme.rs      açık / koyu tema ve temaya bağlı renkler
  i18n.rs          arayüz dili: her metin Türkçe/İngilizce çift olarak yazılır (l(), t!())
  util.rs          gömülü ffmpeg'i bulma, platform yardımcıları, zaman biçimlendirme
  media/probe.rs   ffprobe ile süre, boyut, fps, ses bilgisi
  media/decoder.rs önizleme kareleri (ffmpeg → ham RGBA)
  media/audio.rs   önizleme sesi: tüm timeline tek akış, oynatma saati (çalınan ses örnekleri)
  media/export.rs  filter_complex üretimi ve dışa aktarma işi
  media/enhance.rs otomatik ses iyileştirme: analiz + filtre zinciri
  cli.rs           `editify enhance` komutu
  mcp/             yapay zekâ kontrolü: MCP protokolü, yerel HTTP sunucusu, `editify mcp` stdio köprüsü, araçlar
  captions.rs      altyazı ve otomatik kesme işleri (arka planda), önizleme katmanı, SRT
  autocut.rs       otomatik kesme: ses adacıkları, dolgu sesi tespiti, kesim planı
  subtitles/       Whisper modeli ve yazıya dökme, satır bölme, stil, çizici
  media/encoder.rs platforma göre H.264 kodlayıcı seçimi
  media/color.rs   HDR (HLG/PQ) → SDR dönüşümü (3D LUT)
  media/framing.rs çıktı formatı, kırpma / bulanık arka plan filtreleri
  media/music.rs   arka plan müziği: seviye, fade, konuşmada kısma (ducking)
  media/waveform.rs timeline dalga formları için ses tepe değerleri
  media/effects.rs video efektleri (ffmpeg filtreleri, çerçeveye göre ölçekli)
  media/grade.rs   renk görünümleri ve ayarları (3D LUT), vinyet
  media/recorder.rs mikrofon kaydı (WAV)
  keyframes.rs     keyframe izleri: yumuşak geçişli değer eğrisi, ffmpeg ifadesine çevirme
  pip.rs           resim içinde resim: şekil maskesi, kenarlık, yerleşim, ses
  voiceover.rs     seslendirme kayıtları: miksaj, video sesini kısma
  media/chroma.rs  yeşil/mavi perde: anahtar filtreleri, yeni arka plan, perde rengi ölçümü
  media/beats.rs   müziğin vuruşlarını bulma (ani ses artışları, tempo, dinamik programlama)
  media/transition.rs klipler arası geçişler (xfade ile aynı karıştırma formülleri)
  sfx.rs           ses efektleri: üretilen yerleşik sesler, miksaj, kurguya göre ekleme
  stickers.rs      hazır çıkartmalar (şekillerden çizilir)
  progress_bar.rs  video oynadıkça dolan çubuk
  titles.rs        yazılar: model, çizim, animasyon, dışa aktarma filtresi
  ui/              üst bar + önizleme, sol menü + bölüm panelleri, timeline + araç çubuğu, inspector, ikonlar
```

## Testler
Elle test listesi: [docs/manual-test-checklist.tr.md](docs/manual-test-checklist.tr.md).

```bash
cargo test                 # birim testleri
cargo test -- --ignored    # uçtan uca: dışa aktarma, ses iyileştirme, altyazılı export,
                           # geçişlerde önizleme = dışa aktarma, yazılı export,
                           # Türkçe/İngilizce yazıya dökme (macOS, model indirilmiş olmalı)
```
