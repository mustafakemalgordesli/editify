//! Speech → timed words with whisper.cpp (compiled into the app).

use std::io::Read;
use std::path::Path;
use std::process::Stdio;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use anyhow::{Context, Result, anyhow, bail};
use whisper_rs::{FullParams, SamplingStrategy, WhisperContext, WhisperContextParameters};

use super::{Language, Word};
use crate::util::{command, num};

const SAMPLE_RATE: usize = 16_000;

/// Decodes `(start, len)` seconds of the file's first audio track to 16 kHz mono f32.
fn load_audio(media: &Path, range: (f64, f64)) -> Result<Vec<f32>> {
    let mut child = command("ffmpeg")
        .args(["-hide_banner", "-nostdin", "-loglevel", "error"])
        .args(["-ss", &num(range.0), "-t", &num(range.1)])
        .arg("-i")
        .arg(media)
        .args([
            "-vn",
            "-map",
            "0:a:0",
            "-ac",
            "1",
            "-ar",
            &SAMPLE_RATE.to_string(),
            "-f",
            "f32le",
            "-",
        ])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .context("ffmpeg başlatılamadı")?;
    let mut bytes = Vec::new();
    child
        .stdout
        .take()
        .context("ffmpeg çıktısı yok")?
        .read_to_end(&mut bytes)?;
    let mut err = String::new();
    if let Some(mut e) = child.stderr.take() {
        let _ = e.read_to_string(&mut err);
    }
    if !child.wait()?.success() {
        bail!("Ses okunamadı: {}", err.trim());
    }
    Ok(bytes
        .as_chunks::<4>()
        .0
        .iter()
        .map(|b| f32::from_le_bytes(*b))
        .collect())
}

/// A loaded Whisper model. Load once per batch of clips and drop it when the
/// batch is done: ggml's Metal backend aborts at process exit if a model is
/// still alive, so it must never be parked in a global.
pub struct Transcriber {
    ctx: WhisperContext,
}

impl Transcriber {
    pub fn load(model: &Path) -> Result<Self> {
        whisper_rs::install_logging_hooks();
        let path = model.to_str().context("model yolu geçersiz")?;
        let ctx = WhisperContext::new_with_params(path, WhisperContextParameters::default())
            .map_err(|e| anyhow!("Model yüklenemedi: {e}"))?;
        Ok(Self { ctx })
    }
}

fn is_punctuation_only(s: &str) -> bool {
    !s.is_empty()
        && s.chars()
            .all(|c| c.is_ascii_punctuation() || c == '…' || c == '¿' || c == '¡')
}

/// Turns word-level Whisper segments into words: drops special markers such
/// as `[MUSIC]`, and glues stray punctuation onto the previous word.
fn collect_words(segments: impl IntoIterator<Item = (String, f64, f64)>) -> Vec<Word> {
    let mut words: Vec<Word> = Vec::new();
    for (text, start, end) in segments {
        let text = text.trim();
        if text.is_empty()
            || (text.starts_with('[') && text.ends_with(']'))
            || text.starts_with("<|")
        {
            continue;
        }
        if is_punctuation_only(text) {
            if let Some(last) = words.last_mut() {
                last.text.push_str(text);
                last.end = last.end.max(end);
            }
            continue;
        }
        words.push(Word {
            text: text.to_string(),
            start,
            end: end.max(start + 0.05),
        });
    }
    words
}

/// Transcribes `(start, len)` seconds of `media`. Word times are returned in
/// the file's own (source) time. `progress` gets 0.0–1.0.
pub fn transcribe(
    transcriber: &Transcriber,
    media: &Path,
    range: (f64, f64),
    language: Language,
    progress: impl FnMut(f32) + 'static,
    cancel: Arc<AtomicBool>,
) -> Result<Vec<Word>> {
    let audio = load_audio(media, range)?;
    if audio.len() < SAMPLE_RATE / 4 {
        bail!("Klipte konuşma için yeterli ses yok");
    }
    {
        let mut state = transcriber
            .ctx
            .create_state()
            .map_err(|e| anyhow!("Whisper başlatılamadı: {e}"))?;
        let strategy = if cfg!(target_os = "macos") {
            // GPU makes beam search affordable; it is noticeably more accurate.
            SamplingStrategy::BeamSearch {
                beam_size: 5,
                patience: -1.0,
            }
        } else {
            SamplingStrategy::Greedy { best_of: 1 }
        };
        let mut params = FullParams::new(strategy);
        params.set_language(Some(language.code()));
        params.set_n_threads(
            std::thread::available_parallelism()
                .map_or(4, |n| n.get())
                .min(8) as i32,
        );
        // One segment per word, each with its own timestamps.
        params.set_token_timestamps(true);
        params.set_max_len(1);
        params.set_split_on_word(true);
        params.set_print_progress(false);
        params.set_print_realtime(false);
        params.set_print_special(false);
        params.set_print_timestamps(false);
        let mut progress = progress;
        params.set_progress_callback_safe(move |p: i32| progress(p as f32 / 100.0));
        // whisper-rs 0.16's `set_abort_callback_safe` casts its boxed closure
        // to the wrong type and aborts at random, so wire the raw callback to
        // the cancel flag directly. `cancel` outlives `state.full` below.
        unsafe extern "C" fn should_abort(flag: *mut std::ffi::c_void) -> bool {
            unsafe { (*(flag as *const AtomicBool)).load(Ordering::Relaxed) }
        }
        unsafe {
            params.set_abort_callback(Some(should_abort));
            params.set_abort_callback_user_data(Arc::as_ptr(&cancel) as *mut std::ffi::c_void);
        }

        state.full(params, &audio).map_err(|e| {
            if cancel.load(Ordering::Relaxed) {
                anyhow!("İptal edildi")
            } else {
                anyhow!("Yazıya dökme başarısız: {e}")
            }
        })?;

        let segments = state.as_iter().map(|s| {
            let text = s.to_str_lossy().map(|t| t.into_owned()).unwrap_or_default();
            // Timestamps are in centiseconds from the start of the audio.
            (
                text,
                range.0 + s.start_timestamp() as f64 / 100.0,
                range.0 + s.end_timestamp() as f64 / 100.0,
            )
        });
        Ok(collect_words(segments))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cleans_up_word_segments() {
        let segs = vec![
            (" Merhaba".to_string(), 1.0, 1.4),
            (",".to_string(), 1.4, 1.45),
            (" [MUSIC]".to_string(), 1.5, 2.0),
            (" dünya".to_string(), 2.0, 2.0),
            ("!".to_string(), 2.0, 2.1),
            ("   ".to_string(), 2.1, 2.2),
        ];
        let w = collect_words(segs);
        assert_eq!(w.len(), 2);
        assert_eq!(w[0].text, "Merhaba,");
        assert_eq!((w[0].start, w[0].end), (1.0, 1.45));
        assert_eq!(w[1].text, "dünya!");
        assert!(w[1].end > w[1].start);
    }

    /// Real speech through the real model (macOS `say` voices).
    /// Needs the model downloaded: `cargo test -- --ignored`.
    #[cfg(target_os = "macos")]
    fn speak_and_transcribe(voice: &str, text: &str, lang: Language) -> (Vec<Word>, f64) {
        use crate::subtitles::model;
        assert!(model::is_installed(), "model not downloaded");
        let dir = std::env::temp_dir().join("editify_stt");
        std::fs::create_dir_all(&dir).unwrap();
        let wav = dir.join(format!("{voice}.aiff"));
        let ok = std::process::Command::new("say")
            .args(["-v", voice, "-o"])
            .arg(&wav)
            .arg(text)
            .status()
            .unwrap();
        assert!(ok.success());
        let t = std::time::Instant::now();
        let tr = Transcriber::load(&model::path()).unwrap();
        let words = transcribe(
            &tr,
            &wav,
            (0.0, 60.0),
            lang,
            |_| {},
            Arc::new(AtomicBool::new(false)),
        )
        .unwrap();
        drop(tr);
        (words, t.elapsed().as_secs_f64())
    }

    #[cfg(target_os = "macos")]
    fn check(words: &[Word], expected: &str) {
        let norm = |s: &str| {
            s.to_lowercase()
                .chars()
                .filter(|c| c.is_alphanumeric())
                .collect::<String>()
        };
        let got: Vec<String> = words.iter().map(|w| norm(&w.text)).collect();
        let exp: Vec<String> = expected.split_whitespace().map(norm).collect();
        let hits = exp.iter().filter(|e| got.contains(e)).count();
        eprintln!(
            "got: {:?}",
            words
                .iter()
                .map(|w| format!("{}@{:.2}", w.text, w.start))
                .collect::<Vec<_>>()
        );
        assert!(
            hits * 10 >= exp.len() * 8,
            "only {hits}/{} words recognised",
            exp.len()
        );
        assert!(
            words.windows(2).all(|p| p[0].start <= p[1].start),
            "word times not ordered"
        );
        assert!(words.iter().all(|w| w.end >= w.start));
    }

    #[cfg(target_os = "macos")]
    #[test]
    #[ignore]
    fn transcribes_turkish_speech() {
        let text = "Merhaba arkadaşlar, bugün size yeni video düzenleme uygulamamızı göstereceğim.";
        let (words, secs) = speak_and_transcribe("Yelda", text, Language::Turkish);
        eprintln!("turkish took {secs:.1}s");
        check(&words, text);
    }

    #[cfg(target_os = "macos")]
    #[test]
    #[ignore]
    fn transcribes_english_speech() {
        let text = "Hello everyone, today I will show you our new video editing application.";
        let (words, secs) = speak_and_transcribe("Samantha", text, Language::English);
        eprintln!("english took {secs:.1}s");
        check(&words, text);
    }
}
