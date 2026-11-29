use eframe::egui::{self, RichText};

use super::PANEL_BG;
use crate::app::{EditorApp, InspectorTab};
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
                    ui.selectable_value(&mut self.inspector_tab, InspectorTab::Clip, "Klip");
                    ui.selectable_value(
                        &mut self.inspector_tab,
                        InspectorTab::Subtitles,
                        "Altyazı",
                    );
                    ui.selectable_value(&mut self.inspector_tab, InspectorTab::Text, "Yazı");
                    ui.selectable_value(&mut self.inspector_tab, InspectorTab::Music, "Müzik");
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
                    ui.label(RichText::new("Klip seçilmedi").color(ui.visuals().weak_text_color()));
                    ui.add_space(6.0);
                    ui.label(
                        RichText::new("Düzenlemek için timeline'dan bir klibe tıklayın.")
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
                        " · sessiz kaynak"
                    }
                ))
                .small()
                .color(ui.visuals().weak_text_color()),
            );
            ui.separator();

            ui.label(RichText::new("Kırp").strong());
            egui::Grid::new("trim")
                .num_columns(3)
                .spacing([8.0, 6.0])
                .show(ui, |ui| {
                    ui.label("Giriş");
                    let max_in = (c.out_s - MIN_LEN).max(0.0);
                    changed |= ui
                        .add(
                            egui::DragValue::new(&mut c.in_s)
                                .range(0.0..=max_in)
                                .speed(0.05)
                                .max_decimals(2)
                                .suffix(" sn"),
                        )
                        .changed();
                    if ui
                        .add_enabled(
                            under_playhead.is_some(),
                            egui::Button::new("⇤ Playhead").small(),
                        )
                        .on_hover_text("Girişi playhead'e ayarla (I)")
                        .clicked()
                    {
                        action = Some("in");
                    }
                    ui.end_row();

                    ui.label("Çıkış");
                    let min_out = c.in_s + MIN_LEN;
                    changed |= ui
                        .add(
                            egui::DragValue::new(&mut c.out_s)
                                .range(min_out..=c.info.duration)
                                .speed(0.05)
                                .max_decimals(2)
                                .suffix(" sn"),
                        )
                        .changed();
                    if ui
                        .add_enabled(
                            under_playhead.is_some(),
                            egui::Button::new("⇥ Playhead").small(),
                        )
                        .on_hover_text("Çıkışı playhead'e ayarla (O)")
                        .clicked()
                    {
                        action = Some("out");
                    }
                    ui.end_row();
                });
            if ui.small_button("Kırpmayı sıfırla").clicked() {
                c.in_s = 0.0;
                c.out_s = c.info.duration;
                changed = true;
            }
            ui.label(
                RichText::new(format!(
                    "Timeline'daki süre: {}",
                    fmt_time(c.timeline_len())
                ))
                .small()
                .color(ui.visuals().weak_text_color()),
            );
            ui.separator();

            ui.label(RichText::new("Hız").strong());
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

            ui.label(RichText::new("Ses ve görüntü").strong());
            changed |= ui
                .add_enabled(
                    c.info.has_audio,
                    egui::Checkbox::new(&mut c.muted, "Sesi kapat"),
                )
                .changed();
            if ui
                .button(format!("↻ 90° döndür  (şu an {}°)", c.rotation.degrees()))
                .clicked()
            {
                c.rotation = c.rotation.next();
                changed = true;
            }
            ui.separator();

            ui.label(RichText::new("Ses iyileştirme").strong());
            changed |= ui
                .add_enabled(
                    c.plays_audio(),
                    egui::Checkbox::new(&mut c.enhance, "Otomatik iyileştir"),
                )
                .on_hover_text(
                    "Gürültü azaltma → EQ → kompresör → de-esser → \
                     loudness (-14 LUFS) → limiter",
                )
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
                        ui.label(RichText::new("Ses analiz ediliyor…").small().color(weak));
                    });
                }
            }
        }
        ui.separator();

        // ---- transition into the next clip ----
        ui.label(RichText::new("Sonraki klibe geçiş").strong());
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
                        .suffix(" sn")
                        .max_decimals(1),
                );
                if effective + 1e-6 < c.transition.duration {
                    ui.label(
                        RichText::new(format!(
                            "Klipler kısa olduğu için {} sn uygulanır.",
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
                .small_button("Tüm kesimlere uygula")
                .on_hover_text("Bu geçişi tüm klip aralarına uygular")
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
                RichText::new("Son klipten sonra geçiş yok.")
                    .small()
                    .color(ui.visuals().weak_text_color()),
            );
        }
        ui.separator();

        // ---- framing (only when the clip is cropped to another shape) ----
        if crate::media::framing::is_cropped(self.project.format, self.project.fill) {
            ui.label(RichText::new("Kadraj").strong())
                .on_hover_text("Çıktı formatına kırpılırken görünen bölge. Önizlemeyi sürükleyerek de kaydırabilirsiniz.");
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
                ["Sol", "Orta", "Sağ"]
            } else {
                ["Üst", "Orta", "Alt"]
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
        ui.label(RichText::new("Otomatik kesme").strong())
            .on_hover_text(
                "Uzun sessizlikleri ve ııı, eee, um gibi dolgu seslerini konuşmaya göre keser",
            );
        let has_audio = self.project.clips[idx].info.has_audio;
        let busy = self.caption_run.is_some() || self.autocut.is_some();
        let opts = &mut self.autocut_opts;
        egui::Grid::new("autocut")
            .num_columns(2)
            .spacing([8.0, 4.0])
            .show(ui, |ui| {
                ui.label("Sessizlik");
                ui.add(
                    egui::Slider::new(&mut opts.min_silence, 0.3..=2.0)
                        .suffix(" sn")
                        .max_decimals(1),
                )
                .on_hover_text("Bundan uzun duraklamalar kesilir");
                ui.end_row();
                ui.label("Kenar payı");
                ui.add(
                    egui::Slider::new(&mut opts.padding, 0.0..=0.3)
                        .suffix(" sn")
                        .max_decimals(2),
                )
                .on_hover_text("Konuşmanın önünde ve arkasında bırakılan boşluk");
                ui.end_row();
            });
        ui.checkbox(
            &mut opts.remove_fillers,
            "Dolgu seslerini de kes (ııı, eee, um…)",
        );
        ui.horizontal(|ui| {
            if ui
                .add_enabled(has_audio && !busy, egui::Button::new("✂ Bu klibi kes"))
                .clicked()
            {
                action = Some("autocut_one");
            }
            if ui
                .add_enabled(!busy, egui::Button::new("Tüm klipler"))
                .clicked()
            {
                action = Some("autocut_all");
            }
        });
        if let Some(run) = &self.autocut {
            let what = if run.transcribing.is_empty() {
                "Ses analiz ediliyor…"
            } else {
                "Konuşma yazıya dökülüyor…"
            };
            ui.horizontal(|ui| {
                ui.spinner();
                ui.label(RichText::new(what).small());
            });
        } else if self.project.clips[idx].captions.is_empty() && has_audio {
            ui.label(
                RichText::new(
                    "Önce konuşma yazıya dökülür; sonuç altyazı olarak da kullanılabilir.",
                )
                .small()
                .color(ui.visuals().weak_text_color()),
            );
        }
        ui.separator();

        ui.horizontal(|ui| {
            if ui
                .add_enabled(idx > 0, egui::Button::new("◀ Sola"))
                .clicked()
            {
                action = Some("left");
            }
            if ui
                .add_enabled(idx + 1 < n, egui::Button::new("Sağa ▶"))
                .clicked()
            {
                action = Some("right");
            }
        });
        ui.horizontal(|ui| {
            if ui.button("✂ Playhead'de böl").on_hover_text("S").clicked() {
                action = Some("split");
            }
            if ui.button("Sil").on_hover_text("Delete").clicked() {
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
