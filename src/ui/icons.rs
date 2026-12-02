//! Icons from the bundled Phosphor icon font (MIT, see LICENSES/): one
//! consistent line style everywhere, centred in their buttons. Playback
//! icons use Phosphor's filled variant so they read at a glance.

use eframe::egui::{
    self, Align2, Color32, FontData, FontDefinitions, FontFamily, FontId, Rect, Response, Sense,
    StrokeKind, Ui, Vec2, Widget, WidgetText, pos2, vec2,
};
use std::sync::Arc;

static PHOSPHOR: &[u8] = include_bytes!("../../assets/fonts/Phosphor.ttf");
static PHOSPHOR_FILL: &[u8] = include_bytes!("../../assets/fonts/Phosphor-Fill.ttf");

fn family(fill: bool) -> FontFamily {
    FontFamily::Name(if fill { "phosphor-fill" } else { "phosphor" }.into())
}

/// Registers the two icon fonts as their own families.
pub fn add_fonts(defs: &mut FontDefinitions) {
    for (name, data) in [("phosphor", PHOSPHOR), ("phosphor-fill", PHOSPHOR_FILL)] {
        defs.font_data
            .insert(name.into(), Arc::new(FontData::from_static(data)));
        defs.families
            .insert(FontFamily::Name(name.into()), vec![name.into()]);
    }
    // Outline icons also work inside ordinary text ("{icon} Label").
    for fam in [FontFamily::Proportional, FontFamily::Name("bold".into())] {
        if let Some(list) = defs.families.get_mut(&fam) {
            list.push("phosphor".into());
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Icon {
    Play,
    Pause,
    Stop,
    Record,
    ToStart,
    Undo,
    Redo,
    Refresh,
    Rotate,
    Close,
    Diamond,
    DiamondFilled,
    Scissors,
    Snowflake,
    // Navigation and tools.
    Media,
    Music,
    Text,
    Captions,
    Trash,
    ZoomIn,
    ZoomOut,
    Fit,
    Menu,
    Export,
    Plus,
    Folder,
    Sparkle,
}

impl Icon {
    #[cfg(test)]
    pub const ALL: [Icon; 27] = [
        Icon::Play,
        Icon::Pause,
        Icon::Stop,
        Icon::Record,
        Icon::ToStart,
        Icon::Undo,
        Icon::Redo,
        Icon::Refresh,
        Icon::Rotate,
        Icon::Close,
        Icon::Diamond,
        Icon::DiamondFilled,
        Icon::Scissors,
        Icon::Snowflake,
        Icon::Media,
        Icon::Music,
        Icon::Text,
        Icon::Captions,
        Icon::Trash,
        Icon::ZoomIn,
        Icon::ZoomOut,
        Icon::Fit,
        Icon::Menu,
        Icon::Export,
        Icon::Plus,
        Icon::Folder,
        Icon::Sparkle,
    ];

    /// The Phosphor codepoint, and whether it comes from the filled font.
    fn glyph(self) -> (char, bool) {
        match self {
            Icon::Play => ('\u{E3D0}', true),
            Icon::Pause => ('\u{E39E}', true),
            Icon::Stop => ('\u{E46C}', true),
            Icon::Record => ('\u{E3EE}', true),
            Icon::ToStart => ('\u{E5A4}', true),
            Icon::Undo => ('\u{E08A}', false),
            Icon::Redo => ('\u{E08C}', false),
            Icon::Refresh => ('\u{E094}', false),
            Icon::Rotate => ('\u{E036}', false),
            Icon::Close => ('\u{E4F6}', false),
            Icon::Diamond => ('\u{E1EC}', false),
            Icon::DiamondFilled => ('\u{E1EC}', true),
            Icon::Scissors => ('\u{EAE0}', false),
            Icon::Snowflake => ('\u{E5AA}', false),
            Icon::Media => ('\u{E2CA}', false),
            Icon::Music => ('\u{E340}', false),
            Icon::Text => ('\u{E6EE}', false),
            Icon::Captions => ('\u{E1A4}', false),
            Icon::Trash => ('\u{E4A6}', false),
            Icon::ZoomIn => ('\u{E310}', false),
            Icon::ZoomOut => ('\u{E30E}', false),
            Icon::Fit => ('\u{E1D0}', false),
            Icon::Menu => ('\u{E2F0}', false),
            Icon::Export => ('\u{EAF0}', false),
            Icon::Plus => ('\u{E3D4}', false),
            Icon::Folder => ('\u{E24A}', false),
            Icon::Sparkle => ('\u{E6A2}', false),
        }
    }

    /// The outline icon's character, to put in a label: `format!("{} Save", Icon::Folder.ch())`.
    pub fn ch(self) -> char {
        self.glyph().0
    }

    /// The icon as text, for mixing into labels and menu titles.
    pub fn rich(self, size: f32) -> egui::RichText {
        let (ch, fill) = self.glyph();
        egui::RichText::new(ch.to_string()).font(FontId::new(size, family(fill)))
    }

    /// Paints the icon centred in `rect`, sized to its smaller side.
    pub fn paint(self, p: &egui::Painter, rect: Rect, color: Color32) {
        let (ch, fill) = self.glyph();
        let size = rect.width().min(rect.height());
        p.text(
            rect.center(),
            Align2::CENTER_CENTER,
            ch,
            FontId::new(size, family(fill)),
            color,
        );
    }
}

/// A button showing an icon, optionally followed by text. Works with
/// `ui.add_enabled` like any egui button.
pub struct IconButton {
    icon: Icon,
    text: Option<WidgetText>,
    color: Option<Color32>,
    small: bool,
    frame: bool,
    icon_size: Option<f32>,
    min_size: Vec2,
}

impl IconButton {
    pub fn new(icon: Icon) -> Self {
        Self {
            icon,
            text: None,
            color: None,
            small: false,
            frame: true,
            icon_size: None,
            min_size: Vec2::ZERO,
        }
    }

    /// Icon then text, e.g. "● Record".
    pub fn with_text(icon: Icon, text: impl Into<WidgetText>) -> Self {
        Self {
            text: Some(text.into()),
            ..Self::new(icon)
        }
    }

    /// Like `small_button`: shorter, for rows of list items.
    pub fn small(mut self) -> Self {
        self.small = true;
        self
    }

    /// Colours the icon (and the text, if it has no colour of its own).
    pub fn color(mut self, c: Color32) -> Self {
        self.color = Some(c);
        self
    }

    pub fn min_size(mut self, s: Vec2) -> Self {
        self.min_size = s;
        self
    }

    /// A toolbar button: no background until hovered.
    pub fn ghost(mut self) -> Self {
        self.frame = false;
        self
    }

    pub fn icon_size(mut self, s: f32) -> Self {
        self.icon_size = Some(s);
        self
    }
}

impl Widget for IconButton {
    fn ui(self, ui: &mut Ui) -> Response {
        let spacing = ui.spacing();
        let height = if self.small {
            ui.text_style_height(&egui::TextStyle::Body) + 2.0
        } else {
            spacing.interact_size.y.max(
                ui.text_style_height(&egui::TextStyle::Button) + 2.0 * spacing.button_padding.y,
            )
        }
        .max(self.min_size.y);
        let icon = self.icon_size.unwrap_or((height * 0.64).round());
        let pad_x = if self.small {
            (height - icon) / 2.0
        } else {
            spacing.button_padding.x.max((height - icon) / 2.0)
        };
        let gap = spacing.icon_spacing.max(6.0);
        let galley = self.text.map(|t| {
            t.into_galley(
                ui,
                Some(egui::TextWrapMode::Extend),
                f32::INFINITY,
                egui::TextStyle::Button,
            )
        });
        let text_w = galley.as_ref().map_or(0.0, |g| g.size().x + gap);
        let size = vec2(pad_x * 2.0 + icon + text_w, height).max(self.min_size);
        let (rect, resp) = ui.allocate_exact_size(size, Sense::click());
        if ui.is_rect_visible(rect) {
            let v = ui.style().interact(&resp);
            let show_bg = self.frame || resp.hovered() || resp.is_pointer_button_down_on();
            if show_bg {
                ui.painter().rect(
                    rect.expand(v.expansion),
                    v.corner_radius,
                    v.weak_bg_fill,
                    v.bg_stroke,
                    StrokeKind::Inside,
                );
            }
            let color = self.color.unwrap_or(v.fg_stroke.color);
            // Icon and text as one block, centred in the button.
            let block = icon + text_w;
            let left = rect.center().x - block / 2.0;
            let icon_rect =
                Rect::from_center_size(pos2(left + icon / 2.0, rect.center().y), Vec2::splat(icon));
            self.icon.paint(ui.painter(), icon_rect, color);
            if let Some(g) = galley {
                let pos = pos2(left + icon + gap, rect.center().y - g.size().y / 2.0);
                ui.painter().galley(pos, g, color);
            }
        }
        resp
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ab_glyph::{Font, FontRef};

    /// Every icon exists in the font it is drawn from.
    #[test]
    fn every_icon_has_a_glyph() {
        let regular = FontRef::try_from_slice(PHOSPHOR).expect("valid font");
        let filled = FontRef::try_from_slice(PHOSPHOR_FILL).expect("valid font");
        for icon in Icon::ALL {
            let (ch, fill) = icon.glyph();
            let font = if fill { &filled } else { &regular };
            assert_ne!(font.glyph_id(ch).0, 0, "{icon:?} is missing");
        }
    }
}
