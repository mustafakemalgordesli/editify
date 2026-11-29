use eframe::egui::{self, Color32, RichText};

use crate::app::EditorApp;
use crate::subtitles::style::{Mode, PRESETS, Position, Rgba};
use crate::subtitles::{CaptionJob, Language, model};
use crate::util::fmt_time;

pub(super) fn color32(c: Rgba) -> Color32 {
    Color32::from_rgba_unmultiplied(c[0], c[1], c[2], c[3])
}

pub(super) fn color_row(ui: &mut egui::Ui, label: &str, value: &mut Rgba) -> bool {
    ui.horizontal(|ui| {
        ui.label(label);
        let mut c = color32(*value);
        let changed = ui.color_edit_button_srgba(&mut c).changed();
        if changed {
            *value = c.to_srgba_unmultiplied();
        }
        changed
    })
    .inner
}

impl EditorApp {
    pub(crate) fn subtitles_panel(&mut self, ui: &mut egui::Ui) {
        let weak = ui.visuals().weak_text_color();
        let ctx = ui.ctx().clone();

        // ---- generate ----
        ui.label(RichText::new("Otomatik altyazı").strong());
        egui::ComboBox::from_label("Dil")
            .selected_text(self.project.caption_style.language.label())
            .show_ui(ui, |ui| {
                for l in Language::ALL {
                    ui.selectable_value(&mut self.project.caption_style.language, l, l.label());
                }
            });

        let running = self.caption_run.is_some();
        let selected = self.selected;
        ui.horizontal(|ui| {
            if ui
                .add_enabled(
                    !running && selected.is_some(),
                    egui::Button::new("Bu klibe oluştur"),
                )
                .clicked()
                && let Some(id) = selected
            {
                self.start_captions(&ctx, &[id], false);
            }
            let all: Vec<u64> = self.project.clips.iter().map(|c| c.id).collect();
            if ui
                .add_enabled(
                    !running && !all.is_empty(),
                    egui::Button::new("Tüm kliplere"),
                )
                .clicked()
            {
                self.start_captions(&ctx, &all, false);
            }
        });
        if !model::is_installed() && !running {
            ui.label(
                RichText::new("İlk kullanımda konuşma tanıma modeli bir kez indirilir (~550 MB), sonra internetsiz çalışır.")
                    .small()
                    .color(weak),
            );
        }
        if let Some(run) = &self.caption_run {
            if let Some((done, total)) = run.download {
                ui.label(RichText::new("Model indiriliyor…").small());
                let p = done as f32 / total.max(1) as f32;
                ui.add(egui::ProgressBar::new(p).text(format!(
                    "{} / {} MB",
                    done >> 20,
                    total >> 20
                )));
            }
            for c in &self.project.clips {
                if let CaptionJob::Transcribing { progress } = c.caption_job {
                    ui.label(RichText::new(format!("Yazıya dökülüyor: {}", c.name())).small());
                    ui.add(egui::ProgressBar::new(progress).show_percentage());
                }
            }
            if ui.button("İptal").clicked() {
                self.cancel_captions();
            }
        }
        if let Some(i) = self.selected_index()
            && let CaptionJob::Failed(e) = &self.project.clips[i].caption_job
        {
            ui.label(RichText::new(e).small().color(super::ACCENT));
        }
        ui.separator();

        // ---- style ----
        ui.label(RichText::new("Stil").strong());
        let style = &mut self.project.caption_style;
        ui.horizontal(|ui| {
            ui.selectable_value(&mut style.mode, Mode::Highlight, "Kelime vurgusu");
            ui.selectable_value(&mut style.mode, Mode::Line, "Satır");
        });
        if style.mode == Mode::Highlight {
            ui.horizontal_wrapped(|ui| {
                for (name, col) in PRESETS {
                    let selected = style.highlight == col;
                    let button =
                        egui::Button::new(RichText::new("  ").background_color(color32(col)))
                            .stroke(if selected {
                                egui::Stroke::new(2.0, Color32::WHITE)
                            } else {
                                egui::Stroke::NONE
                            });
                    if ui.add(button).on_hover_text(name).clicked() {
                        style.highlight = col;
                    }
                }
            });
            color_row(ui, "Vurgu rengi", &mut style.highlight);
        }
        color_row(ui, "Yazı rengi", &mut style.text);
        color_row(ui, "Kenarlık", &mut style.outline);
        ui.horizontal(|ui| {
            ui.label("Boyut");
            let mut pct = style.size * 100.0;
            if ui
                .add(
                    egui::Slider::new(&mut pct, 3.0..=10.0)
                        .suffix("%")
                        .max_decimals(1),
                )
                .changed()
            {
                style.size = pct / 100.0;
            }
        });
        ui.horizontal(|ui| {
            ui.label("Konum");
            for p in Position::ALL {
                ui.selectable_value(&mut style.position, p, p.label());
            }
        });
        ui.checkbox(&mut style.uppercase, "BÜYÜK HARF");
        ui.separator();

        // ---- caption list ----
        let Some(idx) = self.selected_index() else {
            ui.label(
                RichText::new("Satırları görmek için bir klip seçin.")
                    .small()
                    .color(weak),
            );
            return;
        };
        let clip_id = self.project.clips[idx].id;
        ui.horizontal(|ui| {
            ui.label(RichText::new("Satırlar").strong());
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui
                    .small_button("SRT kaydet")
                    .on_hover_text("Tüm timeline'ın altyazısı")
                    .clicked()
                {
                    self.save_srt();
                }
                if !self.project.clips[idx].captions.is_empty()
                    && ui.small_button("Temizle").clicked()
                {
                    self.project.clips[idx].captions.clear();
                }
            });
        });
        if self.project.clips[idx].captions.is_empty() {
            ui.label(RichText::new("Bu klipte altyazı yok.").small().color(weak));
            return;
        }

        let clip_start = self.project.clip_start(idx);
        let active = self
            .project
            .caption_at(self.playhead)
            .filter(|(ci, ..)| *ci == idx)
            .map(|(_, c, _)| c);
        let mut seek_to = None;
        let mut remove = None;
        egui::ScrollArea::vertical().auto_shrink([false, true]).show(ui, |ui| {
            let c = &mut self.project.clips[idx];
            let (in_s, out_s, speed) = (c.in_s, c.out_s, c.speed);
            for (ci, cap) in c.captions.iter_mut().enumerate() {
                if cap.end() <= in_s || cap.start() >= out_s {
                    continue; // trimmed away
                }
                let t = clip_start + (cap.start().max(in_s) - in_s) / speed;
                ui.horizontal(|ui| {
                    let label = RichText::new(fmt_time(t)).monospace().small();
                    let label = if active == Some(ci) { label.color(super::ACCENT) } else { label };
                    if ui.link(label).on_hover_text("Bu satıra git").clicked() {
                        seek_to = Some(t + 0.01);
                    }
                    let editing = matches!(&self.caption_edit, Some((id, i, _)) if *id == clip_id && *i == ci);
                    if editing {
                        let (_, _, buf) = self.caption_edit.as_mut().unwrap();
                        let r = ui.add(egui::TextEdit::singleline(buf).desired_width(ui.available_width() - 24.0));
                        r.request_focus();
                        if r.lost_focus() {
                            let text = std::mem::take(buf);
                            cap.set_text(&text);
                            self.caption_edit = None;
                        }
                    } else if ui
                        .add(egui::Label::new(cap.text()).wrap().sense(egui::Sense::click()))
                        .on_hover_text("Düzenlemek için tıklayın")
                        .clicked()
                    {
                        self.caption_edit = Some((clip_id, ci, cap.text()));
                    }
                    if ui.small_button("✕").on_hover_text("Satırı sil").clicked() {
                        remove = Some(ci);
                    }
                });
            }
        });
        if let Some(ci) = remove {
            self.project.clips[idx].captions.remove(ci);
            self.caption_edit = None;
        }
        if let Some(t) = seek_to {
            self.seek(t);
        }
    }
}
