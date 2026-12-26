//! Green / blue screen removal ("chroma key").
//!
//! The keyed clip is laid over a new background (a colour, an image or a
//! looping video) inside the clip's own filter chain, which the preview
//! decoder and the export share, so the preview shows the exported result.

use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail};
use serde::{Deserialize, Serialize};

use super::color::filter_path;
use crate::i18n::l;
use crate::project::Clip;
use crate::subtitles::style::Rgba;
use crate::util::{command, num};

pub const IMAGE_EXTS: &[&str] = &["png", "jpg", "jpeg", "webp", "bmp"];

/// A typical green screen and a typical blue screen.
pub const GREEN: Rgba = [0, 177, 64, 255];
pub const BLUE: Rgba = [0, 71, 187, 255];

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum KeyBackground {
    Color(Rgba),
    Image(PathBuf),
    /// A video that loops behind the clip.
    Video {
        path: PathBuf,
        duration: f64,
    },
}

impl KeyBackground {
    pub fn path(&self) -> Option<&std::path::Path> {
        match self {
            Self::Color(_) => None,
            Self::Image(p) | Self::Video { path: p, .. } => Some(p),
        }
    }

    pub fn path_mut(&mut self) -> Option<&mut PathBuf> {
        match self {
            Self::Color(_) => None,
            Self::Image(p) | Self::Video { path: p, .. } => Some(p),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ChromaKey {
    /// The screen colour to remove.
    pub color: Rgba,
    /// How far from the key colour a pixel may be and still be removed (0..1).
    pub strength: f32,
    /// Width of the soft edge (0..1).
    pub softness: f32,
    /// Remove the green/blue tint the screen casts on edges and hair.
    pub despill: bool,
    pub background: KeyBackground,
    /// The chosen background while its file can't be found; `background` is
    /// then a plain colour. Saving the project writes this one back.
    #[serde(skip)]
    pub missing_background: Option<KeyBackground>,
}

impl Default for ChromaKey {
    fn default() -> Self {
        Self {
            color: GREEN,
            strength: 0.16,
            softness: 0.08,
            despill: true,
            background: KeyBackground::Color([20, 20, 24, 255]),
            missing_background: None,
        }
    }
}

fn hex(c: Rgba) -> String {
    format!("0x{:02X}{:02X}{:02X}", c[0], c[1], c[2])
}

/// Paths with a quote can't be written safely into a filtergraph; such
/// files are copied to a temp folder under a plain name first.
fn safe_path(p: &Path) -> PathBuf {
    if !p.to_string_lossy().contains('\'') {
        return p.to_path_buf();
    }
    let ext = p
        .extension()
        .map(|e| e.to_string_lossy().into_owned())
        .unwrap_or_default();
    let name = format!(
        "{:016x}.{ext}",
        p.to_string_lossy()
            .bytes()
            .fold(0xcbf29ce484222325u64, |h, b| (h ^ b as u64)
                .wrapping_mul(0x100000001b3))
    );
    let dir = std::env::temp_dir().join("editify-backgrounds");
    let copy = dir.join(name);
    if !copy.is_file() {
        let _ = std::fs::create_dir_all(&dir);
        let _ = std::fs::copy(p, &copy);
    }
    copy
}

impl ChromaKey {
    /// Whether the key colour is a blue rather than a green.
    pub fn is_blue(&self) -> bool {
        self.color[2] > self.color[1]
    }

    /// The filters that remove the screen colour; the result has an alpha channel.
    pub fn key_filters(&self) -> String {
        let mut f = format!(
            "format=yuva444p,chromakey=color={}:similarity={}:blend={}",
            hex(self.color),
            num((self.strength as f64).clamp(0.01, 1.0)),
            num((self.softness as f64).clamp(0.0, 1.0))
        );
        f.push_str(",format=rgba");
        if self.despill {
            let kind = if self.is_blue() { "blue" } else { "green" };
            f.push_str(&format!(",despill=type={kind}:mix=0.5:expand=0.1"));
        }
        f
    }

    /// A `w`x`h` background source at `fps`, labelled `[out]`. `offset` is how
    /// far into the clip (in seconds) the stream starts, so a background video
    /// lines up when the preview starts mid-clip.
    pub fn background_source(&self, w: u32, h: u32, fps: f64, offset: f64, out: &str) -> String {
        let cover =
            format!("scale={w}:{h}:force_original_aspect_ratio=increase,crop={w}:{h},setsar=1");
        match &self.background {
            KeyBackground::Color(c) => {
                format!("color=c={}:s={w}x{h}:r={}[{out}]", hex(*c), num(fps))
            }
            KeyBackground::Image(p) => format!(
                "movie=filename={},loop=loop=-1:size=1,settb=AVTB,setpts=N/{fps_}/TB,fps={fps_},\
                 {cover},format=rgba[{out}]",
                filter_path(&safe_path(p)),
                fps_ = num(fps)
            ),
            KeyBackground::Video { path, duration } => {
                // Timestamps are counted from frame numbers: a looping movie
                // restarts its own timestamps, which would stall the graph.
                let sp = if *duration > 0.0 {
                    offset.rem_euclid(*duration)
                } else {
                    0.0
                };
                format!(
                    "movie=filename={}:loop=0:sp={},settb=AVTB,setpts=N/FRAME_RATE/TB,\
                     fps={},{cover},format=rgba[{out}]",
                    filter_path(&safe_path(path)),
                    num(sp),
                    num(fps)
                )
            }
        }
    }
}

/// Finds the screen colour in a frame of `clip` at source time `src`:
/// the median colour of the strongly green (or blue) pixels.
pub fn detect(clip: &Clip, src: f64) -> Result<Rgba> {
    let (w, h) = (160usize, 90usize);
    let out = command("ffmpeg")
        .args(["-v", "error"])
        .args(super::clip_input(clip, src, 0.2))
        .args([
            "-frames:v",
            "1",
            "-vf",
            &format!("scale={w}:{h}"),
            "-f",
            "rawvideo",
            "-pix_fmt",
            "rgb24",
            "-",
        ])
        .output()
        .context(l("ffmpeg çalıştırılamadı", "Couldn't run ffmpeg"))?;
    if out.stdout.len() < w * h * 3 {
        bail!(l("Kare okunamadı", "Couldn't read the frame"));
    }
    dominant_screen(&out.stdout[..w * h * 3])
}

/// The median colour of the green or blue pixels (whichever there are more of).
fn dominant_screen(rgb: &[u8]) -> Result<Rgba> {
    let mut green = Vec::new();
    let mut blue = Vec::new();
    for p in rgb.as_chunks::<3>().0 {
        let (r, g, b) = (p[0] as i32, p[1] as i32, p[2] as i32);
        if g > r + 30 && g > b + 30 {
            green.push([p[0], p[1], p[2]]);
        } else if b > r + 30 && b > g + 20 {
            blue.push([p[0], p[1], p[2]]);
        }
    }
    let pixels = rgb.len() / 3;
    let set = if green.len() >= blue.len() {
        green
    } else {
        blue
    };
    if set.len() * 20 < pixels {
        bail!(l(
            "Görüntüde yeşil ya da mavi perde bulunamadı",
            "No green or blue screen found in the picture"
        ));
    }
    let median = |k: usize| {
        let mut v: Vec<u8> = set.iter().map(|p| p[k]).collect();
        v.sort_unstable();
        v[v.len() / 2]
    };
    Ok([median(0), median(1), median(2), 255])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_the_screen_colour() {
        // 70 % green screen, 30 % skin tone.
        let mut img = Vec::new();
        for i in 0..100 {
            if i < 70 {
                img.extend([10 + (i % 5) as u8, 170, 60]);
            } else {
                img.extend([220, 170, 140]);
            }
        }
        let c = dominant_screen(&img).unwrap();
        assert_eq!(c[1], 170);
        assert!(c[0] <= 14 && c[2] == 60);
        let blue: Vec<u8> = (0..100).flat_map(|_| [20, 60, 190]).collect();
        assert_eq!(dominant_screen(&blue).unwrap(), [20, 60, 190, 255]);
        let grey: Vec<u8> = (0..100).flat_map(|_| [120, 120, 120]).collect();
        assert!(dominant_screen(&grey).is_err());
    }

    #[test]
    fn filters_follow_the_settings() {
        let k = ChromaKey::default();
        let f = k.key_filters();
        assert!(
            f.contains("chromakey=color=0x00B140:similarity=0.16:blend=0.08"),
            "{f}"
        );
        assert!(f.ends_with("despill=type=green:mix=0.5:expand=0.1"));
        let blue = ChromaKey {
            color: BLUE,
            despill: true,
            ..k.clone()
        };
        assert!(blue.key_filters().contains("despill=type=blue"));
        assert_eq!(
            k.background_source(1280, 720, 30.0, 0.0, "bg"),
            "color=c=0x141418:s=1280x720:r=30[bg]"
        );
        let video = ChromaKey {
            background: KeyBackground::Video {
                path: "/m/beach.mp4".into(),
                duration: 4.0,
            },
            ..k
        };
        let s = video.background_source(1280, 720, 30.0, 9.0, "bg");
        assert!(
            s.starts_with(
                "movie=filename='/m/beach.mp4':loop=0:sp=1,settb=AVTB,setpts=N/FRAME_RATE/TB,"
            ),
            "{s}"
        );
        assert!(s.ends_with("crop=1280:720,setsar=1,format=rgba[bg]"));
    }
}

#[cfg(test)]
mod e2e {
    use super::*;
    use crate::media::decoder::{Look, Poll, VideoStream};
    use crate::media::export::build_args;
    use crate::media::framing::{Fill, OutputFormat};
    use crate::media::probe::probe;
    use crate::media::{encoder, export};
    use crate::project::Project;
    use std::time::{Duration, Instant};

    fn ff(args: &[&str]) {
        assert!(command("ffmpeg").args(args).status().unwrap().success());
    }

    fn rgb_at(img: &[u8], w: usize, x: usize, y: usize, bpp: usize) -> [i32; 3] {
        let i = (y * w + x) * bpp;
        [img[i] as i32, img[i + 1] as i32, img[i + 2] as i32]
    }

    fn near(a: [i32; 3], b: [i32; 3], tol: i32) -> bool {
        (0..3).all(|k| (a[k] - b[k]).abs() <= tol)
    }

    /// A red square in front of a green screen, keyed onto a colour, an
    /// image and a video; the export and the preview both show the new
    /// background around the square: `cargo test -- --ignored green_screen`.
    #[test]
    #[ignore]
    fn green_screen_is_replaced_in_export_and_preview() {
        let dir = std::env::temp_dir().join("editify_chroma");
        std::fs::create_dir_all(&dir).unwrap();
        let clip = dir.join("greenscreen.mp4");
        let s = |p: &Path| p.to_str().unwrap().to_string();
        ff(&[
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
            "color=c=0xD02020:s=200x200:r=30:d=2",
            "-filter_complex",
            "[0][1]overlay=220:80",
            "-pix_fmt",
            "yuv420p",
            &s(&clip),
        ]);
        // Quote in the name: exercises the safe-path copy.
        let image = dir.join("it's yellow.png");
        ff(&[
            "-y",
            "-loglevel",
            "error",
            "-f",
            "lavfi",
            "-i",
            "color=c=0xE0C020:s=320x180",
            "-frames:v",
            "1",
            &s(&image),
        ]);
        let video = dir.join("bg.mp4");
        ff(&[
            "-y",
            "-loglevel",
            "error",
            "-f",
            "lavfi",
            "-i",
            "color=c=0x2040E0:s=320x180:r=30:d=1",
            "-pix_fmt",
            "yuv420p",
            &s(&video),
        ]);

        let mut p = Project::default();
        p.add(clip.clone(), probe(&clip).unwrap());
        let detected = detect(&p.clips[0], 1.0).unwrap();
        assert!(
            near(
                [detected[0] as i32, detected[1] as i32, detected[2] as i32],
                [0, 177, 64],
                12
            ),
            "{detected:?}"
        );

        let backgrounds = [
            (KeyBackground::Color([0, 0, 255, 255]), [0, 0, 255]),
            (KeyBackground::Image(image), [0xE0, 0xC0, 0x20]),
            (
                KeyBackground::Video {
                    path: video,
                    duration: 1.0,
                },
                [0x20, 0x40, 0xE0],
            ),
        ];
        let enc = encoder::detect().unwrap();
        for (bg, want) in backgrounds {
            p.clips[0].key = Some(ChromaKey {
                color: detected,
                background: bg.clone(),
                ..ChromaKey::default()
            });
            p.touch();
            let out = dir.join("keyed.mp4");
            let st = command("ffmpeg")
                .args(build_args(&p, &out, enc))
                .stdout(std::process::Stdio::null())
                .status()
                .unwrap();
            assert!(st.success(), "{bg:?}");
            let d = probe(&out).unwrap().duration;
            assert!((d - 2.0).abs() < 0.1, "{bg:?}: length {d}");
            let frame = command("ffmpeg")
                .args(["-loglevel", "error", "-ss", "1.5", "-i"])
                .arg(&out)
                .args(["-frames:v", "1", "-f", "rawvideo", "-pix_fmt", "rgb24", "-"])
                .output()
                .unwrap()
                .stdout;
            let (corner, centre) = (
                rgb_at(&frame, 640, 30, 30, 3),
                rgb_at(&frame, 640, 320, 180, 3),
            );
            eprintln!("{bg:?}: export corner {corner:?}, centre {centre:?}");
            assert!(near(corner, want, 30), "{bg:?}: corner {corner:?}");
            assert!(
                near(centre, [0xD0, 0x20, 0x20], 30),
                "{bg:?}: centre {centre:?}"
            );

            // The preview decoder uses the same chain.
            let (w, h, _) = export::output_format(&p);
            let look = Look {
                width: w,
                height: h,
                format: OutputFormat::Original,
                fill: Fill::Crop,
            };
            let ctx = eframe::egui::Context::default();
            let stream =
                VideoStream::start(&p.clips[0], 0.0, 1.5, p.revision, true, look, ctx).unwrap();
            let t = Instant::now();
            let img = loop {
                if let Poll::Frame(f) = stream.poll() {
                    break f.image;
                }
                assert!(
                    t.elapsed() < Duration::from_secs(10),
                    "{bg:?}: no preview frame"
                );
                std::thread::sleep(Duration::from_millis(5));
            };
            let [pw, ph] = img.size;
            let raw = img.as_raw();
            let pc = rgb_at(raw, pw, pw * 30 / 640, ph * 30 / 360, 4);
            let pm = rgb_at(raw, pw, pw / 2, ph / 2, 4);
            eprintln!("{bg:?}: preview corner {pc:?}, centre {pm:?}");
            assert!(near(pc, want, 30), "{bg:?}: preview corner {pc:?}");
            assert!(
                near(pm, [0xD0, 0x20, 0x20], 30),
                "{bg:?}: preview centre {pm:?}"
            );
        }
    }
}
