//! Playing clips backwards.
//!
//! ffmpeg's `reverse` filter keeps a whole clip in memory (gigabytes for a
//! minute of HD), so instead a reversed copy is made once in the background:
//! the clip is cut into short chunks, each chunk is reversed (picture and
//! sound), and the chunks are joined in reverse order. Preview and export
//! then play that copy forwards.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};

use anyhow::{Context, Result, bail};

use super::color::to_sdr_filter;
use super::encoder::{self, VideoEncoder};
use super::export_settings::{ExportSettings, Quality};
use crate::i18n::l;
use crate::project::Clip;
use crate::util::{command, num};

/// Seconds per reversed chunk: small enough to keep memory low.
const CHUNK: f64 = 2.0;

/// Identifies a reversed copy: the media and the trimmed range.
pub type Key = (PathBuf, u64, u64);

pub fn key(c: &Clip) -> Key {
    (c.path.clone(), c.in_s.to_bits(), c.out_s.to_bits())
}

/// Where the reversed copy of `c` lives (named by media, size, date and range).
pub fn copy_path(c: &Clip) -> PathBuf {
    let meta = std::fs::metadata(&c.path).ok();
    let stamp = meta
        .as_ref()
        .and_then(|m| m.modified().ok())
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .map_or(0, |d| d.as_secs());
    let id = format!(
        "{}|{}|{stamp}|{}|{}",
        c.path.display(),
        meta.map_or(0, |m| m.len()),
        c.in_s,
        c.out_s
    );
    let hash = id.bytes().fold(0xcbf29ce484222325u64, |h, b| {
        (h ^ b as u64).wrapping_mul(0x100000001b3)
    });
    std::env::temp_dir()
        .join("editify-reversed")
        .join(format!("{hash:016x}.mov"))
}

/// Makes the reversed copy of `c` (if it doesn't exist yet). `progress` gets 0..1.
pub fn make(c: &Clip, mut progress: impl FnMut(f32), cancel: &AtomicBool) -> Result<PathBuf> {
    let out = copy_path(c);
    if out.is_file() {
        return Ok(out);
    }
    let enc =
        encoder::detect().context(l("H.264 kodlayıcı bulunamadı", "No H.264 encoder found"))?;
    let work = out.with_extension("parts");
    std::fs::create_dir_all(&work)?;
    let len = c.source_len();
    let n = ((len / CHUNK).ceil() as usize).max(1);
    let mut parts = Vec::new();
    // Last chunk first: it becomes the start of the reversed clip.
    for k in (0..n).rev() {
        if cancel.load(Ordering::Relaxed) {
            bail!(l("İptal edildi", "Cancelled"));
        }
        let a = c.in_s + k as f64 * CHUNK;
        let d = (c.out_s - a).min(CHUNK);
        let part = work.join(format!("{k:05}.mov"));
        reverse_chunk(c, a, d, &part, enc)?;
        parts.push(part);
        progress((n - k) as f32 / (n + 1) as f32);
    }
    let list = work.join("list.txt");
    let text: String = parts
        .iter()
        .map(|p| {
            format!(
                "file '{}'\n",
                p.display().to_string().replace('\'', "'\\''")
            )
        })
        .collect();
    std::fs::write(&list, text)?;
    let tmp = out.with_extension("tmp.mov");
    let st = command("ffmpeg")
        .args(["-y", "-v", "error", "-f", "concat", "-safe", "0", "-i"])
        .arg(&list)
        .args(["-c", "copy"])
        .arg(&tmp)
        .status()
        .context(l("ffmpeg çalıştırılamadı", "Couldn't run ffmpeg"))?;
    if !st.success() {
        bail!(l(
            "Ters çevrilmiş parçalar birleştirilemedi",
            "Couldn't join the reversed pieces"
        ));
    }
    std::fs::rename(&tmp, &out)?;
    let _ = std::fs::remove_dir_all(&work);
    progress(1.0);
    Ok(out)
}

fn reverse_chunk(c: &Clip, at: f64, len: f64, out: &Path, enc: VideoEncoder) -> Result<()> {
    let mut vf = String::new();
    // HDR is converted here, so the copy is plain SDR like everything else.
    if let Some(sdr) = to_sdr_filter(c.info.hdr) {
        vf.push_str(&sdr);
        vf.push(',');
    }
    vf.push_str("reverse");
    let (w, h) = (c.info.width, c.info.height);
    let fps = c.info.fps.clamp(1.0, 120.0);
    let high = ExportSettings {
        quality: Quality::High,
        ..ExportSettings::default()
    };
    let mut cmd = command("ffmpeg");
    cmd.args(["-y", "-v", "error", "-ss", &num(at), "-t", &num(len), "-i"])
        .arg(&c.path)
        .args(["-vf", &vf, "-r", &num(fps)])
        .args(enc.args(w, h, fps, &high));
    if c.info.has_audio {
        // Uncompressed sound: no encoder delay, so chunks join without gaps.
        cmd.args(["-af", "areverse", "-c:a", "pcm_s16le", "-ar", "48000"]);
    } else {
        cmd.arg("-an");
    }
    let st = cmd
        .arg(out)
        .status()
        .context(l("ffmpeg çalıştırılamadı", "Couldn't run ffmpeg"))?;
    if !st.success() {
        bail!(l("Klip ters çevrilemedi", "Couldn't reverse the clip"));
    }
    Ok(())
}

/// Saves the frame of `c` at source time `at` as a PNG (HDR converted),
/// for freeze frames. Returns its path.
pub fn extract_frame(c: &Clip, at: f64) -> Result<PathBuf> {
    let dir = dirs::data_dir()
        .unwrap_or_else(std::env::temp_dir)
        .join("Editify")
        .join("Freeze");
    std::fs::create_dir_all(&dir)?;
    let stamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_millis());
    let out = dir.join(format!("freeze-{stamp}.png"));
    let mut cmd = command("ffmpeg");
    cmd.args(["-y", "-v", "error"])
        .args(crate::media::clip_input(c, at.clamp(c.in_s, c.out_s), 0.5))
        .args(["-frames:v", "1"]);
    if let Some(sdr) = to_sdr_filter(c.info.hdr) {
        cmd.args(["-vf", &format!("{sdr},format=rgb24")]);
    }
    let st = cmd
        .arg(&out)
        .status()
        .context(l("ffmpeg çalıştırılamadı", "Couldn't run ffmpeg"))?;
    if !st.success() || !out.is_file() {
        bail!(l("Kare alınamadı", "Couldn't grab the frame"));
    }
    Ok(out)
}

/// The clip as it plays from its reversed copy: the copy's time 0 is the
/// original's out point. Speed ramp keys are mirrored; subtitles (reversed
/// speech) are dropped; the audio analysis carries over.
pub fn playable(c: &Clip, copy: &Path) -> Clip {
    let len = c.source_len();
    let mut p = c.clone();
    p.path = copy.to_path_buf();
    p.info.duration = len;
    p.info.hdr = None;
    p.in_s = 0.0;
    p.out_s = len;
    p.captions.clear();
    p.speed_ramp = c.speed_ramp.mirrored(len);
    if let crate::project::EnhanceState::Ready { analysis, .. } = &c.enhance_state
        && c.enhance_ready().is_some()
    {
        p.enhance_state = crate::project::EnhanceState::Ready {
            range: (0.0, len),
            analysis: analysis.clone(),
        };
    }
    p
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::media::probe::probe;
    use crate::project::Project;

    /// A clip whose brightness rises over time and whose tone rises in pitch,
    /// reversed: brightness now falls, the length is the same, and memory
    /// stays bounded (chunks). `cargo test -- --ignored reversed_copy`.
    #[test]
    #[ignore]
    fn reversed_copy_plays_backwards() {
        let dir = std::env::temp_dir().join("editify_reverse");
        std::fs::create_dir_all(&dir).unwrap();
        let src = dir.join("ramp_up.mp4");
        assert!(
            command("ffmpeg")
                .args([
                    "-y",
                    "-loglevel",
                    "error",
                    "-f",
                    "lavfi",
                    "-i",
                    "nullsrc=s=320x180:r=25:d=5,format=gray,geq=lum='40*T+20'",
                    "-f",
                    "lavfi",
                    "-i",
                    "sine=frequency=300:duration=5",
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
        p.clips[0].in_s = 0.5;
        p.clips[0].out_s = 4.5;
        let c = p.clips[0].clone();
        let _ = std::fs::remove_file(copy_path(&c));
        let mut last = 0.0;
        let copy = make(&c, |f| last = f, &AtomicBool::new(false)).unwrap();
        assert_eq!(last, 1.0);
        let info = probe(&copy).unwrap();
        assert!(
            (info.duration - 4.0).abs() < 0.1,
            "length {}",
            info.duration
        );
        assert!(info.has_audio);
        let luma = |t: f64| {
            let o = command("ffmpeg")
                .args(["-v", "error", "-ss", &t.to_string(), "-i"])
                .arg(&copy)
                .args([
                    "-frames:v",
                    "1",
                    "-vf",
                    "scale=8:8,format=gray",
                    "-f",
                    "rawvideo",
                    "-",
                ])
                .output()
                .unwrap()
                .stdout;
            o.iter().map(|&v| v as f64).sum::<f64>() / o.len() as f64
        };
        let (start, mid, end) = (luma(0.2), luma(2.0), luma(3.8));
        eprintln!("reversed copy brightness: {start:.0} → {mid:.0} → {end:.0}");
        assert!(start > mid && mid > end, "brightness should fall");
        // The playable clip maps onto the copy.
        let pc = playable(&c, &copy);
        assert_eq!((pc.in_s, pc.out_s), (0.0, 4.0));
        assert!(pc.captions.is_empty());
        // Made once: a second call reuses the file.
        let again = make(&c, |_| {}, &AtomicBool::new(false)).unwrap();
        assert_eq!(again, copy);
    }

    /// Exporting a project whose clip plays backwards (through its playable
    /// copy, as the app does) and grabbing a freeze frame from it:
    /// `cargo test -- --ignored reversed_export`.
    #[test]
    #[ignore]
    fn reversed_export_and_freeze_frame() {
        let dir = std::env::temp_dir().join("editify_reverse");
        std::fs::create_dir_all(&dir).unwrap();
        let src = dir.join("ramp_up2.mp4");
        assert!(
            command("ffmpeg")
                .args([
                    "-y",
                    "-loglevel",
                    "error",
                    "-f",
                    "lavfi",
                    "-i",
                    "nullsrc=s=320x180:r=25:d=4,format=gray,geq=lum='50*T+20'",
                    "-f",
                    "lavfi",
                    "-i",
                    "sine=frequency=300:duration=4",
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
        p.clips[0].reversed = true;
        let c = p.clips[0].clone();
        let copy = make(&c, |_| {}, &AtomicBool::new(false)).unwrap();
        let mut playable_project = p.clone();
        playable_project.clips[0] = playable(&c, &copy);
        let out = dir.join("reversed_export.mp4");
        assert!(
            command("ffmpeg")
                .args(crate::media::export::build_args(
                    &playable_project,
                    &out,
                    crate::media::encoder::detect().unwrap()
                ))
                .stdout(std::process::Stdio::null())
                .status()
                .unwrap()
                .success()
        );
        let info = probe(&out).unwrap();
        assert!((info.duration - 4.0).abs() < 0.12 && info.has_audio);
        let luma = |file: &Path, t: f64| {
            let o = command("ffmpeg")
                .args(["-v", "error", "-ss", &t.to_string(), "-i"])
                .arg(file)
                .args([
                    "-frames:v",
                    "1",
                    "-vf",
                    "scale=8:8,format=gray",
                    "-f",
                    "rawvideo",
                    "-",
                ])
                .output()
                .unwrap()
                .stdout;
            o.iter().map(|&v| v as f64).sum::<f64>() / o.len() as f64
        };
        let (a, b) = (luma(&out, 0.3), luma(&out, 3.5));
        eprintln!("reversed export brightness: {a:.0} → {b:.0}");
        assert!(a > b + 60.0, "the exported clip runs backwards");

        // Freeze frame of the original at 1 s: as bright as the source at 1 s.
        let png = extract_frame(&c, 1.0).unwrap();
        let (frozen, source) = (luma(&png, 0.0), luma(&src, 1.0));
        eprintln!("freeze frame brightness {frozen:.0}, source at 1 s {source:.0}");
        assert!((frozen - source).abs() < 6.0);
        let still = probe(&png).unwrap();
        assert!(still.still && (still.width, still.height) == (320, 180));
        let _ = std::fs::remove_file(png);
    }
}
