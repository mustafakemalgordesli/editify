//! The "AI control (MCP)" window: turning the server on and off, and the
//! setup lines for AI clients.

use eframe::egui::{self, RichText};

use crate::app::EditorApp;
use crate::i18n::l;

/// A copyable block of setup text.
fn snippet(ui: &mut egui::Ui, title: &str, text: &str) {
    ui.add_space(6.0);
    ui.horizontal(|ui| {
        ui.label(RichText::new(title).strong());
        if ui.small_button(l("Kopyala", "Copy")).clicked() {
            ui.ctx().copy_text(text.to_owned());
        }
    });
    let mut shown = text.to_owned();
    ui.add(
        egui::TextEdit::multiline(&mut shown)
            .font(egui::TextStyle::Monospace)
            .desired_width(f32::INFINITY)
            .desired_rows(text.lines().count().max(1)),
    );
}

impl EditorApp {
    pub(crate) fn mcp_modal(&mut self, ctx: &egui::Context) {
        if !self.mcp_open {
            return;
        }
        let exe = std::env::current_exe()
            .map(|p| p.display().to_string())
            .unwrap_or_else(|_| "editify".into());
        let mut on = self.mcp.is_some();
        let mut close = false;
        let resp = egui::Modal::new(egui::Id::unique("mcp_modal")).show(ctx, |ui| {
            ui.set_width(520.0);
            ui.heading(l("Yapay zekâ kontrolü (MCP)", "AI control (MCP)"));
            ui.add_space(4.0);
            ui.label(l(
                "Claude, Cursor gibi yapay zekâ asistanları Model Context Protocol ile Editify'ı \
                 yönetebilir: medya ekleme, kesme, yazı, altyazı, efekt, dışa aktarma… Her değişiklik \
                 ekranda görünür ve geri alınabilir. Sunucu sadece bu bilgisayardan erişilebilir.",
                "AI assistants such as Claude or Cursor can control Editify through the Model Context \
                 Protocol: adding media, cutting, text, subtitles, effects, exporting… Every change \
                 shows here and can be undone. The server is reachable from this computer only.",
            ));
            ui.add_space(8.0);
            ui.checkbox(
                &mut on,
                l(
                    "Yapay zekâ asistanlarının Editify'ı kontrol etmesine izin ver",
                    "Let AI assistants control Editify",
                ),
            );
            if let Some(h) = &self.mcp {
                ui.add_space(4.0);
                let client = h.activity.client.lock().ok().and_then(|c| c.clone());
                let status = match client {
                    Some(c) => t!("Bağlı: {c}", "Connected: {c}"),
                    None => l("Bağlantı bekleniyor", "Waiting for a connection").to_string(),
                };
                ui.label(
                    RichText::new(format!("● {status} — {}", h.url()))
                        .color(crate::ui::theme::accent(ui.visuals()).0),
                );
            }
            ui.add_space(6.0);
            ui.separator();
            ui.label(l(
                "Asistanınıza ekleyin (Editify kapalıysa ilk komutta açılır):",
                "Add it to your assistant (Editify opens on the first command if it's closed):",
            ));
            snippet(ui, "Claude Code", &format!("claude mcp add editify -- \"{exe}\" mcp"));
            let json = serde_json::to_string_pretty(&serde_json::json!({
                "mcpServers": {"editify": {"command": exe, "args": ["mcp"]}}
            }))
            .unwrap_or_default();
            snippet(ui, "Claude Desktop / Cursor (JSON)", &json);
            if let Some(h) = &self.mcp {
                snippet(
                    ui,
                    l("Doğrudan HTTP (bu oturum için)", "Direct HTTP (this session)"),
                    &format!("URL: {}\nAuthorization: Bearer {}", h.url(), h.token),
                );
            }
            ui.add_space(8.0);
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui.button(l("Kapat", "Close")).clicked() {
                    close = true;
                }
            });
        });
        if on != self.mcp.is_some() {
            self.set_mcp(on, true);
        }
        if resp.should_close() || close {
            self.mcp_open = false;
        }
    }
}
