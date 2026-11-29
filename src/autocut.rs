//! Auto-cut: finds the parts of a clip worth keeping from its word timings,
//! dropping long silences and hesitation sounds ("ııı", "eee", "um", "uh").

use crate::i18n::l;
use crate::subtitles::Word;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Options {
    /// Pauses longer than this (seconds) are cut.
    pub min_silence: f64,
    /// Breathing room kept before and after speech (seconds).
    pub padding: f64,
    pub remove_fillers: bool,
}

impl Default for Options {
    fn default() -> Self {
        Self {
            min_silence: 0.6,
            padding: 0.12,
            remove_fillers: true,
        }
    }
}

/// Shortest piece worth keeping; anything shorter is a click, not speech.
const MIN_KEEP: f64 = 0.15;

fn normalize(text: &str) -> String {
    text.chars()
        .filter(|c| c.is_alphabetic())
        .flat_map(|c| c.to_lowercase())
        .collect()
}

/// Hesitation sounds in Turkish and English. Real words that are sometimes
/// used as fillers ("şey", "yani", "like") are left alone: cutting them
/// would change the meaning too often.
pub fn is_filler(text: &str) -> bool {
    const LIST: [&str; 16] = [
        "um", "umm", "uh", "uhh", "uhm", "erm", "er", "ah", "eh", "hmm", "hm", "mm", "mhm", "ıh",
        "hım", "ım",
    ];
    let w = normalize(text);
    if w.is_empty() {
        return false;
    }
    if LIST.contains(&w.as_str()) {
        return true;
    }
    // Drawn-out vowels and hums: "ııı", "eee", "aaa", "mmm", "eeem", "ıım".
    let chars: Vec<char> = w.chars().collect();
    let first = chars[0];
    let run = chars.iter().take_while(|c| **c == first).count();
    let rest_is_m = chars[run..].iter().all(|c| *c == 'm');
    ("eıaoöuü".contains(first) && run >= 2 && rest_is_m)
        || (first == 'm' && run == chars.len() && run >= 2)
}

#[derive(Debug, Default, PartialEq)]
pub struct Plan {
    /// Source-time ranges to keep, in order.
    pub keep: Vec<(f64, f64)>,
    pub fillers: usize,
    pub silences: usize,
}

impl Plan {
    pub fn kept(&self) -> f64 {
        self.keep.iter().map(|(a, b)| b - a).sum()
    }
}

/// Word times from recognition are approximate; a word belongs to the speech
/// island its start falls in, give or take this much.
const WORD_SLACK: f64 = 0.12;

/// Plans the cut of `[in_s, out_s]`.
///
/// `islands` are the stretches of actual sound (from the audio's energy,
/// see [`speech_islands`]), which give precise cut points. `words` (from
/// speech recognition) only decide which islands are hesitations: an island
/// whose words are all fillers is removed. Fillers glued to a real word are
/// kept, since cutting them would clip the word.
pub fn plan(
    words: &[Word],
    islands: &[(f64, f64)],
    in_s: f64,
    out_s: f64,
    opt: &Options,
) -> Option<Plan> {
    let islands: Vec<(f64, f64)> = islands
        .iter()
        .map(|&(a, b)| (a.max(in_s), b.min(out_s)))
        .filter(|(a, b)| b > a)
        .collect();
    if islands.is_empty() {
        return None;
    }

    // Decide per island: keep, or drop as a hesitation.
    let mut fillers = 0;
    let drop: Vec<bool> = islands
        .iter()
        .map(|&(a, b)| {
            if !opt.remove_fillers {
                return false;
            }
            let inside: Vec<&Word> = words
                .iter()
                .filter(|w| w.start >= a - WORD_SLACK && w.start <= b + WORD_SLACK / 2.0)
                .collect();
            let all_fillers = !inside.is_empty() && inside.iter().all(|w| is_filler(&w.text));
            if all_fillers {
                fillers += inside.len();
            }
            all_fillers
        })
        .collect();

    // Merge kept islands across short pauses, but never across a removed filler.
    let mut segments: Vec<(f64, f64)> = Vec::new();
    let mut silences = 0;
    let mut after_filler = false;
    for (i, &(a, b)) in islands.iter().enumerate() {
        if drop[i] {
            after_filler = true;
            continue;
        }
        match segments.last_mut() {
            Some(last) if !after_filler && a - last.1 < opt.min_silence => last.1 = b,
            Some(last) => {
                silences += (!after_filler || a - last.1 >= opt.min_silence) as usize;
                segments.push((a, b));
            }
            None => segments.push((a, b)),
        }
        after_filler = false;
    }
    if segments.is_empty() {
        return None;
    }
    silences += (segments[0].0 - in_s >= opt.min_silence) as usize;
    silences += (out_s - segments.last().unwrap().1 >= opt.min_silence) as usize;

    // Pad, but only up to halfway towards the neighbouring sound (kept or not),
    // so padding never pulls a removed "ııı" back in.
    let keep: Vec<(f64, f64)> = segments
        .iter()
        .map(|&(a, b)| {
            let prev_end = islands
                .iter()
                .map(|i| i.1)
                .filter(|e| *e <= a)
                .fold(in_s, f64::max);
            let next_start = islands
                .iter()
                .map(|i| i.0)
                .filter(|s| *s >= b)
                .fold(out_s, f64::min);
            let left = if prev_end <= in_s {
                in_s
            } else {
                (a + prev_end) / 2.0
            };
            let right = if next_start >= out_s {
                out_s
            } else {
                (b + next_start) / 2.0
            };
            ((a - opt.padding).max(left), (b + opt.padding).min(right))
        })
        .filter(|(a, b)| b - a >= MIN_KEEP)
        .collect();
    (!keep.is_empty()).then_some(Plan {
        keep,
        fillers,
        silences,
    })
}

/// Stretches of sound in `(start, len)` seconds of the file, in source time.
/// The silence threshold follows the clip's own loudness (18 dB below its
/// average), so quiet and loud recordings both work.
pub fn speech_islands(
    media: &std::path::Path,
    range: (f64, f64),
) -> anyhow::Result<Vec<(f64, f64)>> {
    use anyhow::{Context, bail};

    use crate::util::{command, num};

    let run = |af: &str| -> anyhow::Result<String> {
        let out = command("ffmpeg")
            .args(["-hide_banner", "-nostdin", "-nostats", "-loglevel", "info"])
            .args(["-ss", &num(range.0), "-t", &num(range.1), "-i"])
            .arg(media)
            .args(["-vn", "-map", "0:a:0", "-af", af, "-f", "null", "-"])
            .output()
            .context(l("ffmpeg çalıştırılamadı", "Couldn't run ffmpeg"))?;
        let log = String::from_utf8_lossy(&out.stderr).into_owned();
        if !out.status.success() {
            bail!(t!(
                "Ses analiz edilemedi: {}",
                "Couldn't analyse the audio: {}",
                log.lines().last().unwrap_or("")
            ));
        }
        Ok(log)
    };
    let stats = run("astats")?;
    let rms = stats
        .lines()
        .rev()
        .find_map(|l| {
            l.split_once("RMS level dB:")
                .and_then(|(_, v)| v.trim().parse::<f64>().ok())
        })
        .filter(|v| v.is_finite())
        .unwrap_or(-30.0);
    let threshold = (rms - 18.0).clamp(-60.0, -25.0);
    let log = run(&format!("silencedetect=n={}dB:d=0.12", num(threshold)))?;
    Ok(parse_islands(&log, range))
}

/// Turns silencedetect output into the sound stretches between the silences.
fn parse_islands(log: &str, range: (f64, f64)) -> Vec<(f64, f64)> {
    let value = |l: &str, key: &str| {
        l.split_once(key)
            .and_then(|(_, v)| v.split_whitespace().next())
            .and_then(|v| v.parse::<f64>().ok())
    };
    let mut islands = Vec::new();
    let mut sound_from = 0.0;
    for l in log.lines() {
        if let Some(s) = value(l, "silence_start:") {
            if s > sound_from {
                islands.push((sound_from, s));
            }
        } else if let Some(e) = value(l, "silence_end:") {
            sound_from = e;
        }
    }
    // Sound running to the end (no closing silence_start after the last end).
    let last_is_end = log
        .lines()
        .rev()
        .find(|l| l.contains("silence_"))
        .is_some_and(|l| l.contains("silence_end"));
    if (last_is_end || islands.is_empty()) && range.1 > sound_from {
        islands.push((sound_from, range.1));
    }
    islands
        .into_iter()
        .map(|(a, b)| (a + range.0, b.min(range.1) + range.0))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn w(text: &str, start: f64, end: f64) -> Word {
        Word {
            text: text.into(),
            start,
            end,
        }
    }

    #[test]
    fn recognises_fillers_but_not_real_words() {
        for f in ["ııı", "Eee,", "eeem", "um", "Uh...", "hmm", "Mmm", "ıım"] {
            assert!(is_filler(f), "{f} should be a filler");
        }
        for word in [
            "e", "evet", "ama", "şey", "yani", "umut", "emre", "me", "ee-posta",
        ] {
            assert!(!is_filler(word), "{word} is a real word");
        }
        assert!(!is_filler("like"));
    }

    #[test]
    fn cuts_long_pauses_and_keeps_short_ones() {
        let words = [
            w("Merhaba", 1.0, 1.5),
            w("arkadaşlar", 1.7, 2.3),
            w("bugün", 4.0, 4.4),
            w("başlıyoruz", 4.5, 5.2),
        ];
        let islands = [(1.0, 1.5), (1.7, 2.3), (4.0, 4.4), (4.5, 5.2)];
        let p = plan(&words, &islands, 0.0, 8.0, &Options::default()).unwrap();
        assert_eq!(p.keep.len(), 2);
        assert!((p.keep[0].0 - 0.88).abs() < 1e-9 && (p.keep[0].1 - 2.42).abs() < 1e-9);
        assert!((p.keep[1].0 - 3.88).abs() < 1e-9 && (p.keep[1].1 - 5.32).abs() < 1e-9);
        // Leading (1s), middle (1.7s) and trailing (2.8s) silence.
        assert_eq!(p.silences, 3);
        assert_eq!(p.fillers, 0);
    }

    #[test]
    fn removes_separate_fillers_but_not_glued_ones() {
        // "Şimdi [pause] ııı [pause] başlayalım": filler has its own island.
        let words = [
            w("Şimdi", 0.0, 0.4),
            w("ııı", 0.6, 1.2),
            w("başlayalım", 1.45, 2.2),
        ];
        let islands = [(0.0, 0.42), (0.6, 1.25), (1.45, 2.2)];
        let p = plan(&words, &islands, 0.0, 2.2, &Options::default()).unwrap();
        assert_eq!(p.fillers, 1);
        assert_eq!(p.keep.len(), 2);
        // Padding stops halfway to the removed filler.
        assert!(
            p.keep[0].1 <= 0.51 + 1e-9 && p.keep[1].0 >= 1.35 - 1e-9,
            "{:?}",
            p.keep
        );

        // Same words, but the filler runs straight into the next word: keep it.
        let glued = [(0.0, 0.42), (0.6, 2.2)];
        let p = plan(&words, &glued, 0.0, 2.2, &Options::default()).unwrap();
        assert_eq!(p.fillers, 0);
        assert_eq!(p.keep, vec![(0.0, 2.2)]);

        let keep_fillers = Options {
            remove_fillers: false,
            ..Options::default()
        };
        let p = plan(&words, &islands, 0.0, 2.2, &keep_fillers).unwrap();
        assert_eq!(p.keep, vec![(0.0, 2.2)]);
    }

    #[test]
    fn respects_trim_and_handles_no_sound() {
        let islands = [(0.0, 0.5), (3.0, 3.5)];
        let p = plan(&[], &islands, 2.0, 6.0, &Options::default()).unwrap();
        assert_eq!(p.keep.len(), 1);
        assert!(p.keep[0].0 >= 2.0);
        assert!(plan(&[], &[], 0.0, 5.0, &Options::default()).is_none());
        // Only a filler: nothing left to keep.
        assert!(
            plan(
                &[w("um", 1.0, 1.5)],
                &[(1.0, 1.5)],
                0.0,
                5.0,
                &Options::default()
            )
            .is_none()
        );
    }

    #[test]
    fn parses_silencedetect_log() {
        let log = "[silencedetect @ 0x1] silence_start: 1.6\n[silencedetect @ 0x1] silence_end: 4.3 | silence_duration: 2.7\n\
                   [silencedetect @ 0x1] silence_start: 6.1\n";
        assert_eq!(
            parse_islands(log, (10.0, 8.0)),
            vec![(10.0, 11.6), (14.3, 16.1)]
        );
        let log2 = "[silencedetect @ 0x1] silence_start: 0\n[silencedetect @ 0x1] silence_end: 0.5 | silence_duration: 0.5\n";
        assert_eq!(parse_islands(log2, (0.0, 3.0)), vec![(0.5, 3.0)]);
        assert_eq!(parse_islands("", (2.0, 3.0)), vec![(2.0, 5.0)]);
    }

    /// Real speech with a long pause, through the real model (macOS `say`).
    /// `cargo test -- --ignored` with the model downloaded.
    #[cfg(target_os = "macos")]
    #[test]
    #[ignore]
    fn cuts_real_speech() {
        use std::sync::Arc;
        use std::sync::atomic::AtomicBool;

        use crate::subtitles::transcribe::{Transcriber, transcribe};
        use crate::subtitles::{Language, model};

        let dir = std::env::temp_dir().join("editify_autocut");
        std::fs::create_dir_all(&dir).unwrap();
        let wav = dir.join("speech.aiff");
        let text = "Merhaba arkadaşlar. [[slnc 2500]] Eee, bugün çok güzel bir gün.";
        if !crate::testing::have_model() || !crate::testing::say("Yelda", text, &wav) {
            return;
        }
        let dur: f64 = String::from_utf8(
            crate::util::command("ffprobe")
                .args([
                    "-v",
                    "error",
                    "-show_entries",
                    "format=duration",
                    "-of",
                    "csv=p=0",
                ])
                .arg(&wav)
                .output()
                .unwrap()
                .stdout,
        )
        .unwrap()
        .trim()
        .parse()
        .unwrap();

        let tr = Transcriber::load(&model::path()).unwrap();
        let words = transcribe(
            &tr,
            &wav,
            (0.0, dur),
            Language::Turkish,
            true,
            |_| {},
            Arc::new(AtomicBool::new(false)),
        )
        .unwrap();
        drop(tr);
        eprintln!(
            "{:?}",
            words
                .iter()
                .map(|w| format!("{}@{:.2}-{:.2}", w.text, w.start, w.end))
                .collect::<Vec<_>>()
        );

        let islands = speech_islands(&wav, (0.0, dur)).unwrap();
        eprintln!("islands {islands:?}");
        let p = plan(&words, &islands, 0.0, dur, &Options::default()).unwrap();
        eprintln!(
            "keep {:?}, silences {}, fillers {}",
            p.keep, p.silences, p.fillers
        );
        assert!(p.keep.len() >= 2, "the pause should split the clip");
        assert!(
            dur - p.kept() > 1.8,
            "most of the 2.5 s pause should be cut (cut {:.2})",
            dur - p.kept()
        );
        // No sound lost except the pause and the hesitation: every island
        // apart from the filler's lies inside a kept range.
        let kept_island = |i: &(f64, f64)| {
            p.keep
                .iter()
                .any(|(a, b)| i.0 >= *a - 1e-6 && i.1 <= *b + 1e-6)
        };
        let lost: Vec<_> = islands.iter().filter(|i| !kept_island(i)).collect();
        assert!(lost.len() <= 1, "lost sound {lost:?}");
        assert_eq!(p.fillers, 1, "the 'Eee' should be removed");

        // Whole chain on a real video: cut the clip, export, and check the
        // result has the expected length and no long pause left.
        use crate::media::export::build_args;
        use crate::media::{encoder, probe::probe};
        use crate::project::Project;
        use crate::subtitles::segment;
        use crate::util::command;
        let video = dir.join("speech.mp4");
        assert!(
            command("ffmpeg")
                .args([
                    "-y",
                    "-loglevel",
                    "error",
                    "-f",
                    "lavfi",
                    "-i",
                    "color=c=gray:s=640x360:r=25",
                    "-i"
                ])
                .arg(&wav)
                .args(["-shortest", "-pix_fmt", "yuv420p", "-c:a", "aac"])
                .arg(&video)
                .status()
                .unwrap()
                .success()
        );
        let mut project = Project::default();
        project.add(video.clone(), probe(&video).unwrap());
        project.clips[0].captions = segment::group(&words);
        project.apply_cut(0, &p.keep, true);
        assert_eq!(project.clips.len(), p.keep.len());
        assert!(
            project
                .clips
                .iter()
                .flat_map(|c| &c.captions)
                .flat_map(|c| &c.words)
                .all(|w| !is_filler(&w.text))
        );
        let out = dir.join("cut.mp4");
        // The pieces carry captions, so the export also reads the caption layer on stdin.
        let mut child = command("ffmpeg")
            .args(build_args(&project, &out, encoder::detect().unwrap()))
            .stdin(std::process::Stdio::piped())
            .stdout(std::process::Stdio::null())
            .spawn()
            .unwrap();
        let mut stdin = child.stdin.take().unwrap();
        crate::media::export::write_caption_frames(&project, &mut stdin).unwrap();
        drop(stdin);
        assert!(child.wait().unwrap().success());
        let got = probe(&out).unwrap().duration;
        assert!(
            (got - p.kept()).abs() < 0.15,
            "exported {got:.2}s, planned {:.2}s",
            p.kept()
        );
        let log = command("ffmpeg")
            .args(["-hide_banner", "-nostdin", "-i"])
            .arg(&out)
            .args([
                "-vn",
                "-af",
                "silencedetect=n=-40dB:d=0.6",
                "-f",
                "null",
                "-",
            ])
            .output()
            .unwrap();
        let log = String::from_utf8_lossy(&log.stderr);
        // Only the very end may read as silent (AAC padding).
        let long_pauses = log.lines().filter(|l| l.contains("silence_end")).count();
        eprintln!("source {dur:.2}s -> exported {got:.2}s, long pauses left: {long_pauses}");
        assert_eq!(long_pauses, 0, "{log}");
    }
}
