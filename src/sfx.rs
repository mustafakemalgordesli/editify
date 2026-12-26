//! Sound effects: short sounds (whoosh, pop, ding…) at timeline times.
//!
//! The built-in sounds are computed, not recorded: nothing extra to download
//! or license. Each is written once as a WAV into Editify's data folder and
//! then plays like any file. The user's own sound files work the same way.
//!
//! Sound effects are mixed over everything else, so they neither duck under
//! speech nor make the music duck.

use std::f32::consts::TAU;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};

use crate::i18n::l;
use crate::util::num;

const RATE: u32 = 48_000;
/// Part of the file names: raise it when a sound changes, so old copies in
/// the data folder aren't used.
const SOUNDS_VERSION: u32 = 1;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Sound {
    Whoosh,
    Swish,
    Pop,
    Click,
    Ding,
    Success,
    Error,
    Impact,
    BassDrop,
    Riser,
    SuckBack,
    Glitch,
    Shutter,
    Typing,
    Heartbeat,
    Scratch,
}

impl Sound {
    pub const ALL: [Sound; 16] = [
        Self::Whoosh,
        Self::Swish,
        Self::Pop,
        Self::Click,
        Self::Ding,
        Self::Success,
        Self::Error,
        Self::Impact,
        Self::BassDrop,
        Self::Riser,
        Self::SuckBack,
        Self::Glitch,
        Self::Shutter,
        Self::Typing,
        Self::Heartbeat,
        Self::Scratch,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::Whoosh => l("Vuuş (geçiş)", "Whoosh"),
            Self::Swish => l("Hızlı vuuş", "Fast swish"),
            Self::Pop => "Pop",
            Self::Click => l("Tık", "Click"),
            Self::Ding => l("Zil (ding)", "Ding"),
            Self::Success => l("Başarı", "Success"),
            Self::Error => l("Hata", "Wrong answer"),
            Self::Impact => l("Vurucu darbe", "Impact"),
            Self::BassDrop => l("Bas düşüşü", "Bass drop"),
            Self::Riser => l("Yükselen gerilim", "Riser"),
            Self::SuckBack => l("Ters vuuş", "Reverse hit"),
            Self::Glitch => "Glitch",
            Self::Shutter => l("Fotoğraf makinesi", "Camera shutter"),
            Self::Typing => l("Klavye", "Typing"),
            Self::Heartbeat => l("Kalp atışı", "Heartbeat"),
            Self::Scratch => l("Plak çizme", "Record scratch"),
        }
    }

    /// Length in seconds.
    pub fn duration(self) -> f64 {
        match self {
            Self::Whoosh => 0.8,
            Self::Swish => 0.35,
            Self::Pop => 0.16,
            Self::Click => 0.06,
            Self::Ding => 1.6,
            Self::Success => 1.2,
            Self::Error => 0.6,
            Self::Impact => 1.8,
            Self::BassDrop => 1.6,
            Self::Riser => 2.5,
            Self::SuckBack => 1.2,
            Self::Glitch => 0.5,
            Self::Shutter => 0.3,
            Self::Typing => 1.2,
            Self::Heartbeat => 1.0,
            Self::Scratch => 0.5,
        }
    }

    /// Where in the sound its accent falls, so it can be put on a cut.
    pub fn accent(self) -> f64 {
        match self {
            Self::Whoosh => 0.4,
            Self::Swish => 0.15,
            Self::Riser | Self::SuckBack => self.duration() - 0.05,
            _ => 0.0,
        }
    }

    /// The sound's samples (left, right), peaking at 0.8.
    pub fn samples(self) -> Vec<[f32; 2]> {
        let n = (self.duration() * RATE as f64) as usize;
        let mut out = match self {
            Self::Whoosh => whoosh(n, 0.5, 350.0, 2600.0),
            Self::Swish => whoosh(n, 0.42, 1200.0, 6000.0),
            Self::Pop => {
                let mut o = Osc::default();
                mono(n, |t| {
                    o.sin(260.0 + 700.0 * (t / 0.05).min(1.0)) * (-t * 38.0).exp()
                })
            }
            Self::Click => {
                let mut r = Rng(3);
                let mut o = Osc::default();
                mono(n, |t| {
                    (r.noise() * 0.6 + o.sin(2400.0)) * (-t * 160.0).exp()
                })
            }
            Self::Ding => mono(n, |t| bell(t, 1568.0)),
            Self::Success => mono(n, |t| {
                [(0.0, 784.0), (0.11, 988.0), (0.22, 1319.0)]
                    .iter()
                    .map(|&(at, f)| bell(t - at, f))
                    .sum()
            }),
            Self::Error => mono(n, |t| {
                // Two low buzzes, the second lower.
                let (f, u) = if t < 0.22 {
                    (185.0, t)
                } else {
                    (139.0, t - 0.22)
                };
                let buzz: f32 = (1..8)
                    .step_by(2)
                    .map(|k| (TAU * f * k as f32 * t).sin() / k as f32)
                    .sum();
                let len = if t < 0.22 { 0.18 } else { 0.36 };
                buzz * edges(u, len, 0.008)
            }),
            Self::Impact => {
                let mut r = Rng(11);
                let mut f = Filter::default();
                let mut o = Osc::default();
                mono(n, |t| {
                    let thump = o.sin(42.0 + 110.0 * (-t * 22.0).exp()) * (-t * 3.2).exp();
                    let hit = f.low(r.noise(), 300.0 + 5000.0 * (-t * 16.0).exp(), 0.8);
                    (thump * 1.4 + hit * (-t * 7.0).exp()).tanh()
                })
            }
            Self::BassDrop => {
                let mut o = Osc::default();
                mono(n, |t| {
                    let f = 34.0 + 130.0 * (-t * 2.6).exp();
                    (o.sin(f) * 1.8).tanh() * (-t * 1.3).exp()
                })
            }
            Self::Riser => {
                let mut r = [Rng(21), Rng(22)];
                let mut f = [Filter::default(), Filter::default()];
                let mut o = Osc::default();
                let d = self.duration() as f32;
                stereo(n, |t| {
                    let p = t / d;
                    let g = p * p;
                    let tone = o.sin(180.0 * 2f32.powf(p * 3.0)) * 0.35;
                    [0, 1].map(|c| {
                        (f[c].band(r[c].noise(), 400.0 * 2f32.powf(p * 4.0), 0.5) + tone) * g
                    })
                })
            }
            Self::SuckBack => {
                let mut v = Self::Impact.opening(n);
                v.reverse();
                v
            }
            Self::Glitch => {
                let mut r = Rng(31);
                let mut o = Osc::default();
                let (mut step, mut freq, mut on, mut noisy) = (usize::MAX, 0.0, false, false);
                mono(n, |t| {
                    let k = (t / 0.035) as usize;
                    if k != step {
                        step = k;
                        freq = 200.0 * 2f32.powf(r.noise().abs() * 4.5);
                        on = r.noise() > -0.4;
                        noisy = r.noise() > 0.4;
                    }
                    let s = if noisy {
                        r.noise()
                    } else {
                        o.sin(freq).signum() * 0.6
                    };
                    if on { s } else { 0.0 }
                })
            }
            Self::Shutter => {
                let mut r = Rng(41);
                let mut f = Filter::default();
                mono(n, |t| {
                    // Mirror up, then the shutter closes.
                    let hit = |at: f32, k: f32| {
                        if t < at { 0.0 } else { (-(t - at) * k).exp() }
                    };
                    let e = hit(0.0, 120.0) + 0.5 * hit(0.045, 90.0) + 0.9 * hit(0.12, 70.0);
                    f.band(r.noise(), 3200.0, 0.7) * e
                })
            }
            Self::Typing => {
                let mut r = Rng(51);
                let mut f = Filter::default();
                let keys = [0.0, 0.13, 0.22, 0.38, 0.47, 0.6, 0.76, 0.85, 1.0];
                mono(n, |t| {
                    let x = r.noise();
                    let mut e = 0.0;
                    let mut pitch = 2500.0;
                    for (i, &at) in keys.iter().enumerate() {
                        if t >= at {
                            e = (-(t - at) * 110.0).exp()
                                + 0.35 * (-((t - at - 0.05).abs()) * 300.0).exp();
                            pitch = 1900.0 + 260.0 * ((i * 5) % 7) as f32;
                        }
                    }
                    f.band(x, pitch, 0.6) * e
                })
            }
            Self::Heartbeat => mono(n, |t| {
                let beat = |at: f32, g: f32| {
                    let u = t - at;
                    if u < 0.0 {
                        return 0.0;
                    }
                    // Falls from 95 to 50 Hz; the phase is the sweep's integral.
                    let phase = 50.0 * u + 45.0 / 30.0 * (1.0 - (-u * 30.0).exp());
                    (TAU * phase).sin() * (-u * 16.0).exp() * g
                };
                beat(0.0, 1.0) + beat(0.27, 0.75)
            }),
            Self::Scratch => {
                let mut r = Rng(61);
                let mut f = Filter::default();
                let mut o = Osc::default();
                let d = self.duration() as f32;
                mono(n, |t| {
                    // The record is pulled back, then pushed forward.
                    let v = (TAU * t / d * 1.5).sin().abs();
                    let hz = 250.0 + 2600.0 * v;
                    let tone: f32 = o.sin(hz * 0.4);
                    (f.band(r.noise(), hz, 0.25) + tone * 0.5) * v
                })
            }
        };
        finish(&mut out);
        out
    }

    /// `n` samples from this sound's start.
    fn opening(self, n: usize) -> Vec<[f32; 2]> {
        let mut v = self.samples();
        v.truncate(n);
        v
    }

    /// The sound as a WAV file in `dir`, written the first time.
    fn file_in(self, dir: &Path) -> Result<PathBuf> {
        let path = dir.join(format!("{self:?}-{SOUNDS_VERSION}.wav"));
        if path.is_file() {
            return Ok(path);
        }
        std::fs::create_dir_all(dir)?;
        // Under another name first, so a half-written file is never used.
        let tmp = dir.join(format!("{self:?}-{}.tmp", std::process::id()));
        std::fs::write(&tmp, wav(&self.samples()))?;
        std::fs::rename(&tmp, &path)?;
        Ok(path)
    }

    pub fn file(self) -> Result<PathBuf> {
        self.file_in(&crate::autosave::data_dir().join("sounds"))
            .context(l(
                "Ses efekti hazırlanamadı",
                "Couldn't prepare the sound effect",
            ))
    }
}

// ---------- synthesis ----------

fn mono(n: usize, mut f: impl FnMut(f32) -> f32) -> Vec<[f32; 2]> {
    stereo(n, |t| [f(t); 2])
}

fn stereo(n: usize, mut f: impl FnMut(f32) -> [f32; 2]) -> Vec<[f32; 2]> {
    (0..n).map(|i| f(i as f32 / RATE as f32)).collect()
}

/// Noise (-1..1), the same every time.
struct Rng(u32);

impl Rng {
    fn noise(&mut self) -> f32 {
        self.0 = self.0.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        (self.0 >> 8) as f32 / (1 << 23) as f32 - 1.0
    }
}

/// A sine whose pitch can change without clicks.
#[derive(Default)]
struct Osc(f32);

impl Osc {
    fn sin(&mut self, hz: f32) -> f32 {
        self.0 = (self.0 + hz / RATE as f32).fract();
        (TAU * self.0).sin()
    }
}

/// A state-variable filter whose cutoff can move.
#[derive(Default)]
struct Filter {
    a: f32,
    b: f32,
}

impl Filter {
    /// (low, band) for one sample; a lower `damp` rings more.
    fn step(&mut self, x: f32, hz: f32, damp: f32) -> (f32, f32) {
        let g = (std::f32::consts::PI * (hz / RATE as f32).min(0.45)).tan();
        let k = 2.0 * damp;
        let a1 = 1.0 / (1.0 + g * (g + k));
        let v3 = x - self.b;
        let v1 = a1 * self.a + g * a1 * v3;
        let v2 = self.b + g * v1;
        self.a = 2.0 * v1 - self.a;
        self.b = 2.0 * v2 - self.b;
        (v2, v1)
    }
    fn low(&mut self, x: f32, hz: f32, damp: f32) -> f32 {
        self.step(x, hz, damp).0
    }
    fn band(&mut self, x: f32, hz: f32, damp: f32) -> f32 {
        self.step(x, hz, damp).1
    }
}

/// 1 inside `0..len`, with soft edges.
fn edges(t: f32, len: f32, soft: f32) -> f32 {
    (t / soft).min((len - t) / soft).clamp(0.0, 1.0)
}

/// A struck bell; silent before 0.
fn bell(t: f32, hz: f32) -> f32 {
    if t < 0.0 {
        return 0.0;
    }
    let part = |ratio: f32, gain: f32, decay: f32| {
        (TAU * hz * ratio * t).sin() * gain * (-t * decay).exp()
    };
    part(1.0, 1.0, 4.0) + part(2.76, 0.4, 7.0) + part(5.4, 0.2, 12.0)
}

/// Air rushing past from left to right, loudest at `peak` (0..1).
fn whoosh(n: usize, peak: f32, low: f32, high: f32) -> Vec<[f32; 2]> {
    let mut r = [Rng(1), Rng(2)];
    let mut f = [Filter::default(), Filter::default()];
    let d = n as f32 / RATE as f32;
    stereo(n, |t| {
        let p = t / d;
        // Up to the peak and down again.
        let up = if p < peak {
            p / peak
        } else {
            (1.0 - p) / (1.0 - peak)
        };
        let hz = low * (high / low).powf(up);
        let g = up * up;
        let pan = [1.15 - 0.5 * p, 0.65 + 0.5 * p];
        [0, 1].map(|c| f[c].band(r[c].noise(), hz, 0.45) * g * pan[c])
    })
}

/// Removes clicks at the ends and brings the peak to 0.8.
fn finish(v: &mut [[f32; 2]]) {
    let n = v.len();
    let (head, tail) = (48.min(n), 480.min(n));
    for (i, s) in v.iter_mut().enumerate() {
        let g = (i as f32 / head as f32)
            .min((n - 1 - i) as f32 / tail as f32)
            .min(1.0);
        *s = s.map(|x| x * g);
    }
    let peak = v.iter().flatten().fold(0f32, |m, x| m.max(x.abs()));
    if peak > 0.0 {
        for s in v {
            *s = s.map(|x| x * 0.8 / peak);
        }
    }
}

/// 16-bit stereo WAV.
fn wav(samples: &[[f32; 2]]) -> Vec<u8> {
    let data = samples.len() as u32 * 4;
    let mut b = Vec::with_capacity(44 + data as usize);
    b.extend(b"RIFF");
    b.extend((36 + data).to_le_bytes());
    b.extend(b"WAVEfmt ");
    b.extend(16u32.to_le_bytes());
    b.extend(1u16.to_le_bytes()); // PCM
    b.extend(2u16.to_le_bytes());
    b.extend(RATE.to_le_bytes());
    b.extend((RATE * 4).to_le_bytes());
    b.extend(4u16.to_le_bytes());
    b.extend(16u16.to_le_bytes());
    b.extend(b"data");
    b.extend(data.to_le_bytes());
    for x in samples.iter().flatten() {
        b.extend(((x.clamp(-1.0, 1.0) * 32767.0) as i16).to_le_bytes());
    }
    b
}

// ---------- on the timeline ----------

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Sfx {
    /// Session-only identity; reassigned on load.
    #[serde(skip)]
    pub id: u64,
    /// The built-in sound, or `None` for the user's own file.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sound: Option<Sound>,
    /// The user's file. Empty for built-in sounds, whose file belongs to
    /// this computer, not to the project.
    #[serde(skip_serializing_if = "is_empty")]
    pub path: PathBuf,
    /// Timeline seconds where it starts.
    pub start: f64,
    /// Length of the sound in seconds.
    pub duration: f64,
    pub volume_db: f32,
}

fn is_empty(p: &Path) -> bool {
    p.as_os_str().is_empty()
}

impl Sfx {
    pub fn built_in(sound: Sound, start: f64) -> Self {
        Self {
            sound: Some(sound),
            start: start.max(0.0),
            duration: sound.duration(),
            volume_db: -6.0,
            ..Self::default()
        }
    }

    pub fn from_file(path: PathBuf, duration: f64, start: f64) -> Self {
        Self {
            path,
            duration,
            start: start.max(0.0),
            ..Self::default()
        }
    }

    pub fn end(&self) -> f64 {
        self.start + self.duration
    }

    pub fn name(&self) -> String {
        match self.sound {
            Some(s) => s.label().into(),
            None => self
                .path
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default(),
        }
    }

    /// The file to play, if there is one.
    pub fn file(&self) -> Option<PathBuf> {
        match self.sound {
            Some(s) => s
                .file()
                .inspect_err(|e| crate::logs::info(&format!("Sound effect {s:?}: {e:#}")))
                .ok(),
            None => self.path.is_file().then(|| self.path.clone()),
        }
    }

    /// Keeps values in range. The start and duration must be finite.
    pub fn sanitize(&mut self) {
        self.start = self.start.max(0.0);
        if let Some(s) = self.sound {
            self.duration = s.duration();
            self.path = PathBuf::new();
        }
        self.volume_db = if self.volume_db.is_finite() {
            self.volume_db.clamp(-30.0, 12.0)
        } else {
            0.0
        };
    }
}

/// The sound effects heard in a stream from timeline time `t0` on: each
/// distinct file once (an ffmpeg input), with what plays from it.
pub struct Mix<'a> {
    files: Vec<(PathBuf, Vec<&'a Sfx>)>,
    t0: f64,
}

impl<'a> Mix<'a> {
    /// `None` when there is nothing to play before `total`.
    pub fn new(all: &'a [Sfx], t0: f64, total: f64) -> Option<Self> {
        let mut files: Vec<(PathBuf, Vec<&Sfx>)> = Vec::new();
        for s in all {
            if s.end() <= t0 + 1e-3 || s.start >= total || s.duration <= 0.0 {
                continue;
            }
            let Some(path) = s.file() else { continue };
            match files.iter_mut().find(|(p, _)| *p == path) {
                Some((_, v)) => v.push(s),
                None => files.push((path, vec![s])),
            }
        }
        (!files.is_empty()).then_some(Self { files, t0 })
    }

    pub fn input_args(&self) -> Vec<String> {
        self.files
            .iter()
            .flat_map(|(p, _)| ["-i".into(), p.to_string_lossy().into_owned()])
            .collect()
    }

    /// Filters that lay the sounds (inputs from `first` on) over `[base]`
    /// into `[out]`, which stays as long as `[base]`.
    pub fn filters(&self, first: usize, base: &str, out: &str) -> String {
        let mut g = String::new();
        let mut labels = String::new();
        let mut n = 0;
        for (k, (_, hits)) in self.files.iter().enumerate() {
            g.push_str(&format!(
                "[{}:a]aresample=48000,aformat=sample_fmts=fltp:channel_layouts=stereo,asplit={}",
                first + k,
                hits.len()
            ));
            for j in 0..hits.len() {
                g.push_str(&format!("[sf{k}i{j}]"));
            }
            g.push(';');
            for (j, s) in hits.iter().enumerate() {
                let into = (self.t0 - s.start).max(0.0);
                let delay = ((s.start - self.t0).max(0.0) * 1000.0).round() as u64;
                g.push_str(&format!(
                    "[sf{k}i{j}]atrim=start={}:end={},asetpts=PTS-STARTPTS,volume={}dB,adelay={delay}:all=1[sf{n}];",
                    num(into),
                    num(s.duration),
                    num(s.volume_db as f64)
                ));
                labels.push_str(&format!("[sf{n}]"));
                n += 1;
            }
        }
        g.push_str(&format!(
            "[{base}]{labels}amix=inputs={}:duration=first:normalize=0,alimiter=limit=0.95:level=false[{out}]",
            n + 1
        ));
        g
    }
}

impl crate::project::Project {
    /// Adds a sound effect and returns its id.
    pub fn add_sfx(&mut self, mut s: Sfx) -> u64 {
        let id = self.sfx.iter().map(|s| s.id).max().unwrap_or(0);
        self.last_sfx_id = self.last_sfx_id.max(id) + 1;
        s.id = self.last_sfx_id;
        self.sfx.push(s);
        self.touch();
        self.last_sfx_id
    }

    pub fn sfx_index(&self, id: u64) -> Option<usize> {
        self.sfx.iter().position(|s| s.id == id)
    }

    /// Puts fitting sounds on what happens in the video: transitions, texts
    /// appearing (typing for a typewriter text), and effects set to a moment.
    /// Places that already have a sound are left alone. Returns how many were added.
    pub fn add_matching_sfx(&mut self) -> usize {
        use crate::media::effects::EffectKind;
        use crate::media::transition::TransitionKind;
        let total = self.duration();
        let mut want: Vec<(Sound, f64)> = Vec::new();
        for (i, c) in self.clips.iter().enumerate() {
            let start = self.clip_start(i);
            let len = c.timeline_len();
            if self.transition_half(i) > 0.0 {
                let sound = match c.transition.kind {
                    TransitionKind::Whip | TransitionKind::QuickZoom => Sound::Swish,
                    TransitionKind::CameraShake => Sound::Impact,
                    TransitionKind::Glitch => Sound::Glitch,
                    _ => Sound::Whoosh,
                };
                want.push((sound, start + len));
            }
            for e in &c.effects {
                let sound = match e.kind {
                    EffectKind::PunchIn => Sound::Swish,
                    EffectKind::Flash => Sound::Shutter,
                    EffectKind::Glitch => Sound::Glitch,
                    _ => continue,
                };
                if !e.is_whole() && (0.0..len).contains(&e.start) {
                    want.push((sound, start + e.start));
                }
            }
        }
        for t in &self.titles {
            if t.image.is_none() && t.has_content() && t.start < total {
                let sound = match t.animation {
                    crate::titles::Animation::Typewriter if t.sticker.is_none() => Sound::Typing,
                    _ => Sound::Pop,
                };
                want.push((sound, t.start));
            }
        }
        let mut added = 0;
        for (sound, at) in want {
            let taken = self.sfx.iter().any(|s| {
                let accent = s.sound.map_or(0.0, Sound::accent);
                (s.start + accent - at).abs() < 0.15
            });
            if !taken {
                self.add_sfx(Sfx::built_in(sound, at - sound.accent()));
                added += 1;
            }
        }
        added
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::media::effects::{Effect, EffectKind};
    use crate::project::Project;

    #[test]
    fn every_sound_is_audible_clean_and_the_right_length() {
        for s in Sound::ALL {
            let v = s.samples();
            assert_eq!(v.len(), (s.duration() * 48_000.0) as usize, "{s:?}");
            let peak = v.iter().flatten().fold(0f32, |m, x| m.max(x.abs()));
            assert!((peak - 0.8).abs() < 1e-3, "{s:?}: peak {peak}");
            let rms =
                (v.iter().flatten().map(|x| x * x).sum::<f32>() / (v.len() * 2) as f32).sqrt();
            assert!(rms > 0.02, "{s:?}: too quiet ({rms})");
            let dc = v.iter().flatten().sum::<f32>() / (v.len() * 2) as f32;
            assert!(dc.abs() < 0.03, "{s:?}: offset {dc}");
            // Starts and ends in silence: no clicks.
            assert!(
                v[0][0].abs() < 0.01 && v[v.len() - 1][0].abs() < 0.01,
                "{s:?}"
            );
            assert!(s.accent() < s.duration());
        }
    }

    #[test]
    fn repeated_sounds_share_an_input_and_start_in_place() {
        let dir = std::env::temp_dir().join("editify_sfx_unit");
        std::fs::create_dir_all(&dir).unwrap();
        let (a, b) = (dir.join("a.wav"), dir.join("b.wav"));
        for p in [&a, &b] {
            std::fs::write(p, wav(&Sound::Pop.samples())).unwrap();
        }
        let all = [
            Sfx::from_file(a.clone(), 1.0, 2.0),
            Sfx::from_file(b, 1.0, 5.0),
            Sfx::from_file(a, 1.0, 8.0),
            Sfx::from_file(dir.join("gone.wav"), 1.0, 3.0),
        ];
        let m = Mix::new(&all, 0.0, 20.0).unwrap();
        assert_eq!(m.input_args().len(), 4); // two files, "-i" each
        let g = m.filters(3, "x", "out");
        assert!(
            g.contains("[3:a]") && g.contains("asplit=2[sf0i0][sf0i1]"),
            "{g}"
        );
        assert!(
            g.contains("adelay=2000") && g.contains("adelay=8000") && g.contains("adelay=5000")
        );
        assert!(g.contains("[x][sf0][sf1][sf2]amix=inputs=4:duration=first"));
        // From the middle of the first sound: the rest of it, at once.
        let g = Mix::new(&all, 2.4, 20.0).unwrap().filters(0, "x", "out");
        assert!(
            g.contains("atrim=start=0.4:end=1") && g.contains("adelay=0:"),
            "{g}"
        );
        // Past the end of the video, or over: nothing.
        assert!(Mix::new(&all, 0.0, 1.0).is_none());
        assert!(Mix::new(&all, 10.0, 20.0).is_none());
    }

    #[test]
    fn matching_sounds_go_on_transitions_texts_and_moments_once() {
        let mut p = Project::default();
        for _ in 0..2 {
            let id = p.add_black("/x.png".into(), 4.0);
            assert!(id > 0);
        }
        p.clips[0].transition.kind = crate::media::transition::TransitionKind::Slide;
        p.clips[1].effects = vec![
            Effect::at(EffectKind::PunchIn, Some(2.0)),
            Effect::new(EffectKind::Blur),
        ];
        p.add_title(crate::titles::Title {
            text: "Hey".into(),
            start: 1.0,
            end: 2.0,
            ..Default::default()
        });
        assert_eq!(p.add_matching_sfx(), 3);
        let at = |s: Sound| p.sfx.iter().find(|x| x.sound == Some(s)).unwrap().start;
        // The accent, not the start, falls on the cut.
        assert!((at(Sound::Whoosh) - 3.6).abs() < 1e-9);
        assert!((at(Sound::Swish) - 5.85).abs() < 1e-9);
        assert!((at(Sound::Pop) - 1.0).abs() < 1e-9);
        assert_eq!(p.add_matching_sfx(), 0);
    }
}

#[cfg(test)]
mod e2e {
    use super::*;
    use crate::media::encoder;
    use crate::media::export::{build_args, timeline_audio_args};
    use crate::media::probe::probe;
    use crate::project::Project;
    use crate::util::command;

    /// Loudness (RMS) of each 0.25 s of an ffmpeg audio output.
    fn levels(args: Vec<String>) -> Vec<f32> {
        let out = command("ffmpeg")
            .args(["-nostdin", "-loglevel", "error"])
            .args(args)
            .args(["-f", "f32le", "-ac", "2", "-ar", "48000", "-"])
            .output()
            .unwrap();
        assert!(
            out.status.success(),
            "{}",
            String::from_utf8_lossy(&out.stderr)
        );
        let v: Vec<f32> = out
            .stdout
            .as_chunks::<4>()
            .0
            .iter()
            .map(|b| f32::from_le_bytes(*b))
            .collect();
        v.chunks(24_000)
            .map(|c| (c.iter().map(|x| x * x).sum::<f32>() / c.len() as f32).sqrt())
            .collect()
    }

    /// Sounds land at their time in the export and the preview, next to
    /// music, a PiP and a closing fade: `cargo test -- --ignored sounds_land`.
    #[test]
    #[ignore]
    fn sounds_land_in_place_in_export_and_preview() {
        let dir = std::env::temp_dir().join("editify_sfx");
        std::fs::create_dir_all(&dir).unwrap();
        let clip = dir.join("src.mp4");
        assert!(
            command("ffmpeg")
                .args(["-y", "-loglevel", "error", "-f", "lavfi", "-i"])
                .arg("testsrc2=s=320x180:r=30:d=6")
                .args(["-f", "lavfi", "-i", "anullsrc=r=48000:cl=stereo"])
                .args(["-shortest", "-pix_fmt", "yuv420p"])
                .arg(&clip)
                .status()
                .unwrap()
                .success()
        );
        let song = dir.join("song.wav");
        std::fs::write(&song, wav(&vec![[0.0; 2]; 48_000 * 6])).unwrap();
        let mut p = Project::default();
        p.add(clip.clone(), probe(&clip).unwrap());
        p.add_pip(clip.clone(), probe(&clip).unwrap(), 0.0);
        p.music = Some(crate::media::music::Music {
            path: song,
            duration: 6.0,
            ..Default::default()
        });
        p.closing.color = crate::edge_fade::EdgeColor::Black;
        p.add_sfx(Sfx::built_in(Sound::Error, 1.0));
        p.add_sfx(Sfx::built_in(Sound::Pop, 2.5));
        p.add_sfx(Sfx::built_in(Sound::Error, 4.0));
        let out = dir.join("out.mp4");
        assert!(
            command("ffmpeg")
                .args(build_args(&p, &out, encoder::detect().unwrap()))
                .stdout(std::process::Stdio::null())
                .status()
                .unwrap()
                .success()
        );
        assert!((probe(&out).unwrap().duration - 6.0).abs() < 0.1);
        let export = levels(vec!["-i".into(), out.to_string_lossy().into_owned()]);
        let preview = levels(timeline_audio_args(&p, 0.0).unwrap());
        for (name, v) in [("export", &export), ("preview", &preview)] {
            for (k, loud) in [
                (2, false),
                (4, true),
                (8, false),
                (10, true),
                (14, false),
                (16, true),
                (20, false),
            ] {
                assert_eq!(v[k] > 0.02, loud, "{name} at {} s: {v:?}", k as f32 / 4.0);
            }
        }
        // Playing from 4 s: the third sound comes at once, the earlier ones not.
        let late = levels(timeline_audio_args(&p, 4.0).unwrap());
        assert!(late[0] > 0.02 && late[4] < 0.02, "{late:?}");
        assert_eq!(late.len(), 8);
    }
}
