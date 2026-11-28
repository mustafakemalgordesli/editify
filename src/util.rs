use std::path::PathBuf;
use std::process::{Command, Stdio};

/// Resolves an ffmpeg-family binary. Apps launched from Finder don't inherit
/// the shell PATH, so the usual Homebrew locations are checked first.
pub fn tool(name: &str) -> PathBuf {
    for dir in ["/opt/homebrew/bin", "/usr/local/bin", "/usr/bin"] {
        let p = PathBuf::from(dir).join(name);
        if p.is_file() {
            return p;
        }
    }
    PathBuf::from(name)
}

pub fn ffmpeg() -> Command {
    let mut c = Command::new(tool("ffmpeg"));
    c.args(["-hide_banner", "-nostdin", "-loglevel", "error"]);
    c
}

pub fn ffmpeg_available() -> bool {
    ["ffmpeg", "ffprobe"].iter().all(|t| {
        Command::new(tool(t))
            .arg("-version")
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .map(|s| s.success())
            .unwrap_or(false)
    })
}

/// `mm:ss.cc` (or `h:mm:ss.cc` past an hour).
pub fn fmt_time(t: f64) -> String {
    let t = t.max(0.0);
    let cs = (t * 100.0).round() as u64;
    let (h, m, s, c) = (cs / 360_000, (cs / 6000) % 60, (cs / 100) % 60, cs % 100);
    if h > 0 {
        format!("{h}:{m:02}:{s:02}.{c:02}")
    } else {
        format!("{m:02}:{s:02}.{c:02}")
    }
}

/// Number formatting for ffmpeg arguments: fixed precision, no trailing zeros.
pub fn num(v: f64) -> String {
    let s = format!("{v:.6}");
    let s = s.trim_end_matches('0').trim_end_matches('.');
    if s.is_empty() || s == "-" {
        "0".into()
    } else {
        s.to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formats_time() {
        assert_eq!(fmt_time(0.0), "00:00.00");
        assert_eq!(fmt_time(65.5), "01:05.50");
        assert_eq!(fmt_time(3725.25), "1:02:05.25");
    }

    #[test]
    fn formats_numbers() {
        assert_eq!(num(2.0), "2");
        assert_eq!(num(0.5), "0.5");
        assert_eq!(num(1.0 / 3.0), "0.333333");
        assert_eq!(num(0.0), "0");
    }
}
