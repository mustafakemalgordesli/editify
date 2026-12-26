use crate::ui::theme::Bold;
use eframe::egui::{self, Align, Color32, Layout, Rect, RichText, Sense, pos2, vec2};

use super::ACCENT;
use super::icons::{Icon, IconButton};
use crate::app::EditorApp;
use crate::file_actions::PendingAction;
use crate::i18n::l;
use crate::media::export::output_format;
use crate::media::framing::{Fill, OutputFormat, is_cropped};
use crate::util::shortcut;

/// Moves an overlay by `(dx, dy)` (fractions of the frame). An animated
/// axis gets a keyframe at `at` (seconds into the item); a still one moves.
fn move_point(pos: &mut (f32, f32), anim: &mut crate::keyframes::Anim, at: f64, dx: f32, dy: f32) {
    for (track, base, d) in [(&mut anim.x, &mut pos.0, dx), (&mut anim.y, &mut pos.1, dy)] {
        if track.is_animated() {
            let v = (track.value_at(at, *base) + d).clamp(0.0, 1.0);
            track.set(at.max(0.0), v);
        } else {
            *base = (*base + d).clamp(0.0, 1.0);
        }
    }
}

impl EditorApp {
    pub(crate) fn top_bar(&mut self, ui: &mut egui::Ui) {
        egui::Panel::top("top_bar")
            .frame(egui::Frame::new().fill(super::theme::panel_bg(ui.visuals())).inner_margin(egui::Margin::symmetric(10, 6)))
            .show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.menu_button(format!("{}  {}", Icon::Menu.ch(), l("Proje", "Project")), |ui| {
                    let item = |ui: &mut egui::Ui, text: &str, key: &str| {
                        ui.add(egui::Button::new(text).shortcut_text(key)).clicked()
                    };
                    if item(ui, l("Yeni", "New"), &shortcut("N", false)) {
                        self.request(PendingAction::New);
                    }
                    if item(ui, l("Aç…", "Open…"), &shortcut("O", false)) {
                        self.request_open();
                    }
                    ui.separator();
                    if item(ui, l("Kaydet", "Save"), &shortcut("S", false)) {
                        self.save();
                    }
                    if item(ui, l("Farklı kaydet…", "Save as…"), &shortcut("S", true)) {
                        self.save_as();
                    }
                    ui.separator();
                    if ui.button(l("Projeler…", "Projects…")).clicked() {
                        self.projects_open = true;
                        ui.close();
                    }
                    if ui
                        .button(l("Yapay zekâ kontrolü (MCP)…", "AI control (MCP)…"))
                        .clicked()
                    {
                        self.mcp_open = true;
                        ui.close();
                    }
                    ui.separator();
                    if ui
                        .checkbox(
                            &mut self.settings.autosave_project,
                            l("Otomatik kaydet", "Autosave"),
                        )
                        .on_hover_text(l(
                            "Kaydedilmiş projeleri 30 saniyede bir kendi dosyasına kaydeder. \
                             Kapalıyken de çalışmanız bir kurtarma dosyasında saklanır.",
                            "Saves projects that have a file every 30 seconds. \
                             Even when off, your work is kept in a recovery file.",
                        ))
                        .changed()
                    {
                        self.settings.save();
                    }
                    ui.separator();
                    ui.menu_button(l("Tema", "Theme"), |ui| {
                        for theme in crate::ui::theme::ThemeChoice::ALL {
                            if ui
                                .radio(self.settings.theme == theme, theme.label())
                                .clicked()
                            {
                                self.settings.theme = theme;
                                self.settings.save();
                                theme.apply(ui.ctx());
                                ui.close();
                            }
                        }
                    });
                    ui.menu_button(l("Dil / Language", "Language / Dil"), |ui| {
                        for lang in crate::i18n::UiLanguage::ALL {
                            if ui
                                .radio(self.settings.language == lang, lang.label())
                                .clicked()
                            {
                                self.settings.language = lang;
                                self.settings.save();
                                crate::i18n::apply(lang);
                                ui.close();
                            }
                        }
                    });
                    ui.separator();
                    ui.menu_button(l("Yardım", "Help"), |ui| {
                        ui.label(
                            RichText::new(t!("Editify {}", "Editify {}", env!("CARGO_PKG_VERSION")))
                                .color(ui.visuals().weak_text_color()),
                        );
                        if ui.button(l("Güncellemeleri kontrol et", "Check for updates")).clicked() {
                            self.check_for_updates(true);
                            ui.close();
                        }
                        if ui
                            .checkbox(
                                &mut self.settings.check_updates,
                                l("Günde bir kez otomatik kontrol et", "Check automatically once a day"),
                            )
                            .on_hover_text(l(
                                "Sadece GitHub'daki son sürüm numarasına bakar; projeleriniz hakkında bir şey gönderilmez.",
                                "Only looks up the latest version number on GitHub; nothing about your projects is sent.",
                            ))
                            .changed()
                        {
                            self.settings.save();
                        }
                        ui.separator();
                        if ui
                            .button(l("Günlük klasörünü aç", "Open log folder"))
                            .on_hover_text(l(
                                "Hata bildirirken editify.log dosyasını ekleyin. Dosya sadece bu bilgisayarda tutulur.",
                                "Attach editify.log when you report a problem. The file stays on this computer.",
                            ))
                            .clicked()
                        {
                            let dir = crate::logs::dir();
                            let _ = std::fs::create_dir_all(&dir);
                            crate::util::open_in_default_app(&dir.to_string_lossy());
                            ui.close();
                        }
                    });
                });
                ui.add_space(6.0);
                ui.label(RichText::new("Editify").bold().size(15.0));
                ui.label(RichText::new("/").color(ui.visuals().weak_text_color()));
                ui.label(RichText::new(self.project_name()).color(ui.visuals().weak_text_color()));
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    // Right to left: Export sits in the corner.
                    let enabled = self.ffmpeg_ok;
                    let can_export = enabled && !self.project.clips.is_empty();
                    let export = format!("{}  {}", Icon::Export.ch(), l("Dışa Aktar", "Export"));
                    if ui
                        .add_enabled(can_export, super::theme::primary_button(ui, &export))
                        .clicked()
                    {
                        self.start_export();
                    }
                    if ui
                        .add_enabled(enabled, IconButton::with_text(Icon::Plus, l("Medya ekle", "Add media")).ghost())
                        .on_hover_text(l(
                            "Dosyaları proje medyasına ekler (birden çok seçilebilir)",
                            "Adds files to the project media (select as many as you like)",
                        ))
                        .clicked()
                    {
                        self.open_dialog();
                    }
                    ui.separator();
                    let before = (self.project.format, self.project.fill);
                    if self.project.format != OutputFormat::Original {
                        for f in [Fill::Blur, Fill::Crop] {
                            ui.selectable_value(&mut self.project.fill, f, f.label());
                        }
                    }
                    egui::ComboBox::from_id_salt("format")
                        .selected_text(t!(
                            "Format: {}",
                            "Format: {}",
                            self.project.format.short_label()
                        ))
                        .show_ui(ui, |ui| {
                            for f in OutputFormat::ALL {
                                ui.selectable_value(&mut self.project.format, f, f.label());
                            }
                        });
                    if (self.project.format, self.project.fill) != before {
                        self.project.touch();
                    }
                    ui.separator();
                    if self.mcp.is_some() {
                        let text = match self.mcp_recent_tool() {
                            Some(tool) => {
                                ui.ctx().request_repaint_after(std::time::Duration::from_secs(1));
                                t!("● YZ: {tool}", "● AI: {tool}")
                            }
                            None => l("● YZ", "● AI").to_string(),
                        };
                        if ui
                            .add(egui::Button::new(
                                RichText::new(text).color(super::theme::accent(ui.visuals()).0),
                            ).frame(false))
                            .on_hover_text(l(
                                "Yapay zekâ kontrolü açık",
                                "AI control is on",
                            ))
                            .clicked()
                        {
                            self.mcp_open = true;
                        }
                    }
                    if let Some(r) = self.update_available.clone() {
                        ui.menu_button(
                            RichText::new(t!("Yeni sürüm: {}", "New version: {}", r.version))
                                .color(super::theme::accent(ui.visuals()).0),
                            |ui| {
                                if ui.button(l("İndirme sayfasını aç", "Open the download page")).clicked() {
                                    crate::util::open_in_default_app(&r.url);
                                    ui.close();
                                }
                                if ui.button(l("Sonra hatırlat", "Remind me later")).clicked() {
                                    self.update_available = None;
                                    ui.close();
                                }
                                if ui.button(l("Bu sürümü atla", "Skip this version")).clicked() {
                                    self.settings.skipped_version = Some(r.version.clone());
                                    self.settings.save();
                                    self.update_available = None;
                                    ui.close();
                                }
                            },
                        );
                        ui.separator();
                    }
                    if let Some(t) = self.last_autosave {
                        let age = crate::autosave::human_age(t.elapsed().unwrap_or_default());
                        ui.label(
                            RichText::new(t!("✓ otomatik kayıt: {age}", "✓ autosaved: {age}"))
                                .small()
                                .color(ui.visuals().weak_text_color()),
                        );
                        ui.separator();
                    }
                    if let Some((msg, is_err)) = &self.message {
                        let color = if *is_err {
                            ACCENT
                        } else {
                            ui.visuals().weak_text_color()
                        };
                        ui.label(RichText::new(msg).color(color));
                    }
                });
            });
        });
    }

    pub(crate) fn preview(&mut self, ui: &mut egui::Ui) {
        egui::CentralPanel::default().show(ui, |ui| {
            let avail = ui.available_size();
            let (rect, resp) = ui.allocate_exact_size(
                vec2(avail.x, avail.y.max(80.0)),
                Sense::click_and_drag(),
            );
            let mut shown = None;
            let mut pip_hits = Vec::new();
            let mut caption_band = None;
            let painter = ui.painter_at(rect);
            painter.rect_filled(rect, 10.0, Color32::BLACK);

            match &self.texture {
                Some(tex) if !self.project.clips.is_empty() => {
                    let size = tex.size_vec2();
                    let scale = (rect.width() / size.x).min(rect.height() / size.y);
                    let img = Rect::from_center_size(rect.center(), size * scale);
                    shown = Some(img);
                    painter.image(
                        tex.id(),
                        img,
                        Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)),
                        Color32::WHITE,
                    );
                    // PiPs sit on the video, under subtitles and text (as in the export).
                    pip_hits = self.paint_pips(&painter, img);
                    // Dimming: a dark layer over the picture, under subtitles and titles.
                    let dim = self.project.dim_amount();
                    if dim > 0.0 {
                        painter.rect_filled(
                            img,
                            0.0,
                            Color32::from_black_alpha((dim * 255.0).round() as u8),
                        );
                    }
                    if let Some(o) = &self.caption_overlay {
                        let band = Rect::from_min_size(
                            pos2(img.left(), img.top() + o.top * img.height()),
                            vec2(img.width(), o.height * img.height()),
                        );
                        caption_band = Some(band);
                        painter.image(
                            o.texture.id(),
                            band,
                            Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)),
                            Color32::WHITE,
                        );
                    }
                }
                _ => {
                    painter.text(
                        rect.center(),
                        egui::Align2::CENTER_CENTER,
                        l("Medyadan bir dosyayı timeline'a sürükleyin ya da çift tıklayın\n(\"Medya ekle\" ile ya da sürükleyip bırakarak dosya ekleyin)", "Drag a file from the media panel to the timeline or double-click it\n(add files with \"Add media\" or by dropping them on the window)"),
                        egui::FontId::proportional(15.0),
                        ui.visuals().weak_text_color(),
                    );
                }
            }

            if let Some(img) = shown {
                let hits = self.paint_titles(&painter, img);
                self.paint_progress_bar(&painter, img);
                let on_title = |p: Option<egui::Pos2>| {
                    p.is_some_and(|p| hits.iter().any(|(_, r)| r.contains(p)))
                };
                let press = resp.interact_pointer_pos();
                self.title_interaction(&resp, img, &hits);
                // Texts are on top, then subtitles; a press elsewhere may hit a PiP.
                if self.title_drag.is_none() && !on_title(press) {
                    self.caption_interaction(&resp, img, caption_band);
                }
                let on_caption = |p: Option<egui::Pos2>| {
                    p.is_some_and(|p| caption_band.is_some_and(|b| b.contains(p)))
                };
                if self.title_drag.is_none()
                    && !self.caption_drag
                    && !on_title(press)
                    && !on_caption(press)
                {
                    self.pip_interaction(&resp, img, &pip_hits);
                }
                if self.title_drag.is_none() && self.pip_drag.is_none() && !self.caption_drag {
                    self.drag_framing(&resp, img);
                }
            }
        });
    }

    /// Draws the titles showing at the playhead over the picture `img`.
    /// Returns each one's on-screen rectangle (topmost last).
    fn paint_titles(&self, painter: &egui::Painter, img: Rect) -> Vec<(u64, Rect)> {
        let (w, h, _) = output_format(&self.project);
        let k = img.width() / w as f32;
        let mut hits = Vec::new();
        for t in &self.project.titles {
            let Some(tex) = self.title_textures.get(&t.id) else {
                continue;
            };
            let visible = t.visible_at(self.playhead);
            let selected = self.selected_title == Some(t.id) && !self.playing;
            if !visible && !selected {
                continue;
            }
            let (alpha, scale, dy) = if visible {
                t.look_at(self.playhead)
            } else {
                (0.0, 1.0, 0.0)
            };
            let (sx, sy) = t.shake_at(self.playhead);
            // Keyframes (same curves as the export).
            let (kx, ky, ks, ko) = t.anim.at(self.playhead - t.start, t.pos);
            let center = pos2(
                img.left() + (kx * w as f32 + sx * h as f32) * k,
                img.top() + (ky + dy + sy) * h as f32 * k,
            );
            let r = Rect::from_center_size(center, tex.size * k * scale * ks);
            painter.image(
                tex.texture.id(),
                r,
                Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)),
                Color32::WHITE.gamma_multiply(alpha * ko),
            );
            let full = Rect::from_center_size(
                pos2(
                    img.left() + kx * w as f32 * k,
                    img.top() + ky * h as f32 * k,
                ),
                tex.size * k * ks,
            );
            if selected {
                painter.rect_stroke(
                    full.expand(2.0),
                    2.0,
                    egui::Stroke::new(
                        1.0,
                        Color32::from_white_alpha(if visible { 160 } else { 70 }),
                    ),
                    egui::StrokeKind::Outside,
                );
            }
            if visible || selected {
                hits.push((t.id, full));
            }
        }
        hits
    }

    /// The bar that fills up as the video plays, over everything (as in the export).
    fn paint_progress_bar(&self, painter: &egui::Painter, img: Rect) {
        let b = &self.project.progress;
        let total = self.project.duration();
        if !b.on || total <= 0.0 {
            return;
        }
        let (_, h, _) = output_format(&self.project);
        let (y, high) = b.band(h);
        let k = img.height() / h as f32;
        let strip = Rect::from_min_size(
            pos2(img.left(), img.top() + y as f32 * k),
            vec2(img.width(), high as f32 * k),
        );
        let mut done = strip;
        done.set_width(img.width() * (self.playhead / total).clamp(0.0, 1.0) as f32);
        painter.rect_filled(strip, 0.0, super::subtitles_panel::color32(b.track));
        painter.rect_filled(done, 0.0, super::subtitles_panel::color32(b.color));
        // The opening and closing cover it too.
        if let Some((c, amount)) = self.project.edge_cover(self.playhead) {
            let [r, g, bl] = c.rgb();
            let cover = Color32::from_rgba_unmultiplied(r, g, bl, (amount * 255.0) as u8);
            painter.rect_filled(strip, 0.0, cover);
        }
    }

    /// Draws the PiPs showing at the playhead; returns their rectangles.
    fn paint_pips(&self, painter: &egui::Painter, img: Rect) -> Vec<(u64, Rect)> {
        let (w, h, _) = output_format(&self.project);
        let k = img.width() / w as f32;
        let mut hits = Vec::new();
        for p in &self.project.pips {
            if !p.visible_at(self.playhead) {
                continue;
            }
            // Keyframes (same curves as the export).
            let (kx, ky, ks, ko) = p.anim.at(self.playhead - p.start, p.center());
            let (bw, bh) = p.box_size(w, h);
            let r = Rect::from_center_size(
                pos2(
                    img.left() + kx * w as f32 * k,
                    img.top() + ky * h as f32 * k,
                ),
                vec2(bw as f32 * k * ks, bh as f32 * k * ks),
            );
            if let Some(tex) = self
                .pip_players
                .get(&p.id())
                .and_then(|pl| pl.texture.as_ref())
            {
                painter.image(
                    tex.id(),
                    r,
                    Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)),
                    Color32::WHITE.gamma_multiply(ko),
                );
            }
            if self.selected_pip == Some(p.id()) && !self.playing {
                painter.rect_stroke(
                    r.expand(2.0),
                    2.0,
                    egui::Stroke::new(1.0, Color32::from_white_alpha(170)),
                    egui::StrokeKind::Outside,
                );
            }
            hits.push((p.id(), r));
        }
        hits
    }

    /// Clicking a PiP selects it (Clip tab); dragging moves it.
    fn pip_interaction(&mut self, resp: &egui::Response, img: Rect, hits: &[(u64, Rect)]) {
        let hit = |p: Option<egui::Pos2>| {
            p.and_then(|p| {
                hits.iter()
                    .rev()
                    .find(|(_, r)| r.contains(p))
                    .map(|(id, _)| *id)
            })
        };
        let press = resp.interact_pointer_pos();
        if resp.clicked() {
            self.selected_pip = hit(press);
            if self.selected_pip.is_some() {
                self.inspector_tab = crate::app::InspectorTab::Clip;
            }
        }
        if resp.drag_started()
            && let Some(id) = hit(press)
        {
            self.pip_drag = Some(id);
            self.selected_pip = Some(id);
            self.inspector_tab = crate::app::InspectorTab::Clip;
        }
        if resp.hovered() && hit(resp.hover_pos()).is_some() && self.pip_drag.is_none() {
            resp.ctx.set_cursor_icon(egui::CursorIcon::Move);
        }
        if let Some(id) = self.pip_drag {
            if resp.dragged()
                && let Some(i) = self.project.pip_index(id)
            {
                let d = resp.drag_delta();
                let playhead = self.playhead;
                let p = &mut self.project.pips[i];
                // A frame-filling PiP stays put (it is selected, not moved).
                if !p.fill {
                    let (dx, dy) = (d.x / img.width(), d.y / img.height());
                    move_point(&mut p.pos, &mut p.anim, playhead - p.start, dx, dy);
                    resp.ctx.set_cursor_icon(egui::CursorIcon::Grabbing);
                }
            }
            if !resp.dragged() {
                self.pip_drag = None;
            }
        }
    }

    /// Clicking a title selects it; dragging it moves it around the frame.
    fn title_interaction(&mut self, resp: &egui::Response, img: Rect, hits: &[(u64, Rect)]) {
        let hit = |p: Option<egui::Pos2>| {
            p.and_then(|p| {
                hits.iter()
                    .rev()
                    .find(|(_, r)| r.contains(p))
                    .map(|(id, _)| *id)
            })
        };
        let press = resp.interact_pointer_pos();
        if resp.clicked() {
            self.selected_title = hit(press);
            if self.selected_title.is_some() {
                self.inspector_tab = crate::app::InspectorTab::Text;
            }
        }
        if resp.drag_started()
            && let Some(id) = hit(press)
        {
            self.title_drag = Some(id);
            self.selected_title = Some(id);
            self.inspector_tab = crate::app::InspectorTab::Text;
        }
        if resp.hovered() && hit(resp.hover_pos()).is_some() && self.title_drag.is_none() {
            resp.ctx.set_cursor_icon(egui::CursorIcon::Move);
        }
        if let Some(id) = self.title_drag {
            if resp.dragged()
                && let Some(i) = self.project.title_index(id)
            {
                let d = resp.drag_delta();
                let playhead = self.playhead;
                let t = &mut self.project.titles[i];
                let (dx, dy) = (d.x / img.width(), d.y / img.height());
                move_point(&mut t.pos, &mut t.anim, playhead - t.start, dx, dy);
                resp.ctx.set_cursor_icon(egui::CursorIcon::Grabbing);
            }
            if !resp.dragged() {
                self.title_drag = None;
            }
        }
    }

    /// Dragging the subtitles moves them up or down (the height setting).
    fn caption_interaction(&mut self, resp: &egui::Response, img: Rect, band: Option<Rect>) {
        let on_band =
            |p: Option<egui::Pos2>| p.is_some_and(|p| band.is_some_and(|b| b.contains(p)));
        if resp.drag_started() && on_band(resp.interact_pointer_pos()) {
            self.caption_drag = true;
        }
        if !self.caption_drag {
            if resp.hovered() && on_band(resp.hover_pos()) {
                resp.ctx.set_cursor_icon(egui::CursorIcon::ResizeVertical);
            }
            return;
        }
        if !resp.dragged() {
            self.caption_drag = false;
            return;
        }
        let dy = resp.drag_delta().y / img.height();
        if dy != 0.0 {
            let style = &mut self.project.caption_style;
            style.set_center(style.center() + dy);
            self.project.touch();
        }
        resp.ctx.set_cursor_icon(egui::CursorIcon::ResizeVertical);
    }

    /// Dragging the preview moves the visible part of a cropped clip.
    fn drag_framing(&mut self, resp: &egui::Response, img: Rect) {
        if !is_cropped(self.project.format, self.project.fill) {
            return;
        }
        let Some((idx, _)) = self
            .project
            .locate(self.playhead.min(self.project.duration() - 1e-3))
        else {
            return;
        };
        if resp.hovered() {
            resp.ctx.set_cursor_icon(if resp.dragged() {
                egui::CursorIcon::Grabbing
            } else {
                egui::CursorIcon::Grab
            });
        }
        if !resp.dragged() {
            return;
        }
        let (w, h, _) = output_format(&self.project);
        let c = &mut self.project.clips[idx];
        let (cw, ch) = c.display_size();
        let s = (w as f32 / cw as f32).max(h as f32 / ch as f32);
        // How far (in output pixels) the clip overflows the frame on each axis.
        let (ox, oy) = (cw as f32 * s - w as f32, ch as f32 * s - h as f32);
        let d = resp.drag_delta();
        let px_per_point = w as f32 / img.width();
        let mut changed = false;
        // Dragging right reveals more of the left side, so framing moves left.
        if ox > 1.0 && d.x != 0.0 {
            c.framing.0 = (c.framing.0 - 2.0 * d.x * px_per_point / ox).clamp(-1.0, 1.0);
            changed = true;
        }
        if oy > 1.0 && d.y != 0.0 {
            c.framing.1 = (c.framing.1 - 2.0 * d.y * px_per_point / oy).clamp(-1.0, 1.0);
            changed = true;
        }
        if changed {
            self.project.touch();
        }
    }
}
