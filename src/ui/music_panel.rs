use crate::ui::theme::Bold;
use eframe::egui::{self, RichText};

use crate::app::{Beats, EditorApp};
use crate::i18n::l;
use crate::media::music::{AUDIO_EXTS, Music};
use crate::util::fmt_time;

impl EditorApp {
    pub(crate) fn pick_music(&mut self) {
        if let Some(path) = rfd::FileDialog::new()
            .add_filter(l("Müzik", "Music"), AUDIO_EXTS)
            .pick_file()
        {
            self.set_music(path);
        }
    }

    pub(crate) fn music_panel(&mut self, ui: &mut egui::Ui) {
        self.voiceover_panel(ui);
        self.sfx_panel(ui);
        let weak = ui.visuals().weak_text_color();
        ui.label(RichText::new(l("Arka plan müziği", "Background music")).bold());
        let Some(m) = &mut self.project.music else {
            ui.label(
                RichText::new(l("Videonun altında çalar; biri konuşurken sesi otomatik kısılır. mp3, m4a, wav, flac, ogg.", "Plays under the video and gets quieter automatically while someone speaks. mp3, m4a, wav, flac, ogg."))
                    .small()
                    .color(weak),
            );
            ui.add_space(4.0);
            if ui.button(l("♪ Müzik ekle…", "♪ Add music…")).clicked() {
                self.pick_music();
            }
            return;
        };

        let beats = self.beats.get(&m.path);
        let mut to_beat = false;
        let before = m.clone();
        ui.label(RichText::new(m.name()).small());
        ui.label(
            RichText::new(t!("Süre {}", "Length {}", fmt_time(m.duration)))
                .small()
                .color(weak),
        );
        let mut replace = false;
        let mut remove = false;
        ui.horizontal(|ui| {
            replace = ui.button(l("Değiştir…", "Change…")).clicked();
            remove = ui.button(l("Kaldır", "Remove")).clicked();
        });
        let to_speech = ui
            .button(l("Bu müzik değil, konuşma", "This is speech, not music"))
            .on_hover_text(l(
                "Konuşma kaydına çevirir: altyazı bundan oluşturulur, videonun sesi altında kısılır",
                "Turns it into a speech track: subtitles are made from it, and the video's sound dips under it",
            ))
            .clicked();
        ui.separator();

        // Label above, slider below: label + slider + value side by side is
        // wider than the inspector and pushes it under the preview.
        ui.label(l("Ses seviyesi", "Volume"));
        super::fit_slider(
            ui,
            egui::Slider::new(&mut m.volume_db, -30.0..=6.0)
                .suffix(" dB")
                .max_decimals(0),
        );

        ui.label(l("Konuşmada kıs", "Duck under speech"))
            .on_hover_text(l(
                "Biri konuşurken müziğin ne kadar kısılacağı (0 = kısma yok)",
                "How much quieter the music gets while someone speaks (0 = not at all)",
            ));
        let mut pct = m.duck * 100.0;
        if super::fit_slider(
            ui,
            egui::Slider::new(&mut pct, 0.0..=100.0)
                .suffix("%")
                .max_decimals(0),
        )
        .changed()
        {
            m.duck = pct / 100.0;
        }

        ui.horizontal(|ui| {
            ui.label(l("Başlangıç", "Start")).on_hover_text(l(
                "Şarkının hangi saniyesinden başlanacağı",
                "Where in the song to start",
            ));
            ui.add(
                egui::DragValue::new(&mut m.offset)
                    .range(0.0..=m.duration)
                    .speed(0.1)
                    .max_decimals(1)
                    .suffix(l(" sn", " s")),
            );
        });

        ui.label(l("Açılış (fade-in)", "Fade in"));
        super::fit_slider(
            ui,
            egui::Slider::new(&mut m.fade_in, 0.0..=5.0)
                .suffix(l(" sn", " s"))
                .max_decimals(1),
        );

        ui.label(l("Kapanış (fade-out)", "Fade out"));
        super::fit_slider(
            ui,
            egui::Slider::new(&mut m.fade_out, 0.0..=5.0)
                .suffix(l(" sn", " s"))
                .max_decimals(1),
        );
        ui.checkbox(
            &mut m.looped,
            l("Video daha uzunsa başa sar", "Loop if the video is longer"),
        );

        ui.separator();
        ui.label(RichText::new(l("Vuruşlar", "Beats")).bold());
        match beats {
            Some(Beats::Ready(b)) if !b.is_empty() => {
                let bpm = crate::media::beats::bpm(b).unwrap_or(0.0);
                ui.label(
                    RichText::new(t!(
                        "{bpm:.0} BPM. Müzik şeridindeki çizgiler vuruşlardır; klip kenarı sürüklenirken onlara yapışır.",
                        "{bpm:.0} BPM. The ticks on the music lane are the beats; clip edges snap to them while you trim."
                    ))
                    .small()
                    .color(weak),
                );
                let label = |n: usize| match n {
                    0 => l("En yakın vuruş", "Nearest beat").to_string(),
                    1 => l("Her vuruşta kes", "Every beat").to_string(),
                    n => t!("{n} vuruşta bir kes", "Every {n} beats"),
                };
                egui::ComboBox::from_id_salt("beats_per_clip")
                    .selected_text(label(self.beats_per_clip))
                    .show_ui(ui, |ui| {
                        for n in [0, 1, 2, 4, 8] {
                            ui.selectable_value(&mut self.beats_per_clip, n, label(n));
                        }
                    });
                to_beat = ui
                    .button(l("Kesimleri vuruşa oturt", "Cut to the beat"))
                    .on_hover_text(l(
                        "Kliplerin sonunu kırparak ya da uzatarak kesimleri vuruşlara getirir. Yazılar ve sesler yerinde kalır. Geri alınabilir.",
                        "Trims or extends the ends of the clips so the cuts fall on beats. Texts and sounds stay where they are. Can be undone.",
                    ))
                    .clicked();
            }
            Some(Beats::Loading) | None => {
                ui.label(
                    RichText::new(l("Vuruşlar aranıyor…", "Looking for beats…"))
                        .small()
                        .color(weak),
                );
            }
            _ => {
                ui.label(
                    RichText::new(l(
                        "Bu müzikte belirgin bir vuruş bulunamadı.",
                        "No clear beat found in this music.",
                    ))
                    .small()
                    .color(weak),
                );
            }
        }

        let changed = *m != before;
        if changed {
            self.project.touch();
        }
        if to_beat {
            let n = match self.project.music.as_ref().map(|m| self.beats.get(&m.path)) {
                Some(Some(Beats::Ready(b))) => self.project.cut_to_music(b, self.beats_per_clip),
                _ => 0,
            };
            if n > 0 {
                self.info(t!(
                    "{n} klip vuruşa oturtuldu",
                    "Clips moved onto the beat: {n}"
                ));
            } else {
                self.info(l(
                    "Değişiklik yok: kesimler zaten vuruşta ya da kesim yok",
                    "Nothing changed: the cuts are already on the beat, or there are none",
                ));
            }
        }
        if to_speech {
            let offset = self.project.music.as_ref().map_or(0.0, |m| m.offset);
            if let Some(id) = self.project.music_to_speech() {
                self.selected_voiceover = Some(id);
                self.info(if offset > 0.0 {
                    l(
                        "Konuşma kaydına çevrildi (timeline'ın başından, dosyanın başından çalar). Altyazı için: Altyazı sekmesi",
                        "Turned into a speech track (from the start of the timeline and of the file). For subtitles: Subtitles tab",
                    )
                } else {
                    l(
                        "Konuşma kaydına çevrildi. Altyazı için: Altyazı sekmesi → Altyazı oluştur",
                        "Turned into a speech track. For subtitles: Subtitles tab → Create subtitles",
                    )
                });
            }
        } else if remove {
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
