//! Interface language: English (default) or Turkish.
//!
//! Every user-facing text is written as a Turkish/English pair right where it
//! is used — `l("Kaydet", "Save")`, or `t!("{n} klip", "{n} clips")` for
//! formatted text — so a translation can never go missing.

use std::sync::atomic::{AtomicBool, Ordering};

use serde::{Deserialize, Serialize};

/// English unless the user picks Turkish (or "system" on a Turkish system).
static ENGLISH: AtomicBool = AtomicBool::new(true);

/// The user's choice in Project → Language (English by default).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum UiLanguage {
    /// Follow the system: Turkish on Turkish systems, English elsewhere.
    Auto,
    Turkish,
    #[default]
    English,
}

impl UiLanguage {
    pub const ALL: [UiLanguage; 3] = [Self::English, Self::Turkish, Self::Auto];

    pub fn label(self) -> &'static str {
        match self {
            Self::Auto => l("Sistem dili", "System language"),
            Self::Turkish => "Türkçe",
            Self::English => "English",
        }
    }
}

/// Whether a system locale such as `tr-TR` or `tr_TR.UTF-8` is Turkish.
fn is_turkish_locale(locale: &str) -> bool {
    let l = locale.to_ascii_lowercase();
    l == "tr" || l.starts_with("tr-") || l.starts_with("tr_")
}

/// Switches the interface language.
pub fn apply(choice: UiLanguage) {
    let english = match choice {
        UiLanguage::Auto => !sys_locale::get_locale().is_some_and(|l| is_turkish_locale(&l)),
        UiLanguage::Turkish => false,
        UiLanguage::English => true,
    };
    ENGLISH.store(english, Ordering::Relaxed);
}

/// True when the interface is in English.
pub fn en() -> bool {
    ENGLISH.load(Ordering::Relaxed)
}

/// Picks the text for the current language.
pub fn l(tr: &'static str, en: &'static str) -> &'static str {
    if self::en() { en } else { tr }
}

/// The English plural ending for a count: `t!("{n} klip", "{n} clip{ps}")`
/// with `let ps = plural_s(n);` (Turkish nouns don't change after a number).
pub fn plural_s(n: usize) -> &'static str {
    if n == 1 { "" } else { "s" }
}

/// Colour names in the palettes, which are stored in Turkish.
pub fn color_name(tr: &'static str) -> &'static str {
    if !en() {
        return tr;
    }
    match tr {
        "Beyaz" => "White",
        "Siyah" => "Black",
        "Sarı" => "Yellow",
        "Yeşil" => "Green",
        "Pembe" => "Pink",
        "Mavi" => "Blue",
        "Turuncu" => "Orange",
        "Mor" => "Purple",
        other => other,
    }
}

/// `format!` in the current language: `t!("{n} klip", "{n} clips")`.
/// Both texts get the same arguments.
#[macro_export]
macro_rules! t {
    ($tr:literal, $en:literal $(, $arg:expr)* $(,)?) => {
        if $crate::i18n::en() {
            format!($en $(, $arg)*)
        } else {
            format!($tr $(, $arg)*)
        }
    };
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn english_plurals_follow_the_count() {
        let msg = |n: usize| {
            let ps = plural_s(n);
            format!("{n} clip{ps}")
        };
        assert_eq!(msg(1), "1 clip");
        assert_eq!(msg(0), "0 clips");
        assert_eq!(msg(2), "2 clips");
    }

    #[test]
    fn detects_turkish_locales() {
        for l in ["tr", "tr-TR", "tr_TR.UTF-8", "TR-tr"] {
            assert!(is_turkish_locale(l), "{l}");
        }
        for l in ["en-US", "de-DE", "trk", ""] {
            assert!(!is_turkish_locale(l), "{l}");
        }
    }

    #[test]
    fn picks_the_pair_for_the_language() {
        // Tests run in parallel, so the global switch is left alone; the
        // default is English.
        let n = 3;
        assert_eq!(UiLanguage::default(), UiLanguage::English);
        assert_eq!(l("Kaydet", "Save"), "Save");
        assert_eq!(crate::t!("{n} klip", "{n} clips"), "3 clips");
        assert_eq!(color_name("Sarı"), "Yellow");
    }

    /// String literals in `src` (outside comments), with their start offsets.
    fn literals(src: &str) -> Vec<(usize, String)> {
        let b = src.as_bytes();
        let mut out = Vec::new();
        let mut i = 0;
        while i < b.len() {
            match b[i] {
                b'/' if b.get(i + 1) == Some(&b'/') => {
                    i = src[i..].find('\n').map_or(b.len(), |n| i + n);
                }
                b'\'' => {
                    // A char literal ('x', '\n', 'ğ') or a lifetime.
                    let rest = &src[i + 1..];
                    let mut chars = rest.char_indices();
                    match chars.next() {
                        Some((_, '\\')) => {
                            i += 1 + rest[1..].find('\'').map_or(rest.len(), |n| n + 2);
                        }
                        Some((_, c)) if rest[c.len_utf8()..].starts_with('\'') => {
                            i += 2 + c.len_utf8();
                        }
                        _ => i += 1,
                    }
                }
                b'r' if (i == 0 || !(b[i - 1].is_ascii_alphanumeric() || b[i - 1] == b'_'))
                    && matches!(b.get(i + 1), Some(b'"') | Some(b'#')) =>
                {
                    let hashes = src[i + 1..].bytes().take_while(|&c| c == b'#').count();
                    let open = i + 1 + hashes;
                    if b.get(open) != Some(&b'"') {
                        i += 1;
                        continue;
                    }
                    let close = format!("\"{}", "#".repeat(hashes));
                    let end = src[open + 1..]
                        .find(&close)
                        .map_or(b.len(), |n| open + 1 + n);
                    out.push((i, src[open + 1..end].to_string()));
                    i = end + close.len();
                }
                b'"' => {
                    let mut j = i + 1;
                    while j < b.len() && b[j] != b'"' {
                        j += if b[j] == b'\\' { 2 } else { 1 };
                    }
                    out.push((i, src[i + 1..j.min(b.len())].to_string()));
                    i = j + 1;
                }
                _ => i += 1,
            }
        }
        out
    }

    /// Every Turkish text in the interface code sits in an `l()` / `t!()`
    /// pair with an English version. Speech-recognition word lists and
    /// palette names (translated by `color_name`) are the known exceptions.
    #[test]
    fn no_turkish_text_without_english() {
        const TURKISH: &str = "çğıöşüÇĞİÖŞÜ";
        const ALLOWED: &[&str] = &[
            // Filler words and letters for speech recognition / casing.
            "ıh",
            "hım",
            "ım",
            "eıaoöuü",
            "ğĞşŞıİöÖüÜçÇ",
            "İ",
            "Ee, şey",
            // Palette names, shown through color_name().
            "Sarı",
            "Yeşil",
        ];
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
        let mut files = vec![root.clone()];
        let mut missing = Vec::new();
        while let Some(p) = files.pop() {
            if p.is_dir() {
                files.extend(std::fs::read_dir(&p).unwrap().map(|e| e.unwrap().path()));
                continue;
            }
            if p.extension().is_none_or(|e| e != "rs") || p.ends_with("i18n.rs") {
                continue;
            }
            let text = std::fs::read_to_string(&p).unwrap();
            let code = text.split("\n#[cfg(test)]").next().unwrap();
            let lits = literals(code);
            let opens_pair = |at: usize| {
                let before = code[..at].trim_end();
                before.ends_with("l(") || before.ends_with("t!(")
            };
            for (k, (at, lit)) in lits.iter().enumerate() {
                let at = *at;
                if !lit.chars().any(|c| TURKISH.contains(c)) {
                    continue;
                }
                if ALLOWED.iter().any(|a| lit.starts_with(a)) || opens_pair(at) {
                    continue;
                }
                // The English half of a pair (it may quote Turkish words).
                if let Some((prev, prev_lit)) = k.checked_sub(1).map(|j| &lits[j])
                    && opens_pair(*prev)
                    && code[prev + prev_lit.len() + 2..at].trim() == ","
                {
                    continue;
                }
                let line = code[..at].matches('\n').count() + 1;
                missing.push(format!("{}:{line}: {lit}", p.display()));
            }
        }
        assert!(
            missing.is_empty(),
            "texts without English:\n{}",
            missing.join("\n")
        );
    }
}
