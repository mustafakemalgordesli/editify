mod icons;
mod inspector;
mod keyframe_ui;
mod media_panel;
mod music_panel;
mod pip_panel;
mod preview;
mod projects;
mod subtitles_panel;
pub mod theme;
pub mod timeline;
mod titles_panel;
pub mod voiceover_panel;

use eframe::egui::{self, Color32};

pub const ACCENT: Color32 = Color32::from_rgb(0xE8, 0x5D, 0x4A);

/// Muted per-clip colours, picked by clip id so they stay stable across reorders.
pub fn clip_color(id: u64) -> Color32 {
    const PALETTE: [Color32; 6] = [
        Color32::from_rgb(0x3D, 0x6F, 0xA8),
        Color32::from_rgb(0x4E, 0x8A, 0x6A),
        Color32::from_rgb(0x8A, 0x5E, 0xA8),
        Color32::from_rgb(0xA8, 0x7A, 0x3D),
        Color32::from_rgb(0x3D, 0x8F, 0x95),
        Color32::from_rgb(0xA0, 0x52, 0x6E),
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
