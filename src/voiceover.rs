//! Voiceover takes: narration recorded over the timeline.
//!
//! Each take is a WAV file placed at a timeline time. In the export (and the
//! preview's timeline audio) the takes are mixed over the clips' sound, which
//! is turned down while a take plays, the way music ducks under speech.

use std::path::PathBuf;

use serde::{Deserialize, Serialize};

use crate::media::enhance::{Analysis, filter_chain};
use crate::util::num;

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct Voiceover {
    /// Session-only identity; reassigned on load.
    #[serde(skip)]
    pub id: u64,
    pub path: PathBuf,
    /// Timeline seconds where the take starts.
    pub start: f64,
    /// Length of the recording in seconds.
    pub duration: f64,
    pub volume_db: f32,
    /// Clean up the voice with the speech enhancement chain.
    pub enhance: bool,
    /// The enhancement analysis, computed in the background.
    #[serde(skip)]
    pub analysis: Option<Analysis>,
    /// Subtitles, in the take's own time (0 = its start).
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub captions: Vec<crate::subtitles::Caption>,
    #[serde(skip)]
    pub caption_job: crate::subtitles::CaptionJob,
}

impl Default for Voiceover {
    fn default() -> Self {
        Self {
            id: 0,
            path: PathBuf::new(),
            start: 0.0,
            duration: 0.0,
            volume_db: 0.0,
            enhance: true,
            analysis: None,
            captions: Vec::new(),
            caption_job: Default::default(),
        }
    }
}

impl Voiceover {
    pub fn end(&self) -> f64 {
        self.start + self.duration
    }

    /// Whether two takes are the same edit (the analysis is background state).
    pub fn same_edit(&self, o: &Voiceover) -> bool {
        self.id == o.id
            && self.path == o.path
            && self.start == o.start
            && self.duration == o.duration
            && self.volume_db == o.volume_db
            && self.enhance == o.enhance
            && self.captions == o.captions
    }
}

/// Default amount the clips' sound is turned down under a voiceover.
pub const DEFAULT_DUCK: f32 = 0.7;

/// The takes still audible from timeline time `t0` on.
pub fn audible_from(takes: &[Voiceover], t0: f64) -> Vec<&Voiceover> {
    takes
        .iter()
        .filter(|v| v.end() > t0 + 1e-3 && v.duration > 0.0 && v.path.is_file())
        .collect()
}

/// ffmpeg inputs for `takes` when the stream starts at timeline time `t0`.
pub fn input_args(takes: &[&Voiceover], t0: f64) -> Vec<String> {
    let mut a = Vec::new();
    for v in takes {
        let skip = (t0 - v.start).max(0.0);
        if skip > 0.0 {
            a.extend(["-ss".into(), num(skip)]);
        }
        a.extend(["-i".into(), v.path.to_string_lossy().into_owned()]);
    }
    a
}

/// Filters that lay `takes` (inputs from `first_input` on) over the clips'
/// sound `[clips]` into `[out]`, for a stream starting at `t0` that lasts
/// `len` seconds. The clips' sound ducks under the takes by `duck` (0..1).
pub fn mix(
    takes: &[&Voiceover],
    first_input: usize,
    clips: &str,
    out: &str,
    t0: f64,
    len: f64,
    duck: f32,
) -> String {
    let len_s = num(len.max(0.01));
    let mut g = String::new();
    let mut labels = String::new();
    for (k, v) in takes.iter().enumerate() {
        let delay_ms = ((v.start - t0).max(0.0) * 1000.0).round() as u64;
        g.push_str(&format!(
            "[{}:a]aresample=48000,aformat=sample_fmts=fltp:channel_layouts=stereo",
            first_input + k
        ));
        if v.enhance
            && let Some(a) = &v.analysis
        {
            g.push(',');
            g.push_str(&filter_chain(a));
        }
        if v.volume_db.abs() > 0.01 {
            g.push_str(&format!(",volume={}dB", num(v.volume_db as f64)));
        }
        g.push_str(&format!(",adelay={delay_ms}:all=1[vo{k}];"));
        labels.push_str(&format!("[vo{k}]"));
    }
    // All takes as one track exactly as long as the clips' sound.
    if takes.len() > 1 {
        g.push_str(&format!(
            "{labels}amix=inputs={}:duration=longest:normalize=0,",
            takes.len()
        ));
    } else {
        g.push_str(&format!("{labels}anull,"));
    }
    g.push_str(&format!(
        "apad=whole_dur={len_s},atrim=duration={len_s}[vob];"
    ));
    let limiter = "alimiter=limit=0.95:level=false";
    if duck <= 0.01 {
        g.push_str(&format!(
            "[{clips}][vob]amix=inputs=2:duration=first:normalize=0,{limiter}[{out}]"
        ));
    } else {
        // Gentler than music ducking: the video's own sound should stay
        // audible under narration (about -12 dB at the default amount).
        let ratio = 1.0 + duck as f64 * 5.0;
        g.push_str(&format!(
            "[vob]asplit[vob_mix][vob_sc];\
             [{clips}][vob_sc]sidechaincompress=threshold=0.03:ratio={}:attack=20:release=500:knee=2:level_sc=1[clips_ducked];\
             [clips_ducked][vob_mix]amix=inputs=2:duration=first:normalize=0,{limiter}[{out}]",
            num(ratio)
        ));
    }
    g
}

#[cfg(test)]
mod tests {
    use super::*;

    fn take(start: f64, duration: f64) -> Voiceover {
        Voiceover {
            path: "/vo/take.wav".into(),
            start,
            duration,
            ..Voiceover::default()
        }
    }

    #[test]
    fn takes_are_placed_relative_to_the_stream_start() {
        let a = take(2.0, 3.0);
        let b = take(10.0, 1.5);
        // From the start: both delayed to their places.
        let g = mix(&[&a, &b], 3, "ca", "va", 0.0, 20.0, 0.7);
        assert!(g.contains("[3:a]aresample=48000"), "{g}");
        assert!(
            g.contains("adelay=2000:all=1[vo0]") && g.contains("adelay=10000:all=1[vo1]"),
            "{g}"
        );
        assert!(g.contains("[vo0][vo1]amix=inputs=2:duration=longest:normalize=0,apad=whole_dur=20,atrim=duration=20[vob]"));
        assert!(g.contains("[ca][vob_sc]sidechaincompress"));
        assert!(g.ends_with("[va]"));
        // Starting at 3 s (mid-take): the first take is skipped into, not delayed.
        assert_eq!(input_args(&[&a], 3.0), ["-ss", "1", "-i", "/vo/take.wav"]);
        let g = mix(&[&a], 0, "ca", "out", 3.0, 17.0, 0.0);
        assert!(
            g.contains("adelay=0:all=1") && !g.contains("sidechaincompress"),
            "{g}"
        );
        assert!(g.contains("[vo0]anull,apad"));
    }

    #[test]
    fn edits_ignore_the_background_analysis() {
        let a = take(1.0, 2.0);
        let mut b = a.clone();
        b.analysis = Some(Analysis {
            noise_floor: -60.0,
            rms: -20.0,
            loudness: crate::media::enhance::Loudness {
                i: -20.0,
                tp: -3.0,
                lra: 5.0,
                thresh: -30.0,
                offset: 0.0,
            },
        });
        assert!(a.same_edit(&b));
        b.start = 1.5;
        assert!(!a.same_edit(&b));
    }

    /// Strength of frequency `f` in mono samples at 48 kHz (Goertzel).
    fn tone(samples: &[f32], f: f64) -> f64 {
        let k = 2.0 * (std::f64::consts::TAU * f / 48_000.0).cos();
        let (mut s1, mut s2) = (0.0, 0.0);
        for &x in samples {
            let s0 = x as f64 + k * s1 - s2;
            s2 = s1;
            s1 = s0;
        }
        (s1 * s1 + s2 * s2 - k * s1 * s2).sqrt() / samples.len() as f64
    }

    fn decode(args: Vec<String>) -> Vec<f32> {
        let out = crate::util::command("ffmpeg")
            .args(["-hide_banner", "-loglevel", "error"])
            .args(args)
            .args(["-ac", "1", "-ar", "48000", "-f", "f32le", "-"])
            .output()
            .unwrap();
        assert!(
            out.status.success(),
            "{}",
            String::from_utf8_lossy(&out.stderr)
        );
        out.stdout
            .as_chunks::<4>()
            .0
            .iter()
            .map(|b| f32::from_le_bytes(*b))
            .collect()
    }

    /// A 1 kHz "voice" take at 2–4 s over a 440 Hz "video" tone: the take is
    /// heard only there, and the video's sound ducks under it — in the export
    /// and in the preview's timeline audio started mid-take:
    /// `cargo test -- --ignored voiceover_mix`.
    #[test]
    #[ignore]
    fn voiceover_mixes_and_ducks() {
        use crate::media::probe::probe;
        use crate::project::Project;
        let dir = std::env::temp_dir().join("editify_voiceover");
        std::fs::create_dir_all(&dir).unwrap();
        let clip = dir.join("tone.mp4");
        assert!(
            crate::util::command("ffmpeg")
                .args([
                    "-y",
                    "-loglevel",
                    "error",
                    "-f",
                    "lavfi",
                    "-i",
                    "color=c=gray:s=320x240:r=25:d=6",
                    "-f",
                    "lavfi",
                    "-i",
                    "sine=frequency=440:duration=6",
                    "-shortest",
                    "-pix_fmt",
                    "yuv420p"
                ])
                .arg(&clip)
                .status()
                .unwrap()
                .success()
        );
        let wav = dir.join("take.wav");
        let voice: Vec<f32> = (0..96_000)
            .map(|i| (i as f32 * 1000.0 * std::f32::consts::TAU / 48_000.0).sin() * 0.3)
            .collect();
        crate::media::recorder::write_wav(&wav, 48_000, &voice).unwrap();
        let mut p = Project::default();
        p.add(clip.clone(), probe(&clip).unwrap());
        p.add_voiceover(Voiceover {
            path: wav.clone(),
            start: 2.0,
            duration: 2.0,
            enhance: false,
            ..Default::default()
        });
        assert_eq!(p.voiceover_duck, DEFAULT_DUCK);

        let out = dir.join("narrated.mp4");
        let st = crate::util::command("ffmpeg")
            .args(crate::media::export::build_args(
                &p,
                &out,
                crate::media::encoder::detect().unwrap(),
            ))
            .stdout(std::process::Stdio::null())
            .status()
            .unwrap();
        assert!(st.success());
        let a = decode(vec!["-i".into(), out.to_string_lossy().into_owned()]);
        let at = |t0: f64, t1: f64| &a[(t0 * 48_000.0) as usize..(t1 * 48_000.0) as usize];
        let (before, during) = (at(0.5, 1.5), at(2.5, 3.5));
        let (v_before, v_during) = (tone(before, 1000.0), tone(during, 1000.0));
        let (bg_before, bg_during) = (tone(before, 440.0), tone(during, 440.0));
        eprintln!(
            "export: voice {v_before:.4} → {v_during:.4}, video sound {bg_before:.4} → {bg_during:.4}"
        );
        assert!(
            v_during > 20.0 * v_before.max(1e-5),
            "voice only during the take"
        );
        assert!(
            bg_during < bg_before * 0.6,
            "video sound ducks under the voice"
        );
        assert!(
            (a.len() as f64 / 48_000.0 - 6.0).abs() < 0.1,
            "length unchanged"
        );

        // Preview audio starting mid-take (3 s): the voice is there at once.
        let pv = decode(crate::media::export::timeline_audio_args(&p, 3.0).unwrap());
        let first = &pv[..24_000];
        eprintln!("preview from 3 s: voice {:.4}", tone(first, 1000.0));
        assert!(tone(first, 1000.0) > 20.0 * v_before.max(1e-5));
        assert!((pv.len() as f64 / 48_000.0 - 3.0).abs() < 0.1);
    }
}
