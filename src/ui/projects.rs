//! The project manager: recent projects to open, forget or delete.

use crate::ui::theme::Bold;
use eframe::egui::{self, RichText};

use crate::app::{EditorApp, FileConfirm};
use crate::file_actions::PendingAction;
use crate::i18n::l;

impl EditorApp {
    pub(crate) fn projects_modal(&mut self, ctx: &egui::Context) {
        if !self.projects_open || self.file_confirm.is_some() {
            return;
        }
        let mut open = None;
        let mut forget = None;
        let mut delete = None;
        let mut close = false;
        let resp = egui::Modal::new(egui::Id::unique("projects")).show(ctx, |ui| {
            ui.set_width(520.0);
            ui.heading(l("Projeler", "Projects"));
            ui.add_space(6.0);
            let weak = ui.visuals().weak_text_color();
            if self.settings.recent.is_empty() {
                ui.label(
                    RichText::new(l(
                        "Henüz kaydedilmiş ya da açılmış proje yok.",
                        "No projects saved or opened yet.",
                    ))
                    .color(weak),
                );
            }
            egui::ScrollArea::vertical()
                .max_height(360.0)
                .show(ui, |ui| {
                    for p in &self.settings.recent {
                        let exists = p.is_file();
                        let current = self.project_path.as_ref() == Some(p);
                        ui.horizontal(|ui| {
                            ui.vertical(|ui| {
                                let name = p
                                    .file_stem()
                                    .map(|s| s.to_string_lossy().into_owned())
                                    .unwrap_or_default();
                                let title = if current {
                                    format!("{name}  ({})", l("açık", "open"))
                                } else {
                                    name
                                };
                                ui.label(RichText::new(title).bold());
                                let info = if exists {
                                    let age = std::fs::metadata(p)
                                        .and_then(|m| m.modified())
                                        .ok()
                                        .and_then(|t| t.elapsed().ok())
                                        .map(crate::autosave::human_age)
                                        .unwrap_or_default();
                                    format!(
                                        "{} · {age}",
                                        p.parent()
                                            .map(|d| d.display().to_string())
                                            .unwrap_or_default()
                                    )
                                } else {
                                    l("Dosya bulunamadı", "File not found").to_string()
                                };
                                ui.label(RichText::new(info).small().color(weak));
                            });
                            ui.with_layout(
                                egui::Layout::right_to_left(egui::Align::Center),
                                |ui| {
                                    if ui
                                        .add_enabled(
                                            exists,
                                            egui::Button::new(l("Sil…", "Delete…")),
                                        )
                                        .clicked()
                                    {
                                        delete = Some(p.clone());
                                    }
                                    if ui
                                        .add(
                                            super::icons::IconButton::new(
                                                super::icons::Icon::Close,
                                            )
                                            .small(),
                                        )
                                        .on_hover_text(l(
                                            "Listeden kaldır (dosya silinmez)",
                                            "Remove from the list (the file isn't deleted)",
                                        ))
                                        .clicked()
                                    {
                                        forget = Some(p.clone());
                                    }
                                    if ui
                                        .add_enabled(
                                            exists && !current,
                                            egui::Button::new(l("Aç", "Open")),
                                        )
                                        .clicked()
                                    {
                                        open = Some(p.clone());
                                    }
                                },
                            );
                        });
                        ui.separator();
                    }
                });
            ui.add_space(6.0);
            if ui.button(l("Kapat", "Close")).clicked() {
                close = true;
            }
        });
        if resp.should_close() || close {
            self.projects_open = false;
        }
        if let Some(p) = forget {
            self.settings.recent.retain(|r| *r != p);
            self.settings.save();
        }
        if let Some(p) = delete {
            self.file_confirm = Some(FileConfirm::DeleteProject(p));
        }
        if let Some(p) = open {
            self.projects_open = false;
            self.request(PendingAction::Open(p));
        }
    }

    /// Deletes a project file (never the media it uses). If it is the open
    /// project, an empty project takes its place.
    pub(crate) fn delete_project(&mut self, path: &std::path::Path) {
        match std::fs::remove_file(path) {
            Ok(()) => {
                self.settings.recent.retain(|r| r != path);
                self.settings.save();
                if self.project_path.as_deref() == Some(path) {
                    self.new_project_now();
                }
                let name = path
                    .file_stem()
                    .map(|s| s.to_string_lossy().into_owned())
                    .unwrap_or_default();
                self.info(t!("“{name}” projesi silindi", "Project “{name}” deleted"));
            }
            Err(e) => self.error(t!(
                "Proje silinemedi: {e}",
                "Couldn't delete the project: {e}"
            )),
        }
    }
}
