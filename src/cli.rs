//! `editify enhance <girdi> [-o <çıktı>]`: applies the automatic audio
//! enhancement chain to a file without opening the editor.

use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail};

use crate::media::enhance::{analyze, filter_chain};
use crate::util::command;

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
    let status = command("ffmpeg")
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

/// `editify subtitles <girdi> [-l tr|en|auto] [-o <çıktı.srt>]`: writes an
/// .srt file using the same speech recognition as the editor.
pub fn subtitles(args: &[String]) -> Result<()> {
    use std::sync::Arc;
    use std::sync::atomic::AtomicBool;

    use crate::subtitles::transcribe::{Transcriber, transcribe};
    use crate::subtitles::{Language, model, segment, to_srt};

    const USAGE: &str = "Kullanım: editify subtitles <girdi> [-l tr|en|auto] [-o <çıktı.srt>]";
    let (mut input, mut output, mut lang) = (None, None, Language::Turkish);
    let mut it = args.iter();
    while let Some(a) = it.next() {
        match a.as_str() {
            "-o" | "--output" => output = Some(PathBuf::from(it.next().context(USAGE)?)),
            "-l" | "--language" => {
                lang = match it.next().map(String::as_str) {
                    Some("tr") => Language::Turkish,
                    Some("en") => Language::English,
                    Some("auto") => Language::Auto,
                    _ => bail!("{USAGE}"),
                }
            }
            "-h" | "--help" => {
                println!("{USAGE}");
                return Ok(());
            }
            _ if input.is_none() => input = Some(PathBuf::from(a)),
            _ => bail!("Beklenmeyen argüman: {a}\n{USAGE}"),
        }
    }
    let input: PathBuf = input.context(USAGE)?;
    let output = output.unwrap_or_else(|| input.with_extension("srt"));

    if !model::is_installed() {
        eprintln!("Konuşma tanıma modeli indiriliyor (bir kez, ~550 MB)…");
        let mut last = 0;
        model::download(
            |done, total| {
                let pct = done * 100 / total.max(1);
                if pct != last {
                    last = pct;
                    eprint!("\r  %{pct}");
                }
            },
            &AtomicBool::new(false),
        )?;
        eprintln!();
    }
    eprintln!("Yazıya dökülüyor ({}): {}", lang.label(), input.display());
    let transcriber = Transcriber::load(&model::path())?;
    let words = transcribe(
        &transcriber,
        &input,
        (0.0, 24.0 * 3600.0),
        lang,
        false,
        |_| {},
        Arc::new(AtomicBool::new(false)),
    )?;
    drop(transcriber);
    let items: Vec<(f64, f64, String)> = segment::group(&words)
        .iter()
        .map(|c| (c.start(), c.end(), c.text()))
        .collect();
    std::fs::write(&output, to_srt(&items))
        .with_context(|| format!("{} yazılamadı", output.display()))?;
    eprintln!("{} satır → {}", items.len(), output.display());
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
