use eframe::egui::{self, Align, Color32, Layout, Rect, RichText, Sense, Vec2, pos2, vec2};

use super::ACCENT;
use crate::app::EditorApp;
use crate::file_actions::PendingAction;
use crate::media::export::output_format;
use crate::media::framing::{Fill, OutputFormat, is_cropped};
use crate::util::{fmt_time, shortcut};

impl EditorApp {
    pub(crate) fn top_bar(&mut self, ui: &mut egui::Ui) {
        egui::Panel::top("top_bar").show(ui, |ui| {
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                ui.label(RichText::new("Editify").strong().size(16.0));
                ui.separator();
                ui.menu_button("Proje", |ui| {
                    let item = |ui: &mut egui::Ui, text: &str, key: &str| {
                        ui.add(egui::Button::new(text).shortcut_text(key)).clicked()
                    };
                    if item(ui, "Yeni", &shortcut("N", false)) {
                        self.request(PendingAction::New);
                    }
                    if item(ui, "Aç…", &shortcut("O", false)) {
                        self.request_open();
                    }
                    ui.separator();
                    if item(ui, "Kaydet", &shortcut("S", false)) {
                        self.save();
                    }
                    if item(ui, "Farklı kaydet…", &shortcut("S", true)) {
                        self.save_as();
                    }
                    ui.separator();
                    if ui
                        .checkbox(&mut self.settings.autosave_project, "Otomatik kaydet")
                        .on_hover_text(
                            "Kaydedilmiş projeleri 30 saniyede bir kendi dosyasına kaydeder. \
                             Kapalıyken de çalışmanız bir kurtarma dosyasında saklanır.",
                        )
                        .changed()
                    {
                        self.settings.save();
                    }
                });
                if ui
                    .add_enabled(self.history.can_undo(), egui::Button::new("↶"))
                    .on_hover_text(format!("Geri al ({})", shortcut("Z", false)))
                    .clicked()
                {
                    self.undo();
                }
                if ui
                    .add_enabled(self.history.can_redo(), egui::Button::new("↷"))
                    .on_hover_text(format!("Yinele ({})", shortcut("Z", true)))
                    .clicked()
                {
                    self.redo();
                }
                ui.separator();
                let enabled = self.ffmpeg_ok;
                if ui
                    .add_enabled(enabled, egui::Button::new("+ Klip Ekle"))
                    .clicked()
                {
                    self.open_dialog();
                }
                let can_export = enabled && !self.project.clips.is_empty();
                if ui
                    .add_enabled(can_export, egui::Button::new("Dışa Aktar"))
                    .clicked()
                {
                    let ctx = ui.ctx().clone();
                    self.start_export(&ctx);
                }
                ui.separator();
                let before = (self.project.format, self.project.fill);
                egui::ComboBox::from_id_salt("format")
                    .selected_text(format!("Format: {}", self.project.format.short_label()))
                    .show_ui(ui, |ui| {
                        for f in OutputFormat::ALL {
                            ui.selectable_value(&mut self.project.format, f, f.label());
                        }
                    });
                if self.project.format != OutputFormat::Original {
                    for f in [Fill::Crop, Fill::Blur] {
                        ui.selectable_value(&mut self.project.fill, f, f.label());
                    }
                }
                if (self.project.format, self.project.fill) != before {
                    self.project.touch();
                }
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if let Some(t) = self.last_autosave {
                        let age = crate::autosave::human_age(t.elapsed().unwrap_or_default());
                        ui.label(
                            RichText::new(format!("✓ otomatik kayıt: {age}"))
                                .small()
                                .color(ui.visuals().weak_text_color()),
                        );
                        ui.separator();
                    }
                    if let Some((msg, is_err)) = &self.message {
                        let color = if *is_err {
                            ACCENT
                        } else {
                            ui.visuals().weak_text_color()
                        };
                        ui.label(RichText::new(msg).color(color));
                    }
                });
            });
            ui.add_space(4.0);
        });
    }

    pub(crate) fn preview(&mut self, ui: &mut egui::Ui) {
        egui::CentralPanel::default().show(ui, |ui| {
            let transport_h = 34.0;
            let avail = ui.available_size();
            let (rect, resp) = ui.allocate_exact_size(
                vec2(avail.x, (avail.y - transport_h).max(80.0)),
                Sense::drag(),
            );
            let mut shown = None;
            let painter = ui.painter_at(rect);
            painter.rect_filled(rect, 4.0, Color32::BLACK);

            match &self.texture {
                Some(tex) if !self.project.clips.is_empty() => {
                    let size = tex.size_vec2();
                    let scale = (rect.width() / size.x).min(rect.height() / size.y);
                    let img = Rect::from_center_size(rect.center(), size * scale);
                    shown = Some(img);
                    painter.image(
                        tex.id(),
                        img,
                        Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)),
                        Color32::WHITE,
                    );
                    if let Some(o) = &self.caption_overlay {
                        let band = Rect::from_min_size(
                            pos2(img.left(), img.top() + o.top * img.height()),
                            vec2(img.width(), o.height * img.height()),
                        );
                        painter.image(
                            o.texture.id(),
                            band,
                            Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)),
                            Color32::WHITE,
                        );
                    }
                }
                _ => {
                    painter.text(
                        rect.center(),
                        egui::Align2::CENTER_CENTER,
                        "Video eklemek için \"+ Klip Ekle\"ye tıklayın\nya da dosyaları buraya sürükleyin",
                        egui::FontId::proportional(15.0),
                        ui.visuals().weak_text_color(),
                    );
                }
            }

            if let Some(img) = shown {
                self.drag_framing(&resp, img);
            }
            self.transport(ui);
        });
    }

    /// Dragging the preview moves the visible part of a cropped clip.
    fn drag_framing(&mut self, resp: &egui::Response, img: Rect) {
        if !is_cropped(self.project.format, self.project.fill) {
            return;
        }
        let Some((idx, _)) = self
            .project
            .locate(self.playhead.min(self.project.duration() - 1e-3))
        else {
            return;
        };
        if resp.hovered() {
            resp.ctx.set_cursor_icon(if resp.dragged() {
                egui::CursorIcon::Grabbing
            } else {
                egui::CursorIcon::Grab
            });
        }
        if !resp.dragged() {
            return;
        }
        let (w, h, _) = output_format(&self.project);
        let c = &mut self.project.clips[idx];
        let (cw, ch) = c.display_size();
        let s = (w as f32 / cw as f32).max(h as f32 / ch as f32);
        // How far (in output pixels) the clip overflows the frame on each axis.
        let (ox, oy) = (cw as f32 * s - w as f32, ch as f32 * s - h as f32);
        let d = resp.drag_delta();
        let px_per_point = w as f32 / img.width();
        let mut changed = false;
        // Dragging right reveals more of the left side, so framing moves left.
        if ox > 1.0 && d.x != 0.0 {
            c.framing.0 = (c.framing.0 - 2.0 * d.x * px_per_point / ox).clamp(-1.0, 1.0);
            changed = true;
        }
        if oy > 1.0 && d.y != 0.0 {
            c.framing.1 = (c.framing.1 - 2.0 * d.y * px_per_point / oy).clamp(-1.0, 1.0);
            changed = true;
        }
        if changed {
            self.project.touch();
        }
    }

    fn transport(&mut self, ui: &mut egui::Ui) {
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            let has_clips = !self.project.clips.is_empty();
            let play_label = if self.playing { "⏸" } else { "▶" };
            if ui
                .add_enabled(
                    has_clips,
                    egui::Button::new(RichText::new(play_label).size(16.0))
                        .min_size(Vec2::new(36.0, 22.0)),
                )
                .on_hover_text("Oynat / Duraklat (Space)")
                .clicked()
            {
                self.toggle_play();
            }
            if ui
                .add_enabled(has_clips, egui::Button::new("⏮"))
                .on_hover_text("Başa dön (Home)")
                .clicked()
            {
                self.seek(0.0);
            }

            let dur = self.project.duration();
            ui.label(
                RichText::new(format!("{} / {}", fmt_time(self.playhead), fmt_time(dur)))
                    .monospace(),
            );

            let mut t = self.playhead;
            ui.spacing_mut().slider_width = ui.available_width() - 8.0;
            let resp = ui.add_enabled(
                has_clips,
                egui::Slider::new(&mut t, 0.0..=dur.max(0.001)).show_value(false),
            );
            if resp.changed() {
                self.seek(t);
            }
        });
    }
}
