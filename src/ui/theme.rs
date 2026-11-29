//! Light and dark themes. Colours that depend on the theme come from here;
//! things drawn on clip colours or the black preview keep fixed colours.

use eframe::egui::{self, Color32, Visuals};
use serde::{Deserialize, Serialize};

use crate::i18n::l;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum ThemeChoice {
    /// Follow the operating system's light / dark mode.
    #[default]
    System,
    Light,
    Dark,
}

impl ThemeChoice {
    pub const ALL: [ThemeChoice; 3] = [Self::System, Self::Light, Self::Dark];

    pub fn label(self) -> &'static str {
        match self {
            Self::System => l("Sistem", "System"),
            Self::Light => l("Açık", "Light"),
            Self::Dark => l("Koyu", "Dark"),
        }
    }

    pub fn apply(self, ctx: &egui::Context) {
        ctx.set_theme(match self {
            Self::System => egui::ThemePreference::System,
            Self::Light => egui::ThemePreference::Light,
            Self::Dark => egui::ThemePreference::Dark,
        });
    }
}

/// Side panels, the timeline panel and the inspector.
pub fn panel_bg(v: &Visuals) -> Color32 {
    if v.dark_mode {
        Color32::from_rgb(0x1B, 0x1C, 0x20)
    } else {
        Color32::from_rgb(0xF1, 0xF1, 0xF4)
    }
}

/// The timeline's track area behind the clips.
pub fn track_bg(v: &Visuals) -> Color32 {
    if v.dark_mode {
        Color32::from_gray(22)
    } else {
        Color32::from_rgb(0xDC, 0xDD, 0xE2)
    }
}

/// Lines drawn on the track background (drop markers).
pub fn track_line(v: &Visuals) -> Color32 {
    v.strong_text_color()
}

/// A selected row in a list.
pub fn row_selected(v: &Visuals) -> Color32 {
    v.selection
        .bg_fill
        .gamma_multiply(if v.dark_mode { 0.6 } else { 0.35 })
}

/// A hovered row in a list.
pub fn row_hover(v: &Visuals) -> Color32 {
    v.widgets.hovered.weak_bg_fill
}

/// Empty thumbnail boxes.
pub fn placeholder(v: &Visuals) -> Color32 {
    v.extreme_bg_color
}

/// Outline of a selected colour swatch, and of the others.
pub fn swatch_stroke(v: &Visuals, selected: bool) -> egui::Stroke {
    if selected {
        egui::Stroke::new(2.0, v.strong_text_color())
    } else {
        egui::Stroke::new(1.0, v.widgets.noninteractive.bg_stroke.color)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn panels_follow_the_theme() {
        let (dark, light) = (Visuals::dark(), Visuals::light());
        let lum = |c: Color32| c.r() as u32 + c.g() as u32 + c.b() as u32;
        assert!(lum(panel_bg(&dark)) < 150 && lum(panel_bg(&light)) > 600);
        assert!(lum(track_bg(&dark)) < 100 && lum(track_bg(&light)) > 550);
        // Text on the track stays readable in both.
        for v in [&dark, &light] {
            let diff = lum(track_line(v)).abs_diff(lum(track_bg(v)));
            assert!(diff > 300, "contrast {diff}");
        }
    }
}
