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
    // The colour look goes first (a keyed clip gets it after keying, inside
    // `shape_chain`); the vignette darkens the finished frame's corners.
    if clip.key.is_none()
        && let Some(grade) = clip.grade.yuv_filter()
    {
        chain = format!("{grade},{chain}");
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
