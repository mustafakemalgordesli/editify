//! The global library: media shared by all projects.
//!
//! Files added to the library are *moved* into Editify's own library folder
//! and stay there until they are deleted from the library on purpose;
//! deleting a project never touches them. The index (`library.json`) stores
//! names relative to the folder, so the folder itself can be moved.

use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail};
use serde::{Deserialize, Serialize};

use crate::i18n::l;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Entry {
    /// File name inside the library folder.
    pub file: String,
    /// Seconds since the Unix epoch when it was added.
    pub added: u64,
    pub bytes: u64,
}

#[derive(Debug, Default, Serialize, Deserialize)]
struct Index {
    entries: Vec<Entry>,
}

pub struct Library {
    root: PathBuf,
    pub entries: Vec<Entry>,
}

/// Editify's library folder.
pub fn default_root() -> PathBuf {
    dirs::data_dir()
        .unwrap_or_else(std::env::temp_dir)
        .join("Editify")
        .join("Library")
}

/// Moves a file, copying and deleting when source and target are on
/// different drives (where a plain rename fails).
fn move_file(from: &Path, to: &Path) -> std::io::Result<()> {
    if std::fs::rename(from, to).is_ok() {
        return Ok(());
    }
    std::fs::copy(from, to)?;
    if let Err(e) = std::fs::remove_file(from) {
        // Keep exactly one copy: undo the copy if the original can't go.
        let _ = std::fs::remove_file(to);
        return Err(e);
    }
    Ok(())
}

/// `name`, or `name (2).ext`, `name (3).ext`… — the first that isn't taken.
fn free_name(dir: &Path, name: &str) -> String {
    if !dir.join(name).exists() {
        return name.to_string();
    }
    let p = Path::new(name);
    let stem = p
        .file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_default();
    let ext = p
        .extension()
        .map(|e| format!(".{}", e.to_string_lossy()))
        .unwrap_or_default();
    (2..)
        .map(|n| format!("{stem} ({n}){ext}"))
        .find(|c| !dir.join(c).exists())
        .expect("some name is free")
}

impl Library {
    /// Opens (or creates) the library in `root`. Entries whose file has
    /// disappeared are dropped; files dropped into the folder by hand are
    /// not picked up (the index is the library's content).
    pub fn open(root: PathBuf) -> Self {
        let entries = std::fs::read_to_string(root.join("library.json"))
            .ok()
            .and_then(|s| serde_json::from_str::<Index>(&s).ok())
            .map(|i| i.entries)
            .unwrap_or_default()
            .into_iter()
            .filter(|e| root.join(&e.file).is_file())
            .collect();
        Self { root, entries }
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    pub fn path_of(&self, e: &Entry) -> PathBuf {
        self.root.join(&e.file)
    }

    /// Whether `p` is a file inside the library.
    pub fn contains(&self, p: &Path) -> bool {
        self.entries.iter().any(|e| self.path_of(e) == p)
    }

    fn save(&self) -> Result<()> {
        std::fs::create_dir_all(&self.root)?;
        let json = serde_json::to_string_pretty(&Index {
            entries: self.entries.clone(),
        })?;
        let tmp = self.root.join("library.json.tmp");
        std::fs::write(&tmp, json)?;
        std::fs::rename(&tmp, self.root.join("library.json"))?;
        Ok(())
    }

    /// Moves `files` into the library. Returns `(original, new path)` for each
    /// file moved and an error message for each one that couldn't be.
    pub fn add(&mut self, files: &[PathBuf]) -> (Vec<(PathBuf, PathBuf)>, Vec<String>) {
        let mut moved = Vec::new();
        let mut failed = Vec::new();
        if let Err(e) = std::fs::create_dir_all(&self.root) {
            failed.push(format!("{}: {e}", self.root.display()));
            return (moved, failed);
        }
        for f in files {
            if self.contains(f) {
                continue; // already in the library
            }
            let Some(name) = f.file_name().map(|n| n.to_string_lossy().into_owned()) else {
                continue;
            };
            let target_name = free_name(&self.root, &name);
            let target = self.root.join(&target_name);
            match move_file(f, &target) {
                Ok(()) => {
                    let bytes = std::fs::metadata(&target).map(|m| m.len()).unwrap_or(0);
                    let added = std::time::SystemTime::now()
                        .duration_since(std::time::UNIX_EPOCH)
                        .map(|d| d.as_secs())
                        .unwrap_or(0);
                    self.entries.push(Entry {
                        file: target_name,
                        added,
                        bytes,
                    });
                    moved.push((f.clone(), target));
                }
                Err(e) => failed.push(format!("{name}: {e}")),
            }
        }
        if let Err(e) = self.save() {
            failed.push(e.to_string());
        }
        (moved, failed)
    }

    /// Deletes a library file permanently.
    pub fn delete(&mut self, file: &str) -> Result<()> {
        let Some(i) = self.entries.iter().position(|e| e.file == file) else {
            bail!(l(
                "Kütüphanede böyle bir dosya yok",
                "No such file in the library"
            ));
        };
        let path = self.root.join(file);
        if path.exists() {
            std::fs::remove_file(&path)
                .with_context(|| t!("{} silinemedi", "Couldn't delete {}", path.display()))?;
        }
        self.entries.remove(i);
        self.save()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("editify_lib_{name}_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn files_are_moved_in_kept_and_deleted_only_on_purpose() {
        let dir = temp("move");
        let root = dir.join("Library");
        let a = dir.join("intro.mp4");
        let b = dir.join("other").join("intro.mp4");
        std::fs::create_dir_all(b.parent().unwrap()).unwrap();
        std::fs::write(&a, b"aaaa").unwrap();
        std::fs::write(&b, b"bb").unwrap();

        let mut lib = Library::open(root.clone());
        let (moved, failed) = lib.add(&[a.clone(), b.clone()]);
        assert!(failed.is_empty(), "{failed:?}");
        assert_eq!(moved.len(), 2);
        // Moved, not copied; the second gets a free name.
        assert!(!a.exists() && !b.exists());
        assert_eq!(moved[0].1, root.join("intro.mp4"));
        assert_eq!(moved[1].1, root.join("intro (2).mp4"));
        assert_eq!(std::fs::read(&moved[1].1).unwrap(), b"bb");
        assert_eq!(lib.entries[0].bytes, 4);
        assert!(lib.contains(&root.join("intro.mp4")));
        // Adding a library file again does nothing.
        let (again, _) = lib.add(&[root.join("intro.mp4")]);
        assert!(again.is_empty());

        // The index survives a restart.
        let mut lib = Library::open(root.clone());
        assert_eq!(lib.entries.len(), 2);
        lib.delete("intro.mp4").unwrap();
        assert!(!root.join("intro.mp4").exists());
        assert!(lib.delete("intro.mp4").is_err());
        let lib = Library::open(root.clone());
        assert_eq!(lib.entries.len(), 1);

        // A file removed behind the library's back drops out of the list.
        std::fs::remove_file(root.join("intro (2).mp4")).unwrap();
        assert!(Library::open(root).entries.is_empty());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn free_names_count_up() {
        let dir = temp("names");
        assert_eq!(free_name(&dir, "a.mp4"), "a.mp4");
        std::fs::write(dir.join("a.mp4"), b"").unwrap();
        std::fs::write(dir.join("a (2).mp4"), b"").unwrap();
        assert_eq!(free_name(&dir, "a.mp4"), "a (3).mp4");
        std::fs::write(dir.join("noext"), b"").unwrap();
        assert_eq!(free_name(&dir, "noext"), "noext (2)");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
