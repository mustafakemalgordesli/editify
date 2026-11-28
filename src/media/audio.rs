//! Preview audio: ffmpeg decodes the clip to interleaved f32 PCM, which is
//! queued onto a rodio `Player` in small chunks.

use std::num::NonZero;
use std::process::Stdio;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use anyhow::{Context, Result};
use rodio::Player;
use rodio::buffer::SamplesBuffer;

use super::{ChildHandle, kill, read_full};
use crate::project::Clip;
use crate::util::{ffmpeg, num};

const RATE: u32 = 48_000;
const CHANNELS: u16 = 2;
/// 50 ms per chunk.
const CHUNK_FRAMES: usize = RATE as usize / 20;
/// Keep roughly one second queued ahead.
const MAX_QUEUED: usize = 20;

pub struct AudioStream {
    stop: Arc<AtomicBool>,
    child: ChildHandle,
}

impl AudioStream {
    pub fn start(clip: &Clip, src: f64, player: Arc<Player>) -> Result<Self> {
        let src = src.clamp(clip.in_s, clip.out_s);
        let remaining = (clip.out_s - src).max(0.05);

        let mut cmd = ffmpeg();
        cmd.args(["-ss", &num(src), "-t", &num(remaining), "-i"])
            .arg(&clip.path)
            .args(["-vn", "-sn"]);
        let filters = clip.audio_filters();
        if !filters.is_empty() {
            cmd.args(["-af", &filters.join(",")]);
        }
        cmd.args([
            "-f",
            "f32le",
            "-ac",
            &CHANNELS.to_string(),
            "-ar",
            &RATE.to_string(),
            "-",
        ])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());

        let mut child = cmd.spawn().context("ffmpeg (ses) başlatılamadı")?;
        let mut stdout = child.stdout.take().context("ffmpeg çıktısı yok")?;
        let child: ChildHandle = Arc::new(Mutex::new(Some(child)));
        let stop = Arc::new(AtomicBool::new(false));

        let stop_t = stop.clone();
        std::thread::spawn(move || {
            let mut buf = vec![0u8; CHUNK_FRAMES * CHANNELS as usize * 4];
            let channels = NonZero::new(CHANNELS).unwrap();
            let rate = NonZero::new(RATE).unwrap();
            while !stop_t.load(Ordering::Relaxed) {
                while player.len() > MAX_QUEUED && !stop_t.load(Ordering::Relaxed) {
                    std::thread::sleep(Duration::from_millis(10));
                }
                let Ok(n) = read_full(&mut stdout, &mut buf) else {
                    break;
                };
                let n = n - n % (CHANNELS as usize * 4);
                if n == 0 || stop_t.load(Ordering::Relaxed) {
                    break;
                }
                let samples: Vec<f32> = buf[..n]
                    .as_chunks::<4>()
                    .0
                    .iter()
                    .map(|b| f32::from_le_bytes(*b))
                    .collect();
                player.append(SamplesBuffer::new(channels, rate, samples));
            }
        });

        Ok(Self { stop, child })
    }
}

impl Drop for AudioStream {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        kill(&self.child);
    }
}
