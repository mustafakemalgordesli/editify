//! Project-level actions on the editor: undo/redo, new/open/save, and the
//! "unsaved changes" confirmation shown before discarding work.

use crate::ui::theme::Bold;
use std::path::PathBuf;

use eframe::egui::{self, RichText, ViewportCommand};

use crate::app::EditorApp;
use crate::history::{Snapshot, same_edits};
use crate::i18n::l;
use crate::project::{EnhanceState, Project};
use crate::project_file::{self, EXTENSION};

/// The "files not found" dialog after opening a project.
pub struct Relink {
    pub project: PathBuf,
    /// Media paths as stored in the project file.
    pub missing: Vec<PathBuf>,
    /// Stored path → where the user found it.
    pub found: std::collections::HashMap<PathBuf, PathBuf>,
}

/// Something that would replace or close the current project.
#[derive(Clone, Debug, PartialEq)]
pub enum PendingAction {
    New,
    Open(PathBuf),
    Quit,
}

impl EditorApp {
    pub(crate) fn is_dirty(&self) -> bool {
        !same_edits(&self.saved, &self.project.snapshot())
    }

    // ---------- undo / redo ----------

    /// Records finished edits as undo steps. Called once per frame; waits while
    /// a mouse button is held so a whole drag becomes a single step.
    /// Records an undo step if the edits changed. Copying the project to
    /// compare is skipped on frames where nothing could have changed: no
    /// input and no edit revision (e.g. while just playing).
    pub(crate) fn commit_history(&mut self, ctx: &egui::Context) {
        let (down, active) = ctx.input(|i| (i.pointer.any_down(), !i.events.is_empty()));
        if down || (!active && self.project.revision == self.checked_rev) {
            return;
        }
        self.commit_history_now();
    }

    /// Records the current edits as an undo step right away (for changes
    /// that don't come from the mouse or keyboard, e.g. AI control).
    pub(crate) fn commit_history_now(&mut self) {
        let snap = self.project.snapshot();
        self.history.commit(&snap);
        self.dirty = !same_edits(&self.saved, &snap);
        self.checked_rev = self.project.revision;
    }

    /// Recomputes the unsaved-changes flag after `saved` changed.
    pub(crate) fn refresh_dirty(&mut self) {
        self.dirty = self.is_dirty();
    }

    pub(crate) fn undo(&mut self) {
        match self.history.undo(&self.project.snapshot()) {
            Some(s) => self.restore(s),
            None => self.info(l("Geri alınacak bir şey yok", "Nothing to undo")),
        }
    }

    pub(crate) fn redo(&mut self) {
        match self.history.redo(&self.project.snapshot()) {
            Some(s) => self.restore(s),
            None => self.info(l("Yinelenecek bir şey yok", "Nothing to redo")),
        }
    }

    fn restore(&mut self, snapshot: Snapshot) {
        let Snapshot {
            mut clips,
            style,
            format,
            fill,
            music,
            titles,
            media,
            voiceovers,
            voiceover_duck,
            sfx,
            pips,
            markers,
            opening,
            closing,
            dim,
            progress,
        } = snapshot;
        self.project.dim = dim;
        self.project.progress = progress;
        self.project.markers = markers;
        self.project.opening = opening;
        self.project.closing = closing;
        self.project.set_pips(pips);
        if self
            .selected_pip
            .is_some_and(|id| self.project.pip_index(id).is_none())
        {
            self.selected_pip = None;
        }
        self.project.media = media;
        self.project.set_voiceovers(voiceovers);
        self.project.voiceover_duck = voiceover_duck;
        self.project.sfx = sfx;
        self.project.music = music;
        self.project.set_titles(titles);
        if self
            .selected_title
            .is_some_and(|id| self.project.title_index(id).is_none())
        {
            self.selected_title = None;
        }
        self.project.caption_style = style;
        self.project.format = format;
        self.project.fill = fill;
        // Keep finished audio analyses so undo doesn't trigger a re-analysis.
        for c in &mut clips {
            if let Some(cur) = self.project.clips.iter().find(|o| o.id == c.id)
                && matches!(cur.enhance_state, EnhanceState::Ready { range, .. } if range == c.range())
            {
                c.enhance_state = cur.enhance_state.clone();
            }
        }
        self.project.set_clips(clips);
        if self.selected_index().is_none() {
            self.selected = self.project.clips.first().map(|c| c.id);
        }
        self.seek(self.playhead.min(self.project.duration()));
    }

    // ---------- new / open / save ----------

    /// Runs `action`, asking first if there are unsaved changes (or, when
    /// quitting, a running export).
    pub(crate) fn request(&mut self, action: PendingAction) {
        if self.is_dirty() || (action == PendingAction::Quit && self.exporting()) {
            self.confirm = Some(action);
        } else {
            self.perform(action);
        }
    }

    /// Opens a project given on the command line (no unsaved work yet).
    pub(crate) fn open_on_start(&mut self, path: PathBuf) {
        if self.recovery_offer.is_none() {
            self.perform(PendingAction::Open(path));
        }
    }

    pub(crate) fn request_open(&mut self) {
        if let Some(path) = rfd::FileDialog::new()
            .add_filter(l("Editify projesi", "Editify project"), &[EXTENSION])
            .pick_file()
        {
            self.request(PendingAction::Open(path));
        }
    }

    pub(crate) fn perform(&mut self, action: PendingAction) {
        match action {
            PendingAction::New => {
                self.load_project(Project::default(), None);
                self.info(l("Yeni proje", "New project"));
            }
            PendingAction::Open(path) => match project_file::open(&path) {
                Ok(loaded) => {
                    let n = loaded.project.clips.len();
                    self.settings.remember(&path);
                    self.load_project(loaded.project, Some(path));
                    if loaded.missing.is_empty() {
                        let ps = crate::i18n::plural_s(n);
                        self.info(t!(
                            "Proje açıldı ({n} klip)",
                            "Project opened ({n} clip{ps})"
                        ));
                    } else {
                        // Offer to find the files that moved.
                        let project = self.project_path.clone().expect("just opened");
                        self.relink = Some(Relink {
                            project,
                            missing: loaded.missing,
                            found: Default::default(),
                        });
                    }
                }
                Err(e) => self.error(t!(
                    "Proje açılamadı: {e:#}",
                    "Couldn't open the project: {e:#}"
                )),
            },
            PendingAction::Quit => {
                // The user saved or chose to discard: no recovery needed.
                self.recovery_file.clear();
                self.quit_allowed = true;
                self.quit_requested = true;
            }
        }
    }

    /// Replaces the open project with an empty one, without asking.
    pub(crate) fn new_project_now(&mut self) {
        self.load_project(Project::default(), None);
    }

    fn load_project(&mut self, project: Project, path: Option<PathBuf>) {
        // The previous project was saved or discarded on purpose.
        self.recovery_file.clear();
        self.autosaved = project.snapshot();
        self.reset_playback();
        self.project = project;
        self.selected = self.project.clips.first().map(|c| c.id);
        self.history.reset(&self.project.snapshot());
        self.saved = self.project.snapshot();
        self.project_path = path;
        self.dirty = false;
    }

    /// Saves to the current file, or asks for one. Returns true on success.
    pub(crate) fn save(&mut self) -> bool {
        match self.project_path.clone() {
            Some(path) => self.save_to(path),
            None => self.save_as(),
        }
    }

    pub(crate) fn save_as(&mut self) -> bool {
        let name = self
            .project_path
            .as_ref()
            .and_then(|p| p.file_name())
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| t!("proje.{EXTENSION}", "project.{EXTENSION}"));
        let Some(mut path) = rfd::FileDialog::new()
            .set_file_name(name)
            .add_filter(l("Editify projesi", "Editify project"), &[EXTENSION])
            .save_file()
        else {
            return false;
        };
        if path.extension().is_none_or(|e| e != EXTENSION) {
            path.set_extension(EXTENSION);
        }
        self.save_to(path)
    }

    pub(crate) fn save_to(&mut self, path: PathBuf) -> bool {
        self.commit_caption_edit();
        match project_file::save(&self.project, &path) {
            Ok(()) => {
                self.saved = self.project.snapshot();
                self.dirty = false;
                self.info(t!("Kaydedildi: {}", "Saved: {}", path.display()));
                self.settings.remember(&path);
                self.project_path = Some(path);
                true
            }
            Err(e) => {
                self.error(t!("Kaydedilemedi: {e:#}", "Couldn't save: {e:#}"));
                false
            }
        }
    }

    // ---------- missing media ----------

    /// The "files not found" dialog: locate each file, or search a folder.
    pub(crate) fn relink_modal(&mut self, ctx: &egui::Context) {
        let Some(r) = &mut self.relink else {
            return;
        };
        let mut apply = false;
        let mut skip = false;
        let mut remove = false;
        let mut pick: Option<PathBuf> = None;
        let mut search = false;
        egui::Modal::new(egui::Id::unique("relink")).show(ctx, |ui| {
            ui.set_width(480.0);
            ui.heading(l("Bulunamayan dosyalar", "Files not found"));
            ui.label(
                egui::RichText::new(l(
                    "Bu projenin kullandığı bazı dosyalar taşınmış ya da silinmiş. Yerlerini gösterin; proje onlarla yeniden açılır. Atlarsanız projede saklanırlar ve dosyalar geri geldiğinde yerlerine dönerler.",
                    "Some files this project uses were moved or deleted. Show where they are and the project reopens with them. If you skip, they stay saved in the project and return when the files do.",
                ))
                .small(),
            );
            ui.add_space(6.0);
            egui::ScrollArea::vertical().max_height(220.0).show(ui, |ui| {
                for m in &r.missing {
                    ui.horizontal(|ui| {
                        let name = m
                            .file_name()
                            .map(|n| n.to_string_lossy().into_owned())
                            .unwrap_or_default();
                        match r.found.get(m) {
                            Some(f) => {
                                ui.label(egui::RichText::new(format!("✓ {name}")).bold())
                                    .on_hover_text(f.display().to_string());
                            }
                            None => {
                                ui.label(egui::RichText::new(format!("✕ {name}")).color(crate::ui::ACCENT))
                                    .on_hover_text(m.display().to_string());
                            }
                        }
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if ui.small_button(l("Bul…", "Locate…")).clicked() {
                                pick = Some(m.clone());
                            }
                        });
                    });
                }
            });
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                if ui
                    .button(l("Klasörde ara…", "Search a folder…"))
                    .on_hover_text(l(
                        "Seçtiğiniz klasörde (ve alt klasörlerinde) aynı adlı dosyaları bulur",
                        "Finds files with the same names in the folder you choose (and below)",
                    ))
                    .clicked()
                {
                    search = true;
                }
                if ui
                    .add_enabled(!r.found.is_empty(), egui::Button::new(l("Uygula", "Apply")))
                    .clicked()
                {
                    apply = true;
                }
                if ui.button(l("Atla", "Skip")).clicked() {
                    skip = true;
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui
                        .button(l("Projeden çıkar", "Remove from project"))
                        .on_hover_text(l(
                            "Bulunamayan dosyaları ve düzenlemelerini projeden siler. Proje kaydedilene kadar dosyası değişmez.",
                            "Deletes the missing files and their edits from the project. The project file doesn't change until it's saved.",
                        ))
                        .clicked()
                    {
                        remove = true;
                    }
                });
            });
        });
        if let Some(m) = pick {
            let ext: Vec<String> = m
                .extension()
                .map(|e| vec![e.to_string_lossy().into_owned()])
                .unwrap_or_default();
            let mut dialog = rfd::FileDialog::new();
            if !ext.is_empty() {
                dialog = dialog.add_filter(l("Aynı tür", "Same type"), &ext);
            }
            if let Some(f) = dialog
                .add_filter(l("Tüm dosyalar", "All files"), &["*"])
                .pick_file()
                && let Some(r) = &mut self.relink
            {
                r.found.insert(m, f);
            }
        }
        if search
            && let Some(dir) = rfd::FileDialog::new().pick_folder()
            && let Some(r) = &mut self.relink
        {
            let still: Vec<PathBuf> = r
                .missing
                .iter()
                .filter(|m| !r.found.contains_key(*m))
                .cloned()
                .collect();
            let hits = project_file::search_folder(&still, &dir);
            let n = hits.len();
            r.found.extend(hits);
            self.info(t!("{n} dosya bulundu", "{n} file(s) found"));
        }
        if skip {
            let n = self.relink.take().map_or(0, |r| r.missing.len());
            self.error(t!(
                "{n} dosya olmadan açıldı; projede saklanıyorlar",
                "Opened without {n} file(s); they stay saved in the project"
            ));
        }
        if remove && let Some(r) = self.relink.take() {
            self.project.forget_missing(&r.missing);
            // Not an edit that can be compared: the file still lists them.
            self.saved = Default::default();
            self.refresh_dirty();
            self.info(t!(
                "{} dosya projeden çıkarıldı",
                "{} file(s) removed from the project",
                r.missing.len()
            ));
        }
        if apply {
            self.apply_relink();
        }
    }

    /// Reopens the project with the files found in the "files not found"
    /// dialog (which stays open for any still missing).
    pub(crate) fn apply_relink(&mut self) {
        let Some(r) = self.relink.take() else {
            return;
        };
        match project_file::open_with(&r.project, &r.found) {
            Ok(loaded) => {
                self.load_project(loaded.project, Some(r.project.clone()));
                // The file on disk still has the old paths until saved.
                self.saved = Default::default();
                self.refresh_dirty();
                if loaded.missing.is_empty() {
                    self.info(l(
                        "Tüm dosyalar bağlandı; projeyi kaydetmeyi unutmayın",
                        "All files relinked; don't forget to save the project",
                    ));
                } else {
                    self.relink = Some(Relink {
                        project: r.project,
                        missing: loaded.missing,
                        found: r.found,
                    });
                }
            }
            Err(e) => self.error(format!("{e:#}")),
        }
    }

    // ---------- window ----------

    /// Keeps the window title in sync and intercepts closing with unsaved work.
    /// The project's file name without extension, or "Untitled".
    pub(crate) fn project_name(&self) -> String {
        self.project_path
            .as_ref()
            .and_then(|p| p.file_stem())
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| l("Adsız", "Untitled").into())
    }

    pub(crate) fn window_housekeeping(&mut self, ctx: &egui::Context) {
        let name = self.project_name();
        let title = format!("{name}{} — Editify", if self.dirty { " •" } else { "" });
        if title != self.window_title {
            ctx.send_viewport_cmd(ViewportCommand::Title(title.clone()));
            self.window_title = title;
        }

        if ctx.input(|i| i.viewport().close_requested())
            && !self.quit_allowed
            && (self.is_dirty() || self.exporting())
        {
            ctx.send_viewport_cmd(ViewportCommand::CancelClose);
            self.confirm = Some(PendingAction::Quit);
        }
        if std::mem::take(&mut self.quit_requested) {
            ctx.send_viewport_cmd(ViewportCommand::Close);
        }
    }

    // ---------- autosave ----------

    /// Called every frame: autosaves unsaved work at most every 30 seconds.
    /// Saved projects are written to their own file (if enabled); everything
    /// else goes to the recovery file.
    pub(crate) fn autosave_tick(&mut self, ctx: &egui::Context) {
        if self.recovery_offer.is_some() {
            return; // the user hasn't answered yet, so there's nothing to save
        }
        if !self.dirty {
            return;
        }
        if self.autosave_at.elapsed() < crate::autosave::INTERVAL
            || ctx.input(|i| i.pointer.any_down())
        {
            ctx.request_repaint_after(std::time::Duration::from_secs(5));
            return;
        }
        self.autosave_at = std::time::Instant::now();
        let now = self.project.snapshot();
        if same_edits(&self.autosaved, &now) {
            return;
        }
        self.autosaved = now;
        let in_place = self.settings.autosave_project && self.project_path.is_some();
        let result = match (&self.project_path, in_place) {
            (Some(path), true) => {
                let path = path.clone();
                crate::project_file::save(&self.project, &path).map(|_| {
                    self.saved = self.project.snapshot();
                    self.dirty = false;
                    self.recovery_file.clear();
                })
            }
            _ => self
                .recovery_file
                .write(&self.project, self.project_path.as_deref()),
        };
        match result {
            Ok(()) => self.last_autosave = Some(std::time::SystemTime::now()),
            Err(e) => self.error(t!(
                "Otomatik kayıt başarısız: {e:#}",
                "Autosave failed: {e:#}"
            )),
        }
    }

    /// On exit: keep a fresh recovery copy if work is unsaved (e.g. quit from
    /// the Dock skipped the prompt), otherwise remove it.
    pub(crate) fn autosave_on_exit(&mut self) {
        if self.recovery_offer.is_some() {
            return;
        }
        if self.is_dirty() && !self.quit_allowed {
            let _ = self
                .recovery_file
                .write(&self.project, self.project_path.as_deref());
        } else {
            self.recovery_file.clear();
        }
    }

    pub(crate) fn recovery_modal(&mut self, ctx: &egui::Context) {
        let Some(r) = &self.recovery_offer else {
            return;
        };
        let mut choice = None;
        egui::Modal::new(egui::Id::unique("recovery_modal")).show(ctx, |ui| {
            ui.set_width(380.0);
            ui.heading(l("Kaydedilmemiş çalışma bulundu", "Unsaved work found"));
            ui.add_space(4.0);
            ui.label(t!(
                "Editify son seferde çalışmanız kaydedilmeden kapandı. Otomatik kayıt: {}.",
                "Editify closed last time before your work was saved. Autosaved: {}.",
                r.age()
            ));
            ui.add_space(10.0);
            ui.horizontal(|ui| {
                if ui
                    .button(RichText::new(l("Geri yükle", "Restore")).bold())
                    .clicked()
                {
                    choice = Some(true);
                }
                if ui.button(l("Sil", "Delete")).clicked() {
                    choice = Some(false);
                }
            });
        });
        match choice {
            Some(true) => match r.load() {
                Ok(loaded) => {
                    let n = loaded.project.clips.len();
                    let missing = loaded.missing.clone();
                    self.load_project(loaded.project, loaded.autosave_of);
                    // Restored work is unsaved until the user saves it.
                    self.saved = Default::default();
                    self.refresh_dirty();
                    if let Some(r) = self.recovery_offer.take() {
                        self.recovery_file.adopt(r);
                    }
                    if missing.is_empty() {
                        let ps = crate::i18n::plural_s(n);
                        self.info(t!(
                            "Çalışma geri yüklendi ({n} klip). Kaydetmeyi unutmayın.",
                            "Work restored ({n} clip{ps}). Don't forget to save."
                        ));
                    } else {
                        self.error(t!(
                            "Geri yüklendi; {} dosya bulunamadı: {}",
                            "Restored; {} file(s) not found: {}",
                            missing.len(),
                            crate::util::path_list(&missing)
                        ));
                    }
                }
                Err(e) => {
                    self.recovery_offer = None;
                    self.error(t!(
                        "Geri yüklenemedi, kurtarma dosyası saklandı: {e:#}",
                        "Couldn't restore; the recovery file was kept: {e:#}"
                    ));
                }
            },
            Some(false) => {
                if let Some(r) = self.recovery_offer.take() {
                    r.delete();
                }
                // Another window may have been lost too.
                self.recovery_offer = crate::autosave::find_recovery();
            }
            None => {}
        }
    }

    /// Quitting while an export runs: asks before stopping it. Unsaved
    /// changes are asked about afterwards.
    fn quit_export_modal(&mut self, ctx: &egui::Context) {
        let mut stop = false;
        let mut stay = false;
        egui::Modal::new(egui::Id::unique("quit_export_modal")).show(ctx, |ui| {
            ui.set_width(360.0);
            ui.heading(l("Dışa aktarma sürüyor", "An export is running"));
            ui.add_space(4.0);
            ui.label(l(
                "Şimdi çıkarsanız video tamamlanmaz ve yarım kalan dosya silinir.",
                "If you quit now, the video won't be finished and the partial file is deleted.",
            ));
            ui.add_space(10.0);
            ui.horizontal(|ui| {
                let text = RichText::new(l("Dışa aktarmaya devam et", "Keep exporting"));
                stay = ui.button(text.bold()).clicked();
                stop = ui.button(l("Durdur ve çık", "Stop and quit")).clicked();
            });
        });
        if stay {
            self.confirm = None;
        }
        if stop {
            self.export = None;
            if !self.is_dirty() {
                self.confirm = None;
                self.perform(PendingAction::Quit);
            }
        }
    }

    pub(crate) fn confirm_modal(&mut self, ctx: &egui::Context) {
        let Some(action) = self.confirm.clone() else {
            return;
        };
        if action == PendingAction::Quit {
            if self.exporting() {
                self.quit_export_modal(ctx);
                return;
            }
            if !self.is_dirty() {
                // The export ended while asking: show how it went instead.
                self.confirm = None;
                return;
            }
        }
        let verb = match action {
            PendingAction::New => l("Yeni proje açmadan", "starting a new project"),
            PendingAction::Open(_) => l("Başka bir proje açmadan", "opening another project"),
            PendingAction::Quit => l("Çıkmadan", "quitting"),
        };
        let mut choice = None;
        egui::Modal::new(egui::Id::unique("confirm_modal")).show(ctx, |ui| {
            ui.set_width(360.0);
            ui.heading(l("Kaydedilmemiş değişiklikler", "Unsaved changes"));
            ui.add_space(4.0);
            ui.label(t!(
                "{verb} önce değişiklikleri kaydetmek ister misiniz?",
                "Do you want to save your changes before {verb}?"
            ));
            ui.add_space(10.0);
            ui.horizontal(|ui| {
                if ui
                    .button(RichText::new(l("Kaydet", "Save")).bold())
                    .clicked()
                {
                    choice = Some("save");
                }
                if ui.button(l("Kaydetme", "Don't save")).clicked() {
                    choice = Some("discard");
                }
                if ui.button(l("İptal", "Cancel")).clicked() {
                    choice = Some("cancel");
                }
            });
        });
        match choice {
            Some("save") => {
                self.confirm = None;
                if self.save() {
                    self.perform(action);
                }
            }
            Some("discard") => {
                self.confirm = None;
                self.perform(action);
            }
            Some(_) => self.confirm = None,
            None => {}
        }
    }
}
