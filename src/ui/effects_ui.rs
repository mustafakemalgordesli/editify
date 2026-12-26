//! The list of video effects on a clip or picture-in-picture: strength,
//! order and, for each, when it shows.

use eframe::egui;

use super::icons::{Icon, IconButton};
use crate::i18n::l;
use crate::media::effects::{Effect, EffectKind, MIN_EFFECT};

/// Edits `effects` of an item `len` seconds long. `now` is the playhead's
/// time in it, if it is over it. Returns whether something changed.
pub fn effect_list(
    ui: &mut egui::Ui,
    effects: &mut Vec<Effect>,
    now: Option<f64>,
    len: f64,
) -> bool {
    let before = effects.clone();
    let mut remove = None;
    let mut swap = None;
    let n = effects.len();
    for (i, e) in effects.iter_mut().enumerate() {
        ui.horizontal(|ui| {
            ui.label(e.kind.label());
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui
                    .add(IconButton::new(Icon::Close).small())
                    .on_hover_text(l("Kaldır", "Remove"))
                    .clicked()
                {
                    remove = Some(i);
                }
                if i + 1 < n
                    && ui
                        .small_button("↓")
                        .on_hover_text(l("Sonra uygula", "Apply later"))
                        .clicked()
                {
                    swap = Some(i);
                }
            });
        });
        if e.kind.has_amount() {
            let mut pct = e.amount * 100.0;
            if super::fit_slider(
                ui,
                egui::Slider::new(&mut pct, 0.0..=100.0)
                    .max_decimals(0)
                    .suffix("%"),
            )
            .changed()
            {
                e.amount = pct / 100.0;
            }
        }
        timing_row(ui, e, now, len);
        ui.add_space(4.0);
    }
    if let Some(i) = remove {
        effects.remove(i);
    } else if let Some(i) = swap {
        effects.swap(i, i + 1);
    }
    ui.menu_button(l("+ Efekt ekle", "+ Add effect"), |ui| {
        egui::ScrollArea::vertical()
            .max_height(420.0)
            .show(ui, |ui| {
                for k in EffectKind::ALL {
                    if ui.button(k.label()).clicked() {
                        effects.push(Effect::at(k, now));
                        ui.close();
                    }
                }
            });
    });
    *effects != before
}

fn timing_row(ui: &mut egui::Ui, e: &mut Effect, now: Option<f64>, len: f64) {
    ui.horizontal_wrapped(|ui| {
        let mut timed = !e.is_whole();
        if ui
            .checkbox(&mut timed, l("Belirli an", "Set time"))
            .on_hover_text(l(
                "Kapalıyken efekt klibin tamamında görünür",
                "When off, the effect covers the whole clip",
            ))
            .changed()
        {
            if timed {
                e.start = now.unwrap_or(0.0);
                e.len = e.kind.moment().unwrap_or(1.0);
            } else {
                (e.start, e.len) = (0.0, 0.0);
            }
        }
        if !timed {
            return;
        }
        let suffix = l(" sn", " s");
        // Below 0 only when a split cut through the effect.
        let earliest = e.start.min(0.0);
        ui.add(
            egui::DragValue::new(&mut e.start)
                .range(earliest..=len.max(0.0))
                .speed(0.02)
                .max_decimals(2)
                .suffix(suffix),
        )
        .on_hover_text(l(
            "Başlangıç (klibin başından)",
            "Start (from the clip's start)",
        ));
        ui.add(
            egui::DragValue::new(&mut e.len)
                .range(MIN_EFFECT..=len.max(MIN_EFFECT))
                .speed(0.02)
                .max_decimals(2)
                .suffix(suffix),
        )
        .on_hover_text(l("Süre", "Length"));
        if ui
            .add_enabled(now.is_some(), egui::Button::new("⏵|").small())
            .on_hover_text(l("Oynatma çizgisine al", "Move to the playhead"))
            .clicked()
            && let Some(now) = now
        {
            e.start = now;
        }
    });
}
