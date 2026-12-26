//! A bar along the top or bottom edge that fills up as the video plays,
//! as short videos use to keep people watching to the end.

use serde::{Deserialize, Serialize};

use crate::subtitles::style::Rgba;
use crate::util::num;

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ProgressBar {
    pub on: bool,
    /// At the top edge instead of the bottom one.
    pub top: bool,
    /// Its height as a fraction of the frame height.
    pub height: f32,
    pub color: Rgba,
    /// The part not reached yet (transparent = nothing).
    pub track: Rgba,
}

impl Default for ProgressBar {
    fn default() -> Self {
        Self {
            on: false,
            top: false,
            height: 0.01,
            color: [255, 59, 48, 255],
            track: [255, 255, 255, 70],
        }
    }
}

impl ProgressBar {
    pub const MIN_HEIGHT: f32 = 0.004;
    pub const MAX_HEIGHT: f32 = 0.05;

    pub fn is_off(&self) -> bool {
        !self.on
    }

    /// A damaged value from a file falls back to something visible.
    pub fn sanitize(&mut self) {
        self.height = if self.height.is_finite() {
            self.height.clamp(Self::MIN_HEIGHT, Self::MAX_HEIGHT)
        } else {
            Self::default().height
        };
    }

    /// Its top and height in pixels in a frame `h` high (even, so its edge
    /// stays sharp in the video's halved colour planes).
    pub fn band(&self, h: u32) -> (u32, u32) {
        let high = ((self.height * h as f32 / 2.0).round() as u32 * 2).max(2);
        (if self.top { 0 } else { h.saturating_sub(high) }, high)
    }

    /// The filters that draw it over `[base]` into `[out]`, for a `w`x`h`
    /// video of `total` seconds.
    pub fn filter(
        &self,
        base: &str,
        out: &str,
        (w, h, fps): (u32, u32, f64),
        total: f64,
    ) -> String {
        let (y, high) = self.band(h);
        let hex = |c: Rgba| {
            format!(
                "0x{:02x}{:02x}{:02x}@{}",
                c[0],
                c[1],
                c[2],
                num(c[3] as f64 / 255.0)
            )
        };
        let (total, fps) = (num(total.max(0.01)), num(fps));
        format!(
            "color=c={}:s={w}x{high}:r={fps}:d={total},format=rgba[pbar];\
             [{base}]drawbox=x=0:y={y}:w=iw:h={high}:color={}:t=fill[pbase];\
             [pbase][pbar]overlay=x='-w+w*min(1,t/{total})':y={y}:eof_action=repeat:format=auto[{out}]",
            hex(self.color),
            hex(self.track),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sits_on_the_edge_and_survives_bad_values() {
        let mut b = ProgressBar::default();
        assert_eq!(b.band(1920), (1900, 20));
        b.top = true;
        assert_eq!(b.band(1920), (0, 20));
        b.height = f32::NAN;
        b.sanitize();
        assert_eq!(b.height, 0.01);
        b.height = 9.0;
        b.sanitize();
        assert_eq!(b.height, ProgressBar::MAX_HEIGHT);
        assert_eq!(b.band(20).1, 2);
    }

    /// The bar and a turned sticker, exported and measured.
    #[test]
    #[ignore]
    fn bar_and_sticker_in_the_export() {
        use crate::media::{encoder, export::build_args, probe::probe};
        use crate::titles::{Animation, Title};
        use crate::util::command;
        let dir = std::env::temp_dir().join("editify_progress");
        std::fs::create_dir_all(&dir).unwrap();
        let video = dir.join("dark.mp4");
        let made = command("ffmpeg")
            .args(["-y", "-loglevel", "error", "-f", "lavfi", "-i"])
            .args([
                "color=c=0x202020:s=1000x500:r=30:d=2",
                "-pix_fmt",
                "yuv420p",
            ])
            .arg(&video)
            .status()
            .unwrap();
        assert!(made.success());
        let mut p = crate::project::Project::default();
        p.add(video.clone(), probe(&video).unwrap());
        p.progress = ProgressBar {
            on: true,
            height: 0.04,
            color: [255, 255, 255, 255],
            track: [0, 0, 0, 0],
            ..Default::default()
        };
        p.add_title(Title {
            pos: (0.5, 0.4),
            size: 0.2,
            turn: 90.0,
            color: [255, 255, 255, 255],
            outline: [0; 4],
            animation: Animation::None,
            ..Title::sticker(crate::stickers::Sticker::Arrow, false)
        });
        p.titles[0].end = 1.0;
        let out = dir.join("bar.mp4");
        let done = command("ffmpeg")
            .args(build_args(&p, &out, encoder::detect().unwrap()))
            .stdout(std::process::Stdio::null())
            .status()
            .unwrap();
        assert!(done.success());
        let made = probe(&out).unwrap();
        assert!((made.duration - 2.0).abs() < 0.05, "{}", made.duration);
        let raw = command("ffmpeg")
            .args(["-loglevel", "error", "-i"])
            .arg(&out)
            .args(["-f", "rawvideo", "-pix_fmt", "gray", "-"])
            .output()
            .unwrap()
            .stdout;
        let frames: Vec<&[u8]> = raw.chunks(1000 * 500).collect();
        assert_eq!(frames.len(), 60);
        for n in [0, 15, 30, 45, 59] {
            let wide = frames[n][490 * 1000..491 * 1000]
                .iter()
                .filter(|v| **v > 130)
                .count();
            let want = 1000.0 * n as f64 / 60.0;
            eprintln!("frame {n}: bar {wide} px, expected {want:.0}");
            assert!((wide as f64 - want).abs() < 5.0);
            assert!(frames[n][478 * 1000 + 5] < 60, "only as high as set");
        }
        // The arrow points down: a shaft above, the wide head below.
        let row = |f: &[u8], y: usize| {
            f[y * 1000..(y + 1) * 1000]
                .iter()
                .filter(|v| **v > 200)
                .count()
        };
        let (shaft, head) = (row(frames[5], 150), row(frames[5], 218));
        eprintln!("arrow: shaft {shaft} px, head {head} px");
        assert!((40..60).contains(&shaft) && head > 90);
        assert_eq!(row(frames[40], 150), 0, "gone after its end");
    }
}
