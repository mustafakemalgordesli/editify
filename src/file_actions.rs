//! Project-level actions on the editor: undo/redo, new/open/save, and the
//! "unsaved changes" confirmation shown before discarding work.

use std::path::PathBuf;

use eframe::egui::{self, RichText, ViewportCommand};

use crate::app::EditorApp;
use crate::history::{Snapshot, same_edits};
use crate::i18n::l;
use crate::project::{EnhanceState, Project};
use crate::project_file::{self, EXTENSION};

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
    pub(crate) fn commit_history(&mut self, ctx: &egui::Context) {
        if !ctx.input(|i| i.pointer.any_down()) {
            self.history.commit(&self.project.snapshot());
        }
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
            pips,
        } = snapshot;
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

    /// Runs `action`, asking first if there are unsaved changes.
    pub(crate) fn request(&mut self, action: PendingAction) {
        if self.is_dirty() {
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

    fn perform(&mut self, action: PendingAction) {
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
                        self.info(t!("Proje açıldı ({n} klip)", "Project opened ({n} clips)"));
                    } else {
                        self.error(t!(
                            "{} klip bulunamadı: {}",
                            "{} clip(s) not found: {}",
                            loaded.missing.len(),
                            loaded.missing.join(", ")
                        ));
                    }
                }
                Err(e) => self.error(t!(
                    "Proje açılamadı: {e:#}",
                    "Couldn't open the project: {e:#}"
                )),
            },
            PendingAction::Quit => {
                // The user saved or chose to discard: no recovery needed.
                crate::autosave::clear_recovery();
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
        if self.recovery_offer.is_none() {
            crate::autosave::clear_recovery();
        }
        self.autosaved = project.snapshot();
        self.reset_playback();
        self.project = project;
        self.selected = self.project.clips.first().map(|c| c.id);
        self.history.reset(&self.project.snapshot());
        self.saved = self.project.snapshot();
        self.project_path = path;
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

    fn save_to(&mut self, path: PathBuf) -> bool {
        match project_file::save(&self.project, &path) {
            Ok(()) => {
                self.saved = self.project.snapshot();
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

    // ---------- window ----------

    /// Keeps the window title in sync and intercepts closing with unsaved work.
    pub(crate) fn window_housekeeping(&mut self, ctx: &egui::Context) {
        let name = self
            .project_path
            .as_ref()
            .and_then(|p| p.file_stem())
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| l("Adsız", "Untitled").into());
        let title = format!(
            "{name}{} — Editify",
            if self.is_dirty() { " •" } else { "" }
        );
        if title != self.window_title {
            ctx.send_viewport_cmd(ViewportCommand::Title(title.clone()));
            self.window_title = title;
        }

        if ctx.input(|i| i.viewport().close_requested()) && !self.quit_allowed && self.is_dirty() {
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
            return; // never overwrite a recovery the user hasn't answered yet
        }
        if !self.is_dirty() {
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
                    crate::autosave::clear_recovery();
                })
            }
            _ => crate::autosave::write_recovery(&self.project, self.project_path.as_deref()),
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
            let _ = crate::autosave::write_recovery(&self.project, self.project_path.as_deref());
        } else {
            crate::autosave::clear_recovery();
        }
    }

    pub(crate) fn recovery_modal(&mut self, ctx: &egui::Context) {
        let Some(r) = self.recovery_offer.clone() else {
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
                    .button(RichText::new(l("Geri yükle", "Restore")).strong())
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
            Some(true) => match crate::autosave::load_recovery(&r) {
                Ok(loaded) => {
                    let n = loaded.project.clips.len();
                    let missing = loaded.missing.clone();
                    self.load_project(loaded.project, loaded.autosave_of);
                    // Restored work is unsaved until the user saves it.
                    self.saved = Default::default();
                    self.recovery_offer = None;
                    if missing.is_empty() {
                        self.info(t!(
                            "Çalışma geri yüklendi ({n} klip). Kaydetmeyi unutmayın.",
                            "Work restored ({n} clips). Don't forget to save."
                        ));
                    } else {
                        self.error(t!(
                            "Geri yüklendi; {} dosya bulunamadı: {}",
                            "Restored; {} file(s) not found: {}",
                            missing.len(),
                            missing.join(", ")
                        ));
                    }
                }
                Err(e) => {
                    self.recovery_offer = None;
                    self.error(t!("Geri yüklenemedi: {e:#}", "Couldn't restore: {e:#}"));
                }
            },
            Some(false) => {
                crate::autosave::clear_recovery();
                self.recovery_offer = None;
            }
            None => {}
        }
    }

    pub(crate) fn confirm_modal(&mut self, ctx: &egui::Context) {
        let Some(action) = self.confirm.clone() else {
            return;
        };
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
                    .button(RichText::new(l("Kaydet", "Save")).strong())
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
