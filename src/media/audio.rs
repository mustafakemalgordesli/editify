//! Preview audio and the playback clock.
//!
//! The whole timeline's audio (all clips from the playhead on, plus music and
//! ducking) is decoded by one ffmpeg process and streamed into a single rodio
//! source, so clip changes are gapless and sound exactly like the export.
//! The source counts the samples the audio device actually consumes; that
//! count is the playback clock, and video frames follow it, so picture and
//! sound can't drift apart.

use std::io::Read;
use std::num::NonZero;
use std::process::Stdio;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use anyhow::{Context, Result};
use crossbeam_channel::{Receiver, TryRecvError, bounded};
use rodio::{ChannelCount, Player, SampleRate, Source};

use super::export::timeline_audio_args;
use super::{ChildHandle, kill, read_full};
use crate::i18n::l;
use crate::project::Project;
use crate::util::ffmpeg;

pub const RATE: u32 = 48_000;
pub const CHANNELS: u16 = 2;
/// 20 ms per chunk keeps latency low when starting or seeking.
const CHUNK_FRAMES: usize = RATE as usize / 50;
/// About half a second decoded ahead.
const QUEUE_CHUNKS: usize = 25;

/// A rodio source fed by the decoder thread. Samples handed to the audio
/// device are counted in `played`; while the decoder hasn't caught up it plays
/// silence *without* counting, so the clock pauses instead of running ahead.
struct StreamSource {
    rx: Receiver<Vec<f32>>,
    buf: Vec<f32>,
    pos: usize,
    played: Arc<AtomicU64>,
    done: bool,
}

impl Iterator for StreamSource {
    type Item = rodio::Sample;

    fn next(&mut self) -> Option<Self::Item> {
        if self.pos >= self.buf.len() {
            if self.done {
                return None;
            }
            match self.rx.try_recv() {
                Ok(chunk) => {
                    self.buf = chunk;
                    self.pos = 0;
                }
                // Underrun: keep the device fed but don't advance the clock.
                Err(TryRecvError::Empty) => return Some(0.0),
                Err(TryRecvError::Disconnected) => {
                    self.done = true;
                    return None;
                }
            }
        }
        let s = self.buf[self.pos];
        self.pos += 1;
        self.played.fetch_add(1, Ordering::Relaxed);
        Some(s)
    }
}

impl Source for StreamSource {
    fn current_span_len(&self) -> Option<usize> {
        None
    }
    fn channels(&self) -> ChannelCount {
        NonZero::new(CHANNELS).unwrap()
    }
    fn sample_rate(&self) -> SampleRate {
        NonZero::new(RATE).unwrap()
    }
    fn total_duration(&self) -> Option<Duration> {
        None
    }
}

/// Converts raw interleaved f32 PCM into chunks until EOF or `stop`.
fn pump(mut reader: impl Read, tx: crossbeam_channel::Sender<Vec<f32>>, stop: &AtomicBool) {
    let mut buf = vec![0u8; CHUNK_FRAMES * CHANNELS as usize * 4];
    while !stop.load(Ordering::Relaxed) {
        let Ok(n) = read_full(&mut reader, &mut buf) else {
            break;
        };
        let n = n - n % (CHANNELS as usize * 4);
        if n == 0 {
            break;
        }
        let chunk: Vec<f32> = buf[..n]
            .as_chunks::<4>()
            .0
            .iter()
            .map(|b| f32::from_le_bytes(*b))
            .collect();
        // Blocks while the queue is full: that's the read-ahead limit.
        if tx.send(chunk).is_err() {
            break;
        }
    }
}

pub struct AudioStream {
    /// Timeline time this stream started at.
    pub t_start: f64,
    played: Arc<AtomicU64>,
    stop: Arc<AtomicBool>,
    child: ChildHandle,
    /// Kept while ffmpeg may still read it.
    _graph: super::graph_file::GraphFile,
}

impl AudioStream {
    /// Plays the timeline's audio from time `t` on `player`.
    pub fn start(project: &Project, t: f64, player: Arc<Player>) -> Result<Self> {
        let args =
            timeline_audio_args(project, t).context(l("Çalınacak ses yok", "Nothing to play"))?;
        let mut cmd = ffmpeg();
        let graph = super::graph_file::add_args(&mut cmd, args)?;
        let mut child = cmd
            .args([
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
            .stderr(Stdio::null())
            .spawn()
            .context(l(
                "ffmpeg (ses) başlatılamadı",
                "Couldn't start ffmpeg (audio)",
            ))?;
        let stdout = child
            .stdout
            .take()
            .context(l("ffmpeg çıktısı yok", "No output from ffmpeg"))?;
        let child: ChildHandle = Arc::new(Mutex::new(Some(child)));
        let stop = Arc::new(AtomicBool::new(false));
        let played = Arc::new(AtomicU64::new(0));

        let (tx, rx) = bounded(QUEUE_CHUNKS);
        let stop_t = stop.clone();
        std::thread::spawn(move || pump(stdout, tx, &stop_t));
        player.append(StreamSource {
            rx,
            buf: Vec::new(),
            pos: 0,
            played: played.clone(),
            done: false,
        });
        player.play();
        Ok(Self {
            t_start: t,
            played,
            stop,
            child,
            _graph: graph,
        })
    }

    /// Seconds of audio the device has played so far.
    pub fn played_secs(&self) -> f64 {
        self.played.load(Ordering::Relaxed) as f64 / (RATE as f64 * CHANNELS as f64)
    }

    /// The playback clock: timeline time of the sound being heard.
    pub fn position(&self) -> f64 {
        self.t_start + self.played_secs()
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

    #[test]
    fn clock_counts_only_real_samples() {
        let (tx, rx) = bounded(4);
        let played = Arc::new(AtomicU64::new(0));
        let mut src = StreamSource {
            rx,
            buf: Vec::new(),
            pos: 0,
            played: played.clone(),
            done: false,
        };
        // Underrun: silence, clock doesn't move.
        assert_eq!(src.next(), Some(0.0));
        assert_eq!(played.load(Ordering::Relaxed), 0);
        tx.send(vec![0.5; 6]).unwrap();
        let got: Vec<f32> = (0..6).map(|_| src.next().unwrap()).collect();
        assert_eq!(got, vec![0.5; 6]);
        assert_eq!(played.load(Ordering::Relaxed), 6);
        drop(tx);
        assert_eq!(src.next(), None);
        assert_eq!(src.next(), None);
    }

    #[test]
    fn pump_chunks_pcm() {
        let samples: Vec<f32> = (0..(CHUNK_FRAMES * 2 * 3 / 2)).map(|i| i as f32).collect();
        let bytes: Vec<u8> = samples.iter().flat_map(|s| s.to_le_bytes()).collect();
        let (tx, rx) = bounded(10);
        pump(&bytes[..], tx, &AtomicBool::new(false));
        let chunks: Vec<Vec<f32>> = rx.try_iter().collect();
        assert_eq!(chunks.len(), 2);
        assert_eq!(chunks.concat(), samples);
    }

    /// Two clips (440 Hz then 660 Hz tones) plus music play as one stream with
    /// no gap at the cut: `cargo test -- --ignored timeline_audio_is_gapless`.
    #[test]
    #[ignore]
    fn timeline_audio_is_gapless() {
        use crate::media::music::Music;
        use crate::media::probe::probe;
        use crate::util::command;
        let dir = std::env::temp_dir().join("editify_gapless");
        std::fs::create_dir_all(&dir).unwrap();
        let make = |name: &str, freq: u32| {
            let p = dir.join(name);
            assert!(
                command("ffmpeg")
                    .args([
                        "-y",
                        "-loglevel",
                        "error",
                        "-f",
                        "lavfi",
                        "-i",
                        "color=c=gray:s=320x240:r=25:d=2",
                        "-f",
                        "lavfi",
                        "-i"
                    ])
                    .arg(format!("sine=frequency={freq}:duration=2"))
                    .args(["-shortest", "-pix_fmt", "yuv420p"])
                    .arg(&p)
                    .status()
                    .unwrap()
                    .success()
            );
            p
        };
        let (a, b) = (make("a.mp4", 440), make("b.mp4", 660));
        let mut p = Project::default();
        p.add(a.clone(), probe(&a).unwrap());
        p.add(b.clone(), probe(&b).unwrap());
        let song = dir.join("song.m4a");
        assert!(
            command("ffmpeg")
                .args([
                    "-y",
                    "-loglevel",
                    "error",
                    "-f",
                    "lavfi",
                    "-i",
                    "sine=f=110:d=10"
                ])
                .arg(&song)
                .status()
                .unwrap()
                .success()
        );
        p.music = Some(Music {
            path: song,
            duration: 10.0,
            duck: 0.0,
            fade_in: 0.0,
            fade_out: 0.0,
            ..Music::default()
        });

        // Start mid-way through clip A.
        let t0 = 1.0;
        let out = command("ffmpeg")
            .args(["-hide_banner", "-nostdin", "-loglevel", "error"])
            .args(timeline_audio_args(&p, t0).unwrap())
            .args(["-f", "f32le", "-ac", "2", "-ar", "48000", "-"])
            .output()
            .unwrap();
        assert!(
            out.status.success(),
            "{}",
            String::from_utf8_lossy(&out.stderr)
        );
        let samples: Vec<f32> = out
            .stdout
            .as_chunks::<4>()
            .0
            .iter()
            .map(|b| f32::from_le_bytes(*b))
            .collect();
        let secs = samples.len() as f64 / 96_000.0;
        assert!(
            (secs - (p.duration() - t0)).abs() < 0.05,
            "{secs:.3}s of audio"
        );
        // Around the cut (1 s into the stream) there's no run of silence > 2 ms.
        let cut = 96_000;
        let window = &samples[cut - 9600..cut + 9600];
        let mut run = 0usize;
        let mut longest = 0usize;
        for s in window {
            run = if s.abs() < 1e-4 { run + 1 } else { 0 };
            longest = longest.max(run);
        }
        eprintln!(
            "{secs:.3}s of audio; longest silence near the cut: {:.2} ms",
            longest as f64 / 96.0
        );
        assert!(longest < 192, "gap at the cut");
    }

    /// Real audio device: the clock advances at real-time speed while the
    /// timeline plays. `cargo test -- --ignored audio_clock_runs_in_real_time`.
    #[test]
    #[ignore]
    fn audio_clock_runs_in_real_time() {
        use crate::media::probe::probe;
        use crate::util::command;
        let Ok(sink) = rodio::DeviceSinkBuilder::open_default_sink() else {
            eprintln!("skipped: no audio device");
            return;
        };
        let dir = std::env::temp_dir().join("editify_clock");
        std::fs::create_dir_all(&dir).unwrap();
        let clip = dir.join("tone.mp4");
        assert!(
            command("ffmpeg")
                .args([
                    "-y",
                    "-loglevel",
                    "error",
                    "-f",
                    "lavfi",
                    "-i",
                    "color=c=gray:s=320x240:r=25:d=6",
                    "-f",
                    "lavfi",
                    "-i",
                    "sine=frequency=440:duration=6",
                    "-shortest",
                    "-pix_fmt",
                    "yuv420p"
                ])
                .arg(&clip)
                .status()
                .unwrap()
                .success()
        );
        let mut p = Project::default();
        p.add(clip.clone(), probe(&clip).unwrap());
        let player = Arc::new(Player::connect_new(sink.mixer()));
        player.set_volume(0.0); // silent test
        let stream = AudioStream::start(&p, 1.0, player.clone()).unwrap();
        let t = std::time::Instant::now();
        std::thread::sleep(Duration::from_secs(2));
        let wall = t.elapsed().as_secs_f64();
        let pos = stream.position();
        eprintln!(
            "after {wall:.2}s wall time the audio clock is at {:.2}s (started at 1.00)",
            pos
        );
        // Within the startup latency plus device buffering.
        assert!(
            (pos - 1.0 - wall).abs() < 0.25,
            "clock {pos:.3} vs wall {wall:.3}"
        );
        drop(stream);
        player.clear();
    }
}
