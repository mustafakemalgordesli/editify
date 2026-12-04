use std::path::PathBuf;
use std::process::{Command, Stdio};

/// Folder name under `vendor/ffmpeg/` holding the bundled binaries for this platform.
pub const PLATFORM_DIR: &str = if cfg!(all(target_os = "macos", target_arch = "aarch64")) {
    "macos-arm64"
} else if cfg!(target_os = "macos") {
    "macos-x64"
} else if cfg!(target_os = "windows") {
    "windows-x64"
} else {
    "linux-x64"
};

fn exe_file(name: &str) -> String {
    if cfg!(windows) {
        format!("{name}.exe")
    } else {
        name.to_string()
    }
}

/// Places a bundled tool can live, in order of preference.
fn candidates(name: &str) -> Vec<PathBuf> {
    let file = exe_file(name);
    let mut c = Vec::new();
    if let Some(dir) = std::env::current_exe()
        .ok()
        .and_then(|e| e.parent().map(|p| p.to_path_buf()))
    {
        // Windows installer / portable zip: next to editify.exe.
        c.push(dir.join(&file));
        // macOS .app bundle: Contents/MacOS/editify -> Contents/Resources/.
        c.push(dir.join("../Resources").join(&file));
        // Linux .deb / AppImage: usr/bin/editify -> usr/lib/editify/.
        c.push(dir.join("../lib/editify").join(&file));
    }
    // Development checkout: binaries fetched/built by scripts/ into vendor/.
    c.push(
        PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("vendor/ffmpeg")
            .join(PLATFORM_DIR)
            .join(&file),
    );
    // Debug builds may fall back to a system install (e.g. Homebrew); release
    // builds must ship their own so users never need to install anything.
    if cfg!(debug_assertions) {
        for dir in ["/opt/homebrew/bin", "/usr/local/bin", "/usr/bin"] {
            c.push(PathBuf::from(dir).join(&file));
        }
    }
    c
}

/// Resolves an ffmpeg-family binary, preferring the copy shipped with the app.
pub fn tool(name: &str) -> PathBuf {
    candidates(name)
        .into_iter()
        .find(|p| p.is_file())
        .unwrap_or_else(|| PathBuf::from(exe_file(name)))
}

/// A `Command` for a bundled tool. On Windows it runs without flashing a console window.
pub fn command(name: &str) -> Command {
    #[allow(unused_mut)]
    let mut c = Command::new(tool(name));
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        c.creation_flags(CREATE_NO_WINDOW);
    }
    c
}

pub fn ffmpeg() -> Command {
    let mut c = command("ffmpeg");
    c.args(["-hide_banner", "-nostdin", "-loglevel", "error"]);
    c
}

pub fn ffmpeg_available() -> bool {
    ["ffmpeg", "ffprobe"].iter().all(|t| {
        command(t)
            .arg("-version")
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .map(|s| s.success())
            .unwrap_or(false)
    })
}

/// Reveals a file in Finder / Explorer.
pub fn reveal_in_file_manager(path: &std::path::Path) {
    let _ = if cfg!(target_os = "macos") {
        Command::new("open").arg("-R").arg(path).spawn()
    } else if cfg!(windows) {
        Command::new("explorer")
            .arg(format!("/select,{}", path.display()))
            .spawn()
    } else {
        Command::new("xdg-open")
            .arg(path.parent().unwrap_or(path))
            .spawn()
    };
}

/// Opens a web page or folder in the default app (browser, Finder, Explorer).
pub fn open_in_default_app(target: &str) {
    let _ = if cfg!(target_os = "macos") {
        Command::new("open").arg(target).spawn()
    } else if cfg!(windows) {
        Command::new("explorer").arg(target).spawn()
    } else {
        Command::new("xdg-open").arg(target).spawn()
    };
}

/// Modifier symbol for shortcut labels: ⌘ on macOS, Ctrl elsewhere.
pub fn shortcut(key: &str, shift: bool) -> String {
    match (cfg!(target_os = "macos"), shift) {
        (true, false) => format!("⌘{key}"),
        (true, true) => format!("⇧⌘{key}"),
        (false, false) => format!("Ctrl+{key}"),
        (false, true) => format!("Ctrl+Shift+{key}"),
    }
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

/// File names of `paths`, comma-separated (for messages).
pub fn path_list(paths: &[std::path::PathBuf]) -> String {
    paths
        .iter()
        .map(|p| {
            p.file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_else(|| p.display().to_string())
        })
        .collect::<Vec<_>>()
        .join(", ")
}

/// Merges `patch` into `target`: objects are merged key by key, anything
/// else (numbers, strings, arrays, null) replaces what was there.
pub fn merge_json(target: &mut serde_json::Value, patch: &serde_json::Value) {
    match (target, patch) {
        (serde_json::Value::Object(t), serde_json::Value::Object(p)) => {
            for (k, v) in p {
                match t.get_mut(k) {
                    Some(slot) if v.is_object() && slot.is_object() => merge_json(slot, v),
                    _ => {
                        t.insert(k.clone(), v.clone());
                    }
                }
            }
        }
        (t, p) => *t = p.clone(),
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
