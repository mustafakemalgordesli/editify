//! Opening and closing of the whole video: the picture comes up from a
//! colour (black or white) at the start and goes down to it at the end,
//! and the sound rises and falls with it.

use serde::{Deserialize, Serialize};

use crate::i18n::l;
use crate::util::num;

/// Longest opening or closing, seconds.
pub const MAX_EDGE: f64 = 10.0;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum EdgeColor {
    #[default]
    None,
    Black,
    White,
}

impl EdgeColor {
    pub const ALL: [EdgeColor; 3] = [Self::None, Self::Black, Self::White];

    pub fn label(self, opening: bool) -> &'static str {
        match (self, opening) {
            (Self::None, _) => l("Yok", "None"),
            (Self::Black, true) => l("Siyahtan aç", "From black"),
            (Self::Black, false) => l("Siyaha kapat", "To black"),
            (Self::White, true) => l("Beyazdan aç", "From white"),
            (Self::White, false) => l("Beyaza kapat", "To white"),
        }
    }

    fn ffmpeg(self) -> &'static str {
        match self {
            Self::White => "white",
            _ => "black",
        }
    }

    pub fn rgb(self) -> [u8; 3] {
        match self {
            Self::White => [255, 255, 255],
            _ => [0, 0, 0],
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct EdgeFade {
    pub color: EdgeColor,
    /// Seconds.
    pub duration: f64,
}

impl Default for EdgeFade {
    fn default() -> Self {
        Self {
            color: EdgeColor::None,
            duration: 1.0,
        }
    }
}

impl EdgeFade {
    pub fn is_on(&self) -> bool {
        self.color != EdgeColor::None && self.duration > 0.005
    }

    /// A damaged value from a file falls back to something playable.
    pub fn sanitize(&mut self) {
        self.duration = if self.duration.is_finite() {
            self.duration.clamp(0.0, MAX_EDGE)
        } else {
            1.0
        };
    }
}

/// The opening and closing of a timeline `total` seconds long, as played:
/// each at most half the timeline, 0 when off.
pub fn lengths(opening: &EdgeFade, closing: &EdgeFade, total: f64) -> (f64, f64) {
    let half = (total / 2.0).max(0.0);
    let len = |f: &EdgeFade| {
        if f.is_on() { f.duration.min(half) } else { 0.0 }
    };
    (len(opening), len(closing))
}

/// How much of the colour covers the picture at timeline time `t` (0..1).
pub fn cover_at(
    opening: &EdgeFade,
    closing: &EdgeFade,
    total: f64,
    t: f64,
) -> Option<(EdgeColor, f32)> {
    let (a, b) = lengths(opening, closing, total);
    if a > 0.0 && t < a {
        return Some((opening.color, (1.0 - t / a).clamp(0.0, 1.0) as f32));
    }
    if b > 0.0 && t > total - b {
        return Some((
            closing.color,
            ((t - (total - b)) / b).clamp(0.0, 1.0) as f32,
        ));
    }
    None
}

/// Lays `color` over RGBA bytes (opaque) by `amount` (0..1), for the preview.
pub fn cover_pixels(rgba: &mut [u8], color: EdgeColor, amount: f32) {
    if amount <= 0.0 {
        return;
    }
    let c = color.rgb();
    let k = (amount.clamp(0.0, 1.0) * 256.0) as u32;
    for p in rgba.as_chunks_mut::<4>().0 {
        for ch in 0..3 {
            let v = p[ch] as u32;
            p[ch] = ((v * (256 - k) + c[ch] as u32 * k) >> 8) as u8;
        }
    }
}

/// ffmpeg video filters for the whole timeline (empty without fades).
pub fn video_filters(opening: &EdgeFade, closing: &EdgeFade, total: f64) -> String {
    let (a, b) = lengths(opening, closing, total);
    let mut f = Vec::new();
    if a > 0.0 {
        f.push(format!(
            "fade=t=in:st=0:d={}:color={}",
            num(a),
            opening.color.ffmpeg()
        ));
    }
    if b > 0.0 {
        f.push(format!(
            "fade=t=out:st={}:d={}:color={}",
            num(total - b),
            num(b),
            closing.color.ffmpeg()
        ));
    }
    f.join(",")
}

/// ffmpeg audio filters for a stream from timeline time `t0` to the end
/// (empty without fades). Starting inside the opening, the rest of it is
/// played as a shorter fade.
pub fn audio_filters(opening: &EdgeFade, closing: &EdgeFade, total: f64, t0: f64) -> String {
    let (a, b) = lengths(opening, closing, total);
    let left = total - t0;
    let mut f = Vec::new();
    if a > 0.0 && t0 < a {
        f.push(format!("afade=t=in:st=0:d={}", num(a - t0)));
    }
    if b > 0.0 && left > 0.0 {
        let st = (left - b).max(0.0);
        f.push(format!("afade=t=out:st={}:d={}", num(st), num(left - st)));
    }
    f.join(",")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fade(color: EdgeColor, duration: f64) -> EdgeFade {
        EdgeFade { color, duration }
    }

    #[test]
    fn off_by_default_and_without_filters() {
        let off = EdgeFade::default();
        assert!(!off.is_on());
        assert_eq!(video_filters(&off, &off, 10.0), "");
        assert_eq!(audio_filters(&off, &off, 10.0, 0.0), "");
        assert_eq!(cover_at(&off, &off, 10.0, 0.0), None);
    }

    #[test]
    fn filters_cover_both_ends() {
        let (o, c) = (fade(EdgeColor::Black, 1.0), fade(EdgeColor::White, 2.0));
        assert_eq!(
            video_filters(&o, &c, 10.0),
            "fade=t=in:st=0:d=1:color=black,fade=t=out:st=8:d=2:color=white"
        );
        assert_eq!(
            audio_filters(&o, &c, 10.0, 0.0),
            "afade=t=in:st=0:d=1,afade=t=out:st=8:d=2"
        );
        // From 9 s on: past the opening, inside the closing.
        assert_eq!(audio_filters(&o, &c, 10.0, 9.0), "afade=t=out:st=0:d=1");
    }

    #[test]
    fn cover_follows_the_playhead() {
        let (o, c) = (fade(EdgeColor::Black, 2.0), fade(EdgeColor::White, 2.0));
        assert_eq!(cover_at(&o, &c, 10.0, 0.0), Some((EdgeColor::Black, 1.0)));
        assert_eq!(cover_at(&o, &c, 10.0, 1.0), Some((EdgeColor::Black, 0.5)));
        assert_eq!(cover_at(&o, &c, 10.0, 5.0), None);
        assert_eq!(cover_at(&o, &c, 10.0, 9.0), Some((EdgeColor::White, 0.5)));
        let mut px = [200, 100, 0, 255];
        cover_pixels(&mut px, EdgeColor::Black, 1.0);
        assert_eq!(px, [0, 0, 0, 255]);
        let mut px = [0, 0, 0, 255];
        cover_pixels(&mut px, EdgeColor::White, 0.5);
        assert_eq!(px, [127, 127, 127, 255]);
    }

    #[test]
    fn a_short_timeline_splits_the_fades() {
        let (o, c) = (fade(EdgeColor::Black, 5.0), fade(EdgeColor::Black, 5.0));
        assert_eq!(lengths(&o, &c, 4.0), (2.0, 2.0));
    }
}
