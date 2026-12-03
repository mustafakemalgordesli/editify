//! Inspector for a selected picture-in-picture.

use crate::ui::theme::Bold;
use eframe::egui::{self, RichText};

use super::subtitles_panel::color_row;
use crate::app::EditorApp;
use crate::i18n::l;
use crate::media::effects::{Effect, EffectKind};
use crate::media::grade::Preset;
use crate::pip::Shape;
use crate::project::MIN_LEN;
use crate::util::fmt_time;

impl EditorApp {
    pub(crate) fn pip_inspector(&mut self, ui: &mut egui::Ui, i: usize) {
        let weak = ui.visuals().weak_text_color();
        let dur = self.project.duration();
        let playhead = self.playhead;
        let mut delete = false;
        let mut layer: Option<bool> = None;
        let tracks = self.project.pip_tracks();
        let p = &mut self.project.pips[i];
        let id = p.id();
        let before = p.clone();
        ui.horizontal(|ui| {
            ui.label(RichText::new("⧉").size(14.0));
            ui.label(RichText::new(p.clip.name()).bold().size(14.0));
        });
        ui.label(
            RichText::new(l("Resim içinde resim", "Picture-in-picture"))
                .small()
                .color(weak),
        );
        ui.separator();

        // ---- timing ----
        egui::Grid::new("pip_time")
            .num_columns(3)
            .spacing([8.0, 6.0])
            .show(ui, |ui| {
                ui.label(l("Başlangıç", "Start"));
                ui.add(
                    egui::DragValue::new(&mut p.start)
                        .range(0.0..=dur.max(0.0))
                        .speed(0.05)
                        .max_decimals(2)
                        .suffix(l(" sn", " s")),
                );
                if ui
                    .small_button("⇤ Playhead")
                    .on_hover_text(l("Playhead'den başlat", "Start at the playhead"))
                    .clicked()
                {
                    p.start = playhead;
                }
                ui.end_row();
                ui.label(l("Katman", "Track"));
                ui.label(format!("{} / {tracks}", p.track + 1));
                ui.horizontal(|ui| {
                    if ui
                        .small_button("▲")
                        .on_hover_text(l("Bir katman yukarı (önde)", "One track up (in front)"))
                        .clicked()
                    {
                        layer = Some(true);
                    }
                    if ui
                        .add_enabled(p.track > 0, egui::Button::new("▼").small())
                        .on_hover_text(l("Bir katman aşağı (arkada)", "One track down (behind)"))
                        .clicked()
                    {
                        layer = Some(false);
                    }
                });
                ui.end_row();
                if !p.clip.info.still {
                    ui.label(l("Giriş", "In"));
                    let max_in = (p.clip.out_s - MIN_LEN).max(0.0);
                    ui.add(
                        egui::DragValue::new(&mut p.clip.in_s)
                            .range(0.0..=max_in)
                            .speed(0.05)
                            .max_decimals(2)
                            .suffix(l(" sn", " s")),
                    );
                    ui.end_row();
                    ui.label(l("Çıkış", "Out"));
                    let min_out = p.clip.in_s + MIN_LEN;
                    ui.add(
                        egui::DragValue::new(&mut p.clip.out_s)
                            .range(min_out..=p.clip.info.duration)
                            .speed(0.05)
                            .max_decimals(2)
                            .suffix(l(" sn", " s")),
                    );
                    ui.end_row();
                } else {
                    ui.label(l("Süre", "Duration"));
                    let mut len = p.clip.out_s - p.clip.in_s;
                    if ui
                        .add(
                            egui::DragValue::new(&mut len)
                                .range(0.5..=600.0)
                                .speed(0.05)
                                .max_decimals(1)
                                .suffix(l(" sn", " s")),
                        )
                        .changed()
                    {
                        p.clip.out_s = p.clip.in_s + len;
                    }
                    ui.end_row();
                }
            });
        ui.label(
            RichText::new(t!(
                "{} – {} arası görünür",
                "Shows from {} to {}",
                fmt_time(p.start),
                fmt_time(p.end())
            ))
            .small()
            .color(weak),
        );
        ui.separator();

        // ---- size, place, shape ----
        ui.label(RichText::new(l("Görünüm", "Look")).bold());
        ui.checkbox(&mut p.fill, l("Kareyi doldur", "Fill the frame"))
            .on_hover_text(l(
                "Ana video gibi tüm kareyi kaplar (ara görüntü / B-roll için).",
                "Covers the whole frame like a main clip (for B-roll).",
            ));
        if p.fill {
            // Which part shows when its shape differs from the frame's.
            for (label, v) in [
                (l("Yatay", "Horizontal"), &mut p.clip.framing.0),
                (l("Dikey", "Vertical"), &mut p.clip.framing.1),
            ] {
                ui.horizontal(|ui| {
                    ui.label(label);
                    ui.add(egui::Slider::new(v, -1.0..=1.0).show_value(false));
                });
            }
            ui.label(
                RichText::new(l(
                    "Kaydırıcılar, kareye sığmayan kısımdan hangisinin görüneceğini seçer.",
                    "The sliders pick which part shows when it doesn't fit the frame.",
                ))
                .small()
                .color(weak),
            );
        } else {
            ui.horizontal(|ui| {
                ui.label(l("Boyut", "Size"));
                let mut pct = p.size * 100.0;
                if ui
                    .add(
                        egui::Slider::new(&mut pct, 10.0..=100.0)
                            .max_decimals(0)
                            .suffix("%"),
                    )
                    .changed()
                {
                    p.size = pct / 100.0;
                }
            });
            ui.horizontal(|ui| {
                ui.label(l("Köşe", "Corner"));
                for (label, pos) in [
                    ("↖", (0.22, 0.26)),
                    ("↗", (0.78, 0.26)),
                    ("↙", (0.22, 0.74)),
                    ("↘", (0.78, 0.74)),
                    ("⊙", (0.5, 0.5)),
                ] {
                    if ui.small_button(label).clicked() {
                        p.pos = pos;
                    }
                }
            });
            ui.label(
                RichText::new(l(
                    "İnce ayar için önizlemede sürükleyin.",
                    "Drag it in the preview to fine-tune it.",
                ))
                .small()
                .color(weak),
            );
            ui.horizontal(|ui| {
                for s in Shape::ALL {
                    ui.selectable_value(&mut p.shape, s, s.label());
                }
            });
            ui.horizontal(|ui| {
                ui.label(l("Kenarlık", "Border"));
                let mut pct = p.border * 100.0;
                if ui
                    .add(
                        egui::Slider::new(&mut pct, 0.0..=10.0)
                            .max_decimals(1)
                            .suffix("%"),
                    )
                    .changed()
                {
                    p.border = pct / 100.0;
                }
            });
            if p.border > 0.0 {
                color_row(
                    ui,
                    l("Kenarlık rengi", "Border colour"),
                    &mut p.border_color,
                );
            }
        }
        ui.separator();

        // ---- keyframes ----
        let at = p.visible_at(playhead).then_some(playhead - p.start);
        let pos = p.center();
        super::keyframe_ui::anim_rows(ui, &mut p.anim, pos, at);
        ui.separator();

        // ---- sound ----
        if p.clip.info.has_audio {
            ui.label(RichText::new(l("Ses", "Sound")).bold());
            ui.checkbox(&mut p.clip.muted, l("Sesi kapat", "Mute"));
            if !p.clip.muted {
                ui.horizontal(|ui| {
                    ui.label(l("Ses seviyesi", "Volume"));
                    ui.add(
                        egui::Slider::new(&mut p.volume_db, -30.0..=12.0)
                            .max_decimals(0)
                            .suffix(" dB"),
                    );
                });
            }
            ui.separator();
        }

        // ---- colour and effects ----
        ui.label(RichText::new(l("Renk ve efektler", "Colour and effects")).bold());
        ui.horizontal_wrapped(|ui| {
            for preset in Preset::ALL {
                ui.selectable_value(&mut p.clip.grade.preset, preset, preset.label());
            }
        });
        let mut remove = None;
        for (k, e) in p.clip.effects.iter_mut().enumerate() {
            ui.horizontal(|ui| {
                ui.label(e.kind.label());
                if e.kind.has_amount() {
                    let mut pct = e.amount * 100.0;
                    if ui
                        .add(
                            egui::Slider::new(&mut pct, 0.0..=100.0)
                                .max_decimals(0)
                                .suffix("%"),
                        )
                        .changed()
                    {
                        e.amount = pct / 100.0;
                    }
                }
                if ui
                    .add(super::icons::IconButton::new(super::icons::Icon::Close).small())
                    .clicked()
                {
                    remove = Some(k);
                }
            });
        }
        if let Some(k) = remove {
            p.clip.effects.remove(k);
        }
        ui.menu_button(l("+ Efekt ekle", "+ Add effect"), |ui| {
            for kind in EffectKind::ALL {
                if ui.button(kind.label()).clicked() {
                    p.clip.effects.push(Effect::new(kind));
                    ui.close();
                }
            }
        });
        ui.separator();
        if ui.button(l("🗑 Sil", "🗑 Delete")).clicked() {
            delete = true;
        }

        // Anything but moving it around needs new pictures.
        let moved_only = {
            let mut b = before.clone();
            b.pos = p.pos;
            p.same_edit(&b)
        };
        if !p.same_edit(&before) && !moved_only {
            // A longer or moved PiP that runs into another one moves up itself.
            self.project.clear_pip(id);
            self.project.touch();
        }
        // By id from here: touch() may reorder PiPs (they are kept in track order).
        if let Some(up) = layer {
            self.project.move_pip_track(id, up);
        }
        if delete && let Some(i) = self.project.pip_index(id) {
            self.project.pips.remove(i);
            self.selected_pip = None;
            self.project.touch();
        }
    }
}
