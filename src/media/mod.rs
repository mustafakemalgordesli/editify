pub mod audio;
pub mod beats;
pub mod chroma;
pub mod color;
pub mod decoder;
pub mod effects;
pub mod encoder;
pub mod enhance;
pub mod export;
pub mod export_settings;
pub mod framing;
pub mod grade;
pub mod graph_file;
pub mod music;
pub mod probe;
pub mod recorder;
pub mod reverse;
pub mod sync;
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

/// ffmpeg input arguments that read `len` seconds of `clip` from source
/// time `src`. A photo is looped into a video stream of that length.
pub fn clip_input(clip: &crate::project::Clip, src: f64, len: f64) -> Vec<String> {
    use crate::util::num;
    let path = clip.path.to_string_lossy().into_owned();
    if clip.info.still {
        [
            "-loop".into(),
            "1".into(),
            "-framerate".into(),
            num(clip.info.fps),
            "-t".into(),
            num(len.max(0.04)),
            "-i".into(),
            path,
        ]
        .to_vec()
    } else {
        [
            "-ss".into(),
            num(src),
            "-t".into(),
            num(len),
            "-i".into(),
            path,
        ]
        .to_vec()
    }
}
