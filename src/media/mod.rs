pub mod audio;
pub mod chroma;
pub mod color;
pub mod decoder;
pub mod encoder;
pub mod enhance;
pub mod export;
pub mod export_settings;
pub mod framing;
pub mod grade;
pub mod music;
pub mod probe;
pub mod transition;
pub mod waveform;

use std::io::Read;
use std::process::Child;
use std::sync::{Arc, Mutex};

/// Shared handle to an ffmpeg child process so it can be killed from the UI thread.
pub type ChildHandle = Arc<Mutex<Option<Child>>>;

pub fn kill(child: &ChildHandle) {
    if let Ok(mut guard) = child.lock()
        && let Some(mut c) = guard.take()
    {
        let _ = c.kill();
        let _ = c.wait();
    }
}

/// Reads until `buf` is full or EOF; returns the number of bytes read.
pub fn read_full(r: &mut impl Read, buf: &mut [u8]) -> std::io::Result<usize> {
    let mut n = 0;
    while n < buf.len() {
        match r.read(&mut buf[n..]) {
            Ok(0) => break,
            Ok(k) => n += k,
            Err(e) if e.kind() == std::io::ErrorKind::Interrupted => {}
            Err(e) => return Err(e),
        }
    }
    Ok(n)
}
