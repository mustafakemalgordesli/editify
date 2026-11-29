//! Media info and thumbnails for the project's media area and the library.
//!
//! Imports can be large (a whole folder at once), so files are probed and
//! thumbnailed by a few background workers; the UI shows each file as soon
//! as its result arrives.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use crossbeam_channel::{Receiver, Sender, unbounded};
use eframe::egui::{self, ColorImage, TextureHandle, TextureOptions};

use crate::media::probe::{MediaInfo, probe};
use crate::util::{command, num};

pub const THUMB_W: usize = 160;
pub const THUMB_H: usize = 90;
const WORKERS: usize = 3;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Video,
    Audio,
    Image,
}

/// What kind of media a file is, by its extension (`None` = not supported).
pub fn kind_of(path: &Path) -> Option<Kind> {
    let ext = path.extension()?.to_string_lossy().to_lowercase();
    if crate::app::VIDEO_EXTS.contains(&ext.as_str()) {
        Some(Kind::Video)
    } else if crate::media::music::AUDIO_EXTS.contains(&ext.as_str()) {
        Some(Kind::Audio)
    } else if crate::media::chroma::IMAGE_EXTS.contains(&ext.as_str()) {
        Some(Kind::Image)
    } else {
        None
    }
}

/// All supported media files in `dir` and its subfolders (sorted, hidden
/// files and folders skipped, at most `limit` files).
pub fn scan_folder(dir: &Path, limit: usize) -> Vec<PathBuf> {
    let mut found = Vec::new();
    let mut stack = vec![dir.to_path_buf()];
    while let Some(d) = stack.pop() {
        let Ok(rd) = std::fs::read_dir(&d) else {
            continue;
        };
        let mut entries: Vec<PathBuf> = rd.filter_map(|e| e.ok().map(|e| e.path())).collect();
        entries.sort();
        for p in entries {
            let hidden = p
                .file_name()
                .is_some_and(|n| n.to_string_lossy().starts_with('.'));
            if hidden {
                continue;
            }
            if p.is_dir() {
                stack.push(p);
            } else if kind_of(&p).is_some() {
                found.push(p);
                if found.len() >= limit {
                    return found;
                }
            }
        }
    }
    found.sort();
    found
}

#[derive(Clone, Debug)]
pub enum Info {
    Pending,
    Video(MediaInfo),
    Audio { duration: f64 },
    Failed(String),
}

type Done = (PathBuf, Info, Option<Vec<u8>>);

pub struct MediaCache {
    info: HashMap<PathBuf, Info>,
    thumbs: HashMap<PathBuf, TextureHandle>,
    queue: Arc<Mutex<Vec<PathBuf>>>,
    wake: Sender<()>,
    wake_rx: Receiver<()>,
    done_tx: Sender<Done>,
    done_rx: Receiver<Done>,
    started: bool,
}

impl Default for MediaCache {
    fn default() -> Self {
        let (wake, wake_rx) = unbounded();
        let (done_tx, done_rx) = unbounded();
        Self {
            info: HashMap::new(),
            thumbs: HashMap::new(),
            queue: Arc::default(),
            wake,
            wake_rx,
            done_tx,
            done_rx,
            started: false,
        }
    }
}

/// A 160x90 RGBA frame from about a third into the video.
fn thumbnail(path: &Path, info: &MediaInfo) -> Option<Vec<u8>> {
    let mut cmd = command("ffmpeg");
    cmd.args(["-v", "error"]);
    if !info.still {
        let at = (info.duration / 3.0).min(2.0);
        cmd.args(["-ss", &num(at)]);
    }
    let out = cmd
        .arg("-i")
        .arg(path)
        .args([
            "-frames:v",
            "1",
            "-vf",
            &format!(
                "scale={THUMB_W}:{THUMB_H}:force_original_aspect_ratio=decrease,\
                 pad={THUMB_W}:{THUMB_H}:(ow-iw)/2:(oh-ih)/2:color=black"
            ),
            "-f",
            "rawvideo",
            "-pix_fmt",
            "rgba",
            "-",
        ])
        .output()
        .ok()?;
    (out.stdout.len() == THUMB_W * THUMB_H * 4).then_some(out.stdout)
}

fn examine(path: &Path) -> (Info, Option<Vec<u8>>) {
    match kind_of(path) {
        Some(Kind::Audio) => match crate::media::music::probe_audio(path) {
            Ok(duration) => (Info::Audio { duration }, None),
            Err(e) => (Info::Failed(e.to_string()), None),
        },
        _ => match probe(path) {
            Ok(info) => {
                let thumb = thumbnail(path, &info);
                (Info::Video(info), thumb)
            }
            Err(e) => (Info::Failed(e.to_string()), None),
        },
    }
}

impl MediaCache {
    fn start_workers(&mut self, ctx: &egui::Context) {
        if self.started {
            return;
        }
        self.started = true;
        for _ in 0..WORKERS {
            let (queue, wake, done, ctx) = (
                self.queue.clone(),
                self.wake_rx.clone(),
                self.done_tx.clone(),
                ctx.clone(),
            );
            std::thread::spawn(move || {
                loop {
                    let next = queue.lock().unwrap().pop();
                    match next {
                        Some(p) => {
                            let (info, thumb) = examine(&p);
                            if done.send((p, info, thumb)).is_err() {
                                return;
                            }
                            ctx.request_repaint();
                        }
                        // Sleep until more work arrives (or the app closes).
                        None => {
                            if wake.recv().is_err() {
                                return;
                            }
                        }
                    }
                }
            });
        }
    }

    /// Makes sure `path` is (being) examined.
    pub fn request(&mut self, ctx: &egui::Context, path: &Path) {
        if self.info.contains_key(path) {
            return;
        }
        self.start_workers(ctx);
        self.info.insert(path.to_path_buf(), Info::Pending);
        // First in, first shown: the queue pops from the end.
        self.queue.lock().unwrap().insert(0, path.to_path_buf());
        let _ = self.wake.send(());
    }

    /// Forgets a file (e.g. after it moved), so it is examined again.
    pub fn forget(&mut self, path: &Path) {
        self.info.remove(path);
        self.thumbs.remove(path);
    }

    /// Collects finished results.
    pub fn update(&mut self, ctx: &egui::Context) {
        while let Ok((path, info, thumb)) = self.done_rx.try_recv() {
            if let Some(rgba) = thumb {
                let img = ColorImage::from_rgba_unmultiplied([THUMB_W, THUMB_H], &rgba);
                let tex = ctx.load_texture(
                    format!("thumb:{}", path.display()),
                    img,
                    TextureOptions::LINEAR,
                );
                self.thumbs.insert(path.clone(), tex);
            }
            self.info.insert(path, info);
        }
    }

    pub fn info(&self, path: &Path) -> Option<&Info> {
        self.info.get(path)
    }

    pub fn thumb(&self, path: &Path) -> Option<&TextureHandle> {
        self.thumbs.get(path)
    }

    /// The probed video info, if ready.
    pub fn video_info(&self, path: &Path) -> Option<MediaInfo> {
        match self.info.get(path) {
            Some(Info::Video(i)) => Some(i.clone()),
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scans_folders_for_media_only() {
        let dir = std::env::temp_dir().join(format!("editify_scan_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("sub")).unwrap();
        std::fs::create_dir_all(dir.join(".hidden")).unwrap();
        for f in [
            "b.MP4",
            "a.mov",
            "notes.txt",
            "sub/song.mp3",
            "sub/pic.png",
            ".hidden/x.mp4",
            ".y.mp4",
        ] {
            std::fs::write(dir.join(f), b"").unwrap();
        }
        let found: Vec<String> = scan_folder(&dir, 100)
            .iter()
            .map(|p| {
                p.strip_prefix(&dir)
                    .unwrap()
                    .to_string_lossy()
                    .replace('\\', "/")
            })
            .collect();
        assert_eq!(found, ["a.mov", "b.MP4", "sub/pic.png", "sub/song.mp3"]);
        assert_eq!(scan_folder(&dir, 2).len(), 2);
        assert_eq!(kind_of(Path::new("x.WAV")), Some(Kind::Audio));
        assert_eq!(kind_of(Path::new("x.png")), Some(Kind::Image));
        assert_eq!(kind_of(Path::new("x.txt")), None);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A bulk import is examined in the background: videos get info and a
    /// thumbnail, audio gets its length, broken files an error:
    /// `cargo test -- --ignored bulk_import`.
    #[test]
    #[ignore]
    fn bulk_import_is_examined_in_the_background() {
        let dir = std::env::temp_dir().join("editify_bulk");
        std::fs::create_dir_all(&dir).unwrap();
        let mut files = Vec::new();
        for i in 0..5 {
            let p = dir.join(format!("clip{i}.mp4"));
            assert!(
                command("ffmpeg")
                    .args(["-y", "-loglevel", "error", "-f", "lavfi", "-i"])
                    .arg(format!("testsrc=s=320x240:r=25:d={}", i + 1))
                    .args(["-pix_fmt", "yuv420p"])
                    .arg(&p)
                    .status()
                    .unwrap()
                    .success()
            );
            files.push(p);
        }
        let song = dir.join("song.m4a");
        assert!(
            command("ffmpeg")
                .args(["-y", "-loglevel", "error", "-f", "lavfi", "-i", "sine=d=2"])
                .arg(&song)
                .status()
                .unwrap()
                .success()
        );
        let broken = dir.join("broken.mp4");
        std::fs::write(&broken, b"not a video").unwrap();
        files.push(song.clone());
        files.push(broken.clone());

        let ctx = egui::Context::default();
        let mut cache = MediaCache::default();
        for f in &files {
            cache.request(&ctx, f);
        }
        let t = std::time::Instant::now();
        while files
            .iter()
            .any(|f| matches!(cache.info(f), Some(Info::Pending)))
        {
            assert!(t.elapsed().as_secs() < 30, "examining took too long");
            std::thread::sleep(std::time::Duration::from_millis(20));
            cache.update(&ctx);
        }
        for (i, f) in files[..5].iter().enumerate() {
            let info = cache.video_info(f).expect("video info");
            assert!((info.duration - (i + 1) as f64).abs() < 0.1);
            assert!(cache.thumb(f).is_some(), "thumbnail for {}", f.display());
        }
        assert!(
            matches!(cache.info(&song), Some(Info::Audio { duration }) if (duration - 2.0).abs() < 0.1)
        );
        assert!(matches!(cache.info(&broken), Some(Info::Failed(_))));
        eprintln!("7 files examined in {:.2} s", t.elapsed().as_secs_f64());
    }
}
