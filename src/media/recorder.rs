//! Microphone recording for voiceovers.
//!
//! The microphone is read on its own thread (an input stream must stay on
//! the thread that opened it on some systems), mixed down to mono and kept
//! in memory; stopping writes a 16-bit WAV file.

use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::thread::JoinHandle;
use std::time::Instant;

use anyhow::{Context, Result, anyhow, bail};
use rodio::Source;
use rodio::microphone::{MicrophoneBuilder, available_inputs};

use crate::i18n::l;

/// Names of the microphones on this system (the first is the default).
pub fn input_names() -> Vec<String> {
    available_inputs()
        .map(|v| v.iter().map(|i| i.to_string()).collect())
        .unwrap_or_default()
}

/// Writes mono samples (-1..1) as a 16-bit PCM WAV file.
pub fn write_wav(path: &Path, rate: u32, samples: &[f32]) -> std::io::Result<()> {
    let data_len = (samples.len() * 2) as u32;
    let mut out = Vec::with_capacity(44 + data_len as usize);
    out.extend_from_slice(b"RIFF");
    out.extend_from_slice(&(36 + data_len).to_le_bytes());
    out.extend_from_slice(b"WAVEfmt ");
    out.extend_from_slice(&16u32.to_le_bytes()); // fmt chunk size
    out.extend_from_slice(&1u16.to_le_bytes()); // PCM
    out.extend_from_slice(&1u16.to_le_bytes()); // mono
    out.extend_from_slice(&rate.to_le_bytes());
    out.extend_from_slice(&(rate * 2).to_le_bytes()); // bytes per second
    out.extend_from_slice(&2u16.to_le_bytes()); // block align
    out.extend_from_slice(&16u16.to_le_bytes()); // bits per sample
    out.extend_from_slice(b"data");
    out.extend_from_slice(&data_len.to_le_bytes());
    for s in samples {
        let v = (s.clamp(-1.0, 1.0) * i16::MAX as f32).round() as i16;
        out.extend_from_slice(&v.to_le_bytes());
    }
    let tmp = path.with_extension("wav.tmp");
    std::fs::File::create(&tmp)?.write_all(&out)?;
    std::fs::rename(&tmp, path)
}

/// A finished take.
pub struct Take {
    pub path: PathBuf,
    pub duration: f64,
}

pub struct Recorder {
    stop: Arc<AtomicBool>,
    /// Recent peak level (0..1) as f32 bits, for the level meter.
    level: Arc<AtomicU32>,
    thread: Option<JoinHandle<Result<Take>>>,
    started: Instant,
    /// Timeline time the take starts at.
    pub t_start: f64,
}

impl Recorder {
    /// Starts recording from the microphone called `device` (or the default)
    /// into `path`. Returns once the microphone is open.
    pub fn start(device: Option<&str>, path: PathBuf, t_start: f64) -> Result<Self> {
        let stop = Arc::new(AtomicBool::new(false));
        let level = Arc::new(AtomicU32::new(0));
        let (ready_tx, ready_rx) = std::sync::mpsc::channel::<Result<()>>();
        let device = device.map(str::to_string);
        let (stop_t, level_t) = (stop.clone(), level.clone());
        let thread = std::thread::spawn(move || -> Result<Take> {
            let open = || -> Result<rodio::microphone::Microphone> {
                let builder = MicrophoneBuilder::new();
                let chosen = device.as_deref().and_then(|name| {
                    available_inputs()
                        .ok()?
                        .into_iter()
                        .find(|i| i.to_string() == name)
                });
                let mic = match chosen {
                    Some(input) => builder.device(input)?.default_config()?.open_stream()?,
                    None => builder.default_device()?.default_config()?.open_stream()?,
                };
                Ok(mic)
            };
            let mic = match open() {
                Ok(m) => {
                    let _ = ready_tx.send(Ok(()));
                    m
                }
                Err(e) => {
                    let _ = ready_tx.send(Err(anyhow!("{e:#}")));
                    return Err(e);
                }
            };
            let channels = mic.channels().get() as usize;
            let rate = mic.sample_rate().get();
            let mut samples: Vec<f32> = Vec::with_capacity(rate as usize * 60);
            let mut frame = Vec::with_capacity(channels);
            let mut peak = 0f32;
            let mut since = 0usize;
            for s in mic {
                frame.push(s);
                if frame.len() < channels {
                    continue;
                }
                let m = frame.iter().sum::<f32>() / channels as f32;
                frame.clear();
                samples.push(m);
                peak = peak.max(m.abs());
                since += 1;
                // About 20 times a second: publish the level, check for stop.
                if since >= rate as usize / 20 {
                    level_t.store(peak.to_bits(), Ordering::Relaxed);
                    peak = 0.0;
                    since = 0;
                    if stop_t.load(Ordering::Relaxed) {
                        break;
                    }
                }
            }
            if samples.is_empty() {
                bail!(l(
                    "Mikrofondan ses gelmedi",
                    "No sound came from the microphone"
                ));
            }
            if let Some(dir) = path.parent() {
                std::fs::create_dir_all(dir)?;
            }
            write_wav(&path, rate, &samples)
                .with_context(|| t!("{} yazılamadı", "Couldn't write {}", path.display()))?;
            Ok(Take {
                duration: samples.len() as f64 / rate as f64,
                path,
            })
        });
        // The first time on macOS this waits for the permission prompt.
        match ready_rx.recv_timeout(std::time::Duration::from_secs(30)) {
            Ok(Ok(())) => Ok(Self {
                stop,
                level,
                thread: Some(thread),
                started: Instant::now(),
                t_start,
            }),
            Ok(Err(e)) => Err(e.context(l(
                "Mikrofon açılamadı (izin verildi mi? Sistem Ayarları → Gizlilik → Mikrofon)",
                "Couldn't open the microphone (is access allowed? System Settings → Privacy → Microphone)"
            ))),
            Err(_) => Err(anyhow!(l(
                "Mikrofon açılamadı",
                "Couldn't open the microphone"
            ))),
        }
    }

    pub fn elapsed(&self) -> f64 {
        self.started.elapsed().as_secs_f64()
    }

    /// Recent input level, 0..1.
    pub fn level(&self) -> f32 {
        f32::from_bits(self.level.load(Ordering::Relaxed))
    }

    /// Stops and writes the take.
    pub fn stop(mut self) -> Result<Take> {
        self.stop.store(true, Ordering::Relaxed);
        self.thread
            .take()
            .context("no recording thread")?
            .join()
            .map_err(|_| anyhow!(l("Kayıt başarısız oldu", "The recording failed")))?
    }
}

impl Drop for Recorder {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
    }
}

/// Where new takes are saved: Editify's own recordings folder.
pub fn new_take_path() -> PathBuf {
    let stamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    dirs::data_dir()
        .unwrap_or_else(std::env::temp_dir)
        .join("Editify")
        .join("Recordings")
        .join(format!("voiceover-{stamp}.wav"))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Records two seconds from the real default microphone. Opt-in, since it
    /// needs a microphone and (on macOS) permission:
    /// `EDITIFY_MIC_TEST=1 cargo test -- --ignored records_from_microphone`.
    #[test]
    #[ignore]
    fn records_from_microphone() {
        if std::env::var("EDITIFY_MIC_TEST").is_err() {
            eprintln!("skipped: set EDITIFY_MIC_TEST=1 to use the microphone");
            return;
        }
        let path = std::env::temp_dir().join("editify_mic_test.wav");
        let r = Recorder::start(None, path.clone(), 0.0).expect("microphone");
        std::thread::sleep(std::time::Duration::from_secs(2));
        let take = r.stop().unwrap();
        eprintln!("recorded {:.2} s to {}", take.duration, take.path.display());
        assert!((take.duration - 2.0).abs() < 0.3);
        assert!(crate::media::music::probe_audio(&path).is_ok());
    }

    #[test]
    fn writes_a_valid_wav() {
        let path = std::env::temp_dir().join(format!("editify_wav_{}.wav", std::process::id()));
        let samples: Vec<f32> = (0..48_000)
            .map(|i| (i as f32 * 440.0 * std::f32::consts::TAU / 48_000.0).sin() * 0.5)
            .collect();
        write_wav(&path, 48_000, &samples).unwrap();
        let bytes = std::fs::read(&path).unwrap();
        assert_eq!(&bytes[..4], b"RIFF");
        assert_eq!(&bytes[8..16], b"WAVEfmt ");
        assert_eq!(bytes.len(), 44 + 96_000);
        // ffprobe reads it as one second of audio.
        let d = crate::media::music::probe_audio(&path).unwrap();
        assert!((d - 1.0).abs() < 0.01, "{d}");
        let _ = std::fs::remove_file(&path);
    }
}
