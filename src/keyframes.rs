//! Keyframe animation: a property's value at points in time, with smooth
//! (ease-in-out) movement between them.
//!
//! The same curve is evaluated two ways: in Rust for the preview
//! ([`Track::value_at`]) and as an ffmpeg expression for the export
//! ([`Track::expr`]), so both move identically.

use serde::{Deserialize, Serialize};

use crate::util::num;

/// Most keyframes a track keeps (ffmpeg expressions nest one level per key).
pub const MAX_KEYS: usize = 48;
/// Keys closer than this (seconds) count as the same moment.
pub const SAME_TIME: f64 = 1.0 / 60.0;

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Key {
    /// Seconds from the start of the item it belongs to.
    pub t: f64,
    pub v: f32,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct Track {
    keys: Vec<Key>,
}

fn smooth(x: f64) -> f64 {
    let x = x.clamp(0.0, 1.0);
    x * x * (3.0 - 2.0 * x)
}

impl Track {
    pub fn keys(&self) -> &[Key] {
        &self.keys
    }

    pub fn is_animated(&self) -> bool {
        !self.keys.is_empty()
    }

    /// The value at `t` (seconds into the item); `base` if there are no keys.
    pub fn value_at(&self, t: f64, base: f32) -> f32 {
        let k = &self.keys;
        match k.len() {
            0 => base,
            1 => k[0].v,
            _ => {
                if t <= k[0].t {
                    return k[0].v;
                }
                for w in k.windows(2) {
                    let (a, b) = (w[0], w[1]);
                    if t < b.t {
                        let e = smooth((t - a.t) / (b.t - a.t).max(1e-9));
                        return a.v + (b.v - a.v) * e as f32;
                    }
                }
                k[k.len() - 1].v
            }
        }
    }

    /// The same curve as an ffmpeg expression of `var` (an expression for
    /// the seconds into the item, e.g. `(t-2.5)`).
    pub fn expr(&self, var: &str, base: f32) -> String {
        let k = &self.keys;
        let v = |x: f32| num(x as f64);
        match k.len() {
            0 => v(base),
            1 => v(k[0].v),
            _ => {
                let mut e = v(k[k.len() - 1].v);
                for i in (0..k.len() - 1).rev() {
                    let (a, b) = (k[i], k[i + 1]);
                    let x = format!(
                        "clip(({var}-{})/{},0,1)",
                        num(a.t),
                        num((b.t - a.t).max(1e-9))
                    );
                    let seg = format!(
                        "({}+({})*{x}*{x}*(3-2*{x}))",
                        v(a.v),
                        num((b.v - a.v) as f64)
                    );
                    e = format!("if(lt({var},{}),{seg},{e})", num(b.t));
                }
                e
            }
        }
    }

    /// The key at about time `t`, if any.
    pub fn key_near(&self, t: f64) -> Option<usize> {
        self.keys.iter().position(|k| (k.t - t).abs() < SAME_TIME)
    }

    /// Sets the value at `t`: updates a key there or adds one (kept sorted).
    pub fn set(&mut self, t: f64, v: f32) {
        let t = t.max(0.0);
        match self.key_near(t) {
            Some(i) => self.keys[i].v = v,
            None if self.keys.len() < MAX_KEYS => {
                let i = self.keys.partition_point(|k| k.t < t);
                self.keys.insert(i, Key { t, v });
            }
            None => {}
        }
    }

    /// Removes the key at about `t`. Returns whether one was there.
    pub fn remove_near(&mut self, t: f64) -> bool {
        match self.key_near(t) {
            Some(i) => {
                self.keys.remove(i);
                true
            }
            None => false,
        }
    }

    pub fn remove(&mut self, i: usize) {
        if i < self.keys.len() {
            self.keys.remove(i);
        }
    }

    /// Moves key `i` to time `t` (keeping order; never past its neighbours).
    pub fn move_key(&mut self, i: usize, t: f64) {
        let Some(&Key { v, .. }) = self.keys.get(i) else {
            return;
        };
        let lo = if i > 0 {
            self.keys[i - 1].t + SAME_TIME
        } else {
            0.0
        };
        let hi = self.keys.get(i + 1).map_or(f64::MAX, |k| k.t - SAME_TIME);
        self.keys[i] = Key {
            t: t.clamp(lo, hi.max(lo)),
            v,
        };
    }

    pub fn clear(&mut self) {
        self.keys.clear();
    }

    /// Moves every key by `dt` seconds, dropping ones that end up before 0.
    pub fn shifted(&self, dt: f64) -> Track {
        Track {
            keys: self
                .keys
                .iter()
                .map(|k| Key {
                    t: k.t + dt,
                    v: k.v,
                })
                .filter(|k| k.t >= -60.0)
                .collect(),
        }
    }

    /// The track played backwards over `len` seconds (t → len − t).
    pub fn mirrored(&self, len: f64) -> Track {
        let mut keys: Vec<Key> = self
            .keys
            .iter()
            .map(|k| Key {
                t: len - k.t,
                v: k.v,
            })
            .collect();
        keys.sort_by(|a, b| a.t.total_cmp(&b.t));
        Track { keys }
    }

    /// A cleaned-up copy from a file: finite, sorted, limited.
    pub fn sanitized(&self) -> Track {
        let mut keys: Vec<Key> = self
            .keys
            .iter()
            // Keys slightly before the item (from a split) keep the curve continuous.
            .filter(|k| k.t.is_finite() && k.v.is_finite() && k.t >= -60.0)
            .copied()
            .collect();
        keys.sort_by(|a, b| a.t.total_cmp(&b.t));
        keys.dedup_by(|b, a| (b.t - a.t).abs() < SAME_TIME);
        keys.truncate(MAX_KEYS);
        Track { keys }
    }
}

/// Animatable properties of an overlay (text, logo, PiP).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Anim {
    /// Centre, as a fraction of the frame width / height.
    pub x: Track,
    pub y: Track,
    /// Size multiplier (1 = the item's own size).
    pub scale: Track,
    /// 0..1, multiplied with the item's own opacity.
    pub opacity: Track,
}

impl Anim {
    pub fn is_animated(&self) -> bool {
        self.x.is_animated()
            || self.y.is_animated()
            || self.scale.is_animated()
            || self.opacity.is_animated()
    }

    /// `(x, y, scale, opacity)` at `t` seconds into the item.
    pub fn at(&self, t: f64, pos: (f32, f32)) -> (f32, f32, f32, f32) {
        (
            self.x.value_at(t, pos.0),
            self.y.value_at(t, pos.1),
            self.scale.value_at(t, 1.0).max(0.01),
            self.opacity.value_at(t, 1.0).clamp(0.0, 1.0),
        )
    }

    /// All key times (for the timeline), sorted and merged.
    pub fn key_times(&self) -> Vec<f64> {
        let mut t: Vec<f64> = [&self.x, &self.y, &self.scale, &self.opacity]
            .iter()
            .flat_map(|tr| tr.keys().iter().map(|k| k.t))
            .collect();
        t.sort_by(f64::total_cmp);
        t.dedup_by(|b, a| (*b - *a).abs() < SAME_TIME);
        t
    }

    /// Moves every property's key at about `from` to `to`.
    pub fn move_keys_at(&mut self, from: f64, to: f64) {
        for tr in [&mut self.x, &mut self.y, &mut self.scale, &mut self.opacity] {
            if let Some(i) = tr.key_near(from) {
                tr.move_key(i, to);
            }
        }
    }

    /// Removes every property's key at about `t`.
    pub fn remove_keys_at(&mut self, t: f64) {
        for tr in [&mut self.x, &mut self.y, &mut self.scale, &mut self.opacity] {
            tr.remove_near(t);
        }
    }

    pub fn sanitized(&self) -> Anim {
        Anim {
            x: self.x.sanitized(),
            y: self.y.sanitized(),
            scale: self.scale.sanitized(),
            opacity: self.opacity.sanitized(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn track(keys: &[(f64, f32)]) -> Track {
        let mut t = Track::default();
        for &(at, v) in keys {
            t.set(at, v);
        }
        t
    }

    #[test]
    fn interpolates_smoothly_between_keys() {
        let t = track(&[(1.0, 0.0), (3.0, 10.0)]);
        assert_eq!(t.value_at(0.0, 99.0), 0.0); // before: first key
        assert_eq!(t.value_at(2.0, 99.0), 5.0); // halfway
        assert!(t.value_at(1.5, 99.0) < 2.5); // eases in (slower than linear)
        assert_eq!(t.value_at(5.0, 99.0), 10.0); // after: last key
        assert_eq!(Track::default().value_at(2.0, 7.0), 7.0); // no keys: base
        assert_eq!(track(&[(1.0, 4.0)]).value_at(9.0, 0.0), 4.0);
    }

    #[test]
    fn set_updates_inserts_sorted_and_removes() {
        let mut t = track(&[(2.0, 1.0), (0.5, 0.0)]);
        assert_eq!(t.keys().iter().map(|k| k.t).collect::<Vec<_>>(), [0.5, 2.0]);
        t.set(2.005, 3.0); // same moment: update
        assert_eq!(t.keys().len(), 2);
        assert_eq!(t.keys()[1].v, 3.0);
        t.set(1.0, 2.0);
        assert_eq!(t.keys()[1].t, 1.0);
        assert!(t.remove_near(1.0) && !t.remove_near(1.0));
        // Moving a key can't jump over its neighbours.
        t.move_key(0, 5.0);
        assert!(t.keys()[0].t < t.keys()[1].t);
    }

    /// The ffmpeg expression gives the same numbers as the Rust curve.
    #[test]
    fn expression_matches_the_curve() {
        let t = track(&[(0.5, 0.2), (1.5, 0.9), (3.0, 0.4)]);
        let e = t.expr("T", 0.0);
        // A tiny evaluator for the functions the expression uses.
        fn eval(e: &str, tv: f64) -> f64 {
            let src = e.replace('T', &format!("({tv})"));
            let mut p = Parser {
                s: src.as_bytes(),
                i: 0,
            };
            p.expr()
        }
        struct Parser<'a> {
            s: &'a [u8],
            i: usize,
        }
        impl Parser<'_> {
            fn peek(&self) -> u8 {
                *self.s.get(self.i).unwrap_or(&0)
            }
            fn expr(&mut self) -> f64 {
                let mut v = self.term();
                while matches!(self.peek(), b'+' | b'-') {
                    let op = self.peek();
                    self.i += 1;
                    let r = self.term();
                    v = if op == b'+' { v + r } else { v - r };
                }
                v
            }
            fn term(&mut self) -> f64 {
                let mut v = self.atom();
                while matches!(self.peek(), b'*' | b'/') {
                    let op = self.peek();
                    self.i += 1;
                    let r = self.atom();
                    v = if op == b'*' { v * r } else { v / r };
                }
                v
            }
            fn args(&mut self) -> Vec<f64> {
                self.i += 1; // (
                let mut a = vec![self.expr()];
                while self.peek() == b',' {
                    self.i += 1;
                    a.push(self.expr());
                }
                self.i += 1; // )
                a
            }
            fn atom(&mut self) -> f64 {
                if self.peek() == b'(' {
                    self.i += 1;
                    let v = self.expr();
                    self.i += 1;
                    return v;
                }
                if self.peek() == b'-' {
                    self.i += 1;
                    return -self.atom();
                }
                let start = self.i;
                while self.peek().is_ascii_alphabetic() {
                    self.i += 1;
                }
                if self.i > start {
                    let name = std::str::from_utf8(&self.s[start..self.i])
                        .unwrap()
                        .to_string();
                    let a = self.args();
                    return match name.as_str() {
                        "clip" => a[0].clamp(a[1], a[2]),
                        "if" => {
                            if a[0] != 0.0 {
                                a[1]
                            } else {
                                a[2]
                            }
                        }
                        "lt" => (a[0] < a[1]) as i32 as f64,
                        other => panic!("unknown {other}"),
                    };
                }
                while self.peek().is_ascii_digit() || self.peek() == b'.' || self.peek() == b'e' {
                    self.i += 1;
                }
                std::str::from_utf8(&self.s[start..self.i])
                    .unwrap()
                    .parse()
                    .unwrap()
            }
        }
        for i in 0..=40 {
            let at = i as f64 * 0.1;
            let (a, b) = (t.value_at(at, 0.0) as f64, eval(&e, at));
            assert!((a - b).abs() < 1e-4, "at {at}: rust {a}, ffmpeg {b} ({e})");
        }
        assert_eq!(Track::default().expr("T", 0.5), "0.5");
    }

    #[test]
    fn anim_merges_key_times_and_moves_them_together() {
        let mut a = Anim::default();
        a.x.set(1.0, 0.2);
        a.y.set(1.0, 0.3);
        a.scale.set(2.0, 1.5);
        assert_eq!(a.key_times(), [1.0, 2.0]);
        a.move_keys_at(1.0, 0.5);
        assert_eq!(a.key_times(), [0.5, 2.0]);
        a.remove_keys_at(0.5);
        assert_eq!(a.key_times(), [2.0]);
        let (x, _, s, o) = a.at(2.0, (0.9, 0.1));
        assert_eq!((x, s, o), (0.9, 1.5, 1.0));
    }

    /// A logo moving left → right, a PiP moving and growing, and the clip's
    /// volume fading up: positions and loudness in the export follow the
    /// keyframe curves: `cargo test -- --ignored keyframed_export`.
    #[test]
    #[ignore]
    fn keyframed_export_follows_the_curves() {
        use crate::media::probe::probe;
        use crate::project::Project;
        use crate::titles::{Animation, Title};
        use crate::util::command;
        let dir = std::env::temp_dir().join("editify_keyframes");
        std::fs::create_dir_all(&dir).unwrap();
        let ff = |args: &[&str], out: &std::path::Path| {
            assert!(
                command("ffmpeg")
                    .args(args)
                    .arg(out)
                    .status()
                    .unwrap()
                    .success()
            );
        };
        let main = dir.join("main.mp4");
        ff(
            &[
                "-y",
                "-loglevel",
                "error",
                "-f",
                "lavfi",
                "-i",
                "color=c=0x404040:s=640x360:r=30:d=3",
                "-f",
                "lavfi",
                "-i",
                "sine=frequency=440:duration=3",
                "-shortest",
                "-pix_fmt",
                "yuv420p",
            ],
            &main,
        );
        // White, not red: red on this grey has almost the same brightness, and
        // OpenH264 (Linux) decides motion on brightness, so it left red traces
        // where the logo had been and the measured centre drifted.
        let logo = dir.join("white.png");
        ff(
            &[
                "-y",
                "-loglevel",
                "error",
                "-f",
                "lavfi",
                "-i",
                "color=c=0xFFFFFF:s=64x64",
                "-frames:v",
                "1",
            ],
            &logo,
        );
        let cam = dir.join("green.mp4");
        ff(
            &[
                "-y",
                "-loglevel",
                "error",
                "-f",
                "lavfi",
                "-i",
                "color=c=0x00C000:s=320x180:r=30:d=3",
                "-pix_fmt",
                "yuv420p",
            ],
            &cam,
        );

        let mut p = Project::default();
        p.add(main.clone(), probe(&main).unwrap());
        // Volume: -40 dB at the start, full at 2 s.
        p.clips[0].volume.set(0.0, -40.0);
        p.clips[0].volume.set(2.0, 0.0);
        // Logo: 10 % wide, at mid height, moving from x 0.2 to 0.8 over 0..2 s.
        let mut logo_t = Title {
            pos: (0.2, 0.25),
            size: 0.1,
            animation: Animation::None,
            ..Title::image(logo.clone(), 0.0, 3.0)
        };
        logo_t.anim.x.set(0.0, 0.2);
        logo_t.anim.x.set(2.0, 0.8);
        p.add_title(logo_t.clone());
        // PiP: low in the frame, moving 0.2 → 0.8 and doubling in size.
        let id = p.add_pip(cam.clone(), probe(&cam).unwrap(), 0.0);
        let i = p.pip_index(id).unwrap();
        p.pips[i].size = 0.15;
        p.pips[i].pos = (0.2, 0.75);
        p.pips[i].shape = crate::pip::Shape::Rect;
        p.pips[i].anim.x.set(0.0, 0.2);
        p.pips[i].anim.x.set(2.0, 0.8);
        p.pips[i].anim.scale.set(0.0, 1.0);
        p.pips[i].anim.scale.set(2.0, 2.0);

        let out = dir.join("animated.mp4");
        let st = command("ffmpeg")
            .args(crate::media::export::build_args(
                &p,
                &out,
                crate::media::encoder::detect().unwrap(),
            ))
            .stdout(std::process::Stdio::null())
            .status()
            .unwrap();
        assert!(st.success());
        let frame = |t: f64| {
            command("ffmpeg")
                .args(["-v", "error", "-ss", &t.to_string(), "-i"])
                .arg(&out)
                .args(["-frames:v", "1", "-f", "rawvideo", "-pix_fmt", "rgb24", "-"])
                .output()
                .unwrap()
                .stdout
        };
        // Centre (x) and width of the pixels matching a colour in a row band.
        let span = |f: &[u8], y0: usize, y1: usize, hit: &dyn Fn(&[u8]) -> bool| {
            let (mut lo, mut hi) = (usize::MAX, 0);
            for y in y0..y1 {
                for x in 0..640 {
                    let i = (y * 640 + x) * 3;
                    if hit(&f[i..i + 3]) {
                        lo = lo.min(x);
                        hi = hi.max(x);
                    }
                }
            }
            assert!(lo <= hi, "colour not found");
            ((lo + hi) as f64 / 2.0 / 640.0, (hi - lo + 1) as f64)
        };
        let white = |p: &[u8]| p.iter().all(|&v| v > 200);
        let green = |p: &[u8]| p[1] > 140 && p[0] < 80 && p[2] < 80;
        for t in [0.2, 1.0, 2.5] {
            let f = frame(t);
            let want = logo_t.anim.x.value_at(t, 0.2) as f64;
            let (lx, _) = span(&f, 60, 120, &white);
            let pip = &p.pips[i];
            let (px, pw) = span(&f, 230, 340, &green);
            let want_px = pip.anim.x.value_at(t, 0.2) as f64;
            let want_pw = pip.box_size(640, 360).0 as f64 * pip.anim.scale.value_at(t, 1.0) as f64;
            eprintln!(
                "t={t}: logo x {lx:.3} (want {want:.3}); PiP x {px:.3} (want {want_px:.3}), width {pw} (want {want_pw:.0})"
            );
            assert!((lx - want).abs() < 0.03, "logo x at {t}");
            assert!((px - want_px).abs() < 0.03, "PiP x at {t}");
            assert!(
                (pw - want_pw).abs() < 0.08 * want_pw + 3.0,
                "PiP width at {t}"
            );
        }
        // Volume: quiet at first, full at the end (≈ -40 dB → 0 dB).
        let audio = command("ffmpeg")
            .args(["-v", "error", "-i"])
            .arg(&out)
            .args(["-ac", "1", "-ar", "48000", "-f", "f32le", "-"])
            .output()
            .unwrap()
            .stdout;
        let a: Vec<f32> = audio
            .as_chunks::<4>()
            .0
            .iter()
            .map(|b| f32::from_le_bytes(*b))
            .collect();
        let rms = |t0: f64, t1: f64| {
            let s = &a[(t0 * 48_000.0) as usize..(t1 * 48_000.0) as usize];
            (s.iter().map(|x| (*x as f64).powi(2)).sum::<f64>() / s.len() as f64).sqrt()
        };
        let db = 20.0 * (rms(0.0, 0.1) / rms(2.5, 2.9)).log10();
        eprintln!("volume at the start vs the end: {db:.1} dB");
        assert!((-44.0..=-34.0).contains(&db), "{db:.1} dB");
    }
}
