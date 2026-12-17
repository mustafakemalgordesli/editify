//! Export resolution, quality and frame rate, with one-click presets.
//! The preview always works at the project's own size; only the export
//! is scaled, so these settings never slow down editing.

use serde::{Deserialize, Serialize};

use crate::i18n::l;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Resolution {
    /// The project's own size (format, or the first clip).
    #[default]
    Original,
    P720,
    P1080,
    P2160,
}

impl Resolution {
    pub const ALL: [Resolution; 4] = [Self::Original, Self::P720, Self::P1080, Self::P2160];

    pub fn label(self) -> &'static str {
        match self {
            Self::Original => l("Orijinal", "Original"),
            Self::P720 => "720p",
            Self::P1080 => "1080p",
            Self::P2160 => "4K",
        }
    }

    /// Length of the frame's short side, if fixed.
    fn short_side(self) -> Option<u32> {
        match self {
            Self::Original => None,
            Self::P720 => Some(720),
            Self::P1080 => Some(1080),
            Self::P2160 => Some(2160),
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Quality {
    Small,
    #[default]
    Balanced,
    High,
}

impl Quality {
    pub const ALL: [Quality; 3] = [Self::Small, Self::Balanced, Self::High];

    pub fn label(self) -> &'static str {
        match self {
            Self::Small => l("Küçük dosya", "Small file"),
            Self::Balanced => l("Dengeli", "Balanced"),
            Self::High => l("Yüksek", "High"),
        }
    }

    /// H.264 bits per pixel per frame.
    pub fn bits_per_pixel(self) -> f64 {
        match self {
            Self::Small => 0.06,
            Self::Balanced => 0.12,
            Self::High => 0.2,
        }
    }

    /// x264's constant-quality setting (developer builds only).
    pub fn crf(self) -> u32 {
        match self {
            Self::Small => 26,
            Self::Balanced => 20,
            Self::High => 17,
        }
    }
}

/// What the export is encoded as.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Codec {
    /// MP4 with H.264 video: plays everywhere.
    #[default]
    H264,
    /// MP4 with H.265 (HEVC) video: about 40 % smaller at the same quality.
    Hevc,
    /// An animated GIF: no sound, small and capped at 15 fps.
    Gif,
}

/// GIF frame rate cap.
pub const GIF_MAX_FPS: f64 = 15.0;

impl Codec {
    pub const ALL: [Codec; 3] = [Self::H264, Self::Hevc, Self::Gif];

    pub fn label(self) -> &'static str {
        match self {
            Self::H264 => "MP4 (H.264)",
            Self::Hevc => "MP4 (HEVC)",
            Self::Gif => "GIF",
        }
    }

    pub fn hint(self) -> &'static str {
        match self {
            Self::H264 => l(
                "Her yerde oynar (önerilen)",
                "Plays everywhere (recommended)",
            ),
            Self::Hevc => l(
                "Aynı kalitede ~%40 daha küçük dosya; eski cihazlar oynatamayabilir",
                "About 40% smaller at the same quality; older devices may not play it",
            ),
            Self::Gif => l(
                "Sessiz, döngülü animasyon; en fazla 15 fps, uzun kenar kaliteye göre 480–800 px",
                "Silent looping animation; up to 15 fps, long side 480–800 px by quality",
            ),
        }
    }

    pub fn extension(self) -> &'static str {
        match self {
            Self::Gif => "gif",
            _ => "mp4",
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum FrameRate {
    /// The first clip's frame rate.
    #[default]
    Original,
    F24,
    F30,
    F60,
}

impl FrameRate {
    pub const ALL: [FrameRate; 4] = [Self::Original, Self::F24, Self::F30, Self::F60];

    pub fn label(self) -> &'static str {
        match self {
            Self::Original => l("Orijinal", "Original"),
            Self::F24 => "24 fps",
            Self::F30 => "30 fps",
            Self::F60 => "60 fps",
        }
    }

    fn fps(self) -> Option<f64> {
        match self {
            Self::Original => None,
            Self::F24 => Some(24.0),
            Self::F30 => Some(30.0),
            Self::F60 => Some(60.0),
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct ExportSettings {
    pub resolution: Resolution,
    pub quality: Quality,
    pub frame_rate: FrameRate,
    pub codec: Codec,
    /// Constant quality on x264's CRF scale (0 best .. 51 worst; 18–23 is
    /// typical). Overrides `quality`. Encoders without a CRF mode (the
    /// platform hardware encoders) get the bitrate that CRF value gives.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub crf: Option<u8>,
    /// Loudness target in LUFS (YouTube: -14). The sound is measured in a
    /// first pass and normalised in the second (ffmpeg loudnorm, true peak
    /// -1.5 dBTP). Off when not set.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub loudness_lufs: Option<i8>,
}

/// CRF values accepted (x264's scale).
pub const CRF_RANGE: std::ops::RangeInclusive<u8> = 0..=51;
/// Loudness targets accepted, in LUFS.
pub const LOUDNESS_RANGE: std::ops::RangeInclusive<i8> = -40..=-5;
/// The true-peak ceiling used with a loudness target, in dBTP.
pub const TRUE_PEAK: f64 = -1.5;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Preset {
    WhatsApp,
    Social,
    YouTube,
}

impl Preset {
    pub const ALL: [Preset; 3] = [Self::WhatsApp, Self::Social, Self::YouTube];

    pub fn label(self) -> &'static str {
        match self {
            Self::WhatsApp => "WhatsApp",
            Self::Social => "Instagram / TikTok",
            Self::YouTube => "YouTube",
        }
    }

    pub fn hint(self) -> &'static str {
        match self {
            Self::WhatsApp => l("720p, küçük dosya, 30 fps", "720p, small file, 30 fps"),
            Self::Social => l(
                "1080p, yüksek kalite, 30 fps (dikey için Format → 9:16)",
                "1080p, high quality, 30 fps (for vertical use Format → 9:16)",
            ),
            Self::YouTube => l(
                "1080p, yüksek kalite, orijinal fps",
                "1080p, high quality, original fps",
            ),
        }
    }

    pub fn settings(self) -> ExportSettings {
        match self {
            Self::WhatsApp => ExportSettings {
                resolution: Resolution::P720,
                quality: Quality::Small,
                frame_rate: FrameRate::F30,
                codec: Codec::H264,
                ..ExportSettings::default()
            },
            Self::Social => ExportSettings {
                resolution: Resolution::P1080,
                quality: Quality::High,
                frame_rate: FrameRate::F30,
                codec: Codec::H264,
                ..ExportSettings::default()
            },
            Self::YouTube => ExportSettings {
                resolution: Resolution::P1080,
                quality: Quality::High,
                frame_rate: FrameRate::Original,
                codec: Codec::H264,
                ..ExportSettings::default()
            },
        }
    }
}

/// HEVC's bitrate relative to H.264 for the same quality.
const HEVC_SAVING: f64 = 0.6;

fn even(v: f64) -> u32 {
    (((v / 2.0).round() as u32) * 2).max(2)
}

impl ExportSettings {
    /// The export size and frame rate for a project whose own size is
    /// `w`x`h` at `fps`: scaled so the short side matches the resolution.
    pub fn apply(&self, (w, h, fps): (u32, u32, f64)) -> (u32, u32, f64) {
        let (w, h) = match self.resolution.short_side() {
            Some(s) => {
                let k = s as f64 / w.min(h) as f64;
                (even(w as f64 * k), even(h as f64 * k))
            }
            None => (w, h),
        };
        let fps = self.frame_rate.fps().unwrap_or(fps);
        if self.codec != Codec::Gif {
            return (w, h, fps);
        }
        // GIFs stay small: a capped long side (never larger) and frame rate.
        let long = match self.quality {
            Quality::Small => 480.0,
            Quality::Balanced => 640.0,
            Quality::High => 800.0,
        };
        let k = (long / w.max(h) as f64).min(1.0);
        (even(w as f64 * k), even(h as f64 * k), fps.min(GIF_MAX_FPS))
    }

    /// Whether this makes the picture larger than the project's own size.
    pub fn upscales(&self, (w, h, _): (u32, u32, f64)) -> bool {
        self.resolution.short_side().is_some_and(|s| s > w.min(h))
    }

    /// The video bitrate for a `w`x`h` export at `fps`, in kbit/s.
    pub fn video_kbps(&self, w: u32, h: u32, fps: f64) -> u32 {
        let mut bps = w as f64 * h as f64 * fps.clamp(1.0, 120.0) * self.bits_per_pixel();
        if self.codec == Codec::Hevc {
            bps *= HEVC_SAVING;
        }
        ((bps / 1000.0) as u32).clamp(800, 60_000)
    }

    /// Estimated file size in bytes for `seconds` of video (plus 192 kbit/s
    /// audio). An upper bound: encoders spend fewer bits on simple pictures.
    pub fn estimated_bytes(&self, (w, h, fps): (u32, u32, f64), seconds: f64) -> u64 {
        if self.codec == Codec::Gif {
            // Palette GIFs land around a third of a byte per pixel per frame.
            return (w as f64 * h as f64 * fps * seconds.max(0.0) * 0.35) as u64;
        }
        let kbps = self.video_kbps(w, h, fps) as f64 + 192.0;
        (kbps * 1000.0 / 8.0 * seconds.max(0.0)) as u64
    }

    /// H.264 bits per pixel per frame: from `crf` if set (CRF 20 is
    /// Balanced, and every 6 steps halves or doubles the bitrate, as with
    /// x264), else from `quality`.
    pub fn bits_per_pixel(&self) -> f64 {
        match self.crf {
            Some(crf) => {
                Quality::Balanced.bits_per_pixel() * 2f64.powf((20.0 - crf.min(51) as f64) / 6.0)
            }
            None => self.quality.bits_per_pixel(),
        }
    }

    /// x264's CRF for these settings.
    pub fn x264_crf(&self) -> u32 {
        self.crf.map_or(self.quality.crf(), |c| c.min(51) as u32)
    }

    /// The loudness target, if normalising applies (never for GIFs).
    pub fn loudness_target(&self) -> Option<f64> {
        self.loudness_lufs
            .filter(|_| self.codec != Codec::Gif)
            .map(|l| l.clamp(*LOUDNESS_RANGE.start(), *LOUDNESS_RANGE.end()) as f64)
    }

    /// Checks `crf` and `loudness_lufs` are in range.
    pub fn validate(&self) -> Result<(), String> {
        if let Some(c) = self.crf
            && !CRF_RANGE.contains(&c)
        {
            return Err(format!("crf must be 0..51 (got {c})"));
        }
        if let Some(l) = self.loudness_lufs
            && !LOUDNESS_RANGE.contains(&l)
        {
            return Err(format!("loudness_lufs must be -40..-5 (got {l})"));
        }
        Ok(())
    }

    /// The preset these settings match, if any.
    pub fn preset(&self) -> Option<Preset> {
        Preset::ALL.into_iter().find(|p| p.settings() == *self)
    }
}

/// "12 MB", "1.4 GB".
pub fn human_size(bytes: u64) -> String {
    let mb = bytes as f64 / 1_000_000.0;
    if mb >= 1000.0 {
        format!("{:.1} GB", mb / 1000.0)
    } else if mb >= 10.0 {
        format!("{mb:.0} MB")
    } else {
        format!("{mb:.1} MB")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scales_by_the_short_side() {
        let s = |resolution| ExportSettings {
            resolution,
            ..ExportSettings::default()
        };
        assert_eq!(
            s(Resolution::Original).apply((1920, 1080, 25.0)),
            (1920, 1080, 25.0)
        );
        assert_eq!(
            s(Resolution::P720).apply((1920, 1080, 25.0)),
            (1280, 720, 25.0)
        );
        assert_eq!(
            s(Resolution::P720).apply((1080, 1920, 30.0)),
            (720, 1280, 30.0)
        );
        assert_eq!(
            s(Resolution::P2160).apply((1920, 1080, 30.0)),
            (3840, 2160, 30.0)
        );
        // Odd shapes stay even.
        assert_eq!(
            s(Resolution::P720).apply((1000, 562, 30.0)),
            (1282, 720, 30.0)
        );
        assert!(s(Resolution::P2160).upscales((1920, 1080, 30.0)));
        assert!(!s(Resolution::P720).upscales((1920, 1080, 30.0)));
        let fps = ExportSettings {
            frame_rate: FrameRate::F60,
            ..ExportSettings::default()
        };
        assert_eq!(fps.apply((1280, 720, 29.97)).2, 60.0);
    }

    #[test]
    fn quality_sets_bitrate_and_size() {
        let q = |quality| ExportSettings {
            quality,
            ..ExportSettings::default()
        };
        // Balanced keeps the earlier default: ~7.5 Mbit/s for 1080p30.
        assert_eq!(q(Quality::Balanced).video_kbps(1920, 1080, 30.0), 7464);
        assert!(q(Quality::Small).video_kbps(1920, 1080, 30.0) < 4000);
        assert!(q(Quality::High).video_kbps(1920, 1080, 30.0) > 12000);
        // 60 s at ~7.66 Mbit/s ≈ 57 MB.
        let bytes = q(Quality::Balanced).estimated_bytes((1920, 1080, 30.0), 60.0);
        assert_eq!(human_size(bytes), "57 MB");
        assert_eq!(human_size(2_345_000), "2.3 MB");
        assert_eq!(human_size(1_400_000_000), "1.4 GB");
    }

    #[test]
    fn crf_sets_x264_and_the_bitrate_of_other_encoders() {
        let crf = |c| ExportSettings {
            crf: Some(c),
            ..ExportSettings::default()
        };
        let balanced = ExportSettings::default();
        assert_eq!(
            crf(20).video_kbps(1920, 1080, 30.0),
            balanced.video_kbps(1920, 1080, 30.0)
        );
        assert_eq!(crf(20).x264_crf(), 20);
        assert_eq!(
            crf(14).video_kbps(1920, 1080, 30.0),
            2 * balanced.video_kbps(1920, 1080, 30.0) + 1
        );
        assert!(crf(26).video_kbps(1920, 1080, 30.0) < balanced.video_kbps(1920, 1080, 30.0));
        assert!(crf(52).validate().is_err() && crf(18).validate().is_ok());
        let loud = ExportSettings {
            loudness_lufs: Some(-14),
            ..ExportSettings::default()
        };
        assert_eq!(loud.loudness_target(), Some(-14.0));
        assert_eq!(
            ExportSettings {
                codec: Codec::Gif,
                ..loud
            }
            .loudness_target(),
            None
        );
        assert!(
            ExportSettings {
                loudness_lufs: Some(0),
                ..loud
            }
            .validate()
            .is_err()
        );
        // Saved files without the new fields read as off.
        let old: ExportSettings = serde_json::from_str(r#"{"quality":"High"}"#).unwrap();
        assert_eq!((old.crf, old.loudness_lufs), (None, None));
    }

    #[test]
    fn presets_are_recognised() {
        for p in Preset::ALL {
            assert_eq!(p.settings().preset(), Some(p));
        }
        assert_eq!(ExportSettings::default().preset(), None);
    }

    #[test]
    fn hevc_and_gif_settings() {
        let hevc = ExportSettings {
            codec: Codec::Hevc,
            ..ExportSettings::default()
        };
        let h264 = ExportSettings::default();
        assert!(hevc.video_kbps(1920, 1080, 30.0) < h264.video_kbps(1920, 1080, 30.0));
        assert_eq!(hevc.apply((1920, 1080, 30.0)), (1920, 1080, 30.0));

        let gif = ExportSettings {
            codec: Codec::Gif,
            ..ExportSettings::default()
        };
        assert_eq!(gif.apply((1920, 1080, 30.0)), (640, 360, 15.0));
        assert_eq!(gif.apply((1080, 1920, 24.0)), (360, 640, 15.0));
        // Small sources aren't enlarged; low frame rates stay.
        assert_eq!(gif.apply((320, 240, 10.0)), (320, 240, 10.0));
        assert_eq!(Codec::Gif.extension(), "gif");
        // Old project files without a codec read as H.264.
        let old: ExportSettings =
            serde_json::from_str(r#"{"resolution":"P720","quality":"Small","frame_rate":"F30"}"#)
                .unwrap();
        assert_eq!(old.codec, Codec::H264);
    }

    /// Presets change the exported size, frame rate and bitrate:
    /// `cargo test -- --ignored export_presets`.
    #[test]
    #[ignore]
    fn export_presets_produce_the_promised_files() {
        use crate::media::encoder;
        use crate::media::export::build_args;
        use crate::media::probe::probe;
        use crate::project::Project;
        use crate::util::command;
        let dir = std::env::temp_dir().join("editify_export_settings");
        std::fs::create_dir_all(&dir).unwrap();
        let src = dir.join("hd.mp4");
        assert!(
            command("ffmpeg")
                .args([
                    "-y",
                    "-loglevel",
                    "error",
                    "-f",
                    "lavfi",
                    "-i",
                    "testsrc2=s=1920x1080:r=25:d=3",
                    "-f",
                    "lavfi",
                    "-i",
                    "sine=frequency=440:duration=3",
                    "-shortest",
                    "-pix_fmt",
                    "yuv420p"
                ])
                .arg(&src)
                .status()
                .unwrap()
                .success()
        );
        let mut p = Project::default();
        p.add(src.clone(), probe(&src).unwrap());
        let enc = encoder::detect().unwrap();
        let mut sizes = Vec::new();
        for (preset, want) in [
            (Preset::WhatsApp, (1280, 720, 30.0)),
            (Preset::YouTube, (1920, 1080, 25.0)),
        ] {
            p.export = preset.settings();
            let out = dir.join(format!("{preset:?}.mp4"));
            let st = command("ffmpeg")
                .args(build_args(&p, &out, enc))
                .stdout(std::process::Stdio::null())
                .status()
                .unwrap();
            assert!(st.success());
            let info = probe(&out).unwrap();
            assert_eq!((info.width, info.height), (want.0, want.1), "{preset:?}");
            assert!(
                (info.fps - want.2).abs() < 0.1,
                "{preset:?}: {} fps",
                info.fps
            );
            assert!(
                (info.duration - 3.0).abs() < 0.15,
                "{preset:?}: {} s",
                info.duration
            );
            let bytes = std::fs::metadata(&out).unwrap().len();
            let est = p.export.estimated_bytes(want, 3.0);
            eprintln!(
                "{preset:?}: {} (estimated {})",
                human_size(bytes),
                human_size(est)
            );
            sizes.push(bytes);
        }
        assert!(
            sizes[0] * 2 < sizes[1],
            "WhatsApp file should be much smaller: {sizes:?}"
        );
        // Upscaling to 4K works too.
        p.export = ExportSettings {
            resolution: Resolution::P2160,
            ..ExportSettings::default()
        };
        let out = dir.join("4k.mp4");
        assert!(
            command("ffmpeg")
                .args(build_args(&p, &out, enc))
                .stdout(std::process::Stdio::null())
                .status()
                .unwrap()
                .success()
        );
        let info = probe(&out).unwrap();
        assert_eq!((info.width, info.height), (3840, 2160));
    }
}
