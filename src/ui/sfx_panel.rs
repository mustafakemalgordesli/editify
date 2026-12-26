//! The Sound effects section of the audio tab.

use eframe::egui::{self, RichText};

use super::icons::{Icon, IconButton};
use crate::app::EditorApp;
use crate::i18n::l;
use crate::media::music::AUDIO_EXTS;
use crate::sfx::{Sfx, Sound};
use crate::ui::theme::Bold;
use crate::util::fmt_time;

impl EditorApp {
    /// Adds a built-in sound at the playhead.
    fn add_sound(&mut self, sound: Sound) {
        let id = self.project.add_sfx(Sfx::built_in(sound, self.playhead));
        self.select_sfx(id);
        self.listen(sound);
    }

    pub(crate) fn select_sfx(&mut self, id: u64) {
        self.selected_sfx = Some(id);
        self.selected_voiceover = None;
        self.inspector_tab = crate::app::InspectorTab::Music;
    }

    pub(crate) fn sfx_panel(&mut self, ui: &mut egui::Ui) {
        let weak = ui.visuals().weak_text_color();
        ui.label(RichText::new(l("Ses efektleri", "Sound effects")).bold());
        ui.label(
            RichText::new(l(
                "Tıklayınca oynatma çizgisine eklenir. Yalnızca dinlemek için sağ tıklayın.",
                "Click to add at the playhead. Right-click to only listen.",
            ))
            .small()
            .color(weak),
        );
        ui.add_space(4.0);
        let enabled = !self.project.clips.is_empty();
        let mut add = None;
        let mut listen = None;
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = egui::vec2(4.0, 4.0);
            for s in Sound::ALL {
                let r = ui.button(RichText::new(s.label()).size(12.0));
                if r.secondary_clicked() {
                    listen = Some(s);
                } else if r.clicked() {
                    add = Some(s);
                }
            }
        });
        if let Some(s) = listen {
            self.listen(s);
        }
        if let Some(s) = add {
            if enabled {
                self.add_sound(s);
            } else {
                self.listen(s);
                self.info(l(
                    "Ses efekti eklemek için önce bir video ekleyin",
                    "Add a video first, then sound effects",
                ));
            }
        }
        ui.add_space(4.0);
        ui.horizontal_wrapped(|ui| {
            if ui
                .add_enabled(enabled, egui::Button::new(l("Dosyadan…", "From a file…")))
                .clicked()
                && let Some(path) = rfd::FileDialog::new()
                    .add_filter(l("Ses", "Audio"), AUDIO_EXTS)
                    .pick_file()
            {
                self.load_sfx(path, self.playhead);
            }
            if ui
                .add_enabled(enabled, egui::Button::new(l("Otomatik ekle", "Add to match")))
                .on_hover_text(l(
                    "Geçişlere vuuş, yazılara pop, anlık efektlere uygun ses koyar",
                    "Puts a whoosh on transitions, a pop on texts and fitting sounds on momentary effects",
                ))
                .clicked()
            {
                let n = self.project.add_matching_sfx();
                if n > 0 {
                    self.info(t!("{n} ses efekti eklendi", "Sound effects added: {n}"));
                } else {
                    self.info(l(
                        "Eklenecek yer yok: geçiş, yazı ya da anlık efekt bulunamadı (veya sesleri zaten var)",
                        "Nothing to add: no transitions, texts or momentary effects without a sound",
                    ));
                }
            }
        });

        // ---- the selected one, then all on the timeline ----
        if let Some(i) = self.selected_sfx.and_then(|id| self.project.sfx_index(id)) {
            let s = &mut self.project.sfx[i];
            let before = s.clone();
            ui.horizontal(|ui| {
                ui.label(l("Başlangıç", "Start"));
                ui.add(
                    egui::DragValue::new(&mut s.start)
                        .range(0.0..=f64::MAX)
                        .speed(0.02)
                        .max_decimals(2)
                        .suffix(l(" sn", " s")),
                );
            });
            ui.label(l("Ses seviyesi", "Volume"));
            super::fit_slider(
                ui,
                egui::Slider::new(&mut s.volume_db, -30.0..=12.0)
                    .suffix(" dB")
                    .max_decimals(0),
            );
            if *s != before {
                self.project.touch();
            }
        }
        let mut order: Vec<usize> = (0..self.project.sfx.len()).collect();
        order.sort_by(|&a, &b| {
            self.project.sfx[a]
                .start
                .total_cmp(&self.project.sfx[b].start)
        });
        let mut select = None;
        let mut remove = None;
        for i in order {
            let s = &self.project.sfx[i];
            ui.horizontal(|ui| {
                let on = self.selected_sfx == Some(s.id);
                let text = format!("{}  {}", fmt_time(s.start), s.name());
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui
                        .add(IconButton::new(Icon::Close).small())
                        .on_hover_text(l("Kaldır", "Remove"))
                        .clicked()
                    {
                        remove = Some(i);
                    }
                    ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                        if ui
                            .add(egui::Button::selectable(on, text).truncate())
                            .clicked()
                        {
                            select = Some((s.id, s.start));
                        }
                    });
                });
            });
        }
        if let Some(i) = remove {
            self.project.sfx.remove(i);
            self.project.touch();
        }
        if let Some((id, t)) = select {
            self.select_sfx(id);
            self.seek(t);
        }
        ui.separator();
    }
}
