//! The left rail: one row per section (icon and name). Clicking a section
//! opens its panel beside the rail; clicking the open one closes it, which
//! gives the preview more room.

use eframe::egui::{self, Align2, FontId, Rect, RichText, Sense, StrokeKind, pos2, vec2};

use super::icons::Icon;
use super::theme::Bold;
use crate::app::{EditorApp, InspectorTab, Section};
use crate::i18n::l;

impl Section {
    pub const ALL: [Section; 4] = [
        Section::Media,
        Section::Audio,
        Section::Text,
        Section::Captions,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Section::Media => l("Medya", "Media"),
            Section::Audio => l("Ses", "Audio"),
            Section::Text => l("Yazı", "Text"),
            Section::Captions => l("Altyazı", "Captions"),
        }
    }

    pub fn icon(self) -> Icon {
        match self {
            Section::Media => Icon::Media,
            Section::Audio => Icon::Music,
            Section::Text => Icon::Text,
            Section::Captions => Icon::Captions,
        }
    }

    fn hint(self) -> &'static str {
        match self {
            Section::Media => l(
                "Proje medyası ve kütüphane",
                "Project media and the library",
            ),
            Section::Audio => l(
                "Seslendirme, ses efektleri ve arka plan müziği",
                "Voiceover, sound effects and background music",
            ),
            Section::Text => l("Yazılar, logolar ve resimler", "Texts, logos and images"),
            Section::Captions => l(
                "Otomatik altyazı ve stilleri",
                "Automatic subtitles and their style",
            ),
        }
    }

    /// The inspector tab that belongs to this section, if any.
    fn tab(self) -> Option<InspectorTab> {
        match self {
            Section::Media => None,
            Section::Audio => Some(InspectorTab::Music),
            Section::Text => Some(InspectorTab::Text),
            Section::Captions => Some(InspectorTab::Subtitles),
        }
    }
}

const RAIL_W: f32 = 148.0;
const PANEL_W: f32 = 290.0;

impl EditorApp {
    /// Selecting a title, the music or a voiceover elsewhere (timeline,
    /// preview) switches the tab; open the section that edits it.
    pub(crate) fn sync_section(&mut self) {
        if self.inspector_tab != self.last_tab {
            self.last_tab = self.inspector_tab;
            if let Some(s) = Section::ALL
                .into_iter()
                .find(|s| s.tab() == Some(self.inspector_tab))
            {
                self.section = s;
                self.section_open = true;
            }
        }
    }

    pub(crate) fn rail(&mut self, ui: &mut egui::Ui) {
        egui::Panel::left("rail")
            .resizable(false)
            .exact_size(RAIL_W)
            .show_separator_line(false)
            .frame(
                egui::Frame::new()
                    .fill(super::theme::panel_bg(ui.visuals()))
                    .inner_margin(egui::Margin {
                        left: 10,
                        right: 10,
                        top: 14,
                        bottom: 10,
                    }),
            )
            .show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 2.0;
                for s in Section::ALL {
                    let active = self.section_open && self.section == s;
                    if rail_row(ui, s, active).on_hover_text(s.hint()).clicked() {
                        if active {
                            self.section_open = false;
                        } else {
                            self.section = s;
                            self.section_open = true;
                            if let Some(t) = s.tab() {
                                self.inspector_tab = t;
                                self.last_tab = t;
                            }
                        }
                    }
                }
            });
    }

    pub(crate) fn section_panel(&mut self, ui: &mut egui::Ui) {
        if !self.section_open {
            return;
        }
        egui::Panel::left("section_panel")
            .resizable(false)
            .exact_size(PANEL_W)
            .frame(
                egui::Frame::new()
                    .fill(super::theme::panel_bg(ui.visuals()))
                    .inner_margin(egui::Margin {
                        left: 6,
                        right: 14,
                        top: 14,
                        bottom: 10,
                    }),
            )
            .show(ui, |ui| {
                ui.label(RichText::new(self.section.label()).bold().size(15.0));
                ui.add_space(8.0);
                super::clamped(ui, |ui| {
                    // A line being edited is kept when its panel is left.
                    if self.section != Section::Captions {
                        self.commit_caption_edit();
                    }
                    if self.section == Section::Media {
                        self.media_section(ui);
                        return;
                    }
                    super::fitted_scroll(ui).show(ui, |ui| match self.section {
                        Section::Media => {}
                        Section::Audio => self.music_panel(ui),
                        Section::Text => self.titles_panel(ui),
                        Section::Captions => self.subtitles_panel(ui),
                    });
                });
            });
    }
}

/// One rail row: the icon and the section's name, highlighted when open.
fn rail_row(ui: &mut egui::Ui, s: Section, active: bool) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 38.0), Sense::click());
    if ui.is_rect_visible(rect) {
        let v = ui.visuals();
        let (fill, fg) = if active {
            (v.selection.bg_fill, v.selection.stroke.color)
        } else if resp.hovered() {
            (v.widgets.hovered.weak_bg_fill, v.strong_text_color())
        } else {
            (
                egui::Color32::TRANSPARENT,
                v.widgets.noninteractive.fg_stroke.color,
            )
        };
        let p = ui.painter();
        p.rect(rect, 8.0, fill, egui::Stroke::NONE, StrokeKind::Inside);
        let icon =
            Rect::from_center_size(pos2(rect.left() + 20.0, rect.center().y), vec2(20.0, 20.0));
        s.icon().paint(p, icon, fg);
        let family = if active {
            super::theme::bold_family()
        } else {
            egui::FontFamily::Proportional
        };
        p.text(
            pos2(rect.left() + 40.0, rect.center().y),
            Align2::LEFT_CENTER,
            s.label(),
            FontId::new(13.5, family),
            fg,
        );
    }
    resp
}
