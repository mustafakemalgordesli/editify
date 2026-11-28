use eframe::egui::{
    self, Align2, Color32, CornerRadius, FontId, Rect, Sense, Shape, Stroke, StrokeKind, pos2, vec2,
};

use super::{ACCENT, PANEL_BG, clip_color};
use crate::app::EditorApp;
use crate::util::fmt_time;

const RULER_H: f32 = 20.0;
const PAD: f32 = 10.0;
const MUSIC_LANE: f32 = 18.0;

/// Picks a ruler step so labels are at least ~70px apart.
fn ruler_step(pps: f32) -> f64 {
    const STEPS: [f64; 11] = [
        0.5, 1.0, 2.0, 5.0, 10.0, 15.0, 30.0, 60.0, 120.0, 300.0, 600.0,
    ];
    STEPS
        .into_iter()
        .find(|s| *s as f32 * pps >= 70.0)
        .unwrap_or(1200.0)
}

impl EditorApp {
    pub(crate) fn timeline(&mut self, ui: &mut egui::Ui) {
        egui::Panel::bottom("timeline")
            .exact_size(150.0)
            .frame(egui::Frame::new().fill(PANEL_BG).inner_margin(8.0))
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.label(egui::RichText::new("Timeline").strong());
                    ui.label(
                        egui::RichText::new("Space oynat · S böl · I/O giriş/çıkış · Del sil · ←/→ kare (Shift: 1 sn)")
                            .small()
                            .color(ui.visuals().weak_text_color()),
                    );
                });
                ui.add_space(4.0);
                self.timeline_track(ui);
            });
    }

    fn timeline_track(&mut self, ui: &mut egui::Ui) {
        let size = vec2(ui.available_width(), ui.available_height().max(70.0));
        let (rect, bg) = ui.allocate_exact_size(size, Sense::click_and_drag());
        let painter = ui.painter_at(rect);
        painter.rect_filled(rect, 4.0, Color32::from_gray(22));

        let dur = self.project.duration();
        let span = dur.max(5.0) as f32;
        let x0 = rect.left() + PAD;
        let pps = (rect.width() - 2.0 * PAD) / span;
        let x_of = |t: f64| x0 + t as f32 * pps;
        let t_of = |x: f32| ((x - x0) / pps).max(0.0) as f64;

        // Ruler
        let step = ruler_step(pps);
        let weak = ui.visuals().weak_text_color();
        let mut t = 0.0;
        while t <= span as f64 + 1e-9 {
            let x = x_of(t);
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
                FontId::monospace(10.0),
                weak,
            );
            t += step;
        }

        // Clips
        // With music, a thin lane under the clips shows where it plays.
        let music_lane = if self.project.music.is_some() {
            MUSIC_LANE
        } else {
            0.0
        };
        let track = Rect::from_min_max(
            pos2(rect.left(), rect.top() + RULER_H + 4.0),
            pos2(rect.right(), rect.bottom() - 6.0 - music_lane),
        );
        if let Some(m) = &self.project.music {
            let span = super::music_panel::music_span(m, dur);
            let lane = Rect::from_min_max(
                pos2(x_of(0.0) + 1.0, track.bottom() + 3.0),
                pos2(x_of(span).max(x_of(0.0) + 4.0) - 1.0, rect.bottom() - 4.0),
            );
            painter.rect_filled(
                lane,
                CornerRadius::same(3),
                Color32::from_rgb(0x2E, 0x7D, 0x5B),
            );
            painter.with_clip_rect(lane.shrink(2.0)).text(
                lane.left_center() + vec2(6.0, 0.0),
                Align2::LEFT_CENTER,
                format!("♪ {}", m.name()),
                FontId::proportional(10.5),
                Color32::from_white_alpha(220),
            );
        }
        let pointer = ui.input(|i| i.pointer.interact_pos());
        let mut start = 0.0;
        let mut seek_to = None;
        let mut select = None;
        let mut drop_move = None;
        for (i, c) in self.project.clips.iter().enumerate() {
            let len = c.timeline_len();
            let r = Rect::from_min_max(
                pos2(x_of(start) + 1.0, track.top()),
                pos2(x_of(start + len) - 1.0, track.bottom()),
            );
            start += len;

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
            painter.rect_filled(r, CornerRadius::same(4), fill);
            if selected {
                painter.rect_stroke(
                    r,
                    CornerRadius::same(4),
                    Stroke::new(2.0, Color32::WHITE),
                    StrokeKind::Inside,
                );
            }

            let clip_painter = painter.with_clip_rect(r.shrink(4.0));
            clip_painter.text(
                r.left_top() + vec2(6.0, 5.0),
                Align2::LEFT_TOP,
                c.name(),
                FontId::proportional(12.0),
                Color32::WHITE,
            );
            let mut tags = vec![fmt_time(len)];
            if (c.speed - 1.0).abs() > 1e-6 {
                tags.push(format!("{}x", crate::util::num(c.speed)));
            }
            if c.muted {
                tags.push("sessiz".into());
            }
            if c.enhance && c.plays_audio() {
                tags.push("ses+".into());
            }
            if !c.captions.is_empty() {
                tags.push("altyazı".into());
            }
            if c.rotation.degrees() != 0 {
                tags.push(format!("{}°", c.rotation.degrees()));
            }
            clip_painter.text(
                r.left_bottom() + vec2(6.0, -5.0),
                Align2::LEFT_BOTTOM,
                tags.join(" · "),
                FontId::proportional(11.0),
                Color32::from_white_alpha(200),
            );

            if resp.clicked() {
                select = Some(c.id);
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
        }

        // Drop indicator while dragging a clip.
        if let (Some(from), Some(p)) = (self.drag_from, pointer)
            && from < self.project.clips.len()
        {
            let x = p.x.clamp(rect.left() + PAD, rect.right() - PAD);
            painter.line_segment(
                [pos2(x, track.top() - 2.0), pos2(x, track.bottom() + 2.0)],
                Stroke::new(2.0, Color32::WHITE),
            );
        }

        // Clicking or scrubbing on empty space / ruler moves the playhead.
        if (bg.clicked() || bg.dragged())
            && let Some(p) = pointer
        {
            seek_to = Some(t_of(p.x));
        }

        if let Some(id) = select {
            self.selected = Some(id);
        }
        if let Some((from, to)) = drop_move {
            self.project.move_clip(from, to);
            self.seek(self.playhead);
        }
        if let Some(t) = seek_to {
            self.seek(t.min(dur));
        }

        // Playhead
        if dur > 0.0 {
            let x = x_of(self.playhead);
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
