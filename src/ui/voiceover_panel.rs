//! The Voiceover section of the audio tab: recording, the microphone, and
//! the takes' settings.

use crate::ui::theme::Bold;
use eframe::egui::{self, Color32, RichText};

use crate::app::EditorApp;
use crate::i18n::l;
use crate::util::fmt_time;

pub const RECORD_RED: Color32 = Color32::from_rgb(0xE0, 0x3C, 0x3C);

impl EditorApp {
    pub(crate) fn voiceover_panel(&mut self, ui: &mut egui::Ui) {
        let weak = ui.visuals().weak_text_color();
        ui.label(RichText::new(l("Seslendirme", "Voiceover")).bold());

        // ---- recording ----
        if let Some(r) = &self.recorder {
            let (elapsed, level) = (r.elapsed(), r.level());
            ui.horizontal(|ui| {
                if ui
                    .add(
                        super::icons::IconButton::with_text(
                            super::icons::Icon::Stop,
                            l("Kaydı durdur", "Stop recording"),
                        )
                        .color(RECORD_RED),
                    )
                    .clicked()
                {
                    self.pause();
                }
                ui.label(RichText::new(fmt_time(elapsed)).color(RECORD_RED));
            });
            // Level meter: green, yellow near clipping, red when clipping.
            let (rect, _) =
                ui.allocate_exact_size(egui::vec2(ui.available_width(), 6.0), egui::Sense::hover());
            ui.painter()
                .rect_filled(rect, 2.0, super::theme::placeholder(ui.visuals()));
            let col = if level > 0.95 {
                RECORD_RED
            } else if level > 0.7 {
                Color32::from_rgb(0xE0, 0xB0, 0x30)
            } else {
                Color32::from_rgb(0x4C, 0xB0, 0x60)
            };
            let w = rect.width() * level.clamp(0.0, 1.0).sqrt();
            ui.painter().rect_filled(
                egui::Rect::from_min_size(rect.min, egui::vec2(w, rect.height())),
                2.0,
                col,
            );
            ui.label(
                RichText::new(l(
                    "Durdurmak için Space, R ya da Esc.",
                    "Press Space, R or Esc to stop.",
                ))
                .small()
                .color(weak),
            );
        } else {
            if ui
                .add_enabled(
                    !self.project.clips.is_empty(),
                    super::icons::IconButton::with_text(
                        super::icons::Icon::Record,
                        l("Kayda başla", "Record"),
                    )
                    .color(RECORD_RED),
                )
                .on_hover_text(l(
                    "Playhead'den oynatarak mikrofondan kaydeder (R)",
                    "Plays from the playhead and records from the microphone (R)",
                ))
                .clicked()
            {
                self.start_recording();
            }
            ui.label(
                RichText::new(l(
                    "Video playhead'den oynar, siz konuşursunuz; kayıt başladığınız ana yerleşir.",
                    "The video plays from the playhead while you speak; the take lands where you started.",
                ))
                .small()
                .color(weak),
            );
        }

        // ---- microphone and options ----
        let names = self
            .mic_names
            .get_or_insert_with(crate::media::recorder::input_names)
            .clone();
        let current = self
            .settings
            .microphone
            .clone()
            .unwrap_or_else(|| l("Varsayılan mikrofon", "Default microphone").to_string());
        let mut chosen = None;
        ui.horizontal(|ui| {
            egui::ComboBox::from_id_salt("microphone")
                .selected_text(current)
                .width(190.0)
                .show_ui(ui, |ui| {
                    if ui
                        .selectable_label(
                            self.settings.microphone.is_none(),
                            l("Varsayılan mikrofon", "Default microphone"),
                        )
                        .clicked()
                    {
                        chosen = Some(None);
                    }
                    for n in &names {
                        if ui
                            .selectable_label(self.settings.microphone.as_ref() == Some(n), n)
                            .clicked()
                        {
                            chosen = Some(Some(n.clone()));
                        }
                    }
                });
            if ui
                .add(super::icons::IconButton::new(super::icons::Icon::Refresh).small())
                .on_hover_text(l(
                    "Mikrofon listesini yenile",
                    "Refresh the microphone list",
                ))
                .clicked()
            {
                self.mic_names = None;
            }
        });
        if let Some(c) = chosen {
            self.settings.microphone = c;
            self.settings.save();
        }
        if ui
            .checkbox(
                &mut self.settings.mute_while_recording,
                l(
                    "Kayıtta videonun sesini kapat",
                    "Mute the video while recording",
                ),
            )
            .on_hover_text(l(
                "Kulaklık yoksa açık bırakın; yoksa hoparlörden gelen ses de kaydedilir.",
                "Keep this on without headphones, or the speakers get recorded too.",
            ))
            .changed()
        {
            self.settings.save();
        }

        if self.project.voiceovers.is_empty() {
            ui.separator();
            return;
        }
        {
            ui.label(l("Video sesini kıs", "Duck video sound"));
            let mut pct = self.project.voiceover_duck * 100.0;
            if super::fit_slider(
                ui,
                egui::Slider::new(&mut pct, 0.0..=100.0)
                    .max_decimals(0)
                    .suffix("%"),
            )
            .on_hover_text(l(
                "Seslendirme sırasında videonun kendi sesi ne kadar kısılsın",
                "How much the video's own sound is turned down under a voiceover",
            ))
            .changed()
            {
                self.project.voiceover_duck = pct / 100.0;
                self.project.touch();
            }
        }

        // ---- takes ----
        ui.add_space(4.0);
        let mut seek = None;
        for v in &self.project.voiceovers {
            let selected = self.selected_voiceover == Some(v.id);
            let name = v
                .path
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default();
            let label = format!("{}  {name} ({})", fmt_time(v.start), fmt_time(v.duration));
            if ui.selectable_label(selected, label).clicked() {
                self.selected_voiceover = Some(v.id);
                self.selected_sfx = None;
                seek = Some(v.start);
            }
        }
        if let Some(t) = seek {
            self.seek(t);
        }
        let Some(i) = self
            .selected_voiceover
            .and_then(|id| self.project.voiceover_index(id))
        else {
            ui.separator();
            return;
        };
        let dur = self.project.duration();
        let mut delete = false;
        let mut transcribe = false;
        let syncing = self.sync_job.is_some();
        let playhead = self.playhead;
        let mut sync = false;
        let mut split = false;
        let v = &mut self.project.voiceovers[i];
        let before = (
            v.start,
            v.volume_db,
            v.enhance,
            v.offset,
            v.duration,
            v.fade_in,
            v.fade_out,
        );
        egui::Grid::new("take")
            .num_columns(2)
            .spacing([8.0, 4.0])
            .show(ui, |ui| {
                ui.label(l("Başlangıç", "Start"));
                ui.add(
                    egui::DragValue::new(&mut v.start)
                        .range(0.0..=dur.max(0.0))
                        .speed(0.02)
                        .max_decimals(2)
                        .suffix(l(" sn", " s")),
                );
                ui.end_row();
                ui.label(l("Baştan kırp", "Trim start")).on_hover_text(l(
                    "Dosyanın başından atlanan kısım; kaydın geri kalanı yerinde kalır",
                    "How much of the file's start is skipped; the rest of the take stays in place",
                ));
                let mut trim = v.offset;
                if ui
                    .add(
                        egui::DragValue::new(&mut trim)
                            .range(0.0..=(v.file_len() - crate::voiceover::MIN_TAKE).max(0.0))
                            .speed(0.02)
                            .max_decimals(2)
                            .suffix(l(" sn", " s")),
                    )
                    .changed()
                {
                    v.trim_start_to(v.start + trim - v.offset);
                }
                ui.end_row();
                ui.label(l("Uzunluk", "Length"));
                let mut len = v.duration;
                if ui
                    .add(
                        egui::DragValue::new(&mut len)
                            .range(
                                crate::voiceover::MIN_TAKE
                                    ..=(v.file_len() - v.offset).max(crate::voiceover::MIN_TAKE),
                            )
                            .speed(0.02)
                            .max_decimals(2)
                            .suffix(l(" sn", " s")),
                    )
                    .changed()
                {
                    v.trim_end_to(v.start + len);
                }
                ui.end_row();
                ui.label(l("Ses seviyesi", "Volume"));
                ui.add(
                    egui::Slider::new(&mut v.volume_db, -20.0..=12.0)
                        .max_decimals(0)
                        .suffix(" dB"),
                );
                ui.end_row();
                let max = crate::project::MAX_FADE.min(v.duration);
                ui.label(l("Ses girişi", "Fade in")).on_hover_text(l(
                    "Kaydın başında sesin sessizlikten yükselme süresi (kesimlerde tıklamayı önler)",
                    "How long the sound takes to rise from silence at the take's start (avoids clicks at cuts)",
                ));
                ui.add(
                    egui::DragValue::new(&mut v.fade_in)
                        .range(0.0..=max)
                        .speed(0.02)
                        .max_decimals(2)
                        .suffix(l(" sn", " s")),
                );
                ui.end_row();
                ui.label(l("Ses çıkışı", "Fade out")).on_hover_text(l(
                    "Kaydın sonunda sesin sessizliğe inme süresi",
                    "How long the sound takes to fall to silence at the take's end",
                ));
                ui.add(
                    egui::DragValue::new(&mut v.fade_out)
                        .range(0.0..=max)
                        .speed(0.02)
                        .max_decimals(2)
                        .suffix(l(" sn", " s")),
                );
                ui.end_row();
            });
        ui.horizontal_wrapped(|ui| {
            let r = ui
                .add_enabled(!syncing, egui::Button::new(l("Video sesiyle eşle", "Sync with video sound")))
                .on_hover_text(l(
                    "Kaydı, kliplerin kendi sesindeki aynı konuşmaya göre yerleştirir (alkış gerekmez)",
                    "Places the take where the same speech is in the clips' own sound (no clap needed)",
                ));
            sync = r.clicked();
            if syncing {
                ui.spinner();
            }
            let inside = playhead > v.start && playhead < v.end();
            split = ui
                .add_enabled(inside, egui::Button::new(l("Playhead'de böl", "Split at playhead")))
                .on_hover_text("S")
                .clicked();
        });
        ui.checkbox(
            &mut v.enhance,
            l("Sesi otomatik iyileştir", "Enhance the voice automatically"),
        );
        if v.enhance {
            match &v.analysis {
                Some(a) => {
                    ui.label(RichText::new(a.summary()).small().color(weak));
                }
                None => {
                    ui.horizontal(|ui| {
                        ui.spinner();
                        ui.label(
                            RichText::new(l("Ses analiz ediliyor…", "Analysing audio…"))
                                .small()
                                .color(weak),
                        );
                    });
                }
            }
        }
        match &v.caption_job {
            crate::subtitles::CaptionJob::Transcribing { progress } => {
                ui.horizontal(|ui| {
                    ui.spinner();
                    ui.label(
                        RichText::new(t!(
                            "Yazıya dökülüyor: %{:.0}",
                            "Transcribing: {:.0}%",
                            progress * 100.0
                        ))
                        .small(),
                    );
                });
            }
            crate::subtitles::CaptionJob::Failed(e) => {
                ui.label(RichText::new(e).small().color(super::ACCENT));
            }
            crate::subtitles::CaptionJob::Idle if !v.captions.is_empty() => {
                ui.label(
                    RichText::new({
                        let n = v.captions.len();
                        let ps = crate::i18n::plural_s(n);
                        t!("{n} altyazı satırı", "{n} subtitle line{ps}")
                    })
                    .small()
                    .color(weak),
                );
            }
            _ => {}
        }
        let changed = before
            != (
                v.start,
                v.volume_db,
                v.enhance,
                v.offset,
                v.duration,
                v.fade_in,
                v.fade_out,
            );
        ui.horizontal(|ui| {
            if ui
                .button(l("Altyazı oluştur", "Create subtitles"))
                .on_hover_text(l(
                    "Seslendirmeyi yazıya döker; altyazı stili Altyazı sekmesindedir",
                    "Transcribes the voiceover; the subtitle style is in the Subtitles tab",
                ))
                .clicked()
            {
                transcribe = true;
            }
            if ui.button(l("🗑 Sil", "🗑 Delete")).clicked() {
                delete = true;
            }
        });
        if changed {
            self.project.touch();
        }
        if transcribe {
            let id = self.project.voiceovers[i].id;
            self.transcribe_voiceover(id);
        }
        if sync {
            let id = self.project.voiceovers[i].id;
            self.sync_take(id);
        }
        if split {
            self.split_take_at_playhead();
        }
        if delete {
            self.project.voiceovers.remove(i);
            self.selected_voiceover = None;
            self.project.touch();
        }
        ui.separator();
    }
}
