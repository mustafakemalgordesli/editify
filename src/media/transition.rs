//! Transitions between clips.
//!
//! A transition is centred on the cut and doesn't change the timeline's
//! length: during the first half the outgoing clip keeps playing while the
//! incoming clip waits on its first frame; during the second half the
//! incoming clip plays while the outgoing one holds its last frame. The export
//! does this with ffmpeg's `tpad` + `xfade`; the preview blends the same two
//! pictures with [`blend`], which follows `xfade`'s formulas, so both look alike.

use crate::i18n::l;
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum TransitionKind {
    #[default]
    None,
    Fade,
    FadeBlack,
    FadeWhite,
    Wipe,
    Slide,
    Circle,
}

impl TransitionKind {
    pub const ALL: [TransitionKind; 7] = [
        Self::None,
        Self::Fade,
        Self::FadeBlack,
        Self::FadeWhite,
        Self::Wipe,
        Self::Slide,
        Self::Circle,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::None => l("Yok (düz kesme)", "None (straight cut)"),
            Self::Fade => l("Çapraz geçiş", "Crossfade"),
            Self::FadeBlack => l("Siyahtan geçiş", "Fade through black"),
            Self::FadeWhite => l("Beyazdan geçiş", "Fade through white"),
            Self::Wipe => l("Silme", "Wipe"),
            Self::Slide => l("Kaydırma", "Slide"),
            Self::Circle => l("Daire", "Circle"),
        }
    }

    /// The `xfade` transition name.
    pub fn xfade(self) -> &'static str {
        match self {
            Self::None | Self::Fade => "fade",
            Self::FadeBlack => "fadeblack",
            Self::FadeWhite => "fadewhite",
            Self::Wipe => "wipeleft",
            Self::Slide => "slideleft",
            Self::Circle => "circleopen",
        }
    }
}

pub const MIN_DURATION: f64 = 0.2;
pub const MAX_DURATION: f64 = 2.0;

/// The transition from a clip into the next one.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Transition {
    pub kind: TransitionKind,
    /// Full length in seconds, centred on the cut.
    pub duration: f64,
}

impl Default for Transition {
    fn default() -> Self {
        Self {
            kind: TransitionKind::None,
            duration: 0.6,
        }
    }
}

impl Transition {
    pub fn is_none(&self) -> bool {
        self.kind == TransitionKind::None
    }
}

fn smoothstep(e0: f32, e1: f32, x: f32) -> f32 {
    let t = ((x - e0) / (e1 - e0)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// `a * m + b * (1 - m)`, as in `xfade`.
fn mix(a: f32, b: f32, m: f32) -> f32 {
    a * m + b * (1.0 - m)
}

/// Blends two RGBA pictures of the same size. `p` runs 0 → 1 over the
/// transition (0 = all `a`, the outgoing clip).
pub fn blend(kind: TransitionKind, a: &[u8], b: &[u8], w: usize, h: usize, p: f32) -> Vec<u8> {
    debug_assert_eq!(a.len(), w * h * 4);
    debug_assert_eq!(b.len(), w * h * 4);
    // xfade's own progress runs 1 → 0.
    let q = 1.0 - p.clamp(0.0, 1.0);
    let mut out = vec![0u8; w * h * 4];
    let px = |buf: &[u8], i: usize| -> [f32; 3] {
        [buf[i] as f32, buf[i + 1] as f32, buf[i + 2] as f32]
    };
    let put = |out: &mut [u8], i: usize, c: [f32; 3]| {
        for k in 0..3 {
            out[i + k] = c[k].round().clamp(0.0, 255.0) as u8;
        }
        out[i + 3] = 255;
    };
    match kind {
        TransitionKind::None | TransitionKind::Fade => {
            for i in (0..out.len()).step_by(4) {
                let (x, y) = (px(a, i), px(b, i));
                put(&mut out, i, [0, 1, 2].map(|k| mix(x[k], y[k], q)));
            }
        }
        TransitionKind::FadeBlack | TransitionKind::FadeWhite => {
            let bg = if kind == TransitionKind::FadeBlack {
                0.0
            } else {
                255.0
            };
            let phase = 0.2;
            let (s0, s1) = (smoothstep(1.0 - phase, 1.0, q), smoothstep(phase, 1.0, q));
            for i in (0..out.len()).step_by(4) {
                let (x, y) = (px(a, i), px(b, i));
                put(
                    &mut out,
                    i,
                    [0, 1, 2].map(|k| mix(mix(x[k], bg, s0), mix(bg, y[k], s1), q)),
                );
            }
        }
        TransitionKind::Wipe => {
            // Left of the edge: outgoing; right: incoming. The edge moves left.
            let edge = (w as f32 * q) as usize;
            for y in 0..h {
                for x in 0..w {
                    let i = (y * w + x) * 4;
                    let src = if x >= edge { b } else { a };
                    out[i..i + 4].copy_from_slice(&src[i..i + 4]);
                    out[i + 3] = 255;
                }
            }
        }
        TransitionKind::Slide => {
            // Both pictures move left; the incoming one enters from the right.
            let z = -(q * w as f32) as i64;
            for y in 0..h {
                for x in 0..w {
                    let zx = z + x as i64;
                    let zz = zx.rem_euclid(w as i64) as usize;
                    let src = if zx >= 0 && zx < w as i64 { b } else { a };
                    let (i, j) = ((y * w + x) * 4, (y * w + zz) * 4);
                    out[i..i + 3].copy_from_slice(&src[j..j + 3]);
                    out[i + 3] = 255;
                }
            }
        }
        TransitionKind::Circle => {
            // A circle of the incoming picture opens from the centre.
            let (cx, cy) = ((w / 2) as f32, (h / 2) as f32);
            let z = cx.hypot(cy);
            let pp = (q - 0.5) * 3.0;
            for y in 0..h {
                for x in 0..w {
                    let i = (y * w + x) * 4;
                    let m = ((x as f32 - cx).hypot(y as f32 - cy) / z + pp).clamp(0.0, 1.0);
                    let (xa, yb) = (px(a, i), px(b, i));
                    put(&mut out, i, [0, 1, 2].map(|k| mix(xa[k], yb[k], m)));
                }
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn solid(c: [u8; 3], w: usize, h: usize) -> Vec<u8> {
        (0..w * h).flat_map(|_| [c[0], c[1], c[2], 255]).collect()
    }

    fn at(img: &[u8], w: usize, x: usize, y: usize) -> [u8; 3] {
        let i = (y * w + x) * 4;
        [img[i], img[i + 1], img[i + 2]]
    }

    #[test]
    fn every_kind_starts_on_a_and_ends_on_b() {
        let (w, h) = (16, 8);
        let (a, b) = (solid([200, 0, 0], w, h), solid([0, 0, 200], w, h));
        for k in TransitionKind::ALL {
            assert_eq!(blend(k, &a, &b, w, h, 0.0), a, "{k:?} start");
            assert_eq!(blend(k, &a, &b, w, h, 1.0), b, "{k:?} end");
        }
    }

    #[test]
    fn midpoints_look_right() {
        let (w, h) = (20, 10);
        let (a, b) = (solid([200, 0, 0], w, h), solid([0, 0, 200], w, h));
        assert_eq!(
            at(&blend(TransitionKind::Fade, &a, &b, w, h, 0.5), w, 3, 3),
            [100, 0, 100]
        );
        // Through black/white: xfade's dip comes early, around 20 %.
        let mid = at(
            &blend(TransitionKind::FadeBlack, &a, &b, w, h, 0.2),
            w,
            3,
            3,
        );
        assert!(mid.iter().all(|&v| v < 20), "{mid:?}");
        let white = at(
            &blend(TransitionKind::FadeWhite, &a, &b, w, h, 0.2),
            w,
            3,
            3,
        );
        assert!(white.iter().all(|&v| v > 200), "{white:?}");
        // Wipe/slide: left still outgoing, right already incoming.
        for k in [TransitionKind::Wipe, TransitionKind::Slide] {
            let img = blend(k, &a, &b, w, h, 0.5);
            assert_eq!(at(&img, w, 1, 5), [200, 0, 0], "{k:?}");
            assert_eq!(at(&img, w, 18, 5), [0, 0, 200], "{k:?}");
        }
        // Circle: centre incoming, corner outgoing.
        let img = blend(TransitionKind::Circle, &a, &b, w, h, 0.5);
        assert_eq!(at(&img, w, 10, 5), [0, 0, 200]);
        assert_eq!(at(&img, w, 0, 0), [200, 0, 0]);
    }
}

#[cfg(test)]
mod e2e {
    use super::*;
    use crate::media::encoder;
    use crate::media::export::build_args;
    use crate::media::probe::probe;
    use crate::project::Project;
    use crate::util::command;
    use std::path::{Path, PathBuf};

    const W: usize = 320;
    const H: usize = 180;

    fn solid_clip(dir: &Path, name: &str, color: &str) -> PathBuf {
        let p = dir.join(name);
        assert!(
            command("ffmpeg")
                .args(["-y", "-loglevel", "error", "-f", "lavfi", "-i"])
                .arg(format!("color=c={color}:s={W}x{H}:r=30:d=2"))
                .args(["-pix_fmt", "yuv420p"])
                .arg(&p)
                .status()
                .unwrap()
                .success()
        );
        p
    }

    fn frame_at(video: &Path, t: f64) -> Vec<u8> {
        let out = command("ffmpeg")
            .args(["-loglevel", "error", "-ss", &t.to_string(), "-i"])
            .arg(video)
            .args(["-frames:v", "1", "-f", "rawvideo", "-pix_fmt", "rgba", "-"])
            .output()
            .unwrap();
        assert_eq!(out.stdout.len(), W * H * 4);
        out.stdout
    }

    /// For every kind, the exported frame mid-transition matches what the
    /// preview's [`blend`] draws: `cargo test -- --ignored preview_matches_export`.
    #[test]
    #[ignore]
    fn preview_matches_export() {
        let dir = std::env::temp_dir().join("editify_transitions");
        std::fs::create_dir_all(&dir).unwrap();
        let a = solid_clip(&dir, "red.mp4", "0xC83232");
        let b = solid_clip(&dir, "blue.mp4", "0x3246C8");
        let first = |p: &Path| frame_at(p, 0.5);
        let (fa, fb) = (first(&a), first(&b));
        let enc = encoder::detect().unwrap();
        for kind in TransitionKind::ALL.into_iter().skip(1) {
            let mut p = Project::default();
            p.add(a.clone(), probe(&a).unwrap());
            p.add(b.clone(), probe(&b).unwrap());
            p.clips[0].transition = Transition {
                kind,
                duration: 1.0,
            };
            let out = dir.join(format!("{kind:?}.mp4"));
            assert!(
                command("ffmpeg")
                    .args(build_args(&p, &out, enc))
                    .stdout(std::process::Stdio::null())
                    .status()
                    .unwrap()
                    .success()
            );
            let d = probe(&out).unwrap().duration;
            assert!((d - 4.0).abs() < 0.1, "{kind:?}: length {d}");
            // The transition runs 1.5..2.5 s; check before and after the cut.
            for t in [1.8, 2.2] {
                let got = frame_at(&out, t);
                let pp = p.transition_at(t).unwrap().2 as f32;
                let want = blend(kind, &fa, &fb, W, H, pp);
                let mut checked = 0;
                let mut worst = 0;
                for y in (6..H - 6).step_by(9) {
                    for x in (6..W - 6).step_by(9) {
                        // Only compare where the expected picture is flat, not right at an edge.
                        let px = |img: &[u8], x: usize, y: usize| {
                            let i = (y * W + x) * 4;
                            [img[i] as i32, img[i + 1] as i32, img[i + 2] as i32]
                        };
                        let e = px(&want, x, y);
                        let flat =
                            [(-5i32, 0i32), (5, 0), (0, -5), (0, 5)]
                                .iter()
                                .all(|(dx, dy)| {
                                    let n = px(
                                        &want,
                                        (x as i32 + dx) as usize,
                                        (y as i32 + dy) as usize,
                                    );
                                    (0..3).all(|k| (n[k] - e[k]).abs() <= 2)
                                });
                        if !flat {
                            continue;
                        }
                        let g = px(&got, x, y);
                        let diff = (0..3).map(|k| (g[k] - e[k]).abs()).max().unwrap();
                        worst = worst.max(diff);
                        checked += 1;
                    }
                }
                eprintln!("{kind:?} at {t}s: {checked} points, worst difference {worst}");
                assert!(checked > 100, "{kind:?}: too few flat points");
                assert!(worst <= 24, "{kind:?} at {t}s differs by {worst}");
            }
        }
    }
}
