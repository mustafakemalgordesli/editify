# Editify

Rust + egui ile yazılmış minimal bir video editörü. Video çözme/kodlama işini sistemdeki `ffmpeg` / `ffprobe` yapar.

## Gereksinimler
- Rust (rustup): `brew install rustup && rustup default stable`
  (Homebrew rustup keg-only'dir: `export PATH=/opt/homebrew/opt/rustup/bin:$PATH`)
- ffmpeg: `brew install ffmpeg`

## Çalıştırma
```bash
cargo run --release
```

## Özellikler
- Video ekleme (buton ya da sürükle-bırak), önizleme, sesli oynatma, zaman çubuğunda gezinme
- Kırpma: klip başına giriş/çıkış noktası
- Timeline: birden çok klibi sıralama (sürükle ya da ◀/▶), playhead'de bölme, silme
- Klip başına hız (0.25x–4x), sesi kapatma, 90° döndürme
- Otomatik ses iyileştirme (klip başına, aşağıya bakın)
- Geri al / yinele (100 adım). Bir sürükleme ya da kaydırıcı hareketi tek adım sayılır.
- Projeyi `.editify` dosyası olarak kaydetme ve açma. Kaydedilmemiş değişiklik varsa pencere başlığında `•` görünür; yeni proje açarken, başka proje açarken ya da çıkarken sorulur.
- MP4 olarak dışa aktarma (H.264 + AAC). İlerleme çubuğu ve iptal düğmesi var.
  Çıkış çözünürlüğü ve FPS ilk klipten alınır; diğer klipler siyah kenarlıklarla bu boyuta oturtulur.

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

## Proje dosyası
`.editify` dosyası yalnızca düzenleme kararlarını tutan küçük bir JSON'dur: medya yolları, giriş/çıkış, hız, sessiz, döndürme, ses iyileştirme. Medya bilgisi açılışta yeniden okunur, ses analizi de otomatik olarak yeniden yapılır. Bir video kaydedilen yolda bulunamazsa proje dosyasının yanındaki aynı adlı dosya denenir; o da yoksa açılışta hangi kliplerin eksik olduğu gösterilir.

## Yapı
```
src/
  main.rs          pencere kurulumu
  app.rs           uygulama durumu, oynatma döngüsü, kısayollar, dışa aktarma penceresi
  project.rs       Clip/Project modeli, timeline ↔ kaynak zaman eşlemesi, bölme
  history.rs       geri al / yinele geçmişi
  project_file.rs  .editify kaydetme / açma
  file_actions.rs  yeni/aç/kaydet, geri al, kaydedilmemiş değişiklik uyarısı
  util.rs          ffmpeg yolu bulma, zaman biçimlendirme
  media/probe.rs   ffprobe ile süre, boyut, fps, ses bilgisi
  media/decoder.rs önizleme kareleri (ffmpeg → ham RGBA)
  media/audio.rs   önizleme sesi (ffmpeg → f32 PCM → rodio)
  media/export.rs  filter_complex üretimi ve dışa aktarma işi
  media/enhance.rs otomatik ses iyileştirme: analiz + filtre zinciri
  cli.rs           `editify enhance` komutu
  ui/              üst bar + önizleme, timeline, inspector
```

## Testler
```bash
cargo test                 # birim testleri
cargo test -- --ignored    # gerçek ffmpeg ile uçtan uca dışa aktarma testleri (iyileştirmeli dahil)
```
