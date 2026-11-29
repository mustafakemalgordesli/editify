//! Inspector tab for text overlays.

use eframe::egui::{self, Color32, RichText};

use super::subtitles_panel::{color_row, color32};
use crate::app::EditorApp;
use crate::titles::{Animation, COLORS, MIN_LEN, Title};
use crate::util::fmt_time;

impl EditorApp {
    pub(crate) fn titles_panel(&mut self, ui: &mut egui::Ui) {
        let weak = ui.visuals().weak_text_color();
        let has_clips = !self.project.clips.is_empty();
        if ui
            .add_enabled(has_clips, egui::Button::new("+ Yazı ekle"))
            .on_hover_text("Playhead'den başlayan 3 saniyelik bir yazı ekler")
            .clicked()
        {
            let dur = self.project.duration();
            let start = self.playhead.min((dur - MIN_LEN).max(0.0));
            let id = self.project.add_title(Title {
                start,
                end: (start + 3.0).min(dur.max(start + MIN_LEN)),
                ..Title::default()
            });
            self.selected_title = Some(id);
        }
        if self.project.titles.is_empty() {
            ui.add_space(6.0);
            ui.label(
                RichText::new(
                    "Videonun üzerine başlık, açıklama ya da çağrı yazısı ekleyin. \
                     Yazıyı önizlemede sürükleyerek yerleştirebilirsiniz.",
                )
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
            let first_line = t.text.lines().next().unwrap_or("").trim();
            let name = if first_line.is_empty() {
                "(boş)"
            } else {
                first_line
            };
            let label = format!("{}  {}", fmt_time(t.start), name);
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
                RichText::new("Düzenlemek için bir yazı seçin.")
                    .small()
                    .color(weak),
            );
            return;
        };
        ui.separator();

        // ---- editor ----
        let dur = self.project.duration();
        let playhead = self.playhead;
        let mut delete = false;
        let t = &mut self.project.titles[i];
        ui.add(
            egui::TextEdit::multiline(&mut t.text)
                .desired_rows(2)
                .desired_width(f32::INFINITY)
                .hint_text("Yazı (Enter ile yeni satır)"),
        );
        ui.add_space(4.0);
        egui::Grid::new("title_time")
            .num_columns(3)
            .spacing([8.0, 6.0])
            .show(ui, |ui| {
                ui.label("Başlangıç");
                let max_start = (t.end - MIN_LEN).max(0.0);
                ui.add(
                    egui::DragValue::new(&mut t.start)
                        .range(0.0..=max_start)
                        .speed(0.05)
                        .max_decimals(2)
                        .suffix(" sn"),
                );
                if ui
                    .small_button("⇤ Playhead")
                    .on_hover_text("Yazıyı playhead'den başlat (süresi korunur)")
                    .clicked()
                {
                    let len = t.len();
                    t.start = playhead;
                    t.end = playhead + len;
                }
                ui.end_row();
                ui.label("Bitiş");
                ui.add(
                    egui::DragValue::new(&mut t.end)
                        .range(t.start + MIN_LEN..=dur.max(t.start + MIN_LEN))
                        .speed(0.05)
                        .max_decimals(2)
                        .suffix(" sn"),
                );
                if ui
                    .small_button("⇥ Playhead")
                    .on_hover_text("Yazıyı playhead'de bitir")
                    .clicked()
                    && playhead > t.start + MIN_LEN
                {
                    t.end = playhead;
                }
                ui.end_row();
            });

        ui.add_space(6.0);
        ui.horizontal(|ui| {
            ui.label("Boyut");
            let mut pct = t.size * 100.0;
            if ui
                .add(
                    egui::Slider::new(&mut pct, 3.0..=20.0)
                        .max_decimals(1)
                        .suffix("%"),
                )
                .changed()
            {
                t.size = pct / 100.0;
            }
        });
        ui.horizontal_wrapped(|ui| {
            for (name, col) in COLORS {
                let selected = t.color == col;
                let button = egui::Button::new(RichText::new("  ").background_color(color32(col)))
                    .stroke(if selected {
                        egui::Stroke::new(2.0, Color32::WHITE)
                    } else {
                        egui::Stroke::new(1.0, Color32::from_gray(70))
                    });
                if ui.add(button).on_hover_text(name).clicked() {
                    t.color = col;
                }
            }
        });
        color_row(ui, "Yazı rengi", &mut t.color);
        ui.checkbox(&mut t.boxed, "Arka plan kutusu");
        if t.boxed {
            color_row(ui, "Kutu rengi", &mut t.box_color);
        } else {
            color_row(ui, "Kenarlık", &mut t.outline);
        }

        ui.add_space(6.0);
        ui.horizontal(|ui| {
            ui.label("Konum");
            for (label, y) in [("Üst", 0.18), ("Orta", 0.5), ("Alt", 0.8)] {
                if ui.small_button(label).clicked() {
                    t.pos = (0.5, y);
                }
            }
        });
        ui.label(
            RichText::new("İnce ayar için yazıyı önizlemede sürükleyin.")
                .small()
                .color(weak),
        );

        ui.add_space(6.0);
        ui.horizontal(|ui| {
            ui.label("Animasyon");
            egui::ComboBox::from_id_salt("title_anim")
                .selected_text(t.animation.label())
                .show_ui(ui, |ui| {
                    for a in Animation::ALL {
                        ui.selectable_value(&mut t.animation, a, a.label());
                    }
                });
        });

        ui.add_space(10.0);
        if ui.button("🗑 Yazıyı sil").clicked() {
            delete = true;
        }
        if delete {
            self.project.titles.remove(i);
            self.selected_title = None;
        }
    }
}
