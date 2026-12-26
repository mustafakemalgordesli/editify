//! Long filter graphs handed to ffmpeg in a file instead of on the command
//! line: Windows allows only about 32 000 characters there, which a timeline
//! of some sixty clips already fills.

use std::path::PathBuf;
use std::process::Command;
use std::sync::atomic::{AtomicU64, Ordering};

use anyhow::{Context, Result, bail};

use crate::i18n::l;

/// Shorter graphs stay on the command line.
const INLINE_MAX: usize = 4000;
/// Windows' limit is 32 767 characters; leaves room for the program's path
/// and the arguments added later.
const COMMAND_MAX: usize = 31_000;

/// The graph's temp file, deleted on drop. Keep it until ffmpeg has ended
/// (or at least started its work).
#[derive(Default)]
pub struct GraphFile(Option<PathBuf>);

impl Drop for GraphFile {
    fn drop(&mut self) {
        if let Some(p) = self.0.take() {
            let _ = std::fs::remove_file(p);
        }
    }
}

/// Adds `args` to `cmd`, moving a long `-filter_complex` into a file.
pub fn add_args(cmd: &mut Command, args: Vec<String>) -> Result<GraphFile> {
    let (args, file) = shorten(args)?;
    if cfg!(windows) && command_len(&args) > COMMAND_MAX {
        bail!(l(
            "Timeline'da Windows'un kaldırabileceğinden fazla parça var; projeyi ikiye bölüp ayrı ayrı dışa aktarın",
            "The timeline has more pieces than Windows can handle; split the project in two and export them separately",
        ));
    }
    cmd.args(args);
    Ok(file)
}

/// How long the arguments are on a Windows command line, in UTF-16 units
/// (each with a space and quotes).
fn command_len(args: &[String]) -> usize {
    args.iter().map(|a| a.encode_utf16().count() + 3).sum()
}

fn shorten(mut args: Vec<String>) -> Result<(Vec<String>, GraphFile)> {
    let Some(i) = args.iter().position(|a| a == "-filter_complex") else {
        return Ok((args, GraphFile::default()));
    };
    if args.get(i + 1).is_none_or(|g| g.len() <= INLINE_MAX) {
        return Ok((args, GraphFile::default()));
    }
    static NEXT: AtomicU64 = AtomicU64::new(0);
    let dir = std::env::temp_dir().join("editify-graphs");
    let n = NEXT.fetch_add(1, Ordering::Relaxed);
    let path = dir.join(format!("{}-{n}.txt", std::process::id()));
    std::fs::create_dir_all(&dir)
        .and_then(|_| std::fs::write(&path, &args[i + 1]))
        .with_context(|| t!("{} yazılamadı", "Couldn't write {}", path.display()))?;
    // `-/option file` reads the option's value from the file (ffmpeg 7+).
    args[i] = "-/filter_complex".into();
    args[i + 1] = path.to_string_lossy().into_owned();
    Ok((args, GraphFile(Some(path))))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::media::encoder::VideoEncoder;
    use crate::media::export::{build_args, timeline_audio_args};
    use crate::media::probe::MediaInfo;
    use crate::project::Project;

    fn many_clips(path: &std::path::Path, n: usize) -> Project {
        let info = MediaInfo {
            duration: 10.0,
            width: 320,
            height: 180,
            fps: 30.0,
            has_audio: true,
            hdr: None,
            still: false,
        };
        let mut p = Project::default();
        for i in 0..n {
            p.add(path.to_path_buf(), info.clone());
            let c = p.clips.last_mut().unwrap();
            c.in_s = (i as f64 * 0.37) % 9.0;
            c.out_s = c.in_s + 0.2;
        }
        p
    }

    #[test]
    fn many_clips_fit_a_windows_command_line() {
        // A typical path, and 200 clips: over three times the limit before.
        let path = r"C:\Users\someone\Videos\Project\recording-2026-12-26.mp4";
        let p = many_clips(path.as_ref(), 200);
        for args in [
            build_args(&p, "o.mp4".as_ref(), VideoEncoder::X264),
            timeline_audio_args(&p, 0.0).unwrap(),
        ] {
            assert!(command_len(&args) > COMMAND_MAX);
            let graph = args[args.iter().position(|a| a == "-filter_complex").unwrap() + 1].clone();
            let (short, file) = shorten(args).unwrap();
            assert!(command_len(&short) < COMMAND_MAX, "{}", command_len(&short));
            let at = short.iter().position(|a| a == "-/filter_complex").unwrap() + 1;
            let on_disk = PathBuf::from(&short[at]);
            assert_eq!(std::fs::read_to_string(&on_disk).unwrap(), graph);
            drop(file);
            assert!(!on_disk.exists(), "cleaned up");
        }
    }

    #[test]
    fn short_graphs_stay_inline() {
        let args = build_args(
            &many_clips("a.mp4".as_ref(), 2),
            "o.mp4".as_ref(),
            VideoEncoder::X264,
        );
        let (same, file) = shorten(args.clone()).unwrap();
        assert_eq!(same, args);
        assert!(file.0.is_none());
    }
}
