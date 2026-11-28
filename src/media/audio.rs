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

use super::music::{Music, mix};
use super::{ChildHandle, kill, read_full};
use crate::project::Clip;
use crate::util::{ffmpeg, num};

const RATE: u32 = 48_000;
const CHANNELS: u16 = 2;
/// 50 ms per chunk.
const CHUNK_FRAMES: usize = RATE as usize / 20;
/// Keep roughly one second queued ahead.
const MAX_QUEUED: usize = 20;

/// Music to mix into a preview stream: the song, the timeline time the stream
/// starts at, and the video's total length (for fades).
pub struct MusicAt<'a> {
    pub music: &'a Music,
    pub t0: f64,
    pub total: f64,
}

/// ffmpeg input/filter arguments for previewing `clip` from `src` (before
/// the raw-PCM output arguments).
fn preview_args(clip: &Clip, src: f64, remaining: f64, music: Option<MusicAt>) -> Vec<String> {
    let mut a: Vec<String> = Vec::new();
    let clip_input = |a: &mut Vec<String>| {
        a.extend([
            "-ss".into(),
            num(src),
            "-t".into(),
            num(remaining),
            "-i".into(),
        ]);
        a.push(clip.path.to_string_lossy().into_owned());
    };
    match music {
        None => {
            clip_input(&mut a);
            a.extend(["-vn".into(), "-sn".into()]);
            let filters = clip.audio_filters();
            if !filters.is_empty() {
                a.extend(["-af".into(), filters.join(",")]);
            }
        }
        Some(MusicAt { music, t0, total }) => {
            let len = remaining / clip.speed;
            let format = "aresample=48000,aformat=sample_fmts=fltp:channel_layouts=stereo";
            let (voice, music_index) = if clip.plays_audio() {
                clip_input(&mut a);
                let mut f = clip.audio_filters();
                f.push(format.to_string());
                (format!("[0:a]{}[v]", f.join(",")), 1)
            } else {
                // Muted or silent clip: the music still plays.
                (
                    format!("anullsrc=r=48000:cl=stereo,atrim=duration={}[v]", num(len)),
                    0,
                )
            };
            a.extend(music.input_args(t0));
            let graph = format!(
                "{voice};[{music_index}:a]{}[m];{}",
                music.level_chain(t0, total, len),
                mix("v", "m", music.duck, "out")
            );
            a.extend([
                "-filter_complex".into(),
                graph,
                "-map".into(),
                "[out]".into(),
            ]);
        }
    }
    a
}

pub struct AudioStream {
    stop: Arc<AtomicBool>,
    child: ChildHandle,
}

impl AudioStream {
    /// Plays `clip` from source time `src`. With `music`, the song is mixed in
    /// (with the same ducking as the export) starting at timeline time `t0`.
    pub fn start(
        clip: &Clip,
        src: f64,
        music: Option<MusicAt>,
        player: Arc<Player>,
    ) -> Result<Self> {
        let src = src.clamp(clip.in_s, clip.out_s);
        let remaining = (clip.out_s - src).max(0.05);

        let mut cmd = ffmpeg();
        cmd.args(preview_args(clip, src, remaining, music));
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::media::music::Music;
    use crate::media::probe::probe;
    use crate::project::Project;
    use crate::util::command;

    /// Preview commands run and produce the expected amount of audio, with
    /// music, for a normal and a muted clip: `cargo test -- --ignored preview_audio`.
    #[test]
    #[ignore]
    fn preview_audio_with_music() {
        let dir = std::env::temp_dir().join("editify_music");
        std::fs::create_dir_all(&dir).unwrap();
        let clip_file = dir.join("clip.mp4");
        let song = dir.join("song.m4a");
        for (args, out) in [
            (
                vec![
                    "-f",
                    "lavfi",
                    "-i",
                    "testsrc2=s=320x240:r=25:d=4",
                    "-f",
                    "lavfi",
                    "-i",
                    "sine=f=300:d=4",
                    "-pix_fmt",
                    "yuv420p",
                ],
                &clip_file,
            ),
            (vec!["-f", "lavfi", "-i", "sine=f=500:d=3"], &song),
        ] {
            assert!(
                command("ffmpeg")
                    .args(["-y", "-loglevel", "error"])
                    .args(args)
                    .arg(out)
                    .status()
                    .unwrap()
                    .success()
            );
        }
        let mut p = Project::default();
        p.add(clip_file.clone(), probe(&clip_file).unwrap());
        let music = Music {
            path: song,
            duration: 3.0,
            ..Music::default()
        };
        for muted in [false, true] {
            p.clips[0].muted = muted;
            let c = &p.clips[0];
            let at = MusicAt {
                music: &music,
                t0: 1.0,
                total: 4.0,
            };
            let out = command("ffmpeg")
                .args(["-hide_banner", "-nostdin", "-loglevel", "error"])
                .args(preview_args(c, 1.0, 3.0, Some(at)))
                .args(["-f", "f32le", "-ac", "2", "-ar", "48000", "-"])
                .output()
                .unwrap();
            assert!(
                out.status.success(),
                "muted={muted}: {}",
                String::from_utf8_lossy(&out.stderr)
            );
            let secs = out.stdout.len() as f64 / (48_000.0 * 2.0 * 4.0);
            assert!(
                (secs - 3.0).abs() < 0.1,
                "muted={muted}: {secs:.2}s of audio"
            );
            // The music (looped past its 3 s end) is actually audible.
            let peak = out
                .stdout
                .as_chunks::<4>()
                .0
                .iter()
                .map(|b| f32::from_le_bytes(*b).abs())
                .fold(0.0, f32::max);
            // Test tone amplitude 0.125 at -10 dB is about 0.04.
            assert!(peak > 0.02, "muted={muted}: silent output (peak {peak})");
        }
    }
}
