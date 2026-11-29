//! Text overlays ("titles"): free text placed anywhere on the video for a
//! stretch of the timeline, with a simple in/out animation.
//!
//! A title is drawn once into a transparent image by the caption renderer.
//! The animation (fade, grow, slide) is then applied on top of that image:
//! by egui in the preview and by ffmpeg expressions in the export, both from
//! the formulas in [`Title::look_at`] / [`Title::overlay_filter`].

use std::path::PathBuf;

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::i18n::l;
use crate::subtitles::render::{Band, Colors, ascent, compose, over, text_width};
use crate::subtitles::style::Rgba;
use crate::util::num;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Animation {
    None,
    Fade,
    #[default]
    Pop,
    Slide,
}

impl Animation {
    pub const ALL: [Animation; 4] = [Self::None, Self::Fade, Self::Pop, Self::Slide];

    pub fn label(self) -> &'static str {
        match self {
            Self::None => l("Yok", "None"),
            Self::Fade => l("Belirme", "Fade"),
            Self::Pop => l("Büyüyerek", "Grow"),
            Self::Slide => l("Kayarak", "Slide"),
        }
    }
}

/// Longest in/out animation, in seconds.
const ANIM_MAX: f64 = 0.4;
/// Scale a growing title starts at.
const POP_FROM: f64 = 0.6;
/// How far a sliding title travels, as a fraction of the frame height.
const SLIDE: f64 = 0.05;
pub const MIN_LEN: f64 = 0.2;

/// Ready-made text colours.
pub const COLORS: [(&str, Rgba); 7] = [
    ("Beyaz", [255, 255, 255, 255]),
    ("Siyah", [0, 0, 0, 255]),
    ("Sarı", [255, 214, 10, 255]),
    ("Yeşil", [59, 240, 122, 255]),
    ("Pembe", [255, 79, 163, 255]),
    ("Mavi", [56, 182, 255, 255]),
    ("Turuncu", [255, 138, 0, 255]),
];

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Title {
    /// Session-only identity (selection, texture cache); reassigned on load.
    #[serde(skip)]
    pub id: u64,
    /// May contain line breaks.
    pub text: String,
    /// Timeline seconds.
    pub start: f64,
    pub end: f64,
    /// Centre of the text, as fractions of the frame (0..1).
    pub pos: (f32, f32),
    /// Font size as a fraction of the frame height.
    pub size: f32,
    pub color: Rgba,
    pub outline: Rgba,
    /// Draw a rounded box behind the text instead of an outline.
    pub boxed: bool,
    pub box_color: Rgba,
    pub animation: Animation,
}

impl Default for Title {
    fn default() -> Self {
        Self {
            id: 0,
            text: l("Yazınız", "Your text").into(),
            start: 0.0,
            end: 3.0,
            pos: (0.5, 0.2),
            size: 0.08,
            color: [255, 255, 255, 255],
            outline: [0, 0, 0, 255],
            boxed: false,
            box_color: [0, 0, 0, 170],
            animation: Animation::Pop,
        }
    }
}

fn ease(p: f64) -> f64 {
    1.0 - (1.0 - p).powi(2)
}

impl Title {
    pub fn len(&self) -> f64 {
        self.end - self.start
    }

    pub fn visible_at(&self, t: f64) -> bool {
        t >= self.start && t < self.end && !self.text.trim().is_empty()
    }

    /// Length of the in and out animations.
    pub fn anim_len(&self) -> f64 {
        if self.animation == Animation::None {
            0.0
        } else {
            ANIM_MAX.min(self.len() / 3.0).max(0.01)
        }
    }

    /// How the title looks at timeline time `t`:
    /// `(opacity, scale, vertical offset as a fraction of the frame height)`.
    pub fn look_at(&self, t: f64) -> (f32, f32, f32) {
        if self.animation == Animation::None {
            return (1.0, 1.0, 0.0);
        }
        let a = self.anim_len();
        let p_in = ((t - self.start) / a).clamp(0.0, 1.0);
        let p_out = ((self.end - t) / a).clamp(0.0, 1.0);
        let alpha = p_in.min(p_out);
        let (scale, dy) = match self.animation {
            Animation::Pop => (POP_FROM + (1.0 - POP_FROM) * ease(p_in), 0.0),
            Animation::Slide => (1.0, SLIDE * (1.0 - ease(p_in))),
            _ => (1.0, 0.0),
        };
        (alpha as f32, scale as f32, dy as f32)
    }

    /// Font size in pixels for a `w`x`h` video (portrait frames are capped by width).
    fn font_px(&self, w: u32, h: u32) -> f32 {
        (self.size * h as f32)
            .min(self.size * 1.6 * w as f32)
            .max(8.0)
    }

    /// Draws the title for a `w`x`h` video into a tightly fitting image.
    pub fn render(&self, w: u32, h: u32) -> Band {
        let px = self.font_px(w, h);
        let lines: Vec<&str> = self.text.lines().collect();
        let lines = if lines.is_empty() { vec![""] } else { lines };
        let line_h = px * 1.15;
        let widths: Vec<f32> = lines.iter().map(|l| text_width(px, l)).collect();
        let text_w = widths.iter().cloned().fold(0.0, f32::max);
        let text_h = line_h * (lines.len() as f32 - 1.0) + px * 1.2;
        // Room for the outline and shadow, or the box's padding.
        let pad = if self.boxed {
            px * 0.45
        } else {
            px * 0.25 + 4.0
        };
        let bw = ((text_w + 2.0 * pad).ceil() as usize).max(2);
        let bh = ((text_h + 2.0 * pad).ceil() as usize).max(2);

        let mut fill = vec![0f32; bw * bh];
        let asc = ascent(px);
        for (i, (line, lw)) in lines.iter().zip(&widths).enumerate() {
            let x = (bw as f32 - lw) / 2.0;
            let baseline = pad + i as f32 * line_h + asc;
            crate::subtitles::render::draw_text(px, line, x, baseline, &mut fill, bw, bh);
        }
        let hi = vec![0f32; bw * bh];
        let colors = Colors {
            text: self.color,
            highlight: self.color,
            outline: if self.boxed {
                [0, 0, 0, 0]
            } else {
                self.outline
            },
            shadow: !self.boxed,
        };
        let mut rgba = compose(&fill, &hi, bw, bh, px, colors);
        if self.boxed {
            // Rounded box under the text.
            let r = (px * 0.3).min(bh as f32 / 2.0);
            for y in 0..bh {
                for x in 0..bw {
                    let (fx, fy) = (x as f32 + 0.5, y as f32 + 0.5);
                    let dx = (r - fx).max(fx - (bw as f32 - r)).max(0.0);
                    let dy = (r - fy).max(fy - (bh as f32 - r)).max(0.0);
                    let cov = (r - dx.hypot(dy) + 0.5).clamp(0.0, 1.0);
                    let i = (y * bw + x) * 4;
                    let mut dst = [0f32; 4];
                    over(&mut dst, self.box_color, cov);
                    let top = [rgba[i], rgba[i + 1], rgba[i + 2], 255];
                    over(&mut dst, top, rgba[i + 3] as f32 / 255.0);
                    rgba[i] = dst[0].round() as u8;
                    rgba[i + 1] = dst[1].round() as u8;
                    rgba[i + 2] = dst[2].round() as u8;
                    rgba[i + 3] = (dst[3] * 255.0).round() as u8;
                }
            }
        }
        Band {
            width: bw as u32,
            height: bh as u32,
            rgba,
        }
    }

    /// The filter that lays this title (ffmpeg input `input`, a single RGBA
    /// frame of `img` size) over `[base]` into `[out]` for a `w`x`h` video.
    pub fn overlay_filter(
        &self,
        input: usize,
        base: &str,
        out: &str,
        (w, h, fps): (u32, u32, f64),
        img: (u32, u32),
    ) -> String {
        let (s, e) = (self.start, self.end);
        let a = self.anim_len();
        let ease_in = format!("(1-pow(1-clip((t-{})/{},0,1),2))", num(s), num(a));
        let mut g = format!(
            "[{input}:v]loop=loop=-1:size=1,setpts=N/{}/TB,trim=end={},format=rgba",
            num(fps),
            num(e)
        );
        if self.animation != Animation::None {
            g.push_str(&format!(
                ",fade=t=in:st={}:d={a_}:alpha=1,fade=t=out:st={}:d={a_}:alpha=1",
                num(s),
                num(e - a),
                a_ = num(a)
            ));
        }
        if self.animation == Animation::Pop {
            let sc = format!("({POP_FROM}+{}*{ease_in})", num(1.0 - POP_FROM));
            g.push_str(&format!(
                ",scale=w='max(2,round({}*{sc}))':h='max(2,round({}*{sc}))':eval=frame",
                img.0, img.1
            ));
        }
        let cx = num(self.pos.0 as f64 * w as f64);
        let cy = num(self.pos.1 as f64 * h as f64);
        let dy = if self.animation == Animation::Slide {
            format!("+{}*(1-{ease_in})", num(SLIDE * h as f64))
        } else {
            String::new()
        };
        g.push_str(&format!(
            "[t{input}];[{base}][t{input}]overlay=x='{cx}-w/2':y='{cy}-h/2{dy}':\
             enable='between(t,{},{})':eof_action=pass:format=auto[{out}]",
            num(s),
            num(e)
        ));
        g
    }
}

/// A title rendered to a raw RGBA file for the export.
pub struct Prepared {
    pub path: PathBuf,
    pub width: u32,
    pub height: u32,
}

/// Renders `title` and writes it to a temp file (named by content, so
/// unchanged titles are reused across exports).
pub fn prepare(title: &Title, w: u32, h: u32) -> std::io::Result<Prepared> {
    let band = title.render(w, h);
    let hash = Sha256::digest(&band.rgba);
    let name: String = hash[..12].iter().map(|b| format!("{b:02x}")).collect();
    let dir = std::env::temp_dir().join("editify-titles");
    std::fs::create_dir_all(&dir)?;
    let path = dir.join(format!("{name}-{}x{}.rgba", band.width, band.height));
    if !path.is_file() {
        let tmp = path.with_extension("tmp");
        std::fs::write(&tmp, &band.rgba)?;
        std::fs::rename(&tmp, &path)?;
    }
    Ok(Prepared {
        path,
        width: band.width,
        height: band.height,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn opaque(b: &Band, col: Rgba) -> usize {
        b.rgba
            .as_chunks::<4>()
            .0
            .iter()
            .filter(|p| p[3] == 255 && p[..3] == col[..3])
            .count()
    }

    #[test]
    fn animation_curves() {
        let t = Title {
            start: 1.0,
            end: 4.0,
            animation: Animation::Pop,
            ..Title::default()
        };
        assert_eq!(t.anim_len(), 0.4);
        let (a, s, _) = t.look_at(1.0);
        assert_eq!((a, s), (0.0, 0.6));
        let (a, s, _) = t.look_at(2.0);
        assert_eq!((a, s), (1.0, 1.0));
        let (a, _, _) = t.look_at(3.8);
        assert!((a - 0.5).abs() < 1e-5);
        let slide = Title {
            animation: Animation::Slide,
            ..t.clone()
        };
        assert!((slide.look_at(1.0).2 - 0.05).abs() < 1e-6);
        assert_eq!(slide.look_at(2.0).2, 0.0);
        let none = Title {
            animation: Animation::None,
            ..t.clone()
        };
        assert_eq!(none.look_at(1.0), (1.0, 1.0, 0.0));
        // Short titles get shorter animations.
        let short = Title {
            start: 0.0,
            end: 0.6,
            ..t
        };
        assert!((short.anim_len() - 0.2).abs() < 1e-9);
    }

    #[test]
    fn renders_text_with_outline_or_box() {
        let t = Title {
            text: "Merhaba\nDünya ğüş".into(),
            ..Title::default()
        };
        let b = t.render(1280, 720);
        assert_eq!(b.rgba.len(), (b.width * b.height * 4) as usize);
        assert!(
            b.width < 1280 && b.height > 100,
            "two lines: {}x{}",
            b.width,
            b.height
        );
        assert!(opaque(&b, t.color) > 500);
        assert!(opaque(&b, t.outline) > 500);
        let boxed = Title {
            boxed: true,
            box_color: [255, 0, 0, 255],
            ..t
        };
        let b = boxed.render(1280, 720);
        assert!(opaque(&b, [255, 0, 0, 255]) > 1000);
        // Corners are rounded off.
        assert_eq!(b.rgba[3], 0);
    }

    #[test]
    fn hidden_when_empty_or_outside_its_time() {
        let t = Title::default();
        assert!(t.visible_at(0.0) && !t.visible_at(3.0));
        let empty = Title {
            text: "  ".into(),
            ..t
        };
        assert!(!empty.visible_at(1.0));
    }

    #[test]
    fn overlay_filter_animates_with_ffmpeg_expressions() {
        let t = Title {
            start: 2.0,
            end: 5.0,
            pos: (0.5, 0.25),
            ..Title::default()
        };
        let f = t.overlay_filter(3, "b", "o", (1920, 1080, 30.0), (400, 120));
        assert!(f.starts_with("[3:v]loop=loop=-1:size=1,setpts=N/30/TB,trim=end=5,format=rgba"));
        assert!(f.contains("fade=t=in:st=2:d=0.4:alpha=1,fade=t=out:st=4.6:d=0.4:alpha=1"));
        assert!(f.contains("scale=w='max(2,round(400*(0.6+0.4*"));
        assert!(f.contains("[b][t3]overlay=x='960-w/2':y='270-h/2':enable='between(t,2,5)'"));
        assert!(f.ends_with("[o]"));
    }
}
