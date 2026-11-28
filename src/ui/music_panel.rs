use eframe::egui::{self, RichText};

use crate::app::EditorApp;
use crate::media::music::{AUDIO_EXTS, Music, probe_audio};
use crate::util::fmt_time;

impl EditorApp {
    pub(crate) fn pick_music(&mut self) {
        if let Some(path) = rfd::FileDialog::new()
            .add_filter("Müzik", AUDIO_EXTS)
            .pick_file()
        {
            self.set_music(path);
        }
    }

    /// Uses `path` as the background music, keeping the current settings.
    pub(crate) fn set_music(&mut self, path: std::path::PathBuf) {
        match probe_audio(&path) {
            Ok(duration) => {
                let mut m = self.project.music.take().unwrap_or_default();
                m.path = path;
                m.duration = duration;
                m.offset = 0.0;
                self.info(format!("Müzik eklendi: {}", m.name()));
                self.project.music = Some(m);
                self.project.touch();
            }
            Err(e) => self.error(format!("Müzik eklenemedi: {e}")),
        }
    }

    pub(crate) fn music_panel(&mut self, ui: &mut egui::Ui) {
        let weak = ui.visuals().weak_text_color();
        ui.label(RichText::new("Arka plan müziği").strong());
        let Some(m) = &mut self.project.music else {
            ui.label(
                RichText::new("Videonun altında çalar; biri konuşurken sesi otomatik kısılır. mp3, m4a, wav, flac, ogg.")
                    .small()
                    .color(weak),
            );
            ui.add_space(4.0);
            if ui.button("♪ Müzik ekle…").clicked() {
                self.pick_music();
            }
            return;
        };

        let before = m.clone();
        ui.label(RichText::new(m.name()).small());
        ui.label(
            RichText::new(format!("Süre {}", fmt_time(m.duration)))
                .small()
                .color(weak),
        );
        let mut replace = false;
        let mut remove = false;
        ui.horizontal(|ui| {
            replace = ui.button("Değiştir…").clicked();
            remove = ui.button("Kaldır").clicked();
        });
        ui.separator();

        egui::Grid::new("music")
            .num_columns(2)
            .spacing([8.0, 6.0])
            .show(ui, |ui| {
                ui.label("Ses seviyesi");
                ui.add(
                    egui::Slider::new(&mut m.volume_db, -30.0..=6.0)
                        .suffix(" dB")
                        .max_decimals(0),
                );
                ui.end_row();

                ui.label("Konuşmada kıs")
                    .on_hover_text("Biri konuşurken müziğin ne kadar kısılacağı (0 = kısma yok)");
                let mut pct = m.duck * 100.0;
                if ui
                    .add(
                        egui::Slider::new(&mut pct, 0.0..=100.0)
                            .suffix("%")
                            .max_decimals(0),
                    )
                    .changed()
                {
                    m.duck = pct / 100.0;
                }
                ui.end_row();

                ui.label("Başlangıç")
                    .on_hover_text("Şarkının hangi saniyesinden başlanacağı");
                ui.add(
                    egui::DragValue::new(&mut m.offset)
                        .range(0.0..=m.duration)
                        .speed(0.1)
                        .max_decimals(1)
                        .suffix(" sn"),
                );
                ui.end_row();

                ui.label("Açılış (fade-in)");
                ui.add(
                    egui::Slider::new(&mut m.fade_in, 0.0..=5.0)
                        .suffix(" sn")
                        .max_decimals(1),
                );
                ui.end_row();

                ui.label("Kapanış (fade-out)");
                ui.add(
                    egui::Slider::new(&mut m.fade_out, 0.0..=5.0)
                        .suffix(" sn")
                        .max_decimals(1),
                );
                ui.end_row();
            });
        ui.checkbox(&mut m.looped, "Video daha uzunsa başa sar");

        let changed = *m != before;
        if changed {
            self.project.touch();
        }
        if remove {
            self.project.music = None;
            self.project.touch();
        } else if replace {
            self.pick_music();
        }
    }
}

/// Visible length of the music on the timeline.
pub fn music_span(m: &Music, video: f64) -> f64 {
    if m.looped {
        video
    } else {
        (m.duration - m.offset).clamp(0.0, video)
    }
}
