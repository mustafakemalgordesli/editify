use eframe::egui::{self, RichText};

use super::PANEL_BG;
use crate::app::{EditorApp, InspectorTab};
use crate::i18n::l;
use crate::project::{EnhanceState, MIN_LEN};
use crate::util::fmt_time;

impl EditorApp {
    pub(crate) fn inspector(&mut self, ui: &mut egui::Ui) {
        egui::Panel::right("inspector")
            .resizable(false)
            .exact_size(270.0)
            .frame(egui::Frame::new().fill(PANEL_BG).inner_margin(12.0))
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.selectable_value(
                        &mut self.inspector_tab,
                        InspectorTab::Clip,
                        l("Klip", "Clip"),
                    );
                    ui.selectable_value(
                        &mut self.inspector_tab,
                        InspectorTab::Subtitles,
                        l("Altyazı", "Subtitles"),
                    );
                    ui.selectable_value(
                        &mut self.inspector_tab,
                        InspectorTab::Text,
                        l("Yazı", "Text"),
                    );
                    ui.selectable_value(
                        &mut self.inspector_tab,
                        InspectorTab::Music,
                        l("Müzik", "Music"),
                    );
                });
                ui.separator();
                if self.inspector_tab == InspectorTab::Subtitles {
                    egui::ScrollArea::vertical().show(ui, |ui| self.subtitles_panel(ui));
                    return;
                }
                if self.inspector_tab == InspectorTab::Text {
                    egui::ScrollArea::vertical().show(ui, |ui| self.titles_panel(ui));
                    return;
                }
                if self.inspector_tab == InspectorTab::Music {
                    egui::ScrollArea::vertical().show(ui, |ui| self.music_panel(ui));
                    return;
                }
                let Some(idx) = self.selected_index() else {
                    ui.label(
                        RichText::new(l("Klip seçilmedi", "No clip selected"))
                            .color(ui.visuals().weak_text_color()),
                    );
                    ui.add_space(6.0);
                    ui.label(
                        RichText::new(l(
                            "Düzenlemek için timeline'dan bir klibe tıklayın.",
                            "Click a clip on the timeline to edit it.",
                        ))
                        .small()
                        .color(ui.visuals().weak_text_color()),
                    );
                    return;
                };
                self.clip_inspector(ui, idx);
            });
    }

    fn clip_inspector(&mut self, ui: &mut egui::Ui, idx: usize) {
        let under_playhead = self
            .project
            .locate(self.playhead)
            .filter(|(i, _)| *i == idx)
            .map(|(_, s)| s);
        let n = self.project.clips.len();
        let mut changed = false;
        let mut action: Option<&str> = None;

        {
            let c = &mut self.project.clips[idx];
            ui.label(RichText::new(c.name()).strong().size(14.0));
            ui.label(
                RichText::new(format!(
                    "{}×{} · {:.2} fps · {}{}",
                    c.info.width,
                    c.info.height,
                    c.info.fps,
                    fmt_time(c.info.duration),
                    if c.info.has_audio {
                        ""
                    } else {
                        l(" · sessiz kaynak", " · silent source")
                    }
                ))
                .small()
                .color(ui.visuals().weak_text_color()),
            );
            ui.separator();

            ui.label(RichText::new(l("Kırp", "Trim")).strong());
            egui::Grid::new("trim")
                .num_columns(3)
                .spacing([8.0, 6.0])
                .show(ui, |ui| {
                    ui.label(l("Giriş", "In"));
                    let max_in = (c.out_s - MIN_LEN).max(0.0);
                    changed |= ui
                        .add(
                            egui::DragValue::new(&mut c.in_s)
                                .range(0.0..=max_in)
                                .speed(0.05)
                                .max_decimals(2)
                                .suffix(l(" sn", " s")),
                        )
                        .changed();
                    if ui
                        .add_enabled(
                            under_playhead.is_some(),
                            egui::Button::new("⇤ Playhead").small(),
                        )
                        .on_hover_text(l(
                            "Girişi playhead'e ayarla (I)",
                            "Set the in point to the playhead (I)",
                        ))
                        .clicked()
                    {
                        action = Some("in");
                    }
                    ui.end_row();

                    ui.label(l("Çıkış", "Out"));
                    let min_out = c.in_s + MIN_LEN;
                    changed |= ui
                        .add(
                            egui::DragValue::new(&mut c.out_s)
                                .range(min_out..=c.info.duration)
                                .speed(0.05)
                                .max_decimals(2)
                                .suffix(l(" sn", " s")),
                        )
                        .changed();
                    if ui
                        .add_enabled(
                            under_playhead.is_some(),
                            egui::Button::new("⇥ Playhead").small(),
                        )
                        .on_hover_text(l(
                            "Çıkışı playhead'e ayarla (O)",
                            "Set the out point to the playhead (O)",
                        ))
                        .clicked()
                    {
                        action = Some("out");
                    }
                    ui.end_row();
                });
            if ui
                .small_button(l("Kırpmayı sıfırla", "Reset trim"))
                .clicked()
            {
                c.in_s = 0.0;
                c.out_s = c.info.duration;
                changed = true;
            }
            ui.label(
                RichText::new(t!(
                    "Timeline'daki süre: {}",
                    "Length on the timeline: {}",
                    fmt_time(c.timeline_len())
                ))
                .small()
                .color(ui.visuals().weak_text_color()),
            );
            ui.separator();

            ui.label(RichText::new(l("Hız", "Speed")).strong());
            changed |= ui
                .add(
                    egui::Slider::new(&mut c.speed, 0.25..=4.0)
                        .logarithmic(true)
                        .suffix("x")
                        .max_decimals(2),
                )
                .changed();
            ui.horizontal(|ui| {
                for s in [0.5, 1.0, 1.5, 2.0] {
                    if ui
                        .selectable_label((c.speed - s).abs() < 1e-6, format!("{s}x"))
                        .clicked()
                    {
                        c.speed = s;
                        changed = true;
                    }
                }
            });
            ui.separator();

            ui.label(RichText::new(l("Ses ve görüntü", "Audio and picture")).strong());
            changed |= ui
                .add_enabled(
                    c.info.has_audio,
                    egui::Checkbox::new(&mut c.muted, l("Sesi kapat", "Mute")),
                )
                .changed();
            if ui
                .button(t!(
                    "↻ 90° döndür  (şu an {}°)",
                    "↻ Rotate 90°  (now {}°)",
                    c.rotation.degrees()
                ))
                .clicked()
            {
                c.rotation = c.rotation.next();
                changed = true;
            }
            ui.separator();

            ui.label(RichText::new(l("Ses iyileştirme", "Audio enhancement")).strong());
            changed |= ui
                .add_enabled(
                    c.plays_audio(),
                    egui::Checkbox::new(
                        &mut c.enhance,
                        l("Otomatik iyileştir", "Enhance automatically"),
                    ),
                )
                .on_hover_text(l(
                    "Gürültü azaltma → EQ → kompresör → de-esser → \
                     loudness (-14 LUFS) → limiter",
                    "Noise reduction → EQ → compressor → de-esser → \
                     loudness (-14 LUFS) → limiter",
                ))
                .changed();
            if c.enhance && c.plays_audio() {
                let weak = ui.visuals().weak_text_color();
                if let Some(a) = c.enhance_ready() {
                    ui.label(RichText::new(a.summary()).small().color(weak));
                } else if let EnhanceState::Failed { range, error } = &c.enhance_state
                    && *range == c.range()
                {
                    ui.label(RichText::new(error).small().color(super::ACCENT));
                } else {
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
        ui.separator();

        // ---- transition into the next clip ----
        ui.label(RichText::new(l("Sonraki klibe geçiş", "Transition to next clip")).strong());
        if idx + 1 < n {
            use crate::media::transition::{MAX_DURATION, MIN_DURATION, TransitionKind};
            let effective = self.project.transition_half(idx) * 2.0;
            let c = &mut self.project.clips[idx];
            let before = c.transition;
            egui::ComboBox::from_id_salt("transition")
                .selected_text(c.transition.kind.label())
                .width(200.0)
                .show_ui(ui, |ui| {
                    for k in TransitionKind::ALL {
                        ui.selectable_value(&mut c.transition.kind, k, k.label());
                    }
                });
            if !c.transition.is_none() {
                ui.add(
                    egui::Slider::new(&mut c.transition.duration, MIN_DURATION..=MAX_DURATION)
                        .suffix(l(" sn", " s"))
                        .max_decimals(1),
                );
                if effective + 1e-6 < c.transition.duration {
                    ui.label(
                        RichText::new(t!(
                            "Klipler kısa olduğu için {} sn uygulanır.",
                            "The clips are short, so {} s is used.",
                            crate::util::num((effective * 10.0).round() / 10.0)
                        ))
                        .small()
                        .color(ui.visuals().weak_text_color()),
                    );
                }
            }
            if c.transition != before {
                changed = true;
            }
            if ui
                .small_button(l("Tüm kesimlere uygula", "Apply to all cuts"))
                .on_hover_text(l(
                    "Bu geçişi tüm klip aralarına uygular",
                    "Puts this transition between every pair of clips",
                ))
                .clicked()
            {
                let tr = self.project.clips[idx].transition;
                for c in &mut self.project.clips {
                    c.transition = tr;
                }
                changed = true;
            }
        } else {
            ui.label(
                RichText::new(l(
                    "Son klipten sonra geçiş yok.",
                    "There's no transition after the last clip.",
                ))
                .small()
                .color(ui.visuals().weak_text_color()),
            );
        }
        ui.separator();

        // ---- framing (only when the clip is cropped to another shape) ----
        if crate::media::framing::is_cropped(self.project.format, self.project.fill) {
            ui.label(RichText::new(l("Kadraj", "Framing")).strong())
                .on_hover_text(l("Çıktı formatına kırpılırken görünen bölge. Önizlemeyi sürükleyerek de kaydırabilirsiniz.", "The part of the frame that stays visible when cropping to the output format. You can also drag the preview."));
            let (w, h, _) = crate::media::export::output_format(&self.project);
            let c = &mut self.project.clips[idx];
            let (cw, ch) = c.display_size();
            // The clip overflows sideways when it is relatively wider than the frame.
            let wide = cw as f32 / ch as f32 > w as f32 / h as f32;
            let axis = if wide {
                &mut c.framing.0
            } else {
                &mut c.framing.1
            };
            let labels = if wide {
                [l("Sol", "Left"), l("Orta", "Middle"), l("Sağ", "Right")]
            } else {
                [l("Üst", "Top"), l("Orta", "Middle"), l("Alt", "Bottom")]
            };
            ui.horizontal(|ui| {
                for (label, v) in labels.iter().zip([-1.0f32, 0.0, 1.0]) {
                    if ui
                        .selectable_label((*axis - v).abs() < 0.01, *label)
                        .clicked()
                    {
                        *axis = v;
                        changed = true;
                    }
                }
            });
            let mut pct = *axis * 100.0;
            if ui
                .add(
                    egui::Slider::new(&mut pct, -100.0..=100.0)
                        .suffix("%")
                        .max_decimals(0)
                        .show_value(true),
                )
                .changed()
            {
                *axis = pct / 100.0;
                changed = true;
            }
            ui.separator();
        }

        // ---- auto-cut ----
        ui.label(RichText::new(l("Otomatik kesme", "Auto-cut")).strong())
            .on_hover_text(l(
                "Uzun sessizlikleri ve ııı, eee, um gibi dolgu seslerini konuşmaya göre keser",
                "Cuts long silences and filler sounds like um, uh, ııı, eee based on the speech",
            ));
        let has_audio = self.project.clips[idx].info.has_audio;
        let busy = self.caption_run.is_some() || self.autocut.is_some();
        let opts = &mut self.autocut_opts;
        egui::Grid::new("autocut")
            .num_columns(2)
            .spacing([8.0, 4.0])
            .show(ui, |ui| {
                ui.label(l("Sessizlik", "Silence"));
                ui.add(
                    egui::Slider::new(&mut opts.min_silence, 0.3..=2.0)
                        .suffix(l(" sn", " s"))
                        .max_decimals(1),
                )
                .on_hover_text(l(
                    "Bundan uzun duraklamalar kesilir",
                    "Pauses longer than this are cut",
                ));
                ui.end_row();
                ui.label(l("Kenar payı", "Padding"));
                ui.add(
                    egui::Slider::new(&mut opts.padding, 0.0..=0.3)
                        .suffix(l(" sn", " s"))
                        .max_decimals(2),
                )
                .on_hover_text(l(
                    "Konuşmanın önünde ve arkasında bırakılan boşluk",
                    "Room left before and after speech",
                ));
                ui.end_row();
            });
        ui.checkbox(
            &mut opts.remove_fillers,
            l(
                "Dolgu seslerini de kes (ııı, eee, um…)",
                "Also cut filler sounds (um, uh, ııı…)",
            ),
        );
        ui.horizontal(|ui| {
            if ui
                .add_enabled(
                    has_audio && !busy,
                    egui::Button::new(l("✂ Bu klibi kes", "✂ Cut this clip")),
                )
                .clicked()
            {
                action = Some("autocut_one");
            }
            if ui
                .add_enabled(!busy, egui::Button::new(l("Tüm klipler", "All clips")))
                .clicked()
            {
                action = Some("autocut_all");
            }
        });
        if let Some(run) = &self.autocut {
            let what = if run.transcribing.is_empty() {
                l("Ses analiz ediliyor…", "Analysing audio…")
            } else {
                l("Konuşma yazıya dökülüyor…", "Transcribing speech…")
            };
            ui.horizontal(|ui| {
                ui.spinner();
                ui.label(RichText::new(what).small());
            });
        } else if self.project.clips[idx].captions.is_empty() && has_audio {
            ui.label(
                RichText::new(l(
                    "Önce konuşma yazıya dökülür; sonuç altyazı olarak da kullanılabilir.",
                    "The speech is transcribed first; the result can also be used as subtitles.",
                ))
                .small()
                .color(ui.visuals().weak_text_color()),
            );
        }
        ui.separator();

        ui.horizontal(|ui| {
            if ui
                .add_enabled(idx > 0, egui::Button::new(l("◀ Sola", "◀ Left")))
                .clicked()
            {
                action = Some("left");
            }
            if ui
                .add_enabled(idx + 1 < n, egui::Button::new(l("Sağa ▶", "Right ▶")))
                .clicked()
            {
                action = Some("right");
            }
        });
        ui.horizontal(|ui| {
            if ui
                .button(l("✂ Playhead'de böl", "✂ Split at playhead"))
                .on_hover_text("S")
                .clicked()
            {
                action = Some("split");
            }
            if ui
                .button(l("Sil", "Delete"))
                .on_hover_text("Delete")
                .clicked()
            {
                action = Some("delete");
            }
        });

        if changed {
            self.project.touch();
            self.seek(self.playhead.min(self.project.duration()));
        }
        match action {
            Some("in") => self.mark(true),
            Some("out") => self.mark(false),
            Some("left") => {
                self.project.move_clip(idx, idx - 1);
                self.seek(self.playhead);
            }
            Some("right") => {
                self.project.move_clip(idx, idx + 1);
                self.seek(self.playhead);
            }
            Some("split") => self.split_at_playhead(),
            Some("delete") => self.delete_selected(),
            Some("autocut_one") => {
                let id = self.project.clips[idx].id;
                self.auto_cut(&ui.ctx().clone(), &[id]);
            }
            Some("autocut_all") => {
                let ids: Vec<u64> = self.project.clips.iter().map(|c| c.id).collect();
                self.auto_cut(&ui.ctx().clone(), &ids);
            }
            _ => {}
        }
    }
}
