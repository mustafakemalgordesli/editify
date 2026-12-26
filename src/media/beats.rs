//! Finds the beats of a song, so cuts can fall on them.
//!
//! 1. The sound is split into low, middle and high bands; sudden rises of
//!    their level (drum hits, new notes) make an "onset" curve, 100 values a
//!    second.
//! 2. The spacing at which that curve repeats best gives the tempo.
//! 3. Dynamic programming picks the beat times that sit on strong onsets
//!    while keeping that spacing (after D. Ellis, "Beat Tracking by Dynamic
//!    Programming", 2007), so the beats follow a slightly drifting tempo.

use std::path::Path;

use anyhow::{Result, bail};

use crate::i18n::l;
use crate::media::music::Music;
use crate::util::command;

const RATE: usize = 12_000;
/// Samples per onset value (1/100 s).
const HOP: usize = 120;
const FPS: f64 = (RATE / HOP) as f64;
/// Beat spacings looked for: 200 to 55 beats per minute.
const MIN_LAG: usize = 30;
const MAX_LAG: usize = 109;
/// How strongly the curve must repeat to call it a beat (1 = perfectly).
const MIN_STRENGTH: f64 = 0.12;
/// How firmly the beats keep their spacing.
const TIGHTNESS: f64 = 100.0;

/// The beats of a music file, in seconds from its start. Empty when it has
/// no clear beat (speech, ambient music).
pub fn detect(path: &Path) -> Result<Vec<f64>> {
    let out = command("ffmpeg")
        .args(["-hide_banner", "-nostdin", "-loglevel", "error", "-i"])
        .arg(path)
        .args(["-vn", "-map", "0:a:0", "-ac", "1", "-ar"])
        .arg(RATE.to_string())
        .args(["-f", "f32le", "-"])
        .output()?;
    if out.stdout.is_empty() {
        bail!(l("Müzik okunamadı", "Couldn't read the music"));
    }
    let samples: Vec<f32> = out
        .stdout
        .as_chunks::<4>()
        .0
        .iter()
        .map(|b| f32::from_le_bytes(*b))
        .collect();
    Ok(beats_in(&samples))
}

/// Beats per minute, from the usual gap between beats.
pub fn bpm(beats: &[f64]) -> Option<f64> {
    let mut gaps: Vec<f64> = beats.windows(2).map(|w| w[1] - w[0]).collect();
    if gaps.is_empty() {
        return None;
    }
    gaps.sort_by(f64::total_cmp);
    Some(60.0 / gaps[gaps.len() / 2])
}

/// A song's beats (from [`detect`]) as timeline times, for a video `total`
/// seconds long: from where the song starts, repeated when it loops.
pub fn on_timeline(m: &Music, beats: &[f64], total: f64) -> Vec<f64> {
    let mut out = Vec::new();
    // The timeline time at which this round of the song starts.
    let mut from = -m.offset;
    if m.looped && m.duration > 0.0 {
        from = -(m.offset % m.duration);
    }
    while from < total {
        out.extend(
            beats
                .iter()
                .map(|b| from + b)
                .filter(|t| (0.0..total).contains(t)),
        );
        if !m.looped || m.duration <= 0.5 {
            break;
        }
        from += m.duration;
    }
    out
}

fn beats_in(samples: &[f32]) -> Vec<f64> {
    let onsets = onset_curve(samples);
    match beat_spacing(&onsets) {
        Some(period) => smooth(&track(&onsets, period)),
        None => Vec::new(),
    }
}

/// How suddenly the sound gets louder, 100 times a second (mean 0 or a bit
/// above, standard deviation 1).
fn onset_curve(samples: &[f32]) -> Vec<f64> {
    // One-pole low-pass filters, run twice, split the bands.
    let k = |hz: f32| 1.0 - (-2.0 * std::f32::consts::PI * hz / RATE as f32).exp();
    let (k_low, k_mid) = (k(160.0), k(2000.0));
    let (mut a, mut b, mut c, mut d) = (0f32, 0f32, 0f32, 0f32);
    let mut bands: [Vec<f64>; 3] = Default::default();
    for hop in samples.chunks(HOP) {
        let mut sums = [0f32; 3];
        for &x in hop {
            a += k_low * (x - a);
            b += k_low * (a - b);
            c += k_mid * (x - c);
            d += k_mid * (c - d);
            for (s, v) in sums.iter_mut().zip([b, d - b, x - d]) {
                *s += v * v;
            }
        }
        for (band, s) in bands.iter_mut().zip(sums) {
            band.push(s as f64 / hop.len() as f64);
        }
    }
    let n = bands[0].len();
    let mut curve = vec![0.0; n];
    for (band, weight) in bands.iter().zip([1.5, 1.0, 0.7]) {
        let mean = band.iter().sum::<f64>() / n.max(1) as f64;
        if mean < 1e-9 {
            continue;
        }
        let level: Vec<f64> = band.iter().map(|e| (1.0 + 30.0 * e / mean).ln()).collect();
        let rise: Vec<f64> = (0..n)
            .map(|i| (level[i] - level[i.saturating_sub(2)]).max(0.0))
            .collect();
        let usual = rise.iter().sum::<f64>() / n as f64;
        if usual > 1e-9 {
            for (o, r) in curve.iter_mut().zip(&rise) {
                *o += weight * r / usual;
            }
        }
    }
    // Only what stands out from the second around it counts.
    let mut sums = vec![0.0; n + 1];
    for i in 0..n {
        sums[i + 1] = sums[i] + curve[i];
    }
    let mut out: Vec<f64> = (0..n)
        .map(|i| {
            let (lo, hi) = (i.saturating_sub(50), (i + 51).min(n));
            (curve[i] - (sums[hi] - sums[lo]) / (hi - lo) as f64).max(0.0)
        })
        .collect();
    let power = (out.iter().map(|v| v * v).sum::<f64>() / n.max(1) as f64).sqrt();
    if power > 1e-9 {
        out.iter_mut().for_each(|v| *v /= power);
    }
    out
}

/// The spacing of the beats in onset values, if there is a clear one.
fn beat_spacing(onsets: &[f64]) -> Option<f64> {
    if onsets.len() < 4 * MAX_LAG {
        return None;
    }
    let mean = onsets.iter().sum::<f64>() / onsets.len() as f64;
    let x: Vec<f64> = onsets.iter().map(|v| v - mean).collect();
    let power: f64 = x.iter().map(|v| v * v).sum();
    if power < 1e-9 {
        return None;
    }
    let repeat: Vec<f64> = (0..=4 * MAX_LAG + 4)
        .map(|lag| {
            x[lag.min(x.len())..]
                .iter()
                .zip(&x)
                .map(|(a, b)| a * b)
                .sum::<f64>()
                / power
        })
        .collect();
    // A multiple of the spacing repeats too, but falls between whole values:
    // take the best near it.
    let near = |lag: usize| {
        repeat[lag - 1..=lag + 1]
            .iter()
            .copied()
            .fold(f64::MIN, f64::max)
    };
    let score = |lag: usize| {
        // People tap along at around 120 beats a minute.
        let octaves = (lag as f64 / 50.0).log2();
        let liked = (-0.5 * (octaves / 0.9).powi(2)).exp();
        (near(lag) + 0.5 * near(2 * lag) + 0.25 * near(4 * lag)) * liked
    };
    let best = (MIN_LAG..=MAX_LAG).max_by(|a, b| score(*a).total_cmp(&score(*b)))?;
    if near(best) < MIN_STRENGTH {
        return None;
    }
    // Between whole values, from the longest repeat: four beats on.
    let four = (4 * best - 4..=4 * best + 4).max_by(|a, b| repeat[*a].total_cmp(&repeat[*b]))?;
    Some(four as f64 / 4.0)
}

/// The beat times, as places in `onsets`.
fn track(onsets: &[f64], period: f64) -> Vec<f64> {
    let n = onsets.len();
    let (near, far) = ((period / 2.0) as usize, (period * 2.0) as usize);
    let mut score = vec![0.0; n];
    let mut from = vec![usize::MAX; n];
    for i in 0..n {
        let mut best = 0.0;
        for gap in near.max(1)..=far.min(i) {
            let s = score[i - gap] - TIGHTNESS * (gap as f64 / period).ln().powi(2);
            if s > best {
                best = s;
                from[i] = i - gap;
            }
        }
        score[i] = onsets[i] + best;
    }
    let tail = n.saturating_sub(period.ceil() as usize);
    let mut at = (tail..n)
        .max_by(|a, b| score[*a].total_cmp(&score[*b]))
        .unwrap_or(0);
    let mut beats = vec![at as f64];
    while from[at] != usize::MAX {
        at = from[at];
        beats.push(at as f64);
    }
    beats.reverse();
    beats
}

/// Evens out the 1/100 s steps (a line through the beats around each one)
/// and turns places into seconds.
fn smooth(beats: &[f64]) -> Vec<f64> {
    (0..beats.len())
        .map(|i| {
            let r = 4.min(i).min(beats.len() - 1 - i);
            let around = &beats[i - r..=i + r];
            around.iter().sum::<f64>() / around.len() as f64
        })
        // A hit is heard at the start of the value it raises.
        .map(|i| i / FPS)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Simple noise in -1..1.
    fn noise(seed: &mut u32) -> f32 {
        *seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        (*seed >> 16) as f32 / 32768.0 - 1.0
    }

    /// Kick on every beat, snare on 2 and 4, hi-hats between, and a held
    /// chord with some noise. `drift` changes the tempo by that part a second.
    fn song(bpm: f64, first: f64, secs: f64, drift: f64) -> (Vec<f32>, Vec<f64>) {
        let n = (secs * RATE as f64) as usize;
        let mut s = vec![0f32; n];
        let mut seed = 7;
        for (i, v) in s.iter_mut().enumerate() {
            let t = i as f32 / RATE as f32;
            *v = 0.05
                * ((t * 220.0 * std::f32::consts::TAU).sin()
                    + (t * 277.0 * std::f32::consts::TAU).sin())
                + 0.01 * noise(&mut seed);
        }
        let mut hit = |at: f64, len: f64, f: &mut dyn FnMut(f32) -> f32| {
            let from = (at * RATE as f64) as usize;
            for i in 0..(len * RATE as f64) as usize {
                if let Some(v) = s.get_mut(from + i) {
                    *v += f(i as f32 / RATE as f32);
                }
            }
        };
        let (mut t, mut k, mut truth) = (first, 0, Vec::new());
        while t < secs {
            let gap = 60.0 / (bpm * (1.0 + drift * t));
            truth.push(t);
            hit(t, 0.2, &mut |x| {
                0.7 * (-x * 18.0).exp() * (x * 60.0 * std::f32::consts::TAU).sin()
            });
            if k % 2 == 1 {
                hit(t, 0.12, &mut |x| 0.4 * (-x * 30.0).exp() * noise(&mut seed));
            }
            let mut other = 99 + k as u32;
            hit(t + gap / 2.0, 0.04, &mut |x| {
                0.2 * (-x * 80.0).exp() * noise(&mut other)
            });
            t += gap;
            k += 1;
        }
        (s, truth)
    }

    /// Part of `truth` with a beat within 30 ms, and the usual error (signed).
    fn hits(found: &[f64], truth: &[f64]) -> (f64, f64) {
        let mut errors: Vec<f64> = truth
            .iter()
            .filter_map(|t| {
                found
                    .iter()
                    .map(|b| b - t)
                    .min_by(|a, b| a.abs().total_cmp(&b.abs()))
            })
            .collect();
        let good = errors.iter().filter(|e| e.abs() <= 0.03).count();
        let part = good as f64 / truth.len() as f64;
        errors.sort_by(f64::total_cmp);
        (part, errors.get(errors.len() / 2).copied().unwrap_or(9.0))
    }

    #[test]
    fn finds_the_beats_of_steady_songs() {
        for (tempo, first) in [
            (80.0, 0.3),
            (92.5, 0.1),
            (100.0, 0.0),
            (120.0, 0.43),
            (128.0, 0.2),
            (140.0, 1.1),
            (150.0, 0.05),
        ] {
            let (s, truth) = song(tempo, first, 30.0, 0.0);
            let found = beats_in(&s);
            let (part, error) = hits(&found, &truth);
            let got = bpm(&found).unwrap_or(0.0);
            eprintln!(
                "{tempo} BPM: found {got:.1}, {:.0} % of beats, off by {:.1} ms",
                part * 100.0,
                error * 1000.0
            );
            assert!((got - tempo).abs() < 1.5, "{tempo} BPM found as {got}");
            assert!(
                part > 0.95 && error.abs() < 0.012,
                "{tempo}: {part} {error}"
            );
            assert!(found.len() <= truth.len() + 2);
        }
    }

    /// Kicks off the beat (3-3-2, as in reggaeton and much pop) with the
    /// snare on 2 and 4: the beat is still the snare's, not the kicks'.
    #[test]
    fn off_beat_kicks_dont_confuse_it() {
        let (tempo, secs) = (96.0, 40.0);
        let beat = 60.0 / tempo;
        let mut s = vec![0f32; (secs * RATE as f64) as usize];
        let mut seed = 5;
        let bars = (secs / (4.0 * beat)) as usize;
        for bar in 0..bars {
            let start = bar as f64 * 4.0 * beat;
            let mut add = |at: f64, f: &mut dyn FnMut(f32) -> f32| {
                let from = ((start + at * beat) * RATE as f64) as usize;
                for i in 0..RATE / 5 {
                    if let Some(v) = s.get_mut(from + i) {
                        *v += f(i as f32 / RATE as f32);
                    }
                }
            };
            for at in [0.0, 1.5, 3.0] {
                add(at, &mut |x| {
                    0.7 * (-x * 18.0).exp() * (x * 60.0 * std::f32::consts::TAU).sin()
                });
            }
            for at in [1.0, 3.0] {
                add(at, &mut |x| 0.4 * (-x * 30.0).exp() * noise(&mut seed));
            }
            for k in 0..8 {
                add(k as f64 / 2.0, &mut |x| {
                    0.15 * (-x * 80.0).exp() * noise(&mut seed)
                });
            }
        }
        let found = beats_in(&s);
        let truth: Vec<f64> = (0..bars * 4).map(|k| k as f64 * beat).collect();
        let (part, _) = hits(&found, &truth);
        let got = bpm(&found).unwrap_or(0.0);
        eprintln!(
            "off-beat kicks: {got:.1} BPM, {:.0} % of beats",
            part * 100.0
        );
        assert!((got - tempo).abs() < 1.5 && part > 0.95, "{got} {part}");
    }

    #[test]
    fn follows_a_drifting_tempo() {
        let (s, truth) = song(110.0, 0.2, 40.0, 0.002);
        let (part, _) = hits(&beats_in(&s), &truth);
        assert!(part > 0.9, "{part}");
    }

    #[test]
    fn no_beats_in_noise_silence_or_very_short_sounds() {
        let mut seed = 3;
        let hiss: Vec<f32> = (0..RATE * 20).map(|_| 0.2 * noise(&mut seed)).collect();
        assert!(beats_in(&hiss).is_empty(), "noise");
        assert!(beats_in(&vec![0.0; RATE * 20]).is_empty(), "silence");
        assert!(beats_in(&song(120.0, 0.0, 2.0, 0.0).0).is_empty());
        assert!(beats_in(&[]).is_empty());
    }

    #[test]
    fn beats_follow_the_songs_start_and_loops() {
        let m = Music {
            duration: 4.0,
            offset: 1.5,
            looped: true,
            ..Music::default()
        };
        let beats = [1.0, 2.0, 3.0];
        assert_eq!(on_timeline(&m, &beats, 7.0), [0.5, 1.5, 3.5, 4.5, 5.5]);
        let once = Music { looped: false, ..m };
        assert_eq!(on_timeline(&once, &beats, 7.0), [0.5, 1.5]);
    }
}
