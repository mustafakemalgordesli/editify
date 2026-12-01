// Editify landing page: language switch (English / Turkish) and download
// links read from the latest GitHub release. Everything runs in the browser;
// if GitHub can't be reached, the buttons keep pointing at the releases page.
(() => {
  "use strict";

  const REPO = "mustafakemalgordesli/editify";
  const LATEST_API = `https://api.github.com/repos/${REPO}/releases/latest`;

  // Turkish texts. English is what the HTML contains, read back from the page.
  const TR = {
    "skip": "İçeriğe geç",
    "nav.features": "Özellikler",
    "nav.download": "İndir",
    "hero.eyebrow": "%100 ücretsiz · Reklam, filigran ve abonelik yok · macOS ve Windows",
    "hero.title": "Her şeyi tek uygulamada yapan <span class=\"hl\">ücretsiz</span> video editörü.",
    "hero.lead": "Editify; otomatik altyazı, ses iyileştirme ve hızlı, güzel bir video için gereken her şeyi sunan basit bir video editörü. Bir kez kurman yeterli: ffmpeg ve konuşma tanıma içinde gelir, ayrıca bir araç kurman gerekmez. Her şey bilgisayarında çalışır; hesap yok, yükleme yok, filigran yok.",
    "cta.generic": "Editify'ı indir",
    "cta.mac": "macOS için indir",
    "cta.win": "Windows için indir",
    "cta.other": "Diğer indirmeler",
    "meta.loading": "Son sürüm",
    "meta.version": "Sürüm {v}",
    "shot.alt": "Editify penceresi: solda medya, ortada başlık ve altyazılı video önizlemesi, sağda ayarlar, altta klipler, başlık, konuşma kaydı ve müzik olan timeline.",
    "features.title": "Hızlı ve şık bir video için her şey",
    "f.subs.t": "Otomatik altyazı",
    "f.subs.d": "Türkçe ve İngilizce konuşma tek tıkla altyazıya dönüşür; istersen kelime kelime belirir, söylenen kelime renklenir. SRT olarak da kaydedebilirsin.",
    "f.audio.t": "Temiz ses",
    "f.audio.d": "Konuşma için gürültü azaltma, EQ, kompresör ve ses seviyesi otomatik uygulanır. Arka plan müziği biri konuşunca kendiliğinden kısılır.",
    "f.sync.t": "Ayrı sesi eşle",
    "f.sync.d": "Sesini telefonla ya da yaka mikrofonuyla mı kaydettin? Tek buton onu kamera sesine milisaniye hassasiyetle oturtur. Alkış gerekmez.",
    "f.speed.t": "Hız rampası, ters oynatma, dondurma",
    "f.speed.d": "Önemli anda yumuşak ağır çekim, klibi tersten oynatma ya da kareyi dondurma; ses hep uyumlu kalır.",
    "f.look.t": "Geçişler, renk ve efektler",
    "f.look.d": "18 geçiş, renk görünümleri ve ayarları, efektler, yeşil perde kaldırma ve resim içinde resim.",
    "f.text.t": "Başlıklar ve şablonlar",
    "f.text.d": "Yedi yazı tipiyle metin, stiller ve hazır şablonlar, logo ve filigran. Her şeyi keyframe ile canlandırabilirsin.",
    "f.vo.t": "Seslendirme ve otomatik kesme",
    "f.vo.d": "Videonun üzerine anlatım kaydet; uzun sessizlikleri ve dolgu seslerini otomatik kes.",
    "f.export.t": "Her ekrana hazır",
    "f.export.d": "Reels ve Shorts için 9:16, kare ya da 16:9; 720p'den 4K'ya dışa aktar. Önizlemede ne görüyorsan o çıkar.",
    "f.private.t": "Gizlilik öncelikli",
    "f.private.d": "Konuşma tanıma (Whisper) ve tüm düzenleme bilgisayarında çalışır. Videoların hiçbir yere gitmez, internetsiz de çalışır.",
    "dl.title": "İndir",
    "dl.sub": "Ücretsiz; ffmpeg ve konuşma tanıma içinde gelir. Başka bir şey kurman gerekmez.",
    "dl.mac.req": "Apple Silicon (M1 ve sonrası), macOS 12+",
    "dl.mac.btn": ".dmg indir",
    "dl.win.req": "Windows 10 ya da 11, 64 bit",
    "dl.win.btn": "Kurulum dosyasını indir",
    "dl.win.zip": "ya da taşınabilir .zip (kurulumsuz)",
    "fr.title": "İlk açılış: “tanımlanmamış geliştirici” uyarısı",
    "fr.intro": "Editify henüz ücretli bir geliştirici sertifikasıyla imzalı değil; bu yüzden sistemin açmadan önce bir kez sorar:",
    "fr.mac": "<strong>macOS:</strong> Editify'ı aç, uyarıyı kapat, sonra Sistem Ayarları → Gizlilik ve Güvenlik'te “Editify engellendi” yanındaki <strong>Yine de Aç</strong>'a tıkla.",
    "fr.win": "<strong>Windows:</strong> SmartScreen uyarısında <strong>Ek bilgi → Yine de çalıştır</strong>'a tıkla.",
    "fr.model": "İlk altyazıyı oluştururken konuşma modeli (~550 MB) bir kez indirilir. Sonrasında her şey internetsiz çalışır.",
    "dl.all": "Tüm sürümler ve sürüm notları",
    "sup.title": "Ücretsiz ve açık kaynak",
    "sup.text": "Editify MIT lisanslı ve açık geliştiriliyor. İşine yaradıysa bir kahve ısmarlayabilir, ya da GitHub'da projeye yıldız verip hata bildirebilirsin.",
    "sup.bmc": "Bana bir kahve ısmarla",
    "sup.gh": "GitHub'da gör",
    "foot.made": "Rust, egui, ffmpeg ve Whisper ile yapıldı.",
    "size": "{size} MB",
  };

  // ---------- language ----------
  const EN = {};
  const textNodes = document.querySelectorAll("[data-i18n]");
  textNodes.forEach((el) => { EN[el.dataset.i18n] = el.innerHTML; });
  document.querySelectorAll("[data-i18n-alt]").forEach((el) => { EN[el.dataset.i18nAlt] = el.alt; });
  Object.assign(EN, {
    "cta.mac": "Download for macOS",
    "cta.win": "Download for Windows",
    "meta.version": "Version {v}",
    "size": "{size} MB",
  });

  let lang = localStorage.getItem("editify-lang")
    || ((navigator.language || "").toLowerCase().startsWith("tr") ? "tr" : "en");

  const t = (key, vars = {}) => {
    const s = (lang === "tr" ? TR : EN)[key] ?? EN[key] ?? key;
    return s.replace(/\{(\w+)\}/g, (_, k) => vars[k] ?? "");
  };

  function applyLang() {
    document.documentElement.lang = lang;
    textNodes.forEach((el) => { el.innerHTML = t(el.dataset.i18n); });
    document.querySelectorAll("[data-i18n-alt]").forEach((el) => { el.alt = t(el.dataset.i18nAlt); });
    const btn = document.querySelector(".lang");
    btn.textContent = lang === "tr" ? "EN" : "TR";
    btn.setAttribute("aria-label", lang === "tr" ? "Switch to English" : "Türkçeye geç");
    renderDownloads();
  }

  document.querySelector(".lang").addEventListener("click", () => {
    lang = lang === "tr" ? "en" : "tr";
    localStorage.setItem("editify-lang", lang);
    applyLang();
  });

  // ---------- downloads ----------
  // Which system the visitor is on; "" when we can't tell (phones, Linux).
  const ua = navigator.userAgent;
  const os = /Windows/i.test(ua) ? "win"
    : /Macintosh|Mac OS X/i.test(ua) && !/iPhone|iPad/i.test(ua) ? "mac" : "";

  let release = null; // { version, dmg, exe, zip } with {url, size}

  function renderDownloads() {
    const main = document.getElementById("cta-main");
    const label = document.getElementById("cta-label");
    if (os === "mac") label.textContent = t("cta.mac");
    else if (os === "win") label.textContent = t("cta.win");
    else label.textContent = t("cta.generic");
    if (os) document.getElementById(os === "mac" ? "dl-mac" : "dl-win").classList.add("suggested");

    if (!release) return;
    document.getElementById("version-line").textContent = t("meta.version", { v: release.version });
    const set = (id, sizeId, asset) => {
      if (!asset) return;
      document.getElementById(id).href = asset.url;
      if (sizeId) document.getElementById(sizeId).textContent = t("size", { size: (asset.size / 1048576).toFixed(0) });
    };
    set("dl-dmg", "size-dmg", release.dmg);
    set("dl-exe", "size-exe", release.exe);
    set("dl-zip", null, release.zip);
    const direct = os === "mac" ? release.dmg : os === "win" ? release.exe : null;
    if (direct) main.href = direct.url;
    else main.href = "#download";
  }

  async function loadRelease() {
    try {
      const res = await fetch(LATEST_API, { headers: { Accept: "application/vnd.github+json" } });
      if (!res.ok) return;
      const data = await res.json();
      const find = (suffix) => {
        const a = (data.assets || []).find((x) => x.name.endsWith(suffix));
        return a ? { url: a.browser_download_url, size: a.size } : null;
      };
      release = {
        version: String(data.tag_name || "").replace(/^v/, ""),
        dmg: find("-macos-arm64.dmg"),
        exe: find("-windows-x64-setup.exe"),
        zip: find("-windows-x64-portable.zip"),
      };
      renderDownloads();
    } catch {
      // Offline or rate-limited: the links already point at the releases page.
    }
  }

  applyLang();
  loadRelease();
})();
