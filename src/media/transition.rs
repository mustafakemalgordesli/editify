//! Transitions between clips.
//!
//! A transition is centred on the cut and doesn't change the timeline's
//! length: during the first half the outgoing clip keeps playing while the
//! incoming clip waits on its first frame; during the second half the
//! incoming clip plays while the outgoing one holds its last frame. The export
//! does this with ffmpeg's `tpad` + `xfade`; the preview blends the same two
//! pictures with [`blend`], a port of `xfade`'s formulas (libavfilter/
//! vf_xfade.c), so both look alike. An end-to-end test checks every kind.
//!
//! The camera-like kinds (whip, spin, quick zoom, shake, glitch) work
//! differently: the clips are joined with a straight cut (whip: a short
//! slide) and the joined picture is moved, blurred or torn around the cut, by
//! [`Transition::motion_filter`] in the export and [`blend`] in the preview.

use crate::i18n::l;
use crate::util::num;
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum TransitionKind {
    #[default]
    None,
    Fade,
    FadeBlack,
    FadeWhite,
    FadeGrays,
    Dissolve,
    Pixelize,
    ZoomIn,
    /// A hard edge sweeping across (direction applies).
    Wipe,
    /// Both pictures move (direction applies).
    Slide,
    /// A soft edge sweeping across (direction applies).
    Smooth,
    Circle,
    CircleClose,
    CircleCrop,
    RectCrop,
    Radial,
    CurtainH,
    CurtainV,
    /// A fast pan with motion blur (direction applies).
    Whip,
    Spin,
    QuickZoom,
    CameraShake,
    Glitch,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Direction {
    #[default]
    Left,
    Right,
    Up,
    Down,
}

impl Direction {
    pub const ALL: [Direction; 4] = [Self::Left, Self::Right, Self::Up, Self::Down];

    pub fn arrow(self) -> &'static str {
        match self {
            Self::Left => "←",
            Self::Right => "→",
            Self::Up => "↑",
            Self::Down => "↓",
        }
    }

    fn suffix(self) -> &'static str {
        match self {
            Self::Left => "left",
            Self::Right => "right",
            Self::Up => "up",
            Self::Down => "down",
        }
    }
}

impl TransitionKind {
    pub const ALL: [TransitionKind; 23] = [
        Self::None,
        Self::Fade,
        Self::FadeBlack,
        Self::FadeWhite,
        Self::FadeGrays,
        Self::Dissolve,
        Self::Pixelize,
        Self::ZoomIn,
        Self::Wipe,
        Self::Slide,
        Self::Smooth,
        Self::Circle,
        Self::CircleClose,
        Self::CircleCrop,
        Self::RectCrop,
        Self::Radial,
        Self::CurtainH,
        Self::CurtainV,
        Self::Whip,
        Self::Spin,
        Self::QuickZoom,
        Self::CameraShake,
        Self::Glitch,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::None => l("Yok (düz kesme)", "None (straight cut)"),
            Self::Fade => l("Çapraz geçiş", "Crossfade"),
            Self::FadeBlack => l("Siyahtan geçiş", "Fade through black"),
            Self::FadeWhite => l("Beyazdan geçiş", "Fade through white"),
            Self::FadeGrays => l("Griden geçiş", "Fade through grey"),
            Self::Dissolve => l("Çözülme", "Dissolve"),
            Self::Pixelize => l("Pikselleşme", "Pixelate"),
            Self::ZoomIn => l("Yakınlaşma", "Zoom in"),
            Self::Wipe => l("Silme", "Wipe"),
            Self::Slide => l("Kaydırma", "Slide"),
            Self::Smooth => l("Yumuşak silme", "Soft wipe"),
            Self::Circle => l("Daire açılış", "Circle open"),
            Self::CircleClose => l("Daire kapanış", "Circle close"),
            Self::CircleCrop => l("Daire maske", "Circle mask"),
            Self::RectCrop => l("Kutu maske", "Box mask"),
            Self::Radial => l("Saat yönünde", "Clock wipe"),
            Self::CurtainH => l("Perde (yatay)", "Curtain (horizontal)"),
            Self::CurtainV => l("Perde (dikey)", "Curtain (vertical)"),
            Self::Whip => l("Hızlı savurma", "Whip pan"),
            Self::Spin => l("Dönme", "Spin"),
            Self::QuickZoom => l("Hızlı zoom", "Quick zoom"),
            Self::CameraShake => l("Sarsıntı", "Camera shake"),
            Self::Glitch => l("Glitch (bozulma)", "Glitch"),
        }
    }

    /// Whether the transition can go left, right, up or down.
    pub fn has_direction(self) -> bool {
        matches!(self, Self::Wipe | Self::Slide | Self::Smooth | Self::Whip)
    }

    /// Not known to versions before 0.9.0.
    pub fn is_since_0_9(self) -> bool {
        matches!(
            self,
            Self::Whip | Self::Spin | Self::QuickZoom | Self::CameraShake | Self::Glitch
        )
    }

    /// How much of the transition's length the two clips overlap in.
    pub fn overlap(self) -> f64 {
        match self {
            Self::Whip => WHIP_PART,
            Self::Spin | Self::QuickZoom | Self::CameraShake | Self::Glitch => 0.0,
            _ => 1.0,
        }
    }

    /// Blur around the cut: `(from, to, radius)`, times as parts of the
    /// transition and the radius as a part of the frame's width.
    fn blur(self) -> &'static [(f64, f64, f64)] {
        match self {
            Self::Whip => &[(0.25, 0.35, 0.025), (0.35, 0.65, 0.07), (0.65, 0.75, 0.025)],
            Self::Spin | Self::QuickZoom => {
                &[(0.3, 0.4, 0.004), (0.4, 0.6, 0.012), (0.6, 0.7, 0.004)]
            }
            _ => &[],
        }
    }
}

/// A whip pan's slide takes this part of the transition, in its middle.
const WHIP_PART: f64 = 0.5;
/// Extra size of a quick zoom at the cut.
const ZOOM: f64 = 1.2;
/// Extra size of the shaking picture, which hides its edges.
const SHAKE_ZOOM: f64 = 0.14;
/// Jumps per transition of the shake and of the glitch.
const SHAKE_STEPS: f64 = 12.0;
const GLITCH_STEPS: f64 = 10.0;
/// Torn strips of the glitch: height as a part of the frame's, how they jump
/// up and down (`sin(step * a + b)`), and their colour split and sideways
/// jump as parts of the width.
const STRIPS: [(f64, f64, f64, f64, f64); 4] = [
    (0.16, 5.1, 0.0, 0.02, 0.12),
    (0.09, 3.7, 2.0, -0.03, 0.2),
    (0.12, 7.9, 4.0, 0.015, -0.15),
    (0.05, 2.3, 1.0, -0.04, 0.3),
];

pub const MIN_DURATION: f64 = 0.2;
pub const MAX_DURATION: f64 = 2.0;

/// The transition from a clip into the next one.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Transition {
    pub kind: TransitionKind,
    /// Full length in seconds, centred on the cut.
    pub duration: f64,
    /// For wipes and slides.
    pub direction: Direction,
}

impl Default for Transition {
    fn default() -> Self {
        Self {
            kind: TransitionKind::None,
            duration: 0.6,
            direction: Direction::Left,
        }
    }
}

impl Transition {
    pub fn is_none(&self) -> bool {
        self.kind == TransitionKind::None
    }

    /// The `xfade` transition name; `None` for a straight cut.
    pub fn xfade(&self) -> Option<String> {
        use TransitionKind::*;
        let fixed = match self.kind {
            TransitionKind::None | Fade => "fade",
            FadeBlack => "fadeblack",
            FadeWhite => "fadewhite",
            FadeGrays => "fadegrays",
            Dissolve => "dissolve",
            Pixelize => "pixelize",
            ZoomIn => "zoomin",
            Circle => "circleopen",
            CircleClose => "circleclose",
            CircleCrop => "circlecrop",
            RectCrop => "rectcrop",
            Radial => "radial",
            CurtainH => "horzopen",
            CurtainV => "vertopen",
            Wipe => return Some(format!("wipe{}", self.direction.suffix())),
            Slide | Whip => return Some(format!("slide{}", self.direction.suffix())),
            Spin | QuickZoom | CameraShake | Glitch => return Option::None,
            Smooth => return Some(format!("smooth{}", self.direction.suffix())),
        };
        Some(fixed.to_string())
    }

    /// What the export does to the joined picture for a camera-like kind that
    /// runs `start`..`start + len` on the timeline. `tag` keeps labels apart.
    pub fn motion_filter(
        &self,
        (start, len): (f64, f64),
        (w, h): (u32, u32),
        tag: &str,
    ) -> Option<String> {
        use TransitionKind as K;
        if !self.kind.is_since_0_9() {
            return None;
        }
        let (wf, hf) = (w as f64, h as f64);
        let even = |v: f64| ((v / 2.0).round() as i64 * 2).max(2);
        // Progress 0..1, and how close to the cut (0 at the ends, 1 there).
        let p = format!("clip((t-{})/{},0,1)", num(start), num(len));
        let near = format!("(1-abs(2*{p}-1))");
        let e = format!("pow({near},3)");
        let when = |from: f64, to: f64| {
            format!(
                "enable='gte(t,{})*lt(t,{})'",
                num(start + from * len),
                num(start + to * len)
            )
        };
        let zoomed = |z: &str, x: &str, y: &str| {
            format!(
                "scale=w='trunc({w}*{z}/2)*2':h='trunc({h}*{z}/2)*2':eval=frame,\
                 crop={w}:{h}:x='{x}':y='{y}'"
            )
        };
        let mut parts = Vec::new();
        match self.kind {
            K::Spin => {
                let a = format!("(if(lt({p},0.5),1,-1)*PI/2*{e})");
                parts.push(format!("rotate=a='{a}':{}", when(0.0, 1.0)));
                let m = num((wf / hf).max(hf / wf));
                let z = format!("(abs(cos({a}))+{m}*abs(sin({a}))+0.01*gt({e},0))");
                parts.push(zoomed(&z, "(iw-ow)/2", "(ih-oh)/2"));
            }
            K::QuickZoom => {
                let z = format!("(1+{ZOOM}*{e})");
                parts.push(zoomed(&z, "(iw-ow)/2", "(ih-oh)/2"));
            }
            K::CameraShake => {
                let k = format!("floor({p}*{SHAKE_STEPS})");
                parts.push(zoomed(
                    &format!("(1+{SHAKE_ZOOM}*{near})"),
                    &format!("(iw-ow)/2*(1+sin({k}*7.3+1))"),
                    &format!("(ih-oh)/2*(1+sin({k}*4.1+2))"),
                ));
            }
            K::Glitch => {
                let k = format!("floor({p}*{GLITCH_STEPS})");
                let on = when(0.0, 1.0);
                let n = STRIPS.len();
                let mut g = format!("split={}[{tag}m0]", n + 1);
                for i in 0..n {
                    g.push_str(&format!("[{tag}s{i}]"));
                }
                for (i, (sh, a, b, split, jump)) in STRIPS.iter().enumerate() {
                    let sh = even(sh * hf);
                    let y = format!("trunc((1+sin({k}*{a}+{b}))/2*{}/2)*2", h as i64 - sh);
                    let d = (split * wf).round() as i64;
                    g.push_str(&format!(
                        ";[{tag}s{i}]crop={w}:{sh}:x=0:y='{y}',rgbashift=rh={}:bh={d}[{tag}t{i}];\
                         [{tag}m{i}][{tag}t{i}]overlay=x='{}*sin({k}*{a}*2+{b})':y='{y}':{on}",
                        -d,
                        num(jump * wf)
                    ));
                    if i + 1 < n {
                        g.push_str(&format!("[{tag}m{}]", i + 1));
                    }
                }
                parts.push(g);
            }
            _ => {}
        }
        for &(from, to, r) in self.kind.blur() {
            let (x, y) = self.blur_size(r, w as usize);
            parts.push(format!("avgblur=sizeX={x}:sizeY={y}:{}", when(from, to)));
        }
        Some(parts.join(","))
    }

    /// Horizontal and vertical blur radius in pixels: along the movement for
    /// a whip pan, the same both ways otherwise.
    fn blur_size(&self, r: f64, w: usize) -> (usize, usize) {
        let r = ((r * w as f64).round() as usize).clamp(1, 1023);
        match (self.kind, self.direction) {
            (TransitionKind::Whip, Direction::Left | Direction::Right) => (r, 1),
            (TransitionKind::Whip, _) => (1, r),
            _ => (r, r),
        }
    }
}

/// The camera-like kinds, as [`Transition::motion_filter`] draws them.
fn moving(tr: Transition, a: &[u8], b: &[u8], w: usize, h: usize, p: f32) -> Vec<u8> {
    use TransitionKind as K;
    let p = p.clamp(0.0, 1.0) as f64;
    let (wf, hf) = (w as f64, h as f64);
    let src = if p < 0.5 { a } else { b };
    let near = 1.0 - (2.0 * p - 1.0).abs();
    let e = near.powi(3);
    let centre = (0.0, 0.0);
    let mut out = match tr.kind {
        K::Whip => {
            let slide = Transition {
                kind: K::Slide,
                ..tr
            };
            let q = (p - (1.0 - WHIP_PART) / 2.0) / WHIP_PART;
            blend(slide, a, b, w, h, q as f32)
        }
        K::Spin => {
            let angle = if p < 0.5 { 1.0 } else { -1.0 } * std::f64::consts::FRAC_PI_2 * e;
            let m = (wf / hf).max(hf / wf);
            let z = angle.cos().abs() + m * angle.sin().abs() + if e > 0.0 { 0.01 } else { 0.0 };
            sampled(src, w, h, angle, z, centre)
        }
        K::QuickZoom => sampled(src, w, h, 0.0, 1.0 + ZOOM * e, centre),
        K::CameraShake => {
            let k = (p * SHAKE_STEPS).floor();
            let off = ((k * 7.3 + 1.0).sin(), (k * 4.1 + 2.0).sin());
            sampled(src, w, h, 0.0, 1.0 + SHAKE_ZOOM * near, off)
        }
        _ => {
            let mut out = src.to_vec();
            let k = (p * GLITCH_STEPS).floor();
            for (sh, a, b, split, jump) in STRIPS {
                let sh = ((sh * hf).round() as usize).clamp(1, h);
                let y0 = ((1.0 + (k * a + b).sin()) / 2.0 * (h - sh) as f64) as usize;
                let x0 = (jump * wf * (k * a * 2.0 + b).sin()) as i64;
                let d = (split * wf).round() as i64;
                for y in y0..y0 + sh {
                    for x in 0..w as i64 {
                        let sx = x - x0;
                        if !(0..w as i64).contains(&sx) {
                            continue;
                        }
                        let from = |x: i64| (y * w + x.clamp(0, w as i64 - 1) as usize) * 4;
                        let i = (y * w + x as usize) * 4;
                        out[i] = src[from(sx + d)];
                        out[i + 1] = src[from(sx) + 1];
                        out[i + 2] = src[from(sx - d) + 2];
                    }
                }
            }
            out
        }
    };
    for &(from, to, r) in tr.kind.blur() {
        if (from..to).contains(&p) {
            let (x, y) = tr.blur_size(r, w);
            box_blur(&mut out, w, h, x, true);
            box_blur(&mut out, w, h, y, false);
        }
    }
    out
}

/// The picture turned clockwise by `angle` about its centre and enlarged
/// `zoom` times; `off` (-1..1) picks the part of the enlarged picture shown.
fn sampled(src: &[u8], w: usize, h: usize, angle: f64, zoom: f64, off: (f64, f64)) -> Vec<u8> {
    if angle == 0.0 && zoom == 1.0 {
        return src.to_vec();
    }
    let (wf, hf) = (w as f64, h as f64);
    let (sin, cos) = angle.sin_cos();
    let shift = (
        (zoom - 1.0) * wf / 2.0 * off.0,
        (zoom - 1.0) * hf / 2.0 * off.1,
    );
    let mut out = vec![255u8; w * h * 4];
    for (i, o) in out.as_chunks_mut::<4>().0.iter_mut().enumerate() {
        let dx = ((i % w) as f64 + 0.5 - wf / 2.0 + shift.0) / zoom;
        let dy = ((i / w) as f64 + 0.5 - hf / 2.0 + shift.1) / zoom;
        let x = (cos * dx + sin * dy + wf / 2.0 - 0.5).clamp(0.0, wf - 1.0);
        let y = (cos * dy - sin * dx + hf / 2.0 - 0.5).clamp(0.0, hf - 1.0);
        let (x0, y0) = (x as usize, y as usize);
        let (x1, y1) = ((x0 + 1).min(w - 1), (y0 + 1).min(h - 1));
        let (fx, fy) = ((x - x0 as f64) as f32, (y - y0 as f64) as f32);
        for (k, v) in o.iter_mut().take(3).enumerate() {
            let at = |x: usize, y: usize| src[(y * w + x) * 4 + k] as f32;
            let top = mix(at(x1, y0), at(x0, y0), fx);
            let bottom = mix(at(x1, y1), at(x0, y1), fx);
            *v = mix(bottom, top, fy).round() as u8;
        }
    }
    out
}

/// Averages each pixel with its `r` neighbours on both sides, along rows or
/// columns (like ffmpeg's `avgblur`).
fn box_blur(img: &mut [u8], w: usize, h: usize, r: usize, rows: bool) {
    let (lines, len, step) = if rows { (h, w, 4) } else { (w, h, w * 4) };
    let mut sums = vec![0u32; len + 1];
    for line in 0..lines {
        let first = if rows { line * w * 4 } else { line * 4 };
        for k in 0..3 {
            for i in 0..len {
                sums[i + 1] = sums[i] + img[first + i * step + k] as u32;
            }
            for i in 0..len {
                let (lo, hi) = (i.saturating_sub(r), (i + r + 1).min(len));
                img[first + i * step + k] = ((sums[hi] - sums[lo]) / (hi - lo) as u32) as u8;
            }
        }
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

/// xfade's per-pixel pseudo-random number (for dissolve).
fn frand(x: i32, y: i32) -> f32 {
    let r = (x as f32 * 12.9898 + y as f32 * 78.233).sin() * 43758.545;
    r - r.floor()
}

type Rgb = [f32; 3];

/// Blends two RGBA pictures of the same size. `p` runs 0 → 1 over the
/// transition (0 = all `a`, the outgoing clip).
pub fn blend(tr: Transition, a: &[u8], b: &[u8], w: usize, h: usize, p: f32) -> Vec<u8> {
    use TransitionKind as K;
    debug_assert_eq!(a.len(), w * h * 4);
    debug_assert_eq!(b.len(), w * h * 4);
    if tr.kind.is_since_0_9() {
        return moving(tr, a, b, w, h, p);
    }
    // xfade's own progress runs 1 → 0.
    let q = 1.0 - p.clamp(0.0, 1.0);
    let (wi, hi) = (w as i32, h as i32);
    let (wf, hf) = (w as f32, h as f32);
    let px = |buf: &[u8], x: usize, y: usize| -> Rgb {
        let i = (y * w + x) * 4;
        [buf[i] as f32, buf[i + 1] as f32, buf[i + 2] as f32]
    };
    // `m` of a, the rest of b.
    let mixed = |x: usize, y: usize, m: f32| -> Rgb {
        let (ca, cb) = (px(a, x, y), px(b, x, y));
        [0, 1, 2].map(|k| mix(ca[k], cb[k], m))
    };
    let black = [0.0f32; 3];
    let half_diag = ((wi / 2) as f32).hypot((hi / 2) as f32);
    let mut out = vec![0u8; w * h * 4];
    for y in 0..h {
        for x in 0..w {
            let (xi, yi) = (x as i32, y as i32);
            let (cx, cy) = ((xi - wi / 2) as f32, (yi - hi / 2) as f32);
            let c: Rgb = match tr.kind {
                K::None | K::Fade => mixed(x, y, q),
                K::FadeBlack | K::FadeWhite | K::FadeGrays => {
                    let (ca, cb) = (px(a, x, y), px(b, x, y));
                    let (bg0, bg1) = match tr.kind {
                        K::FadeBlack => ([0.0; 3], [0.0; 3]),
                        K::FadeWhite => ([255.0; 3], [255.0; 3]),
                        _ => {
                            // Grey of each picture (its luma, neutral colour).
                            let luma = |c: Rgb| 0.2126 * c[0] + 0.7152 * c[1] + 0.0722 * c[2];
                            ([luma(ca); 3], [luma(cb); 3])
                        }
                    };
                    let (s0, s1) = (smoothstep(0.8, 1.0, q), smoothstep(0.2, 1.0, q));
                    [0, 1, 2].map(|k| mix(mix(ca[k], bg0[k], s0), mix(bg1[k], cb[k], s1), q))
                }
                K::Dissolve => {
                    let smooth = frand(xi, yi) * 2.0 + q * 2.0 - 1.5;
                    if smooth >= 0.5 {
                        px(a, x, y)
                    } else {
                        px(b, x, y)
                    }
                }
                K::Pixelize => {
                    let d = q.min(1.0 - q);
                    let dist = (d * 50.0).ceil() / 50.0;
                    let sq = 2.0 * dist * (w.min(h) as f32) / 20.0;
                    let (sx, sy) = if dist > 0.0 {
                        (
                            (((x as f32 / sq).floor() + 0.5) * sq).min(wf - 1.0) as usize,
                            (((y as f32 / sq).floor() + 0.5) * sq).min(hf - 1.0) as usize,
                        )
                    } else {
                        (x, y)
                    };
                    mixed(sx, sy, q)
                }
                K::ZoomIn => {
                    let zf = smoothstep(0.5, 1.0, q);
                    let u = 0.5 + (x as f32 / wf - 0.5) * zf;
                    let v = 0.5 + (y as f32 / hf - 0.5) * zf;
                    let iu = ((u * (wf - 1.0)).ceil() as usize).min(w - 1);
                    let iv = ((v * (hf - 1.0)).ceil() as usize).min(h - 1);
                    let (za, cb) = (px(a, iu, iv), px(b, x, y));
                    let s = smoothstep(0.0, 0.5, q);
                    [0, 1, 2].map(|k| mix(za[k], cb[k], s))
                }
                K::Wipe => {
                    let to_b = match tr.direction {
                        // Left of the edge: outgoing; the edge moves left.
                        Direction::Left => xi >= (wf * q) as i32,
                        Direction::Right => xi < (wf * (1.0 - q)) as i32,
                        Direction::Up => yi >= (hf * q) as i32,
                        Direction::Down => yi < (hf * (1.0 - q)) as i32,
                    };
                    if to_b { px(b, x, y) } else { px(a, x, y) }
                }
                K::Slide => {
                    let horizontal = matches!(tr.direction, Direction::Left | Direction::Right);
                    let (len, pos) = if horizontal { (wi, xi) } else { (hi, yi) };
                    let len_f = len as f32;
                    let z = match tr.direction {
                        Direction::Left | Direction::Up => -(q * len_f) as i32,
                        Direction::Right | Direction::Down => (q * len_f) as i32,
                    };
                    let zp = z + pos;
                    let zz = zp.rem_euclid(len) as usize;
                    let src = if (0..len).contains(&zp) { b } else { a };
                    if horizontal {
                        px(src, zz, y)
                    } else {
                        px(src, x, zz)
                    }
                }
                K::Smooth => {
                    let smooth = match tr.direction {
                        Direction::Left => 1.0 + x as f32 / wf,
                        Direction::Right => 1.0 + (wf - 1.0 - x as f32) / wf,
                        Direction::Up => 1.0 + y as f32 / hf,
                        Direction::Down => 1.0 + (hf - 1.0 - y as f32) / hf,
                    } - q * 2.0;
                    mixed(x, y, 1.0 - smoothstep(0.0, 1.0, smooth))
                }
                K::Circle => {
                    let smooth = cx.hypot(cy) / half_diag + (q - 0.5) * 3.0;
                    mixed(x, y, smoothstep(0.0, 1.0, smooth))
                }
                K::CircleClose => {
                    let smooth = cx.hypot(cy) / half_diag + (1.0 - q - 0.5) * 3.0;
                    mixed(x, y, 1.0 - smoothstep(0.0, 1.0, smooth))
                }
                K::CircleCrop => {
                    let z = (2.0 * (q - 0.5).abs()).powi(3) * half_diag;
                    let val = if q < 0.5 { px(b, x, y) } else { px(a, x, y) };
                    if z < cx.hypot(cy) { black } else { val }
                }
                K::RectCrop => {
                    let zh = ((q - 0.5).abs() * hf) as i32;
                    let zw = ((q - 0.5).abs() * wf) as i32;
                    let inside = (xi - wi / 2).abs() < zw && (yi - hi / 2).abs() < zh;
                    let val = if q < 0.5 { px(b, x, y) } else { px(a, x, y) };
                    if inside { val } else { black }
                }
                K::Radial => {
                    let smooth = cx.atan2(cy) - (q - 0.5) * (std::f32::consts::PI * 2.5);
                    mixed(x, y, 1.0 - smoothstep(0.0, 1.0, smooth))
                }
                K::CurtainH => {
                    let h2 = hf / 2.0;
                    let smooth = 2.0 - ((y as f32 - h2) / h2).abs() - q * 2.0;
                    mixed(x, y, 1.0 - smoothstep(0.0, 1.0, smooth))
                }
                K::CurtainV => {
                    let w2 = wf / 2.0;
                    let smooth = 2.0 - ((x as f32 - w2) / w2).abs() - q * 2.0;
                    mixed(x, y, 1.0 - smoothstep(0.0, 1.0, smooth))
                }
                K::Whip | K::Spin | K::QuickZoom | K::CameraShake | K::Glitch => {
                    unreachable!("drawn by `moving`")
                }
            };
            let i = (y * w + x) * 4;
            for k in 0..3 {
                out[i + k] = c[k].round().clamp(0.0, 255.0) as u8;
            }
            out[i + 3] = 255;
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

    /// Every kind made with `xfade` alone.
    pub(super) fn xfades() -> Vec<Transition> {
        all()
            .into_iter()
            .filter(|t| !t.kind.is_since_0_9())
            .collect()
    }

    /// Every kind and direction to test.
    pub(super) fn all() -> Vec<Transition> {
        let mut v = Vec::new();
        for kind in TransitionKind::ALL.into_iter().skip(1) {
            let dirs: &[Direction] = if kind.has_direction() {
                &Direction::ALL
            } else {
                &[Direction::Left]
            };
            for &direction in dirs {
                v.push(Transition {
                    kind,
                    direction,
                    duration: 1.0,
                });
            }
        }
        v
    }

    #[test]
    fn every_kind_starts_on_a_and_ends_on_b() {
        let (w, h) = (40, 20);
        let (a, b) = (solid([200, 0, 0], w, h), solid([0, 0, 200], w, h));
        for t in all() {
            // xfade leaves a one-pixel frame on a few masks; the rest must match.
            let same = |img: &[u8], want: &[u8]| {
                img.chunks(4)
                    .zip(want.chunks(4))
                    .filter(|(x, y)| x == y)
                    .count()
            };
            let (s, e) = (blend(t, &a, &b, w, h, 0.0), blend(t, &a, &b, w, h, 1.0));
            assert!(same(&s, &a) * 100 >= w * h * 85, "{t:?} start");
            assert!(same(&e, &b) * 100 >= w * h * 85, "{t:?} end");
        }
    }

    #[test]
    fn every_kind_has_an_xfade_name() {
        let names: Vec<String> = xfades().iter().map(|t| t.xfade().unwrap()).collect();
        assert!(
            names.contains(&"wipeleft".to_string()) && names.contains(&"slidedown".to_string())
        );
        assert!(names.contains(&"smoothup".to_string()) && names.contains(&"horzopen".to_string()));
        // All distinct: no two settings export the same way.
        let mut d = names.clone();
        d.sort();
        d.dedup();
        assert_eq!(d.len(), names.len());
    }

    #[test]
    fn camera_kinds_have_a_filter_and_the_rest_dont() {
        for t in all() {
            let f = t.motion_filter((4.0, 1.0), (1920, 1080), "k0");
            assert_eq!(f.is_some(), t.kind.is_since_0_9(), "{t:?}");
            if t.kind.overlap() == 0.0 {
                assert!(t.xfade().is_none());
            }
        }
        let whip = |direction| {
            Transition {
                kind: TransitionKind::Whip,
                direction,
                duration: 1.0,
            }
            .motion_filter((4.0, 1.0), (1000, 500), "k0")
            .unwrap()
        };
        assert!(
            whip(Direction::Left)
                .contains("avgblur=sizeX=70:sizeY=1:enable='gte(t,4.35)*lt(t,4.65)'")
        );
        assert!(whip(Direction::Up).contains("avgblur=sizeX=1:sizeY=70:"));
    }

    #[test]
    fn midpoints_look_right() {
        let (w, h) = (20, 10);
        let (a, b) = (solid([200, 0, 0], w, h), solid([0, 0, 200], w, h));
        let t = |kind, direction| Transition {
            kind,
            direction,
            duration: 1.0,
        };
        use Direction::*;
        use TransitionKind as K;
        assert_eq!(
            at(&blend(t(K::Fade, Left), &a, &b, w, h, 0.5), w, 3, 3),
            [100, 0, 100]
        );
        // Through black/white: xfade's dip comes early, around 20 %.
        let mid = at(&blend(t(K::FadeBlack, Left), &a, &b, w, h, 0.2), w, 3, 3);
        assert!(mid.iter().all(|&v| v < 20), "{mid:?}");
        let white = at(&blend(t(K::FadeWhite, Left), &a, &b, w, h, 0.2), w, 3, 3);
        assert!(white.iter().all(|&v| v > 200), "{white:?}");
        // Halfway: which side already shows the incoming picture.
        for (kind, dir, (ax, ay), (bx, by)) in [
            (K::Wipe, Left, (1, 5), (18, 5)),
            (K::Wipe, Right, (18, 5), (1, 5)),
            (K::Wipe, Up, (10, 1), (10, 8)),
            (K::Wipe, Down, (10, 8), (10, 1)),
            (K::Slide, Left, (1, 5), (18, 5)),
            (K::Slide, Right, (18, 5), (1, 5)),
            (K::Slide, Up, (10, 1), (10, 8)),
            (K::Slide, Down, (10, 8), (10, 1)),
        ] {
            let img = blend(t(kind, dir), &a, &b, w, h, 0.5);
            assert_eq!(
                at(&img, w, ax, ay),
                [200, 0, 0],
                "{kind:?} {dir:?} outgoing side"
            );
            assert_eq!(
                at(&img, w, bx, by),
                [0, 0, 200],
                "{kind:?} {dir:?} incoming side"
            );
        }
        // Circle open: centre incoming, corner outgoing; close is the reverse.
        let img = blend(t(K::Circle, Left), &a, &b, w, h, 0.5);
        assert_eq!(at(&img, w, 10, 5), [0, 0, 200]);
        assert_eq!(at(&img, w, 0, 0), [200, 0, 0]);
        let img = blend(t(K::CircleClose, Left), &a, &b, w, h, 0.5);
        assert_eq!(at(&img, w, 10, 5), [200, 0, 0]);
        assert_eq!(at(&img, w, 0, 0), [0, 0, 200]);
        // Masks go through black in the middle.
        for k in [K::CircleCrop, K::RectCrop] {
            assert_eq!(
                at(&blend(t(k, Left), &a, &b, w, h, 0.5), w, 14, 7),
                [0, 0, 0],
                "{k:?}"
            );
        }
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
        for tr in super::tests::xfades() {
            let (kind, xfade) = (tr.kind, tr.xfade().unwrap());
            let mut p = Project::default();
            p.add(a.clone(), probe(&a).unwrap());
            p.add(b.clone(), probe(&b).unwrap());
            p.clips[0].transition = tr;
            let out = dir.join(format!("{xfade}.mp4"));
            assert!(
                command("ffmpeg")
                    .args(build_args(&p, &out, enc))
                    .stdout(std::process::Stdio::null())
                    .status()
                    .unwrap()
                    .success()
            );
            let d = probe(&out).unwrap().duration;
            assert!((d - 4.0).abs() < 0.1, "{xfade}: length {d}");
            // The transition runs 1.5..2.5 s; check before and after the cut.
            for t in [1.8, 2.2] {
                let got = frame_at(&out, t);
                let pp = p.transition_at(t).unwrap().2 as f32;
                let want = blend(tr, &fa, &fb, W, H, pp);
                let name = &xfade;
                if kind == TransitionKind::Dissolve {
                    // Per-pixel noise: compare how much of each picture shows.
                    let mean = |img: &[u8], bpp: usize| {
                        let n = (img.len() / bpp) as f64;
                        [0, 1, 2].map(|k| {
                            img.iter()
                                .skip(k)
                                .step_by(bpp)
                                .map(|&v| v as f64)
                                .sum::<f64>()
                                / n
                        })
                    };
                    let rgb: Vec<u8> = got
                        .chunks(4)
                        .flat_map(|p| [p[0], p[1], p[2], 255])
                        .collect();
                    // Dissolve is per-pixel red/blue noise here; H.264's 4:2:0
                    // colour subsampling averages it in YUV, which shifts green,
                    // so compare red and blue (which carry the mix). Allow ±3
                    // frames: xfade runs up to ~2 frames behind nominal progress.
                    let g = mean(&rgb, 4);
                    let step = 1.0 / 30.0 / tr.duration as f32;
                    let diff = (-3..=3)
                        .map(|k| pp + k as f32 * step)
                        .map(|q| {
                            let e = mean(&blend(tr, &fa, &fb, W, H, q.clamp(0.0, 1.0)), 4);
                            [0, 2]
                                .iter()
                                .map(|&k| (g[k] - e[k]).abs())
                                .fold(0.0, f64::max)
                        })
                        .fold(f64::MAX, f64::min);
                    eprintln!("{name} at {t}s: mean colour differs by {diff:.1}");
                    assert!(diff <= 10.0, "{name} at {t}s: {diff:.1}");
                    continue;
                }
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
                eprintln!("{name} at {t}s: {checked} points, worst difference {worst}");
                assert!(checked > 60, "{name}: too few flat points");
                // OpenH264 (Linux) is softer near edges: radial's sweeping
                // edge measured 27 there, VideoToolbox and Media Foundation ≤ 24.
                let limit = if enc == encoder::VideoEncoder::OpenH264 {
                    32
                } else {
                    24
                };
                assert!(worst <= limit, "{name} at {t}s differs by {worst}");
            }
        }
    }

    /// The same for the camera-like kinds, on a detailed picture and for
    /// every frame, in a wide and a tall video:
    /// `cargo test -- --ignored camera_transitions`.
    #[test]
    #[ignore]
    fn camera_transitions_match_export() {
        let dir = std::env::temp_dir().join("editify_camera_transitions");
        std::fs::create_dir_all(&dir).unwrap();
        let enc = encoder::detect().unwrap();
        let mut failed = false;
        for (w, h) in [(480usize, 270usize), (270, 480)] {
            let still = |name: &str, extra: &str| {
                let p = dir.join(format!("{name}{w}.mp4"));
                let made = command("ffmpeg")
                    .args(["-y", "-loglevel", "error", "-f", "lavfi", "-i"])
                    .arg(format!(
                        "testsrc=s={w}x{h}:r=30:d=0.03,{extra}loop=loop=59:size=1,setpts=N/30/TB"
                    ))
                    .args(["-r", "30", "-pix_fmt", "yuv420p"])
                    .arg(&p)
                    .status()
                    .unwrap();
                assert!(made.success());
                p
            };
            let (a, b) = (still("a", ""), still("b", "negate,hflip,"));
            let frames = |video: &Path| {
                let o = command("ffmpeg")
                    .args(["-loglevel", "error", "-i"])
                    .arg(video)
                    .args(["-f", "rawvideo", "-pix_fmt", "rgba", "-"])
                    .output()
                    .unwrap();
                o.stdout
                    .chunks(w * h * 4)
                    .map(<[u8]>::to_vec)
                    .collect::<Vec<_>>()
            };
            let (fa, fb) = (frames(&a).swap_remove(9), frames(&b).swap_remove(9));
            let diff = |x: &[u8], y: &[u8]| {
                let sum: u64 = x.iter().zip(y).map(|(a, b)| a.abs_diff(*b) as u64).sum();
                sum as f64 / (w * h * 3) as f64
            };
            for tr in super::tests::all() {
                if !tr.kind.is_since_0_9() {
                    continue;
                }
                let mut p = Project::default();
                p.add(a.clone(), probe(&a).unwrap());
                p.add(b.clone(), probe(&b).unwrap());
                p.clips[0].transition = tr;
                let name = format!("{:?}{:?}{w}", tr.kind, tr.direction);
                let out = dir.join(format!("{name}.mp4"));
                let args = build_args(&p, &out, enc);
                assert!(
                    command("ffmpeg")
                        .args(args)
                        .stdout(std::process::Stdio::null())
                        .status()
                        .unwrap()
                        .success(),
                    "{name}"
                );
                let got = frames(&out);
                assert!(
                    (119..=121).contains(&got.len()),
                    "{name}: {} frames",
                    got.len()
                );
                let shown = |t: f64| match p.transition_at(t) {
                    Some((_, tr, pp, _)) => blend(tr, &fa, &fb, w, h, pp as f32),
                    None if t < 2.0 => fa.clone(),
                    None => fb.clone(),
                };
                // The preview every half frame, from one frame before the first.
                let shown: Vec<Vec<u8>> =
                    (78..=162).map(|k| shown(k as f64 / 60.0 + 1e-6)).collect();
                let mut worst: (f64, usize) = (0.0, 0);
                let mut moved = 0.0f64;
                let mut line = String::new();
                for (n, got) in got.iter().enumerate().take(80).skip(40) {
                    // Up to a frame early or late is fine; xfade starts on
                    // whole frames, so a whip pan can be half a frame off.
                    let d = shown[2 * n - 80..=2 * n - 76]
                        .iter()
                        .map(|want| diff(got, want))
                        .fold(f64::MAX, f64::min);
                    line += &format!(" {d:.0}");
                    if d > worst.0 {
                        worst = (d, n);
                    }
                    moved = moved.max(diff(got, if n < 60 { &fa } else { &fb }));
                }
                eprintln!(
                    "{name}: worst {:.1} (frame {}), moves the picture by {moved:.1}",
                    worst.0, worst.1
                );
                eprintln!("{line}");
                failed |= worst.0 >= 15.0 || moved <= 20.0;
            }
        }
        assert!(!failed, "see the differences above");
    }
}
