//! The Whisper model file: downloaded by the app on first use, then cached in
//! the user's data folder (macOS: ~/Library/Application Support/Editify,
//! Windows: %APPDATA%\Editify) and used offline from then on.

use std::fs::File;
use std::io::{Read, Write};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};

use crate::i18n::l;
use anyhow::{Context, Result, bail};
use sha2::{Digest, Sha256};

pub const FILE_NAME: &str = "ggml-large-v3-turbo-q5_0.bin";
const URL: &str =
    "https://huggingface.co/ggerganov/whisper.cpp/resolve/main/ggml-large-v3-turbo-q5_0.bin";
/// Pinned from a verified download (matches Hugging Face's X-Linked-ETag).
pub const SIZE: u64 = 574_041_195;
const SHA256: &str = "394221709cd5ad1f40c46e6031ca61bce88931e6e088c188294c6d5a55ffa7e2";

pub fn path() -> PathBuf {
    dirs::data_dir()
        .unwrap_or_else(std::env::temp_dir)
        .join("Editify")
        .join("models")
        .join(FILE_NAME)
}

pub fn is_installed() -> bool {
    std::fs::metadata(path())
        .map(|m| m.len() == SIZE)
        .unwrap_or(false)
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

/// Downloads the model, reporting `(done, total)` bytes. Writes to a `.part`
/// file and only moves it into place once the checksum matches.
pub fn download(mut progress: impl FnMut(u64, u64), cancel: &AtomicBool) -> Result<PathBuf> {
    let dest = path();
    if is_installed() {
        return Ok(dest);
    }
    let dir = dest
        .parent()
        .context(l("model klasörü yok", "no model folder"))?;
    std::fs::create_dir_all(dir)
        .with_context(|| t!("{} oluşturulamadı", "Couldn't create {}", dir.display()))?;
    let part = dest.with_extension("bin.part");

    let mut resp = ureq::get(URL).call().context(l(
        "Model indirilemedi (internet bağlantısını kontrol edin)",
        "Couldn't download the model (check your internet connection)",
    ))?;
    let total = resp
        .headers()
        .get("content-length")
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.parse().ok())
        .unwrap_or(SIZE);
    let mut reader = resp.body_mut().as_reader();
    let mut file = File::create(&part)
        .with_context(|| t!("{} yazılamadı", "Couldn't write {}", part.display()))?;
    let mut hasher = Sha256::new();
    let mut buf = vec![0u8; 1 << 20];
    let mut done = 0u64;
    loop {
        if cancel.load(Ordering::Relaxed) {
            drop(file);
            let _ = std::fs::remove_file(&part);
            bail!(t!("İndirme iptal edildi", "Download cancelled"));
        }
        let n = reader
            .read(&mut buf)
            .context(l("İndirme kesildi", "Download interrupted"))?;
        if n == 0 {
            break;
        }
        file.write_all(&buf[..n])?;
        hasher.update(&buf[..n]);
        done += n as u64;
        progress(done, total);
    }
    file.flush()?;
    drop(file);

    let digest = hex(&hasher.finalize());
    if done != SIZE || digest != SHA256 {
        let _ = std::fs::remove_file(&part);
        bail!(t!(
            "İndirilen model bozuk (boyut {done}, sha256 {digest}); tekrar deneyin",
            "The downloaded model is corrupt (size {done}, sha256 {digest}); please try again"
        ));
    }
    std::fs::rename(&part, &dest)?;
    Ok(dest)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn model_lives_in_editify_data_dir() {
        let p = path();
        assert!(p.ends_with(PathBuf::from("Editify").join("models").join(FILE_NAME)));
        const _: () = assert!(SHA256.len() == 64 && SIZE > 100_000_000);
    }
}
