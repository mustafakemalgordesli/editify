//! Caption look: one style per project.

use serde::{Deserialize, Serialize};

use super::Language;
use crate::i18n::l;

/// Whether the spoken word is coloured. Saved projects keep what they had
/// (older versions defaulted to `Highlight`); new projects start with `Line`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Mode {
    /// Reels/Shorts style: the spoken word is coloured and slightly larger.
    Highlight,
    /// Classic: the whole line in one colour.
    #[default]
    Line,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Position {
    #[default]
    Bottom,
    Middle,
    Top,
}

impl Position {
    pub const ALL: [Position; 3] = [Position::Top, Position::Middle, Position::Bottom];

    pub fn label(self) -> &'static str {
        match self {
            Self::Bottom => l("Alt", "Bottom"),
            Self::Middle => l("Orta", "Middle"),
            Self::Top => l("Üst", "Top"),
        }
    }

    /// Vertical centre of the caption, as a fraction of the video height.
    pub fn center(self) -> f32 {
        match self {
            Self::Bottom => 0.80,
            Self::Middle => 0.50,
            Self::Top => 0.18,
        }
    }
}

pub type Rgba = [u8; 4];

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct CaptionStyle {
    pub mode: Mode,
    /// Words appear one by one as they're spoken (the line keeps its layout,
    /// so nothing jumps). Off: the whole line shows at once.
    pub reveal: bool,
    pub text: Rgba,
    pub highlight: Rgba,
    pub outline: Rgba,
    /// Font size as a fraction of the video height.
    pub size: f32,
    pub position: Position,
    /// Fine vertical adjustment on top of `position`, as a fraction of the
    /// video height (positive moves down). Set by the height slider and by
    /// dragging the subtitles in the preview.
    pub offset: f32,
    pub uppercase: bool,
    /// Language used for new transcriptions.
    pub language: Language,
    pub font: crate::fonts::FontChoice,
    /// Bilingual subtitles: each caption's `translation` is shown as a
    /// second line under the words, in its own colour and size.
    pub bilingual: bool,
    /// Colour of the translation line.
    pub secondary_text: Rgba,
    /// Size of the translation line, relative to `size` (0.3..1.5).
    pub secondary_size: f32,
    /// Uppercase the translation line too.
    pub secondary_uppercase: bool,
}

impl Default for CaptionStyle {
    fn default() -> Self {
        Self {
            mode: Mode::Line,
            reveal: false,
            text: [255, 255, 255, 255],
            highlight: PRESETS[0].1,
            outline: [0, 0, 0, 255],
            size: 0.055,
            position: Position::Bottom,
            offset: 0.0,
            uppercase: true,
            // New projects transcribe in the interface language by default.
            font: crate::fonts::FontChoice::Montserrat,
            bilingual: false,
            secondary_text: PRESETS[0].1,
            secondary_size: 0.7,
            secondary_uppercase: false,
            language: if crate::i18n::en() {
                Language::English
            } else {
                Language::Turkish
            },
        }
    }
}

impl CaptionStyle {
    /// The translation line's size relative to the main line, kept in range.
    pub fn secondary_scale(&self) -> f32 {
        if self.secondary_size.is_finite() {
            self.secondary_size.clamp(0.3, 1.5)
        } else {
            0.7
        }
    }

    /// Vertical centre of the caption, as a fraction of the video height.
    pub fn center(&self) -> f32 {
        (self.position.center() + self.offset).clamp(0.03, 0.97)
    }

    /// Moves the caption so its centre is at `center` (fraction of height).
    pub fn set_center(&mut self, center: f32) {
        self.offset = center.clamp(0.03, 0.97) - self.position.center();
        if self.offset.abs() < 1e-4 {
            self.offset = 0.0;
        }
    }
}

/// Ready-made highlight colours.
pub const PRESETS: [(&str, Rgba); 6] = [
    ("Sarı", [255, 214, 10, 255]),
    ("Yeşil", [59, 240, 122, 255]),
    ("Pembe", [255, 79, 163, 255]),
    ("Mavi", [56, 182, 255, 255]),
    ("Turuncu", [255, 138, 0, 255]),
    ("Mor", [176, 108, 255, 255]),
];

/// Uppercases with Turkish rules when the text is Turkish (i → İ, ı → I).
pub fn uppercase(text: &str, language: Language) -> String {
    let turkish = match language {
        Language::Turkish => true,
        Language::English => false,
        Language::Auto => text.chars().any(|c| "ğĞşŞıİöÖüÜçÇ".contains(c)),
    };
    if turkish {
        text.chars()
            .map(|c| match c {
                'i' => "İ".to_string(),
                'ı' => "I".to_string(),
                c => c.to_uppercase().collect(),
            })
            .collect()
    } else {
        text.to_uppercase()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn turkish_uppercase() {
        assert_eq!(
            uppercase("istanbul ılık", Language::Turkish),
            "İSTANBUL ILIK"
        );
        assert_eq!(uppercase("this is it", Language::English), "THIS IS IT");
        assert_eq!(uppercase("şimdi izle", Language::Auto), "ŞİMDİ İZLE");
        assert_eq!(uppercase("simple", Language::Auto), "SIMPLE");
    }

    #[test]
    fn old_project_files_get_defaults() {
        let s: CaptionStyle = serde_json::from_str(r#"{"uppercase":false}"#).unwrap();
        assert!(!s.uppercase);
        assert_eq!(s.mode, Mode::Line);
        assert!(!s.reveal);
        assert_eq!(s.offset, 0.0);
    }

    #[test]
    fn height_moves_the_caption_and_stays_in_frame() {
        let mut s = CaptionStyle::default();
        assert_eq!(s.center(), Position::Bottom.center());
        s.set_center(0.9);
        assert!((s.center() - 0.9).abs() < 1e-6);
        s.set_center(5.0);
        assert!(s.center() <= 0.97);
        s.set_center(Position::Bottom.center());
        assert_eq!(s.offset, 0.0);
    }

    #[test]
    fn new_projects_start_plain_and_saved_highlights_stay() {
        let s = CaptionStyle::default();
        assert_eq!(
            (s.mode, s.reveal),
            (Mode::Line, false),
            "both effects off by default"
        );
        // Projects from earlier versions saved the highlight explicitly.
        let old: CaptionStyle = serde_json::from_str(r#"{"mode":"Highlight"}"#).unwrap();
        assert_eq!(old.mode, Mode::Highlight);
    }
}
