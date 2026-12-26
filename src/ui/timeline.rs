use eframe::egui::{
    self, Align2, Color32, CornerRadius, FontId, Rect, Sense, Shape, Stroke, StrokeKind, pos2, vec2,
};

use super::{ACCENT, clip_color};
use crate::app::EditorApp;
use crate::i18n::l;
use crate::media::waveform::peak_between;
use crate::project::MIN_LEN;
use crate::util::fmt_time;

const RULER_H: f32 = 20.0;
const PAD: f32 = 10.0;
const MUSIC_LANE: f32 = 18.0;
const VO_LANE: f32 = 26.0;
/// Height of each row when overlapping takes are stacked.
const VO_ROW_STACKED: f32 = 20.0;
const PIP_LANE: f32 = 18.0;
/// Overlay lanes shrink to this when there are many tracks.
const MIN_PIP_LANE: f32 = 8.0;
/// Height the main track keeps however many overlay tracks there are.
const MIN_MAIN_H: f32 = 36.0;
const PIP_COLOR: Color32 = Color32::from_rgb(0x14, 0x8F, 0x96);
const VO_COLOR: Color32 = Color32::from_rgb(0xD0, 0x5A, 0x38);
/// Height of a row of sound effects, and the most rows they stack in.
const SFX_ROW: f32 = 15.0;
const SFX_ROWS: usize = 3;
/// A short sound still gets a block this wide, so it can be grabbed.
const SFX_MIN_W: f32 = 16.0;
const SFX_COLOR: Color32 = Color32::from_rgb(0xB0, 0x7A, 0x12);
const TITLE_LANE: f32 = 18.0;
const MARKER: Color32 = Color32::from_rgb(0x3B, 0x9A, 0xE8);
const TITLE_COLOR: Color32 = Color32::from_rgb(0x95, 0x6A, 0xE8);
/// Width of the grab zone at each clip edge.
const EDGE: f32 = 7.0;
/// Edges snap to caption word boundaries within this many pixels.
const SNAP_PX: f32 = 8.0;
pub const MAX_ZOOM: f32 = 200.0;

/// Picks a ruler step so labels are at least ~70px apart.
fn ruler_step(pps: f32) -> f64 {
    const STEPS: [f64; 15] = [
        0.1, 0.2, 0.5, 1.0, 2.0, 5.0, 10.0, 15.0, 30.0, 60.0, 120.0, 300.0, 600.0, 1200.0, 3600.0,
    ];
    STEPS
        .into_iter()
        .find(|s| *s as f32 * pps >= 70.0)
        .unwrap_or(7200.0)
}

/// Which part of the timeline is on screen.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct View {
    /// 1 = whole video fits the width.
    pub zoom: f32,
    /// Timeline time at the left edge, in seconds.
    pub scroll: f64,
}

impl Default for View {
    fn default() -> Self {
        Self {
            zoom: 1.0,
            scroll: 0.0,
        }
    }
}

/// Zoomed all the way out, at least this much of the timeline shows
/// (seconds), however short the video is.
pub const MIN_VISIBLE: f64 = 300.0;

impl View {
    /// Smallest zoom: the whole timeline, or [`MIN_VISIBLE`] if that's longer.
    pub fn min_zoom(total: f64) -> f32 {
        (total.max(5.0) / MIN_VISIBLE).min(1.0) as f32
    }

    /// Pixels per second for a track `width` px wide showing a `total`-second video.
    pub fn pps(&self, width: f32, total: f64) -> f32 {
        width / total.max(5.0) as f32 * self.zoom
    }

    pub fn visible(&self, width: f32, total: f64) -> f64 {
        width as f64 / self.pps(width, total) as f64
    }

    pub fn clamp(&mut self, width: f32, total: f64) {
        self.zoom = self.zoom.clamp(Self::min_zoom(total), MAX_ZOOM);
        let max_scroll = (total.max(5.0) - self.visible(width, total)).max(0.0);
        self.scroll = self.scroll.clamp(0.0, max_scroll);
    }

    /// Zooms by `factor`, keeping timeline time `anchor` under the same pixel.
    pub fn zoom_at(&mut self, factor: f32, anchor: f64, width: f32, total: f64) {
        let before = self.pps(width, total) as f64;
        let px = (anchor - self.scroll) * before;
        self.zoom *= factor;
        self.clamp(width, total);
        self.scroll = anchor - px / self.pps(width, total) as f64;
        self.clamp(width, total);
    }

    /// Scrolls so `t` stays on screen during playback.
    pub fn follow(&mut self, t: f64, width: f32, total: f64) {
        let vis = self.visible(width, total);
        if t < self.scroll || t > self.scroll + vis * 0.95 {
            self.scroll = t - vis * 0.1;
            self.clamp(width, total);
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TrimDrag {
    pub clip: u64,
    pub left: bool,
    pub orig_in: f64,
    pub orig_out: f64,
    pub press_x: f32,
}

/// New `(in, out)` after dragging an edge by `delta` seconds of timeline time.
/// Clips stay back to back, so the rest of the timeline follows the edge.
pub fn trim(d: &TrimDrag, delta: f64, speed: f64, source_len: f64) -> (f64, f64) {
    let ds = delta * speed;
    if d.left {
        (
            (d.orig_in + ds).clamp(0.0, d.orig_out - MIN_LEN),
            d.orig_out,
        )
    } else {
        (
            d.orig_in,
            (d.orig_out + ds).clamp(d.orig_in + MIN_LEN, source_len),
        )
    }
}

/// Snaps `value` to the nearest candidate within `tolerance`.
pub fn snap(value: f64, candidates: impl IntoIterator<Item = f64>, tolerance: f64) -> f64 {
    candidates
        .into_iter()
        .map(|c| (c, (c - value).abs()))
        .filter(|(_, d)| *d <= tolerance)
        .min_by(|a, b| a.1.total_cmp(&b.1))
        .map_or(value, |(c, _)| c)
}

impl EditorApp {
    pub(crate) fn timeline(&mut self, ui: &mut egui::Ui) {
        egui::Panel::bottom("timeline")
            .exact_size(250.0)
            .frame(
                egui::Frame::new()
                    .fill(super::theme::panel_bg(ui.visuals()))
                    .inner_margin(egui::Margin {
                        left: 12,
                        right: 12,
                        top: 6,
                        bottom: 10,
                    }),
            )
            .show(ui, |ui| {
                self.toolbar(ui);
                ui.add_space(4.0);
                self.timeline_track(ui);
            });
    }

    /// The bar over the timeline: playback and time on the left, editing
    /// tools in the middle, zoom on the right.
    fn toolbar(&mut self, ui: &mut egui::Ui) {
        use super::icons::{Icon, IconButton};
        let row = egui::Rect::from_min_size(ui.cursor().min, vec2(ui.available_width(), 36.0));
        ui.allocate_rect(row, Sense::hover());
        let zone = |ui: &mut egui::Ui, rect: egui::Rect, layout: egui::Layout| {
            ui.new_child(egui::UiBuilder::new().max_rect(rect).layout(layout))
        };
        let has_clips = !self.project.clips.is_empty();
        let tool = |icon: Icon| {
            IconButton::new(icon)
                .ghost()
                .min_size(vec2(32.0, 30.0))
                .icon_size(18.0)
        };

        // Left: play, back to start, record, time.
        let mut left = zone(ui, row, egui::Layout::left_to_right(egui::Align::Center));
        let play_icon = if self.playing {
            Icon::Pause
        } else {
            Icon::Play
        };
        if left
            .add_enabled(has_clips, tool(play_icon).icon_size(20.0))
            .on_hover_text(l("Oynat / Duraklat (Space)", "Play / Pause (Space)"))
            .clicked()
        {
            self.toggle_play();
        }
        if left
            .add_enabled(has_clips, tool(Icon::ToStart))
            .on_hover_text(l("Başa dön (Home)", "Go to start (Home)"))
            .clicked()
        {
            self.seek(0.0);
        }
        let recording = self.recorder.is_some();
        let rec = tool(if recording { Icon::Stop } else { Icon::Record })
            .color(super::voiceover_panel::RECORD_RED);
        if left
            .add_enabled(has_clips, rec)
            .on_hover_text(if recording {
                l("Kaydı durdur (R)", "Stop recording (R)")
            } else {
                l("Seslendirme kaydet (R)", "Record a voiceover (R)")
            })
            .clicked()
        {
            if recording {
                self.pause();
            } else {
                self.start_recording();
            }
        }
        left.add_space(8.0);
        let weak = left.visuals().weak_text_color();
        left.label(
            egui::RichText::new(fmt_time(self.playhead))
                .monospace()
                .strong(),
        );
        left.label(
            egui::RichText::new(format!("/ {}", fmt_time(self.project.duration())))
                .monospace()
                .color(weak),
        );

        // Middle: editing tools, centred under the preview.
        let mid_w = 5.0 * 32.0 + 6.0 * ui.spacing().item_spacing.x + 8.0;
        let mid_rect = egui::Rect::from_center_size(row.center(), vec2(mid_w, row.height()));
        let mut mid = zone(
            ui,
            mid_rect,
            egui::Layout::left_to_right(egui::Align::Center),
        );
        if mid
            .add_enabled(has_clips, tool(Icon::Scissors))
            .on_hover_text(l("Playhead'de böl (S)", "Split at the playhead (S)"))
            .clicked()
        {
            self.split_key();
        }
        if mid
            .add_enabled(has_clips, tool(Icon::Snowflake))
            .on_hover_text(l("Kareyi dondur", "Freeze frame"))
            .clicked()
        {
            self.freeze_frame();
        }
        if mid
            .add_enabled(has_clips, tool(Icon::Trash))
            .on_hover_text(l("Seçileni sil (Del)", "Delete the selection (Del)"))
            .clicked()
        {
            self.delete_key();
        }
        mid.separator();
        if mid
            .add_enabled(self.history.can_undo(), tool(Icon::Undo))
            .on_hover_text(t!(
                "Geri al ({})",
                "Undo ({})",
                crate::util::shortcut("Z", false)
            ))
            .clicked()
        {
            self.undo();
        }
        if mid
            .add_enabled(self.history.can_redo(), tool(Icon::Redo))
            .on_hover_text(t!(
                "Yinele ({})",
                "Redo ({})",
                crate::util::shortcut("Z", true)
            ))
            .clicked()
        {
            self.redo();
        }

        // Right: zoom.
        let min_zoom = View::min_zoom(self.project.timeline_extent());
        let mut right = zone(ui, row, egui::Layout::right_to_left(egui::Align::Center));
        if right
            .add(tool(Icon::Fit))
            .on_hover_text(l("Tümünü göster", "Show everything"))
            .clicked()
        {
            self.timeline_view = View::default();
        }
        if right
            .add(tool(Icon::ZoomIn))
            .on_hover_text(l("Yakınlaştır", "Zoom in"))
            .clicked()
        {
            self.timeline_view.zoom = (self.timeline_view.zoom * 1.5).min(MAX_ZOOM);
        }
        right.spacing_mut().slider_width = 110.0;
        right
            .add(
                egui::Slider::new(&mut self.timeline_view.zoom, min_zoom..=MAX_ZOOM)
                    .logarithmic(true)
                    .show_value(false),
            )
            .on_hover_text(t!(
                "Yakınlaştır ({} + kaydırma tekerleği)",
                "Zoom ({} + scroll wheel)",
                if cfg!(target_os = "macos") {
                    "⌘"
                } else {
                    "Ctrl"
                }
            ));
        if right
            .add(tool(Icon::ZoomOut))
            .on_hover_text(l("Uzaklaştır", "Zoom out"))
            .clicked()
        {
            self.timeline_view.zoom = (self.timeline_view.zoom / 1.5).max(min_zoom);
        }
        ui.add_space(4.0);
    }

    fn timeline_track(&mut self, ui: &mut egui::Ui) {
        let size = vec2(ui.available_width(), ui.available_height().max(70.0));
        let (rect, bg) = ui.allocate_exact_size(size, Sense::click_and_drag());
        let painter = ui.painter_at(rect);
        painter.rect_filled(rect, 8.0, super::theme::track_bg(ui.visuals()));

        let dur = self.project.duration();
        // The view spans takes, titles and overlays past the clips too.
        let span = self.project.timeline_extent();
        let width = rect.width() - 2.0 * PAD;
        let x0 = rect.left() + PAD;
        let pointer = ui.input(|i| i.pointer.interact_pos());

        // Zoom (Ctrl/⌘ + wheel or pinch) around the pointer; plain wheel pans.
        if let Some(p) = pointer.filter(|p| rect.contains(*p)) {
            let (zoom, scroll) = ui.input(|i| (i.zoom_delta(), i.smooth_scroll_delta));
            let pps = self.timeline_view.pps(width, span) as f64;
            if zoom != 1.0 {
                let anchor = self.timeline_view.scroll + (p.x - x0) as f64 / pps;
                self.timeline_view.zoom_at(zoom, anchor, width, span);
            } else if scroll != egui::Vec2::ZERO {
                let d = if scroll.x.abs() > scroll.y.abs() {
                    scroll.x
                } else {
                    scroll.y
                };
                self.timeline_view.scroll -= d as f64 / pps;
            }
        }
        if self.playing {
            self.timeline_view.follow(self.playhead, width, span);
        }
        self.timeline_view.clamp(width, span);
        let view = self.timeline_view;
        let pps = view.pps(width, span);
        let x_of = |t: f64| x0 + ((t - view.scroll) as f32) * pps;
        let t_of = |x: f32| (view.scroll + ((x - x0) / pps) as f64).max(0.0);
        let visible_end = view.scroll + view.visible(width, span);

        // Ruler
        let step = ruler_step(pps);
        let weak = ui.visuals().weak_text_color();
        let mut t = (view.scroll / step).floor() * step;
        while t <= visible_end + step {
            let x = x_of(t);
            if x >= rect.left() {
                painter.line_segment(
                    [
                        pos2(x, rect.top() + RULER_H - 6.0),
                        pos2(x, rect.top() + RULER_H),
                    ],
                    Stroke::new(1.0, weak),
                );
                painter.text(
                    pos2(x + 3.0, rect.top() + 2.0),
                    Align2::LEFT_TOP,
                    fmt_time(t),
                    FontId::proportional(10.5),
                    weak,
                );
            }
            t += step;
        }

        // Markers (M): a flag on the ruler and a faint line through the lanes.
        for &m in &self.project.markers {
            let x = x_of(m);
            if x < rect.left() || x > rect.right() {
                continue;
            }
            painter.line_segment(
                [pos2(x, rect.top() + RULER_H), pos2(x, rect.bottom())],
                Stroke::new(1.0, MARKER.gamma_multiply(0.45)),
            );
            painter.add(Shape::convex_polygon(
                vec![
                    pos2(x - 4.5, rect.top() + RULER_H - 9.0),
                    pos2(x + 4.5, rect.top() + RULER_H - 9.0),
                    pos2(x + 4.5, rect.top() + RULER_H - 3.0),
                    pos2(x, rect.top() + RULER_H),
                    pos2(x - 4.5, rect.top() + RULER_H - 3.0),
                ],
                MARKER,
                Stroke::NONE,
            ));
        }

        // With music, a thin lane under the clips shows where it plays.
        let music_lane = if self.project.music.is_some() {
            MUSIC_LANE
        } else {
            0.0
        };
        // With titles, a lane above the clips shows when each one is on screen.
        let title_lane = if self.project.titles.is_empty() {
            0.0
        } else {
            TITLE_LANE + 3.0
        };
        // With voiceovers (or while recording), a lane under the clips shows the takes.
        // Overlapping takes are stacked in rows, so each stays reachable.
        let (vo_rows, vo_row_count) = crate::voiceover::rows(&self.project.voiceovers);
        let vo_row_h = if vo_row_count > 1 {
            VO_ROW_STACKED
        } else {
            VO_LANE
        };
        let vo_lane = if self.project.voiceovers.is_empty() && self.recorder.is_none() {
            0.0
        } else {
            vo_row_count.max(1) as f32 * (vo_row_h + 3.0)
        };
        // Sound effects: a lane under the takes, stacked where they'd overlap.
        let sfx_spans: Vec<(f64, f64)> = self
            .project
            .sfx
            .iter()
            .map(|s| (s.start, s.end().max(s.start + (SFX_MIN_W / pps) as f64)))
            .collect();
        let (sfx_rows, sfx_row_count) = crate::voiceover::rows_of(&sfx_spans);
        let sfx_lane = sfx_row_count.min(SFX_ROWS) as f32 * (SFX_ROW + 3.0);
        // Everything between the clips and the music.
        let under = vo_lane + sfx_lane;
        // Each overlay (PiP) track gets a lane above the clips, track 0 lowest.
        // While files or a PiP are dragged, one more empty lane on top is the
        // drop target for a new track.
        let dragging_media =
            egui::DragAndDrop::has_payload_of_type::<crate::app::MediaDrag>(ui.ctx());
        let dragging_pip = self.project.pips.iter().any(|p| {
            ui.ctx()
                .is_being_dragged(ui.scope_id().with(("pip", p.id())))
        });
        let tracks = self.project.pip_tracks();
        let lanes = tracks + (dragging_media || dragging_pip) as u32;
        // Lanes shrink (to a point) so the main track keeps some height.
        let lane_h = if lanes == 0 {
            0.0
        } else {
            let room =
                rect.height() - RULER_H - 10.0 - title_lane - music_lane - under - MIN_MAIN_H;
            (room / lanes as f32 - 3.0).clamp(MIN_PIP_LANE, PIP_LANE)
        };
        let pip_lane = lanes as f32 * (lane_h + 3.0);
        let track = Rect::from_min_max(
            pos2(
                rect.left(),
                rect.top() + RULER_H + 4.0 + title_lane + pip_lane,
            ),
            pos2(rect.right(), rect.bottom() - 6.0 - music_lane - under),
        );
        // The lane of overlay track `k`, and the track under a height.
        let lane_rect = |k: u32| {
            let bottom = track.top() - 3.0 - k as f32 * (lane_h + 3.0);
            Rect::from_min_max(
                pos2(rect.left(), bottom - lane_h),
                pos2(rect.right(), bottom),
            )
        };
        let lane_at = |y: f32| -> Option<u32> {
            if lanes == 0 || y > track.top() || y < track.top() - pip_lane {
                return None;
            }
            Some((((track.top() - y) / (lane_h + 3.0)).floor().max(0.0) as u32).min(lanes - 1))
        };
        let track_painter = painter.with_clip_rect(Rect::from_min_max(
            pos2(rect.left() + 2.0, rect.top()),
            rect.max,
        ));
        if self.project.clips.is_empty() {
            empty_lanes(&painter, ui.visuals(), track);
        }
        let beats = self.timeline_beats();
        if let Some(m) = &self.project.music {
            let span = super::music_panel::music_span(m, dur);
            let lane = Rect::from_min_max(
                pos2(x_of(0.0) + 1.0, track.bottom() + 3.0 + under),
                pos2(x_of(span).max(x_of(0.0) + 4.0) - 1.0, rect.bottom() - 4.0),
            );
            track_painter.rect_filled(
                lane,
                CornerRadius::same(5),
                Color32::from_rgb(0x23, 0x8A, 0x5E),
            );
            // The beats, once found; hidden where they'd run together.
            if beats.len() > 1 && (beats[1] - beats[0]) as f32 * pps > 4.0 {
                for &b in beats.iter().take_while(|b| **b < span) {
                    let x = x_of(b);
                    if x >= rect.left() && x <= rect.right() {
                        track_painter.line_segment(
                            [pos2(x, lane.bottom() - 6.0), pos2(x, lane.bottom())],
                            Stroke::new(1.0, Color32::from_white_alpha(150)),
                        );
                    }
                }
            }
            let label_x = lane.left().max(rect.left() + PAD) + 6.0;
            track_painter.with_clip_rect(lane.shrink(2.0)).text(
                pos2(label_x, lane.center().y),
                Align2::LEFT_CENTER,
                format!("♪ {}", m.name()),
                FontId::proportional(10.5),
                Color32::from_white_alpha(220),
            );
        }

        let mut seek_to = None;

        // Picture-in-picture lanes.
        if pip_lane > 0.0 {
            for k in 0..lanes {
                track_painter.rect_filled(
                    lane_rect(k),
                    CornerRadius::same(5),
                    PIP_COLOR.gamma_multiply(0.08),
                );
            }
            // (index, time change, track under the pointer)
            let mut pip_move: Option<(usize, f64, Option<u32>)> = None;
            for (pi, p) in self.project.pips.iter().enumerate() {
                let lane = lane_rect(p.track);
                let r = Rect::from_min_max(
                    pos2(x_of(p.start) + 1.0, lane.top()),
                    pos2(x_of(p.end()).max(x_of(p.start) + 6.0) - 1.0, lane.bottom()),
                );
                if r.right() < rect.left() || r.left() > rect.right() {
                    continue;
                }
                let resp = ui.interact(
                    r,
                    ui.scope_id().with(("pip", p.id())),
                    Sense::click_and_drag(),
                );
                let fill = if resp.hovered() || resp.dragged() {
                    PIP_COLOR.gamma_multiply(1.2)
                } else {
                    PIP_COLOR
                };
                track_painter.rect_filled(r, CornerRadius::same(5), fill);
                if lane_h >= 11.0 {
                    track_painter.with_clip_rect(r.shrink(2.0)).text(
                        pos2(r.left().max(rect.left() + PAD) + 4.0, r.center().y),
                        Align2::LEFT_CENTER,
                        format!("⧉  {}", p.clip.name()),
                        FontId::proportional(10.5),
                        Color32::WHITE,
                    );
                }
                if self.selected_pip == Some(p.id()) {
                    track_painter.rect_stroke(
                        r,
                        CornerRadius::same(5),
                        Stroke::new(1.5, Color32::WHITE),
                        StrokeKind::Inside,
                    );
                }
                if resp.clicked() || resp.drag_started() {
                    self.selected_pip = Some(p.id());
                    self.inspector_tab = crate::app::InspectorTab::Clip;
                    if resp.clicked() && !p.visible_at(self.playhead) {
                        seek_to = Some(p.start);
                    }
                }
                if resp.dragged() {
                    ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
                    let to = resp.interact_pointer_pos().and_then(|q| lane_at(q.y));
                    pip_move = Some((pi, (resp.drag_delta().x / pps) as f64, to));
                } else if resp.hovered() {
                    ui.ctx().set_cursor_icon(egui::CursorIcon::Grab);
                }
            }
            if let Some((pi, dt, to)) = pip_move {
                let p = &self.project.pips[pi];
                let (id, start) = (p.id(), (p.start + dt).max(0.0));
                let end = start + p.clip.timeline_len();
                // The lane under the pointer, or the next free one above it.
                let want = to.unwrap_or(p.track);
                let track = self.project.free_track(start, end, want, Some(id));
                let p = &mut self.project.pips[pi];
                if p.start != start || p.track != track {
                    p.start = start;
                    p.track = track;
                    self.project.touch();
                }
            }
            if dragging_media {
                let top = lane_rect(lanes - 1);
                track_painter.rect_stroke(
                    top,
                    CornerRadius::same(5),
                    Stroke::new(1.0, PIP_COLOR),
                    StrokeKind::Inside,
                );
                if lane_h >= 11.0 {
                    track_painter.text(
                        top.center(),
                        Align2::CENTER_CENTER,
                        if self.project.pips.is_empty() {
                            l(
                                "Resim içinde resim için buraya bırakın",
                                "Drop here for picture-in-picture",
                            )
                        } else {
                            l("Yeni katman", "New track")
                        },
                        FontId::proportional(10.0),
                        ui.visuals().weak_text_color(),
                    );
                }
            }
        }

        // Voiceover takes.
        if vo_lane > 0.0 {
            let row_top = |row: usize| track.bottom() + 3.0 + row as f32 * (vo_row_h + 3.0);
            let (top, bottom) = (row_top(0), row_top(0) + vo_row_h);
            let mut vo_move: Option<(usize, f64)> = None;
            // (take index, true = front edge, timeline time)
            let mut vo_trim: Option<(usize, bool, f64)> = None;
            let mut need = Vec::new();
            for (vi, v) in self.project.voiceovers.iter().enumerate() {
                let y = row_top(vo_rows[vi]);
                let r = Rect::from_min_max(
                    pos2(x_of(v.start) + 1.0, y),
                    pos2(x_of(v.end()).max(x_of(v.start) + 6.0) - 1.0, y + vo_row_h),
                );
                if r.right() < rect.left() || r.left() > rect.right() {
                    continue;
                }
                let resp =
                    ui.interact(r, ui.scope_id().with(("vo", v.id)), Sense::click_and_drag());
                // Edge handles, on top of the body: drag to trim.
                let edge = EDGE.min(r.width() / 4.0);
                let mut edge_hot = Vec::new();
                for front in [true, false] {
                    let er = if front {
                        Rect::from_min_max(r.min, pos2(r.left() + edge, r.bottom()))
                    } else {
                        Rect::from_min_max(pos2(r.right() - edge, r.top()), r.max)
                    };
                    let er_resp = ui.interact(
                        er,
                        ui.scope_id().with(("vo_edge", v.id, front)),
                        Sense::drag(),
                    );
                    if er_resp.hovered() || er_resp.dragged() {
                        ui.ctx().set_cursor_icon(egui::CursorIcon::ResizeHorizontal);
                        edge_hot.push(er);
                    }
                    if er_resp.drag_started() {
                        self.selected_voiceover = Some(v.id);
                        self.selected_sfx = None;
                        self.inspector_tab = crate::app::InspectorTab::Music;
                    }
                    if er_resp.dragged()
                        && let Some(pos) = er_resp.interact_pointer_pos()
                    {
                        vo_trim = Some((vi, front, t_of(pos.x)));
                    }
                }
                let fill = if resp.hovered() || resp.dragged() {
                    VO_COLOR.gamma_multiply(1.2)
                } else {
                    VO_COLOR
                };
                track_painter.rect_filled(r, CornerRadius::same(5), fill);
                match self.waveforms.get(&v.path) {
                    Some(crate::app::Waveform::Ready(peaks)) => {
                        let mid = r.center().y;
                        let half = r.height() / 2.0 - 1.0;
                        let (x_from, x_to) = (
                            r.left().max(rect.left()).ceil() as i32,
                            r.right().min(rect.right()).floor() as i32,
                        );
                        for x in x_from..x_to {
                            let s0 = v.file_at(t_of(x as f32));
                            let s1 = v.file_at(t_of(x as f32 + 1.0));
                            let h = peak_between(peaks, s0, s1).sqrt() * half;
                            if h > 0.5 {
                                track_painter.line_segment(
                                    [pos2(x as f32 + 0.5, mid - h), pos2(x as f32 + 0.5, mid + h)],
                                    Stroke::new(1.0, Color32::from_white_alpha(120)),
                                );
                            }
                        }
                    }
                    Some(_) => {}
                    None => need.push(v.path.clone()),
                }
                // Fades: the faded-out corner of the take is shaded.
                let (fi, fo) = v.fades();
                let shade = Color32::from_black_alpha(110);
                if fi > 0.0 {
                    let x = x_of(v.start + fi).min(r.right());
                    track_painter.add(egui::Shape::convex_polygon(
                        vec![r.left_top(), pos2(x, r.top()), r.left_bottom()],
                        shade,
                        Stroke::NONE,
                    ));
                }
                if fo > 0.0 {
                    let x = x_of(v.end() - fo).max(r.left());
                    track_painter.add(egui::Shape::convex_polygon(
                        vec![pos2(x, r.top()), r.right_top(), r.right_bottom()],
                        shade,
                        Stroke::NONE,
                    ));
                }
                track_painter.with_clip_rect(r.shrink(2.0)).text(
                    pos2(r.left().max(rect.left() + PAD) + 4.0, r.center().y),
                    Align2::LEFT_CENTER,
                    if v.captions.is_empty() {
                        "🎙"
                    } else {
                        "🎙 CC"
                    },
                    FontId::proportional(10.5),
                    Color32::WHITE,
                );
                for er in edge_hot {
                    track_painter.rect_filled(
                        er,
                        CornerRadius::same(5),
                        Color32::from_white_alpha(140),
                    );
                }
                if self.selected_voiceover == Some(v.id) {
                    track_painter.rect_stroke(
                        r,
                        CornerRadius::same(5),
                        Stroke::new(1.5, Color32::WHITE),
                        StrokeKind::Inside,
                    );
                }
                if resp.clicked() || resp.drag_started() {
                    self.selected_voiceover = Some(v.id);
                    self.selected_sfx = None;
                    self.inspector_tab = crate::app::InspectorTab::Music;
                }
                // Like a clip: clicking a take also puts the playhead there,
                // so S / the scissors cut the take right where it was clicked.
                if resp.clicked()
                    && let Some(p) = pointer
                {
                    seek_to = Some(t_of(p.x));
                }
                if resp.dragged() {
                    ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
                    vo_move = Some((vi, (resp.drag_delta().x / pps) as f64));
                } else if resp.hovered() {
                    ui.ctx().set_cursor_icon(egui::CursorIcon::Grab);
                }
            }
            for p in need {
                self.request_waveform(ui.ctx(), p);
            }
            if let Some((vi, dt)) = vo_move {
                let v = &mut self.project.voiceovers[vi];
                v.start = (v.start + dt).max(0.0);
                self.project.touch();
            }
            if let Some((vi, front, t)) = vo_trim {
                let v = &mut self.project.voiceovers[vi];
                if front {
                    v.trim_start_to(t);
                } else {
                    v.trim_end_to(t);
                }
                self.project.touch();
            }
            // The take being recorded grows with the playhead.
            if let Some(r) = &self.recorder {
                let live = Rect::from_min_max(
                    pos2(x_of(r.t_start), top),
                    pos2(x_of(self.playhead).max(x_of(r.t_start) + 2.0), bottom),
                );
                track_painter.rect_filled(
                    live,
                    CornerRadius::same(5),
                    super::voiceover_panel::RECORD_RED.gamma_multiply(0.8),
                );
            }
        }

        // Sound effects.
        let mut sfx_move: Option<(usize, f64)> = None;
        for (si, s) in self.project.sfx.iter().enumerate() {
            let row = sfx_rows[si] % SFX_ROWS;
            let y = track.bottom() + 3.0 + vo_lane + row as f32 * (SFX_ROW + 3.0);
            let r = Rect::from_min_max(
                pos2(x_of(s.start), y),
                pos2(x_of(sfx_spans[si].1) - 1.0, y + SFX_ROW),
            );
            if r.right() < rect.left() || r.left() > rect.right() {
                continue;
            }
            let resp = ui
                .interact(
                    r,
                    ui.scope_id().with(("sfx", s.id)),
                    Sense::click_and_drag(),
                )
                .on_hover_text(s.name());
            let fill = if resp.hovered() || resp.dragged() {
                SFX_COLOR.gamma_multiply(1.2)
            } else {
                SFX_COLOR
            };
            track_painter.rect_filled(r, CornerRadius::same(4), fill);
            track_painter.with_clip_rect(r.shrink(2.0)).text(
                pos2(r.left() + 4.0, r.center().y),
                Align2::LEFT_CENTER,
                s.name(),
                FontId::proportional(10.0),
                Color32::WHITE,
            );
            if self.selected_sfx == Some(s.id) {
                track_painter.rect_stroke(
                    r,
                    CornerRadius::same(4),
                    Stroke::new(1.5, Color32::WHITE),
                    StrokeKind::Inside,
                );
            }
            if resp.clicked() || resp.drag_started() {
                self.selected_sfx = Some(s.id);
                self.selected_voiceover = None;
                self.inspector_tab = crate::app::InspectorTab::Music;
                if resp.clicked() {
                    seek_to = Some(s.start);
                }
            }
            if resp.dragged() {
                ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
                sfx_move = Some((si, (resp.drag_delta().x / pps) as f64));
            } else if resp.hovered() {
                ui.ctx().set_cursor_icon(egui::CursorIcon::Grab);
            }
        }
        if let Some((si, dt)) = sfx_move {
            let s = &mut self.project.sfx[si];
            s.start = (s.start + dt).max(0.0);
            self.project.touch();
        }

        let mut title_move: Option<(usize, f64)> = None;
        for (ti, t) in self.project.titles.iter().enumerate() {
            let r = Rect::from_min_max(
                pos2(x_of(t.start) + 1.0, rect.top() + RULER_H + 4.0),
                pos2(
                    x_of(t.end).max(x_of(t.start) + 6.0) - 1.0,
                    rect.top() + RULER_H + 4.0 + TITLE_LANE,
                ),
            );
            if r.right() < rect.left() || r.left() > rect.right() {
                continue;
            }
            let resp = ui.interact(
                r,
                ui.scope_id().with(("title", t.id)),
                Sense::click_and_drag(),
            );
            let selected = self.selected_title == Some(t.id);
            let fill = if resp.hovered() || resp.dragged() {
                TITLE_COLOR.gamma_multiply(1.2)
            } else {
                TITLE_COLOR
            };
            track_painter.rect_filled(r, CornerRadius::same(5), fill);
            if selected {
                track_painter.rect_stroke(
                    r,
                    CornerRadius::same(5),
                    Stroke::new(1.5, Color32::WHITE),
                    StrokeKind::Inside,
                );
            }
            let name = t.display_name();
            let icon = t.icon();
            track_painter.with_clip_rect(r.shrink(2.0)).text(
                pos2(r.left().max(rect.left() + PAD) + 5.0, r.center().y),
                Align2::LEFT_CENTER,
                format!("{icon}  {name}"),
                FontId::proportional(10.5),
                Color32::from_white_alpha(230),
            );
            if resp.clicked() || resp.drag_started() {
                self.selected_title = Some(t.id);
                self.inspector_tab = crate::app::InspectorTab::Text;
                if resp.clicked() && !t.visible_at(self.playhead) {
                    seek_to = Some(t.start);
                }
            }
            if resp.dragged() {
                ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
                title_move = Some((ti, (resp.drag_delta().x / pps) as f64));
            } else if resp.hovered() {
                ui.ctx().set_cursor_icon(egui::CursorIcon::Grab);
            }
        }
        if let Some((ti, dt)) = title_move {
            let t = &mut self.project.titles[ti];
            let dt = dt.max(-t.start);
            t.start += dt;
            t.end += dt;
        }

        let mut start = 0.0;
        let mut select = None;
        let mut drop_move = None;
        let mut trim_update: Option<(usize, f64, f64)> = None;
        let mut need_waves = Vec::new();
        let alt = ui.input(|i| i.modifiers.alt);
        for (i, c) in self.project.clips.iter().enumerate() {
            let len = c.timeline_len();
            let clip_start = start;
            start += len;
            let r = Rect::from_min_max(
                pos2(x_of(clip_start) + 1.0, track.top()),
                pos2(x_of(clip_start + len) - 1.0, track.bottom()),
            );
            if r.right() < rect.left() || r.left() > rect.right() {
                continue; // off screen
            }

            let resp = ui.interact(
                r,
                ui.scope_id().with(("clip", c.id)),
                Sense::click_and_drag(),
            );
            let selected = self.selected == Some(c.id);
            let dragging = self.drag_from == Some(i);
            let mut fill = clip_color(c.id);
            if dragging {
                fill = fill.gamma_multiply(0.5);
            } else if resp.hovered() {
                fill = fill.gamma_multiply(1.15);
            }
            track_painter.rect_filled(r, CornerRadius::same(6), fill);

            // Waveform, between the name and the tags.
            let wave_rect = Rect::from_min_max(
                pos2(r.left(), r.top() + 20.0),
                pos2(r.right(), r.bottom() - 18.0),
            );
            if c.info.has_audio && wave_rect.height() > 6.0 {
                match self.waveforms.get(&c.path) {
                    Some(crate::app::Waveform::Ready(peaks)) => {
                        let mid = wave_rect.center().y;
                        let half = wave_rect.height() / 2.0;
                        let x_from = wave_rect.left().max(rect.left()).ceil() as i32;
                        let x_to = wave_rect.right().min(rect.right()).floor() as i32;
                        let col = if c.muted {
                            Color32::from_white_alpha(40)
                        } else {
                            Color32::from_white_alpha(110)
                        };
                        for x in x_from..x_to {
                            let t0 = t_of(x as f32) - clip_start;
                            let t1 = t_of(x as f32 + 1.0) - clip_start;
                            let (mut s0, mut s1) = (c.src_at(t0), c.src_at(t1));
                            if c.reversed {
                                // Played backwards: the sound runs from the out point.
                                (s0, s1) = (c.in_s + c.out_s - s1, c.in_s + c.out_s - s0);
                            }
                            // sqrt makes quiet speech visible without clipping loud parts.
                            let h = peak_between(peaks, s0, s1).sqrt() * half;
                            if h > 0.5 {
                                track_painter.line_segment(
                                    [pos2(x as f32 + 0.5, mid - h), pos2(x as f32 + 0.5, mid + h)],
                                    Stroke::new(1.0, col),
                                );
                            }
                        }
                    }
                    Some(_) => {}
                    None => need_waves.push(c.path.clone()),
                }
            }

            // Caption marks: where each subtitle line starts.
            for cap in &c.captions {
                let s = cap.start();
                if s >= c.in_s && s < c.out_s {
                    let x = x_of(clip_start + c.tau_at(s));
                    track_painter.line_segment(
                        [pos2(x, r.top() + 1.0), pos2(x, r.top() + 6.0)],
                        Stroke::new(1.5, Color32::from_rgb(255, 214, 10)),
                    );
                }
            }

            if selected {
                track_painter.rect_stroke(
                    r,
                    CornerRadius::same(6),
                    Stroke::new(2.0, Color32::WHITE),
                    StrokeKind::Inside,
                );
            }
            let label_rect =
                Rect::from_min_max(pos2(r.left().max(rect.left() + 2.0), r.top()), r.max);
            let clip_painter = track_painter.with_clip_rect(label_rect.shrink(4.0));
            clip_painter.text(
                label_rect.left_top() + vec2(6.0, 5.0),
                Align2::LEFT_TOP,
                c.name(),
                FontId::new(12.0, super::theme::bold_family()),
                Color32::WHITE,
            );
            let mut tags = vec![fmt_time(len)];
            if c.is_ramped() {
                tags.push(l("hız rampası", "speed ramp").into());
            } else if (c.speed - 1.0).abs() > 1e-6 {
                tags.push(format!("{}x", crate::util::num(c.speed)));
            }
            if c.reversed {
                tags.push(l("ters", "reversed").into());
            }
            if c.muted {
                tags.push(l("sessiz", "muted").into());
            }
            if c.enhance && c.plays_audio() {
                tags.push("ses+".into());
            }
            if !c.captions.is_empty() {
                tags.push(l("altyazı", "subtitles").into());
            }
            if c.info.still {
                tags.push(l("foto", "photo").into());
            }
            if !c.effects.is_empty() {
                tags.push(format!("fx×{}", c.effects.len()));
            }
            if c.motion != crate::media::framing::Motion::None {
                tags.push(c.motion.label().to_lowercase());
            }
            if c.rotation.degrees() != 0 {
                tags.push(format!("{}°", c.rotation.degrees()));
            }
            clip_painter.text(
                label_rect.left_bottom() + vec2(6.0, -5.0),
                Align2::LEFT_BOTTOM,
                tags.join(" · "),
                FontId::proportional(11.0),
                Color32::from_white_alpha(200),
            );

            if resp.clicked() {
                select = Some(c.id);
                // A clicked clip is what S / Delete act on now, not a take.
                self.selected_voiceover = None;
                self.selected_sfx = None;
                if let Some(p) = pointer {
                    seek_to = Some(t_of(p.x));
                }
            }
            if resp.drag_started() {
                self.drag_from = Some(i);
                select = Some(c.id);
            }
            if resp.drag_stopped()
                && let (Some(from), Some(p)) = (self.drag_from.take(), pointer)
            {
                // Target = number of other clips whose centre lies left of the pointer.
                let mut acc = 0.0;
                let mut target = 0;
                for (j, o) in self.project.clips.iter().enumerate() {
                    let l = o.timeline_len();
                    if j != from && x_of(acc + l / 2.0) < p.x {
                        target += 1;
                    }
                    acc += l;
                }
                drop_move = Some((from, target));
            }

            // Edge handles for trimming (created last so they win over the body).
            if r.width() > 2.5 * EDGE {
                for left in [true, false] {
                    let er = if left {
                        Rect::from_min_max(r.min, pos2(r.left() + EDGE, r.bottom()))
                    } else {
                        Rect::from_min_max(pos2(r.right() - EDGE, r.top()), r.max)
                    };
                    let eresp =
                        ui.interact(er, ui.scope_id().with(("edge", c.id, left)), Sense::drag());
                    let active = self
                        .trim_drag
                        .is_some_and(|d| d.clip == c.id && d.left == left);
                    if eresp.hovered() || active {
                        ui.ctx().set_cursor_icon(egui::CursorIcon::ResizeHorizontal);
                        track_painter.rect_filled(
                            er,
                            CornerRadius::same(5),
                            Color32::from_white_alpha(140),
                        );
                    }
                    if eresp.drag_started()
                        && let Some(p) = eresp.interact_pointer_pos()
                    {
                        self.trim_drag = Some(TrimDrag {
                            clip: c.id,
                            left,
                            orig_in: c.in_s,
                            orig_out: c.out_s,
                            press_x: p.x,
                        });
                        select = Some(c.id);
                    }
                    if eresp.dragged()
                        && let (Some(d), Some(p)) = (self.trim_drag, pointer)
                        && d.clip == c.id
                    {
                        let (mut new_in, mut new_out) = trim(
                            &d,
                            ((p.x - d.press_x) / pps) as f64,
                            c.avg_speed(),
                            c.info.duration,
                        );
                        // Snap to word boundaries and to where the clip's end
                        // falls on a beat (hold Alt to trim freely).
                        if !alt {
                            let words = c.captions.iter().flat_map(|cap| &cap.words);
                            let tol = (SNAP_PX / pps) as f64 * c.avg_speed();
                            // Source lengths at which the clip ends on a beat
                            // (a ramp changes speed as it's trimmed).
                            let from = self.project.clip_start(i);
                            let on_beat: Vec<f64> = beats
                                .iter()
                                .filter(|b| !c.is_ramped() && **b > from)
                                .map(|b| (b - from) * c.speed)
                                .collect();
                            if d.left {
                                let cands = words
                                    .flat_map(|w| [w.start, w.end])
                                    .chain(on_beat.iter().map(|len| new_out - len))
                                    .filter(|s| *s >= 0.0 && *s < new_out - MIN_LEN);
                                new_in = snap(new_in, cands, tol);
                            } else {
                                let cands = words
                                    .flat_map(|w| [w.start, w.end])
                                    .chain(on_beat.iter().map(|len| new_in + len))
                                    .filter(|s| *s > new_in + MIN_LEN && *s <= c.info.duration);
                                new_out = snap(new_out, cands, tol);
                            }
                        }
                        trim_update = Some((i, new_in, new_out));
                    }
                    if eresp.drag_stopped() {
                        self.trim_drag = None;
                    }
                }
            }
        }

        for path in need_waves {
            self.request_waveform(ui.ctx(), path);
        }

        // Transition markers at the cuts: a band over the transition and a
        // button that selects it (or adds a crossfade to a plain cut).
        let mut add_transition = None;
        if self.drag_from.is_none() && self.trim_drag.is_none() {
            let mut cut = 0.0;
            for i in 0..self.project.clips.len().saturating_sub(1) {
                cut += self.project.clips[i].timeline_len();
                let x = x_of(cut);
                if x < rect.left() || x > rect.right() {
                    continue;
                }
                let h = self.project.transition_half(i);
                if h > 0.0 {
                    let band = Rect::from_min_max(
                        pos2(x_of(cut - h), track.top()),
                        pos2(x_of(cut + h), track.bottom()),
                    );
                    track_painter.rect_filled(
                        band,
                        CornerRadius::ZERO,
                        Color32::from_white_alpha(35),
                    );
                }
                let center = pos2(x, track.center().y);
                let hit = Rect::from_center_size(center, vec2(18.0, 18.0));
                let resp = ui.interact(
                    hit,
                    ui.scope_id().with(("cut", self.project.clips[i].id)),
                    Sense::click(),
                );
                if h > 0.0 || resp.hovered() {
                    let col = if h > 0.0 {
                        Color32::WHITE
                    } else {
                        Color32::from_white_alpha(200)
                    };
                    painter.circle_filled(center, 8.0, Color32::from_gray(30));
                    painter.circle_stroke(center, 8.0, Stroke::new(1.5, col));
                    if h > 0.0 {
                        // Bow tie: two triangles meeting at the cut.
                        for dir in [-1.0f32, 1.0] {
                            painter.add(Shape::convex_polygon(
                                vec![
                                    center,
                                    pos2(center.x + 4.5 * dir, center.y - 4.0),
                                    pos2(center.x + 4.5 * dir, center.y + 4.0),
                                ],
                                col,
                                Stroke::NONE,
                            ));
                        }
                    } else {
                        painter.text(
                            center,
                            Align2::CENTER_CENTER,
                            "+",
                            FontId::proportional(13.0),
                            col,
                        );
                    }
                }
                let resp = resp.on_hover_text(if h > 0.0 {
                    t!(
                        "Geçiş: {}",
                        "Transition: {}",
                        self.project.clips[i].transition.kind.label()
                    )
                } else {
                    l("Geçiş ekle", "Add transition").to_string()
                });
                if resp.clicked() {
                    add_transition = Some(i);
                }
            }
        }
        // The video's opening (first clip's start) and closing (last clip's
        // end): a band over the fade and a button just inside the clip.
        let mut edge_click = None;
        if self.drag_from.is_none() && self.trim_drag.is_none() && !self.project.clips.is_empty() {
            let (a, b) =
                crate::edge_fade::lengths(&self.project.opening, &self.project.closing, dur);
            for opening in [true, false] {
                let (len, at, inward) = if opening {
                    (a, 0.0, 1.0f32)
                } else {
                    (b, dur, -1.0)
                };
                let x = x_of(at);
                if x < rect.left() - 30.0 || x > rect.right() + 30.0 {
                    continue;
                }
                if len > 0.0 {
                    let (x1, x2) = (
                        x_of(at.min(at + len * inward as f64)),
                        x_of(at.max(at + len * inward as f64)),
                    );
                    let band = Rect::from_min_max(pos2(x1, track.top()), pos2(x2, track.bottom()));
                    track_painter.rect_filled(
                        band,
                        CornerRadius::ZERO,
                        Color32::from_black_alpha(70),
                    );
                }
                let center = pos2(x + inward * 20.0, track.center().y);
                let hit = Rect::from_center_size(center, vec2(18.0, 18.0));
                let resp = ui.interact(
                    hit,
                    ui.scope_id().with(("edge_fade", opening)),
                    Sense::click(),
                );
                if len > 0.0 || resp.hovered() {
                    let col = if len > 0.0 {
                        Color32::WHITE
                    } else {
                        Color32::from_white_alpha(200)
                    };
                    painter.circle_filled(center, 8.0, Color32::from_gray(30));
                    painter.circle_stroke(center, 8.0, Stroke::new(1.5, col));
                    if len > 0.0 {
                        // A ramp: rising for the opening, falling for the closing.
                        let (lo, hi) = (center.x - 4.5 * inward, center.x + 4.5 * inward);
                        painter.add(Shape::convex_polygon(
                            vec![
                                pos2(lo, center.y + 4.0),
                                pos2(hi, center.y - 4.0),
                                pos2(hi, center.y + 4.0),
                            ],
                            col,
                            Stroke::NONE,
                        ));
                    } else {
                        painter.text(
                            center,
                            Align2::CENTER_CENTER,
                            "+",
                            FontId::proportional(13.0),
                            col,
                        );
                    }
                }
                let f = if opening {
                    &self.project.opening
                } else {
                    &self.project.closing
                };
                let tip = if f.is_on() {
                    t!(
                        "{}: {} ({} sn)",
                        "{}: {} ({} s)",
                        if opening {
                            l("Açılış", "Opening")
                        } else {
                            l("Kapanış", "Closing")
                        },
                        f.color.label(opening),
                        crate::util::num((len * 10.0).round() / 10.0)
                    )
                } else if opening {
                    l(
                        "Video açılışı ekle (siyahtan)",
                        "Add a video opening (from black)",
                    )
                    .to_string()
                } else {
                    l(
                        "Video kapanışı ekle (siyaha)",
                        "Add a video closing (to black)",
                    )
                    .to_string()
                };
                if resp.on_hover_text(tip).clicked() {
                    edge_click = Some(opening);
                }
            }
        }
        if let Some(opening) = edge_click {
            let f = if opening {
                &mut self.project.opening
            } else {
                &mut self.project.closing
            };
            if !f.is_on() {
                f.color = crate::edge_fade::EdgeColor::Black;
                f.duration = f.duration.max(0.1);
                self.project.touch();
            }
            let i = if opening {
                0
            } else {
                self.project.clips.len() - 1
            };
            select = Some(self.project.clips[i].id);
            self.inspector_tab = crate::app::InspectorTab::Clip;
            self.seek(self.playhead);
        }
        if let Some(i) = add_transition {
            let c = &mut self.project.clips[i];
            if c.transition.is_none() {
                c.transition.kind = crate::media::transition::TransitionKind::Fade;
                self.project.touch();
            }
            select = Some(self.project.clips[i].id);
            self.inspector_tab = crate::app::InspectorTab::Clip;
            self.seek(self.playhead);
        }

        // Drop indicator while dragging a clip.
        if let (Some(from), Some(p)) = (self.drag_from, pointer)
            && from < self.project.clips.len()
        {
            let x = p.x.clamp(rect.left() + PAD, rect.right() - PAD);
            painter.line_segment(
                [pos2(x, track.top() - 2.0), pos2(x, track.bottom() + 2.0)],
                Stroke::new(2.0, super::theme::track_line(ui.visuals())),
            );
        }

        // Files dragged from the media panel: show where they'd go, insert on release.
        if let Some(drag) = egui::DragAndDrop::payload::<crate::app::MediaDrag>(ui.ctx())
            && let Some(p) = ui.input(|i| i.pointer.hover_pos())
            && rect.x_range().contains(p.x)
            && let Some(lane) = lane_at(p.y)
        {
            let at = t_of(p.x).min(dur);
            let x = x_of(at);
            let r = lane_rect(lane);
            painter.line_segment(
                [pos2(x, r.top()), pos2(x, r.bottom())],
                Stroke::new(3.0, PIP_COLOR),
            );
            if ui.input(|i| i.pointer.any_released()) {
                egui::DragAndDrop::clear_payload(ui.ctx());
                let files: Vec<_> = drag
                    .0
                    .iter()
                    .filter(|f| crate::media_bin::kind_of(f) == Some(crate::media_bin::Kind::Video))
                    .cloned()
                    .collect();
                self.add_pips(&files, at, lane);
            }
        } else if let Some(drag) = egui::DragAndDrop::payload::<crate::app::MediaDrag>(ui.ctx())
            && let Some(p) = ui.input(|i| i.pointer.hover_pos())
            && rect.contains(p)
        {
            // Insert before the first clip whose middle is right of the pointer.
            let mut acc = 0.0;
            let mut at = self.project.clips.len();
            let mut at_t = dur;
            for (j, c) in self.project.clips.iter().enumerate() {
                let len = c.timeline_len();
                if x_of(acc + len / 2.0) > p.x {
                    at = j;
                    at_t = acc;
                    break;
                }
                acc += len;
            }
            let x = x_of(at_t).clamp(rect.left() + PAD, rect.right() - PAD);
            painter.line_segment(
                [pos2(x, track.top() - 2.0), pos2(x, track.bottom() + 2.0)],
                Stroke::new(3.0, ACCENT),
            );
            if ui.input(|i| i.pointer.any_released()) {
                egui::DragAndDrop::clear_payload(ui.ctx());
                let files = drag.0.clone();
                self.add_to_timeline(&files, Some(at));
            }
        }

        // Clicking or scrubbing on empty space / ruler moves the playhead.
        if (bg.clicked() || bg.dragged())
            && let Some(p) = pointer
        {
            seek_to = Some(t_of(p.x));
        }

        if let Some(id) = select {
            self.selected = Some(id);
            self.selected_pip = None;
        }
        if let Some((i, new_in, new_out)) = trim_update {
            let c = &mut self.project.clips[i];
            if (c.in_s, c.out_s) != (new_in, new_out) {
                let left = self.trim_drag.is_some_and(|d| d.left);
                c.in_s = new_in;
                c.out_s = new_out;
                self.project.touch();
                // Show the frame at the edge being trimmed.
                let start = self.project.clip_start(i);
                let len = self.project.clips[i].timeline_len();
                seek_to = Some(if left {
                    start
                } else {
                    start + len - 1.0 / 30.0
                });
            }
        }
        if let Some((from, to)) = drop_move {
            self.project.move_clip(from, to);
            self.seek(self.playhead);
        }
        if let Some(t) = seek_to {
            self.seek(t.min(self.project.duration()));
        }

        // Keyframe diamonds: click to jump, drag to retime, right-click to delete.
        {
            #[derive(Clone, Copy)]
            enum Owner {
                Title(usize),
                Pip(usize),
                Volume(usize),
                /// Speed ramp keys live in source time; marks use timeline time.
                Speed(usize),
            }
            // (owner, key time inside the item, item start, item length, y)
            let mut marks: Vec<(Owner, f64, f64, f64, f32)> = Vec::new();
            let title_y = rect.top() + RULER_H + 4.0 + TITLE_LANE / 2.0;
            for (i, t) in self.project.titles.iter().enumerate() {
                for kt in t.anim.key_times() {
                    marks.push((Owner::Title(i), kt, t.start, t.end - t.start, title_y));
                }
            }
            if pip_lane > 0.0 {
                for (i, p) in self.project.pips.iter().enumerate() {
                    for kt in p.anim.key_times() {
                        marks.push((
                            Owner::Pip(i),
                            kt,
                            p.start,
                            p.clip.timeline_len(),
                            lane_rect(p.track).center().y,
                        ));
                    }
                }
            }
            let mut acc = 0.0;
            for (i, c) in self.project.clips.iter().enumerate() {
                for k in c.volume.keys() {
                    marks.push((
                        Owner::Volume(i),
                        k.t,
                        acc,
                        c.timeline_len(),
                        track.bottom() - 7.0,
                    ));
                }
                for k in c.speed_ramp.keys() {
                    let tau = c.tau_at(c.in_s + k.t);
                    marks.push((
                        Owner::Speed(i),
                        tau,
                        acc,
                        c.timeline_len(),
                        track.top() + 7.0,
                    ));
                }
                acc += c.timeline_len();
            }
            let mut action: Option<(Owner, f64, Option<f64>)> = None; // (owner, from, Some(to) | None = delete)
            let mut key_seek = None;
            for (n, &(owner, kt, start, len, y)) in marks.iter().enumerate() {
                if kt > len + 1e-6 || kt < -1e-6 {
                    continue; // outside the item (trimmed off or before a split)
                }
                let x = x_of(start + kt);
                if x < rect.left() || x > rect.right() {
                    continue;
                }
                let c = pos2(x, y);
                let resp = ui.interact(
                    Rect::from_center_size(c, vec2(12.0, 12.0)),
                    ui.scope_id().with(("key", n)),
                    Sense::click_and_drag(),
                );
                let col = if resp.hovered() || resp.dragged() {
                    ACCENT
                } else {
                    Color32::WHITE
                };
                painter.add(Shape::convex_polygon(
                    vec![
                        pos2(c.x, c.y - 5.0),
                        pos2(c.x + 5.0, c.y),
                        pos2(c.x, c.y + 5.0),
                        pos2(c.x - 5.0, c.y),
                    ],
                    col,
                    Stroke::new(1.0, Color32::from_gray(20)),
                ));
                let resp = resp.on_hover_text(l(
                    "Keyframe: tıkla: oraya git · sürükle: taşı · sağ tık: sil",
                    "Keyframe: click: go there · drag: move · right-click: delete",
                ));
                if resp.clicked() {
                    key_seek = Some(start + kt);
                }
                if resp.dragged()
                    && let Some(p) = pointer
                {
                    let to = (t_of(p.x) - start).clamp(0.0, len);
                    action = Some((owner, kt, Some(to)));
                    ui.ctx().set_cursor_icon(egui::CursorIcon::ResizeHorizontal);
                }
                resp.context_menu(|ui| {
                    if ui.button(l("Keyframe'i sil", "Delete keyframe")).clicked() {
                        action = Some((owner, kt, None));
                        ui.close();
                    }
                });
            }
            if let Some((owner, from, to)) = action {
                match (owner, to) {
                    (Owner::Title(i), Some(to)) => {
                        self.project.titles[i].anim.move_keys_at(from, to)
                    }
                    (Owner::Title(i), None) => self.project.titles[i].anim.remove_keys_at(from),
                    (Owner::Pip(i), Some(to)) => self.project.pips[i].anim.move_keys_at(from, to),
                    (Owner::Pip(i), None) => self.project.pips[i].anim.remove_keys_at(from),
                    (Owner::Speed(i), to) => {
                        let c = &self.project.clips[i];
                        let from_src = c.src_at(from) - c.in_s;
                        let to_src = to.map(|t| c.src_at(t) - c.in_s);
                        let r = &mut self.project.clips[i].speed_ramp;
                        // The key closest to the mark (mapping round-off aside).
                        let k = (0..r.keys().len()).min_by(|&a, &b| {
                            (r.keys()[a].t - from_src)
                                .abs()
                                .total_cmp(&(r.keys()[b].t - from_src).abs())
                        });
                        if let Some(k) = k {
                            match to_src {
                                Some(t) => r.move_key(k, t),
                                None => r.remove(k),
                            }
                        }
                        self.project.touch();
                    }
                    (Owner::Volume(i), to) => {
                        let v = &mut self.project.clips[i].volume;
                        if let Some(k) = v.key_near(from) {
                            match to {
                                Some(to) => v.move_key(k, to),
                                None => v.remove(k),
                            }
                        }
                        self.project.touch(); // the sound changes
                    }
                }
            }
            if let Some(t) = key_seek {
                self.seek(t.min(self.project.duration()));
            }
        }

        // Playhead
        if dur > 0.0 {
            let x = x_of(self.playhead);
            if x >= rect.left() && x <= rect.right() {
                painter.line_segment(
                    [pos2(x, rect.top()), pos2(x, rect.bottom())],
                    Stroke::new(2.0, ACCENT),
                );
                painter.add(Shape::convex_polygon(
                    vec![
                        pos2(x - 6.0, rect.top()),
                        pos2(x + 6.0, rect.top()),
                        pos2(x, rect.top() + 8.0),
                    ],
                    ACCENT,
                    Stroke::NONE,
                ));
            }
        }
    }
}

/// An empty timeline: a video lane and an audio lane that say what to drop.
fn empty_lanes(painter: &egui::Painter, v: &egui::Visuals, track: Rect) {
    use super::icons::Icon;
    let weak = v.weak_text_color();
    let fill = v.widgets.inactive.weak_bg_fill.gamma_multiply(0.55);
    let video_h = (track.height() * 0.6).min(64.0);
    let video = Rect::from_min_size(
        track.min + vec2(PAD, 6.0),
        vec2(track.width() - 2.0 * PAD, video_h),
    );
    let audio = Rect::from_min_size(
        pos2(video.left(), video.bottom() + 6.0),
        vec2(
            video.width(),
            (video_h * 0.55)
                .min(track.bottom() - video.bottom() - 6.0)
                .max(0.0),
        ),
    );
    for (lane, icon, text) in [
        (
            video,
            Icon::Media,
            l("Medyayı buraya bırakın", "Drop media here"),
        ),
        (
            audio,
            Icon::Music,
            l("Sesi buraya bırakın", "Drop audio here"),
        ),
    ] {
        if lane.height() < 14.0 {
            continue;
        }
        painter.rect_filled(lane, CornerRadius::same(6), fill);
        let y = lane.center().y;
        icon.paint(
            painter,
            Rect::from_center_size(pos2(lane.left() + 20.0, y), vec2(15.0, 15.0)),
            weak,
        );
        painter.text(
            pos2(lane.left() + 34.0, y),
            Align2::LEFT_CENTER,
            text,
            FontId::new(12.5, super::theme::bold_family()),
            weak,
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn zoom_keeps_anchor_under_the_pointer() {
        let (w, total) = (1000.0, 100.0);
        let mut v = View::default();
        assert_eq!(v.pps(w, total), 10.0);
        // Pointer at x=300 is t=30 s.
        v.zoom_at(4.0, 30.0, w, total);
        assert_eq!(v.zoom, 4.0);
        let px = (30.0 - v.scroll) * v.pps(w, total) as f64;
        assert!((px - 300.0).abs() < 1e-6, "{px}");
        assert!((v.visible(w, total) - 25.0).abs() < 1e-9);
    }

    #[test]
    fn view_is_clamped_and_follows_playback() {
        let (w, total) = (1000.0, 100.0);
        let mut v = View {
            zoom: 10.0,
            scroll: 500.0,
        };
        v.clamp(w, total);
        assert_eq!(v.scroll, 90.0); // 10 s visible, so at most 90
        // Zoomed out past the video: down to 5 minutes on screen, no scrolling.
        v.zoom = 0.01;
        v.clamp(w, total);
        assert!((v.visible(w, total) - MIN_VISIBLE).abs() < 0.01 && v.scroll == 0.0);
        let mut v = View {
            zoom: 10.0,
            scroll: 0.0,
        };
        v.follow(50.0, w, total);
        assert!((v.scroll - 49.0).abs() < 1e-9);
        v.follow(52.0, w, total); // still visible: no jump
        assert!((v.scroll - 49.0).abs() < 1e-9);
    }

    #[test]
    fn trimming_respects_limits_and_speed() {
        let d = TrimDrag {
            clip: 1,
            left: true,
            orig_in: 2.0,
            orig_out: 8.0,
            press_x: 0.0,
        };
        assert_eq!(trim(&d, 1.0, 2.0, 10.0), (4.0, 8.0));
        assert_eq!(trim(&d, -5.0, 1.0, 10.0), (0.0, 8.0));
        assert_eq!(trim(&d, 50.0, 1.0, 10.0), (8.0 - MIN_LEN, 8.0));
        let r = TrimDrag { left: false, ..d };
        assert_eq!(trim(&r, 1.0, 1.0, 10.0), (2.0, 9.0));
        assert_eq!(trim(&r, 5.0, 1.0, 10.0), (2.0, 10.0));
        assert_eq!(trim(&r, -10.0, 1.0, 10.0), (2.0, 2.0 + MIN_LEN));
    }

    #[test]
    fn snaps_to_nearest_candidate_within_tolerance() {
        assert_eq!(snap(5.03, [4.0, 5.0, 5.1], 0.05), 5.0);
        assert_eq!(snap(5.08, [4.0, 5.0, 5.1], 0.05), 5.1);
        assert_eq!(snap(5.5, [4.0, 5.0], 0.05), 5.5);
    }

    #[test]
    fn ruler_steps_scale_with_zoom() {
        assert_eq!(ruler_step(1000.0), 0.1);
        assert_eq!(ruler_step(10.0), 10.0);
        assert_eq!(ruler_step(0.001), 7200.0);
    }
}
