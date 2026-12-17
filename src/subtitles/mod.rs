//! Automatic subtitles: speech recognition (Whisper), grouping words into
//! captions, styling and rendering.
//!
//! Captions belong to a clip and use the clip's *source* time, like trims do,
//! so trimming, speed changes and reordering keep them in sync.

pub mod align;
pub mod model;
pub mod render;
pub mod segment;
pub mod style;
pub mod transcribe;

use crate::i18n::l;
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Word {
    pub text: String,
    /// Source time in seconds.
    pub start: f64,
    pub end: f64,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Caption {
    pub words: Vec<Word>,
    /// A second-language line shown under the words (bilingual subtitles,
    /// when the caption style's `bilingual` is on). Not timed per word.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub translation: Option<String>,
}

impl Caption {
    pub fn start(&self) -> f64 {
        self.words.first().map_or(0.0, |w| w.start)
    }

    pub fn end(&self) -> f64 {
        self.words.last().map_or(0.0, |w| w.end)
    }

    pub fn text(&self) -> String {
        self.words
            .iter()
            .map(|w| w.text.as_str())
            .collect::<Vec<_>>()
            .join(" ")
    }

    /// Replaces the text after a manual edit. Timing is kept: words are spread
    /// over the caption's span in proportion to their length.
    pub fn set_text(&mut self, text: &str) {
        let (start, end) = (self.start(), self.end());
        let parts: Vec<&str> = text.split_whitespace().collect();
        if parts.is_empty() {
            self.words.clear();
            return;
        }
        let total: usize = parts.iter().map(|p| p.chars().count().max(1)).sum();
        let span = (end - start).max(0.0);
        let mut t = start;
        self.words = parts
            .iter()
            .map(|p| {
                let len = span * p.chars().count().max(1) as f64 / total as f64;
                let w = Word {
                    text: p.to_string(),
                    start: t,
                    end: t + len,
                };
                t += len;
                w
            })
            .collect();
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Language {
    Turkish,
    #[default]
    English,
    Auto,
}

impl Language {
    pub const ALL: [Language; 3] = [Language::English, Language::Turkish, Language::Auto];

    pub fn code(self) -> &'static str {
        match self {
            Self::Turkish => "tr",
            Self::English => "en",
            Self::Auto => "auto",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Turkish => l("Türkçe", "Turkish"),
            Self::English => "English",
            Self::Auto => l("Otomatik algıla", "Detect automatically"),
        }
    }
}

/// Background work on a clip's captions. Not part of undo history or saved files.
#[derive(Clone, Debug, Default, PartialEq)]
pub enum CaptionJob {
    #[default]
    Idle,
    Transcribing {
        progress: f32,
    },
    Failed(String),
}

/// What to show at source time `t`: the caption index and the index of the
/// word being spoken. A caption stays up briefly after its last word (until
/// the next one starts, at most `HOLD` seconds) so it doesn't flicker.
pub fn active_at(captions: &[Caption], t: f64) -> Option<(usize, usize)> {
    const HOLD: f64 = 0.5;
    for (i, c) in captions.iter().enumerate() {
        if c.words.is_empty() || t < c.start() {
            continue;
        }
        let next = captions.get(i + 1).map_or(f64::INFINITY, Caption::start);
        let until = (c.end() + HOLD).min(next).max(c.end());
        if t < until {
            let w = c.words.iter().rposition(|w| w.start <= t).unwrap_or(0);
            return Some((i, w));
        }
    }
    None
}

/// Captions as SubRip (.srt) text. `to_timeline` maps a source time to the
/// output timeline (or `None` if the time is trimmed away).
pub fn to_srt(items: &[(f64, f64, String)]) -> String {
    fn ts(t: f64) -> String {
        let ms = (t.max(0.0) * 1000.0).round() as u64;
        format!(
            "{:02}:{:02}:{:02},{:03}",
            ms / 3_600_000,
            (ms / 60_000) % 60,
            (ms / 1000) % 60,
            ms % 1000
        )
    }
    let mut out = String::new();
    for (n, (start, end, text)) in items.iter().enumerate() {
        out.push_str(&format!(
            "{}\n{} --> {}\n{}\n\n",
            n + 1,
            ts(*start),
            ts(*end),
            text
        ));
    }
    out
}

/// Subtitle files that can be imported.
pub const SUBTITLE_EXTS: &[&str] = &["srt", "vtt"];

/// Whether `path` is a subtitle file, by its extension.
pub fn is_subtitle_file(path: &std::path::Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| SUBTITLE_EXTS.iter().any(|x| x.eq_ignore_ascii_case(e)))
}

/// Reads SubRip (.srt) or WebVTT (.vtt) text into `(start, end, text)`
/// cues, sorted by start. Formatting tags are dropped and a cue's lines are
/// joined with spaces. Errors only if no cue could be read at all.
#[cfg(test)]
pub fn parse_srt(text: &str) -> Result<Vec<(f64, f64, String)>, String> {
    Ok(parse_srt_lines(text)?
        .into_iter()
        .map(|(s, e, lines)| (s, e, lines.join(" ")))
        .collect())
}

/// Like [`parse_srt`], with each cue's lines kept apart (for bilingual
/// files: the first line is the text, the rest its translation).
pub fn parse_srt_lines(text: &str) -> Result<Vec<(f64, f64, Vec<String>)>, String> {
    fn time(s: &str) -> Option<f64> {
        // HH:MM:SS,mmm or MM:SS.mmm (VTT drops the hours).
        let s = s.trim().replace(',', ".");
        let parts: Vec<&str> = s.split(':').collect();
        let (h, m, sec) = match parts.as_slice() {
            [h, m, s] => (h.trim().parse::<f64>().ok()?, *m, *s),
            [m, s] => (0.0, *m, *s),
            _ => return None,
        };
        let t =
            h * 3600.0 + m.trim().parse::<f64>().ok()? * 60.0 + sec.trim().parse::<f64>().ok()?;
        t.is_finite().then_some(t)
    }
    fn strip_tags(line: &str) -> String {
        let mut out = String::new();
        let mut depth: Option<char> = None;
        for ch in line.chars() {
            match (depth, ch) {
                (None, '<') => depth = Some('>'),
                (None, '{') => depth = Some('}'),
                (Some(close), c) if c == close => depth = None,
                (Some(_), _) => {}
                (None, c) => out.push(c),
            }
        }
        out
    }
    let text = text
        .trim_start_matches('\u{feff}')
        .replace("\r\n", "\n")
        .replace('\r', "\n");
    let mut cues = Vec::new();
    for block in text.split("\n\n") {
        let mut lines = block
            .lines()
            .map(str::trim)
            .skip_while(|l| !l.contains("-->"));
        let Some(timing) = lines.next() else { continue };
        let (a, b) = timing.split_once("-->").unwrap_or_default();
        // VTT can put cue settings after the end time.
        let b = b.split_whitespace().next().unwrap_or_default();
        let (Some(start), Some(end)) = (time(a), time(b)) else {
            continue;
        };
        let body = lines
            .map(strip_tags)
            .map(|l| l.split_whitespace().collect::<Vec<_>>().join(" "))
            .filter(|l| !l.is_empty())
            .collect::<Vec<_>>();
        if end > start && !body.is_empty() {
            cues.push((start, end, body));
        }
    }
    if cues.is_empty() {
        return Err(crate::i18n::l(
            "Dosyada okunabilen altyazı yok",
            "No subtitles could be read from the file",
        )
        .to_string());
    }
    cues.sort_by(|x, y| x.0.total_cmp(&y.0));
    Ok(cues)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_srt_and_vtt() {
        let srt = "\u{feff}1\r\n00:00:01,000 --> 00:00:02,500\r\n<i>Merhaba</i>\r\ndünya\r\n\r\n\
                   2\r\n00:01:02,250 --> 00:01:04,000\r\n{\\an8}İkinci   satır\r\n";
        assert_eq!(
            parse_srt(srt).unwrap(),
            vec![
                (1.0, 2.5, "Merhaba dünya".to_string()),
                (62.25, 64.0, "İkinci satır".to_string()),
            ]
        );
        let vtt = "WEBVTT\n\nintro\n00:05.000 --> 00:06.000 align:start\nSelam\n";
        assert_eq!(
            parse_srt(vtt).unwrap(),
            vec![(5.0, 6.0, "Selam".to_string())]
        );
        // Round trip with what Editify writes.
        let ours = to_srt(&[(3.0, 4.5, "bir iki".into())]);
        assert_eq!(
            parse_srt(&ours).unwrap(),
            vec![(3.0, 4.5, "bir iki".to_string())]
        );
        assert!(parse_srt("not subtitles").is_err());
        let two = parse_srt_lines("1\n00:00:01,000 --> 00:00:02,000\nHello\nMerhaba\n").unwrap();
        assert_eq!(two[0].2, ["Hello", "Merhaba"]);
    }

    fn cap(words: &[(&str, f64, f64)]) -> Caption {
        Caption {
            translation: None,
            words: words
                .iter()
                .map(|(t, s, e)| Word {
                    text: t.to_string(),
                    start: *s,
                    end: *e,
                })
                .collect(),
        }
    }

    #[test]
    fn finds_active_caption_and_word() {
        let caps = vec![
            cap(&[("Merhaba", 1.0, 1.5), ("dünya", 1.6, 2.0)]),
            cap(&[("nasılsın", 2.2, 3.0)]),
        ];
        assert_eq!(active_at(&caps, 0.5), None);
        assert_eq!(active_at(&caps, 1.2), Some((0, 0)));
        assert_eq!(active_at(&caps, 1.7), Some((0, 1)));
        // Held until the next caption starts.
        assert_eq!(active_at(&caps, 2.1), Some((0, 1)));
        assert_eq!(active_at(&caps, 2.5), Some((1, 0)));
        assert_eq!(active_at(&caps, 3.4), Some((1, 0)));
        assert_eq!(active_at(&caps, 3.6), None);
    }

    #[test]
    fn editing_text_keeps_the_time_span() {
        let mut c = cap(&[("merhaba", 1.0, 1.5), ("dunya", 1.5, 2.0)]);
        c.set_text("Merhaba güzel dünya");
        assert_eq!(c.words.len(), 3);
        assert_eq!(c.start(), 1.0);
        assert!((c.end() - 2.0).abs() < 1e-9);
        assert_eq!(c.text(), "Merhaba güzel dünya");
    }

    #[test]
    fn writes_srt() {
        let srt = to_srt(&[
            (0.5, 2.25, "Merhaba".into()),
            (3661.0, 3662.0, "İkinci".into()),
        ]);
        assert_eq!(
            srt,
            "1\n00:00:00,500 --> 00:00:02,250\nMerhaba\n\n2\n01:01:01,000 --> 01:01:02,000\nİkinci\n\n"
        );
    }
}
