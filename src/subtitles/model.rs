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
/// file and only moves it into place once the checksum matches. An
/// interrupted or cancelled download is resumed where it stopped.
pub fn download(progress: impl FnMut(u64, u64), cancel: &AtomicBool) -> Result<PathBuf> {
    let dest = path();
    if is_installed() {
        return Ok(dest);
    }
    let dir = dest
        .parent()
        .context(l("model klasörü yok", "no model folder"))?;
    std::fs::create_dir_all(dir)
        .with_context(|| t!("{} oluşturulamadı", "Couldn't create {}", dir.display()))?;
    download_to(URL, &dest, SIZE, SHA256, progress, cancel)?;
    Ok(dest)
}

/// How many times a dropped connection is retried before giving up.
const ATTEMPTS: u32 = 4;

/// Fetches `url` into `dest` (via `dest.part`), resuming a previous partial
/// download with an HTTP Range request, and verifies size and SHA-256.
fn download_to(
    url: &str,
    dest: &std::path::Path,
    size: u64,
    sha256: &str,
    mut progress: impl FnMut(u64, u64),
    cancel: &AtomicBool,
) -> Result<()> {
    let part = dest.with_extension("bin.part");
    let mut hasher = Sha256::new();
    // Whatever is already on disk counts (and goes into the checksum).
    let mut done = match File::open(&part) {
        Ok(mut f) => {
            let mut buf = vec![0u8; 1 << 20];
            let mut n_total = 0u64;
            loop {
                let n = f.read(&mut buf)?;
                if n == 0 {
                    break;
                }
                hasher.update(&buf[..n]);
                n_total += n as u64;
            }
            n_total
        }
        Err(_) => 0,
    };
    if done > size {
        // Not a prefix of this file: start over.
        let _ = std::fs::remove_file(&part);
        hasher = Sha256::new();
        done = 0;
    }
    let mut last_err = None;
    for _ in 0..ATTEMPTS {
        if done >= size {
            break;
        }
        let mut req = ureq::get(url);
        if done > 0 {
            req = req.header("Range", &format!("bytes={done}-"));
        }
        let mut resp = match req.call() {
            Ok(r) => r,
            Err(e) => {
                last_err = Some(anyhow::anyhow!(e));
                std::thread::sleep(std::time::Duration::from_millis(500));
                continue;
            }
        };
        // A server that ignores Range sends everything again: restart cleanly.
        if done > 0 && resp.status().as_u16() != 206 {
            hasher = Sha256::new();
            done = 0;
        }
        let mut file = std::fs::OpenOptions::new()
            .create(true)
            .write(true)
            .append(done > 0)
            .truncate(done == 0)
            .open(&part)
            .with_context(|| t!("{} yazılamadı", "Couldn't write {}", part.display()))?;
        let mut reader = resp.body_mut().as_reader();
        let mut buf = vec![0u8; 1 << 20];
        let ended = loop {
            if cancel.load(Ordering::Relaxed) {
                // Keep the part file: the next try resumes from here.
                bail!(t!("İndirme iptal edildi", "Download cancelled"));
            }
            match reader.read(&mut buf) {
                Ok(0) => break None,
                Ok(n) => {
                    file.write_all(&buf[..n])?;
                    hasher.update(&buf[..n]);
                    done += n as u64;
                    progress(done, size);
                }
                Err(e) => break Some(e),
            }
        };
        file.flush()?;
        match ended {
            None if done >= size => break,
            None => last_err = Some(anyhow::anyhow!("connection closed early")),
            Some(e) => last_err = Some(anyhow::anyhow!(e)),
        }
    }
    if done < size {
        let e = last_err.unwrap_or_else(|| anyhow::anyhow!("incomplete"));
        return Err(e.context(l(
            "İndirme kesildi; tekrar deneyince kaldığı yerden devam eder",
            "The download was interrupted; trying again continues where it stopped",
        )));
    }
    let digest = hex(&hasher.finalize());
    if done != size || digest != sha256 {
        let _ = std::fs::remove_file(&part);
        bail!(t!(
            "İndirilen model bozuk (boyut {done}, sha256 {digest}); tekrar deneyin",
            "The downloaded model is corrupt (size {done}, sha256 {digest}); please try again"
        ));
    }
    std::fs::rename(&part, dest)?;
    Ok(())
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

    /// A tiny HTTP server: the first connection is cut off after `cut`
    /// bytes; later ones honour `Range`. Returns the URL and the Range
    /// headers it saw.
    fn flaky_server(
        payload: Vec<u8>,
        cut: usize,
    ) -> (String, std::sync::Arc<std::sync::Mutex<Vec<String>>>) {
        use std::io::{BufRead, BufReader};
        use std::net::TcpListener;
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}/model.bin", listener.local_addr().unwrap());
        let ranges = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let seen = ranges.clone();
        std::thread::spawn(move || {
            for (n, stream) in listener.incoming().enumerate() {
                let mut stream = stream.unwrap();
                let mut reader = BufReader::new(stream.try_clone().unwrap());
                let mut start = 0usize;
                loop {
                    let mut line = String::new();
                    if reader.read_line(&mut line).unwrap_or(0) == 0 || line == "\r\n" {
                        break;
                    }
                    if let Some(v) = line.to_ascii_lowercase().strip_prefix("range: bytes=") {
                        start = v.trim().trim_end_matches('-').parse().unwrap();
                        seen.lock().unwrap().push(line.trim().to_string());
                    }
                }
                let body = &payload[start..];
                let (status, extra) = if start > 0 {
                    (
                        "206 Partial Content",
                        format!(
                            "Content-Range: bytes {start}-{}/{}\r\n",
                            payload.len() - 1,
                            payload.len()
                        ),
                    )
                } else {
                    ("200 OK", String::new())
                };
                let head = format!(
                    "HTTP/1.1 {status}\r\nContent-Length: {}\r\n{extra}Connection: close\r\n\r\n",
                    body.len()
                );
                let _ = stream.write_all(head.as_bytes());
                // First connection: send only part of the body, then drop it.
                let send = if n == 0 { &body[..cut] } else { body };
                let _ = stream.write_all(send);
                let _ = stream.flush();
            }
        });
        (url, ranges)
    }

    #[test]
    fn interrupted_download_resumes_with_range() {
        let payload: Vec<u8> = (0..300_000u32).map(|i| (i * 7 % 251) as u8).collect();
        let sha = hex(&Sha256::digest(&payload));
        let (url, ranges) = flaky_server(payload.clone(), 100_000);
        let dir = std::env::temp_dir().join(format!("editify_dl_{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let dest = dir.join("model.bin");
        let cancel = AtomicBool::new(false);
        let mut last = 0;
        download_to(
            &url,
            &dest,
            payload.len() as u64,
            &sha,
            |d, _| last = d,
            &cancel,
        )
        .unwrap();
        assert_eq!(std::fs::read(&dest).unwrap(), payload);
        assert_eq!(last, payload.len() as u64);
        // The second request picked up where the first was cut off.
        assert_eq!(ranges.lock().unwrap().as_slice(), ["range: bytes=100000-"]);
        assert!(!dest.with_extension("bin.part").exists());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn leftover_part_file_is_continued_not_restarted() {
        let payload: Vec<u8> = (0..200_000u32).map(|i| (i % 253) as u8).collect();
        let sha = hex(&Sha256::digest(&payload));
        // Server cut never triggers for a ranged first request (cut = full).
        let (url, ranges) = flaky_server(payload.clone(), payload.len() - 50_000);
        let dir = std::env::temp_dir().join(format!("editify_dl2_{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let dest = dir.join("model.bin");
        // A previous session left the first 50 000 bytes.
        std::fs::write(dest.with_extension("bin.part"), &payload[..50_000]).unwrap();
        download_to(
            &url,
            &dest,
            payload.len() as u64,
            &sha,
            |_, _| {},
            &AtomicBool::new(false),
        )
        .unwrap();
        assert_eq!(std::fs::read(&dest).unwrap(), payload);
        assert_eq!(ranges.lock().unwrap()[0], "range: bytes=50000-");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
