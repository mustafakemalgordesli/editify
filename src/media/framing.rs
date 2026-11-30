//! Output shape (Original / 9:16 / 1:1 / 16:9) and how each clip is fitted
//! into it. The same ffmpeg filter chain is used for exports and for the
//! preview decoder, so the preview shows exactly what will be exported.

use serde::{Deserialize, Serialize};

use crate::i18n::l;
use crate::project::Clip;
use crate::util::num;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum OutputFormat {
    /// Same shape as the first clip.
    #[default]
    Original,
    /// 9:16 for Reels, Shorts and TikTok.
    Vertical,
    Square,
    /// 16:9 for YouTube and presentations.
    Landscape,
}

impl OutputFormat {
    pub const ALL: [OutputFormat; 4] = [
        Self::Original,
        Self::Vertical,
        Self::Square,
        Self::Landscape,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::Original => l("Orijinal", "Original"),
            Self::Vertical => l(
                "9:16 Dikey (Reels, Shorts)",
                "9:16 Vertical (Reels, Shorts)",
            ),
            Self::Square => l("1:1 Kare", "1:1 Square"),
            Self::Landscape => l("16:9 Yatay", "16:9 Landscape"),
        }
    }

    pub fn short_label(self) -> &'static str {
        match self {
            Self::Original => l("Orijinal", "Original"),
            Self::Vertical => "9:16",
            Self::Square => "1:1",
            Self::Landscape => "16:9",
        }
    }

    /// Fixed output size, or `None` to follow the first clip.
    pub fn size(self) -> Option<(u32, u32)> {
        match self {
            Self::Original => None,
            Self::Vertical => Some((1080, 1920)),
            Self::Square => Some((1080, 1080)),
            Self::Landscape => Some((1920, 1080)),
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Fill {
    /// Zoom to fill the frame; the clip's framing picks the visible part.
    #[default]
    Crop,
    /// Show the whole clip over a blurred, zoomed copy of itself.
    Blur,
}

impl Fill {
    pub fn label(self) -> &'static str {
        match self {
            Self::Crop => l("Kırp ve doldur", "Crop to fill"),
            Self::Blur => l("Bulanık arka plan", "Blurred background"),
        }
    }
}

fn even(v: f64) -> u32 {
    ((v / 2.0).round() as u32 * 2).max(2)
}

/// Whether a clip in this setup is cropped (so its framing matters).
pub fn is_cropped(format: OutputFormat, fill: Fill) -> bool {
    format != OutputFormat::Original && fill == Fill::Crop
}

/// The filters that turn a clip's (rotated) frames into a `w`x`h` frame.
/// `tag` keeps internal pad labels unique when several clips share one graph.
/// `fps` and `offset` (seconds into the clip where the stream starts) are
/// only used for a green/blue screen clip's new background.
#[allow(clippy::too_many_arguments)]
pub fn video_chain(
    clip: &Clip,
    w: u32,
    h: u32,
    format: OutputFormat,
    fill: Fill,
    tag: &str,
    fps: f64,
    offset: f64,
) -> String {
    let mut chain = shape_chain(clip, w, h, format, fill, tag, fps, offset);
    if let Some(m) = motion_chain(clip, w, h, offset) {
        chain = format!("{m},{chain}");
    }
    // The colour look goes first (a keyed clip gets it after keying, inside
    // `shape_chain`); the vignette darkens the finished frame's corners.
    if clip.key.is_none()
        && let Some(grade) = clip.grade.yuv_filter()
    {
        chain = format!("{grade},{chain}");
    }
    // Effects work on the finished frame, before the vignette.
    if let Some(fx) = crate::media::effects::chain(&clip.effects, w, h, offset, tag) {
        chain.push(',');
        chain.push_str(&fx);
    }
    if let Some(v) = clip.grade.vignette_filter() {
        chain.push(',');
        chain.push_str(&v);
    }
    chain
}

#[allow(clippy::too_many_arguments)]
fn shape_chain(
    clip: &Clip,
    w: u32,
    h: u32,
    format: OutputFormat,
    fill: Fill,
    tag: &str,
    fps: f64,
    offset: f64,
) -> String {
    if let Some(key) = &clip.key {
        // Keyed clip: fit it (transparent where letterboxed) over the new background.
        let fit = if is_cropped(format, fill) {
            crop_chain(clip, w, h)
        } else {
            format!(
                "scale={w}:{h}:force_original_aspect_ratio=decrease,\
                 pad={w}:{h}:(ow-iw)/2:(oh-ih)/2:color=black@0"
            )
        };
        let mut keyed = key.key_filters();
        // The look applies to the person, not to the new background.
        if let Some(lut) = clip.grade.lut_filter() {
            keyed.push(',');
            keyed.push_str(&lut);
        }
        return format!(
            "{keyed},{fit}[{tag}kf];{};[{tag}kb][{tag}kf]overlay=format=auto:shortest=1",
            key.background_source(w, h, fps, offset, &format!("{tag}kb"))
        );
    }
    if format == OutputFormat::Original {
        // Letterbox clips whose shape differs from the first one.
        return format!(
            "scale={w}:{h}:force_original_aspect_ratio=decrease,pad={w}:{h}:(ow-iw)/2:(oh-ih)/2:color=black"
        );
    }
    match fill {
        Fill::Crop => crop_chain(clip, w, h),
        Fill::Blur => {
            // Blur a small copy and scale it back up: same look, a fraction of the work.
            let (bw, bh) = (even(w as f64 / 8.0), even(h as f64 / 8.0));
            format!(
                "split[{tag}f][{tag}b];\
                 [{tag}b]scale={bw}:{bh}:force_original_aspect_ratio=increase,crop={bw}:{bh},\
                 gblur=sigma=6,scale={w}:{h}[{tag}bg];\
                 [{tag}f]scale={w}:{h}:force_original_aspect_ratio=decrease[{tag}fg];\
                 [{tag}bg][{tag}fg]overlay=(W-w)/2:(H-h)/2"
            )
        }
    }
}

/// Scales the clip to cover `w`x`h` and crops the overflow by its framing.
fn crop_chain(clip: &Clip, w: u32, h: u32) -> String {
    // framing -1..1 maps to the left/top .. right/bottom edge of the overflow.
    let px = ((clip.framing.0 + 1.0) / 2.0).clamp(0.0, 1.0);
    let py = ((clip.framing.1 + 1.0) / 2.0).clamp(0.0, 1.0);
    format!(
        "scale={w}:{h}:force_original_aspect_ratio=increase,crop={w}:{h}:(iw-ow)*{}:(ih-oh)*{}",
        num(px as f64),
        num(py as f64)
    )
}

/// Slow movement over a clip ("Ken Burns"), mostly for photos.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Motion {
    #[default]
    None,
    ZoomIn,
    ZoomOut,
    PanLeft,
    PanRight,
}

impl Motion {
    pub const ALL: [Motion; 5] = [
        Self::None,
        Self::ZoomIn,
        Self::ZoomOut,
        Self::PanLeft,
        Self::PanRight,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::None => l("Yok", "None"),
            Self::ZoomIn => l("Yakınlaş", "Zoom in"),
            Self::ZoomOut => l("Uzaklaş", "Zoom out"),
            Self::PanLeft => l("Sola kaydır", "Pan left"),
            Self::PanRight => l("Sağa kaydır", "Pan right"),
        }
    }
}

/// How much a moving clip is enlarged at most.
const MOTION_ZOOM: f64 = 0.15;

/// Filters for a clip's motion, and for photos a downscale to a sensible
/// working size first (a 12 MP photo would otherwise be scaled every frame).
/// `offset` is where in the clip (seconds) the stream starts.
fn motion_chain(clip: &Clip, w: u32, h: u32, offset: f64) -> Option<String> {
    let (cw, ch) = clip.display_size();
    let mut parts = Vec::new();
    let (mut pw, mut ph) = (cw, ch);
    if clip.info.still {
        // Keep 25 % more than the output needs, so zooming stays sharp.
        let s = (w as f64 / cw as f64).max(h as f64 / ch as f64) * (1.0 + MOTION_ZOOM) * 1.1;
        if s < 1.0 {
            (pw, ph) = (even(cw as f64 * s), even(ch as f64 * s));
            parts.push(format!("scale={pw}:{ph}"));
        }
    }
    let len = clip.timeline_len().max(0.04);
    let p = format!("clip((t+{})/{},0,1)", num(offset), num(len));
    let z = num(MOTION_ZOOM);
    let grow = |k: &str| {
        format!(
            "scale=w='trunc({pw}*(1+{z}*{k})/2)*2':h='trunc({ph}*(1+{z}*{k})/2)*2':eval=frame,\
             crop={pw}:{ph}:(iw-ow)/2:(ih-oh)/2"
        )
    };
    match clip.motion {
        Motion::None => {}
        Motion::ZoomIn => parts.push(grow(&p)),
        Motion::ZoomOut => parts.push(grow(&format!("(1-{p})"))),
        Motion::PanLeft | Motion::PanRight => {
            let (sw, sh) = (
                even(pw as f64 * (1.0 + MOTION_ZOOM)),
                even(ph as f64 * (1.0 + MOTION_ZOOM)),
            );
            // Panning left: the picture moves left, so the window moves right.
            let x = if clip.motion == Motion::PanLeft {
                format!("(iw-ow)*{p}")
            } else {
                format!("(iw-ow)*(1-{p})")
            };
            parts.push(format!(
                "scale={sw}:{sh},crop={pw}:{ph}:x='{x}':y=(ih-oh)/2"
            ));
        }
    }
    (!parts.is_empty()).then(|| parts.join(","))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::media::probe::MediaInfo;
    use crate::project::Project;

    fn clip() -> Clip {
        let mut p = Project::default();
        p.add(
            "a.mp4".into(),
            MediaInfo {
                duration: 5.0,
                width: 1920,
                height: 1080,
                fps: 30.0,
                has_audio: true,
                hdr: None,
                still: false,
            },
        );
        p.clips.remove(0)
    }

    #[test]
    fn crop_follows_framing() {
        let mut c = clip();
        let centre = video_chain(
            &c,
            1080,
            1920,
            OutputFormat::Vertical,
            Fill::Crop,
            "0",
            30.0,
            0.0,
        );
        assert!(
            centre.contains("crop=1080:1920:(iw-ow)*0.5:(ih-oh)*0.5"),
            "{centre}"
        );
        c.framing = (-1.0, 0.0);
        assert!(
            video_chain(
                &c,
                1080,
                1920,
                OutputFormat::Vertical,
                Fill::Crop,
                "0",
                30.0,
                0.0
            )
            .contains("(iw-ow)*0:")
        );
        c.framing = (1.0, 0.0);
        assert!(
            video_chain(
                &c,
                1080,
                1920,
                OutputFormat::Vertical,
                Fill::Crop,
                "0",
                30.0,
                0.0
            )
            .contains("(iw-ow)*1:")
        );
    }

    #[test]
    fn blur_uses_tagged_labels_and_original_letterboxes() {
        let c = clip();
        let b = video_chain(
            &c,
            1080,
            1920,
            OutputFormat::Vertical,
            Fill::Blur,
            "3",
            30.0,
            0.0,
        );
        assert!(
            b.starts_with("split[3f][3b];")
                && b.contains("gblur")
                && b.ends_with("overlay=(W-w)/2:(H-h)/2")
        );
        assert!(
            video_chain(
                &c,
                1920,
                1080,
                OutputFormat::Original,
                Fill::Blur,
                "0",
                30.0,
                0.0
            )
            .contains("pad=1920:1080")
        );
        assert!(is_cropped(OutputFormat::Vertical, Fill::Crop));
        assert!(!is_cropped(OutputFormat::Original, Fill::Crop));
        assert!(!is_cropped(OutputFormat::Square, Fill::Blur));
    }
}

#[cfg(test)]
mod photo_e2e {
    use super::*;
    use crate::media::decoder::{Look, Poll, VideoStream};
    use crate::media::encoder;
    use crate::media::export::{build_args, output_format};
    use crate::media::probe::probe;
    use crate::media::transition::{Transition, TransitionKind};
    use crate::project::Project;
    use crate::util::command;
    use std::path::Path;
    use std::time::{Duration, Instant};

    fn frame(video: &Path, t: f64, w: usize, h: usize) -> Vec<u8> {
        let out = command("ffmpeg")
            .args(["-loglevel", "error", "-ss", &t.to_string(), "-i"])
            .arg(video)
            .args(["-frames:v", "1", "-f", "rawvideo", "-pix_fmt", "rgb24", "-"])
            .output()
            .unwrap()
            .stdout;
        assert_eq!(out.len(), w * h * 3);
        out
    }

    fn mean_diff(a: &[u8], b: &[u8]) -> f64 {
        a.iter()
            .zip(b)
            .map(|(x, y)| (*x as f64 - *y as f64).abs())
            .sum::<f64>()
            / a.len() as f64
    }

    /// A photo with a slow zoom, a crossfade, then a video clip: right length,
    /// the photo moves, and the preview shows what the export shows:
    /// `cargo test -- --ignored photo_clips`.
    #[test]
    #[ignore]
    fn photo_clips_export_and_preview() {
        let dir = std::env::temp_dir().join("editify_photos");
        std::fs::create_dir_all(&dir).unwrap();
        let photo = dir.join("photo.jpg");
        assert!(
            command("ffmpeg")
                .args([
                    "-y",
                    "-loglevel",
                    "error",
                    "-f",
                    "lavfi",
                    "-i",
                    "testsrc2=s=2400x1600",
                    "-frames:v",
                    "1"
                ])
                .arg(&photo)
                .status()
                .unwrap()
                .success()
        );
        let video = dir.join("v.mp4");
        assert!(
            command("ffmpeg")
                .args([
                    "-y",
                    "-loglevel",
                    "error",
                    "-f",
                    "lavfi",
                    "-i",
                    "testsrc=s=1280x720:r=30:d=2",
                    "-f",
                    "lavfi",
                    "-i",
                    "sine=d=2",
                    "-shortest",
                    "-pix_fmt",
                    "yuv420p"
                ])
                .arg(&video)
                .status()
                .unwrap()
                .success()
        );
        let mut p = Project::default();
        p.format = OutputFormat::Landscape; // 1920x1080
        p.add(photo.clone(), probe(&photo).unwrap());
        p.add(video.clone(), probe(&video).unwrap());
        assert!(p.clips[0].info.still);
        p.clips[0].motion = Motion::ZoomIn;
        p.clips[0].transition = Transition {
            kind: TransitionKind::Fade,
            duration: 0.6,
            ..Default::default()
        };
        assert!((p.duration() - 5.0).abs() < 1e-9);

        let out = dir.join("slideshow.mp4");
        let st = command("ffmpeg")
            .args(build_args(&p, &out, encoder::detect().unwrap()))
            .stdout(std::process::Stdio::null())
            .status()
            .unwrap();
        assert!(st.success());
        let info = probe(&out).unwrap();
        assert!(
            (info.duration - 5.0).abs() < 0.1,
            "length {}",
            info.duration
        );
        assert!(
            info.has_audio,
            "the photo gets silence, the video its sound"
        );
        let (w, h) = (1920, 1080);
        let (a, b) = (frame(&out, 0.2, w, h), frame(&out, 2.4, w, h));
        let moved = mean_diff(&a, &b);
        eprintln!("photo zoom changes the picture by {moved:.1} per channel");
        assert!(moved > 3.0, "the photo should move");

        // Preview of the same moment, scaled to the export size for comparison.
        let (ow, oh, _) = output_format(&p);
        let look = Look {
            width: ow,
            height: oh,
            format: p.format,
            fill: p.fill,
        };
        let ctx = eframe::egui::Context::default();
        let s = VideoStream::start(&p.clips[0], 0.0, 1.0, p.revision, true, look, ctx).unwrap();
        let t = Instant::now();
        let img = loop {
            if let Poll::Frame(f) = s.poll() {
                break f.image;
            }
            assert!(t.elapsed() < Duration::from_secs(10), "no preview frame");
            std::thread::sleep(Duration::from_millis(5));
        };
        let [pw, ph] = img.size;
        let exp = frame(&out, 1.0, w, h);
        // Compare a grid of points (preview is smaller).
        let mut diff = 0.0;
        let mut n = 0.0;
        for gy in 1..10 {
            for gx in 1..16 {
                let (px, py) = (gx * pw / 16, gy * ph / 10);
                let (ex, ey) = (gx * w / 16, gy * h / 10);
                let pi = (py * pw + px) * 4;
                let ei = (ey * w + ex) * 3;
                for k in 0..3 {
                    diff += (img.as_raw()[pi + k] as f64 - exp[ei + k] as f64).abs();
                    n += 1.0;
                }
            }
        }
        let diff = diff / n;
        eprintln!("preview vs export at 1.0 s: mean difference {diff:.1}");
        assert!(diff < 20.0, "preview and export differ by {diff:.1}");
    }
}
