//! Preview video decoding: an ffmpeg child process streams raw RGBA frames
//! into a bounded channel. Seeking means starting a new stream.

use std::io::BufReader;
use std::process::Stdio;
use std::sync::{Arc, Mutex};

use anyhow::{Context, Result};
use crossbeam_channel::{Receiver, TryRecvError, bounded};
use eframe::egui::{self, ColorImage};

use super::color::to_sdr_filter;
use super::framing::{Fill, OutputFormat, video_chain};
use super::{ChildHandle, kill, read_full};
use crate::i18n::l;
use crate::project::Clip;
use crate::util::{ffmpeg, num};

const MAX_PREVIEW_SIZE: u32 = 960;
const MAX_PREVIEW_FPS: f64 = 30.0;

pub struct Frame {
    /// Timeline time at which this frame should be shown.
    pub t: f64,
    pub image: ColorImage,
}

pub enum Poll {
    Frame(Frame),
    Empty,
    Finished,
}

pub struct VideoStream {
    pub clip_id: u64,
    pub revision: u64,
    rx: Receiver<Frame>,
    child: ChildHandle,
}

fn even(v: f64) -> u32 {
    ((v / 2.0).round() as u32 * 2).max(2)
}

/// Preview frame size for a `w`x`h` output, fitting in a 960 px box.
pub fn preview_size(w: u32, h: u32) -> (u32, u32) {
    let scale = (MAX_PREVIEW_SIZE as f64 / w.max(h) as f64).min(1.0);
    (even(w as f64 * scale), even(h as f64 * scale))
}

/// How preview frames are shaped: the output size and fill rules.
#[derive(Clone, Copy)]
pub struct Look {
    pub width: u32,
    pub height: u32,
    pub format: OutputFormat,
    pub fill: Fill,
}

impl VideoStream {
    /// Starts decoding `clip` from source time `src`. `clip_start` is the
    /// clip's position on the timeline. With `single`, only one frame is decoded.
    pub fn start(
        clip: &Clip,
        clip_start: f64,
        src: f64,
        revision: u64,
        single: bool,
        look: Look,
        ctx: egui::Context,
    ) -> Result<Self> {
        let (pw, ph) = preview_size(look.width, look.height);
        let fps = clip.info.fps.min(MAX_PREVIEW_FPS);
        let src = src.clamp(clip.in_s, clip.out_s);

        let mut vf = format!("setpts=(PTS-STARTPTS)/{}", num(clip.speed));
        if let Some(sdr) = to_sdr_filter(clip.info.hdr) {
            vf.push(',');
            vf.push_str(&sdr);
        }
        if let Some(r) = clip.rotation.filter() {
            vf.push(',');
            vf.push_str(r);
        }
        // Same shaping as the export (crop / blur / letterbox), at preview size.
        let offset = (src - clip.in_s) / clip.speed;
        let chain = video_chain(clip, pw, ph, look.format, look.fill, "p", fps, offset);
        vf.push_str(&format!(",{chain},fps={}", num(fps)));
        Self::spawn(
            clip,
            clip_start,
            src,
            revision,
            single,
            (pw, ph),
            vf,
            fps,
            ctx,
        )
    }

    /// Starts decoding a picture-in-picture for a `w`x`h` preview frame: its
    /// own chain (mask, border) at its box size. Frames carry timeline times.
    pub fn start_pip(
        pip: &crate::pip::Pip,
        src: f64,
        revision: u64,
        single: bool,
        (w, h): (u32, u32),
        ctx: egui::Context,
    ) -> Result<Self> {
        let clip = &pip.clip;
        let fps = clip.info.fps.min(MAX_PREVIEW_FPS);
        let src = src.clamp(clip.in_s, clip.out_s);
        let offset = (src - clip.in_s) / clip.speed;
        let size = pip.box_size(w, h);
        let vf = pip.chain(w, h, fps, offset, "q");
        Self::spawn(clip, pip.start, src, revision, single, size, vf, fps, ctx)
    }

    #[allow(clippy::too_many_arguments)]
    fn spawn(
        clip: &Clip,
        clip_start: f64,
        src: f64,
        revision: u64,
        single: bool,
        (pw, ph): (u32, u32),
        vf: String,
        fps: f64,
        ctx: egui::Context,
    ) -> Result<Self> {
        let remaining = (clip.out_s - src).max(0.05);
        let mut cmd = ffmpeg();
        cmd.args(super::clip_input(clip, src, remaining)).args([
            "-an", "-sn", "-vf", &vf, "-f", "rawvideo", "-pix_fmt", "rgba",
        ]);
        if single {
            cmd.args(["-frames:v", "1"]);
        }
        cmd.arg("-")
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::null());

        let mut child = cmd
            .spawn()
            .context(l("ffmpeg başlatılamadı", "Couldn't start ffmpeg"))?;
        let stdout = child
            .stdout
            .take()
            .context(l("ffmpeg çıktısı yok", "No output from ffmpeg"))?;
        let child: ChildHandle = Arc::new(Mutex::new(Some(child)));

        let (tx, rx) = bounded::<Frame>(6);
        let base = clip_start + (src - clip.in_s) / clip.speed;
        std::thread::spawn(move || {
            let mut reader = BufReader::with_capacity(1 << 20, stdout);
            let size = [pw as usize, ph as usize];
            let mut buf = vec![0u8; size[0] * size[1] * 4];
            let mut n = 0u64;
            while let Ok(read) = read_full(&mut reader, &mut buf) {
                if read < buf.len() {
                    break;
                }
                let frame = Frame {
                    t: base + n as f64 / fps,
                    image: ColorImage::from_rgba_unmultiplied(size, &buf),
                };
                if tx.send(frame).is_err() {
                    break;
                }
                ctx.request_repaint();
                n += 1;
            }
            // Dropping `tx` signals the end of the stream.
            ctx.request_repaint();
        });

        Ok(Self {
            clip_id: clip.id,
            revision,
            rx,
            child,
        })
    }

    pub fn poll(&self) -> Poll {
        match self.rx.try_recv() {
            Ok(f) => Poll::Frame(f),
            Err(TryRecvError::Empty) => Poll::Empty,
            Err(TryRecvError::Disconnected) => Poll::Finished,
        }
    }
}

impl Drop for VideoStream {
    fn drop(&mut self) {
        kill(&self.child);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::media::framing::{Fill, OutputFormat};
    use crate::media::probe::probe;
    use crate::project::Project;
    use crate::util::command;
    use std::time::{Duration, Instant};

    /// How long the picture freezes at a clip change: a decoder started at the
    /// cut (the old way) vs one started a second ahead (prefetch).
    /// `cargo test -- --ignored clip_change_wait`.
    #[test]
    #[ignore]
    fn clip_change_wait() {
        let dir = std::env::temp_dir().join("editify_prefetch");
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("hd.mp4");
        assert!(
            command("ffmpeg")
                .args([
                    "-y",
                    "-loglevel",
                    "error",
                    "-f",
                    "lavfi",
                    "-i",
                    "testsrc2=s=1920x1080:r=30:d=6",
                    "-pix_fmt",
                    "yuv420p",
                    "-g",
                    "60"
                ])
                .arg(&path)
                .status()
                .unwrap()
                .success()
        );
        let mut p = Project::default();
        p.add(path.clone(), probe(&path).unwrap());
        let clip = &p.clips[0];
        let look = Look {
            width: 1920,
            height: 1080,
            format: OutputFormat::Original,
            fill: Fill::Crop,
        };
        let ctx = egui::Context::default();
        let first_frame = |stream: &VideoStream| -> Duration {
            let t = Instant::now();
            loop {
                if let Poll::Frame(_) = stream.poll() {
                    return t.elapsed();
                }
                assert!(t.elapsed() < Duration::from_secs(5), "no frame");
                std::thread::sleep(Duration::from_millis(1));
            }
        };
        let mut cold = Vec::new();
        let mut warm = Vec::new();
        for _ in 0..5 {
            // Old: start decoding when playback reaches the cut (mid-GOP seek).
            let s = VideoStream::start(clip, 0.0, 2.5, 0, false, look, ctx.clone()).unwrap();
            cold.push(first_frame(&s));
            // New: started as far ahead as the app does, so frames are waiting.
            let s = VideoStream::start(clip, 0.0, 2.5, 0, false, look, ctx.clone()).unwrap();
            std::thread::sleep(Duration::from_secs_f64(crate::app::PREFETCH));
            warm.push(first_frame(&s));
        }
        let ms = |v: &[Duration]| {
            v.iter().map(|d| d.as_secs_f64() * 1000.0).sum::<f64>() / v.len() as f64
        };
        eprintln!(
            "picture freeze at a clip change: {:.0} ms without prefetch, {:.1} ms with",
            ms(&cold),
            ms(&warm)
        );
        // Absolute times depend on the machine (CI on Windows: ~610 ms vs ~6 ms;
        // an M4: ~32 ms vs 0 ms), so check that prefetch removes nearly all of it.
        assert!(ms(&warm) < 50.0, "prefetched decoder had no frame ready");
        assert!(
            ms(&cold) > ms(&warm) * 5.0,
            "prefetch should remove most of the wait"
        );
    }
}
