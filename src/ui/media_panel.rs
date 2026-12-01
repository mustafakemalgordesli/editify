//! Left panel: the project's media area and the global library.

use std::path::{Path, PathBuf};

use eframe::egui::{self, Align2, Color32, CornerRadius, FontId, RichText, Sense, pos2, vec2};

use crate::app::{EditorApp, FileConfirm, MediaDrag, MediaTab};
use crate::i18n::l;
use crate::media_bin::{Info, Kind, kind_of};
use crate::util::fmt_time;

const ROW_H: f32 = 44.0;
const THUMB: egui::Vec2 = egui::Vec2::new(64.0, 36.0);

/// What a row's context menu or double-click asked for.
enum RowAction {
    Timeline(Vec<PathBuf>),
    Music(PathBuf),
    Speech(PathBuf),
    Overlay(PathBuf),
    Pip(Vec<PathBuf>),
    ToProject(Vec<PathBuf>),
    ToLibrary(Vec<PathBuf>),
    RemoveFromProject(Vec<PathBuf>),
    DeleteFromLibrary(String),
    Reveal(PathBuf),
}

fn file_name(p: &Path) -> String {
    p.file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default()
}

impl EditorApp {
    pub(crate) fn media_panel(&mut self, ui: &mut egui::Ui) {
        if !self.media_panel {
            return;
        }
        egui::Panel::left("media_panel")
            .resizable(false)
            .exact_size(250.0)
            .frame(
                egui::Frame::new()
                    .fill(super::theme::panel_bg(ui.visuals()))
                    .inner_margin(10.0),
            )
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    let n_lib = self.library.entries.len();
                    ui.selectable_value(
                        &mut self.media_tab,
                        MediaTab::Project,
                        format!("{} ({})", l("Proje", "Project"), self.project.media.len()),
                    );
                    ui.selectable_value(
                        &mut self.media_tab,
                        MediaTab::Library,
                        format!("{} ({n_lib})", l("Kütüphane", "Library")),
                    );
                });
                ui.separator();
                let action = match self.media_tab {
                    MediaTab::Project => self.project_media(ui),
                    MediaTab::Library => self.library_media(ui),
                };
                if let Some(a) = action {
                    self.run_row_action(a);
                }
            });
    }

    fn project_media(&mut self, ui: &mut egui::Ui) -> Option<RowAction> {
        let weak = ui.visuals().weak_text_color();
        ui.horizontal(|ui| {
            if ui
                .button(l("+ Dosyalar", "+ Files"))
                .on_hover_text(l(
                    "Birden çok dosya seçebilirsiniz",
                    "You can select many files at once",
                ))
                .clicked()
            {
                self.open_dialog();
            }
            if ui
                .button(l("+ Klasör", "+ Folder"))
                .on_hover_text(l(
                    "Klasördeki (ve alt klasörlerdeki) tüm video ve ses dosyaları",
                    "Every video and audio file in the folder (and its subfolders)",
                ))
                .clicked()
            {
                self.import_folder_dialog();
            }
        });
        ui.label(
            RichText::new(l(
                "Dosyaları buraya sürükleyip bırakın, sonra timeline'a sürükleyin ya da çift tıklayın.",
                "Drop files here, then drag them to the timeline or double-click.",
            ))
            .small()
            .color(weak),
        );
        ui.add_space(4.0);
        let files = self.project.media.clone();
        let mut action = None;
        egui::ScrollArea::vertical()
            .auto_shrink([false, false])
            .max_height(ui.available_height() - 34.0)
            .show(ui, |ui| {
                for f in &files {
                    if let Some(a) = self.media_row(ui, f, false) {
                        action = Some(a);
                    }
                }
            });
        let sel: Vec<PathBuf> = self
            .media_selection
            .iter()
            .filter(|p| files.contains(p))
            .cloned()
            .collect();
        ui.horizontal(|ui| {
            if ui
                .add_enabled(
                    !sel.is_empty(),
                    egui::Button::new(t!(
                        "Timeline'a ekle ({})",
                        "Add to timeline ({})",
                        sel.len()
                    )),
                )
                .clicked()
            {
                action = Some(RowAction::Timeline(sel.clone()));
            }
            if ui
                .add_enabled(!sel.is_empty(), egui::Button::new(l("Kaldır", "Remove")))
                .on_hover_text(l(
                    "Listeden kaldırır; dosyalar silinmez",
                    "Removes them from the list; the files aren't deleted",
                ))
                .clicked()
            {
                action = Some(RowAction::RemoveFromProject(sel.clone()));
            }
        });
        action
    }

    fn library_media(&mut self, ui: &mut egui::Ui) -> Option<RowAction> {
        let weak = ui.visuals().weak_text_color();
        let mut action = None;
        ui.horizontal(|ui| {
            if ui
                .button(l("+ Kütüphaneye ekle", "+ Add to library"))
                .on_hover_text(l(
                    "Seçilen dosyalar kütüphane klasörüne taşınır",
                    "The chosen files are moved into the library folder",
                ))
                .clicked()
            {
                let all: Vec<&str> = crate::app::VIDEO_EXTS
                    .iter()
                    .chain(crate::media::music::AUDIO_EXTS)
                    .chain(crate::media::chroma::IMAGE_EXTS)
                    .copied()
                    .collect();
                if let Some(files) = rfd::FileDialog::new()
                    .add_filter(l("Video, ses ve fotoğraf", "Video, audio and photos"), &all)
                    .pick_files()
                {
                    self.file_confirm = Some(FileConfirm::MoveToLibrary(files));
                }
            }
            if ui
                .small_button("📂")
                .on_hover_text(l("Kütüphane klasörünü göster", "Show the library folder"))
                .clicked()
            {
                let root = self.library.root().to_path_buf();
                let _ = std::fs::create_dir_all(&root);
                crate::util::reveal_in_file_manager(&root);
            }
        });
        ui.label(
            RichText::new(l(
                "Tüm projelerin ortak dosyaları. Proje silinse de kalırlar; yalnızca buradan silince silinirler.",
                "Files shared by all projects. They stay when a project is deleted; only deleting them here removes them.",
            ))
            .small()
            .color(weak),
        );
        ui.add_space(4.0);
        let entries: Vec<PathBuf> = self
            .library
            .entries
            .iter()
            .rev()
            .map(|e| self.library.path_of(e))
            .collect();
        egui::ScrollArea::vertical()
            .auto_shrink([false, false])
            .show(ui, |ui| {
                if entries.is_empty() {
                    ui.label(
                        RichText::new(l("Kütüphane boş.", "The library is empty.")).color(weak),
                    );
                }
                for path in &entries {
                    if let Some(a) = self.media_row(ui, path, true) {
                        action = Some(a);
                    }
                }
            });
        action
    }

    /// One file: thumbnail, name, details. Click selects (⌘/Ctrl adds),
    /// double-click adds to the timeline, drag drops it on the timeline,
    /// right-click opens the menu.
    fn media_row(&mut self, ui: &mut egui::Ui, path: &Path, in_library: bool) -> Option<RowAction> {
        self.media_cache.request(&self.ctx, path);
        let (rect, resp) =
            ui.allocate_exact_size(vec2(ui.available_width(), ROW_H), Sense::click_and_drag());
        let selected = self.media_selection.iter().any(|p| p == path);
        let painter = ui.painter_at(rect);
        if selected {
            painter.rect_filled(
                rect,
                CornerRadius::same(4),
                super::theme::row_selected(ui.visuals()),
            );
        } else if resp.hovered() {
            painter.rect_filled(
                rect,
                CornerRadius::same(4),
                super::theme::row_hover(ui.visuals()),
            );
        }
        let thumb =
            egui::Rect::from_min_size(rect.left_top() + vec2(4.0, (ROW_H - THUMB.y) / 2.0), THUMB);
        let missing = !path.exists();
        let kind = kind_of(path);
        match self.media_cache.thumb(path) {
            Some(tex) => {
                painter.image(
                    tex.id(),
                    thumb,
                    egui::Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)),
                    Color32::WHITE,
                );
            }
            None => {
                painter.rect_filled(
                    thumb,
                    CornerRadius::same(3),
                    super::theme::placeholder(ui.visuals()),
                );
                let icon = if missing {
                    "⚠"
                } else if kind == Some(Kind::Audio) {
                    "♪"
                } else {
                    "▶"
                };
                painter.text(
                    thumb.center(),
                    Align2::CENTER_CENTER,
                    icon,
                    FontId::proportional(15.0),
                    ui.visuals().weak_text_color(),
                );
            }
        }
        let text_x = thumb.right() + 8.0;
        let text_clip = egui::Rect::from_min_max(pos2(text_x, rect.top()), rect.right_bottom());
        let tp = painter.with_clip_rect(text_clip.shrink2(vec2(0.0, 2.0)));
        tp.text(
            pos2(text_x, rect.top() + 6.0),
            Align2::LEFT_TOP,
            file_name(path),
            FontId::proportional(12.5),
            ui.visuals().strong_text_color(),
        );
        let details = if missing {
            l("Dosya bulunamadı", "File not found").to_string()
        } else {
            match self.media_cache.info(path) {
                Some(Info::Video(i)) if i.still => {
                    format!("{} · {}×{}", l("Fotoğraf", "Photo"), i.width, i.height)
                }
                Some(Info::Video(i)) => {
                    format!("{} · {}×{}", fmt_time(i.duration), i.width, i.height)
                }
                Some(Info::Audio { duration }) => format!("♪ {}", fmt_time(*duration)),
                Some(Info::Failed(e)) => e.clone(),
                _ => "…".into(),
            }
        };
        let used = self.project.uses(path);
        let details = if used {
            format!("{details} · {}", l("kullanılıyor", "in use"))
        } else {
            details
        };
        tp.text(
            pos2(text_x, rect.bottom() - 6.0),
            Align2::LEFT_BOTTOM,
            details,
            FontId::proportional(11.0),
            if missing {
                super::ACCENT
            } else {
                ui.visuals().weak_text_color()
            },
        );

        // Selection.
        if resp.clicked() {
            let add = ui.input(|i| i.modifiers.command);
            if add {
                if selected {
                    self.media_selection.retain(|p| p != path);
                } else {
                    self.media_selection.push(path.to_path_buf());
                }
            } else {
                self.media_selection = vec![path.to_path_buf()];
            }
        }
        // The files this row acts on: the selection if it includes the row.
        let targets = if selected && self.media_selection.len() > 1 {
            self.media_selection.clone()
        } else {
            vec![path.to_path_buf()]
        };
        if resp.drag_started() && !missing {
            egui::DragAndDrop::set_payload(ui.ctx(), MediaDrag(targets.clone()));
        }
        if resp.dragged() {
            egui::Tooltip::always_open(
                ui.ctx().clone(),
                ui.layer_id(),
                egui::Id::unique("media_drag_tip"),
                egui::PopupAnchor::Pointer,
            )
            .show(|ui| {
                ui.label(t!(
                    "{} dosya → timeline",
                    "{} file(s) → timeline",
                    targets.len()
                ));
            });
        }
        let mut action = None;
        if resp.double_clicked() && !missing {
            action = Some(RowAction::Timeline(vec![path.to_path_buf()]));
        }
        let lib_name = in_library
            .then(|| file_name(path))
            .filter(|_| self.library.contains(path));
        resp.context_menu(|ui| {
            if ui.button(l("Timeline'a ekle", "Add to timeline")).clicked() {
                action = Some(RowAction::Timeline(targets.clone()));
                ui.close();
            }
            if kind == Some(Kind::Video)
                && ui
                    .button(l(
                        "Resim içinde resim olarak ekle",
                        "Add as picture-in-picture",
                    ))
                    .on_hover_text(l(
                        "Playhead'den başlayarak videonun üzerine küçük pencere olarak ekler",
                        "Adds it as a small window over the video, from the playhead",
                    ))
                    .clicked()
            {
                action = Some(RowAction::Pip(targets.clone()));
                ui.close();
            }
            if kind == Some(Kind::Image)
                && ui
                    .button(l("Logo / filigran olarak ekle", "Add as logo / watermark"))
                    .clicked()
            {
                action = Some(RowAction::Overlay(path.to_path_buf()));
                ui.close();
            }
            if kind == Some(Kind::Audio)
                && ui
                    .button(l("Konuşma olarak ekle (altyazı alır)", "Add as speech (gets subtitles)"))
                    .clicked()
            {
                action = Some(RowAction::Speech(path.to_path_buf()));
                ui.close();
            }
            if kind == Some(Kind::Audio)
                && ui
                    .button(l("Müzik olarak kullan", "Use as music"))
                    .clicked()
            {
                action = Some(RowAction::Music(path.to_path_buf()));
                ui.close();
            }
            if in_library {
                if ui.button(l("Projeye ekle", "Add to project")).clicked() {
                    action = Some(RowAction::ToProject(targets.clone()));
                    ui.close();
                }
            } else {
                let movable: Vec<PathBuf> = targets
                    .iter()
                    .filter(|p| p.exists() && !self.library.contains(p))
                    .cloned()
                    .collect();
                if ui
                    .add_enabled(
                        !movable.is_empty(),
                        egui::Button::new(l("Kütüphaneye taşı…", "Move to library…")),
                    )
                    .clicked()
                {
                    action = Some(RowAction::ToLibrary(movable));
                    ui.close();
                }
                if ui
                    .button(l("Listeden kaldır", "Remove from list"))
                    .clicked()
                {
                    action = Some(RowAction::RemoveFromProject(targets.clone()));
                    ui.close();
                }
            }
            if ui.button(l("Klasörde göster", "Show in folder")).clicked() {
                action = Some(RowAction::Reveal(path.to_path_buf()));
                ui.close();
            }
            if let Some(name) = &lib_name {
                ui.separator();
                if ui
                    .button(
                        RichText::new(l("Kalıcı olarak sil…", "Delete permanently…"))
                            .color(super::ACCENT),
                    )
                    .clicked()
                {
                    action = Some(RowAction::DeleteFromLibrary(name.clone()));
                    ui.close();
                }
            }
        });
        action
    }

    fn run_row_action(&mut self, a: RowAction) {
        match a {
            RowAction::Timeline(files) => self.add_to_timeline(&files, None),
            RowAction::Overlay(p) => self.add_image_overlay(p),
            RowAction::Pip(files) => self.add_pips(&files, self.playhead),
            RowAction::Music(p) => {
                self.set_music(p);
                self.inspector_tab = crate::app::InspectorTab::Music;
            }
            RowAction::Speech(p) => self.add_speech(vec![p], self.playhead),
            RowAction::ToProject(files) => {
                let n = self.project.add_media(&files);
                self.info(t!(
                    "{n} dosya proje medyasına eklendi",
                    "{n} file(s) added to project media"
                ));
            }
            RowAction::ToLibrary(files) => {
                self.file_confirm = Some(FileConfirm::MoveToLibrary(files));
            }
            RowAction::RemoveFromProject(files) => {
                self.project.media.retain(|m| !files.contains(m));
                self.media_selection.retain(|m| !files.contains(m));
            }
            RowAction::DeleteFromLibrary(name) => {
                self.file_confirm = Some(FileConfirm::DeleteFromLibrary(name));
            }
            RowAction::Reveal(p) => crate::util::reveal_in_file_manager(&p),
        }
    }

    /// Confirmations for moving files into the library and deleting files.
    /// Asks whether newly added audio files are speech or music.
    pub(crate) fn audio_choice_modal(&mut self, ctx: &egui::Context) {
        let Some(files) = self.audio_choice.clone() else {
            return;
        };
        // Some(true) speech, Some(false) music; `cancel` drops the files.
        let mut choice = None;
        let mut cancel = false;
        egui::Modal::new(egui::Id::unique("audio_choice")).show(ctx, |ui| {
            ui.set_width(420.0);
            ui.heading(l("Bu ses ne?", "What is this audio?"));
            ui.add_space(4.0);
            for f in files.iter().take(4) {
                let name = f.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
                ui.label(RichText::new(name).small().monospace());
            }
            if files.len() > 4 {
                ui.label(RichText::new(t!("…ve {} dosya daha", "…and {} more", files.len() - 4)).small());
            }
            ui.add_space(8.0);
            if ui
                .button(RichText::new(l("Konuşma / anlatım", "Speech / narration")).strong())
                .clicked()
            {
                choice = Some(true);
            }
            ui.label(
                RichText::new(l(
                    "Playhead'den itibaren konuşma kaydı olarak eklenir: altyazı bundan oluşturulur ve videonun sesi altında kısılır.",
                    "Added as a speech track from the playhead: subtitles are made from it, and the video's own sound is turned down under it.",
                ))
                .small()
                .color(ui.visuals().weak_text_color()),
            );
            ui.add_space(6.0);
            if ui.button(l("Arka plan müziği", "Background music")).clicked() {
                choice = Some(false);
            }
            ui.label(
                RichText::new(l(
                    "Videonun altında çalar, biri konuşunca kısılır. Projede tek müzik olur: ilk dosya kullanılır.",
                    "Plays under the video and dips while someone speaks. A project has one song: the first file is used.",
                ))
                .small()
                .color(ui.visuals().weak_text_color()),
            );
            ui.add_space(8.0);
            cancel = ui.button(l("İptal", "Cancel")).clicked();
        });
        if cancel {
            self.audio_choice = None;
        }
        match choice {
            Some(true) => {
                let files = self.audio_choice.take().unwrap_or_default();
                self.add_speech(files, self.playhead);
            }
            Some(false) => {
                if let Some(first) = self.audio_choice.take().and_then(|f| f.into_iter().next()) {
                    self.set_music(first);
                    self.inspector_tab = crate::app::InspectorTab::Music;
                }
            }
            None => {}
        }
    }

    pub(crate) fn file_confirm_modal(&mut self, ctx: &egui::Context) {
        let Some(confirm) = &self.file_confirm else {
            return;
        };
        let mut yes = false;
        let mut no = false;
        egui::Modal::new(egui::Id::unique("file_confirm")).show(ctx, |ui| {
            ui.set_width(420.0);
            match confirm {
                FileConfirm::MoveToLibrary(files) => {
                    ui.heading(l("Kütüphaneye taşı", "Move to library"));
                    ui.add_space(6.0);
                    ui.label(t!(
                        "{} dosya bulunduğu yerden Editify kütüphane klasörüne TAŞINACAK:",
                        "{} file(s) will be MOVED from where they are into Editify's library folder:",
                        files.len()
                    ));
                    ui.label(RichText::new(self.library.root().display().to_string()).monospace().small());
                    ui.add_space(4.0);
                    egui::ScrollArea::vertical().max_height(120.0).show(ui, |ui| {
                        for f in files {
                            ui.label(RichText::new(f.display().to_string()).small());
                        }
                    });
                    ui.add_space(4.0);
                    ui.label(
                        RichText::new(l(
                            "Bu proje yeni konumu kullanır. Bu dosyaları eski konumundan kullanan başka projeler onları bulamaz.",
                            "This project will use the new location. Other projects that use these files from their old place won't find them.",
                        ))
                        .small()
                        .color(ui.visuals().weak_text_color()),
                    );
                    ui.add_space(8.0);
                    ui.horizontal(|ui| {
                        yes = ui.button(l("Taşı", "Move")).clicked();
                        no = ui.button(l("İptal", "Cancel")).clicked();
                    });
                }
                FileConfirm::DeleteFromLibrary(name) => {
                    let path = self.library.root().join(name);
                    ui.heading(l("Kütüphaneden sil", "Delete from library"));
                    ui.add_space(6.0);
                    if self.project.uses(&path) {
                        ui.label(t!(
                            "“{name}” açık projede kullanılıyor. Silmeden önce timeline'dan (ve müzik / arka plan olarak) kaldırın.",
                            "“{name}” is used in the open project. Remove it from the timeline (and as music / background) first."
                        ));
                        ui.add_space(8.0);
                        no = ui.button(l("Tamam", "OK")).clicked();
                    } else {
                        ui.label(t!(
                            "“{name}” diskten kalıcı olarak silinecek. Bu geri alınamaz.",
                            "“{name}” will be deleted from disk permanently. This can't be undone."
                        ));
                        let users = self.projects_using(&path);
                        if !users.is_empty() {
                            ui.add_space(4.0);
                            ui.label(
                                RichText::new(t!(
                                    "Bu dosyayı kullanan projeler: {}",
                                    "Projects that use this file: {}",
                                    users.join(", ")
                                ))
                                .color(super::ACCENT),
                            );
                        }
                        ui.add_space(8.0);
                        ui.horizontal(|ui| {
                            yes = ui
                                .button(RichText::new(l("Kalıcı olarak sil", "Delete permanently")).color(super::ACCENT))
                                .clicked();
                            no = ui.button(l("İptal", "Cancel")).clicked();
                        });
                    }
                }
                FileConfirm::DeleteProject(path) => {
                    let name = path
                        .file_stem()
                        .map(|s| s.to_string_lossy().into_owned())
                        .unwrap_or_default();
                    ui.heading(l("Projeyi sil", "Delete project"));
                    ui.add_space(6.0);
                    ui.label(t!(
                        "“{name}” proje dosyası kalıcı olarak silinecek. Bu geri alınamaz.",
                        "The project file “{name}” will be deleted permanently. This can't be undone."
                    ));
                    ui.label(
                        RichText::new(l(
                            "Projenin kullandığı video ve ses dosyaları ile kütüphane dosyaları silinmez.",
                            "The video and audio files it uses, and library files, are not deleted.",
                        ))
                        .small()
                        .color(ui.visuals().weak_text_color()),
                    );
                    ui.add_space(8.0);
                    ui.horizontal(|ui| {
                        yes = ui
                            .button(RichText::new(l("Kalıcı olarak sil", "Delete permanently")).color(super::ACCENT))
                            .clicked();
                        no = ui.button(l("İptal", "Cancel")).clicked();
                    });
                }
            }
        });
        if !(yes || no) {
            return;
        }
        let confirm = self.file_confirm.take();
        if !yes {
            return;
        }
        match confirm {
            Some(FileConfirm::MoveToLibrary(files)) => self.move_to_library(&files),
            Some(FileConfirm::DeleteFromLibrary(name)) => {
                let path = self.library.root().join(&name);
                match self.library.delete(&name) {
                    Ok(()) => {
                        self.project.media.retain(|m| *m != path);
                        self.media_selection.retain(|m| *m != path);
                        self.media_cache.forget(&path);
                        self.info(t!("“{name}” silindi", "“{name}” deleted"));
                    }
                    Err(e) => self.error(e.to_string()),
                }
            }
            Some(FileConfirm::DeleteProject(path)) => self.delete_project(&path),
            None => {}
        }
    }
}
