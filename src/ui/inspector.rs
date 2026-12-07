use crate::ui::theme::Bold;
use eframe::egui::{self, RichText};

use crate::app::EditorApp;
use crate::i18n::l;
use crate::project::{EnhanceState, MIN_LEN};
use crate::util::fmt_time;

impl EditorApp {
    /// Measures the screen colour at the playhead (or the clip's middle).
    /// With `enable`, turns the key on first (green if nothing is found).
    pub(crate) fn detect_key(&mut self, idx: usize, enable: bool) {
        let c = &self.project.clips[idx];
        let src = self
            .project
            .locate(self.playhead)
            .filter(|(i, _)| *i == idx)
            .map_or((c.in_s + c.out_s) / 2.0, |(_, s)| s);
        let found = crate::media::chroma::detect(c, src);
        let c = &mut self.project.clips[idx];
        if enable && c.key.is_none() {
            c.key = Some(Default::default());
        }
        match found {
            Ok(color) => {
                if let Some(k) = &mut c.key {
                    k.color = color;
                }
                self.info(l("Perde rengi algılandı", "Screen colour detected"));
            }
            Err(e) => self.error(e.to_string()),
        }
        self.project.touch();
        self.seek(self.playhead);
    }

    /// Picks an image or a video to put behind a keyed clip.
    fn pick_key_background(&mut self, idx: usize, video: bool) {
        use crate::media::chroma::{IMAGE_EXTS, KeyBackground};
        let exts = if video {
            crate::app::VIDEO_EXTS
        } else {
            IMAGE_EXTS
        };
        let Some(path) = rfd::FileDialog::new()
            .add_filter(if video { "Video" } else { l("Resim", "Image") }, exts)
            .pick_file()
        else {
            return;
        };
        if video {
            // Read in the background; applied when ready.
            let id = self.project.clips[idx].id;
            self.set_key_video(id, path);
            return;
        }
        let bg = KeyBackground::Image(path);
        if let Some(k) = &mut self.project.clips[idx].key {
            k.background = bg;
            self.project.touch();
            self.seek(self.playhead);
        }
    }

    pub(crate) fn inspector(&mut self, ui: &mut egui::Ui) {
        egui::Panel::right("inspector")
            .resizable(false)
            .exact_size(290.0)
            .frame(
                egui::Frame::new()
                    .fill(super::theme::panel_bg(ui.visuals()))
                    .inner_margin(egui::Margin {
                        left: 14,
                        right: 14,
                        top: 14,
                        bottom: 10,
                    }),
            )
            .show(ui, |ui| {
                super::clamped(ui, |ui| {
                    // egui's default 100 px sliders make label + slider + value rows
                    // wider than this panel, which pushes it under the preview.
                    ui.spacing_mut().slider_width = 90.0;
                    if let Some(i) = self.selected_pip.and_then(|id| self.project.pip_index(id)) {
                        super::fitted_scroll(ui).show(ui, |ui| self.pip_inspector(ui, i));
                        return;
                    }
                    let Some(idx) = self.selected_index() else {
                        empty_state(ui);
                        return;
                    };
                    super::fitted_scroll(ui).show(ui, |ui| self.clip_inspector(ui, idx));
                });
            });
    }

    fn clip_inspector(&mut self, ui: &mut egui::Ui, idx: usize) {
        let under_playhead = self
            .project
            .locate(self.playhead)
            .filter(|(i, _)| *i == idx)
            .map(|(_, s)| s);
        let n = self.project.clips.len();
        let mut changed = false;
        let mut action: Option<&str> = None;
        let reverse_key = crate::media::reverse::key(&self.project.clips[idx]);
        let reverse_state = self.reversing.get(&reverse_key);

        {
            let c = &mut self.project.clips[idx];
            ui.label(RichText::new(c.name()).bold().size(14.0));
            let still = c.info.still;
            if still {
                ui.label(
                    RichText::new(format!(
                        "{}×{} · {}",
                        c.info.width,
                        c.info.height,
                        l("fotoğraf", "photo")
                    ))
                    .small()
                    .color(ui.visuals().weak_text_color()),
                );
            } else {
                ui.label(
                    RichText::new(format!(
                        "{}×{} · {:.2} fps · {}{}",
                        c.info.width,
                        c.info.height,
                        c.info.fps,
                        fmt_time(c.info.duration),
                        if c.info.has_audio {
                            ""
                        } else {
                            l(" · sessiz kaynak", " · silent source")
                        }
                    ))
                    .small()
                    .color(ui.visuals().weak_text_color()),
                );
            }
            ui.separator();

            if still {
                // A photo has no trim, just a length on the timeline.
                ui.label(RichText::new(l("Süre", "Duration")).bold());
                let mut len = c.out_s - c.in_s;
                ui.horizontal(|ui| {
                    if ui
                        .add(
                            egui::DragValue::new(&mut len)
                                .range(0.5..=600.0)
                                .speed(0.05)
                                .max_decimals(1)
                                .suffix(l(" sn", " s")),
                        )
                        .changed()
                    {
                        c.out_s = c.in_s + len;
                        changed = true;
                    }
                    for s in [2.0, 3.0, 5.0, 10.0] {
                        if ui
                            .selectable_label((len - s).abs() < 1e-6, format!("{s}"))
                            .clicked()
                        {
                            c.out_s = c.in_s + s;
                            changed = true;
                        }
                    }
                });
                ui.separator();
            } else {
                ui.label(RichText::new(l("Kırp", "Trim")).bold());
                egui::Grid::new("trim")
                    .num_columns(3)
                    .spacing([8.0, 6.0])
                    .show(ui, |ui| {
                        ui.label(l("Giriş", "In"));
                        let max_in = (c.out_s - MIN_LEN).max(0.0);
                        changed |= ui
                            .add(
                                egui::DragValue::new(&mut c.in_s)
                                    .range(0.0..=max_in)
                                    .speed(0.05)
                                    .max_decimals(2)
                                    .suffix(l(" sn", " s")),
                            )
                            .changed();
                        if ui
                            .add_enabled(
                                under_playhead.is_some(),
                                egui::Button::new("⇤ Playhead").small(),
                            )
                            .on_hover_text(l(
                                "Girişi playhead'e ayarla (I)",
                                "Set the in point to the playhead (I)",
                            ))
                            .clicked()
                        {
                            action = Some("in");
                        }
                        ui.end_row();

                        ui.label(l("Çıkış", "Out"));
                        let min_out = c.in_s + MIN_LEN;
                        changed |= ui
                            .add(
                                egui::DragValue::new(&mut c.out_s)
                                    .range(min_out..=c.info.duration)
                                    .speed(0.05)
                                    .max_decimals(2)
                                    .suffix(l(" sn", " s")),
                            )
                            .changed();
                        if ui
                            .add_enabled(
                                under_playhead.is_some(),
                                egui::Button::new("⇥ Playhead").small(),
                            )
                            .on_hover_text(l(
                                "Çıkışı playhead'e ayarla (O)",
                                "Set the out point to the playhead (O)",
                            ))
                            .clicked()
                        {
                            action = Some("out");
                        }
                        ui.end_row();
                    });
                if ui
                    .small_button(l("Kırpmayı sıfırla", "Reset trim"))
                    .clicked()
                {
                    c.in_s = 0.0;
                    c.out_s = c.info.duration;
                    changed = true;
                }
                ui.label(
                    RichText::new(t!(
                        "Timeline'daki süre: {}",
                        "Length on the timeline: {}",
                        fmt_time(c.timeline_len())
                    ))
                    .small()
                    .color(ui.visuals().weak_text_color()),
                );
                ui.separator();

                ui.label(RichText::new(l("Hız", "Speed")).bold());
                let ramped = c.is_ramped();
                changed |= ui
                    .add_enabled(
                        !ramped,
                        egui::Slider::new(&mut c.speed, 0.25..=4.0)
                            .logarithmic(true)
                            .suffix("x")
                            .max_decimals(2),
                    )
                    .changed();
                ui.horizontal(|ui| {
                    for s in [0.5, 1.0, 1.5, 2.0] {
                        if ui
                            .add_enabled(
                                !ramped,
                                egui::Button::selectable(
                                    (c.speed - s).abs() < 1e-6,
                                    format!("{s}x"),
                                ),
                            )
                            .clicked()
                        {
                            c.speed = s;
                            changed = true;
                        }
                    }
                });
                // ---- speed ramp ----
                ui.label(RichText::new(l("Hız rampası", "Speed ramp")))
                    .on_hover_text(l(
                        "Hız klip içinde yumuşakça değişir (örneğin önemli anda ağır çekim). \
                         Keyframe'ler kaynak videonun zamanına bağlıdır.",
                        "Speed changes smoothly within the clip (e.g. slow motion on the key moment). \
                         Keyframes are tied to the source video's time.",
                    ));
                ui.horizontal_wrapped(|ui| {
                    if ui.selectable_label(!ramped, l("Yok", "None")).clicked() && ramped {
                        c.speed_ramp.clear();
                        changed = true;
                    }
                    let len = c.source_len();
                    for (name, keys) in crate::project::ramp_presets() {
                        if ui.button(name).clicked() {
                            c.speed_ramp.clear();
                            for (f, v) in keys {
                                c.speed_ramp.set(f * len, v);
                            }
                            changed = true;
                        }
                    }
                });
                let at = under_playhead.map(|s| s - c.in_s);
                let base = c.speed as f32;
                changed |= super::keyframe_ui::key_row(
                    ui,
                    l("Hız (x)", "Speed (x)"),
                    &mut c.speed_ramp,
                    base,
                    at,
                    0.1..=8.0,
                    false,
                );
                if ramped {
                    ui.label(
                        RichText::new(t!(
                            "Timeline'daki süre: {}",
                            "Length on the timeline: {}",
                            fmt_time(c.timeline_len())
                        ))
                        .small()
                        .color(ui.visuals().weak_text_color()),
                    );
                }
                ui.separator();
            }

            ui.label(RichText::new(l("Ses ve görüntü", "Audio and picture")).bold());
            if !still {
                changed |= ui
                    .checkbox(&mut c.reversed, l("Ters oynat", "Play backwards"))
                    .on_hover_text(l(
                        "Klibi sondan başa oynatır (ses dahil). İlk seferde arka planda ters bir kopya hazırlanır.",
                        "Plays the clip from end to start (sound too). A reversed copy is prepared in the background the first time.",
                    ))
                    .changed();
                if c.reversed {
                    match reverse_state {
                        Some(crate::app::Reversing::Making(p)) => {
                            let p = *p;
                            ui.horizontal(|ui| {
                                ui.spinner();
                                ui.label(
                                    RichText::new(t!(
                                        "Ters kopya hazırlanıyor… %{:.0}",
                                        "Preparing the reversed copy… {:.0}%",
                                        p * 100.0
                                    ))
                                    .small(),
                                );
                            });
                        }
                        Some(crate::app::Reversing::Failed(e)) => {
                            ui.label(RichText::new(e.as_str()).small().color(super::ACCENT));
                        }
                        _ => {}
                    }
                }
                changed |= ui
                    .add_enabled(
                        c.info.has_audio,
                        egui::Checkbox::new(&mut c.muted, l("Sesi kapat", "Mute")),
                    )
                    .changed();
                if c.info.has_audio && !c.muted {
                    let at = under_playhead.map(|s| c.tau_at(s));
                    changed |= super::keyframe_ui::key_row(
                        ui,
                        l("Ses (dB)", "Volume (dB)"),
                        &mut c.volume,
                        0.0,
                        at,
                        -40.0..=12.0,
                        false,
                    );
                    if c.volume.is_animated()
                        && ui
                            .small_button(l(
                                "Ses keyframe'lerini temizle",
                                "Clear volume keyframes",
                            ))
                            .clicked()
                    {
                        c.volume.clear();
                        changed = true;
                    }
                    let max = crate::project::MAX_FADE.min(c.timeline_len());
                    ui.horizontal(|ui| {
                        ui.label(l("Ses girişi", "Fade in"));
                        changed |= ui
                            .add(
                                egui::DragValue::new(&mut c.fade_in)
                                    .range(0.0..=max)
                                    .speed(0.05)
                                    .fixed_decimals(1)
                                    .suffix(l(" sn", " s")),
                            )
                            .changed();
                        ui.label(l("Ses çıkışı", "Fade out"));
                        changed |= ui
                            .add(
                                egui::DragValue::new(&mut c.fade_out)
                                    .range(0.0..=max)
                                    .speed(0.05)
                                    .fixed_decimals(1)
                                    .suffix(l(" sn", " s")),
                            )
                            .changed();
                    });
                }
            }
            if ui
                .add(super::icons::IconButton::with_text(
                    super::icons::Icon::Rotate,
                    t!(
                        "90° döndür  (şu an {}°)",
                        "Rotate 90°  (now {}°)",
                        c.rotation.degrees()
                    ),
                ))
                .clicked()
            {
                c.rotation = c.rotation.next();
                changed = true;
            }
            ui.horizontal(|ui| {
                ui.label(l("Hareket", "Motion")).on_hover_text(l(
                    "Klip boyunca yavaş yakınlaşma ya da kaydırma (fotoğraflar için ideal)",
                    "A slow zoom or pan over the clip (great for photos)",
                ));
                let before = c.motion;
                egui::ComboBox::from_id_salt("motion")
                    .selected_text(c.motion.label())
                    .show_ui(ui, |ui| {
                        for m in crate::media::framing::Motion::ALL {
                            ui.selectable_value(&mut c.motion, m, m.label());
                        }
                    });
                changed |= c.motion != before;
            });
            ui.separator();

            if !still {
                ui.label(RichText::new(l("Ses iyileştirme", "Audio enhancement")).bold());
                changed |= ui
                    .add_enabled(
                        c.plays_audio(),
                        egui::Checkbox::new(
                            &mut c.enhance,
                            l("Otomatik iyileştir", "Enhance automatically"),
                        ),
                    )
                    .on_hover_text(l(
                        "Gürültü azaltma → EQ → kompresör → de-esser → \
                     loudness (-14 LUFS) → limiter",
                        "Noise reduction → EQ → compressor → de-esser → \
                     loudness (-14 LUFS) → limiter",
                    ))
                    .changed();
                if c.enhance && c.plays_audio() {
                    let weak = ui.visuals().weak_text_color();
                    if let Some(a) = c.enhance_ready() {
                        ui.label(RichText::new(a.summary()).small().color(weak));
                    } else if let EnhanceState::Failed { range, error } = &c.enhance_state
                        && *range == c.range()
                    {
                        ui.label(RichText::new(error).small().color(super::ACCENT));
                    } else {
                        ui.horizontal(|ui| {
                            ui.spinner();
                            ui.label(
                                RichText::new(l("Ses analiz ediliyor…", "Analysing audio…"))
                                    .small()
                                    .color(weak),
                            );
                        });
                    }
                }
                ui.separator();
            }
        }

        // ---- colour look and adjustments ----
        ui.label(RichText::new(l("Renk", "Colour")).bold());
        {
            use crate::media::grade::{Grade, Preset};
            let c = &mut self.project.clips[idx];
            let before = c.grade;
            let g = &mut c.grade;
            ui.horizontal_wrapped(|ui| {
                for p in Preset::ALL {
                    ui.selectable_value(&mut g.preset, p, p.label());
                }
            });
            // Sliders show -100..100 (vignette and amount 0..100).
            let slider = |ui: &mut egui::Ui, label: &str, v: &mut f32, min: f32| {
                ui.label(label);
                let mut pct = *v * 100.0;
                if ui
                    .add(egui::Slider::new(&mut pct, min..=100.0).max_decimals(0))
                    .changed()
                {
                    *v = pct / 100.0;
                }
                ui.end_row();
            };
            egui::Grid::new("grade")
                .num_columns(2)
                .spacing([8.0, 4.0])
                .show(ui, |ui| {
                    if g.preset != Preset::None {
                        slider(ui, l("Yoğunluk", "Amount"), &mut g.amount, 0.0);
                    }
                    slider(ui, l("Parlaklık", "Brightness"), &mut g.brightness, -100.0);
                    slider(ui, l("Kontrast", "Contrast"), &mut g.contrast, -100.0);
                    slider(ui, l("Doygunluk", "Saturation"), &mut g.saturation, -100.0);
                    slider(ui, l("Sıcaklık", "Warmth"), &mut g.warmth, -100.0);
                    slider(ui, l("Vinyet", "Vignette"), &mut g.vignette, 0.0);
                });
            let grade = *g;
            ui.horizontal(|ui| {
                if ui
                    .add_enabled(
                        !grade.is_neutral(),
                        egui::Button::new(l("Sıfırla", "Reset")).small(),
                    )
                    .clicked()
                {
                    c.grade = Grade::default();
                }
                if ui
                    .small_button(l("Tüm kliplere uygula", "Apply to all clips"))
                    .clicked()
                {
                    action = Some("grade_all");
                }
            });
            if c.grade != before {
                changed = true;
            }
        }
        ui.separator();

        // ---- effects ----
        ui.label(RichText::new(l("Efektler", "Effects")).bold());
        {
            use crate::media::effects::{Effect, EffectKind};
            let c = &mut self.project.clips[idx];
            let before = c.effects.clone();
            let mut remove = None;
            let mut swap = None;
            let n_fx = c.effects.len();
            for (i, e) in c.effects.iter_mut().enumerate() {
                ui.horizontal(|ui| {
                    ui.label(e.kind.label());
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui
                            .add(super::icons::IconButton::new(super::icons::Icon::Close).small())
                            .on_hover_text(l("Kaldır", "Remove"))
                            .clicked()
                        {
                            remove = Some(i);
                        }
                        if i + 1 < n_fx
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
                    if ui
                        .add(
                            egui::Slider::new(&mut pct, 0.0..=100.0)
                                .max_decimals(0)
                                .suffix("%"),
                        )
                        .changed()
                    {
                        e.amount = pct / 100.0;
                    }
                }
            }
            if let Some(i) = remove {
                c.effects.remove(i);
            }
            if let Some(i) = swap {
                c.effects.swap(i, i + 1);
            }
            ui.menu_button(l("+ Efekt ekle", "+ Add effect"), |ui| {
                for k in EffectKind::ALL {
                    if ui.button(k.label()).clicked() {
                        c.effects.push(Effect::new(k));
                        ui.close();
                    }
                }
            });
            if c.effects != before {
                changed = true;
            }
        }
        ui.separator();

        // ---- green / blue screen ----
        ui.label(RichText::new(l("Arka planı kaldır", "Remove background")).bold())
            .on_hover_text(l(
                "Yeşil ya da mavi perde önünde çekilmiş videolar için",
                "For videos shot in front of a green or blue screen",
            ));
        {
            use crate::media::chroma::{BLUE, GREEN, KeyBackground};
            use crate::ui::subtitles_panel::color_row;
            let c = &mut self.project.clips[idx];
            let before = c.key.clone();
            let mut on = c.key.is_some();
            if ui
                .checkbox(
                    &mut on,
                    l("Yeşil / mavi perdeyi kaldır", "Remove green / blue screen"),
                )
                .changed()
            {
                if on {
                    action = Some("key_on");
                } else {
                    c.key = None;
                }
            }
            if let Some(k) = &mut c.key {
                ui.horizontal(|ui| {
                    if ui
                        .selectable_label(k.color == GREEN, l("Yeşil", "Green"))
                        .clicked()
                    {
                        k.color = GREEN;
                    }
                    if ui
                        .selectable_label(k.color == BLUE, l("Mavi", "Blue"))
                        .clicked()
                    {
                        k.color = BLUE;
                    }
                    if ui
                        .small_button(l("🎯 Algıla", "🎯 Detect"))
                        .on_hover_text(l(
                            "Perde rengini playhead'deki kareden ölçer",
                            "Measures the screen colour in the frame at the playhead",
                        ))
                        .clicked()
                    {
                        action = Some("key_detect");
                    }
                });
                color_row(ui, l("Perde rengi", "Screen colour"), &mut k.color);
                ui.horizontal(|ui| {
                    ui.label(l("Güç", "Strength"));
                    ui.add(egui::Slider::new(&mut k.strength, 0.01..=0.6).max_decimals(2))
                        .on_hover_text(l(
                            "Artırınca perde rengine yakın tonlar da silinir",
                            "Higher also removes shades close to the screen colour",
                        ));
                });
                ui.horizontal(|ui| {
                    ui.label(l("Kenar", "Edges"));
                    ui.add(egui::Slider::new(&mut k.softness, 0.0..=0.4).max_decimals(2))
                        .on_hover_text(l(
                            "Kenarların yumuşaklığı (saç gibi ince detaylar için artırın)",
                            "How soft the edges are (raise it for fine detail like hair)",
                        ));
                });
                ui.checkbox(
                    &mut k.despill,
                    l(
                        "Kenarlardaki renk yansımasını temizle",
                        "Clean colour spill on edges",
                    ),
                );
                ui.label(l("Yeni arka plan", "New background"));
                ui.horizontal(|ui| {
                    let is_color = matches!(k.background, KeyBackground::Color(_));
                    if ui.selectable_label(is_color, l("Renk", "Colour")).clicked() && !is_color {
                        k.background = KeyBackground::Color([20, 20, 24, 255]);
                    }
                    let is_image = matches!(k.background, KeyBackground::Image(_));
                    if ui
                        .selectable_label(is_image, l("Resim…", "Image…"))
                        .clicked()
                    {
                        action = Some("key_image");
                    }
                    let is_video = matches!(k.background, KeyBackground::Video { .. });
                    if ui
                        .selectable_label(is_video, l("Video…", "Video…"))
                        .clicked()
                    {
                        action = Some("key_video");
                    }
                });
                match &mut k.background {
                    KeyBackground::Color(col) => {
                        color_row(ui, l("Arka plan rengi", "Background colour"), col);
                    }
                    KeyBackground::Image(p) | KeyBackground::Video { path: p, .. } => {
                        let name = p
                            .file_name()
                            .map(|n| n.to_string_lossy().into_owned())
                            .unwrap_or_default();
                        ui.label(
                            RichText::new(name)
                                .small()
                                .color(ui.visuals().weak_text_color()),
                        );
                    }
                }
            }
            if c.key != before {
                changed = true;
            }
        }
        ui.separator();

        // ---- opening of the whole video (first clip) ----
        if idx == 0 {
            ui.label(RichText::new(l("Video açılışı", "Video opening")).bold())
                .on_hover_text(l(
                    "Videonun en başı: görüntü renkten açılır, ses yükselir",
                    "The very start of the video: the picture comes up from a colour, the sound rises",
                ));
            changed |= edge_fade_ui(ui, &mut self.project.opening, true);
            ui.separator();
        }

        // ---- transition into the next clip ----
        ui.label(RichText::new(l("Sonraki klibe geçiş", "Transition to next clip")).bold());
        if idx + 1 < n {
            use crate::media::transition::{Direction, MAX_DURATION, MIN_DURATION, TransitionKind};
            let effective = self.project.transition_half(idx) * 2.0;
            let c = &mut self.project.clips[idx];
            let before = c.transition;
            egui::ComboBox::from_id_salt("transition")
                .selected_text(c.transition.kind.label())
                .width(200.0)
                .height(420.0)
                .show_ui(ui, |ui| {
                    for k in TransitionKind::ALL {
                        ui.selectable_value(&mut c.transition.kind, k, k.label());
                    }
                });
            if c.transition.kind.has_direction() {
                ui.horizontal(|ui| {
                    ui.label(l("Yön", "Direction"));
                    for d in Direction::ALL {
                        ui.selectable_value(&mut c.transition.direction, d, d.arrow());
                    }
                });
            }
            if !c.transition.is_none() {
                ui.add(
                    egui::Slider::new(&mut c.transition.duration, MIN_DURATION..=MAX_DURATION)
                        .suffix(l(" sn", " s"))
                        .max_decimals(1),
                );
                if effective + 1e-6 < c.transition.duration {
                    ui.label(
                        RichText::new(t!(
                            "Klipler kısa olduğu için {} sn uygulanır.",
                            "The clips are short, so {} s is used.",
                            crate::util::num((effective * 10.0).round() / 10.0)
                        ))
                        .small()
                        .color(ui.visuals().weak_text_color()),
                    );
                }
            }
            if c.transition != before {
                changed = true;
            }
            if ui
                .small_button(l("Tüm kesimlere uygula", "Apply to all cuts"))
                .on_hover_text(l(
                    "Bu geçişi tüm klip aralarına uygular",
                    "Puts this transition between every pair of clips",
                ))
                .clicked()
            {
                let tr = self.project.clips[idx].transition;
                for c in &mut self.project.clips {
                    c.transition = tr;
                }
                changed = true;
            }
        } else {
            ui.label(
                RichText::new(l(
                    "Son klip: videonun kapanışı aşağıda.",
                    "Last clip: the video's closing is below.",
                ))
                .small()
                .color(ui.visuals().weak_text_color()),
            );
            ui.separator();
            ui.label(RichText::new(l("Video kapanışı", "Video closing")).bold())
                .on_hover_text(l(
                    "Videonun en sonu: görüntü renge kapanır, ses alçalır",
                    "The very end of the video: the picture goes down to a colour, the sound falls",
                ));
            changed |= edge_fade_ui(ui, &mut self.project.closing, false);
        }
        ui.separator();

        // ---- framing (only when the clip is cropped to another shape) ----
        if crate::media::framing::is_cropped(self.project.format, self.project.fill) {
            ui.label(RichText::new(l("Kadraj", "Framing")).bold())
                .on_hover_text(l("Çıktı formatına kırpılırken görünen bölge. Önizlemeyi sürükleyerek de kaydırabilirsiniz.", "The part of the frame that stays visible when cropping to the output format. You can also drag the preview."));
            let (w, h, _) = crate::media::export::output_format(&self.project);
            let c = &mut self.project.clips[idx];
            let (cw, ch) = c.display_size();
            // The clip overflows sideways when it is relatively wider than the frame.
            let wide = cw as f32 / ch as f32 > w as f32 / h as f32;
            let axis = if wide {
                &mut c.framing.0
            } else {
                &mut c.framing.1
            };
            let labels = if wide {
                [l("Sol", "Left"), l("Orta", "Middle"), l("Sağ", "Right")]
            } else {
                [l("Üst", "Top"), l("Orta", "Middle"), l("Alt", "Bottom")]
            };
            ui.horizontal(|ui| {
                for (label, v) in labels.iter().zip([-1.0f32, 0.0, 1.0]) {
                    if ui
                        .selectable_label((*axis - v).abs() < 0.01, *label)
                        .clicked()
                    {
                        *axis = v;
                        changed = true;
                    }
                }
            });
            let mut pct = *axis * 100.0;
            if ui
                .add(
                    egui::Slider::new(&mut pct, -100.0..=100.0)
                        .suffix("%")
                        .max_decimals(0)
                        .show_value(true),
                )
                .changed()
            {
                *axis = pct / 100.0;
                changed = true;
            }
            ui.separator();
        }

        // ---- auto-cut ----
        ui.label(RichText::new(l("Otomatik kesme", "Auto-cut")).bold())
            .on_hover_text(l(
                "Uzun sessizlikleri ve ııı, eee, um gibi dolgu seslerini konuşmaya göre keser",
                "Cuts long silences and filler sounds like um, uh, ııı, eee based on the speech",
            ));
        let has_audio = self.project.clips[idx].info.has_audio;
        let busy = self.caption_run.is_some() || self.autocut.is_some();
        let opts = &mut self.autocut_opts;
        egui::Grid::new("autocut")
            .num_columns(2)
            .spacing([8.0, 4.0])
            .show(ui, |ui| {
                ui.label(l("Sessizlik", "Silence"));
                ui.add(
                    egui::Slider::new(&mut opts.min_silence, 0.3..=2.0)
                        .suffix(l(" sn", " s"))
                        .max_decimals(1),
                )
                .on_hover_text(l(
                    "Bundan uzun duraklamalar kesilir",
                    "Pauses longer than this are cut",
                ));
                ui.end_row();
                ui.label(l("Kenar payı", "Padding"));
                ui.add(
                    egui::Slider::new(&mut opts.padding, 0.0..=0.3)
                        .suffix(l(" sn", " s"))
                        .max_decimals(2),
                )
                .on_hover_text(l(
                    "Konuşmanın önünde ve arkasında bırakılan boşluk",
                    "Room left before and after speech",
                ));
                ui.end_row();
            });
        ui.checkbox(
            &mut opts.remove_fillers,
            l(
                "Dolgu seslerini de kes (ııı, eee, um…)",
                "Also cut filler sounds (um, uh, ııı…)",
            ),
        );
        ui.horizontal(|ui| {
            if ui
                .add_enabled(
                    has_audio && !busy,
                    super::icons::IconButton::with_text(
                        super::icons::Icon::Scissors,
                        l("Bu klibi kes", "Cut this clip"),
                    ),
                )
                .clicked()
            {
                action = Some("autocut_one");
            }
            if ui
                .add_enabled(!busy, egui::Button::new(l("Tüm klipler", "All clips")))
                .clicked()
            {
                action = Some("autocut_all");
            }
        });
        if let Some(run) = &self.autocut {
            let what = if run.transcribing.is_empty() {
                l("Ses analiz ediliyor…", "Analysing audio…")
            } else {
                l("Konuşma yazıya dökülüyor…", "Transcribing speech…")
            };
            ui.horizontal(|ui| {
                ui.spinner();
                ui.label(RichText::new(what).small());
            });
        } else if self.project.clips[idx].captions.is_empty() && has_audio {
            ui.label(
                RichText::new(l(
                    "Önce konuşma yazıya dökülür; sonuç altyazı olarak da kullanılabilir.",
                    "The speech is transcribed first; the result can also be used as subtitles.",
                ))
                .small()
                .color(ui.visuals().weak_text_color()),
            );
        }
        ui.separator();

        ui.horizontal(|ui| {
            if ui
                .add_enabled(idx > 0, egui::Button::new(l("◀ Sola", "◀ Left")))
                .clicked()
            {
                action = Some("left");
            }
            if ui
                .add_enabled(idx + 1 < n, egui::Button::new(l("Sağa ▶", "Right ▶")))
                .clicked()
            {
                action = Some("right");
            }
        });
        ui.horizontal_wrapped(|ui| {
            if ui
                .add(super::icons::IconButton::with_text(
                    super::icons::Icon::Snowflake,
                    l("Kareyi dondur", "Freeze frame"),
                ))
                .on_hover_text(l(
                    "Playhead'deki kareyi 2 saniyelik durağan bir klip olarak ekler",
                    "Inserts the frame at the playhead as a 2-second still",
                ))
                .clicked()
            {
                action = Some("freeze");
            }
            if ui
                .add(super::icons::IconButton::with_text(
                    super::icons::Icon::Scissors,
                    l("Playhead'de böl", "Split at playhead"),
                ))
                .on_hover_text("S")
                .clicked()
            {
                action = Some("split");
            }
            if ui
                .button(l("Sil", "Delete"))
                .on_hover_text("Delete")
                .clicked()
            {
                action = Some("delete");
            }
        });

        if changed {
            self.project.touch();
            self.seek(self.playhead.min(self.project.duration()));
        }
        match action {
            Some("in") => self.mark(true),
            Some("out") => self.mark(false),
            Some("left") => {
                self.project.move_clip(idx, idx - 1);
                self.seek(self.playhead);
            }
            Some("right") => {
                self.project.move_clip(idx, idx + 1);
                self.seek(self.playhead);
            }
            Some("split") => self.split_at_playhead(),
            Some("freeze") => self.freeze_frame(),
            Some("delete") => self.delete_selected(),
            Some("autocut_one") => {
                let id = self.project.clips[idx].id;
                self.auto_cut(&ui.ctx().clone(), &[id]);
            }
            Some("key_on") | Some("key_detect") => self.detect_key(idx, action == Some("key_on")),
            Some("key_image") | Some("key_video") => {
                self.pick_key_background(idx, action == Some("key_video"))
            }
            Some("grade_all") => {
                let g = self.project.clips[idx].grade;
                for c in &mut self.project.clips {
                    c.grade = g;
                }
                self.project.touch();
                self.seek(self.playhead);
            }
            Some("autocut_all") => {
                let ids: Vec<u64> = self.project.clips.iter().map(|c| c.id).collect();
                self.auto_cut(&ui.ctx().clone(), &ids);
            }
            _ => {}
        }
    }
}

/// The inspector with nothing selected: a quiet hint in the middle.
fn empty_state(ui: &mut egui::Ui) {
    let weak = ui.visuals().weak_text_color();
    ui.add_space((ui.available_height() / 2.0 - 50.0).max(0.0));
    ui.vertical_centered(|ui| {
        ui.label(super::icons::Icon::Sparkle.rich(28.0).color(weak));
        ui.add_space(4.0);
        ui.label(
            RichText::new(l("Bir klip seçin", "Select a clip"))
                .color(weak)
                .size(14.0),
        );
        ui.label(
            RichText::new(l(
                "Timeline'daki bir klibe tıklayınca ayarları burada görünür.",
                "Click a clip on the timeline to edit it here.",
            ))
            .small()
            .color(weak),
        );
    });
}

/// Controls for the video's opening or closing; true if changed.
fn edge_fade_ui(ui: &mut egui::Ui, f: &mut crate::edge_fade::EdgeFade, opening: bool) -> bool {
    use crate::edge_fade::{EdgeColor, MAX_EDGE};
    let before = *f;
    ui.horizontal(|ui| {
        for c in EdgeColor::ALL {
            ui.selectable_value(&mut f.color, c, c.label(opening));
        }
    });
    if f.color != EdgeColor::None {
        ui.add(
            egui::Slider::new(&mut f.duration, 0.1..=MAX_EDGE)
                .suffix(l(" sn", " s"))
                .max_decimals(1),
        );
    }
    *f != before
}
