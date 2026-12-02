//! Colour looks and adjustments per clip.
//!
//! The look (a preset at some strength) and the sliders (brightness,
//! contrast, saturation, warmth) are combined into one colour mapping,
//! written as a 3D LUT and applied with a single `lut3d` filter. The
//! vignette is spatial, so it is a separate filter at the end of the chain.
//! Preview and export share the chain, so they look the same.

use std::path::PathBuf;

use serde::{Deserialize, Serialize};

use super::color::filter_path;
use crate::i18n::l;
use crate::util::num;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Preset {
    #[default]
    None,
    Warm,
    Cool,
    Vivid,
    Mono,
    Vintage,
    Cinematic,
}

impl Preset {
    pub const ALL: [Preset; 7] = [
        Self::None,
        Self::Warm,
        Self::Cool,
        Self::Vivid,
        Self::Mono,
        Self::Vintage,
        Self::Cinematic,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::None => l("Yok", "None"),
            Self::Warm => l("Sıcak", "Warm"),
            Self::Cool => l("Soğuk", "Cool"),
            Self::Vivid => l("Canlı", "Vivid"),
            Self::Mono => l("Siyah beyaz", "Black & white"),
            Self::Vintage => l("Nostaljik", "Vintage"),
            Self::Cinematic => l("Sinematik", "Cinematic"),
        }
    }
}

type Rgb = [f64; 3];

fn luma(c: Rgb) -> f64 {
    0.2126 * c[0] + 0.7152 * c[1] + 0.0722 * c[2]
}

fn saturate(c: Rgb, s: f64) -> Rgb {
    let y = luma(c);
    c.map(|v| y + (v - y) * s)
}

fn contrast(c: Rgb, k: f64) -> Rgb {
    c.map(|v| 0.5 + (v - 0.5) * k)
}

/// The preset's full-strength mapping.
fn preset(p: Preset, c: Rgb) -> Rgb {
    match p {
        Preset::None => c,
        Preset::Warm => saturate([c[0] * 1.08, c[1] * 1.02, c[2] * 0.86], 1.05),
        Preset::Cool => [c[0] * 0.9, c[1] * 0.99, c[2] * 1.1],
        Preset::Vivid => saturate(contrast(c, 1.15), 1.4),
        Preset::Mono => {
            let y = luma(contrast(c, 1.1));
            [y, y, y]
        }
        Preset::Vintage => {
            let c = saturate(c, 0.72);
            let c = [c[0] * 1.07, c[1] * 1.01, c[2] * 0.84];
            // Faded: lifted blacks, softer whites.
            c.map(|v| 0.07 + v * 0.86)
        }
        Preset::Cinematic => {
            // Teal shadows, orange highlights.
            let c = contrast(saturate(c, 0.95), 1.12);
            let y = luma(c).clamp(0.0, 1.0);
            [
                c[0] - 0.06 * (1.0 - y) + 0.06 * y,
                c[1] + 0.01 * (1.0 - y),
                c[2] + 0.06 * (1.0 - y) - 0.07 * y,
            ]
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Grade {
    pub preset: Preset,
    /// How much of the preset is applied (0..1).
    pub amount: f32,
    /// All sliders run -1..1, 0 = unchanged.
    pub brightness: f32,
    pub contrast: f32,
    pub saturation: f32,
    pub warmth: f32,
    /// Darkened corners, 0..1.
    pub vignette: f32,
}

impl Default for Grade {
    fn default() -> Self {
        Self {
            preset: Preset::None,
            amount: 1.0,
            brightness: 0.0,
            contrast: 0.0,
            saturation: 0.0,
            warmth: 0.0,
            vignette: 0.0,
        }
    }
}

const LUT_SIZE: usize = 33;
/// Dragging a slider writes a LUT per value; only this many recent ones are kept.
const KEEP_LUTS: usize = 40;

/// Deletes all but the `keep` most recently written files in `dir`. A file
/// still open elsewhere (Windows) just stays until a later prune.
fn prune(dir: &std::path::Path, keep: usize) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    let mut files: Vec<(std::time::SystemTime, PathBuf)> = entries
        .filter_map(|e| {
            let e = e.ok()?;
            Some((e.metadata().ok()?.modified().ok()?, e.path()))
        })
        .collect();
    if files.len() <= keep {
        return;
    }
    files.sort_by_key(|f| std::cmp::Reverse(f.0));
    for (_, p) in files.into_iter().skip(keep) {
        let _ = std::fs::remove_file(p);
    }
}

impl Grade {
    /// Whether the colours are changed at all (vignette aside).
    pub fn changes_colour(&self) -> bool {
        (self.preset != Preset::None && self.amount > 0.0)
            || [self.brightness, self.contrast, self.saturation, self.warmth]
                .iter()
                .any(|v| v.abs() > 1e-3)
    }

    pub fn is_neutral(&self) -> bool {
        !self.changes_colour() && self.vignette <= 1e-3
    }

    /// Maps one RGB colour (0..1, gamma-encoded).
    pub fn apply(&self, c: Rgb) -> Rgb {
        let a = (self.amount as f64).clamp(0.0, 1.0);
        let p = preset(self.preset, c);
        let mut c = [0, 1, 2].map(|k| c[k] + (p[k] - c[k]) * a);
        let w = self.warmth as f64;
        c = [c[0] * (1.0 + 0.12 * w), c[1], c[2] * (1.0 - 0.12 * w)];
        let b = self.brightness as f64;
        if b.abs() > 1e-6 {
            // A gamma curve: brighter or darker without clipping white or black.
            let gamma = 2f64.powf(-b * 1.2);
            c = c.map(|v| v.clamp(0.0, 1.0).powf(gamma));
        }
        c = contrast(c, (self.contrast as f64 * 0.8).exp());
        c = saturate(c, 1.0 + self.saturation as f64);
        c.map(|v| v.clamp(0.0, 1.0))
    }

    /// The colour mapping as an Adobe .cube LUT (red varies fastest).
    pub fn cube(&self) -> String {
        let n = LUT_SIZE;
        let mut s = format!("TITLE \"Editify look\"\nLUT_3D_SIZE {n}\n");
        let v = |i: usize| i as f64 / (n - 1) as f64;
        for bi in 0..n {
            for gi in 0..n {
                for ri in 0..n {
                    let o = self.apply([v(ri), v(gi), v(bi)]);
                    s.push_str(&format!("{:.5} {:.5} {:.5}\n", o[0], o[1], o[2]));
                }
            }
        }
        s
    }

    /// Writes the LUT (named by its settings, so it's reused) and returns its path.
    fn lut_path(&self) -> Option<PathBuf> {
        let key = format!("{self:?}");
        let hash = key.bytes().fold(0xcbf29ce484222325u64, |h, b| {
            (h ^ b as u64).wrapping_mul(0x100000001b3)
        });
        let dir = std::env::temp_dir().join("editify-looks");
        std::fs::create_dir_all(&dir).ok()?;
        let path = dir.join(format!("{hash:016x}.cube"));
        if !path.is_file() {
            let tmp = path.with_extension("tmp");
            std::fs::write(&tmp, self.cube()).ok()?;
            std::fs::rename(&tmp, &path).ok()?;
            prune(&dir, KEEP_LUTS);
        }
        Some(path)
    }

    /// The colour filter for YUV video (converted to RGB and back as BT.709),
    /// or `None` when the colours are unchanged.
    pub fn yuv_filter(&self) -> Option<String> {
        let lut = self.lut_filter()?;
        Some(format!(
            "scale=in_color_matrix=bt709:in_range=tv,format=rgb48le,{lut},\
             scale=out_color_matrix=bt709:out_range=tv,format=yuv420p"
        ))
    }

    /// The colour filter for frames that are already RGBA (a keyed clip).
    pub fn lut_filter(&self) -> Option<String> {
        if !self.changes_colour() {
            return None;
        }
        let path = self.lut_path()?;
        Some(format!(
            "lut3d=file={}:interp=tetrahedral",
            filter_path(&path)
        ))
    }

    /// Darkened corners for the finished frame, if any.
    pub fn vignette_filter(&self) -> Option<String> {
        (self.vignette > 1e-3).then(|| {
            let angle = (self.vignette as f64).clamp(0.0, 1.0) * std::f64::consts::FRAC_PI_3;
            format!("vignette=angle={}", num((angle * 1000.0).round() / 1000.0))
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn neutral_grade_changes_nothing() {
        let g = Grade::default();
        assert!(g.is_neutral() && g.yuv_filter().is_none() && g.vignette_filter().is_none());
        for c in [[0.0, 0.0, 0.0], [1.0, 1.0, 1.0], [0.2, 0.5, 0.8]] {
            let o = g.apply(c);
            assert!((0..3).all(|k| (o[k] - c[k]).abs() < 1e-9), "{c:?} → {o:?}");
        }
    }

    #[test]
    fn presets_and_sliders_move_colours_the_right_way() {
        let skin = [0.8, 0.6, 0.5];
        let with = |preset| Grade {
            preset,
            ..Grade::default()
        };
        let warm = with(Preset::Warm).apply(skin);
        assert!(warm[0] > skin[0] && warm[2] < skin[2]);
        let cool = with(Preset::Cool).apply(skin);
        assert!(cool[2] > skin[2] && cool[0] < skin[0]);
        let mono = with(Preset::Mono).apply(skin);
        assert!(mono[0] == mono[1] && mono[1] == mono[2]);
        let vintage = with(Preset::Vintage).apply([0.0, 0.0, 0.0]);
        assert!(vintage[0] > 0.05, "lifted blacks: {vintage:?}");
        // Half amount lands halfway.
        let half = Grade {
            preset: Preset::Mono,
            amount: 0.5,
            ..Grade::default()
        }
        .apply(skin);
        assert!((half[0] - (skin[0] + mono[0]) / 2.0).abs() < 1e-9);

        let mid = [0.5, 0.5, 0.5];
        let bright = Grade {
            brightness: 0.5,
            ..Grade::default()
        };
        assert!(bright.apply(mid)[0] > 0.6);
        assert_eq!(bright.apply([1.0, 1.0, 1.0]), [1.0, 1.0, 1.0]);
        let flat = Grade {
            contrast: -1.0,
            ..Grade::default()
        };
        assert!(flat.apply([0.9, 0.9, 0.9])[0] < 0.9);
        let grey = Grade {
            saturation: -1.0,
            ..Grade::default()
        }
        .apply(skin);
        assert!((grey[0] - grey[2]).abs() < 1e-9);
        let warmer = Grade {
            warmth: 1.0,
            ..Grade::default()
        }
        .apply(mid);
        assert!(warmer[0] > 0.5 && warmer[2] < 0.5);
    }

    #[test]
    fn prune_keeps_the_newest_files() {
        let dir = std::env::temp_dir().join(format!("editify_prune_{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        for i in 0..5 {
            std::fs::write(dir.join(format!("{i}.cube")), b"x").unwrap();
            std::thread::sleep(std::time::Duration::from_millis(15));
        }
        prune(&dir, 2);
        let mut left: Vec<String> = std::fs::read_dir(&dir)
            .unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        left.sort();
        assert_eq!(left, ["3.cube", "4.cube"]);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn filters_are_built_from_the_settings() {
        let g = Grade {
            preset: Preset::Vivid,
            vignette: 0.5,
            ..Grade::default()
        };
        let f = g.yuv_filter().unwrap();
        assert!(
            f.starts_with("scale=in_color_matrix=bt709:in_range=tv,format=rgb48le,lut3d=file=")
        );
        assert!(f.ends_with("format=yuv420p"));
        assert_eq!(g.vignette_filter().unwrap(), "vignette=angle=0.524");
        let c = g.cube();
        assert!(c.contains("LUT_3D_SIZE 33"));
        assert_eq!(c.lines().count(), 2 + 33 * 33 * 33);
        // Only a vignette: no colour filter.
        let v = Grade {
            vignette: 0.3,
            ..Grade::default()
        };
        assert!(v.yuv_filter().is_none() && !v.is_neutral());
    }
}

#[cfg(test)]
mod e2e {
    use super::*;
    use crate::media::chroma::{ChromaKey, KeyBackground};
    use crate::media::decoder::{Look, Poll, VideoStream};
    use crate::media::encoder;
    use crate::media::export::{build_args, output_format};
    use crate::media::framing::{Fill, OutputFormat};
    use crate::media::probe::probe;
    use crate::project::Project;
    use crate::util::command;
    use std::path::Path;
    use std::time::{Duration, Instant};

    const W: usize = 640;
    const H: usize = 360;

    fn export_frame(p: &Project, out: &Path) -> Vec<u8> {
        let st = command("ffmpeg")
            .args(build_args(p, out, encoder::detect().unwrap()))
            .stdout(std::process::Stdio::null())
            .status()
            .unwrap();
        assert!(st.success());
        command("ffmpeg")
            .args(["-loglevel", "error", "-ss", "1", "-i"])
            .arg(out)
            .args(["-frames:v", "1", "-f", "rawvideo", "-pix_fmt", "rgb24", "-"])
            .output()
            .unwrap()
            .stdout
    }

    fn preview_frame(p: &Project) -> (Vec<u8>, usize, usize) {
        let (w, h, _) = output_format(p);
        let look = Look {
            width: w,
            height: h,
            format: OutputFormat::Original,
            fill: Fill::Crop,
        };
        let ctx = eframe::egui::Context::default();
        let s = VideoStream::start(&p.clips[0], 0.0, 1.0, p.revision, true, look, ctx).unwrap();
        let t = Instant::now();
        loop {
            if let Poll::Frame(f) = s.poll() {
                let [pw, ph] = f.image.size;
                return (f.image.as_raw().to_vec(), pw, ph);
            }
            assert!(t.elapsed() < Duration::from_secs(10), "no preview frame");
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    fn px(img: &[u8], w: usize, x: usize, y: usize, bpp: usize) -> [f64; 3] {
        let i = (y * w + x) * bpp;
        [img[i] as f64, img[i + 1] as f64, img[i + 2] as f64]
    }

    fn diff(a: [f64; 3], b: [f64; 3]) -> f64 {
        (0..3).map(|k| (a[k] - b[k]).abs()).fold(0.0, f64::max)
    }

    /// Two colour patches graded with a look and sliders: the export and the
    /// preview match the grade's own colour mapping, and the vignette darkens
    /// the corners: `cargo test -- --ignored graded_export`.
    #[test]
    #[ignore]
    fn graded_export_matches_the_colour_mapping() {
        let dir = std::env::temp_dir().join("editify_grade");
        std::fs::create_dir_all(&dir).unwrap();
        let clip = dir.join("patches.mp4");
        assert!(
            command("ffmpeg")
                .args([
                    "-y",
                    "-loglevel",
                    "error",
                    "-f",
                    "lavfi",
                    "-i",
                    "color=c=0xC89A80:s=320x360:r=30:d=2",
                    "-f",
                    "lavfi",
                    "-i",
                    "color=c=0x3A6AA8:s=320x360:r=30:d=2",
                    "-filter_complex",
                    "[0][1]hstack",
                    "-pix_fmt",
                    "yuv420p"
                ])
                .arg(&clip)
                .status()
                .unwrap()
                .success()
        );
        let mut p = Project::default();
        p.add(clip.clone(), probe(&clip).unwrap());
        let plain = export_frame(&p, &dir.join("plain.mp4"));

        let grade = Grade {
            preset: Preset::Cinematic,
            amount: 0.8,
            warmth: 0.3,
            saturation: 0.2,
            brightness: 0.1,
            ..Grade::default()
        };
        p.clips[0].grade = grade;
        p.touch();
        let graded = export_frame(&p, &dir.join("graded.mp4"));
        let (pv, pw, ph) = preview_frame(&p);
        for x in [160, 480] {
            let src = px(&plain, W, x, H / 2, 3);
            let want = grade.apply(src.map(|v| v / 255.0)).map(|v| v * 255.0);
            let got = px(&graded, W, x, H / 2, 3);
            let prev = px(&pv, pw, x * pw / W, ph / 2, 4);
            eprintln!(
                "patch {x}: source {src:?} → expected {want:?}, export {got:?}, preview {prev:?}"
            );
            assert!(
                diff(want, src) > 15.0,
                "the grade should visibly change the colour"
            );
            assert!(
                diff(got, want) <= 10.0,
                "export {got:?} vs expected {want:?}"
            );
            assert!(
                diff(prev, want) <= 10.0,
                "preview {prev:?} vs expected {want:?}"
            );
        }
        // Vignette: the corner darkens, the same patch's middle much less.
        p.clips[0].grade.vignette = 0.6;
        p.touch();
        let vig = export_frame(&p, &dir.join("vignette.mp4"));
        let sum = |c: [f64; 3]| c.iter().sum::<f64>();
        let corner = sum(px(&vig, W, 4, 4, 3)) / sum(px(&graded, W, 4, 4, 3));
        let middle = sum(px(&vig, W, 300, H / 2, 3)) / sum(px(&graded, W, 300, H / 2, 3));
        eprintln!("vignette: corner keeps {corner:.2}, middle keeps {middle:.2}");
        assert!(
            corner < 0.6 && middle > 0.9,
            "corner {corner:.2}, middle {middle:.2}"
        );

        // On a keyed clip the look applies to the person, not the new background.
        let green = dir.join("green.mp4");
        assert!(
            command("ffmpeg")
                .args([
                    "-y",
                    "-loglevel",
                    "error",
                    "-f",
                    "lavfi",
                    "-i",
                    "color=c=0x00B140:s=640x360:r=30:d=2",
                    "-f",
                    "lavfi",
                    "-i",
                    "color=c=0xC89A80:s=200x200:r=30:d=2",
                    "-filter_complex",
                    "[0][1]overlay=220:80",
                    "-pix_fmt",
                    "yuv420p"
                ])
                .arg(&green)
                .status()
                .unwrap()
                .success()
        );
        let mut k = Project::default();
        k.add(green.clone(), probe(&green).unwrap());
        k.clips[0].key = Some(ChromaKey {
            background: KeyBackground::Color([0, 0, 255, 255]),
            despill: false,
            ..ChromaKey::default()
        });
        k.clips[0].grade = Grade {
            preset: Preset::Mono,
            ..Grade::default()
        };
        let f = export_frame(&k, &dir.join("keyed_graded.mp4"));
        let (bg, person) = (px(&f, W, 30, 30, 3), px(&f, W, 320, 180, 3));
        eprintln!("keyed + mono: background {bg:?}, person {person:?}");
        assert!(
            bg[2] > 220.0 && bg[0] < 40.0,
            "background keeps its colour: {bg:?}"
        );
        assert!(
            diff([person[0]; 3], person) < 12.0,
            "person is black and white: {person:?}"
        );
    }
}
