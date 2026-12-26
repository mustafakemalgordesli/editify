//! Autosave and crash recovery.
//!
//! While there are unsaved changes, the project is written every
//! [`INTERVAL`] to the window's recovery file in the user's data folder. If Editify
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

fn recovery_dir() -> PathBuf {
    data_dir().join("recovery")
}

/// Locks the recovery file at `path` through a `.lock` file beside it (the
/// file itself is replaced on every save). The system lets go of the lock
/// when the window closes or crashes. `None` if another window holds it.
fn lock(path: &Path) -> Option<Lock> {
    let path = path.with_extension("lock");
    let file = std::fs::File::options()
        .create(true)
        .truncate(false)
        .write(true)
        .open(&path)
        .ok();
    if let Some(f) = &file
        && matches!(f.try_lock(), Err(std::fs::TryLockError::WouldBlock))
    {
        return None;
    }
    // Where locks don't work, a file may be offered twice; better than never.
    Some(Lock { path, _file: file })
}

#[derive(Debug)]
struct Lock {
    path: PathBuf,
    _file: Option<std::fs::File>,
}

impl Drop for Lock {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.path);
    }
}

/// This window's own recovery file. Every window has one, so they never
/// overwrite, offer or delete each other's.
pub struct RecoveryFile {
    path: PathBuf,
    _lock: Option<Lock>,
}

impl RecoveryFile {
    pub fn new() -> Self {
        Self::new_in(&recovery_dir())
    }

    fn new_in(dir: &Path) -> Self {
        let _ = std::fs::create_dir_all(dir);
        let now = SystemTime::now().duration_since(SystemTime::UNIX_EPOCH);
        let now = now.unwrap_or_default().as_nanos();
        let path = dir.join(format!("recovery-{now}-{}.editify", std::process::id()));
        let _lock = lock(&path);
        Self { path, _lock }
    }

    pub fn write(&self, project: &Project, original: Option<&Path>) -> Result<()> {
        project_file::save_with(project, &self.path, original)
    }

    pub fn clear(&self) {
        let _ = std::fs::remove_file(&self.path);
    }

    /// Carries on with a restored recovery's file as this window's own, so
    /// the work stays on disk all along.
    pub fn adopt(&mut self, r: Recovery) {
        self.path = r.path;
        self._lock = Some(r.lock);
    }
}

/// A recovery file left behind by a window that is gone. While this exists,
/// no other window is offered it.
#[derive(Debug)]
pub struct Recovery {
    saved: SystemTime,
    path: PathBuf,
    lock: Lock,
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

    pub fn load(&self) -> Result<Loaded> {
        project_file::open(&self.path)
    }

    pub fn delete(self) {
        let _ = std::fs::remove_file(&self.path);
    }
}

/// The newest recovery file that no open window owns.
pub fn find_recovery() -> Option<Recovery> {
    find_in(&recovery_dir())
}

fn find_in(dir: &Path) -> Option<Recovery> {
    let time = |p: &Path| std::fs::metadata(p).and_then(|m| m.modified()).ok();
    let files = std::fs::read_dir(dir).ok()?.flatten().map(|e| e.path());
    // Includes `recovery.editify`, the one file all windows shared up to 0.8.
    let mut files: Vec<_> = files
        .filter(|p| p.extension().is_some_and(|e| e == project_file::EXTENSION))
        .filter_map(|p| Some((time(&p)?, p)))
        .collect();
    files.sort();
    files.into_iter().rev().find_map(|(_, path)| {
        let lock = lock(&path)?;
        // Read again: its window may have saved or deleted it just before
        // letting go.
        let saved = time(&path)?;
        Some(Recovery { saved, path, lock })
    })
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

    fn temp(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("editify_{name}_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    fn marked(m: f64) -> Project {
        let mut p = Project::default();
        p.markers = vec![m];
        p
    }

    fn marker(r: &Recovery) -> f64 {
        r.load().unwrap().project.markers[0]
    }

    #[test]
    fn windows_leave_each_others_recovery_alone() {
        let dir = temp("recovery_two");
        let (a, b) = (RecoveryFile::new_in(&dir), RecoveryFile::new_in(&dir));
        a.write(&marked(1.0), None).unwrap();
        b.write(&marked(2.0), None).unwrap();
        // Both windows are open: nothing to offer a third one.
        assert!(find_in(&dir).is_none());
        // One saves its work and closes; the other's file stays.
        b.clear();
        drop(b);
        assert!(find_in(&dir).is_none());
        // The other is gone without saving: its work is offered, once.
        drop(a);
        let r = find_in(&dir).unwrap();
        assert_eq!(marker(&r), 1.0);
        assert!(find_in(&dir).is_none(), "already offered elsewhere");
        // Not answered: offered again next time. Deleted: gone, with its lock.
        drop(r);
        find_in(&dir).unwrap().delete();
        assert!(find_in(&dir).is_none());
        assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 0);
    }

    #[test]
    fn every_lost_window_is_offered_and_restored_work_stays_on_disk() {
        let dir = temp("recovery_many");
        // The shared file of earlier versions, then a newer one.
        project_file::save(&marked(1.0), &dir.join("recovery.editify")).unwrap();
        std::thread::sleep(Duration::from_millis(20));
        let lost = RecoveryFile::new_in(&dir);
        lost.write(&marked(2.0), None).unwrap();
        drop(lost);

        let mut own = RecoveryFile::new_in(&dir);
        let r = find_in(&dir).unwrap();
        assert_eq!(marker(&r), 2.0, "newest first");
        let file = r.path.clone();
        own.adopt(r);
        assert!(file.exists());
        // It's this window's now; another one gets the older file.
        let r = find_in(&dir).unwrap();
        assert_eq!(marker(&r), 1.0);
        drop(r);
        own.clear();
        assert!(!file.exists());
        assert_eq!(marker(&find_in(&dir).unwrap()), 1.0);
    }

    #[test]
    fn a_damaged_recovery_is_not_deleted() {
        let dir = temp("recovery_bad");
        std::fs::write(dir.join("recovery-1-1.editify"), "{").unwrap();
        let r = find_in(&dir).unwrap();
        assert!(r.load().is_err());
        drop(r);
        assert!(find_in(&dir).is_some());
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
