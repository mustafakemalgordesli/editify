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
            Self::Fade => l("Belirerek", "Fade"),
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
    /// An image overlay (logo, watermark) instead of text. `size` is then
    /// the image's width as a fraction of the frame width.
    pub image: Option<PathBuf>,
    /// 0..1, applied to text and images alike.
    pub opacity: f32,
    /// Keyframed position, size and opacity (times from `start`).
    pub anim: crate::keyframes::Anim,
    pub font: crate::fonts::FontChoice,
    pub align: Align,
    pub uppercase: bool,
    /// Soft drop shadow under the text (not with a box).
    pub shadow: bool,
    /// Colour for words written between asterisks: `this is *huge*`.
    pub highlight: Rgba,
}

/// How lines line up inside a multi-line text.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Align {
    Left,
    #[default]
    Center,
    Right,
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
            image: None,
            opacity: 1.0,
            anim: Default::default(),
            font: Default::default(),
            align: Align::Center,
            uppercase: false,
            shadow: true,
            highlight: [255, 214, 10, 255],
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
        t >= self.start && t < self.end && self.has_content()
    }

    /// Text to show, or an image.
    pub fn has_content(&self) -> bool {
        match &self.image {
            Some(p) => p.is_file(),
            None => !self.text.trim().is_empty(),
        }
    }

    /// A new image overlay: a logo-sized picture in the top-right corner.
    pub fn image(path: PathBuf, start: f64, end: f64) -> Self {
        Self {
            image: Some(path),
            start,
            end,
            pos: (0.86, 0.12),
            size: 0.18,
            animation: Animation::Fade,
            ..Self::default()
        }
    }

    /// The name shown in lists: the first line of text, or the image's file name.
    pub fn display_name(&self) -> String {
        match &self.image {
            Some(p) => p
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default(),
            None => self.text.lines().next().unwrap_or("").trim().to_string(),
        }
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
        let mut band = match &self.image {
            Some(p) => render_image(p, (self.size as f64 * w as f64).round().max(2.0) as u32),
            None => self.render_text(w, h),
        };
        let o = self.opacity.clamp(0.0, 1.0);
        if o < 1.0 {
            for a in band.rgba.iter_mut().skip(3).step_by(4) {
                *a = (*a as f32 * o).round() as u8;
            }
        }
        band
    }

    fn render_text(&self, w: u32, h: u32) -> Band {
        let px = self.font_px(w, h);
        let font = self.font.font();
        let text = if self.uppercase {
            crate::subtitles::style::uppercase(&self.text, crate::subtitles::Language::Auto)
        } else {
            self.text.clone()
        };
        let lines: Vec<Vec<(String, bool)>> = text.lines().map(segments).collect();
        let lines = if lines.is_empty() {
            vec![Vec::new()]
        } else {
            lines
        };
        let line_h = px * 1.15;
        let width_of = |segs: &[(String, bool)]| {
            let joined: String = segs.iter().map(|(s, _)| s.as_str()).collect();
            text_width(&font, px, &joined)
        };
        let widths: Vec<f32> = lines.iter().map(|l| width_of(l)).collect();
        let text_w = widths.iter().cloned().fold(0.0, f32::max);
        let text_h = line_h * (lines.len() as f32 - 1.0) + px * 1.25;
        // Room for the outline and shadow, or the box's padding.
        let pad = if self.boxed {
            px * 0.45
        } else {
            px * 0.25 + 4.0
        };
        let bw = ((text_w + 2.0 * pad).ceil() as usize).max(2);
        let bh = ((text_h + 2.0 * pad).ceil() as usize).max(2);

        let mut fill = vec![0f32; bw * bh];
        let mut hi = vec![0f32; bw * bh];
        let asc = ascent(&font, px);
        for (i, (segs, lw)) in lines.iter().zip(&widths).enumerate() {
            let mut x = match self.align {
                Align::Left => pad,
                Align::Center => (bw as f32 - lw) / 2.0,
                Align::Right => bw as f32 - pad - lw,
            };
            let baseline = pad + i as f32 * line_h + asc;
            for (s, marked) in segs {
                let target = if *marked { &mut hi } else { &mut fill };
                crate::subtitles::render::draw_text(&font, px, s, x, baseline, target, bw, bh);
                x += text_width(&font, px, s);
            }
        }
        let colors = Colors {
            text: self.color,
            highlight: self.highlight,
            outline: if self.boxed {
                [0, 0, 0, 0]
            } else {
                self.outline
            },
            shadow: self.shadow && !self.boxed,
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
        // Keyframes: times are from the title's start; this stream's (and
        // the overlay's) clock is the timeline's.
        let k = &self.anim;
        if k.opacity.is_animated() {
            let o = k.opacity.expr(&format!("(T-{})", num(s)), 1.0);
            g.push_str(&format!(
                ",geq=r='r(X,Y)':g='g(X,Y)':b='b(X,Y)':a='alpha(X,Y)*clip({o},0,1)'"
            ));
        }
        let var = format!("(t-{})", num(s));
        let pop = (self.animation == Animation::Pop)
            .then(|| format!("({POP_FROM}+{}*{ease_in})", num(1.0 - POP_FROM)));
        let keyed = k
            .scale
            .is_animated()
            .then(|| format!("max(0.01,{})", k.scale.expr(&var, 1.0)));
        let sc = match (pop, keyed) {
            (Some(p), Some(q)) => Some(format!("{p}*{q}")),
            (p, q) => p.or(q),
        };
        if let Some(sc) = sc {
            g.push_str(&format!(
                ",scale=w='max(2,round({}*{sc}))':h='max(2,round({}*{sc}))':eval=frame",
                img.0, img.1
            ));
        }
        let coord = |track: &crate::keyframes::Track, base: f32, size: u32| {
            if track.is_animated() {
                format!("({})*{size}", track.expr(&var, base))
            } else {
                num(base as f64 * size as f64)
            }
        };
        let cx = coord(&k.x, self.pos.0, w);
        let cy = coord(&k.y, self.pos.1, h);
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

/// Ready-made text styles: `(name, how long it shows, the text)`.
pub fn templates() -> Vec<(&'static str, f64, Title)> {
    use crate::fonts::FontChoice as F;
    let base = Title::default();
    vec![
        (
            l("Büyük başlık", "Big title"),
            3.0,
            Title {
                text: l("BAŞLIĞINIZ", "YOUR TITLE").into(),
                font: F::BebasNeue,
                size: 0.17,
                pos: (0.5, 0.45),
                uppercase: true,
                animation: Animation::Pop,
                ..base.clone()
            },
        ),
        (
            l("Alt bant", "Lower third"),
            5.0,
            Title {
                text: l("Ad Soyad\n*Unvan / şirket*", "Full Name\n*Role / company*").into(),
                size: 0.05,
                pos: (0.27, 0.84),
                align: Align::Left,
                boxed: true,
                box_color: [12, 12, 16, 200],
                highlight: [255, 138, 0, 255],
                animation: Animation::Slide,
                ..base.clone()
            },
        ),
        (
            l("Abone ol", "Subscribe"),
            3.0,
            Title {
                text: l("ABONE OL", "SUBSCRIBE").into(),
                font: F::Anton,
                size: 0.065,
                pos: (0.5, 0.86),
                uppercase: true,
                boxed: true,
                box_color: [230, 33, 41, 255],
                animation: Animation::Pop,
                ..base.clone()
            },
        ),
        (
            l("Vurgulu", "Highlight"),
            3.0,
            Title {
                text: l("BU *ÇOK* ÖNEMLİ", "THIS IS *HUGE*").into(),
                size: 0.075,
                pos: (0.5, 0.72),
                uppercase: true,
                highlight: [255, 214, 10, 255],
                animation: Animation::Pop,
                ..base.clone()
            },
        ),
        (
            l("Alıntı", "Quote"),
            4.0,
            Title {
                text: l(
                    "“Alıntınız burada”\n— *Kişi*",
                    "“Your quote here”\n— *Someone*",
                )
                .into(),
                font: F::Playfair,
                size: 0.065,
                pos: (0.5, 0.5),
                boxed: true,
                box_color: [0, 0, 0, 150],
                highlight: [255, 214, 140, 255],
                animation: Animation::Fade,
                ..base.clone()
            },
        ),
        (
            l("Sinematik", "Cinematic"),
            4.0,
            Title {
                text: l("BİR YER · 2026", "SOMEWHERE · 2026").into(),
                font: F::Oswald,
                size: 0.055,
                pos: (0.5, 0.82),
                uppercase: true,
                outline: [0, 0, 0, 0],
                animation: Animation::Fade,
                ..base.clone()
            },
        ),
        (
            l("El yazısı", "Handwritten"),
            3.0,
            Title {
                text: l("bunu unutma!", "don't miss this!").into(),
                font: F::Caveat,
                size: 0.1,
                pos: (0.72, 0.24),
                color: [255, 236, 120, 255],
                outline: [40, 30, 0, 255],
                animation: Animation::Fade,
                ..base.clone()
            },
        ),
        (
            l("Neon", "Neon"),
            3.0,
            Title {
                text: l("Merhaba!", "Hello!").into(),
                font: F::Pacifico,
                size: 0.12,
                pos: (0.5, 0.45),
                color: [255, 92, 205, 255],
                outline: [60, 0, 60, 255],
                animation: Animation::Pop,
                ..base
            },
        ),
    ]
}

/// Splits a line into runs, marking the ones between asterisks:
/// `"this is *huge*"` → `[("this is ", false), ("huge", true)]`.
fn segments(line: &str) -> Vec<(String, bool)> {
    let mut out = Vec::new();
    let mut marked = false;
    for (i, part) in line.split('*').enumerate() {
        if i > 0 {
            marked = !marked;
        }
        if !part.is_empty() {
            out.push((part.to_string(), marked));
        }
    }
    out
}

/// An image file decoded to RGBA at `width` pixels wide (aspect kept);
/// a 2x2 transparent image if it can't be read.
fn render_image(path: &std::path::Path, width: u32) -> Band {
    let empty = Band {
        width: 2,
        height: 2,
        rgba: vec![0; 16],
    };
    let Ok(info) = crate::media::probe::probe(path) else {
        return empty;
    };
    let width = width.max(2);
    let height =
        ((info.height as f64 * width as f64 / info.width.max(1) as f64).round() as u32).max(2);
    let out = crate::util::command("ffmpeg")
        .args(["-v", "error", "-i"])
        .arg(path)
        .args([
            "-frames:v",
            "1",
            "-vf",
            &format!("scale={width}:{height}:flags=lanczos,format=rgba"),
            "-f",
            "rawvideo",
            "-pix_fmt",
            "rgba",
            "-",
        ])
        .output();
    match out {
        Ok(o) if o.stdout.len() == (width * height * 4) as usize => Band {
            width,
            height,
            rgba: o.stdout,
        },
        _ => empty,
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

    /// A transparent PNG logo at half opacity in the corner of an export:
    /// transparent parts show the video, the logo is blended at 50 %, and it
    /// sits where the preview puts it: `cargo test -- --ignored logo_overlay`.
    #[test]
    #[ignore]
    fn logo_overlay_keeps_transparency_and_opacity() {
        use crate::media::encoder;
        use crate::media::export::build_args;
        use crate::media::probe::probe;
        use crate::project::Project;
        use crate::util::command;
        let dir = std::env::temp_dir().join("editify_logo");
        std::fs::create_dir_all(&dir).unwrap();
        // 200x100 logo: left half opaque white, right half fully transparent.
        let logo = dir.join("logo.png");
        assert!(
            command("ffmpeg")
                .args([
                    "-y",
                    "-loglevel",
                    "error",
                    "-f",
                    "lavfi",
                    "-i",
                    "color=c=white@1.0:s=100x100,format=rgba",
                    "-f",
                    "lavfi",
                    "-i",
                    "color=c=black@0.0:s=100x100,format=rgba",
                    "-filter_complex",
                    "[0][1]hstack,format=rgba",
                    "-frames:v",
                    "1"
                ])
                .arg(&logo)
                .status()
                .unwrap()
                .success()
        );
        let video = dir.join("dark.mp4");
        assert!(
            command("ffmpeg")
                .args([
                    "-y",
                    "-loglevel",
                    "error",
                    "-f",
                    "lavfi",
                    "-i",
                    "color=c=0x202020:s=1000x500:r=30:d=2",
                    "-pix_fmt",
                    "yuv420p"
                ])
                .arg(&video)
                .status()
                .unwrap()
                .success()
        );
        let mut p = Project::default();
        p.add(video.clone(), probe(&video).unwrap());
        // 20 % of 1000 px wide = 200x100, centred at (500, 250).
        p.add_title(Title {
            pos: (0.5, 0.5),
            size: 0.2,
            opacity: 0.5,
            animation: Animation::None,
            ..Title::image(logo.clone(), 0.0, 2.0)
        });
        let band = p.titles[0].render(1000, 500);
        assert_eq!((band.width, band.height), (200, 100));
        let out = dir.join("logo.mp4");
        assert!(
            command("ffmpeg")
                .args(build_args(&p, &out, encoder::detect().unwrap()))
                .stdout(std::process::Stdio::null())
                .status()
                .unwrap()
                .success()
        );
        let f = command("ffmpeg")
            .args(["-loglevel", "error", "-ss", "1", "-i"])
            .arg(&out)
            .args(["-frames:v", "1", "-f", "rawvideo", "-pix_fmt", "gray", "-"])
            .output()
            .unwrap()
            .stdout;
        let at = |x: usize, y: usize| f[y * 1000 + x] as i32;
        let (white_half, clear_half, outside) = (at(450, 250), at(550, 250), at(100, 100));
        eprintln!("logo: opaque half {white_half}, transparent half {clear_half}, video {outside}");
        // 50 % white over ~#202020 (luma ~32): about (32 + 235) / 2.
        assert!(
            (white_half - 133).abs() < 20,
            "half-opaque logo: {white_half}"
        );
        assert!(
            (clear_half - outside).abs() < 6,
            "transparent part shows the video"
        );
    }

    #[test]
    fn asterisks_mark_highlighted_words() {
        assert_eq!(
            segments("this is *huge* ok"),
            [
                ("this is ".to_string(), false),
                ("huge".to_string(), true),
                (" ok".to_string(), false)
            ]
        );
        assert_eq!(segments("*all*"), [("all".to_string(), true)]);
        // Highlighted words get the highlight colour; the rest the text colour.
        let t = Title {
            text: "a *bb* c".into(),
            color: [255, 255, 255, 255],
            highlight: [255, 0, 0, 255],
            ..Title::default()
        };
        let b = t.render(1280, 720);
        assert!(opaque(&b, [255, 0, 0, 255]) > 200 && opaque(&b, [255, 255, 255, 255]) > 200);
    }

    #[test]
    fn alignment_and_fonts_change_the_drawing() {
        let t = Title {
            text: "WIDE LINE HERE\nx".into(),
            ..Title::default()
        };
        // Where the short second line's ink starts, as a fraction of the width.
        let left_of_line2 = |t: &Title| {
            let b = t.render(1280, 720);
            let (w, h) = (b.width as usize, b.height as usize);
            let rgba = &b.rgba;
            let x = (h * 6 / 10..h)
                .flat_map(|y| (0..w).filter(move |&x| rgba[(y * w + x) * 4 + 3] > 200))
                .min()
                .unwrap();
            x as f32 / w as f32
        };
        let left = left_of_line2(&Title {
            align: Align::Left,
            ..t.clone()
        });
        let center = left_of_line2(&t);
        let right = left_of_line2(&Title {
            align: Align::Right,
            ..t.clone()
        });
        assert!(
            left < 0.15 && (0.35..0.6).contains(&center) && right > 0.75,
            "{left} {center} {right}"
        );
        // A condensed font makes the same text narrower than the default.
        let narrow = Title {
            font: crate::fonts::FontChoice::BebasNeue,
            ..t.clone()
        }
        .render(1280, 720);
        assert!(narrow.width < t.render(1280, 720).width);
        // Uppercase follows Turkish rules.
        let up = Title {
            text: "istanbul".into(),
            uppercase: true,
            ..t.clone()
        };
        assert!(up.render(1280, 720).width > t.render(1280, 720).width / 3);
    }

    #[test]
    fn every_template_renders_with_its_font() {
        let list = templates();
        assert_eq!(list.len(), 8);
        for (name, len, t) in list {
            assert!(len > 0.0, "{name}");
            let b = t.render(1280, 720);
            assert!(b.width > 20 && b.height > 20, "{name} renders");
            assert!(
                b.rgba.chunks(4).filter(|p| p[3] > 200).count() > 500,
                "{name} has ink"
            );
        }
    }
}
