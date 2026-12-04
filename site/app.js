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
    "hero.eyebrow": "Ücretsiz · Açık kaynak (MIT) · Abonelik yok · macOS, Windows ve Linux",
    "hero.title": "Basit, <span class=\"hl\">ücretsiz</span> ve açık kaynak video editörü.",
    "hero.lead": "Editify, macOS, Windows ve Linux için basit bir video editörü: kliplerini kes, otomatik altyazı ekle, sesi temizle ve dışa aktar. Hesap yok, abonelik yok, filigran yok. ffmpeg ve konuşma tanıma içinde gelir; videoların kendi bilgisayarında işlenir.",
    "cta.mac": "macOS için indir",
    "cta.mac.sub": "Apple Silicon · .dmg",
    "cta.win": "Windows için indir",
    "cta.win.sub": "64 bit · kurulum .exe",
    "cta.linux": "Linux için indir",
    "cta.linux.sub": "64 bit · AppImage",
    "cta.other": "Linux, taşınabilir .zip ve diğer indirmeler",
    "hero.support": "Editify ücretsiz ve açık kaynak. İşine yaradıysa destek olabilir ya da yıldız verebilirsin:",
    "hero.star": "GitHub'da yıldız ver",
    "meta.loading": "Son sürüm",
    "meta.version": "Sürüm {v}",
    "shot.alt": "Editify penceresi: solda Medya, Ses, Yazı ve Altyazı menüsü ve açık bölümün paneli, ortada başlık ve altyazılı video önizlemesi, sağda klip ayarları, altta araç çubuğu ile klipler, başlık, konuşma kaydı ve müzik olan timeline.",
    "features.title": "Neler yapabilirsin",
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
    "f.text.d": "Yedi yazı tipiyle metin, stiller ve hazır şablonlar, logo ve filigran. Bunları keyframe ile canlandırabilirsin.",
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
    "dl.linux.req": "64 bit; Ubuntu 22.04, Debian 12, Fedora 36 ya da daha yenisi",
    "dl.linux.btn": "AppImage indir",
    "dl.linux.deb": "Debian / Ubuntu için .deb",
    "dl.linux.tgz": ".tar.gz",
    "fr.title": "İlk açılış: “tanımlanmamış geliştirici” uyarısı",
    "fr.intro": "Editify henüz ücretli bir geliştirici sertifikasıyla imzalı değil; bu yüzden sistemin açmadan önce bir kez sorar:",
    "fr.mac": "<strong>macOS:</strong> Editify'ı aç, uyarıyı kapat, sonra Sistem Ayarları → Gizlilik ve Güvenlik'te “Editify engellendi” yanındaki <strong>Yine de Aç</strong>'a tıkla.",
    "fr.win": "<strong>Windows:</strong> SmartScreen uyarısında <strong>Ek bilgi → Yine de çalıştır</strong>'a tıkla.",
    "fr.linux": "<strong>Linux:</strong> uyarı çıkmaz, ama AppImage'ı bir kez çalıştırılabilir yapman gerekir: sağ tık → Özellikler → program olarak çalıştırmaya izin ver (ya da <code>chmod +x</code>). .deb, <code>sudo apt install ./Editify-….deb</code> ile kurulur.",
    "fr.model": "İlk altyazıyı oluştururken konuşma modeli (~550 MB) bir kez indirilir. Sonrasında her şey internetsiz çalışır.",
    "dl.all": "Tüm sürümler ve sürüm notları",
    "sup.title": "Ücretsiz ve açık kaynak",
    "sup.text": "Editify MIT lisanslı ve açık geliştiriliyor. İşine yaradıysa bir kahve ısmarlayabilir, ya da GitHub'da projeye yıldız verip hata bildirebilirsin.",
    "sup.bmc": "Bana bir kahve ısmarla",
    "sup.gh": "GitHub'da gör",
    "foot.made": "Rust, egui, ffmpeg ve Whisper ile yapıldı.",
    "size": "{size} MB",
    "theme.toLight": "Açık temaya geç",
    "theme.toDark": "Koyu temaya geç",
  };

  // ---------- language ----------
  const EN = {};
  const textNodes = document.querySelectorAll("[data-i18n]");
  textNodes.forEach((el) => { EN[el.dataset.i18n] = el.innerHTML; });
  document.querySelectorAll("[data-i18n-alt]").forEach((el) => { EN[el.dataset.i18nAlt] = el.alt; });
  Object.assign(EN, {
    "meta.version": "Version {v}",
    "size": "{size} MB",
    "theme.toLight": "Switch to light theme",
    "theme.toDark": "Switch to dark theme",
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
    applyTheme();
  }

  document.querySelector(".lang").addEventListener("click", () => {
    lang = lang === "tr" ? "en" : "tr";
    localStorage.setItem("editify-lang", lang);
    applyLang();
  });

  // ---------- theme ----------
  // First visit: the system's theme. The header button picks light or dark
  // and remembers it (applied before paint by the inline script in <head>).
  const systemDark = matchMedia("(prefers-color-scheme: dark)");
  const effectiveTheme = () =>
    document.documentElement.dataset.theme || (systemDark.matches ? "dark" : "light");

  function applyTheme() {
    const theme = effectiveTheme();
    const chosen = document.documentElement.dataset.theme;
    // The screenshot follows the page: a chosen theme overrides the system one.
    document.getElementById("shot-light").media = chosen
      ? (chosen === "light" ? "all" : "not all")
      : "(prefers-color-scheme: light)";
    const btn = document.querySelector(".theme");
    btn.setAttribute("aria-label", theme === "dark" ? t("theme.toLight") : t("theme.toDark"));
    btn.title = btn.getAttribute("aria-label");
  }

  document.querySelector(".theme").addEventListener("click", () => {
    const next = effectiveTheme() === "dark" ? "light" : "dark";
    document.documentElement.dataset.theme = next;
    try { localStorage.setItem("editify-theme", next); } catch { /* private mode */ }
    applyTheme();
  });
  systemDark.addEventListener("change", applyTheme);

  // ---------- downloads ----------
  // Which system the visitor is on; "" when we can't tell (phones, ChromeOS).
  const ua = navigator.userAgent;
  const os = /Windows/i.test(ua) ? "win"
    : /Macintosh|Mac OS X/i.test(ua) && !/iPhone|iPad/i.test(ua) ? "mac"
    : /Linux/i.test(ua) && !/Android|CrOS/i.test(ua) ? "linux" : "";

  let release = null; // { version, dmg, exe, zip, appimage, deb, tgz } with {url, size}

  function renderDownloads() {
    // The visitor's own system goes first and is the suggested card below.
    const cta = document.querySelector(".hero-cta");
    cta.classList.toggle("win-first", os === "win");
    // The hero's Linux button shows only on Linux, first.
    document.getElementById("hero-linux").hidden = os !== "linux";
    if (os) document.getElementById(`dl-${os}`).classList.add("suggested");

    if (!release) return;
    document.getElementById("version-line").textContent = t("meta.version", { v: release.version });
    const set = (ids, sizeId, asset) => {
      if (!asset) return;
      ids.forEach((id) => { document.getElementById(id).href = asset.url; });
      if (sizeId) document.getElementById(sizeId).textContent = t("size", { size: (asset.size / 1048576).toFixed(0) });
    };
    set(["dl-dmg", "hero-mac"], "size-dmg", release.dmg);
    set(["dl-exe", "hero-win"], "size-exe", release.exe);
    set(["dl-zip"], null, release.zip);
    set(["dl-appimage", "hero-linux"], "size-appimage", release.appimage);
    set(["dl-deb"], null, release.deb);
    set(["dl-tgz"], null, release.tgz);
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
        appimage: find("-linux-x64.AppImage"),
        deb: find("-linux-x64.deb"),
        tgz: find("-linux-x64.tar.gz"),
      };
      renderDownloads();
    } catch {
      // Offline or rate-limited: the links already point at the releases page.
    }
  }

  // Star count on the GitHub pill (left out if GitHub can't be reached).
  async function loadStars() {
    try {
      const res = await fetch(`https://api.github.com/repos/${REPO}`, { headers: { Accept: "application/vnd.github+json" } });
      if (!res.ok) return;
      const { stargazers_count: n } = await res.json();
      if (typeof n !== "number") return;
      const el = document.getElementById("star-count");
      el.textContent = `★ ${n}`;
      el.hidden = false;
    } catch {
      // No count; the button still works.
    }
  }

  applyLang();
  loadRelease();
  loadStars();
})();
