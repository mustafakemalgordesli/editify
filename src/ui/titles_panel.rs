//! Inspector tab for text and image overlays (logos, watermarks).

use eframe::egui::{self, RichText};

use super::subtitles_panel::{color_row, color32};
use crate::app::EditorApp;
use crate::i18n::l;
use crate::titles::{Animation, COLORS, MIN_LEN, Title};
use crate::util::fmt_time;

impl EditorApp {
    pub(crate) fn titles_panel(&mut self, ui: &mut egui::Ui) {
        let weak = ui.visuals().weak_text_color();
        let has_clips = !self.project.clips.is_empty();
        let dur = self.project.duration();
        let start = self.playhead.min((dur - MIN_LEN).max(0.0));
        ui.horizontal(|ui| {
            if ui
                .add_enabled(has_clips, egui::Button::new(l("+ Yazı", "+ Text")))
                .on_hover_text(l(
                    "Playhead'den başlayan 3 saniyelik bir yazı ekler",
                    "Adds a 3-second text starting at the playhead",
                ))
                .clicked()
            {
                let id = self.project.add_title(Title {
                    start,
                    end: (start + 3.0).min(dur.max(start + MIN_LEN)),
                    ..Title::default()
                });
                self.selected_title = Some(id);
            }
            if ui
                .add_enabled(has_clips, egui::Button::new(l("+ Logo / resim", "+ Logo / image")))
                .on_hover_text(l(
                    "Videonun tamamı boyunca görünen bir logo ya da resim ekler (saydam PNG desteklenir)",
                    "Adds a logo or picture shown over the whole video (transparent PNGs work)",
                ))
                .clicked()
                && let Some(path) = rfd::FileDialog::new()
                    .add_filter(l("Resim", "Image"), crate::media::chroma::IMAGE_EXTS)
                    .pick_file()
            {
                self.add_image_overlay(path);
            }
        });
        if self.project.titles.is_empty() {
            ui.add_space(6.0);
            ui.label(
                RichText::new(l(
                    "Videonun üzerine başlık, açıklama, logo ya da filigran ekleyin. \
                     Önizlemede sürükleyerek yerleştirebilirsiniz.",
                    "Put a title, caption, logo or watermark on the video. \
                     Drag it in the preview to place it.",
                ))
                .small()
                .color(weak),
            );
            return;
        }

        // ---- list ----
        ui.add_space(6.0);
        let mut order: Vec<usize> = (0..self.project.titles.len()).collect();
        order.sort_by(|&a, &b| {
            self.project.titles[a]
                .start
                .total_cmp(&self.project.titles[b].start)
        });
        let mut seek = None;
        for i in order {
            let t = &self.project.titles[i];
            let name = t.display_name();
            let name = if name.is_empty() {
                l("(boş)", "(empty)").to_string()
            } else {
                name
            };
            let icon = if t.image.is_some() { "🖼" } else { "T" };
            let label = format!("{}  {icon}  {}", fmt_time(t.start), name);
            let selected = self.selected_title == Some(t.id);
            if ui.selectable_label(selected, label).clicked() {
                self.selected_title = Some(t.id);
                if !t.visible_at(self.playhead) {
                    seek = Some(t.start);
                }
            }
        }
        if let Some(t) = seek {
            self.seek(t);
        }

        let Some(i) = self
            .selected_title
            .and_then(|id| self.project.title_index(id))
        else {
            ui.add_space(6.0);
            ui.label(
                RichText::new(l(
                    "Düzenlemek için bir yazı seçin.",
                    "Select a text to edit it.",
                ))
                .small()
                .color(weak),
            );
            return;
        };
        ui.separator();

        // ---- editor ----
        let playhead = self.playhead;
        let mut delete = false;
        let mut replace_image = false;
        let t = &mut self.project.titles[i];
        let is_image = t.image.is_some();
        if let Some(p) = &t.image {
            ui.horizontal(|ui| {
                ui.label(RichText::new(t.display_name()).strong());
                if ui.small_button(l("Değiştir…", "Change…")).clicked() {
                    replace_image = true;
                }
            });
            if !p.is_file() {
                ui.label(
                    RichText::new(l("Dosya bulunamadı", "File not found")).color(super::ACCENT),
                );
            }
        } else {
            ui.add(
                egui::TextEdit::multiline(&mut t.text)
                    .desired_rows(2)
                    .desired_width(f32::INFINITY)
                    .hint_text(l(
                        "Yazı (Enter ile yeni satır)",
                        "Text (Enter for a new line)",
                    )),
            );
        }
        ui.add_space(4.0);
        egui::Grid::new("title_time")
            .num_columns(3)
            .spacing([8.0, 6.0])
            .show(ui, |ui| {
                ui.label(l("Başlangıç", "Start"));
                let max_start = (t.end - MIN_LEN).max(0.0);
                ui.add(
                    egui::DragValue::new(&mut t.start)
                        .range(0.0..=max_start)
                        .speed(0.05)
                        .max_decimals(2)
                        .suffix(l(" sn", " s")),
                );
                if ui
                    .small_button("⇤ Playhead")
                    .on_hover_text(l(
                        "Yazıyı playhead'den başlat (süresi korunur)",
                        "Start the text at the playhead (keeps its length)",
                    ))
                    .clicked()
                {
                    let len = t.len();
                    t.start = playhead;
                    t.end = playhead + len;
                }
                ui.end_row();
                ui.label(l("Bitiş", "End"));
                ui.add(
                    egui::DragValue::new(&mut t.end)
                        .range(t.start + MIN_LEN..=dur.max(t.start + MIN_LEN))
                        .speed(0.05)
                        .max_decimals(2)
                        .suffix(l(" sn", " s")),
                );
                if ui
                    .small_button("⇥ Playhead")
                    .on_hover_text(l(
                        "Yazıyı playhead'de bitir",
                        "End the text at the playhead",
                    ))
                    .clicked()
                    && playhead > t.start + MIN_LEN
                {
                    t.end = playhead;
                }
                ui.end_row();
            });

        ui.add_space(6.0);
        ui.horizontal(|ui| {
            // Text: font size by frame height; image: width by frame width.
            let (label, range) = if is_image {
                (l("Genişlik", "Width"), 3.0..=100.0)
            } else {
                (l("Boyut", "Size"), 3.0..=20.0)
            };
            ui.label(label);
            let mut pct = t.size * 100.0;
            if ui
                .add(
                    egui::Slider::new(&mut pct, range)
                        .max_decimals(1)
                        .suffix("%"),
                )
                .changed()
            {
                t.size = pct / 100.0;
            }
        });
        ui.horizontal(|ui| {
            ui.label(l("Opaklık", "Opacity"));
            let mut pct = t.opacity * 100.0;
            if ui
                .add(
                    egui::Slider::new(&mut pct, 5.0..=100.0)
                        .max_decimals(0)
                        .suffix("%"),
                )
                .on_hover_text(l("Filigran için düşürün", "Lower it for a watermark"))
                .changed()
            {
                t.opacity = pct / 100.0;
            }
        });
        if !is_image {
            ui.horizontal_wrapped(|ui| {
                for (name, col) in COLORS {
                    let selected = t.color == col;
                    let button =
                        egui::Button::new(RichText::new("  ").background_color(color32(col)))
                            .stroke(super::theme::swatch_stroke(ui.visuals(), selected));
                    if ui
                        .add(button)
                        .on_hover_text(crate::i18n::color_name(name))
                        .clicked()
                    {
                        t.color = col;
                    }
                }
            });
            color_row(ui, l("Yazı rengi", "Text colour"), &mut t.color);
            ui.checkbox(&mut t.boxed, l("Arka plan kutusu", "Background box"));
            if t.boxed {
                color_row(ui, l("Kutu rengi", "Box colour"), &mut t.box_color);
            } else {
                color_row(ui, l("Kenarlık", "Outline"), &mut t.outline);
            }
        }

        ui.add_space(6.0);
        ui.horizontal(|ui| {
            ui.label(l("Konum", "Position"));
            for (label, y) in [
                (l("Üst", "Top"), 0.18),
                (l("Orta", "Middle"), 0.5),
                (l("Alt", "Bottom"), 0.8),
            ] {
                if ui.small_button(label).clicked() {
                    t.pos = (0.5, y);
                }
            }
        });
        if is_image {
            // Logos usually sit in a corner.
            ui.horizontal(|ui| {
                ui.label(l("Köşe", "Corner"));
                for (label, pos) in [
                    ("↖", (0.14, 0.12)),
                    ("↗", (0.86, 0.12)),
                    ("↙", (0.14, 0.88)),
                    ("↘", (0.86, 0.88)),
                ] {
                    if ui.small_button(label).clicked() {
                        t.pos = pos;
                    }
                }
            });
        }
        ui.label(
            RichText::new(l(
                "İnce ayar için önizlemede sürükleyin.",
                "Drag it in the preview to fine-tune it.",
            ))
            .small()
            .color(weak),
        );

        ui.add_space(6.0);
        ui.horizontal(|ui| {
            ui.label(l("Animasyon", "Animation"));
            egui::ComboBox::from_id_salt("title_anim")
                .selected_text(t.animation.label())
                .show_ui(ui, |ui| {
                    for a in Animation::ALL {
                        ui.selectable_value(&mut t.animation, a, a.label());
                    }
                });
        });

        ui.add_space(6.0);
        let at = (playhead >= t.start && playhead < t.end).then(|| playhead - t.start);
        let pos = t.pos;
        super::keyframe_ui::anim_rows(ui, &mut t.anim, pos, at);

        ui.add_space(10.0);
        if ui.button(l("🗑 Sil", "🗑 Delete")).clicked() {
            delete = true;
        }
        if replace_image
            && let Some(path) = rfd::FileDialog::new()
                .add_filter(l("Resim", "Image"), crate::media::chroma::IMAGE_EXTS)
                .pick_file()
        {
            self.project.titles[i].image = Some(path);
        }
        if delete {
            self.project.titles.remove(i);
            self.selected_title = None;
        }
    }

    /// Adds a logo/picture over the whole video, selected for editing.
    pub(crate) fn add_image_overlay(&mut self, path: std::path::PathBuf) {
        let dur = self.project.duration().max(crate::titles::MIN_LEN);
        let id = self.project.add_title(Title::image(path, 0.0, dur));
        self.selected_title = Some(id);
        self.inspector_tab = crate::app::InspectorTab::Text;
    }
}
