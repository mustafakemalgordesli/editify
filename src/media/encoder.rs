//! H.264 encoder selection. The shipped ffmpeg is an LGPL build, so libx264
//! (GPL) is not available there; each platform's built-in encoder is used
//! instead. libx264 remains a fallback for development machines.

use std::process::Stdio;
use std::sync::OnceLock;

use super::export_settings::ExportSettings;
use crate::util::command;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum VideoEncoder {
    /// macOS hardware/software encoder (VideoToolbox).
    VideoToolbox,
    /// Windows Media Foundation encoder.
    MediaFoundation,
    /// Cisco OpenH264 (BSD), available on most LGPL builds.
    OpenH264,
    /// x264 (GPL), only on developer setups such as Homebrew ffmpeg.
    X264,
}

const PRIORITY: [VideoEncoder; 4] = [
    VideoEncoder::VideoToolbox,
    VideoEncoder::MediaFoundation,
    VideoEncoder::OpenH264,
    VideoEncoder::X264,
];

impl VideoEncoder {
    pub fn ffmpeg_name(self) -> &'static str {
        match self {
            Self::VideoToolbox => "h264_videotoolbox",
            Self::MediaFoundation => "h264_mf",
            Self::OpenH264 => "libopenh264",
            Self::X264 => "libx264",
        }
    }

    /// Encoder arguments for an output of `w`x`h` at `fps` and the chosen quality.
    pub fn args(self, w: u32, h: u32, fps: f64, settings: &ExportSettings) -> Vec<String> {
        let mut a = vec!["-c:v".to_string(), self.ffmpeg_name().to_string()];
        let bitrate = format!("{}k", settings.video_kbps(w, h, fps));
        let crf = settings.quality.crf().to_string();
        match self {
            Self::X264 => a.extend(["-preset", "medium", "-crf", &crf].map(String::from)),
            // allow_sw: fall back to the software encoder if the hardware one is busy.
            Self::VideoToolbox => a.extend(
                ["-b:v", &bitrate, "-profile:v", "high", "-allow_sw", "1"].map(String::from),
            ),
            Self::MediaFoundation => {
                a.extend(["-b:v", &bitrate, "-rate_control", "cbr"].map(String::from))
            }
            Self::OpenH264 => a.extend(["-b:v", &bitrate].map(String::from)),
        }
        a.extend(["-pix_fmt", "yuv420p"].map(String::from));
        a
    }
}

fn listed_encoders() -> String {
    command("ffmpeg")
        .args(["-hide_banner", "-encoders"])
        .stderr(Stdio::null())
        .output()
        .map(|o| String::from_utf8_lossy(&o.stdout).into_owned())
        .unwrap_or_default()
}

/// Listed encoders can still fail (e.g. Media Foundation without a usable
/// encoder on a stripped-down Windows), so each candidate does a tiny test encode.
fn works(enc: VideoEncoder) -> bool {
    command("ffmpeg")
        .args([
            "-hide_banner",
            "-nostdin",
            "-loglevel",
            "error",
            "-f",
            "lavfi",
            "-i",
        ])
        .arg("color=c=black:s=320x240:d=0.2")
        .args(enc.args(320, 240, 25.0, &ExportSettings::default()))
        .args(["-f", "null", "-"])
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .map(|s| s.success())
        .unwrap_or(false)
}

fn pick(listed: &str, works: impl Fn(VideoEncoder) -> bool) -> Option<VideoEncoder> {
    PRIORITY
        .into_iter()
        .filter(|e| listed.split_whitespace().any(|w| w == e.ffmpeg_name()))
        .find(|e| works(*e))
}

/// The encoder to use, detected once per run.
pub fn detect() -> Option<VideoEncoder> {
    static CHOICE: OnceLock<Option<VideoEncoder>> = OnceLock::new();
    *CHOICE.get_or_init(|| pick(&listed_encoders(), works))
}

#[cfg(test)]
mod tests {
    use super::*;

    const LIST: &str =
        " V....D libx264  libx264 H.264 / AVC\n V....D h264_videotoolbox VideoToolbox H.264\n";

    #[test]
    fn prefers_platform_encoder_and_skips_broken_ones() {
        assert_eq!(pick(LIST, |_| true), Some(VideoEncoder::VideoToolbox));
        assert_eq!(
            pick(LIST, |e| e != VideoEncoder::VideoToolbox),
            Some(VideoEncoder::X264)
        );
        assert_eq!(pick("nothing here", |_| true), None);
    }

    #[test]
    fn x264_uses_crf_others_bitrate() {
        use crate::media::export_settings::Quality;
        let s = ExportSettings::default();
        let x = VideoEncoder::X264.args(1280, 720, 30.0, &s);
        assert!(x.contains(&"-crf".to_string()) && !x.contains(&"-b:v".to_string()));
        let vt = VideoEncoder::VideoToolbox.args(1280, 720, 30.0, &s);
        assert_eq!(&vt[..2], ["-c:v", "h264_videotoolbox"]);
        assert!(vt.contains(&"3317k".to_string()), "{vt:?}");
        let small = ExportSettings {
            quality: Quality::Small,
            ..s
        };
        let vt = VideoEncoder::VideoToolbox.args(1280, 720, 30.0, &small);
        assert!(vt.contains(&"1658k".to_string()), "{vt:?}");
    }
}
