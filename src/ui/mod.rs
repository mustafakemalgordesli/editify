mod effects_ui;
pub mod icons;
mod inspector;
mod keyframe_ui;
mod mcp_panel;
mod media_panel;
mod music_panel;
mod pip_panel;
mod preview;
mod projects;
mod rail;
mod sfx_panel;
mod subtitles_panel;
pub mod theme;
pub mod timeline;
mod titles_panel;
pub mod voiceover_panel;

use eframe::egui::{self, Color32};

pub const ACCENT: Color32 = Color32::from_rgb(0xF2, 0x64, 0x3A);

/// Per-clip colours (white text stays readable on each), picked by clip id so they stay stable across reorders.
pub fn clip_color(id: u64) -> Color32 {
    const PALETTE: [Color32; 6] = [
        Color32::from_rgb(0x3E, 0x6F, 0xD8), // blue
        Color32::from_rgb(0x1F, 0x9A, 0x7C), // teal
        Color32::from_rgb(0x7C, 0x5C, 0xE0), // violet
        Color32::from_rgb(0xC9, 0x7E, 0x22), // amber
        Color32::from_rgb(0x1E, 0x8F, 0xB3), // cyan
        Color32::from_rgb(0xC4, 0x4C, 0x7E), // rose
    ];
    PALETTE[(id as usize) % PALETTE.len()]
}

/// A slider as wide as the space left on its line, leaving room for the value box.
/// Keeps rows inside narrow panels like the inspector.
pub(crate) fn fit_slider(ui: &mut egui::Ui, slider: egui::Slider<'_>) -> egui::Response {
    let value_box = 74.0;
    // Only for this slider: later sliders keep the normal width.
    let before = ui.spacing().slider_width;
    ui.spacing_mut().slider_width = (ui.available_width() - value_box).max(60.0);
    let r = ui.add(slider);
    ui.spacing_mut().slider_width = before;
    r
}

/// Lays out `add` in exactly the space left in `ui`, clipped to it. A row
/// wider than the panel would otherwise widen the panel's frame, which egui
/// then shifts sideways under the preview.
pub(crate) fn clamped(ui: &mut egui::Ui, add: impl FnOnce(&mut egui::Ui)) {
    let rect = ui.available_rect_before_wrap();
    let mut child = ui.new_child(egui::UiBuilder::new().max_rect(rect));
    child.shrink_clip_rect(rect);
    add(&mut child);
    ui.allocate_rect(rect, egui::Sense::hover());
}

/// A vertical scroll area exactly as wide as the panel. Without the cap it
/// ends up a few pixels wider than the panel (its scroll bar), so rows wrap
/// past the visible edge and get clipped.
pub(crate) fn fitted_scroll(ui: &egui::Ui) -> egui::ScrollArea {
    let w = ui.available_width();
    egui::ScrollArea::vertical()
        .min_scrolled_width(w)
        .max_width(w)
        .auto_shrink([false, true])
}
