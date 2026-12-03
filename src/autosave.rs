//! Autosave and crash recovery.
//!
//! While there are unsaved changes, the project is written every
//! [`INTERVAL`] to a recovery file in the user's data folder. If Editify
//! closes without the user saving or discarding (a crash, power loss, quit
//! from the Dock), the next start offers to restore it. Projects that already
//! have a file can also be autosaved in place (a setting, on by default).

use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use anyhow::Result;
use serde::{Deserialize, Serialize};

use crate::i18n::l;
use crate::project::Project;
use crate::project_file::{self, Loaded};

pub const INTERVAL: Duration = Duration::from_secs(30);

pub(crate) fn data_dir() -> PathBuf {
    dirs::data_dir()
        .unwrap_or_else(std::env::temp_dir)
        .join("Editify")
}

pub fn recovery_path() -> PathBuf {
    data_dir().join("recovery").join("recovery.editify")
}

pub fn write_recovery(project: &Project, original: Option<&Path>) -> Result<()> {
    project_file::save_with(project, &recovery_path(), original)
}

pub fn clear_recovery() {
    let _ = std::fs::remove_file(recovery_path());
}

/// A recovery file left behind by a previous session.
#[derive(Clone, Debug)]
pub struct Recovery {
    pub saved: SystemTime,
    pub path: PathBuf,
}

impl Recovery {
    /// "3 dakika önce" style age of the recovery file.
    pub fn age(&self) -> String {
        human_age(
            SystemTime::now()
                .duration_since(self.saved)
                .unwrap_or_default(),
        )
    }
}

pub fn find_recovery() -> Option<Recovery> {
    let path = recovery_path();
    let saved = std::fs::metadata(&path).and_then(|m| m.modified()).ok()?;
    Some(Recovery { saved, path })
}

pub fn load_recovery(r: &Recovery) -> Result<Loaded> {
    project_file::open(&r.path)
}

pub fn human_age(d: Duration) -> String {
    let s = d.as_secs();
    match s {
        0..60 => l("az önce", "just now").into(),
        60..3600 => t!("{} dakika önce", "{} min ago", s / 60),
        3600..86_400 => t!("{} saat önce", "{} h ago", s / 3600),
        _ => {
            let days = (s / 86_400) as usize;
            let ps = crate::i18n::plural_s(days);
            t!("{days} gün önce", "{days} day{ps} ago")
        }
    }
}

/// Settings remembered between runs.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    /// Also save projects that have a file into that file automatically.
    pub autosave_project: bool,
    /// Interface language.
    pub language: crate::i18n::UiLanguage,
    /// Light, dark or follow the system.
    pub theme: crate::ui::theme::ThemeChoice,
    /// Microphone for voiceovers (`None` = the system default).
    pub microphone: Option<String>,
    /// Silence playback while recording, so speakers aren't recorded.
    pub mute_while_recording: bool,
    /// Recently opened or saved projects, newest first.
    pub recent: Vec<PathBuf>,
    /// Look for a newer release once a day.
    pub check_updates: bool,
    /// When updates were last checked (Unix seconds).
    pub last_update_check: u64,
    /// A version the user chose to skip.
    pub skipped_version: Option<String>,
    /// Let AI assistants control the editor (MCP server on 127.0.0.1).
    pub mcp_enabled: bool,
    /// Port the AI control server tries first.
    pub mcp_port: u16,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            autosave_project: true,
            language: crate::i18n::UiLanguage::English,
            recent: Vec::new(),
            microphone: None,
            mute_while_recording: true,
            theme: crate::ui::theme::ThemeChoice::System,
            check_updates: true,
            last_update_check: 0,
            skipped_version: None,
            mcp_enabled: false,
            mcp_port: crate::mcp::DEFAULT_PORT,
        }
    }
}

impl Settings {
    fn path() -> PathBuf {
        data_dir().join("settings.json")
    }

    pub fn load() -> Self {
        std::fs::read_to_string(Self::path())
            .ok()
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_default()
    }

    /// Puts `path` at the top of the recent projects (at most 30 kept).
    pub fn remember(&mut self, path: &std::path::Path) {
        self.recent.retain(|p| p != path);
        self.recent.insert(0, path.to_path_buf());
        self.recent.truncate(30);
        self.save();
    }

    pub fn save(&self) {
        let p = Self::path();
        if let Some(dir) = p.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        if let Ok(json) = serde_json::to_string_pretty(self) {
            let _ = std::fs::write(p, json);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ages_read_naturally() {
        assert_eq!(human_age(Duration::from_secs(5)), "just now");
        assert_eq!(human_age(Duration::from_secs(150)), "2 min ago");
        assert_eq!(human_age(Duration::from_secs(7200)), "2 h ago");
        assert_eq!(human_age(Duration::from_secs(200_000)), "2 days ago");
    }

    #[test]
    fn settings_default_and_tolerate_old_files() {
        assert!(Settings::default().autosave_project);
        let s: Settings = serde_json::from_str("{}").unwrap();
        assert!(s.autosave_project);
    }

    #[test]
    fn recovery_round_trip_keeps_original_path() {
        use crate::media::probe::MediaInfo;
        let dir = std::env::temp_dir().join(format!("editify_recovery_{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let media = dir.join("clip.mp4");
        std::fs::write(&media, b"x").unwrap();
        let mut p = Project::default();
        p.add(
            media,
            MediaInfo {
                duration: 4.0,
                width: 640,
                height: 360,
                fps: 30.0,
                has_audio: true,
                hdr: None,
                still: false,
            },
        );
        let file = dir.join("recovery.editify");
        let original = dir.join("my.editify");
        project_file::save_with(&p, &file, Some(&original)).unwrap();
        let json = std::fs::read_to_string(&file).unwrap();
        assert!(json.contains("autosave_of"));
        // Restoring knows which project file it belongs to.
        let loaded = project_file::open(&file).unwrap();
        assert_eq!(loaded.autosave_of, Some(original.clone()));
        // A normal save doesn't carry the marker.
        project_file::save(&p, &file).unwrap();
        assert!(
            !std::fs::read_to_string(&file)
                .unwrap()
                .contains("autosave_of")
        );
    }
}
