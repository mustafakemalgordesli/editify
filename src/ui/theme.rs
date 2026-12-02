//! Light and dark themes. Colours that depend on the theme come from here;
//! things drawn on clip colours or the black preview keep fixed colours.
//!
//! The look: Inter for the interface, flat surfaces told apart by tone
//! rather than outlines, rounded corners, roomy controls, and Editify's
//! coral (the website's) as the one accent: solid on the Export button,
//! a soft tint on selected tabs, toggles and slider fills.

use std::sync::Arc;

use eframe::egui::{
    self, Color32, CornerRadius, FontData, FontDefinitions, FontFamily, FontId, Margin, RichText,
    Shadow, Stroke, TextStyle, Visuals, epaint::text::FontTweak, epaint::text::VariationCoords,
    style::HandleShape,
};
use serde::{Deserialize, Serialize};

use crate::i18n::l;

static INTER: &[u8] = include_bytes!("../../assets/fonts/Inter-Variable.ttf");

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

// ---- Dark: neutral near-black, a step lighter for each raised surface.
const D_BG: Color32 = Color32::from_rgb(0x0F, 0x0F, 0x12); // central area
const D_PANEL: Color32 = Color32::from_rgb(0x17, 0x17, 0x1B); // side panels
const D_TRACK: Color32 = Color32::from_rgb(0x10, 0x10, 0x13); // timeline track
const D_FIELD: Color32 = Color32::from_rgb(0x0C, 0x0C, 0x0F); // text fields, thumbnails
const D_WINDOW: Color32 = Color32::from_rgb(0x1E, 0x1E, 0x23); // dialogs, menus
const D_CONTROL: Color32 = Color32::from_rgb(0x26, 0x26, 0x2D);
const D_HOVER: Color32 = Color32::from_rgb(0x30, 0x30, 0x38);
const D_PRESSED: Color32 = Color32::from_rgb(0x3A, 0x3A, 0x43);
const D_STROKE: Color32 = Color32::from_rgb(0x2A, 0x2A, 0x31);
const D_TEXT: Color32 = Color32::from_rgb(0xC9, 0xC9, 0xD0);
const D_TEXT_BUTTON: Color32 = Color32::from_rgb(0xE6, 0xE6, 0xEA);
const D_TEXT_STRONG: Color32 = Color32::from_rgb(0xF6, 0xF6, 0xF8);
const D_ACCENT: Color32 = Color32::from_rgb(0xFF, 0x7A, 0x4D);
const D_ON_ACCENT: Color32 = Color32::from_rgb(0x1A, 0x0E, 0x08);

// The light theme: clean, neutral near-white surfaces (none pure white)
// with dark-grey rather than black text, so it looks current without the
// glare of black on white (tested below). The canvas around the preview is
// a step darker than the panels to give the layout depth.
const L_BG: Color32 = Color32::from_rgb(0xEE, 0xEE, 0xF0); // central area
const L_PANEL: Color32 = Color32::from_rgb(0xF7, 0xF7, 0xF8); // side panels
const L_TRACK: Color32 = Color32::from_rgb(0xEA, 0xEA, 0xED); // timeline track
const L_FIELD: Color32 = Color32::from_rgb(0xFC, 0xFC, 0xFD); // text fields, thumbnails
const L_WINDOW: Color32 = Color32::from_rgb(0xFC, 0xFC, 0xFD); // dialogs, menus
const L_CONTROL: Color32 = Color32::from_rgb(0xEB, 0xEB, 0xEE);
const L_HOVER: Color32 = Color32::from_rgb(0xE1, 0xE1, 0xE6);
const L_PRESSED: Color32 = Color32::from_rgb(0xD6, 0xD6, 0xDC);
const L_STROKE: Color32 = Color32::from_rgb(0xE2, 0xE2, 0xE7);
const L_TEXT: Color32 = Color32::from_rgb(0x3F, 0x3F, 0x46);
const L_TEXT_STRONG: Color32 = Color32::from_rgb(0x1C, 0x1C, 0x20);
const L_ACCENT: Color32 = Color32::from_rgb(0xD9, 0x56, 0x2B);
const L_ON_ACCENT: Color32 = Color32::WHITE;

struct Palette {
    bg: Color32,
    panel: Color32,
    tint: f32,
    accent_text: Color32,
    window: Color32,
    field: Color32,
    faint: Color32,
    control: Color32,
    hover: Color32,
    pressed: Color32,
    stroke: Color32,
    text: Color32,
    text_button: Color32,
    text_strong: Color32,
    accent: Color32,
    shadow: Color32,
}

/// `a` moved towards `b` by `t` (0..1).
fn mix(a: Color32, b: Color32, t: f32) -> Color32 {
    let m = |x: u8, y: u8| (x as f32 + (y as f32 - x as f32) * t).round() as u8;
    Color32::from_rgb(m(a.r(), b.r()), m(a.g(), b.g()), m(a.b(), b.b()))
}

/// The parts both themes share: shape, spacing and how widgets are filled.
fn build(mut v: Visuals, p: &Palette) -> Visuals {
    let r6 = CornerRadius::same(6);
    v.panel_fill = p.bg;
    v.window_fill = p.window;
    v.window_stroke = Stroke::new(1.0, p.stroke);
    v.window_corner_radius = CornerRadius::same(12);
    v.menu_corner_radius = CornerRadius::same(10);
    v.window_shadow = Shadow {
        offset: [0, 12],
        blur: 32,
        spread: 0,
        color: p.shadow,
    };
    v.popup_shadow = Shadow {
        offset: [0, 6],
        blur: 18,
        spread: 0,
        color: p.shadow,
    };
    v.extreme_bg_color = p.field;
    v.faint_bg_color = p.faint;
    v.code_bg_color = p.control;
    // Selected tabs, toggles and presets get a soft coral tint with coral
    // text; the solid accent is kept for the main action (Export).
    v.selection.bg_fill = mix(p.panel, p.accent, p.tint);
    v.selection.stroke = Stroke::new(1.0, p.accent_text);
    v.hyperlink_color = p.accent;
    v.slider_trailing_fill = true;
    v.handle_shape = HandleShape::Circle;
    v.indent_has_left_vline = false;
    v.collapsing_header_frame = false;

    let w = &mut v.widgets;
    w.noninteractive.bg_fill = p.bg;
    w.noninteractive.weak_bg_fill = p.bg;
    // Separators: a hairline, barely there.
    w.noninteractive.bg_stroke = Stroke::new(1.0, p.stroke);
    w.noninteractive.fg_stroke = Stroke::new(1.0, p.text);
    w.noninteractive.corner_radius = r6;
    for (state, fill, text) in [
        (&mut w.inactive, p.control, p.text_button),
        (&mut w.hovered, p.hover, p.text_strong),
        (&mut w.active, p.pressed, p.text_strong),
        (&mut w.open, p.hover, p.text_strong),
    ] {
        state.bg_fill = fill;
        state.weak_bg_fill = fill;
        state.bg_stroke = Stroke::NONE;
        state.fg_stroke = Stroke::new(1.5, text);
        state.corner_radius = r6;
        state.expansion = 0.0;
    }
    v
}

/// The dark theme.
pub fn dark() -> Visuals {
    build(
        Visuals::dark(),
        &Palette {
            bg: D_BG,
            panel: D_PANEL,
            tint: 0.24,
            accent_text: Color32::from_rgb(0xFF, 0x9A, 0x75),
            window: D_WINDOW,
            field: D_FIELD,
            faint: Color32::from_rgb(0x1B, 0x1B, 0x20),
            control: D_CONTROL,
            hover: D_HOVER,
            pressed: D_PRESSED,
            stroke: D_STROKE,
            text: D_TEXT,
            text_button: D_TEXT_BUTTON,
            text_strong: D_TEXT_STRONG,
            accent: D_ACCENT,
            shadow: Color32::from_black_alpha(140),
        },
    )
}

/// The light theme.
pub fn soft_light() -> Visuals {
    let mut v = build(
        Visuals::light(),
        &Palette {
            bg: L_BG,
            panel: L_PANEL,
            tint: 0.14,
            accent_text: Color32::from_rgb(0x9A, 0x34, 0x12),
            window: L_WINDOW,
            field: L_FIELD,
            faint: Color32::from_rgb(0xF2, 0xF2, 0xF4),
            control: L_CONTROL,
            hover: L_HOVER,
            pressed: L_PRESSED,
            stroke: L_STROKE,
            text: L_TEXT,
            text_button: L_TEXT,
            text_strong: L_TEXT_STRONG,
            accent: L_ACCENT,
            shadow: Color32::from_black_alpha(28),
        },
    );
    v.warn_fg_color = Color32::from_rgb(0xB0, 0x55, 0x10);
    v.error_fg_color = Color32::from_rgb(0xB0, 0x2A, 0x2A);
    v
}

/// The family `.bold()` text uses: Inter at a semibold weight.
pub fn bold_family() -> FontFamily {
    FontFamily::Name("bold".into())
}

/// Semibold text, for section titles and anything that should stand out.
pub trait Bold {
    fn bold(self) -> RichText;
}

impl Bold for RichText {
    fn bold(self) -> RichText {
        self.strong().family(bold_family())
    }
}

/// Inter (regular and semibold) in front of egui's own fonts, which stay
/// as fallbacks for symbols and emoji.
fn fonts() -> FontDefinitions {
    let mut defs = FontDefinitions::default();
    let inter = |weight: f32| {
        Arc::new(FontData::from_static(INTER).tweak(FontTweak {
            coords: VariationCoords::new([("wght", weight), ("opsz", 14.0)]),
            ..Default::default()
        }))
    };
    defs.font_data.insert("inter".into(), inter(430.0));
    defs.font_data.insert("inter-semibold".into(), inter(600.0));
    let fallbacks = defs
        .families
        .get(&FontFamily::Proportional)
        .cloned()
        .unwrap_or_default();
    let mut regular = vec!["inter".to_owned()];
    regular.extend(fallbacks.iter().cloned());
    let mut bold = vec!["inter-semibold".to_owned()];
    bold.extend(fallbacks);
    defs.families.insert(FontFamily::Proportional, regular);
    defs.families.insert(bold_family(), bold);
    super::icons::add_fonts(&mut defs);
    defs
}

/// Text sizes, spacing and the themes. Called once at startup.
pub fn install(ctx: &egui::Context) {
    ctx.set_fonts(fonts());
    ctx.set_visuals_of(egui::Theme::Dark, dark());
    ctx.set_visuals_of(egui::Theme::Light, soft_light());
    ctx.all_styles_mut(|style| {
        style.text_styles = [
            (TextStyle::Small, FontId::proportional(11.0)),
            (TextStyle::Body, FontId::proportional(13.0)),
            (TextStyle::Button, FontId::proportional(13.0)),
            (TextStyle::Heading, FontId::new(18.0, bold_family())),
            (TextStyle::Monospace, FontId::monospace(12.5)),
        ]
        .into();
        let s = &mut style.spacing;
        s.item_spacing = egui::vec2(6.0, 6.0);
        s.button_padding = egui::vec2(9.0, 4.0);
        s.interact_size.y = 24.0;
        s.combo_height = 260.0;
        s.slider_rail_height = 4.0;
        s.icon_width = 16.0;
        s.icon_width_inner = 9.0;
        s.icon_spacing = 6.0;
        s.menu_margin = Margin::same(6);
        s.window_margin = Margin::same(16);
        s.indent = 16.0;
    });
}

/// The accent colour (coral), and the colour of text on top of it.
pub fn accent(v: &Visuals) -> (Color32, Color32) {
    if v.dark_mode {
        (D_ACCENT, D_ON_ACCENT)
    } else {
        (L_ACCENT, L_ON_ACCENT)
    }
}

/// The main call to action (Export): filled with the accent colour.
pub fn primary_button(ui: &egui::Ui, text: &str) -> egui::Button<'static> {
    let (fill, on) = accent(ui.visuals());
    egui::Button::new(RichText::new(text.to_owned()).bold().color(on)).fill(fill)
}

/// Side panels, the timeline panel and the inspector.
pub fn panel_bg(v: &Visuals) -> Color32 {
    if v.dark_mode { D_PANEL } else { L_PANEL }
}

/// The timeline's track area behind the clips.
pub fn track_bg(v: &Visuals) -> Color32 {
    if v.dark_mode { D_TRACK } else { L_TRACK }
}

/// Lines drawn on the track background (drop markers).
pub fn track_line(v: &Visuals) -> Color32 {
    v.strong_text_color()
}

/// A selected row in a list.
pub fn row_selected(v: &Visuals) -> Color32 {
    v.selection.bg_fill
}

/// A hovered row in a list.
pub fn row_hover(v: &Visuals) -> Color32 {
    v.widgets.inactive.weak_bg_fill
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

    /// `c` as it shows on `bg` (weak text is drawn translucent).
    fn over(c: Color32, bg: Color32) -> Color32 {
        let a = c.a() as f32 / 255.0;
        let rgb = c.to_srgba_unmultiplied();
        let m = |x: u8, y: u8| (x as f32 * a + y as f32 * (1.0 - a)).round() as u8;
        Color32::from_rgb(m(rgb[0], bg.r()), m(rgb[1], bg.g()), m(rgb[2], bg.b()))
    }

    fn contrast(a: Color32, b: Color32) -> f64 {
        let a = over(a, b);
        let (x, y) = (luminance(a), luminance(b));
        (x.max(y) + 0.05) / (x.min(y) + 0.05)
    }

    /// Easy on the eyes: no surface pure white, text dark grey rather than
    /// black, and contrast clearly readable (WCAG AAA is 7:1) without the
    /// glare of black on white (21:1).
    #[test]
    fn light_theme_is_easy_on_the_eyes() {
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
                luminance(s) < 0.975,
                "{s:?} is pure white: {:.2}",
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
        // Panels and canvas are told apart by tone.
        assert!(luminance(panel_bg(&v)) > luminance(v.panel_fill));
    }

    /// Text stays readable on every surface in the dark theme too, and
    /// labels on the accent (selected tabs, Export) are legible.
    #[test]
    fn text_is_readable_in_both_themes() {
        for v in [dark(), soft_light()] {
            let body = contrast(v.widgets.noninteractive.fg_stroke.color, panel_bg(&v));
            assert!(body >= 7.0, "body text contrast {body:.1}");
            let button = contrast(
                v.widgets.inactive.fg_stroke.color,
                v.widgets.inactive.bg_fill,
            );
            assert!(button >= 7.0, "button text contrast {button:.1}");
            let weak = contrast(v.weak_text_color(), panel_bg(&v));
            assert!(weak >= 3.0, "secondary text contrast {weak:.1}");
            let (fill, on) = accent(&v);
            let c = contrast(on, fill);
            assert!(c >= 3.5, "text on accent {c:.1}");
            let sel = contrast(v.selection.stroke.color, v.selection.bg_fill);
            assert!(sel >= 4.5, "selected tab text {sel:.1}");
        }
    }

    #[test]
    fn panels_follow_the_theme() {
        let (dark, light) = (dark(), soft_light());
        let lum = |c: Color32| c.r() as u32 + c.g() as u32 + c.b() as u32;
        assert!(lum(panel_bg(&dark)) < 150 && lum(panel_bg(&light)) > 500);
        assert!(lum(track_bg(&dark)) < 100 && lum(track_bg(&light)) > 450);
        // Text on the track stays readable in both.
        for v in [&dark, &light] {
            let diff = lum(track_line(v)).abs_diff(lum(track_bg(v)));
            assert!(diff > 300, "contrast {diff}");
        }
    }

    /// The bundled Inter has the weight axis the two families rely on,
    /// and covers Turkish letters.
    #[test]
    fn inter_is_variable_and_covers_turkish() {
        use ab_glyph::{Font, FontRef};
        let f = FontRef::try_from_slice(INTER).expect("valid font");
        for ch in "ğüşıöçĞÜŞİÖÇ".chars() {
            assert_ne!(f.glyph_id(ch).0, 0, "missing {ch}");
        }
        let axes = FontData::from_static(INTER).variation_axes();
        assert!(
            axes.iter().any(|a| format!("{a:?}").contains("wght")),
            "{axes:?}"
        );
    }
}
