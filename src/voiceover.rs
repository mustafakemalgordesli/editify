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
    /// Seconds played, from `offset` in the file.
    pub duration: f64,
    /// Where in the file playback starts (trimmed from the front), seconds.
    pub offset: f64,
    /// Length of the whole file in seconds (0 in projects saved before
    /// trimming existed: then it's `offset + duration`).
    pub file_len: f64,
    pub volume_db: f32,
    /// Sound fade at the take's start and end, seconds.
    pub fade_in: f64,
    pub fade_out: f64,
    /// Clean up the voice with the speech enhancement chain.
    pub enhance: bool,
    /// The enhancement analysis, computed in the background.
    #[serde(skip)]
    pub analysis: Option<Analysis>,
    /// Subtitles, in the file's time (so trimming and splitting keep them in
    /// place; only the part inside the played window shows).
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
            offset: 0.0,
            file_len: 0.0,
            volume_db: 0.0,
            fade_in: 0.0,
            fade_out: 0.0,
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

    /// Length of the whole file.
    pub fn file_len(&self) -> f64 {
        self.file_len.max(self.offset + self.duration)
    }

    /// Timeline time of file time `file_t`.
    pub fn to_timeline(&self, file_t: f64) -> f64 {
        self.start + file_t - self.offset
    }

    /// File time at timeline time `t`.
    pub fn file_at(&self, t: f64) -> f64 {
        self.offset + t - self.start
    }

    /// The fades as played: each at most the take's length, together no
    /// longer than the take.
    pub fn fades(&self) -> (f64, f64) {
        let d = self.duration.max(0.0);
        let fi = self.fade_in.clamp(0.0, d);
        let fo = self.fade_out.clamp(0.0, d - fi);
        (fi, fo)
    }

    /// Captions inside the played window, with their index.
    pub fn visible_captions(&self) -> impl Iterator<Item = (usize, &crate::subtitles::Caption)> {
        let (a, b) = (self.offset, self.offset + self.duration);
        self.captions
            .iter()
            .enumerate()
            .filter(move |(_, c)| !c.words.is_empty() && c.end() > a && c.start() < b)
    }

    /// Moves the take's front edge to timeline time `t` (trimming or
    /// un-trimming), keeping the rest of the take where it is.
    pub fn trim_start_to(&mut self, t: f64) {
        let end = self.end();
        // Can't go before the file's start, the timeline's start, or past the end.
        let t = t.max(self.start - self.offset).max(0.0).min(end - MIN_TAKE);
        self.offset += t - self.start;
        self.start = t;
        self.duration = end - t;
    }

    /// Moves the take's back edge to timeline time `t`.
    pub fn trim_end_to(&mut self, t: f64) {
        let max = self.file_len() - self.offset;
        self.duration = (t - self.start).clamp(MIN_TAKE.min(max), max);
    }

    /// Splits at timeline time `t` into this take (before) and a new one
    /// (after, without an id). `None` if either part would be too short.
    pub fn split_at(&mut self, t: f64) -> Option<Voiceover> {
        if t - self.start < MIN_TAKE || self.end() - t < MIN_TAKE {
            return None;
        }
        let mut after = self.clone();
        after.id = 0;
        after.start = t;
        after.offset = self.file_at(t);
        after.duration = self.end() - t;
        after.caption_job = Default::default();
        // The fades stay at the take's outer ends, not at the cut.
        after.fade_in = 0.0;
        self.fade_out = 0.0;
        self.duration = t - self.start;
        Some(after)
    }

    /// Whether two takes are the same edit (the analysis is background state).
    pub fn same_edit(&self, o: &Voiceover) -> bool {
        self.id == o.id
            && self.path == o.path
            && self.start == o.start
            && self.duration == o.duration
            && self.offset == o.offset
            && self.file_len == o.file_len
            && self.volume_db == o.volume_db
            && self.fade_in == o.fade_in
            && self.fade_out == o.fade_out
            && self.enhance == o.enhance
            && self.captions == o.captions
    }
}

/// Rows for drawing `takes` so overlapping ones don't cover each other:
/// each take's row (in `takes` order) and the number of rows. Takes go,
/// earliest first, into the lowest row that's free at their start.
pub fn rows(takes: &[Voiceover]) -> (Vec<usize>, usize) {
    let spans: Vec<(f64, f64)> = takes.iter().map(|v| (v.start, v.end())).collect();
    rows_of(&spans)
}

/// [`rows`] for any (start, end) times.
pub fn rows_of(spans: &[(f64, f64)]) -> (Vec<usize>, usize) {
    let mut order: Vec<usize> = (0..spans.len()).collect();
    order.sort_by(|&a, &b| spans[a].0.total_cmp(&spans[b].0).then(a.cmp(&b)));
    let mut row_end: Vec<f64> = Vec::new();
    let mut row = vec![0; spans.len()];
    for i in order {
        let (start, end) = spans[i];
        // A touching take (one ends where the next starts) shares the row.
        let free = row_end.iter().position(|&e| e <= start + 1e-3);
        let r = free.unwrap_or_else(|| {
            row_end.push(0.0);
            row_end.len() - 1
        });
        row_end[r] = end;
        row[i] = r;
    }
    (row, row_end.len())
}

/// Shortest piece a trim or split leaves, seconds.
pub const MIN_TAKE: f64 = 0.2;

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
        let into = (t0 - v.start).max(0.0);
        let skip = v.offset + into;
        if skip > 0.0 {
            a.extend(["-ss".into(), num(skip)]);
        }
        // Only the played window (trimmed takes stop early).
        a.extend(["-t".into(), num((v.duration - into).max(0.01))]);
        a.extend(["-i".into(), v.path.to_string_lossy().into_owned()]);
    }
    a
}

/// `afade` filters for a take whose stream starts `into` seconds into the
/// take (empty without fades). Starting inside the fade-in, the rest of it
/// is played as a shorter fade.
fn fade_filters(v: &Voiceover, into: f64) -> String {
    let (fi, fo) = v.fades();
    let mut f = String::new();
    if fi > 0.005 && into < fi {
        f.push_str(&format!(",afade=t=in:st=0:d={}", num(fi - into)));
    }
    let left = v.duration - into;
    if fo > 0.005 && left > 0.0 {
        let st = (left - fo).max(0.0);
        f.push_str(&format!(",afade=t=out:st={}:d={}", num(st), num(left - st)));
    }
    f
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
        g.push_str(&fade_filters(v, (t0 - v.start).max(0.0)));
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
        assert_eq!(
            input_args(&[&a], 3.0),
            ["-ss", "1", "-t", "2", "-i", "/vo/take.wav"]
        );
        // A trimmed take starts reading at its offset and stops at its end.
        let mut c = take(2.0, 3.0);
        c.offset = 4.0;
        assert_eq!(
            input_args(&[&c], 0.0),
            ["-ss", "4", "-t", "3", "-i", "/vo/take.wav"]
        );
        assert_eq!(
            input_args(&[&c], 3.0),
            ["-ss", "5", "-t", "2", "-i", "/vo/take.wav"]
        );
        let g = mix(&[&a], 0, "ca", "out", 3.0, 17.0, 0.0);
        assert!(
            g.contains("adelay=0:all=1") && !g.contains("sidechaincompress"),
            "{g}"
        );
        assert!(g.contains("[vo0]anull,apad"));
    }

    #[test]
    fn fades_shape_the_take() {
        let mut a = take(2.0, 3.0);
        assert_eq!(fade_filters(&a, 0.0), "", "no fades: no filters");
        a.fade_in = 0.5;
        a.fade_out = 1.0;
        let g = mix(&[&a], 0, "ca", "out", 0.0, 10.0, 0.0);
        assert!(
            g.contains("afade=t=in:st=0:d=0.5,afade=t=out:st=2:d=1,adelay=2000"),
            "{g}"
        );
        // Starting 2.5 s into the take: past the fade-in, inside the fade-out.
        assert_eq!(fade_filters(&a, 2.5), ",afade=t=out:st=0:d=0.5");
        // Fades longer than the take are cut down to fit it.
        a.fade_in = 5.0;
        assert_eq!(a.fades(), (3.0, 0.0));
    }

    #[test]
    fn overlapping_takes_get_their_own_rows() {
        // a and b overlap; c follows a right after; d overlaps nothing.
        let takes = [
            take(0.0, 4.0),
            take(2.0, 4.0),
            take(4.0, 1.0),
            take(10.0, 1.0),
        ];
        assert_eq!(rows(&takes), (vec![0, 1, 0, 0], 2));
        assert_eq!(rows(&[]), (vec![], 0));
        // Split pieces touch, so they stay on one row.
        let mut a = take(0.0, 4.0);
        let b = a.split_at(2.0).unwrap();
        assert_eq!(rows(&[a, b]), (vec![0, 0], 1));
    }

    #[test]
    fn splitting_keeps_fades_at_the_outer_ends() {
        let mut a = take(0.0, 4.0);
        a.fade_in = 0.5;
        a.fade_out = 0.8;
        let b = a.split_at(2.0).unwrap();
        assert_eq!((a.fade_in, a.fade_out), (0.5, 0.0));
        assert_eq!((b.fade_in, b.fade_out), (0.0, 0.8));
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

    fn words(at: &[(f64, f64)]) -> crate::subtitles::Caption {
        crate::subtitles::Caption {
            translation: None,
            words: at
                .iter()
                .map(|&(start, end)| crate::subtitles::Word {
                    text: "w".into(),
                    start,
                    end,
                })
                .collect(),
        }
    }

    #[test]
    fn trimming_keeps_the_rest_of_the_take_in_place() {
        let mut v = take(10.0, 8.0);
        v.file_len = 8.0;
        v.captions = vec![words(&[(1.0, 1.5)]), words(&[(5.0, 5.5)])];
        // Trim 3 s off the front: the take's later content stays put.
        v.trim_start_to(13.0);
        assert_eq!((v.start, v.offset, v.duration), (13.0, 3.0, 5.0));
        assert_eq!(
            v.to_timeline(5.0),
            15.0,
            "the word at file 5 s is still at 15 s"
        );
        let shown: Vec<usize> = v.visible_captions().map(|(i, _)| i).collect();
        assert_eq!(shown, [1], "the trimmed-away line is hidden, not deleted");
        // Pulling the edge back can't go past the file's start.
        v.trim_start_to(0.0);
        assert_eq!((v.start, v.offset, v.duration), (10.0, 0.0, 8.0));
        // The back edge stops at the file's end and never leaves less than MIN_TAKE.
        v.trim_end_to(100.0);
        assert_eq!(v.duration, 8.0);
        v.trim_end_to(10.05);
        assert_eq!(v.duration, MIN_TAKE);
    }

    #[test]
    fn splitting_makes_two_takes_that_play_the_same_sound() {
        let mut v = take(10.0, 8.0);
        v.offset = 1.0;
        v.file_len = 9.0;
        let after = v.split_at(13.0).expect("splittable");
        assert_eq!((v.start, v.offset, v.duration), (10.0, 1.0, 3.0));
        assert_eq!(
            (after.start, after.offset, after.duration),
            (13.0, 4.0, 5.0)
        );
        assert_eq!(v.file_at(12.0), 3.0);
        assert_eq!(after.file_at(13.0), 4.0);
        assert!(v.split_at(10.1).is_none(), "too close to the edge");
    }
}
