// Release builds on Windows are GUI apps (no console window behind the editor).
#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

#[macro_use]
mod i18n;
mod app;
mod autocut;
mod autosave;
mod captions;
mod cli;
mod edge_fade;
mod file_actions;
mod fonts;
mod history;
mod keyframes;
mod library;
mod logs;
mod mcp;
mod media;
mod media_bin;
mod pip;
mod progress_bar;
mod project;
mod project_file;
mod sfx;
mod stickers;
mod subtitles;
#[cfg(test)]
mod testing;
mod titles;
mod ui;
mod update;
mod util;
mod voiceover;

use eframe::egui;

fn main() -> eframe::Result {
    let args: Vec<String> = std::env::args().skip(1).collect();
    i18n::apply(autosave::Settings::load().language);
    type Subcommand = fn(&[String]) -> anyhow::Result<()>;
    let command: Option<Subcommand> = match args.first().map(String::as_str) {
        Some("enhance") => Some(cli::enhance),
        Some("subtitles") => Some(cli::subtitles),
        Some("mcp") => Some(mcp::bridge::run),
        _ => None,
    };
    if command.is_none() {
        logs::init();
    }
    if let Some(run) = command {
        if args.first().map(String::as_str) != Some("mcp") {
            attach_console();
        }
        if let Err(e) = run(&args[1..]) {
            eprintln!("{} {e:#}", i18n::l("Hata:", "Error:"));
            std::process::exit(1);
        }
        return Ok(());
    }

    let options = eframe::NativeOptions {
        // macOS: without winit's default menu, Cmd+Q reaches the app and goes
        // through the unsaved-changes prompt instead of quitting immediately.
        #[cfg(target_os = "macos")]
        event_loop_builder: Some(Box::new(|builder| {
            use winit::platform::macos::EventLoopBuilderExtMacOS;
            builder.with_default_menu(false);
        })),
        viewport: egui::ViewportBuilder::default()
            .with_title("Editify")
            // Linux: matches editify.desktop, so Wayland/X11 docks show the
            // app's icon and name and group its windows (ignored elsewhere).
            .with_app_id("editify")
            .with_inner_size([1280.0, 800.0])
            .with_min_inner_size([900.0, 560.0])
            .with_drag_and_drop(true)
            // Editify's own icon; without it eframe shows egui's logo while running.
            .with_icon(
                eframe::icon_data::from_png_bytes(include_bytes!(
                    "../packaging/icons/icon_256.png"
                ))
                .expect("bundled icon is a valid PNG"),
            ),
        ..Default::default()
    };
    eframe::run_native(
        "Editify",
        options,
        Box::new(move |cc| {
            let mut app = app::EditorApp::new(cc);
            if args.iter().any(|a| a == "--mcp") {
                app.enable_mcp_for_session();
            }
            // `editify project.editify` (or a double-clicked project) opens it.
            if let Some(path) = args.iter().find(|a| a.ends_with(".editify")) {
                app.open_on_start(std::path::PathBuf::from(path));
            }
            Ok(Box::new(app))
        }),
    )
}

/// GUI-subsystem Windows builds have no console; reattach to the parent
/// terminal so `editify enhance` can print progress.
#[cfg(windows)]
fn attach_console() {
    use windows_sys::Win32::System::Console::{ATTACH_PARENT_PROCESS, AttachConsole};
    unsafe {
        AttachConsole(ATTACH_PARENT_PROCESS);
    }
}

#[cfg(not(windows))]
fn attach_console() {}
