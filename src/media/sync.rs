//! Lining up a separately recorded speech take with the video's own sound.
//!
//! The camera's microphone hears the same speech as the separate recorder,
//! only quieter, with room echo and maybe music on top. Both are turned into
//! a loudness envelope (4 ms steps, compressed energy with slow level
//! changes removed), and the envelopes are cross-correlated with an FFT. The
//! best lag says where the take belongs on the timeline; how far that peak
//! stands above all the other lags says whether the match is real.

use anyhow::{Context, Result, bail};
use std::io::Read;
use std::process::Stdio;

use crate::i18n::l;
use crate::project::Project;
use crate::util::{command, num};
use crate::voiceover::{MIN_TAKE, Voiceover};

/// Sample rate the sound is compared at.
pub const RATE: u32 = 8000;
/// Envelope step and window, in samples (4 ms / 32 ms: long enough to
/// smooth out the beating of music notes).
const HOP: usize = 32;
const WIN: usize = 256;
/// At most this much of the take is compared (plenty to find it, and fast).
const PROBE_SECS: f64 = 120.0;
/// A real match's peak stands at least this many standard deviations above
/// the correlation at other lags (unrelated recordings reach about 4).
pub const MIN_PEAK: f32 = 7.0;

/// Where a take goes after syncing.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Placement {
    pub start: f64,
    pub offset: f64,
    pub duration: f64,
    /// How clearly the match stands out (standard deviations above the rest).
    pub score: f32,
}

/// Finds where `take` lines up with the clips' own sound in `project`.
pub fn find(project: &Project, take: &Voiceover) -> Result<Placement> {
    let reference = clip_sound(project)?;
    let probe = take_sound(take)?;
    let lag = locate(&envelope(&reference), &envelope(&probe)).ok_or_else(no_match)?;
    if lag.1 < MIN_PEAK {
        bail!(no_match());
    }
    // `lag` is where the take's first compared moment (file time = offset) sits.
    let t = lag.0 * HOP as f64 / RATE as f64;
    place(take, t, lag.1)
}

fn no_match() -> anyhow::Error {
    anyhow::anyhow!(l(
        "Videonun sesinde bu konuşma bulunamadı (kamera sesi çok mu kısık, ya da başka bir kayıt mı?)",
        "Couldn't find this speech in the video's sound (is the camera's sound very quiet, or is it a different recording?)",
    ))
}

/// The take moved so file time `take.offset` plays at timeline time `t`. If
/// that's before the timeline's start, the take's front is trimmed instead.
fn place(take: &Voiceover, t: f64, score: f32) -> Result<Placement> {
    let (mut start, mut offset, mut duration) = (t, take.offset, take.duration);
    if start < 0.0 {
        offset -= start;
        duration += start;
        start = 0.0;
    }
    if duration < MIN_TAKE {
        bail!(no_match());
    }
    Ok(Placement {
        start,
        offset,
        duration,
        score,
    })
}

/// The timeline's own sound (clips only: no takes, music or PiPs), mono.
fn clip_sound(project: &Project) -> Result<Vec<f32>> {
    let mut p = project.clone();
    p.voiceovers.clear();
    p.music = None;
    p.pips.clear();
    let args = crate::media::export::timeline_audio_args(&p, 0.0).context(l(
        "Timeline'da klip yok",
        "There are no clips on the timeline",
    ))?;
    let samples = decode(args)?;
    if samples.iter().all(|s| s.abs() < 1e-4) {
        bail!(l(
            "Kliplerde ses yok: eşlenecek kamera sesi gerekiyor",
            "The clips have no sound: syncing needs the camera's own sound",
        ));
    }
    Ok(samples)
}

fn take_sound(take: &Voiceover) -> Result<Vec<f32>> {
    decode(vec![
        "-ss".into(),
        num(take.offset),
        "-t".into(),
        num(take.duration.min(PROBE_SECS)),
        "-i".into(),
        take.path.to_string_lossy().into_owned(),
        "-map".into(),
        "0:a:0".into(),
    ])
}

/// Runs ffmpeg with `inputs` (inputs and mapping) and reads mono f32 at RATE.
fn decode(inputs: Vec<String>) -> Result<Vec<f32>> {
    let mut cmd = command("ffmpeg");
    cmd.args(["-hide_banner", "-nostdin", "-loglevel", "error"]);
    let _graph = super::graph_file::add_args(&mut cmd, inputs)?;
    let mut child = cmd
        .args([
            "-vn",
            "-ac",
            "1",
            "-ar",
            &RATE.to_string(),
            "-f",
            "f32le",
            "-",
        ])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .context(l("ffmpeg başlatılamadı", "Couldn't start ffmpeg"))?;
    let mut bytes = Vec::new();
    child
        .stdout
        .take()
        .context(l("ffmpeg çıktısı yok", "No output from ffmpeg"))?
        .read_to_end(&mut bytes)?;
    let mut err = String::new();
    if let Some(mut e) = child.stderr.take() {
        let _ = e.read_to_string(&mut err);
    }
    if !child.wait()?.success() {
        bail!(t!(
            "Ses okunamadı: {}",
            "Couldn't read the sound: {}",
            err.trim()
        ));
    }
    Ok(bytes
        .as_chunks::<4>()
        .0
        .iter()
        .map(|b| f32::from_le_bytes([b[0], b[1], b[2], b[3]]))
        .collect())
}

/// Loudness envelope: energy per step, compressed (power 0.15, which keeps
/// speech over music visible better than a log), with the slow level (a
/// moving average over ~0.4 s) removed, normalised to mean 0 and variance 1.
/// Two microphones at different distances give similar envelopes.
pub fn envelope(x: &[f32]) -> Vec<f32> {
    if x.len() < WIN {
        return Vec::new();
    }
    let n = (x.len() - WIN) / HOP + 1;
    let mut e: Vec<f32> = (0..n)
        .map(|i| {
            let w = &x[i * HOP..i * HOP + WIN];
            let p = w.iter().map(|s| s * s).sum::<f32>() / WIN as f32;
            p.powf(0.15)
        })
        .collect();
    // Remove the slow level with a centred moving average.
    let half = 50;
    let mut prefix = vec![0f64; n + 1];
    for i in 0..n {
        prefix[i + 1] = prefix[i] + e[i] as f64;
    }
    let smooth: Vec<f32> = (0..n)
        .map(|i| {
            let (a, b) = (i.saturating_sub(half), (i + half + 1).min(n));
            ((prefix[b] - prefix[a]) / (b - a) as f64) as f32
        })
        .collect();
    for (v, s) in e.iter_mut().zip(&smooth) {
        *v -= s;
    }
    let mean = e.iter().sum::<f32>() / n as f32;
    let var = e.iter().map(|v| (v - mean).powi(2)).sum::<f32>() / n as f32;
    let sd = var.sqrt().max(1e-6);
    e.iter().map(|v| (v - mean) / sd).collect()
}

/// Where `probe` best lines up inside `reference`: `(lag in steps, peak)`.
/// The lag may be negative (the probe starts before the reference) and is
/// refined between steps. `peak` is how many standard deviations the best
/// correlation stands above the correlation at the other lags.
pub fn locate(reference: &[f32], probe: &[f32]) -> Option<(f64, f32)> {
    let (r, p) = (reference.len(), probe.len());
    // At least ~2 s of overlap (or the whole probe if shorter).
    let min_overlap = p.clamp(1, 500);
    if r < min_overlap || p < 25 {
        return None;
    }
    let n = (r + p).next_power_of_two();
    let mut a: Vec<(f64, f64)> = (0..n)
        .map(|i| (reference.get(i).copied().unwrap_or(0.0) as f64, 0.0))
        .collect();
    let mut b: Vec<(f64, f64)> = (0..n)
        .map(|i| (probe.get(i).copied().unwrap_or(0.0) as f64, 0.0))
        .collect();
    fft(&mut a, false);
    fft(&mut b, false);
    // corr[k] = Σ ref[i + k]·probe[i]: multiply by the conjugate.
    for (x, y) in a.iter_mut().zip(&b) {
        *x = (x.0 * y.0 + x.1 * y.1, x.1 * y.0 - x.0 * y.1);
    }
    fft(&mut a, true);
    let corr = |lag: isize| -> f64 {
        let k = if lag >= 0 {
            lag as usize
        } else {
            n - (-lag) as usize
        };
        a[k].0
    };
    let lo = -((p - min_overlap) as isize);
    let hi = (r - min_overlap) as isize;
    let best = (lo..=hi).max_by(|&x, &y| corr(x).total_cmp(&corr(y)))?;
    // Parabolic refinement between steps.
    let (y0, y1, y2) = (corr(best - 1), corr(best), corr(best + 1));
    let denom = y0 - 2.0 * y1 + y2;
    let frac = if best > lo && best < hi && denom.abs() > 1e-12 {
        (0.5 * (y0 - y2) / denom).clamp(-0.5, 0.5)
    } else {
        0.0
    };
    let others: Vec<f64> = (lo..=hi)
        .filter(|l| (l - best).abs() > 25)
        .map(corr)
        .collect();
    if others.len() < 2 {
        return Some((best as f64 + frac, 0.0));
    }
    let mean = others.iter().sum::<f64>() / others.len() as f64;
    let var = others.iter().map(|v| (v - mean).powi(2)).sum::<f64>() / others.len() as f64;
    let peak = (y1 - mean) / var.sqrt().max(1e-12);
    Some((best as f64 + frac, peak as f32))
}

/// In-place radix-2 FFT (`data.len()` must be a power of two). The inverse
/// is scaled by 1/n.
fn fft(data: &mut [(f64, f64)], inverse: bool) {
    let n = data.len();
    let mut j = 0;
    for i in 1..n {
        let mut bit = n >> 1;
        while j & bit != 0 {
            j ^= bit;
            bit >>= 1;
        }
        j |= bit;
        if i < j {
            data.swap(i, j);
        }
    }
    let mut len = 2;
    while len <= n {
        let ang = 2.0 * std::f64::consts::PI / len as f64 * if inverse { 1.0 } else { -1.0 };
        let (wr, wi) = (ang.cos(), ang.sin());
        for start in (0..n).step_by(len) {
            let (mut cr, mut ci) = (1.0, 0.0);
            for k in 0..len / 2 {
                let (ar, ai) = data[start + k];
                let (br, bi) = data[start + k + len / 2];
                let (tr, ti) = (br * cr - bi * ci, br * ci + bi * cr);
                data[start + k] = (ar + tr, ai + ti);
                data[start + k + len / 2] = (ar - tr, ai - ti);
                let next = cr * wr - ci * wi;
                ci = cr * wi + ci * wr;
                cr = next;
            }
        }
        len <<= 1;
    }
    if inverse {
        for v in data.iter_mut() {
            v.0 /= n as f64;
            v.1 /= n as f64;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A repeatable noise source.
    struct Lcg(u64);
    impl Lcg {
        fn next(&mut self) -> f32 {
            self.0 = self
                .0
                .wrapping_mul(6364136223846793005)
                .wrapping_add(1442695040888963407);
            ((self.0 >> 33) as f32 / (1u64 << 31) as f32) * 2.0 - 1.0
        }
    }

    /// Speech-like sound: noise in syllable-sized bursts with pauses.
    fn speech(secs: f64, seed: u64) -> Vec<f32> {
        let mut rng = Lcg(seed);
        let n = (secs * RATE as f64) as usize;
        let mut out = vec![0.0; n];
        let mut i = 0;
        while i < n {
            let syllable = (RATE as f32 * (0.08 + 0.2 * (rng.next() + 1.0) / 2.0)) as usize;
            let pause = (RATE as f32 * (0.03 + 0.3 * (rng.next() + 1.0).powi(3) / 8.0)) as usize;
            let loud = 0.3 + 0.5 * (rng.next() + 1.0) / 2.0;
            for k in 0..syllable.min(n - i) {
                let shape = (std::f32::consts::PI * k as f32 / syllable as f32).sin();
                out[i + k] = rng.next() * loud * shape;
            }
            i += syllable + pause;
        }
        out
    }

    /// The same sound as a far-away camera mic hears it: quieter, duller
    /// (low-passed), with music and hiss on top, starting `at` seconds in.
    fn camera(voice: &[f32], at: f64, total: f64) -> Vec<f32> {
        let n = (total * RATE as f64) as usize;
        let mut out = vec![0.0; n];
        let d = (at * RATE as f64).round() as isize;
        let mut lp = 0.0;
        let mut rng = Lcg(99);
        for (i, o) in out.iter_mut().enumerate() {
            let j = i as isize - d;
            let v = if j >= 0 && (j as usize) < voice.len() {
                voice[j as usize]
            } else {
                0.0
            };
            lp += 0.35 * (v - lp);
            let t = i as f32 / RATE as f32;
            let music = 0.12
                * ((2.0 * std::f32::consts::PI * 220.0 * t).sin()
                    + (2.0 * std::f32::consts::PI * 277.0 * t).sin());
            *o = 0.25 * lp + music + 0.01 * rng.next();
        }
        out
    }

    #[test]
    fn fft_round_trips() {
        let mut d: Vec<(f64, f64)> = (0..16).map(|i| (i as f64, 0.0)).collect();
        fft(&mut d, false);
        fft(&mut d, true);
        for (i, v) in d.iter().enumerate() {
            assert!((v.0 - i as f64).abs() < 1e-9 && v.1.abs() < 1e-9);
        }
    }

    #[test]
    fn finds_speech_in_the_camera_sound() {
        let voice = speech(20.0, 7);
        let cam = camera(&voice, 7.3, 40.0);
        let (lag, score) = locate(&envelope(&cam), &envelope(&voice)).unwrap();
        let t = lag * HOP as f64 / RATE as f64;
        assert!((t - 7.3).abs() < 0.004, "found {t:.4} s, score {score}");
        assert!(score > 10.0, "peak {score}");
    }

    #[test]
    fn finds_a_take_that_started_before_the_video() {
        // The recorder ran 1.5 s before the camera.
        let voice = speech(20.0, 11);
        let cam = camera(&voice[(1.5 * RATE as f64) as usize..], 0.0, 30.0);
        let (lag, score) = locate(&envelope(&cam), &envelope(&voice)).unwrap();
        let t = lag * HOP as f64 / RATE as f64;
        assert!((t + 1.5).abs() < 0.004, "found {t:.4} s, score {score}");
        // Placing it trims the extra 1.5 s off the front.
        let take = Voiceover {
            duration: 20.0,
            file_len: 20.0,
            ..Default::default()
        };
        let p = place(&take, t, score).unwrap();
        assert_eq!(p.start, 0.0);
        assert!((p.offset - 1.5).abs() < 0.004 && (p.duration - 18.5).abs() < 0.004);
    }

    #[test]
    fn a_different_recording_doesnt_match() {
        let cam = camera(&speech(20.0, 1), 3.0, 30.0);
        let other = speech(15.0, 2);
        let (_, score) = locate(&envelope(&cam), &envelope(&other)).unwrap();
        assert!(score < MIN_PEAK, "peak {score}");
    }

    /// Real media: a "camera" video whose own sound is the speech 3.2 s in,
    /// quieter, muffled and echoing, under music; the take is the clean speech.
    #[test]
    #[ignore = "end to end: needs ffmpeg and a macOS voice"]
    fn syncs_a_take_with_a_camera_video() {
        let dir = std::env::temp_dir().join(format!("editify-sync-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let voice = dir.join("voice.aiff");
        if !crate::testing::say(
            "Samantha",
            "Welcome back. Today we line up a separate recording with the camera. \
             The clap is not needed anymore, the sound itself is enough.",
            &voice,
        ) {
            return;
        }
        let take_file = dir.join("take.m4a");
        let cam = dir.join("camera.mp4");
        let ff = |args: &[&str]| {
            let ok = command("ffmpeg")
                .args(["-v", "error", "-y"])
                .args(args)
                .status()
                .unwrap()
                .success();
            assert!(ok, "ffmpeg {args:?}");
        };
        ff(&[
            "-i",
            voice.to_str().unwrap(),
            "-c:a",
            "aac",
            take_file.to_str().unwrap(),
        ]);
        ff(&[
            "-f",
            "lavfi",
            "-i",
            "testsrc2=s=320x180:d=14",
            "-i",
            voice.to_str().unwrap(),
            "-f",
            "lavfi",
            "-i",
            "sine=220:d=14,volume=0.15",
            "-filter_complex",
            "[1]adelay=3200:all=1,lowpass=2500,aecho=0.8:0.6:40:0.3,volume=0.35[v];[v][2]amix=2:duration=longest:normalize=0[a]",
            "-map",
            "0",
            "-map",
            "[a]",
            "-t",
            "14",
            "-c:v",
            "mpeg4",
            "-c:a",
            "aac",
            cam.to_str().unwrap(),
        ]);
        let mut p = Project::default();
        p.add(cam.clone(), crate::media::probe::probe(&cam).unwrap());
        let len = crate::media::music::probe_audio(&take_file).unwrap();
        let take = Voiceover {
            path: take_file,
            start: 0.0,
            duration: len,
            file_len: len,
            ..Default::default()
        };
        let placed = find(&p, &take).expect("found");
        eprintln!("placed at {:.4} s (peak {:.1})", placed.start, placed.score);
        // AAC encoding adds a little delay of its own; a frame is 40 ms.
        assert!((placed.start - 3.2).abs() < 0.03, "{placed:?}");
        assert_eq!(placed.offset, 0.0);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
