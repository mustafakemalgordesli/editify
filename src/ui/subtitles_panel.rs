use crate::ui::theme::Bold;
use eframe::egui::{self, Color32, RichText};

use crate::app::EditorApp;
use crate::i18n::l;
use crate::subtitles::style::{Mode, PRESETS, Position, Rgba};
use crate::subtitles::{CaptionJob, Language, model};
use crate::util::fmt_time;

pub(super) fn color32(c: Rgba) -> Color32 {
    Color32::from_rgba_unmultiplied(c[0], c[1], c[2], c[3])
}

pub(super) fn color_row(ui: &mut egui::Ui, label: &str, value: &mut Rgba) -> bool {
    ui.horizontal(|ui| {
        ui.label(label);
        let mut c = color32(*value);
        let changed = ui.color_edit_button_srgba(&mut c).changed();
        if changed {
            *value = c.to_srgba_unmultiplied();
        }
        changed
    })
    .inner
}

impl EditorApp {
    /// Ready-made subtitle looks as rendered cards; a click applies one.
    fn caption_template_gallery(&mut self, ui: &mut egui::Ui) {
        let list = crate::subtitles::style::templates();
        let en = crate::i18n::en();
        if self
            .caption_previews
            .as_ref()
            .is_none_or(|(lang, _)| *lang != en)
        {
            let textures = list
                .iter()
                .enumerate()
                .map(|(i, (_, look))| {
                    let band = crate::subtitles::render::sample(look);
                    let img = egui::ColorImage::from_rgba_unmultiplied(
                        [band.width as usize, band.height as usize],
                        &band.rgba,
                    );
                    ui.ctx().load_texture(
                        format!("caption_template{i}"),
                        img,
                        egui::TextureOptions::LINEAR,
                    )
                })
                .collect();
            self.caption_previews = Some((en, textures));
        }
        let mut pick = None;
        egui::CollapsingHeader::new(l("Hazır stiller", "Ready-made looks"))
            .default_open(true)
            .show(ui, |ui| {
                let previews = &self.caption_previews.as_ref().expect("made above").1;
                let names = list.iter().map(|(name, _)| *name);
                pick = super::titles_panel::template_cards(ui, names.zip(previews), true);
            });
        if let Some(i) = pick {
            self.project.caption_style.apply_look(&list[i].1);
        }
    }

    pub(crate) fn subtitles_panel(&mut self, ui: &mut egui::Ui) {
        self.caption_edit_seen = false;
        self.subtitles_panel_inner(ui);
        // The line being edited went out of view (another clip was selected,
        // the list was cleared…): keep what was typed.
        if !self.caption_edit_seen {
            self.commit_caption_edit();
        }
    }

    /// Applies the text typed into the caption edit box (if one is open) to
    /// its line and closes the box. Called when the box loses focus, and
    /// before anything reads the subtitles (saving, SRT, export).
    pub(crate) fn commit_caption_edit(&mut self) {
        self.caption_edit_focus = false;
        let Some((key, ci, text)) = self.caption_edit.take() else {
            return;
        };
        let cap = if key & SPEECH_EDIT != 0 {
            let id = key & !SPEECH_EDIT;
            self.project
                .voiceovers
                .iter_mut()
                .find(|v| v.id == id)
                .and_then(|v| v.captions.get_mut(ci))
        } else {
            match self.project.index_of(key) {
                Some(i) => self.project.clips[i].captions.get_mut(ci),
                None => None,
            }
        };
        if let Some(cap) = cap
            && cap.text() != text
        {
            cap.set_text(&text);
            self.project.touch();
        }
    }

    fn subtitles_panel_inner(&mut self, ui: &mut egui::Ui) {
        let weak = ui.visuals().weak_text_color();
        let ctx = ui.ctx().clone();

        // ---- generate ----
        ui.label(RichText::new(l("Otomatik altyazı", "Automatic subtitles")).bold());
        egui::ComboBox::from_label(l("Dil", "Language"))
            .selected_text(self.project.caption_style.language.label())
            .show_ui(ui, |ui| {
                for l in Language::ALL {
                    ui.selectable_value(&mut self.project.caption_style.language, l, l.label());
                }
            });

        let running = self.caption_run.is_some();
        // The speech can be in the video, or in separate speech tracks
        // (voiceovers and imported speech audio): pick it once for the project.
        egui::ComboBox::from_label(l("Kaynak", "Source"))
            .selected_text(self.caption_source.label())
            .show_ui(ui, |ui| {
                for s in crate::project::CaptionSource::ALL {
                    ui.selectable_value(&mut self.caption_source, s, s.label());
                }
            });
        let (clips, takes) = self.project.caption_sources(self.caption_source);
        let what = match (clips.len(), takes.len()) {
            (0, 0) => l(
                "Yazıya dökülecek ses yok. Konuşma ayrı bir ses dosyasındaysa onu \"Konuşma / anlatım\" olarak ekleyin.",
                "Nothing to transcribe. If the speech is in a separate audio file, add it as \"Speech / narration\".",
            )
            .to_string(),
            (c, 0) => t!(
                "{c} klibin kendi sesinden. Konuşma ayrı bir ses dosyasındaysa onu \"Konuşma / anlatım\" olarak ekleyin.",
                "From the sound of {c} clip(s). If the speech is in a separate audio file, add it as \"Speech / narration\"."
            ),
            (0, v) => t!(
                "{v} konuşma kaydından (videonun sesi kullanılmaz).",
                "From {v} speech track(s) (the video's sound isn't used)."
            ),
            (c, v) => t!(
                "{v} konuşma kaydından ve {c} klibin sesinden.",
                "From {v} speech track(s) and the sound of {c} clip(s)."
            ),
        };
        ui.label(RichText::new(what).small().color(weak));
        if ui
            .add_enabled(
                !running && !(clips.is_empty() && takes.is_empty()),
                egui::Button::new(RichText::new(l("Altyazı oluştur", "Create subtitles")).bold()),
            )
            .on_hover_text(l(
                "Tüm projeyi yazıya döker; seçilmeyen kaynağın eski altyazıları kaldırılır",
                "Transcribes the whole project; old subtitles from the source not picked are removed",
            ))
            .clicked()
        {
            self.start_project_captions(&ctx);
        }
        if ui
            .add_enabled(
                !running && !self.project.clips.is_empty(),
                egui::Button::new(l("SRT dosyası yükle…", "Load an SRT file…")),
            )
            .on_hover_text(l(
                "Hazır bir .srt ya da .vtt altyazıyı timeline'a yerleştirir (eskilerin yerine). Dosyayı pencereye sürükleyip bırakabilirsiniz de.",
                "Puts a ready-made .srt or .vtt file on the timeline (replacing the old subtitles). You can also drop the file on the window.",
            ))
            .clicked()
        {
            self.open_srt();
        }
        if !model::is_installed() && !running {
            ui.label(
                RichText::new(l("İlk kullanımda konuşma tanıma modeli bir kez indirilir (~550 MB), sonra internetsiz çalışır.", "On first use the speech recognition model is downloaded once (~550 MB); after that it works offline."))
                    .small()
                    .color(weak),
            );
        }
        if let Some(run) = &self.caption_run {
            if let Some((done, total)) = run.download {
                ui.label(RichText::new(l("Model indiriliyor…", "Downloading model…")).small());
                let p = done as f32 / total.max(1) as f32;
                ui.add(egui::ProgressBar::new(p).text(format!(
                    "{} / {} MB",
                    done >> 20,
                    total >> 20
                )));
            }
            for c in &self.project.clips {
                if let CaptionJob::Transcribing { progress } = c.caption_job {
                    ui.label(
                        RichText::new(t!("Yazıya dökülüyor: {}", "Transcribing: {}", c.name()))
                            .small(),
                    );
                    ui.add(egui::ProgressBar::new(progress).show_percentage());
                }
            }
            for v in &self.project.voiceovers {
                if let CaptionJob::Transcribing { progress } = v.caption_job {
                    let name = v
                        .path
                        .file_name()
                        .map(|n| n.to_string_lossy().into_owned())
                        .unwrap_or_default();
                    ui.label(
                        RichText::new(t!("Yazıya dökülüyor: {}", "Transcribing: {}", name)).small(),
                    );
                    ui.add(egui::ProgressBar::new(progress).show_percentage());
                }
            }
            if ui.button(l("İptal", "Cancel")).clicked() {
                self.cancel_captions();
            }
        }
        if let Some(i) = self.selected_index()
            && let CaptionJob::Failed(e) = &self.project.clips[i].caption_job
        {
            ui.label(RichText::new(e).small().color(super::ACCENT));
        }
        ui.separator();

        // ---- style ----
        ui.label(RichText::new(l("Stil", "Style")).bold());
        self.caption_template_gallery(ui);
        let style = &mut self.project.caption_style;
        ui.horizontal(|ui| {
            ui.label(l("Söylenen kelime", "Spoken word"));
            let label = |m: Mode| match m {
                Mode::Line => l("Aynı", "Same"),
                Mode::Highlight => l("Renkli", "Coloured"),
                Mode::Box => l("Kutulu", "Boxed"),
            };
            for m in Mode::ALL {
                ui.selectable_value(&mut style.mode, m, label(m))
                    .on_hover_text(match m {
                        Mode::Line => l("Satırın tamamı tek renk", "The whole line in one colour"),
                        Mode::Highlight => l(
                            "O an söylenen kelime vurgu renginde ve biraz büyük görünür",
                            "The word being spoken shows in the highlight colour, a little larger",
                        ),
                        Mode::Box => l(
                            "O an söylenen kelimenin arkasında vurgu renginde bir kutu olur",
                            "The word being spoken sits on a box in the highlight colour",
                        ),
                    });
            }
        });
        ui.horizontal(|ui| {
            ui.label(l("Aynı anda", "At once"));
            let label = |n: u8| match n {
                0 => l("Tüm satır", "Whole line").to_string(),
                1 => l("1 kelime", "1 word").to_string(),
                n => t!("{n} kelime", "{n} words"),
            };
            egui::ComboBox::from_id_salt("caption_words")
                .selected_text(label(style.words_shown))
                .show_ui(ui, |ui| {
                    for n in 0..=6 {
                        ui.selectable_value(&mut style.words_shown, n, label(n));
                    }
                })
                .response
                .on_hover_text(l(
                    "Ekranda aynı anda en çok kaç kelime görünsün",
                    "How many words show on screen at most",
                ));
        });
        ui.checkbox(
            &mut style.reveal,
            l(
                "Kelimeler söylendikçe yazılsın",
                "Show words as they're spoken",
            ),
        )
        .on_hover_text(l(
            "Satır kelime kelime belirir; kapalıyken satırın tamamı birden görünür",
            "The line appears word by word; when off, the whole line shows at once",
        ));
        if style.mode != Mode::Line {
            ui.horizontal_wrapped(|ui| {
                for (name, col) in PRESETS {
                    let selected = style.highlight == col;
                    let button =
                        egui::Button::new(RichText::new("  ").background_color(color32(col)))
                            .stroke(super::theme::swatch_stroke(ui.visuals(), selected));
                    if ui
                        .add(button)
                        .on_hover_text(crate::i18n::color_name(name))
                        .clicked()
                    {
                        style.highlight = col;
                    }
                }
            });
            color_row(
                ui,
                l("Vurgu rengi", "Highlight colour"),
                &mut style.highlight,
            );
        }
        color_row(ui, l("Yazı rengi", "Text colour"), &mut style.text);
        color_row(ui, l("Kenarlık", "Outline"), &mut style.outline);
        ui.horizontal(|ui| {
            let mut on = style.background[3] > 0;
            if ui
                .checkbox(&mut on, l("Arka plan kutusu", "Background box"))
                .changed()
            {
                style.background = if on { [0, 0, 0, 170] } else { [0, 0, 0, 0] };
            }
            if on {
                color_row(ui, "", &mut style.background);
            }
        });
        ui.horizontal(|ui| {
            ui.label(l("Boyut", "Size"));
            let mut pct = style.size * 100.0;
            if ui
                .add(
                    egui::Slider::new(&mut pct, 3.0..=10.0)
                        .suffix("%")
                        .max_decimals(1),
                )
                .changed()
            {
                style.size = pct / 100.0;
            }
        });
        ui.horizontal(|ui| {
            ui.label(l("Yazı tipi", "Font"));
            egui::ComboBox::from_id_salt("caption_font")
                .selected_text(style.font.label())
                .width(170.0)
                .show_ui(ui, |ui| {
                    for f in crate::fonts::FontChoice::ALL {
                        ui.selectable_value(&mut style.font, f, f.label());
                    }
                });
        });
        ui.horizontal(|ui| {
            ui.label(l("Konum", "Position"));
            for p in Position::ALL {
                if ui
                    .selectable_label(style.position == p && style.offset == 0.0, p.label())
                    .clicked()
                {
                    style.position = p;
                    style.offset = 0.0;
                }
            }
        });
        ui.horizontal(|ui| {
            ui.label(l("Yükseklik", "Height"));
            // Shown as "how far up from the bottom edge", like in other editors.
            let mut up = (1.0 - style.center()) * 100.0;
            if ui
                .add(
                    egui::Slider::new(&mut up, 3.0..=97.0)
                        .suffix("%")
                        .max_decimals(0),
                )
                .on_hover_text(l(
                    "Altyazının alttan yüksekliği. Önizlemede altyazıyı sürükleyerek de taşıyabilirsiniz.",
                    "How high the subtitles sit above the bottom. You can also drag them in the preview.",
                ))
                .changed()
            {
                style.set_center(1.0 - up / 100.0);
            }
        });
        ui.checkbox(&mut style.uppercase, l("BÜYÜK HARF", "UPPERCASE"));
        ui.separator();

        // ---- caption list ----
        // Speech-track lines first: they're the ones shown where both exist.
        let had_speech_lines = self.speech_lines(ui);
        let Some(idx) = self.selected_index() else {
            if !had_speech_lines {
                ui.label(
                    RichText::new(l(
                        "Satırları görmek için bir klip seçin.",
                        "Select a clip to see its lines.",
                    ))
                    .small()
                    .color(weak),
                );
            }
            return;
        };
        let clip_id = self.project.clips[idx].id;
        ui.horizontal(|ui| {
            let title = if had_speech_lines {
                l("Klip satırları", "Clip lines")
            } else {
                l("Satırlar", "Lines")
            };
            ui.label(RichText::new(title).bold());
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui
                    .small_button(l("SRT kaydet", "Save SRT"))
                    .on_hover_text(l(
                        "Tüm timeline'ın altyazısı",
                        "Subtitles for the whole timeline",
                    ))
                    .clicked()
                {
                    self.save_srt();
                }
                if !self.project.clips[idx].captions.is_empty()
                    && ui.small_button(l("Temizle", "Clear")).clicked()
                {
                    self.project.clips[idx].captions.clear();
                }
            });
        });
        if self.project.clips[idx].captions.is_empty() {
            ui.label(
                RichText::new(l("Bu klipte altyazı yok.", "This clip has no subtitles."))
                    .small()
                    .color(weak),
            );
            return;
        }

        let clip_start = self.project.clip_start(idx);
        let active = self
            .project
            .caption_at(self.playhead)
            .filter(|(ci, ..)| *ci == idx)
            .map(|(_, c, _)| c);
        let mut seek_to = None;
        let mut remove = None;
        let mut edit = self.edit_state();
        egui::ScrollArea::vertical()
            .auto_shrink([false, true])
            .show(ui, |ui| {
                let c = &mut self.project.clips[idx];
                let (in_s, out_s) = (c.in_s, c.out_s);
                let timing = c.clone();
                for (ci, cap) in c.captions.iter_mut().enumerate() {
                    if cap.end() <= in_s || cap.start() >= out_s {
                        continue; // trimmed away
                    }
                    let t = clip_start + timing.tau_at(cap.start().max(in_s));
                    ui.horizontal(|ui| {
                        let label = RichText::new(fmt_time(t)).monospace().small();
                        let label = if active == Some(ci) {
                            label.color(super::ACCENT)
                        } else {
                            label
                        };
                        if ui
                            .link(label)
                            .on_hover_text(l("Bu satıra git", "Go to this line"))
                            .clicked()
                        {
                            seek_to = Some(t + 0.01);
                        }
                        edit_line(ui, &mut edit, clip_id, ci, cap);
                        if ui
                            .add(super::icons::IconButton::new(super::icons::Icon::Close).small())
                            .on_hover_text(l("Satırı sil", "Delete line"))
                            .clicked()
                        {
                            remove = Some(ci);
                        }
                    });
                }
            });
        self.apply_edit_state(edit);
        if let Some(ci) = remove {
            self.project.clips[idx].captions.remove(ci);
            self.project.touch();
            self.caption_edit = None;
        }
        if let Some(t) = seek_to {
            self.seek(t);
        }
    }

    /// Lines from speech tracks (voiceovers, imported speech), editable like
    /// clip lines. Returns whether there were any.
    fn speech_lines(&mut self, ui: &mut egui::Ui) -> bool {
        if self
            .project
            .voiceovers
            .iter()
            .all(|v| v.captions.is_empty())
        {
            return false;
        }
        ui.horizontal(|ui| {
            ui.label(RichText::new(l("Konuşma kaydı satırları", "Speech track lines")).bold());
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui
                    .small_button(l("SRT kaydet", "Save SRT"))
                    .on_hover_text(l(
                        "Tüm timeline'ın altyazısı",
                        "Subtitles for the whole timeline",
                    ))
                    .clicked()
                {
                    self.save_srt();
                }
            });
        });
        let active = match self.project.caption_shown(self.playhead) {
            Some((crate::project::CaptionKey::Voiceover(vi, ci), ..)) => Some((vi, ci)),
            _ => None,
        };
        let mut seek_to = None;
        let mut remove = None;
        let mut edit = self.edit_state();
        egui::ScrollArea::vertical()
            .id_salt("speech_lines")
            .max_height(220.0)
            .auto_shrink([false, true])
            .show(ui, |ui| {
                for (vi, v) in self.project.voiceovers.iter_mut().enumerate() {
                    // Edit ids for takes are kept apart from clip ids.
                    let edit_id = SPEECH_EDIT | v.id;
                    let (start, a, b) = (v.start, v.offset, v.offset + v.duration);
                    for (ci, cap) in v.captions.iter_mut().enumerate() {
                        // Lines trimmed away (outside the played window) are hidden.
                        if cap.words.is_empty() || cap.end() <= a || cap.start() >= b {
                            continue;
                        }
                        let t = start + cap.start().max(a) - a;
                        ui.horizontal(|ui| {
                            let label = RichText::new(fmt_time(t)).monospace().small();
                            let label = if active == Some((vi, ci)) {
                                label.color(super::ACCENT)
                            } else {
                                label
                            };
                            if ui
                                .link(label)
                                .on_hover_text(l("Bu satıra git", "Go to this line"))
                                .clicked()
                            {
                                seek_to = Some(t + 0.01);
                            }
                            edit_line(ui, &mut edit, edit_id, ci, cap);
                            if ui
                                .add(
                                    super::icons::IconButton::new(super::icons::Icon::Close)
                                        .small(),
                                )
                                .on_hover_text(l("Satırı sil", "Delete line"))
                                .clicked()
                            {
                                remove = Some((vi, ci));
                            }
                        });
                    }
                }
            });
        self.apply_edit_state(edit);
        if let Some((vi, ci)) = remove {
            self.project.voiceovers[vi].captions.remove(ci);
            self.project.touch();
            self.caption_edit = None;
        }
        if let Some(t) = seek_to {
            self.seek(t);
        }
        ui.separator();
        true
    }
}

/// Marks a caption edit as belonging to a speech track rather than a clip.
const SPEECH_EDIT: u64 = 1 << 61;

/// The caption edit box's state while a line list is drawn.
struct EditState {
    /// The open box: (owner key, caption index, text buffer).
    open: Option<(u64, usize, String)>,
    /// The box was just opened and should take keyboard focus.
    focus: bool,
    /// The open box's line was drawn.
    seen: bool,
    /// A line was clicked: open a box for it (after keeping the current one).
    start: Option<(u64, usize, String)>,
    /// A line's text was changed.
    changed: bool,
}

impl EditorApp {
    fn edit_state(&mut self) -> EditState {
        EditState {
            open: self.caption_edit.take(),
            focus: self.caption_edit_focus,
            seen: false,
            start: None,
            changed: false,
        }
    }

    fn apply_edit_state(&mut self, e: EditState) {
        self.caption_edit = e.open;
        self.caption_edit_focus = e.focus;
        if e.changed {
            self.project.touch();
        }
        if e.seen {
            self.caption_edit_seen = true;
        }
        if let Some(start) = e.start {
            self.commit_caption_edit();
            self.caption_edit = Some(start);
            self.caption_edit_focus = true;
            self.caption_edit_seen = true;
        }
    }
}

/// One caption line: its text, which turns into an edit box when clicked.
/// The typed text is kept when the box loses focus (Enter, Escape, a click
/// anywhere else).
fn edit_line(
    ui: &mut egui::Ui,
    e: &mut EditState,
    key: u64,
    ci: usize,
    cap: &mut crate::subtitles::Caption,
) {
    let editing = matches!(&e.open, Some((id, i, _)) if *id == key && *i == ci);
    if !editing {
        if ui
            .add(
                egui::Label::new(cap.text())
                    .wrap()
                    .sense(egui::Sense::click()),
            )
            .on_hover_text(l("Düzenlemek için tıklayın", "Click to edit"))
            .clicked()
        {
            e.start = Some((key, ci, cap.text()));
        }
        return;
    }
    e.seen = true;
    let (_, _, buf) = e.open.as_mut().unwrap();
    let r = ui.add(egui::TextEdit::singleline(buf).desired_width(ui.available_width() - 24.0));
    if std::mem::take(&mut e.focus) {
        // Only on the first frame: asking every frame would take focus back
        // from Enter or a click elsewhere, and the edit would never finish.
        r.request_focus();
        return;
    }
    if r.has_focus() {
        return;
    }
    let (_, _, text) = e.open.take().unwrap();
    if text != cap.text() {
        cap.set_text(&text);
        e.changed = true;
    }
}
