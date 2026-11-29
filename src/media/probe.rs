use std::path::Path;

use anyhow::{Context, Result, bail};
use serde::Deserialize;

use super::color::Transfer;
use crate::i18n::l;
use crate::util::command;

#[derive(Clone, Debug, PartialEq)]
pub struct MediaInfo {
    pub duration: f64,
    /// Display size, after any rotation metadata is applied (ffmpeg autorotates on decode).
    pub width: u32,
    pub height: u32,
    pub fps: f64,
    pub has_audio: bool,
    /// HDR transfer (HLG/PQ) when the video is HDR; converted to SDR on use.
    pub hdr: Option<Transfer>,
}

#[derive(Deserialize)]
struct Probe {
    #[serde(default)]
    streams: Vec<Stream>,
    format: Option<Format>,
}

#[derive(Deserialize)]
struct Format {
    duration: Option<String>,
}

#[derive(Deserialize)]
struct Stream {
    codec_type: Option<String>,
    width: Option<u32>,
    height: Option<u32>,
    avg_frame_rate: Option<String>,
    r_frame_rate: Option<String>,
    duration: Option<String>,
    color_transfer: Option<String>,
    #[serde(default)]
    side_data_list: Vec<serde_json::Value>,
    #[serde(default)]
    tags: serde_json::Map<String, serde_json::Value>,
    #[serde(default)]
    disposition: serde_json::Map<String, serde_json::Value>,
}

fn parse_rate(r: &str) -> Option<f64> {
    let (n, d) = r.split_once('/')?;
    let (n, d): (f64, f64) = (n.parse().ok()?, d.parse().ok()?);
    (d > 0.0 && n > 0.0).then(|| n / d)
}

fn rotation_of(s: &Stream) -> i64 {
    for sd in &s.side_data_list {
        if let Some(r) = sd.get("rotation").and_then(|v| v.as_f64()) {
            return r as i64;
        }
    }
    s.tags
        .get("rotate")
        .and_then(|v| v.as_str())
        .and_then(|v| v.parse().ok())
        .unwrap_or(0)
}

pub fn probe(path: &Path) -> Result<MediaInfo> {
    let out = command("ffprobe")
        .args([
            "-v",
            "error",
            "-show_format",
            "-show_streams",
            "-of",
            "json",
        ])
        .arg(path)
        .output()
        .context(l("ffprobe çalıştırılamadı", "Couldn't run ffprobe"))?;
    if !out.status.success() {
        bail!("{}", String::from_utf8_lossy(&out.stderr).trim());
    }
    parse(&out.stdout)
}

fn parse(json: &[u8]) -> Result<MediaInfo> {
    let p: Probe = serde_json::from_slice(json).context(l(
        "ffprobe çıktısı okunamadı",
        "Couldn't read ffprobe's output",
    ))?;
    let is_cover = |s: &Stream| {
        s.disposition
            .get("attached_pic")
            .and_then(|v| v.as_i64())
            .unwrap_or(0)
            == 1
    };
    let video = p
        .streams
        .iter()
        .find(|s| s.codec_type.as_deref() == Some("video") && !is_cover(s))
        .context(l("Dosyada video akışı yok", "The file has no video stream"))?;
    let has_audio = p
        .streams
        .iter()
        .any(|s| s.codec_type.as_deref() == Some("audio"));

    let (mut width, mut height) = (video.width.unwrap_or(0), video.height.unwrap_or(0));
    if width == 0 || height == 0 {
        bail!(t!("Video boyutu okunamadı", "Couldn't read the video size"));
    }
    if rotation_of(video).rem_euclid(180) == 90 {
        std::mem::swap(&mut width, &mut height);
    }
    let fps = video
        .avg_frame_rate
        .as_deref()
        .and_then(parse_rate)
        .or_else(|| video.r_frame_rate.as_deref().and_then(parse_rate))
        .filter(|f| *f > 0.0 && *f <= 240.0)
        .unwrap_or(30.0);
    let duration = p
        .format
        .and_then(|f| f.duration)
        .or_else(|| video.duration.clone())
        .and_then(|d| d.parse::<f64>().ok())
        .filter(|d| *d > 0.0)
        .context(l(
            "Video süresi okunamadı",
            "Couldn't read the video length",
        ))?;

    Ok(MediaInfo {
        duration,
        width,
        height,
        fps,
        has_audio,
        hdr: video
            .color_transfer
            .as_deref()
            .and_then(Transfer::from_ffprobe),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_ffprobe_json_with_rotation() {
        let json = br#"{
          "streams": [
            {"codec_type":"video","width":1920,"height":1080,"avg_frame_rate":"30000/1001",
             "side_data_list":[{"rotation":-90}]},
            {"codec_type":"audio"}
          ],
          "format": {"duration":"12.5"}
        }"#;
        let info = parse(json).unwrap();
        assert_eq!((info.width, info.height), (1080, 1920));
        assert!((info.fps - 29.97).abs() < 0.01);
        assert!(info.has_audio);
        assert_eq!(info.duration, 12.5);
    }

    #[test]
    fn rejects_audio_only() {
        let json = br#"{"streams":[{"codec_type":"audio"}],"format":{"duration":"3"}}"#;
        assert!(parse(json).is_err());
    }
}
