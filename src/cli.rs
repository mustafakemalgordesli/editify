//! `editify enhance <girdi> [-o <çıktı>]`: applies the automatic audio
//! enhancement chain to a file without opening the editor.

use std::path::{Path, PathBuf};
use std::process::Command;

use anyhow::{Context, Result, bail};

use crate::media::enhance::{analyze, filter_chain};
use crate::util::tool;

const USAGE: &str = "Kullanım: editify enhance <girdi> [-o <çıktı>]";

fn default_output(input: &Path) -> PathBuf {
    let stem = input
        .file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_default();
    let ext = input
        .extension()
        .map(|e| e.to_string_lossy().into_owned())
        .unwrap_or("mp4".into());
    input.with_file_name(format!("{stem}_enhanced.{ext}"))
}

/// Stream mapping and audio codec arguments that suit the output container.
/// Audio-only containers drop the video; others copy it untouched.
fn output_args(out: &Path) -> &'static [&'static str] {
    let ext = out
        .extension()
        .map(|e| e.to_string_lossy().to_lowercase())
        .unwrap_or_default();
    match ext.as_str() {
        "wav" => &["-map", "0:a:0", "-vn", "-c:a", "pcm_s16le"],
        "flac" => &["-map", "0:a:0", "-vn", "-c:a", "flac"],
        "mp3" => &["-map", "0:a:0", "-vn", "-c:a", "libmp3lame", "-b:a", "192k"],
        "m4a" | "aac" => &["-map", "0:a:0", "-vn", "-c:a", "aac", "-b:a", "192k"],
        _ => &[
            "-map", "0:v?", "-map", "0:a:0", "-c:v", "copy", "-c:a", "aac", "-b:a", "192k",
        ],
    }
}

pub fn enhance(args: &[String]) -> Result<()> {
    let mut input = None;
    let mut output = None;
    let mut it = args.iter();
    while let Some(a) = it.next() {
        match a.as_str() {
            "-o" | "--output" => output = Some(PathBuf::from(it.next().context(USAGE)?)),
            "-h" | "--help" => {
                println!("{USAGE}");
                return Ok(());
            }
            _ if input.is_none() => input = Some(PathBuf::from(a)),
            _ => bail!("Beklenmeyen argüman: {a}\n{USAGE}"),
        }
    }
    let input = input.context(USAGE)?;
    let output = output.unwrap_or_else(|| default_output(&input));
    if input == output {
        bail!("Çıktı girdiyle aynı dosya olamaz");
    }

    eprintln!("Analiz ediliyor: {}", input.display());
    let analysis = analyze(&input, None)?;
    eprintln!("{}", analysis.summary());

    eprintln!("İşleniyor → {}", output.display());
    let status = Command::new(tool("ffmpeg"))
        .args(["-y", "-hide_banner", "-nostdin", "-loglevel", "error", "-i"])
        .arg(&input)
        .args(["-af", &filter_chain(&analysis)])
        .args(output_args(&output))
        .arg(&output)
        .status()
        .context("ffmpeg çalıştırılamadı")?;
    if !status.success() {
        bail!("ffmpeg başarısız oldu");
    }
    eprintln!("Tamamlandı.");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn picks_output_name_and_codec() {
        assert_eq!(
            default_output(Path::new("/a/talk.mov")),
            PathBuf::from("/a/talk_enhanced.mov")
        );
        let wav = output_args(Path::new("x.WAV"));
        assert!(wav.contains(&"-vn") && wav.contains(&"pcm_s16le"));
        let mp4 = output_args(Path::new("x.mp4"));
        assert!(mp4.contains(&"0:v?") && mp4.contains(&"copy"));
    }
}
