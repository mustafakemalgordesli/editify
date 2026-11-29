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

// The light theme is a soft, warm grey rather than white: no surface is
// brighter than SURFACE_MAX and text is dark grey, not black, so long
// editing sessions don't strain the eyes (tested below).
const L_BG: Color32 = Color32::from_rgb(0xDE, 0xDB, 0xD5); // central area
const L_PANEL: Color32 = Color32::from_rgb(0xD5, 0xD2, 0xCB); // side panels
const L_TRACK: Color32 = Color32::from_rgb(0xC4, 0xC0, 0xB8); // timeline track
const L_FIELD: Color32 = Color32::from_rgb(0xE8, 0xE5, 0xDF); // text fields, thumbnails
const L_WINDOW: Color32 = Color32::from_rgb(0xE2, 0xDF, 0xD9); // dialogs, menus
const L_TEXT: Color32 = Color32::from_rgb(0x36, 0x35, 0x33);
const L_TEXT_STRONG: Color32 = Color32::from_rgb(0x22, 0x21, 0x20);
const L_STROKE: Color32 = Color32::from_rgb(0xB3, 0xAF, 0xA7);

/// egui's light visuals with the soft palette.
pub fn soft_light() -> Visuals {
    let mut v = Visuals::light();
    v.panel_fill = L_BG;
    v.window_fill = L_WINDOW;
    v.window_stroke = egui::Stroke::new(1.0, L_STROKE);
    v.extreme_bg_color = L_FIELD;
    v.faint_bg_color = Color32::from_rgb(0xD9, 0xD6, 0xD0);
    v.code_bg_color = Color32::from_rgb(0xD0, 0xCD, 0xC6);
    v.selection.bg_fill = Color32::from_rgb(0x9F, 0xB8, 0xD6);
    v.selection.stroke = egui::Stroke::new(1.0, Color32::from_rgb(0x24, 0x4C, 0x78));
    v.hyperlink_color = Color32::from_rgb(0x1F, 0x5F, 0xA8);
    v.warn_fg_color = Color32::from_rgb(0xB0, 0x55, 0x10);
    v.error_fg_color = Color32::from_rgb(0xB0, 0x2A, 0x2A);
    let w = &mut v.widgets;
    w.noninteractive.bg_fill = L_BG;
    w.noninteractive.weak_bg_fill = L_BG;
    w.noninteractive.bg_stroke = egui::Stroke::new(1.0, L_STROKE);
    w.noninteractive.fg_stroke = egui::Stroke::new(1.0, L_TEXT);
    for (state, fill, text) in [
        (&mut w.inactive, Color32::from_rgb(0xCA, 0xC6, 0xBF), L_TEXT),
        (
            &mut w.hovered,
            Color32::from_rgb(0xBF, 0xBB, 0xB3),
            L_TEXT_STRONG,
        ),
        (
            &mut w.active,
            Color32::from_rgb(0xB3, 0xAF, 0xA7),
            L_TEXT_STRONG,
        ),
        (
            &mut w.open,
            Color32::from_rgb(0xC6, 0xC2, 0xBB),
            L_TEXT_STRONG,
        ),
    ] {
        state.bg_fill = fill;
        state.weak_bg_fill = fill;
        state.fg_stroke = egui::Stroke::new(state.fg_stroke.width, text);
    }
    v
}

/// Installs the soft light palette (used whenever the light theme shows).
pub fn install(ctx: &egui::Context) {
    ctx.set_visuals_of(egui::Theme::Light, soft_light());
}

/// Side panels, the timeline panel and the inspector.
pub fn panel_bg(v: &Visuals) -> Color32 {
    if v.dark_mode {
        Color32::from_rgb(0x1B, 0x1C, 0x20)
    } else {
        L_PANEL
    }
}

/// The timeline's track area behind the clips.
pub fn track_bg(v: &Visuals) -> Color32 {
    if v.dark_mode {
        Color32::from_gray(22)
    } else {
        L_TRACK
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

    /// WCAG relative luminance (0 = black, 1 = white).
    fn luminance(c: Color32) -> f64 {
        let ch = |v: u8| {
            let s = v as f64 / 255.0;
            if s <= 0.04045 {
                s / 12.92
            } else {
                ((s + 0.055) / 1.055).powf(2.4)
            }
        };
        0.2126 * ch(c.r()) + 0.7152 * ch(c.g()) + 0.0722 * ch(c.b())
    }

    fn contrast(a: Color32, b: Color32) -> f64 {
        let (x, y) = (luminance(a), luminance(b));
        (x.max(y) + 0.05) / (x.min(y) + 0.05)
    }

    /// Easy on the eyes: no surface near white, text dark grey rather than
    /// black, and contrast clearly readable (WCAG AAA is 7:1) without the
    /// glare of black on white (21:1).
    #[test]
    fn light_theme_is_soft() {
        let v = soft_light();
        let surfaces = [
            v.panel_fill,
            v.window_fill,
            v.extreme_bg_color,
            panel_bg(&v),
            track_bg(&v),
            v.widgets.inactive.bg_fill,
        ];
        for s in surfaces {
            assert!(
                luminance(s) < 0.80,
                "{s:?} is too bright: {:.2}",
                luminance(s)
            );
        }
        for (text, bg) in [
            (v.widgets.noninteractive.fg_stroke.color, panel_bg(&v)),
            (v.widgets.noninteractive.fg_stroke.color, v.panel_fill),
            (
                v.widgets.inactive.fg_stroke.color,
                v.widgets.inactive.bg_fill,
            ),
            (v.weak_text_color(), panel_bg(&v)),
        ] {
            let c = contrast(text, bg);
            assert!(c < 13.0, "{text:?} on {bg:?}: {c:.1} is harsh");
        }
        let body = contrast(v.widgets.noninteractive.fg_stroke.color, panel_bg(&v));
        assert!(body >= 7.0, "body text contrast {body:.1}");
        let weak = contrast(v.weak_text_color(), panel_bg(&v));
        assert!(weak >= 3.0, "secondary text contrast {weak:.1}");
        // Stock egui light is much brighter, for comparison.
        assert!(luminance(Visuals::light().panel_fill) > 0.9);
    }

    #[test]
    fn panels_follow_the_theme() {
        let (dark, light) = (Visuals::dark(), soft_light());
        let lum = |c: Color32| c.r() as u32 + c.g() as u32 + c.b() as u32;
        assert!(lum(panel_bg(&dark)) < 150 && lum(panel_bg(&light)) > 500);
        assert!(lum(track_bg(&dark)) < 100 && lum(track_bg(&light)) > 450);
        // Text on the track stays readable in both.
        for v in [&dark, &light] {
            let diff = lum(track_line(v)).abs_diff(lum(track_bg(v)));
            assert!(diff > 300, "contrast {diff}");
        }
    }
}
