use eframe::egui::{self, Align, Color32, Layout, Rect, RichText, Sense, Vec2, pos2, vec2};

use super::ACCENT;
use crate::app::EditorApp;
use crate::file_actions::PendingAction;
use crate::i18n::l;
use crate::media::export::output_format;
use crate::media::framing::{Fill, OutputFormat, is_cropped};
use crate::util::{fmt_time, shortcut};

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
        egui::Panel::top("top_bar").show(ui, |ui| {
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                ui.label(RichText::new("Editify").strong().size(16.0));
                ui.separator();
                ui.menu_button(l("Proje", "Project"), |ui| {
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
                if ui
                    .add_enabled(self.history.can_undo(), super::icons::IconButton::new(super::icons::Icon::Undo))
                    .on_hover_text(t!("Geri al ({})", "Undo ({})", shortcut("Z", false)))
                    .clicked()
                {
                    self.undo();
                }
                if ui
                    .add_enabled(self.history.can_redo(), super::icons::IconButton::new(super::icons::Icon::Redo))
                    .on_hover_text(t!("Yinele ({})", "Redo ({})", shortcut("Z", true)))
                    .clicked()
                {
                    self.redo();
                }
                ui.separator();
                ui.toggle_value(&mut self.media_panel, l("▤ Medya", "▤ Media"))
                    .on_hover_text(l(
                        "Proje medyası ve kütüphane panelini aç / kapat",
                        "Show / hide the project media and library panel",
                    ));
                let enabled = self.ffmpeg_ok;
                if ui
                    .add_enabled(enabled, egui::Button::new(l("+ Medya Ekle", "+ Add Media")))
                    .on_hover_text(l(
                        "Dosyaları proje medyasına ekler (birden çok seçilebilir)",
                        "Adds files to the project media (select as many as you like)",
                    ))
                    .clicked()
                {
                    self.open_dialog();
                }
                let can_export = enabled && !self.project.clips.is_empty();
                if ui
                    .add_enabled(can_export, egui::Button::new(l("Dışa Aktar", "Export")))
                    .clicked()
                {
                    self.start_export();
                }
                ui.separator();
                let before = (self.project.format, self.project.fill);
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
                if self.project.format != OutputFormat::Original {
                    for f in [Fill::Crop, Fill::Blur] {
                        ui.selectable_value(&mut self.project.fill, f, f.label());
                    }
                }
                if (self.project.format, self.project.fill) != before {
                    self.project.touch();
                }
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if let Some(r) = self.update_available.clone() {
                        ui.menu_button(
                            RichText::new(t!("Yeni sürüm: {}", "New version: {}", r.version))
                                .color(ui.visuals().selection.bg_fill),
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
            ui.add_space(4.0);
        });
    }

    pub(crate) fn preview(&mut self, ui: &mut egui::Ui) {
        egui::CentralPanel::default().show(ui, |ui| {
            let transport_h = 34.0;
            let avail = ui.available_size();
            let (rect, resp) = ui.allocate_exact_size(
                vec2(avail.x, (avail.y - transport_h).max(80.0)),
                Sense::click_and_drag(),
            );
            let mut shown = None;
            let mut pip_hits = Vec::new();
            let painter = ui.painter_at(rect);
            painter.rect_filled(rect, 4.0, Color32::BLACK);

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
                    if let Some(o) = &self.caption_overlay {
                        let band = Rect::from_min_size(
                            pos2(img.left(), img.top() + o.top * img.height()),
                            vec2(img.width(), o.height * img.height()),
                        );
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
                        l("Medyadan bir dosyayı timeline'a sürükleyin ya da çift tıklayın\n(\"+ Medya Ekle\" ile ya da sürükleyip bırakarak dosya ekleyin)", "Drag a file from the media panel to the timeline or double-click it\n(add files with \"+ Add Media\" or by dropping them on the window)"),
                        egui::FontId::proportional(15.0),
                        ui.visuals().weak_text_color(),
                    );
                }
            }

            if let Some(img) = shown {
                let hits = self.paint_titles(&painter, img);
                let on_title = |p: Option<egui::Pos2>| {
                    p.is_some_and(|p| hits.iter().any(|(_, r)| r.contains(p)))
                };
                let press = resp.interact_pointer_pos();
                self.title_interaction(&resp, img, &hits);
                // Texts are on top; a press elsewhere may hit a PiP.
                if self.title_drag.is_none() && !on_title(press) {
                    self.pip_interaction(&resp, img, &pip_hits);
                }
                if self.title_drag.is_none() && self.pip_drag.is_none() {
                    self.drag_framing(&resp, img);
                }
            }
            self.transport(ui);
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
            // Keyframes (same curves as the export).
            let (kx, ky, ks, ko) = t.anim.at(self.playhead - t.start, t.pos);
            let center = pos2(
                img.left() + kx * w as f32 * k,
                img.top() + (ky + dy) * h as f32 * k,
            );
            let r = Rect::from_center_size(center, tex.size * k * scale * ks);
            painter.image(
                tex.texture.id(),
                r,
                Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)),
                Color32::WHITE.gamma_multiply(alpha * ko),
            );
            let full = Rect::from_center_size(
                pos2(center.x, img.top() + ky * h as f32 * k),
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
            let (kx, ky, ks, ko) = p.anim.at(self.playhead - p.start, p.pos);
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
                let (dx, dy) = (d.x / img.width(), d.y / img.height());
                move_point(&mut p.pos, &mut p.anim, playhead - p.start, dx, dy);
                resp.ctx.set_cursor_icon(egui::CursorIcon::Grabbing);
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

    fn transport(&mut self, ui: &mut egui::Ui) {
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            let has_clips = !self.project.clips.is_empty();
            let play_icon = if self.playing { super::icons::Icon::Pause } else { super::icons::Icon::Play };
            if ui
                .add_enabled(
                    has_clips,
                    super::icons::IconButton::new(play_icon).min_size(Vec2::new(36.0, 0.0)),
                )
                .on_hover_text(l("Oynat / Duraklat (Space)", "Play / Pause (Space)"))
                .clicked()
            {
                self.toggle_play();
            }
            let recording = self.recorder.is_some();
            let rec = super::icons::IconButton::new(if recording { super::icons::Icon::Stop } else { super::icons::Icon::Record })
                .color(super::voiceover_panel::RECORD_RED);
            if ui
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
            if ui
                .add_enabled(has_clips, super::icons::IconButton::new(super::icons::Icon::ToStart))
                .on_hover_text(l("Başa dön (Home)", "Go to start (Home)"))
                .clicked()
            {
                self.seek(0.0);
            }

            let dur = self.project.duration();
            ui.label(
                RichText::new(format!("{} / {}", fmt_time(self.playhead), fmt_time(dur)))
                    .monospace(),
            );

            let mut t = self.playhead;
            ui.spacing_mut().slider_width = ui.available_width() - 8.0;
            let resp = ui.add_enabled(
                has_clips,
                egui::Slider::new(&mut t, 0.0..=dur.max(0.001)).show_value(false),
            );
            if resp.changed() {
                self.seek(t);
            }
        });
    }
}
