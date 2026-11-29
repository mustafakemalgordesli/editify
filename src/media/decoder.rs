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
        let remaining = (clip.out_s - src).max(0.05);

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
        let chain = video_chain(clip, pw, ph, look.format, look.fill, "p");
        vf.push_str(&format!(",{chain},fps={}", num(fps)));

        let mut cmd = ffmpeg();
        cmd.args(["-ss", &num(src), "-t", &num(remaining), "-i"])
            .arg(&clip.path)
            .args([
                "-an", "-sn", "-vf", &vf, "-f", "rawvideo", "-pix_fmt", "rgba",
            ]);
        if single {
            cmd.args(["-frames:v", "1"]);
        }
        cmd.arg("-")
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::null());

        let mut child = cmd.spawn().context("ffmpeg başlatılamadı")?;
        let stdout = child.stdout.take().context("ffmpeg çıktısı yok")?;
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
