//! Inspector rows for keyframed properties.

use crate::ui::theme::Bold;
use std::ops::RangeInclusive;

use eframe::egui::{self, RichText};

use crate::i18n::l;
use crate::keyframes::{Anim, Track};

/// One property: its value at the playhead, ◆ to add a keyframe there,
/// ✕ to remove it. Once a property has keyframes, moving the slider sets
/// a keyframe at the playhead. `at` is the playhead's time inside the item
/// (`None` when the playhead is outside it). Returns whether it changed.
pub fn key_row(
    ui: &mut egui::Ui,
    label: &str,
    track: &mut Track,
    base: f32,
    at: Option<f64>,
    range: RangeInclusive<f32>,
    pct: bool,
) -> bool {
    let mut changed = false;
    ui.horizontal(|ui| {
        ui.add_sized([62.0, 18.0], egui::Label::new(label));
        let Some(at) = at else {
            ui.label(RichText::new("—").weak());
            return;
        };
        let animated = track.is_animated();
        let here = track.key_near(at).is_some();
        // Leave room for the value box and the two keyframe buttons.
        let s = ui.spacing().item_spacing.x;
        ui.spacing_mut().slider_width =
            (ui.available_width() - 58.0 - 2.0 * (22.0 + s) - s).max(40.0);
        let mut v = track.value_at(at, base);
        let slider = if pct {
            let mut p = v * 100.0;
            let r = ui.add_enabled(
                animated,
                egui::Slider::new(&mut p, range.start() * 100.0..=range.end() * 100.0)
                    .max_decimals(0)
                    .suffix("%"),
            );
            v = p / 100.0;
            r
        } else {
            ui.add_enabled(animated, egui::Slider::new(&mut v, range).max_decimals(2))
        };
        if slider.changed() {
            track.set(at, v);
            changed = true;
        }
        let diamond = if here {
            super::icons::Icon::DiamondFilled
        } else {
            super::icons::Icon::Diamond
        };
        if ui
            .add(super::icons::IconButton::new(diamond).small())
            .on_hover_text(l(
                "Playhead'de keyframe ekle (şu anki değerle)",
                "Add a keyframe at the playhead (with the current value)",
            ))
            .clicked()
        {
            track.set(at, v);
            changed = true;
        }
        if ui
            .add_enabled(
                here,
                super::icons::IconButton::new(super::icons::Icon::Close).small(),
            )
            .on_hover_text(l("Bu keyframe'i sil", "Delete this keyframe"))
            .clicked()
        {
            track.remove_near(at);
            changed = true;
        }
    });
    changed
}

/// The four overlay rows (position, size, opacity), plus "clear all".
pub fn anim_rows(ui: &mut egui::Ui, anim: &mut Anim, pos: (f32, f32), at: Option<f64>) -> bool {
    let mut changed = false;
    ui.label(RichText::new(l("Animasyon (keyframe)", "Animation (keyframes)")).bold())
        .on_hover_text(l(
            "◇ ile playhead'e keyframe ekleyin; iki keyframe arasında değer yumuşakça değişir. \
             Animasyonlu bir öğeyi önizlemede sürüklemek de keyframe ekler.",
            "Add a keyframe at the playhead with ◇; values change smoothly between keyframes. \
             Dragging an animated item in the preview also adds keyframes.",
        ));
    if at.is_none() {
        ui.label(
            RichText::new(l(
                "Keyframe için playhead'i öğenin üzerine getirin.",
                "Move the playhead over the item to add keyframes.",
            ))
            .small()
            .weak(),
        );
    }
    changed |= key_row(ui, l("Yatay", "X"), &mut anim.x, pos.0, at, 0.0..=1.0, true);
    changed |= key_row(ui, l("Dikey", "Y"), &mut anim.y, pos.1, at, 0.0..=1.0, true);
    changed |= key_row(
        ui,
        l("Ölçek", "Scale"),
        &mut anim.scale,
        1.0,
        at,
        0.1..=4.0,
        false,
    );
    changed |= key_row(
        ui,
        l("Opaklık", "Opacity"),
        &mut anim.opacity,
        1.0,
        at,
        0.0..=1.0,
        true,
    );
    if anim.is_animated()
        && ui
            .small_button(l("Tüm keyframe'leri temizle", "Clear all keyframes"))
            .clicked()
    {
        *anim = Anim::default();
        changed = true;
    }
    changed
}
