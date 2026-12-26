//! Inspector tab for text and image overlays (logos, watermarks).

use crate::ui::theme::Bold;
use eframe::egui::{self, RichText};

use super::subtitles_panel::{color_row, color32};
use crate::app::EditorApp;
use crate::i18n::l;
use crate::titles::{Animation, COLORS, MIN_LEN, Title};
use crate::util::fmt_time;

impl EditorApp {
    pub(crate) fn titles_panel(&mut self, ui: &mut egui::Ui) {
        let weak = ui.visuals().weak_text_color();
        let has_clips = !self.project.clips.is_empty();
        let dur = self.project.duration();
        let start = self.playhead.min((dur - MIN_LEN).max(0.0));
        ui.horizontal(|ui| {
            if ui
                .add_enabled(has_clips, egui::Button::new(l("+ Yazı", "+ Text")))
                .on_hover_text(l(
                    "Playhead'den başlayan 3 saniyelik bir yazı ekler",
                    "Adds a 3-second text starting at the playhead",
                ))
                .clicked()
            {
                let id = self.project.add_title(Title {
                    start,
                    end: (start + 3.0).min(dur.max(start + MIN_LEN)),
                    ..Title::default()
                });
                self.selected_title = Some(id);
            }
            if ui
                .add_enabled(has_clips, egui::Button::new(l("+ Logo / resim", "+ Logo / image")))
                .on_hover_text(l(
                    "Videonun tamamı boyunca görünen bir logo ya da resim ekler (saydam PNG desteklenir)",
                    "Adds a logo or picture shown over the whole video (transparent PNGs work)",
                ))
                .clicked()
                && let Some(path) = rfd::FileDialog::new()
                    .add_filter(l("Resim", "Image"), crate::media::chroma::IMAGE_EXTS)
                    .pick_file()
            {
                self.add_image_overlay(path);
            }
        });
        self.template_gallery(ui, has_clips);
        self.sticker_gallery(ui, has_clips);
        self.progress_bar_ui(ui, has_clips);
        if self.project.titles.is_empty() {
            ui.add_space(6.0);
            ui.label(
                RichText::new(l(
                    "Videonun üzerine başlık, açıklama, logo ya da filigran ekleyin. \
                     Önizlemede sürükleyerek yerleştirebilirsiniz.",
                    "Put a title, caption, logo or watermark on the video. \
                     Drag it in the preview to place it.",
                ))
                .small()
                .color(weak),
            );
            return;
        }

        // ---- list ----
        ui.add_space(6.0);
        let mut order: Vec<usize> = (0..self.project.titles.len()).collect();
        order.sort_by(|&a, &b| {
            self.project.titles[a]
                .start
                .total_cmp(&self.project.titles[b].start)
        });
        let mut seek = None;
        for i in order {
            let t = &self.project.titles[i];
            let name = t.display_name();
            let name = if name.is_empty() {
                l("(boş)", "(empty)").to_string()
            } else {
                name
            };
            let icon = t.icon();
            let label = format!("{}  {icon}  {}", fmt_time(t.start), name);
            let selected = self.selected_title == Some(t.id);
            if ui.selectable_label(selected, label).clicked() {
                self.selected_title = Some(t.id);
                if !t.visible_at(self.playhead) {
                    seek = Some(t.start);
                }
            }
        }
        if let Some(t) = seek {
            self.seek(t);
        }

        let Some(i) = self
            .selected_title
            .and_then(|id| self.project.title_index(id))
        else {
            ui.add_space(6.0);
            ui.label(
                RichText::new(l(
                    "Düzenlemek için bir yazı seçin.",
                    "Select a text to edit it.",
                ))
                .small()
                .color(weak),
            );
            return;
        };
        ui.separator();

        // ---- editor ----
        let playhead = self.playhead;
        let mut delete = false;
        let mut replace_image = false;
        let t = &mut self.project.titles[i];
        let is_image = t.is_picture();
        let is_sticker = t.sticker.is_some();
        if is_sticker {
            ui.label(RichText::new(t.display_name()).bold());
        } else if let Some(p) = &t.image {
            ui.horizontal(|ui| {
                ui.label(RichText::new(t.display_name()).bold());
                if ui.small_button(l("Değiştir…", "Change…")).clicked() {
                    replace_image = true;
                }
            });
            if !p.is_file() {
                ui.label(
                    RichText::new(l("Dosya bulunamadı", "File not found")).color(super::ACCENT),
                );
            }
        } else {
            ui.add(
                egui::TextEdit::multiline(&mut t.text)
                    .desired_rows(2)
                    .desired_width(f32::INFINITY)
                    .hint_text(l(
                        "Yazı (Enter ile yeni satır)",
                        "Text (Enter for a new line)",
                    )),
            );
        }
        ui.add_space(4.0);
        egui::Grid::new("title_time")
            .num_columns(3)
            .spacing([8.0, 6.0])
            .show(ui, |ui| {
                ui.label(l("Başlangıç", "Start"));
                let max_start = (t.end - MIN_LEN).max(0.0);
                ui.add(
                    egui::DragValue::new(&mut t.start)
                        .range(0.0..=max_start)
                        .speed(0.05)
                        .max_decimals(2)
                        .suffix(l(" sn", " s")),
                );
                if ui
                    .small_button("⇤ Playhead")
                    .on_hover_text(l(
                        "Yazıyı playhead'den başlat (süresi korunur)",
                        "Start the text at the playhead (keeps its length)",
                    ))
                    .clicked()
                {
                    let len = t.len();
                    t.start = playhead;
                    t.end = playhead + len;
                }
                ui.end_row();
                ui.label(l("Bitiş", "End"));
                ui.add(
                    egui::DragValue::new(&mut t.end)
                        .range(t.start + MIN_LEN..=dur.max(t.start + MIN_LEN))
                        .speed(0.05)
                        .max_decimals(2)
                        .suffix(l(" sn", " s")),
                );
                if ui
                    .small_button("⇥ Playhead")
                    .on_hover_text(l(
                        "Yazıyı playhead'de bitir",
                        "End the text at the playhead",
                    ))
                    .clicked()
                    && playhead > t.start + MIN_LEN
                {
                    t.end = playhead;
                }
                ui.end_row();
            });

        ui.add_space(6.0);
        ui.horizontal(|ui| {
            // Text: font size by frame height; image: width by frame width.
            let (label, range) = if is_image {
                (l("Genişlik", "Width"), 3.0..=100.0)
            } else {
                (l("Boyut", "Size"), 3.0..=20.0)
            };
            ui.label(label);
            let mut pct = t.size * 100.0;
            if ui
                .add(
                    egui::Slider::new(&mut pct, range)
                        .max_decimals(1)
                        .suffix("%"),
                )
                .changed()
            {
                t.size = pct / 100.0;
            }
        });
        ui.horizontal(|ui| {
            ui.label(l("Opaklık", "Opacity"));
            let mut pct = t.opacity * 100.0;
            if ui
                .add(
                    egui::Slider::new(&mut pct, 5.0..=100.0)
                        .max_decimals(0)
                        .suffix("%"),
                )
                .on_hover_text(l("Filigran için düşürün", "Lower it for a watermark"))
                .changed()
            {
                t.opacity = pct / 100.0;
            }
        });
        if is_sticker {
            ui.horizontal(|ui| {
                ui.label(l("Döndür", "Turn"));
                ui.add(
                    egui::Slider::new(&mut t.turn, -180.0..=180.0)
                        .max_decimals(0)
                        .suffix("°"),
                );
            });
            ui.checkbox(&mut t.flip, l("Aynala", "Mirror"));
            color_row(ui, l("Renk", "Colour"), &mut t.color);
            color_row(ui, l("Kenarlık", "Outline"), &mut t.outline);
        }
        if !is_image {
            ui.horizontal_wrapped(|ui| {
                for (name, col) in COLORS {
                    let selected = t.color == col;
                    let button =
                        egui::Button::new(RichText::new("  ").background_color(color32(col)))
                            .stroke(super::theme::swatch_stroke(ui.visuals(), selected));
                    if ui
                        .add(button)
                        .on_hover_text(crate::i18n::color_name(name))
                        .clicked()
                    {
                        t.color = col;
                    }
                }
            });
            color_row(ui, l("Yazı rengi", "Text colour"), &mut t.color);
            ui.checkbox(&mut t.boxed, l("Arka plan kutusu", "Background box"));
            if t.boxed {
                color_row(ui, l("Kutu rengi", "Box colour"), &mut t.box_color);
            } else {
                color_row(ui, l("Kenarlık", "Outline"), &mut t.outline);
                ui.checkbox(&mut t.shadow, l("Gölge", "Shadow"));
            }
            color_row(ui, l("Vurgu rengi", "Highlight colour"), &mut t.highlight);
            ui.label(
                RichText::new(l(
                    "Bir kelimeyi *yıldız* içine alınca bu renkte görünür.",
                    "Put a word between *asterisks* to show it in this colour.",
                ))
                .small()
                .color(weak),
            );
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                ui.label(l("Yazı tipi", "Font"));
                egui::ComboBox::from_id_salt("title_font")
                    .selected_text(t.font.label())
                    .width(170.0)
                    .show_ui(ui, |ui| {
                        for f in crate::fonts::FontChoice::ALL {
                            ui.selectable_value(&mut t.font, f, f.label());
                        }
                    });
            });
            ui.horizontal(|ui| {
                ui.label(l("Hizalama", "Align"));
                for (a, label) in [
                    (crate::titles::Align::Left, l("Sol", "Left")),
                    (crate::titles::Align::Center, l("Orta", "Centre")),
                    (crate::titles::Align::Right, l("Sağ", "Right")),
                ] {
                    ui.selectable_value(&mut t.align, a, label);
                }
            });
            ui.add_enabled(
                t.font.suits_uppercase(),
                egui::Checkbox::new(&mut t.uppercase, l("BÜYÜK HARF", "UPPERCASE")),
            );
        }

        ui.add_space(6.0);
        ui.horizontal(|ui| {
            ui.label(l("Konum", "Position"));
            for (label, y) in [
                (l("Üst", "Top"), 0.18),
                (l("Orta", "Middle"), 0.5),
                (l("Alt", "Bottom"), 0.8),
            ] {
                if ui.small_button(label).clicked() {
                    t.pos = (0.5, y);
                }
            }
        });
        if is_image {
            // Logos usually sit in a corner.
            ui.horizontal(|ui| {
                ui.label(l("Köşe", "Corner"));
                for (label, pos) in [
                    ("↖", (0.14, 0.12)),
                    ("↗", (0.86, 0.12)),
                    ("↙", (0.14, 0.88)),
                    ("↘", (0.86, 0.88)),
                ] {
                    if ui.small_button(label).clicked() {
                        t.pos = pos;
                    }
                }
            });
        }
        ui.label(
            RichText::new(l(
                "İnce ayar için önizlemede sürükleyin.",
                "Drag it in the preview to fine-tune it.",
            ))
            .small()
            .color(weak),
        );

        ui.add_space(6.0);
        ui.horizontal(|ui| {
            ui.label(l("Animasyon", "Animation"));
            egui::ComboBox::from_id_salt("title_anim")
                .selected_text(t.animation.label())
                .show_ui(ui, |ui| {
                    // Letters or words one by one are only for text.
                    let fits = |a: &Animation| {
                        !is_image || !matches!(a, Animation::Typewriter | Animation::Words)
                    };
                    for a in Animation::ALL.into_iter().filter(fits) {
                        ui.selectable_value(&mut t.animation, a, a.label());
                    }
                });
        });

        ui.add_space(6.0);
        let at = (playhead >= t.start && playhead < t.end).then_some(playhead - t.start);
        let pos = t.pos;
        super::keyframe_ui::anim_rows(ui, &mut t.anim, pos, at);

        ui.add_space(10.0);
        if ui.button(l("🗑 Sil", "🗑 Delete")).clicked() {
            delete = true;
        }
        if replace_image
            && let Some(path) = rfd::FileDialog::new()
                .add_filter(l("Resim", "Image"), crate::media::chroma::IMAGE_EXTS)
                .pick_file()
        {
            self.project.titles[i].image = Some(path);
        }
        if delete {
            self.project.titles.remove(i);
            self.selected_title = None;
        }
    }

    /// Ready-made text styles, shown as rendered previews; a click adds one
    /// at the playhead.
    fn template_gallery(&mut self, ui: &mut egui::Ui, enabled: bool) {
        let list = crate::titles::templates();
        // Previews follow the interface language (their sample text does).
        let en = crate::i18n::en();
        if self
            .template_previews
            .as_ref()
            .is_none_or(|(lang, _)| *lang != en)
        {
            let textures = list
                .iter()
                .enumerate()
                .map(|(i, (_, _, t))| {
                    let band = t.render(640, 360);
                    let img = egui::ColorImage::from_rgba_unmultiplied(
                        [band.width as usize, band.height as usize],
                        &band.rgba,
                    );
                    ui.ctx()
                        .load_texture(format!("template{i}"), img, egui::TextureOptions::LINEAR)
                })
                .collect();
            self.template_previews = Some((en, textures));
        }
        let mut add = None;
        egui::CollapsingHeader::new(l("Şablonlar", "Templates"))
            .default_open(true)
            .show(ui, |ui| {
                let previews = &self.template_previews.as_ref().expect("made above").1;
                let names = list.iter().map(|(name, ..)| *name);
                add = template_cards(ui, names.zip(previews), enabled);
            });
        if let Some(i) = add {
            let (_, len, mut t) = list.into_iter().nth(i).expect("index from the list");
            let dur = self.project.duration();
            let start = self.playhead.min((dur - MIN_LEN).max(0.0));
            t.start = start;
            t.end = (start + len).min(dur.max(start + MIN_LEN));
            let id = self.project.add_title(t);
            self.selected_title = Some(id);
        }
    }

    /// The ready-made stickers; a click adds one at the playhead.
    fn sticker_gallery(&mut self, ui: &mut egui::Ui, enabled: bool) {
        use crate::stickers::Sticker;
        let mut add = None;
        egui::CollapsingHeader::new(l("Çıkartmalar", "Stickers")).show(ui, |ui| {
            if self.sticker_previews.is_empty() {
                self.sticker_previews = Sticker::ALL
                    .iter()
                    .map(|s| {
                        let band = s.render(72.0, 0.0, false, s.color(), [255; 4]);
                        let img = egui::ColorImage::from_rgba_unmultiplied(
                            [band.width as usize, band.height as usize],
                            &band.rgba,
                        );
                        let name = format!("sticker{s:?}");
                        ui.ctx()
                            .load_texture(name, img, egui::TextureOptions::LINEAR)
                    })
                    .collect();
            }
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = egui::vec2(4.0, 4.0);
                for (s, tex) in Sticker::ALL.into_iter().zip(&self.sticker_previews) {
                    let (rect, resp) =
                        ui.allocate_exact_size(egui::vec2(40.0, 40.0), egui::Sense::click());
                    let gray = if resp.hovered() && enabled { 70 } else { 40 };
                    ui.painter()
                        .rect_filled(rect, 4.0, egui::Color32::from_gray(gray));
                    let t = tex.size_vec2();
                    let r = egui::Rect::from_center_size(rect.center(), t * (34.0 / t.x.max(t.y)));
                    ui.painter().image(
                        tex.id(),
                        r,
                        egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)),
                        egui::Color32::WHITE,
                    );
                    resp.widget_info(|| {
                        egui::WidgetInfo::labeled(egui::Role::Button, enabled, s.label())
                    });
                    if resp.on_hover_text(s.label()).clicked() && enabled {
                        add = Some(s);
                    }
                }
            });
        });
        if let Some(s) = add {
            let dur = self.project.duration();
            let start = self.playhead.min((dur - MIN_LEN).max(0.0));
            let id = self.project.add_title(Title {
                start,
                end: (start + 3.0).min(dur.max(start + MIN_LEN)),
                ..Title::sticker(s, self.is_portrait())
            });
            self.selected_title = Some(id);
        }
    }

    /// Whether the finished video is taller than wide.
    pub(crate) fn is_portrait(&self) -> bool {
        let (w, h, _) = crate::media::export::output_format(&self.project);
        h > w
    }

    fn progress_bar_ui(&mut self, ui: &mut egui::Ui, enabled: bool) {
        use crate::progress_bar::ProgressBar;
        egui::CollapsingHeader::new(l("İlerleme çubuğu", "Progress bar")).show(ui, |ui| {
            let b = &mut self.project.progress;
            ui.add_enabled(
                enabled,
                egui::Checkbox::new(&mut b.on, l("Videoda göster", "Show on the video")),
            )
            .on_hover_text(l(
                "Video oynadıkça dolan ince bir çubuk",
                "A thin bar that fills up as the video plays",
            ));
            if !b.on {
                return;
            }
            ui.horizontal(|ui| {
                ui.selectable_value(&mut b.top, false, l("Altta", "Bottom"));
                ui.selectable_value(&mut b.top, true, l("Üstte", "Top"));
            });
            ui.horizontal(|ui| {
                ui.label(l("Kalınlık", "Thickness"));
                let mut pct = b.height * 100.0;
                let range = ProgressBar::MIN_HEIGHT * 100.0..=ProgressBar::MAX_HEIGHT * 100.0;
                if ui
                    .add(
                        egui::Slider::new(&mut pct, range)
                            .max_decimals(1)
                            .suffix("%"),
                    )
                    .changed()
                {
                    b.height = pct / 100.0;
                }
            });
            color_row(ui, l("Renk", "Colour"), &mut b.color);
            color_row(ui, l("Zemin", "Background"), &mut b.track);
        });
    }

    /// Adds a logo/picture over the whole video, selected for editing.
    pub(crate) fn add_image_overlay(&mut self, path: std::path::PathBuf) {
        let dur = self.project.duration().max(crate::titles::MIN_LEN);
        let id = self.project.add_title(Title::image(path, 0.0, dur));
        self.selected_title = Some(id);
        self.inspector_tab = crate::app::InspectorTab::Text;
    }
}

/// Cards with a preview picture and a name, two per row. Returns the clicked one.
pub(super) fn template_cards<'a>(
    ui: &mut egui::Ui,
    cards: impl Iterator<Item = (&'static str, &'a egui::TextureHandle)>,
    enabled: bool,
) -> Option<usize> {
    let mut clicked = None;
    // Two cards per row, as wide as the (indented) panel allows.
    let w = ((ui.available_width() - 6.0) / 2.0)
        .floor()
        .clamp(80.0, 116.0);
    let size = egui::vec2(w, 58.0);
    egui::Grid::new("templates")
        .num_columns(2)
        .spacing([6.0, 6.0])
        .show(ui, |ui| {
            for (i, (name, tex)) in cards.enumerate() {
                let (rect, resp) = ui.allocate_exact_size(size, egui::Sense::click());
                let hovered = resp.hovered() && enabled;
                ui.painter().rect_filled(
                    rect,
                    4.0,
                    if hovered {
                        egui::Color32::from_gray(70)
                    } else {
                        egui::Color32::from_gray(40)
                    },
                );
                // The preview, fitted inside the tile.
                let t = tex.size_vec2();
                let k = ((size.x - 10.0) / t.x).min((size.y - 18.0) / t.y).min(1.0);
                let r = egui::Rect::from_center_size(rect.center() - egui::vec2(0.0, 6.0), t * k);
                ui.painter().image(
                    tex.id(),
                    r,
                    egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)),
                    egui::Color32::WHITE,
                );
                ui.painter().text(
                    rect.center_bottom() - egui::vec2(0.0, 3.0),
                    egui::Align2::CENTER_BOTTOM,
                    name,
                    egui::FontId::proportional(10.0),
                    egui::Color32::from_gray(200),
                );
                if enabled && resp.on_hover_text(name).clicked() {
                    clicked = Some(i);
                }
                if i % 2 == 1 {
                    ui.end_row();
                }
            }
        });
    clicked
}
