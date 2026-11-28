//! Helpers for end-to-end tests that need things a machine may not have
//! (the Whisper model, macOS text-to-speech voices). Instead of failing,
//! such tests print why they were skipped and return.

use std::path::Path;

/// Speaks `text` into `out` with a macOS voice. Returns false (and the test
/// should return) when `say` or the voice isn't available, e.g. on CI.
pub fn say(voice: &str, text: &str, out: &Path) -> bool {
    let ok = std::process::Command::new("say")
        .args(["-v", voice, "-o"])
        .arg(out)
        .arg(text)
        .status()
        .map(|s| s.success())
        .unwrap_or(false)
        && out.metadata().map(|m| m.len() > 1000).unwrap_or(false);
    if !ok {
        eprintln!("skipped: text-to-speech voice '{voice}' is not available");
    }
    ok
}

/// Whether the Whisper model is downloaded; prints a skip notice if not.
pub fn have_model() -> bool {
    let ok = crate::subtitles::model::is_installed();
    if !ok {
        eprintln!("skipped: Whisper model not downloaded");
    }
    ok
}
