//! Audio peaks for drawing waveforms on timeline clips.

use std::io::Read;
use std::path::Path;
use std::process::Stdio;

use anyhow::{Context, Result};

use crate::i18n::l;
use crate::util::command;

/// Peak values per second of audio.
pub const PEAKS_PER_SEC: usize = 100;
const DECODE_RATE: usize = 2000;

/// Decodes the file's audio and returns its peak level (0..1) for every
/// 1/100 s, so a waveform can be drawn at any zoom.
pub fn peaks(path: &Path) -> Result<Vec<f32>> {
    let mut child = command("ffmpeg")
        .args(["-hide_banner", "-nostdin", "-loglevel", "error", "-i"])
        .arg(path)
        .args([
            "-vn",
            "-map",
            "0:a:0",
            "-ac",
            "1",
            "-ar",
            &DECODE_RATE.to_string(),
            "-f",
            "f32le",
            "-",
        ])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .context(l("ffmpeg başlatılamadı", "Couldn't start ffmpeg"))?;
    let mut bytes = Vec::new();
    child
        .stdout
        .take()
        .context(l("ffmpeg çıktısı yok", "No output from ffmpeg"))?
        .read_to_end(&mut bytes)?;
    child.wait()?;
    let samples: Vec<f32> = bytes
        .as_chunks::<4>()
        .0
        .iter()
        .map(|b| f32::from_le_bytes(*b))
        .collect();
    Ok(reduce(&samples, DECODE_RATE / PEAKS_PER_SEC))
}

fn reduce(samples: &[f32], per_peak: usize) -> Vec<f32> {
    samples
        .chunks(per_peak.max(1))
        .map(|c| c.iter().fold(0.0f32, |m, s| m.max(s.abs())).min(1.0))
        .collect()
}

/// Highest peak between two source times (seconds).
pub fn peak_between(peaks: &[f32], from: f64, to: f64) -> f32 {
    let a = (from.max(0.0) * PEAKS_PER_SEC as f64) as usize;
    let b = ((to.max(0.0) * PEAKS_PER_SEC as f64).ceil() as usize)
        .max(a + 1)
        .min(peaks.len());
    peaks
        .get(a.min(peaks.len())..b)
        .map_or(0.0, |s| s.iter().copied().fold(0.0, f32::max))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reduces_to_peaks_and_looks_them_up() {
        let samples = [0.1, -0.5, 0.2, 0.0, 0.9, -0.3];
        assert_eq!(reduce(&samples, 2), vec![0.5, 0.2, 0.9]);
        let peaks = vec![0.1; 300];
        assert_eq!(peak_between(&peaks, 0.5, 0.6), 0.1);
        let mut p = vec![0.0; 300];
        p[150] = 0.8;
        assert_eq!(peak_between(&p, 1.4, 1.6), 0.8);
        assert_eq!(peak_between(&p, 1.0, 1.2), 0.0);
        assert_eq!(peak_between(&p, 10.0, 11.0), 0.0); // past the end
    }

    /// Peaks of real speech with a pause: `cargo test -- --ignored waveform_of_speech`.
    #[cfg(target_os = "macos")]
    #[test]
    #[ignore]
    fn waveform_of_speech() {
        let dir = std::env::temp_dir().join("editify_wave");
        std::fs::create_dir_all(&dir).unwrap();
        let wav = dir.join("speech.aiff");
        if !crate::testing::say(
            "Yelda",
            "Merhaba arkadaşlar. [[slnc 2500]] Bugün çok güzel bir gün.",
            &wav,
        ) {
            return;
        }
        let p = peaks(&wav).unwrap();
        let secs = p.len() as f64 / PEAKS_PER_SEC as f64;
        assert!(secs > 5.0 && secs < 9.0, "{secs}");
        let speech = peak_between(&p, 0.2, 1.2);
        let pause = peak_between(&p, 2.2, 3.8);
        eprintln!("speech peak {speech:.3}, pause peak {pause:.3}");
        assert!(speech > 0.1 && pause < 0.01);
    }
}
