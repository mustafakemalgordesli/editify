//! Speech → timed words with whisper.cpp (compiled into the app).

use std::io::Read;
use std::path::Path;
use std::process::Stdio;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use anyhow::{Context, Result, anyhow, bail};
use whisper_rs::{
    DtwMode, DtwModelPreset, DtwParameters, FullParams, SamplingStrategy, WhisperContext,
    WhisperContextParameters,
};

use super::{Language, Word};
use crate::i18n::l;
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
        .context(l("ffmpeg başlatılamadı", "Couldn't start ffmpeg"))?;
    let mut bytes = Vec::new();
    child
        .stdout
        .take()
        .context(l("ffmpeg çıktısı yok", "No output from ffmpeg"))?
        .read_to_end(&mut bytes)?;
    let mut err = String::new();
    if let Some(mut e) = child.stderr.take() {
        let _ = e.read_to_string(&mut err);
    }
    if !child.wait()?.success() {
        bail!(t!(
            "Ses okunamadı: {}",
            "Couldn't read the audio: {}",
            err.trim()
        ));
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
        let path = model
            .to_str()
            .context(l("model yolu geçersiz", "invalid model path"))?;
        // DTW aligns every token to the audio using the model's attention:
        // far more accurate word times than the default timestamp heuristics,
        // which smear words across pauses.
        let mut params = WhisperContextParameters::default();
        params.dtw_parameters(DtwParameters {
            mode: DtwMode::ModelPreset {
                model_preset: DtwModelPreset::LargeV3Turbo,
            },
            ..DtwParameters::default()
        });
        let ctx = WhisperContext::new_with_params(path, params)
            .map_err(|e| anyhow!(t!("Model yüklenemedi: {e}", "Couldn't load the model: {e}")))?;
        Ok(Self { ctx })
    }
}

/// Whisper is trained on cleaned-up transcripts and tends to skip "um"s.
/// A prompt that itself contains hesitations makes it write them down,
/// which auto-cut needs to find them.
fn verbatim_prompt(language: Language) -> Option<&'static str> {
    match language {
        Language::Turkish => Some("Ee, şey, ııı, yani... Hmm, tamam, eee, başlayalım."),
        Language::English => {
            Some("Umm, let me think like, hmm... Okay, uh, here's what I'm, like, thinking.")
        }
        Language::Auto => None,
    }
}

fn is_punctuation_only(s: &str) -> bool {
    !s.is_empty()
        && s.chars()
            .all(|c| c.is_ascii_punctuation() || c == '…' || c == '¿' || c == '¡')
}

/// One recognised token: raw text bytes (may be a partial UTF-8 character)
/// and its DTW-aligned time in seconds.
struct Tok {
    bytes: Vec<u8>,
    t: f64,
}

/// A word lasts from its first token until the next word starts, but never
/// more than this past its last token, so pauses aren't counted as speech.
const WORD_TAIL: f64 = 0.3;
/// DTW times land a little after the sound starts (about 0.15–0.25 s when
/// measured against the audio); shift them back so captions aren't late.
const DTW_LAG: f64 = 0.15;

/// Builds words from tokens. A token starting with a space begins a new word;
/// bytes are joined before decoding so split UTF-8 characters (ş, ğ, ı…) survive.
fn words_from_tokens(segments: &[(Vec<Tok>, f64)]) -> Vec<(String, f64, f64)> {
    // (bytes, start, last token time, segment end)
    let mut raw: Vec<(Vec<u8>, f64, f64, f64)> = Vec::new();
    for (toks, seg_end) in segments {
        let mut first_in_segment = true;
        for tok in toks {
            if tok.bytes.is_empty() {
                continue;
            }
            let starts_word = tok.bytes[0] == b' ' || first_in_segment;
            first_in_segment = false;
            match raw.last_mut() {
                Some(w) if !starts_word => {
                    w.0.extend_from_slice(&tok.bytes);
                    w.2 = tok.t;
                }
                _ => raw.push((tok.bytes.clone(), tok.t, tok.t, *seg_end)),
            }
        }
    }
    let mut out = Vec::with_capacity(raw.len());
    let mut prev_start = f64::NEG_INFINITY;
    for i in 0..raw.len() {
        let (bytes, start, last, seg_end) = &raw[i];
        let start = start.max(prev_start);
        let next = raw.get(i + 1).map_or(f64::INFINITY, |w| w.1);
        // Segment ends come from Whisper's coarse timestamps and can fall
        // before the word really ends, so they only cap runaway tails.
        let end = next
            .min(last + WORD_TAIL)
            .min(seg_end + WORD_TAIL)
            .max(start + 0.05);
        out.push((String::from_utf8_lossy(bytes).into_owned(), start, end));
        prev_start = start;
    }
    out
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
    verbatim: bool,
    progress: impl FnMut(f32) + 'static,
    cancel: Arc<AtomicBool>,
) -> Result<Vec<Word>> {
    let audio = load_audio(media, range)?;
    if audio.len() < SAMPLE_RATE / 4 {
        bail!(t!(
            "Klipte konuşma için yeterli ses yok",
            "The clip doesn't have enough audio for speech"
        ));
    }
    {
        let mut state = transcriber.ctx.create_state().map_err(|e| {
            anyhow!(t!(
                "Whisper başlatılamadı: {e}",
                "Couldn't start Whisper: {e}"
            ))
        })?;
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
        if verbatim && let Some(prompt) = verbatim_prompt(language) {
            params.set_initial_prompt(prompt);
        }
        params.set_n_threads(
            std::thread::available_parallelism()
                .map_or(4, |n| n.get())
                .min(8) as i32,
        );
        // One segment per word, each with its own timestamps.
        params.set_token_timestamps(true);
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
                anyhow!(t!("İptal edildi", "Cancelled"))
            } else {
                anyhow!(t!(
                    "Yazıya dökme başarısız: {e}",
                    "Transcription failed: {e}"
                ))
            }
        })?;

        let eot = transcriber.ctx.token_eot();
        // Times are centiseconds from the start of the decoded audio.
        let secs = |cs: i64| range.0 + cs as f64 / 100.0;
        let segments: Vec<(Vec<Tok>, f64)> = state
            .as_iter()
            .map(|seg| {
                let toks = (0..seg.n_tokens())
                    .filter_map(|j| seg.get_token(j))
                    .filter(|t| t.token_id() < eot) // skip special/timestamp tokens
                    .map(|t| Tok {
                        bytes: t.to_bytes().map(|b| b.to_vec()).unwrap_or_default(),
                        t: (secs(t.token_data().t_dtw) - DTW_LAG).max(range.0),
                    })
                    .collect();
                (toks, secs(seg.end_timestamp()))
            })
            .collect();
        Ok(collect_words(words_from_tokens(&segments)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn builds_words_from_tokens() {
        let tok = |b: &[u8], t: f64| Tok {
            bytes: b.to_vec(),
            t,
        };
        // "dünya" split mid-character: 'ü' is 0xC3 0xBC.
        let seg = vec![
            tok(b" Merhaba", 1.0),
            tok(b",", 1.3),
            tok(b" d\xC3", 3.0),
            tok(b"\xBCnya", 3.2),
            tok(b"!", 3.4),
        ];
        let w = words_from_tokens(&[(seg, 4.0)]);
        assert_eq!(w.len(), 2);
        assert_eq!(w[0].0, " Merhaba,");
        assert_eq!(w[1].0, " dünya!");
        assert_eq!(w[0].1, 1.0);
        // The pause after "Merhaba," is not counted as part of the word.
        assert!((w[0].2 - 1.6).abs() < 1e-9);
        assert_eq!(w[1].1, 3.0);
        assert!(w[1].2 <= 4.0 && w[1].2 > 3.4);
    }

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
    fn speak_and_transcribe(voice: &str, text: &str, lang: Language) -> Option<(Vec<Word>, f64)> {
        use crate::subtitles::model;
        let dir = std::env::temp_dir().join("editify_stt");
        std::fs::create_dir_all(&dir).unwrap();
        let wav = dir.join(format!("{voice}.aiff"));
        if !crate::testing::have_model() || !crate::testing::say(voice, text, &wav) {
            return None;
        }
        let t = std::time::Instant::now();
        let tr = Transcriber::load(&model::path()).unwrap();
        let words = transcribe(
            &tr,
            &wav,
            (0.0, 60.0),
            lang,
            false,
            |_| {},
            Arc::new(AtomicBool::new(false)),
        )
        .unwrap();
        drop(tr);
        Some((words, t.elapsed().as_secs_f64()))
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
        let Some((words, secs)) = speak_and_transcribe("Yelda", text, Language::Turkish) else {
            return;
        };
        eprintln!("turkish took {secs:.1}s");
        check(&words, text);
    }

    #[cfg(target_os = "macos")]
    #[test]
    #[ignore]
    fn transcribes_english_speech() {
        let text = "Hello everyone, today I will show you our new video editing application.";
        let Some((words, secs)) = speak_and_transcribe("Samantha", text, Language::English) else {
            return;
        };
        eprintln!("english took {secs:.1}s");
        check(&words, text);
    }
}
