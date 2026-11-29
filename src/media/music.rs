//! Background music: one song under the whole video, with fades and
//! automatic ducking (the music dips while someone speaks).
//!
//! The same filters are used for exports and for preview playback.

use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail};
use serde::{Deserialize, Serialize};

use crate::i18n::l;
use crate::util::{command, num};

pub const AUDIO_EXTS: &[&str] = &["mp3", "m4a", "aac", "wav", "flac", "ogg", "opus"];

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Music {
    pub path: PathBuf,
    /// Length of the song in seconds.
    pub duration: f64,
    /// Where in the song the video starts.
    pub offset: f64,
    /// Music level in dB (relative to the file).
    pub volume_db: f32,
    /// How much the music dips under speech: 0 = off, 1 = strongest.
    pub duck: f32,
    pub fade_in: f32,
    pub fade_out: f32,
    /// Repeat the song if it is shorter than the video.
    pub looped: bool,
}

impl Default for Music {
    fn default() -> Self {
        Self {
            path: PathBuf::new(),
            duration: 0.0,
            offset: 0.0,
            volume_db: -10.0,
            duck: 0.7,
            fade_in: 1.0,
            fade_out: 2.0,
            looped: true,
        }
    }
}

impl Music {
    pub fn name(&self) -> String {
        self.path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| l("müzik", "music").into())
    }

    /// Input arguments that read the song starting at timeline time `t`.
    pub fn input_args(&self, t: f64) -> Vec<String> {
        let mut pos = self.offset + t;
        let mut a = Vec::new();
        if self.looped && self.duration > 0.0 {
            pos %= self.duration;
            // Loops restart from the beginning of the file.
            a.extend(["-stream_loop".to_string(), "-1".to_string()]);
        }
        a.extend([
            "-ss".to_string(),
            num(pos),
            "-i".to_string(),
            self.path.to_string_lossy().into_owned(),
        ]);
        a
    }

    /// Filters for the music input: format, level and fades. `t0` is the
    /// timeline time this stream starts at and `total` the video's length,
    /// so fades land in the right place even when preview starts mid-video.
    pub fn level_chain(&self, t0: f64, total: f64, len: f64) -> String {
        let gain = 10f64.powf(self.volume_db as f64 / 20.0);
        let fi = (self.fade_in as f64).max(0.01);
        let fo = (self.fade_out as f64).max(0.01);
        format!(
            "aresample=48000,aformat=sample_fmts=fltp:channel_layouts=stereo,\
             atrim=duration={len},asetpts=PTS-STARTPTS,\
             volume='{gain}*max(0,min(1,(t+{t0})/{fi}))*max(0,min(1,({total}-t-{t0})/{fo}))':eval=frame",
            len = num(len.max(0.01)),
            gain = num(gain),
            t0 = num(t0),
            fi = num(fi),
            total = num(total),
            fo = num(fo),
        )
    }
}

/// Mixes `[voice]` and `[music]` into `[out]`. With ducking on, the voice
/// drives a compressor on the music, so the music dips whenever there's speech.
pub fn mix(voice: &str, music: &str, duck: f32, out: &str) -> String {
    let limiter = "alimiter=limit=0.95:level=false";
    if duck <= 0.01 {
        return format!(
            "[{voice}][{music}]amix=inputs=2:duration=first:normalize=0,{limiter}[{out}]"
        );
    }
    let ratio = 1.0 + duck as f64 * 19.0;
    format!(
        "[{voice}]asplit[{voice}_mix][{voice}_sc];\
         [{music}][{voice}_sc]sidechaincompress=threshold=0.01:ratio={}:attack=20:release=600:knee=2:level_sc=2[{music}_ducked];\
         [{voice}_mix][{music}_ducked]amix=inputs=2:duration=first:normalize=0,{limiter}[{out}]",
        num(ratio)
    )
}

/// Reads a music file's length (it must contain audio).
pub fn probe_audio(path: &Path) -> Result<f64> {
    let out = command("ffprobe")
        .args([
            "-v",
            "error",
            "-select_streams",
            "a:0",
            "-show_entries",
            "stream=codec_type:format=duration",
            "-of",
            "json",
        ])
        .arg(path)
        .output()
        .context(l("ffprobe çalıştırılamadı", "Couldn't run ffprobe"))?;
    if !out.status.success() {
        bail!("{}", String::from_utf8_lossy(&out.stderr).trim());
    }
    let v: serde_json::Value = serde_json::from_slice(&out.stdout)?;
    let has_audio = v["streams"].as_array().is_some_and(|s| !s.is_empty());
    if !has_audio {
        bail!(t!("Dosyada ses yok", "The file has no audio"));
    }
    v["format"]["duration"]
        .as_str()
        .and_then(|d| d.parse::<f64>().ok())
        .filter(|d| *d > 0.0)
        .context(l(
            "Müzik süresi okunamadı",
            "Couldn't read the music's length",
        ))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn song() -> Music {
        Music {
            path: "song.mp3".into(),
            duration: 30.0,
            ..Music::default()
        }
    }

    #[test]
    fn loops_and_seeks_into_the_song() {
        let m = Music {
            offset: 10.0,
            ..song()
        };
        assert_eq!(
            m.input_args(25.0),
            ["-stream_loop", "-1", "-ss", "5", "-i", "song.mp3"]
        );
        let once = Music { looped: false, ..m };
        assert_eq!(once.input_args(25.0), ["-ss", "35", "-i", "song.mp3"]);
    }

    #[test]
    fn level_chain_has_gain_and_fades() {
        let c = Music {
            volume_db: -20.0,
            ..song()
        }
        .level_chain(4.0, 60.0, 56.0);
        assert!(c.contains("atrim=duration=56"));
        assert!(
            c.contains("volume='0.1*max(0,min(1,(t+4)/1))*max(0,min(1,(60-t-4)/2))':eval=frame"),
            "{c}"
        );
    }

    #[test]
    fn ducking_uses_voice_as_sidechain() {
        let d = mix("va", "mus", 0.7, "outa");
        assert!(d.contains("[va]asplit[va_mix][va_sc]"));
        assert!(d.contains("[mus][va_sc]sidechaincompress="));
        assert!(d.ends_with("[outa]"));
        let plain = mix("va", "mus", 0.0, "outa");
        assert!(!plain.contains("sidechain") && plain.contains("amix=inputs=2"));
    }
}
