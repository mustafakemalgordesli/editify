use std::path::PathBuf;

use crate::i18n::l;
use crate::media::enhance::Analysis;
use crate::media::export::atempo_chain;
use crate::media::probe::MediaInfo;
use crate::media::transition::{Transition, TransitionKind};
use crate::subtitles::style::CaptionStyle;
use crate::subtitles::{Caption, CaptionJob};
use crate::util::num;

/// Which caption is showing: `(clip, caption)` or `(voiceover, caption)`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CaptionKey {
    Clip(usize, usize),
    Voiceover(usize, usize),
}

/// Shortest clip segment a split or trim may leave behind, in source seconds.
pub const MIN_LEN: f64 = 0.1;
/// How long a photo is when it is added to the timeline.
pub const DEFAULT_STILL: f64 = 3.0;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Rotation {
    #[default]
    R0,
    R90,
    R180,
    R270,
}

impl Rotation {
    pub fn next(self) -> Self {
        match self {
            Self::R0 => Self::R90,
            Self::R90 => Self::R180,
            Self::R180 => Self::R270,
            Self::R270 => Self::R0,
        }
    }

    pub fn degrees(self) -> u32 {
        match self {
            Self::R0 => 0,
            Self::R90 => 90,
            Self::R180 => 180,
            Self::R270 => 270,
        }
    }

    /// Clockwise rotation as an ffmpeg filter.
    pub fn filter(self) -> Option<&'static str> {
        match self {
            Self::R0 => None,
            Self::R90 => Some("transpose=1"),
            Self::R180 => Some("hflip,vflip"),
            Self::R270 => Some("transpose=2"),
        }
    }

    pub fn from_degrees(d: u32) -> Self {
        match d % 360 {
            90 => Self::R90,
            180 => Self::R180,
            270 => Self::R270,
            _ => Self::R0,
        }
    }

    pub fn swaps_dims(self) -> bool {
        matches!(self, Self::R90 | Self::R270)
    }
}

/// Automatic audio enhancement state. The source range the analysis was made
/// for is kept, so trimming a clip triggers a fresh analysis.
#[derive(Clone, Debug, Default, PartialEq)]
pub enum EnhanceState {
    #[default]
    Idle,
    Analyzing {
        range: (f64, f64),
    },
    Ready {
        range: (f64, f64),
        analysis: Analysis,
    },
    Failed {
        range: (f64, f64),
        error: String,
    },
}

#[derive(Clone, Debug)]
pub struct Clip {
    pub id: u64,
    pub path: PathBuf,
    pub info: MediaInfo,
    /// Source in/out points in seconds.
    pub in_s: f64,
    pub out_s: f64,
    pub speed: f64,
    pub muted: bool,
    pub rotation: Rotation,
    /// Whether the automatic speech enhancement chain is on.
    pub enhance: bool,
    pub enhance_state: EnhanceState,
    /// Subtitles, in this clip's source time.
    pub captions: Vec<Caption>,
    pub caption_job: CaptionJob,
    /// Which part of the frame stays visible when cropping to another shape:
    /// -1..1 horizontally (left..right) and vertically (top..bottom).
    pub framing: (f32, f32),
    /// Transition into the next clip (ignored on the last clip).
    pub transition: Transition,
    /// Green/blue screen removal, with the new background.
    pub key: Option<crate::media::chroma::ChromaKey>,
    /// Colour look, adjustments and vignette.
    pub grade: crate::media::grade::Grade,
    /// Slow zoom or pan over the clip.
    pub motion: crate::media::framing::Motion,
    /// Video effects, applied in order.
    pub effects: Vec<crate::media::effects::Effect>,
    /// Keyframed volume in dB (times from the clip's start on the timeline).
    pub volume: crate::keyframes::Track,
    /// Speed ramp: speed keyframes at source times (seconds from `in_s`).
    /// When set, it replaces the constant `speed`.
    pub speed_ramp: crate::keyframes::Track,
    /// Play backwards (from a reversed copy made in the background).
    pub reversed: bool,
    /// Sound fade in / fade out lengths, in timeline seconds (0 = none).
    pub fade_in: f64,
    pub fade_out: f64,
}

/// A stretch of a clip played at one speed.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Seg {
    /// Source times (absolute).
    pub s0: f64,
    pub s1: f64,
    /// Timeline time (from the clip's start) where it begins.
    pub t0: f64,
    pub v: f64,
}

impl Seg {
    pub fn t1(&self) -> f64 {
        self.t0 + (self.s1 - self.s0) / self.v
    }
}

/// Ready-made speed ramps, as `(name, [(fraction of the clip, speed)])`.
pub fn ramp_presets() -> Vec<(&'static str, Vec<(f64, f32)>)> {
    use crate::i18n::l;
    vec![
        (
            l("Montaj", "Montage"),
            vec![(0.0, 3.0), (0.35, 3.0), (0.5, 0.4), (0.65, 3.0), (1.0, 3.0)],
        ),
        (
            l("Kahraman", "Hero"),
            vec![
                (0.0, 1.0),
                (0.4, 1.0),
                (0.5, 0.25),
                (0.7, 0.25),
                (0.8, 1.0),
                (1.0, 1.0),
            ],
        ),
        (
            l("Mermi", "Bullet"),
            vec![
                (0.0, 1.0),
                (0.45, 1.0),
                (0.5, 0.15),
                (0.6, 0.15),
                (0.7, 2.5),
                (1.0, 2.5),
            ],
        ),
        (l("Hızlanan", "Speed up"), vec![(0.0, 0.5), (1.0, 3.0)]),
        (l("Yavaşlayan", "Slow down"), vec![(0.0, 3.0), (1.0, 0.5)]),
    ]
}

/// Speed limits for ramps.
pub const MIN_SPEED: f64 = 0.1;
pub const MAX_SPEED: f64 = 10.0;
/// A ramp is cut into at most this many constant-speed pieces.
const MAX_SEGS: usize = 120;

impl Clip {
    pub fn name(&self) -> String {
        self.path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| l("klip", "clip").into())
    }

    pub fn source_len(&self) -> f64 {
        (self.out_s - self.in_s).max(0.0)
    }

    pub fn timeline_len(&self) -> f64 {
        match self.segments().last() {
            Some(s) => s.t1(),
            None => 0.0,
        }
    }

    /// How long the clip can get by moving its end. A ramped clip isn't
    /// made longer: its speed past the end isn't set.
    pub fn longest_len(&self) -> f64 {
        if self.is_ramped() {
            self.timeline_len()
        } else {
            (self.info.duration - self.in_s).max(self.source_len()) / self.speed
        }
    }

    /// Moves the clip's end so it lasts `len` seconds on the timeline
    /// (at most [`Clip::longest_len`]).
    pub fn set_timeline_len(&mut self, len: f64) {
        let len = len.min(self.longest_len());
        if !self.is_ramped() {
            self.out_s = self.in_s + len * self.speed;
            return;
        }
        // The ramp is cut into pieces depending on the length: search.
        let (mut lo, mut hi) = (self.in_s, self.out_s);
        for _ in 0..40 {
            self.out_s = (lo + hi) / 2.0;
            if self.timeline_len() < len {
                lo = self.out_s;
            } else {
                hi = self.out_s;
            }
        }
        self.out_s = hi;
    }

    pub fn is_ramped(&self) -> bool {
        self.speed_ramp.is_animated()
    }

    /// The clip as constant-speed pieces. A ramp is sampled into short
    /// pieces (neighbours of almost the same speed merged), so preview and
    /// export map time identically.
    pub fn segments(&self) -> Vec<Seg> {
        let len = self.source_len();
        if !self.is_ramped() || len <= 0.0 {
            return vec![Seg {
                s0: self.in_s,
                s1: self.out_s,
                t0: 0.0,
                v: self.speed,
            }];
        }
        let n = ((len / 0.05).ceil() as usize).clamp(1, MAX_SEGS);
        let step = len / n as f64;
        let mut out: Vec<Seg> = Vec::new();
        let mut t = 0.0;
        for k in 0..n {
            let s0 = self.in_s + k as f64 * step;
            let mid = (k as f64 + 0.5) * step;
            let v = (self.speed_ramp.value_at(mid, self.speed as f32) as f64)
                .clamp(MIN_SPEED, MAX_SPEED);
            match out.last_mut() {
                // Merge into the previous piece, keeping the total time exact.
                Some(prev) if (v / prev.v - 1.0).abs() < 0.03 => {
                    let dt = (prev.s1 - prev.s0) / prev.v + step / v;
                    prev.s1 = s0 + step;
                    prev.v = (prev.s1 - prev.s0) / dt;
                }
                _ => out.push(Seg {
                    s0,
                    s1: s0 + step,
                    t0: t,
                    v,
                }),
            }
            t = out.last().map_or(0.0, Seg::t1);
        }
        if let Some(l) = out.last_mut() {
            l.s1 = self.out_s;
        }
        out
    }

    /// Source time shown `tau` seconds into the clip on the timeline.
    pub fn src_at(&self, tau: f64) -> f64 {
        let segs = self.segments();
        let seg = segs
            .iter()
            .find(|s| tau < s.t1())
            .unwrap_or(segs.last().expect("at least one piece"));
        (seg.s0 + (tau - seg.t0).max(0.0) * seg.v).clamp(self.in_s, self.out_s)
    }

    /// Timeline time (from the clip's start) at which source time `src` shows.
    pub fn tau_at(&self, src: f64) -> f64 {
        let segs = self.segments();
        let seg = segs
            .iter()
            .find(|s| src < s.s1)
            .unwrap_or(segs.last().expect("at least one piece"));
        seg.t0 + (src.clamp(self.in_s, self.out_s) - seg.s0).max(0.0) / seg.v
    }

    /// Speed at source time `src`.
    pub fn speed_at(&self, src: f64) -> f64 {
        let segs = self.segments();
        segs.iter()
            .find(|s| src < s.s1)
            .unwrap_or(segs.last().expect("at least one piece"))
            .v
    }

    /// Average speed (source length over timeline length).
    pub fn avg_speed(&self) -> f64 {
        self.source_len() / self.timeline_len().max(1e-9)
    }

    /// The video timing filter for a stream that starts at source time `from`:
    /// output timestamps are timeline time from that point.
    pub fn setpts(&self, from: f64) -> String {
        if !self.is_ramped() {
            return format!("setpts=(PTS-STARTPTS)/{}", num(self.speed));
        }
        // S = source seconds from in_s; piecewise-linear map to timeline time.
        let segs = self.segments();
        let rel = |s: f64| num(s - self.in_s);
        let mut e = {
            let l = segs.last().expect("at least one piece");
            format!("({}+(S-{})/{})", num(l.t0), rel(l.s0), num(l.v))
        };
        for s in segs.iter().rev().skip(1) {
            e = format!(
                "if(lt(S,{}),{}+(S-{})/{},{e})",
                rel(s.s1),
                num(s.t0),
                rel(s.s0),
                num(s.v)
            );
        }
        let e = e.replace('S', &format!("((PTS-STARTPTS)*TB+{})", rel(from)));
        format!("setpts='({e}-{})/TB'", num(self.tau_at(from)))
    }

    /// Displayed size after the clip's rotation.
    pub fn display_size(&self) -> (u32, u32) {
        let (w, h) = (self.info.width, self.info.height);
        if self.rotation.swaps_dims() {
            (h, w)
        } else {
            (w, h)
        }
    }

    /// Whether this clip contributes audio.
    pub fn plays_audio(&self) -> bool {
        self.info.has_audio && !self.muted
    }

    pub fn range(&self) -> (f64, f64) {
        (self.in_s, self.out_s)
    }

    /// The analysis to apply, if enhancement is on and up to date for the current trim.
    pub fn enhance_ready(&self) -> Option<&Analysis> {
        match &self.enhance_state {
            EnhanceState::Ready { range, analysis } if self.enhance && *range == self.range() => {
                Some(analysis)
            }
            _ => None,
        }
    }

    /// Enhancement is on but the analysis for the current trim is missing.
    pub fn enhance_pending(&self) -> bool {
        self.enhance && self.plays_audio() && self.enhance_ready().is_none()
    }

    /// True when a new analysis should be started (none running, none for this range).
    pub fn needs_analysis(&self) -> bool {
        if !self.enhance || !self.plays_audio() {
            return false;
        }
        match &self.enhance_state {
            EnhanceState::Idle => true,
            EnhanceState::Analyzing { .. } => false,
            EnhanceState::Ready { range, .. } | EnhanceState::Failed { range, .. } => {
                *range != self.range()
            }
        }
    }

    /// Audio filters for this clip after trimming: enhancement, then speed,
    /// then volume. (A ramped clip's speed is applied piecewise by the
    /// export's audio chain instead; see [`Clip::volume_filter`].)
    pub fn audio_filters(&self) -> Vec<String> {
        let mut f = Vec::new();
        if let Some(a) = self.enhance_ready() {
            f.push(crate::media::enhance::filter_chain(a));
        }
        if !self.is_ramped() {
            if (self.speed - 1.0).abs() > 1e-6 {
                f.extend(atempo_chain(self.speed));
            }
            f.extend(self.volume_filter());
        }
        f
    }

    /// The volume curve, for after the speed change (the clock is then the
    /// clip's timeline time).
    /// The sound fades as a `volume` filter on the clip's audio, which runs
    /// from timeline time `into` within the clip (0 unless playback starts
    /// part-way into it) to the clip's end.
    pub fn fade_filter(&self, into: f64) -> Option<String> {
        let (fi, fo) = (self.fade_in.max(0.0), self.fade_out.max(0.0));
        if fi <= 0.0 && fo <= 0.0 {
            return None;
        }
        let total = into + self.timeline_len();
        let mut parts = Vec::new();
        if fi > 0.0 {
            parts.push(format!("clip((t+{})/{},0,1)", num(into), num(fi)));
        }
        if fo > 0.0 {
            parts.push(format!("clip(({}-t)/{},0,1)", num(total - into), num(fo)));
        }
        Some(format!("volume='{}':eval=frame", parts.join("*")))
    }

    pub fn volume_filter(&self) -> Option<String> {
        self.volume.is_animated().then(|| {
            format!(
                "volume='pow(10,({})/20)':eval=frame",
                self.volume.expr("t", 0.0)
            )
        })
    }
}

#[derive(Clone, Default)]
pub struct Project {
    pub clips: Vec<Clip>,
    next_id: u64,
    pub caption_style: CaptionStyle,
    pub format: crate::media::framing::OutputFormat,
    pub fill: crate::media::framing::Fill,
    pub music: Option<crate::media::music::Music>,
    /// The project's media area: files imported but not necessarily on the
    /// timeline. Only references; the files stay where they are.
    pub media: Vec<PathBuf>,
    /// Export resolution, quality and frame rate.
    pub export: crate::media::export_settings::ExportSettings,
    /// Picture-in-picture videos over the main timeline.
    pub pips: Vec<crate::pip::Pip>,
    /// Recorded narration, in timeline time.
    pub voiceovers: Vec<crate::voiceover::Voiceover>,
    next_voiceover_id: u64,
    /// How much the clips' sound is turned down under a voiceover (0..1).
    pub voiceover_duck: f32,
    /// Sound effects, in timeline time.
    pub sfx: Vec<crate::sfx::Sfx>,
    pub(crate) last_sfx_id: u64,
    /// The whole video comes up from a colour at the start...
    pub opening: crate::edge_fade::EdgeFade,
    /// ...and goes down to one at the end.
    pub closing: crate::edge_fade::EdgeFade,
    /// Darkens the whole picture (0 = off, 0.25 = 25 %), under subtitles and
    /// titles, so text over busy footage stays readable.
    pub dim: f32,
    /// The bar that fills up as the video plays.
    pub progress: crate::progress_bar::ProgressBar,
    /// Text overlays, in timeline time.
    pub titles: Vec<crate::titles::Title>,
    next_title_id: u64,
    /// Timeline markers (seconds, sorted), set with M.
    pub markers: Vec<f64>,
    /// Bumped on every edit, so cached preview streams know to restart.
    pub revision: u64,
    /// Items whose media wasn't found on opening; saved back as they were.
    pub missing: crate::project_file::Missing,
}

/// Longest sound fade on a clip, in seconds.
pub const MAX_FADE: f64 = 10.0;

impl Project {
    pub fn add(&mut self, path: PathBuf, info: MediaInfo) {
        self.next_id += 1;
        // A photo starts as a few seconds; it can be made longer like any clip.
        let out_s = if info.still {
            DEFAULT_STILL.min(info.duration)
        } else {
            info.duration
        };
        self.clips.push(Clip {
            id: self.next_id,
            path,
            info,
            in_s: 0.0,
            out_s,
            speed: 1.0,
            muted: false,
            rotation: Rotation::R0,
            enhance: false,
            enhance_state: EnhanceState::Idle,
            captions: Vec::new(),
            caption_job: CaptionJob::Idle,
            framing: (0.0, 0.0),
            transition: Transition::default(),
            key: None,
            grade: Default::default(),
            motion: Default::default(),
            effects: Vec::new(),
            volume: Default::default(),
            speed_ramp: Default::default(),
            reversed: false,
            fade_in: 0.0,
            fade_out: 0.0,
        });
        self.touch();
    }

    /// Adds a title and returns its id.
    pub fn add_title(&mut self, mut title: crate::titles::Title) -> u64 {
        self.next_title_id += 1;
        title.id = self.next_title_id;
        self.titles.push(title);
        self.touch();
        self.next_title_id
    }

    /// Replaces all titles (undo/redo, opening a project); ids stay unique.
    pub fn set_titles(&mut self, titles: Vec<crate::titles::Title>) {
        let max = titles.iter().map(|t| t.id).max().unwrap_or(0);
        self.next_title_id = self.next_title_id.max(max);
        self.titles = titles;
        self.touch();
    }

    pub fn title_index(&self, id: u64) -> Option<usize> {
        self.titles.iter().position(|t| t.id == id)
    }

    /// Half the length of the transition after clip `i`, or 0 for a plain cut.
    /// Limited to half of each neighbouring clip, so transitions never overlap.
    pub fn transition_half(&self, i: usize) -> f64 {
        let (Some(a), Some(b)) = (self.clips.get(i), self.clips.get(i + 1)) else {
            return 0.0;
        };
        if a.transition.is_none() {
            return 0.0;
        }
        (a.transition.duration / 2.0)
            .min(a.timeline_len() / 2.0)
            .min(b.timeline_len() / 2.0)
            .max(0.0)
    }

    /// The transition playing at timeline time `t`:
    /// `(index of the outgoing clip, kind, progress 0..1, time of the cut)`.
    pub fn transition_at(&self, t: f64) -> Option<(usize, Transition, f64, f64)> {
        let mut cut = 0.0;
        for i in 0..self.clips.len().saturating_sub(1) {
            cut += self.clips[i].timeline_len();
            let h = self.transition_half(i);
            if h > 0.0 && t >= cut - h && t < cut + h {
                let p = (t - (cut - h)) / (2.0 * h);
                return Some((i, self.clips[i].transition, p, cut));
            }
            if cut - h > t {
                break;
            }
        }
        None
    }

    /// Half the time clip `i` and the next one overlap in the export.
    pub fn overlap_half(&self, i: usize) -> f64 {
        let part = self
            .clips
            .get(i)
            .map_or(0.0, |c| c.transition.kind.overlap());
        self.transition_half(i) * part
    }

    pub fn has_transitions(&self) -> bool {
        (0..self.clips.len()).any(|i| self.transition_half(i) > 0.0)
    }

    /// Replaces the timeline (undo/redo, opening a project). Ids stay unique.
    pub fn set_clips(&mut self, clips: Vec<Clip>) {
        let max = clips.iter().map(|c| c.id).max().unwrap_or(0);
        self.next_id = self.next_id.max(max);
        self.clips = clips;
        self.touch();
    }

    /// Adds a clip with explicit edit settings (used when loading a project).
    pub fn add_with(&mut self, path: PathBuf, info: MediaInfo, edit: impl FnOnce(&mut Clip)) {
        self.add(path, info);
        if let Some(c) = self.clips.last_mut() {
            edit(c);
        }
    }

    pub fn snapshot(&self) -> crate::history::Snapshot {
        crate::history::Snapshot {
            clips: self.clips.clone(),
            style: self.caption_style.clone(),
            format: self.format,
            fill: self.fill,
            music: self.music.clone(),
            titles: self.titles.clone(),
            media: self.media.clone(),
            voiceovers: self.voiceovers.clone(),
            pips: self.pips.clone(),
            voiceover_duck: self.voiceover_duck,
            sfx: self.sfx.clone(),
            markers: self.markers.clone(),
            opening: self.opening,
            closing: self.closing,
            dim: self.dim,
            progress: self.progress,
        }
    }

    /// Most the picture can be darkened.
    pub const MAX_DIM: f32 = 0.9;

    /// [`Self::dim`], kept in range.
    pub fn dim_amount(&self) -> f32 {
        if self.dim.is_finite() {
            self.dim.clamp(0.0, Self::MAX_DIM)
        } else {
            0.0
        }
    }

    /// How much of the opening/closing colour covers the picture at `t`.
    pub fn edge_cover(&self, t: f64) -> Option<(crate::edge_fade::EdgeColor, f32)> {
        crate::edge_fade::cover_at(&self.opening, &self.closing, self.duration(), t)
    }

    /// [`Project::cut_to_beats`] with the background music's beats, given
    /// in song time.
    pub fn cut_to_music(&mut self, song_beats: &[f64], every: usize) -> usize {
        let Some(m) = &self.music else {
            return 0;
        };
        // Clips may get longer, by up to `every` beats (1.1 s at most) each.
        let room = (every + 1) as f64 * 1.1 * self.clips.len() as f64;
        let beats = crate::media::beats::on_timeline(m, song_beats, self.duration() + room);
        self.cut_to_beats(&beats, every)
    }

    /// Trims clips so that the cuts fall on `beats` (timeline seconds,
    /// sorted). With `every` = 0 each cut goes to the beat nearest to it;
    /// otherwise each clip lasts that many beats, the last one too. A clip
    /// whose footage is too short gets the last beat it can reach. Returns
    /// how many clips changed.
    pub fn cut_to_beats(&mut self, beats: &[f64], every: usize) -> usize {
        /// Shorter clips would only flicker.
        const SHORTEST: f64 = 0.2;
        let n = self.clips.len();
        let (mut start, mut changed) = (0.0, 0);
        for (i, c) in self.clips.iter_mut().enumerate() {
            let len = c.timeline_len();
            if every == 0 && i + 1 == n {
                break; // its end isn't a cut
            }
            let (lo, hi) = (start + SHORTEST, start + c.longest_len() + 1e-6);
            let fits = |t: &f64| (lo..=hi).contains(t);
            let target = if every == 0 {
                let end = start + len;
                beats
                    .iter()
                    .copied()
                    .filter(fits)
                    .min_by(|a, b| (a - end).abs().total_cmp(&(b - end).abs()))
            } else {
                // Count from the beat this clip starts on (or just before).
                let first = beats.partition_point(|b| *b < start - 0.05);
                let on_beat = beats.get(first).is_some_and(|b| *b <= start + 0.05);
                let last = first + every - usize::from(!on_beat);
                beats.iter().take(last + 1).rev().copied().find(fits)
            };
            if let Some(t) = target
                && (t - start - len).abs() > 1e-3
            {
                c.set_timeline_len(t - start);
                changed += 1;
            }
            start += c.timeline_len();
        }
        if changed > 0 {
            self.touch();
        }
        changed
    }

    /// Adds a marker at `t`, or removes the one already within `near` of it.
    pub fn toggle_marker(&mut self, t: f64, near: f64) {
        match self.markers.iter().position(|m| (m - t).abs() <= near) {
            Some(i) => {
                self.markers.remove(i);
            }
            None => {
                self.markers.push(t.max(0.0));
                self.markers.sort_by(f64::total_cmp);
            }
        }
    }

    /// The first marker after `t` (`forward`) or before it.
    pub fn marker_from(&self, t: f64, forward: bool) -> Option<f64> {
        const EPS: f64 = 1e-3;
        if forward {
            self.markers.iter().copied().find(|&m| m > t + EPS)
        } else {
            self.markers.iter().rev().copied().find(|&m| m < t - EPS)
        }
    }

    /// Adds a picture-in-picture at timeline time `start` and returns its id.
    /// It lasts until the end of the timeline at most, and goes on the lowest
    /// overlay track that is free at that time.
    pub fn add_pip(&mut self, path: PathBuf, info: MediaInfo, start: f64) -> u64 {
        self.add_pip_on(path, info, start, 0)
    }

    /// Like [`Project::add_pip`], on `track` or, if that is taken at that
    /// time, the lowest free track above it.
    pub fn add_pip_on(&mut self, path: PathBuf, info: MediaInfo, start: f64, track: u32) -> u64 {
        self.next_id += 1;
        let id = self.next_id;
        let mut tmp = Project::default();
        tmp.add(path, info);
        let mut clip = tmp.clips.remove(0);
        clip.id = id;
        let room = (self.duration() - start).max(crate::project::MIN_LEN);
        clip.out_s = clip.out_s.min(clip.in_s + room);
        let mut pip = crate::pip::Pip::new(clip, start);
        pip.track = self.free_track(pip.start, pip.end(), track, None);
        self.pips.push(pip);
        self.touch();
        id
    }

    /// How many overlay tracks are in use.
    pub fn pip_tracks(&self) -> u32 {
        self.pips.iter().map(|p| p.track + 1).max().unwrap_or(0)
    }

    /// The lowest track from `from` up with nothing in `start..end`
    /// (the PiP `except` aside).
    pub fn free_track(&self, start: f64, end: f64, from: u32, except: Option<u64>) -> u32 {
        let mut t = from;
        while self
            .pips
            .iter()
            .any(|p| p.track == t && Some(p.id()) != except && p.overlaps(start, end))
        {
            t += 1;
        }
        t
    }

    /// After an edit to PiP `id` (its time or length): if it now overlaps
    /// another PiP on its track, it moves up to the next free track, rather
    /// than the PiP it ran into. Call before [`Project::touch`].
    pub fn clear_pip(&mut self, id: u64) {
        if let Some(i) = self.pip_index(id) {
            let p = &self.pips[i];
            self.pips[i].track = self.free_track(p.start, p.end(), p.track, Some(id));
        }
    }

    /// Moves a PiP one track up (on top of more) or down, to the nearest
    /// track that is free at its time. Returns whether it moved.
    pub fn move_pip_track(&mut self, id: u64, up: bool) -> bool {
        let Some(i) = self.pip_index(id) else {
            return false;
        };
        let (start, end, track) = (self.pips[i].start, self.pips[i].end(), self.pips[i].track);
        let free = |t: u32| {
            !self
                .pips
                .iter()
                .any(|p| p.track == t && p.id() != id && p.overlaps(start, end))
        };
        let to = if up {
            // Above the top track there is always room (a new track).
            Some(self.free_track(start, end, track + 1, Some(id)))
        } else {
            (0..track).rev().find(|&t| free(t))
        };
        match to {
            Some(t) if t != track => {
                self.pips[i].track = t;
                self.touch();
                true
            }
            _ => false,
        }
    }

    /// Keeps the overlay tracks tidy after an edit: a PiP that now overlaps
    /// an earlier one on its track moves up to the next free track, empty
    /// tracks close up, and the list is ordered by track (the order PiPs are
    /// drawn in, so higher tracks are on top).
    pub fn settle_pips(&mut self) {
        self.pips.sort_by_key(|p| p.track);
        for i in 1..self.pips.len() {
            let (start, end) = (self.pips[i].start, self.pips[i].end());
            // On its own track only earlier PiPs count (the earlier one stays);
            // when moving up, it needs a track free of every other PiP, so no
            // one else has to move because of it.
            let clash = |pips: &[crate::pip::Pip], t: u32, all: bool| {
                pips.iter().enumerate().any(|(j, q)| {
                    j != i && (all || j < i) && q.track == t && q.overlaps(start, end)
                })
            };
            let mut t = self.pips[i].track;
            if clash(&self.pips, t, false) {
                t += 1;
                while clash(&self.pips, t, true) {
                    t += 1;
                }
            }
            self.pips[i].track = t;
        }
        let mut used: Vec<u32> = self.pips.iter().map(|p| p.track).collect();
        used.sort_unstable();
        used.dedup();
        for p in &mut self.pips {
            p.track = used.binary_search(&p.track).unwrap_or(0) as u32;
        }
        self.pips.sort_by_key(|p| p.track);
    }

    pub fn pip_index(&self, id: u64) -> Option<usize> {
        self.pips.iter().position(|p| p.id() == id)
    }

    /// Replaces all PiPs (undo, opening a project); ids stay unique.
    pub fn set_pips(&mut self, pips: Vec<crate::pip::Pip>) {
        let max = pips.iter().map(|p| p.id()).max().unwrap_or(0);
        self.next_id = self.next_id.max(max);
        self.pips = pips;
        self.touch();
    }

    /// Adds a take and returns its id. The first take turns on ducking.
    pub fn add_voiceover(&mut self, mut v: crate::voiceover::Voiceover) -> u64 {
        if self.voiceovers.is_empty() && self.voiceover_duck == 0.0 {
            self.voiceover_duck = crate::voiceover::DEFAULT_DUCK;
        }
        self.next_voiceover_id += 1;
        v.id = self.next_voiceover_id;
        self.voiceovers.push(v);
        self.touch();
        self.next_voiceover_id
    }

    /// Turns the background music into a speech track: a voiceover from the
    /// start of the timeline, which can get subtitles and ducks the video's
    /// sound. Returns the take's id.
    pub fn music_to_speech(&mut self) -> Option<u64> {
        let m = self.music.take()?;
        Some(self.add_voiceover(crate::voiceover::Voiceover {
            path: m.path,
            start: 0.0,
            duration: m.duration,
            file_len: m.duration,
            ..Default::default()
        }))
    }

    /// What "Create subtitles" transcribes: `(clip ids, voiceover ids)`.
    /// Clips without sound and reversed clips (no subtitles) are left out.
    pub fn caption_sources(&self, source: CaptionSource) -> (Vec<u64>, Vec<u64>) {
        let (speech, video) = source.resolve(!self.voiceovers.is_empty());
        let clips = if video {
            self.clips
                .iter()
                .filter(|c| c.info.has_audio && !c.reversed)
                .map(|c| c.id)
                .collect()
        } else {
            Vec::new()
        };
        let takes = if speech {
            self.voiceovers.iter().map(|v| v.id).collect()
        } else {
            Vec::new()
        };
        (clips, takes)
    }

    /// Replaces all takes (undo, opening a project), keeping finished analyses.
    pub fn set_voiceovers(&mut self, mut takes: Vec<crate::voiceover::Voiceover>) {
        for t in &mut takes {
            if t.analysis.is_none()
                && let Some(old) = self.voiceovers.iter().find(|o| o.path == t.path)
            {
                t.analysis = old.analysis.clone();
            }
        }
        let max = takes.iter().map(|t| t.id).max().unwrap_or(0);
        self.next_voiceover_id = self.next_voiceover_id.max(max);
        self.voiceovers = takes;
        self.touch();
    }

    pub fn voiceover_index(&self, id: u64) -> Option<usize> {
        self.voiceovers.iter().position(|v| v.id == id)
    }

    /// Adds files to the media area (skipping ones already there).
    /// Returns how many were new.
    pub fn add_media(&mut self, files: &[PathBuf]) -> usize {
        let before = self.media.len();
        for f in files {
            if !self.media.contains(f) {
                self.media.push(f.clone());
            }
        }
        self.media.len() - before
    }

    /// Whether `path` is used anywhere in the edit: a clip or its
    /// green-screen background, a PiP, a take, a logo, a sound or the music.
    pub fn uses(&self, path: &std::path::Path) -> bool {
        self.clips.iter().any(|c| {
            c.path == path
                || (c.key.as_ref()).is_some_and(|k| {
                    k.background.path() == Some(path)
                        || k.missing_background.as_ref().and_then(|b| b.path()) == Some(path)
                })
        }) || self.pips.iter().any(|p| p.clip.path == path)
            || self.voiceovers.iter().any(|v| v.path == path)
            || self.titles.iter().any(|t| t.image.as_deref() == Some(path))
            || self.music.as_ref().is_some_and(|m| m.path == path)
            || self.sfx.iter().any(|s| s.path == path)
            || self.missing.uses(path)
    }

    /// Gives up on the media that wasn't found on opening: nothing of it is
    /// saved any more.
    pub fn forget_missing(&mut self, files: &[PathBuf]) {
        self.missing = Default::default();
        for k in self.clips.iter_mut().filter_map(|c| c.key.as_mut()) {
            k.missing_background = None;
        }
        self.titles
            .retain(|t| !t.image.as_ref().is_some_and(|i| files.contains(i)));
        self.media.retain(|m| !files.contains(m));
        self.touch();
    }

    /// Points everything that used `from` at `to` (after a file was moved).
    pub fn relink(&mut self, from: &std::path::Path, to: &std::path::Path) {
        let mut s = self.snapshot();
        s.relink(from, to);
        self.clips = s.clips;
        self.pips = s.pips;
        self.voiceovers = s.voiceovers;
        self.titles = s.titles;
        self.music = s.music;
        self.sfx = s.sfx;
        self.media = s.media;
        self.touch();
    }

    /// Adds a black picture `len` seconds long at the end, so sound added
    /// without any video (speech, music) has a picture to play over.
    /// `path` is a black image (see [`black_frame`]). Returns the clip id.
    pub fn add_black(&mut self, path: PathBuf, len: f64) -> u64 {
        let len = len.max(0.1);
        let info = MediaInfo {
            duration: len.max(crate::media::probe::STILL_LENGTH),
            width: BLACK_SIZE.0,
            height: BLACK_SIZE.1,
            fps: 30.0,
            has_audio: false,
            hdr: None,
            still: true,
        };
        self.add_with(path, info, |c| c.out_s = len);
        self.touch();
        self.next_id
    }

    /// Adds a clip at timeline position `idx` (clamped).
    pub fn insert(&mut self, idx: usize, path: PathBuf, info: MediaInfo) {
        self.add(path, info);
        let last = self.clips.len() - 1;
        self.move_clip(last, idx.min(last));
    }

    /// The caption showing at timeline time `t`: `(clip index, caption index, word index)`.
    pub fn caption_at(&self, t: f64) -> Option<(usize, usize, usize)> {
        let (i, src) = self.locate(t)?;
        if self.clips[i].reversed {
            return None; // reversed speech: no subtitles
        }
        let (ci, wi) = crate::subtitles::active_at(&self.clips[i].captions, src)?;
        Some((i, ci, wi))
    }

    /// The caption on screen at timeline time `t`, from a voiceover (which
    /// wins where it overlaps clip captions) or a clip, with the spoken word.
    pub fn caption_shown(&self, t: f64) -> Option<(CaptionKey, &Caption, usize)> {
        for (vi, v) in self.voiceovers.iter().enumerate() {
            if t >= v.start
                && t < v.end()
                && let Some((ci, wi)) = crate::subtitles::active_at(&v.captions, v.file_at(t))
            {
                return Some((CaptionKey::Voiceover(vi, ci), &v.captions[ci], wi));
            }
        }
        let (i, ci, wi) = self.caption_at(t)?;
        Some((CaptionKey::Clip(i, ci), &self.clips[i].captions[ci], wi))
    }

    /// All captions mapped to the output timeline: `(start, end, text)`.
    /// Parts trimmed away are cut off; fully hidden captions are skipped.
    /// Replaces every subtitle with `cues` (timeline seconds, e.g. from an
    /// .srt file). Each cue goes onto the clips it plays over, in their
    /// source time, so it stays with the picture when clips are edited; a
    /// cue across a cut is split between the two clips. Returns how many
    /// cues were placed and how many fell outside the clips.
    #[cfg(test)]
    pub fn import_captions(&mut self, cues: &[(f64, f64, String)]) -> (usize, usize) {
        let cues: Vec<_> = cues
            .iter()
            .map(|(a, b, t)| (*a, *b, t.clone(), None))
            .collect();
        self.import_cues(&cues)
    }

    /// [`Self::import_captions`] with an optional translation per cue.
    pub fn import_cues(&mut self, cues: &[(f64, f64, String, Option<String>)]) -> (usize, usize) {
        for c in &mut self.clips {
            c.captions.clear();
            c.caption_job = CaptionJob::Idle;
        }
        for v in &mut self.voiceovers {
            v.captions.clear();
        }
        let (mut placed, mut skipped) = (0, 0);
        for (a, b, text, translation) in cues {
            let mut start = 0.0;
            let mut any = false;
            for c in &mut self.clips {
                let len = c.timeline_len();
                let (t0, t1) = ((a - start).max(0.0), (b - start).min(len));
                start += len;
                // Reversed clips don't show subtitles; slivers are left out.
                if c.reversed || t1 - t0 < 0.05 {
                    continue;
                }
                let mut cap = Caption {
                    translation: translation.clone(),
                    words: vec![crate::subtitles::Word {
                        text: String::new(),
                        start: c.src_at(t0),
                        end: c.src_at(t1),
                    }],
                };
                cap.set_text(text);
                if !cap.words.is_empty() {
                    c.captions.push(cap);
                    any = true;
                }
            }
            if any {
                placed += 1;
            } else {
                skipped += 1;
            }
        }
        for c in &mut self.clips {
            c.captions.sort_by(|x, y| x.start().total_cmp(&y.start()));
        }
        self.touch();
        (placed, skipped)
    }

    pub fn timeline_captions(&self) -> Vec<(f64, f64, String)> {
        self.timeline_captions_bilingual()
            .into_iter()
            .map(|(s, e, t, _)| (s, e, t))
            .collect()
    }

    /// [`Self::timeline_captions`] with each caption's translation.
    pub fn timeline_captions_bilingual(&self) -> Vec<(f64, f64, String, Option<String>)> {
        let mut out = Vec::new();
        let mut start = 0.0;
        for c in &self.clips {
            if c.reversed {
                start += c.timeline_len();
                continue;
            }
            for cap in &c.captions {
                let (s, e) = (cap.start().max(c.in_s), cap.end().min(c.out_s));
                if e > s && !cap.words.is_empty() {
                    out.push((
                        start + c.tau_at(s),
                        start + c.tau_at(e),
                        cap.text(),
                        cap.translation.clone(),
                    ));
                }
            }
            start += c.timeline_len();
        }
        for v in &self.voiceovers {
            let (a, b) = (v.offset, v.offset + v.duration);
            for (_, cap) in v.visible_captions() {
                out.push((
                    v.to_timeline(cap.start().max(a)),
                    v.to_timeline(cap.end().min(b)),
                    cap.text(),
                    cap.translation.clone(),
                ));
            }
        }
        out.sort_by(|a, b| a.0.total_cmp(&b.0));
        out
    }

    pub fn has_captions(&self) -> bool {
        self.clips
            .iter()
            .any(|c| !c.captions.is_empty() && !c.reversed)
            || self.voiceovers.iter().any(|v| !v.captions.is_empty())
    }

    /// Replaces clip `idx` with one piece per kept source range (auto-cut).
    /// The first piece keeps the clip's id; each piece keeps the captions it
    /// overlaps, with hesitation words removed when `drop_fillers` is set.
    pub fn apply_cut(&mut self, idx: usize, keep: &[(f64, f64)], drop_fillers: bool) {
        if idx >= self.clips.len() || keep.is_empty() {
            return;
        }
        let mut original = self.clips.remove(idx);
        if drop_fillers {
            for cap in &mut original.captions {
                cap.words.retain(|w| !crate::autocut::is_filler(&w.text));
            }
            original.captions.retain(|c| !c.words.is_empty());
        }
        for (n, &(s, e)) in keep.iter().enumerate() {
            let mut piece = original.clone();
            if n > 0 {
                self.next_id += 1;
                piece.id = self.next_id;
            }
            piece.volume = original.volume.shifted(-original.tau_at(s));
            piece.speed_ramp = original.speed_ramp.shifted(-(s - original.in_s));
            piece.in_s = s;
            piece.out_s = e;
            piece.captions.retain(|c| c.end() > s && c.start() < e);
            if n + 1 < keep.len() {
                piece.transition.kind = TransitionKind::None;
                piece.fade_out = 0.0;
            }
            if n > 0 {
                piece.fade_in = 0.0;
            }
            self.clips.insert(idx + n, piece);
        }
        self.touch();
    }

    pub fn touch(&mut self) {
        self.revision += 1;
        self.settle_pips();
    }

    pub fn duration(&self) -> f64 {
        self.clips.iter().map(Clip::timeline_len).sum()
    }

    /// How far the timeline has anything: the clips, and speech takes,
    /// titles or overlays that run past them (so they can be seen).
    pub fn timeline_extent(&self) -> f64 {
        let ends = self
            .voiceovers
            .iter()
            .map(|v| v.end())
            .chain(self.titles.iter().map(|t| t.end))
            .chain(self.pips.iter().map(|p| p.end()));
        ends.fold(self.duration(), f64::max)
    }

    pub fn index_of(&self, id: u64) -> Option<usize> {
        self.clips.iter().position(|c| c.id == id)
    }

    /// Timeline time at which clip `idx` starts.
    pub fn clip_start(&self, idx: usize) -> f64 {
        self.clips[..idx].iter().map(Clip::timeline_len).sum()
    }

    /// Maps a timeline time to `(clip index, source time)`.
    pub fn locate(&self, t: f64) -> Option<(usize, f64)> {
        if t < 0.0 {
            return None;
        }
        let mut start = 0.0;
        for (i, c) in self.clips.iter().enumerate() {
            let len = c.timeline_len();
            if t < start + len {
                return Some((i, c.src_at(t - start)));
            }
            start += len;
        }
        None
    }

    /// Splits the clip under `t` in two. Returns false if `t` is too close to an edge.
    pub fn split_at(&mut self, t: f64) -> bool {
        let Some((i, src)) = self.locate(t) else {
            return false;
        };
        let c = &self.clips[i];
        if src - c.in_s < MIN_LEN || c.out_s - src < MIN_LEN {
            return false;
        }
        self.next_id += 1;
        let mut second = c.clone();
        second.id = self.next_id;
        second.in_s = src;
        second.volume = second.volume.shifted(-c.tau_at(src));
        second.speed_ramp = second.speed_ramp.shifted(-(src - c.in_s));
        let cut = self.clips[i].tau_at(src);
        second.effects = crate::media::effects::split(&mut self.clips[i].effects, cut);
        self.clips[i].out_s = src;
        self.clips[i].fade_out = 0.0;
        second.fade_in = 0.0;
        // The original transition stays at the original end (on the second half).
        self.clips[i].transition.kind = TransitionKind::None;
        self.clips.insert(i + 1, second);
        self.touch();
        true
    }

    /// Puts a copy of `clip` (with a new id) at timeline position `idx`
    /// (clamped) and returns the new id. Settings and subtitles come along.
    pub fn insert_copy(&mut self, idx: usize, mut clip: Clip) -> u64 {
        self.next_id += 1;
        clip.id = self.next_id;
        clip.caption_job = CaptionJob::Idle;
        let idx = idx.min(self.clips.len());
        self.clips.insert(idx, clip);
        self.touch();
        self.next_id
    }

    /// Adds a copy of `title` moved to start at timeline time `start`, keeping
    /// its length; returns the new id.
    pub fn paste_title(&mut self, mut title: crate::titles::Title, start: f64) -> u64 {
        let len = title.end - title.start;
        title.start = start.max(0.0);
        title.end = title.start + len;
        self.add_title(title)
    }

    /// Adds a copy of `pip` (with a new id) starting at timeline time `start`;
    /// returns the new id.
    pub fn paste_pip(&mut self, mut pip: crate::pip::Pip, start: f64) -> u64 {
        self.next_id += 1;
        pip.clip.id = self.next_id;
        pip.clip.caption_job = CaptionJob::Idle;
        pip.start = start.max(0.0);
        pip.track = self.free_track(pip.start, pip.end(), pip.track, None);
        self.pips.push(pip);
        self.touch();
        self.next_id
    }

    pub fn move_clip(&mut self, from: usize, to: usize) {
        if from >= self.clips.len() {
            return;
        }
        let to = to.min(self.clips.len() - 1);
        if from != to {
            let c = self.clips.remove(from);
            self.clips.insert(to, c);
            self.touch();
        }
    }

    pub fn remove(&mut self, idx: usize) {
        if idx < self.clips.len() {
            self.clips.remove(idx);
            self.touch();
        }
    }
}

/// Where "Create subtitles" takes the speech from.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum CaptionSource {
    /// Speech tracks if there are any, otherwise the clips' own sound.
    #[default]
    Auto,
    /// Speech tracks (voiceovers, imported speech audio) only.
    Speech,
    /// The video clips' own sound only.
    Video,
    Both,
}

impl CaptionSource {
    pub const ALL: [CaptionSource; 4] = [Self::Auto, Self::Speech, Self::Video, Self::Both];

    pub fn label(self) -> &'static str {
        match self {
            Self::Auto => crate::i18n::l("Otomatik", "Automatic"),
            Self::Speech => crate::i18n::l("Konuşma kayıtları", "Speech tracks"),
            Self::Video => crate::i18n::l("Videonun kendi sesi", "The video's own sound"),
            Self::Both => crate::i18n::l("İkisi de", "Both"),
        }
    }

    /// `(speech tracks, clip sound)` to transcribe.
    pub fn resolve(self, has_speech_tracks: bool) -> (bool, bool) {
        match self {
            Self::Auto => (has_speech_tracks, !has_speech_tracks),
            Self::Speech => (true, false),
            Self::Video => (false, true),
            Self::Both => (true, true),
        }
    }
}

/// Size of the black picture used under sound-only projects.
pub const BLACK_SIZE: (u32, u32) = (1920, 1080);

/// A black image file for [`Project::add_black`], made once in the app's
/// data folder.
pub fn black_frame() -> anyhow::Result<PathBuf> {
    use anyhow::Context;
    let (w, h) = BLACK_SIZE;
    let dir = crate::autosave::data_dir().join("media");
    let path = dir.join(format!("black-{w}x{h}.png"));
    if path.exists() {
        return Ok(path);
    }
    std::fs::create_dir_all(&dir)?;
    let tmp = dir.join(format!("black-{w}x{h}.tmp.png"));
    let out = crate::util::ffmpeg()
        .args(["-y", "-f", "lavfi", "-i"])
        .arg(format!("color=c=black:s={w}x{h}"))
        .args(["-frames:v", "1"])
        .arg(&tmp)
        .output()
        .context("ffmpeg")?;
    if !out.status.success() {
        anyhow::bail!("{}", String::from_utf8_lossy(&out.stderr).trim());
    }
    std::fs::rename(&tmp, &path)?;
    Ok(path)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn imported_subtitles_land_on_the_clips() {
        let mut p = project(); // a: 0..10 s, b: 10..14 s
        p.clips[1].in_s = 1.0; // b plays from 1 s of its file
        p.clips[1].out_s = 5.0;
        let cues = vec![
            (1.0, 2.0, "bir iki".to_string()),
            (9.0, 11.0, "kesimin üstünde".to_string()),
            (20.0, 21.0, "videodan sonra".to_string()),
        ];
        assert_eq!(p.import_captions(&cues), (2, 1));
        assert_eq!(p.clips[0].captions.len(), 2);
        assert_eq!(
            p.clips[1].captions.len(),
            1,
            "the cue across the cut is split"
        );
        let b = &p.clips[1].captions[0];
        assert_eq!((b.start(), b.end()), (1.0, 2.0), "in b's source time");
        // Back out in timeline time, as an .srt would be saved.
        let out = p.timeline_captions();
        assert_eq!(out[0], (1.0, 2.0, "bir iki".to_string()));
        assert_eq!((out[1].0, out[1].1), (9.0, 10.0));
        assert_eq!((out[2].0, out[2].1), (10.0, 11.0));
    }

    #[test]
    fn the_view_reaches_takes_past_the_clips() {
        let mut p = project(); // 14 s of clips
        assert_eq!(p.timeline_extent(), 14.0);
        p.add_voiceover(crate::voiceover::Voiceover {
            start: 10.0,
            duration: 30.0,
            ..Default::default()
        });
        assert_eq!(p.timeline_extent(), 40.0);
        assert_eq!(p.duration(), 14.0, "the export still ends with the clips");
    }

    #[test]
    fn black_picture_covers_the_sound() {
        let mut p = Project::default();
        p.add_black("black.png".into(), 7200.0);
        assert_eq!(p.clips.len(), 1);
        assert!(p.clips[0].info.still && !p.clips[0].plays_audio());
        assert_eq!(p.duration(), 7200.0, "longer than a photo's usual limit");
    }

    fn info(d: f64) -> MediaInfo {
        MediaInfo {
            duration: d,
            width: 1280,
            height: 720,
            fps: 30.0,
            has_audio: true,
            hdr: None,
            still: false,
        }
    }

    fn project() -> Project {
        let mut p = Project::default();
        p.add("a.mp4".into(), info(10.0));
        p.add("b.mp4".into(), info(4.0));
        p
    }

    #[test]
    fn timeline_len_respects_trim_and_speed() {
        let mut p = project();
        p.clips[0].in_s = 2.0;
        p.clips[0].out_s = 8.0;
        p.clips[0].speed = 2.0;
        assert_eq!(p.clips[0].timeline_len(), 3.0);
        assert_eq!(p.duration(), 7.0);
    }

    #[test]
    fn locate_maps_into_source_time() {
        let mut p = project();
        p.clips[0].in_s = 2.0;
        p.clips[0].out_s = 8.0;
        p.clips[0].speed = 2.0;
        assert_eq!(p.locate(0.0), Some((0, 2.0)));
        assert_eq!(p.locate(1.5), Some((0, 5.0)));
        assert_eq!(p.locate(3.0), Some((1, 0.0)));
        assert_eq!(p.locate(4.0), Some((1, 1.0)));
        assert_eq!(p.locate(7.0), None);
        assert_eq!(p.clip_start(1), 3.0);
    }

    #[test]
    fn split_creates_two_adjacent_clips() {
        let mut p = project();
        assert!(p.split_at(4.0));
        assert_eq!(p.clips.len(), 3);
        assert_eq!((p.clips[0].in_s, p.clips[0].out_s), (0.0, 4.0));
        assert_eq!((p.clips[1].in_s, p.clips[1].out_s), (4.0, 10.0));
        assert_ne!(p.clips[0].id, p.clips[1].id);
        assert_eq!(p.duration(), 14.0);
        // Too close to a boundary.
        assert!(!p.split_at(4.01));
    }

    #[test]
    fn cuts_move_onto_beats() {
        let beats: Vec<f64> = (0..200).map(|k| 0.25 + k as f64 * 0.5).collect();
        let make = || {
            let mut p = Project::default();
            for (a, b) in [(0.0, 2.1), (1.0, 4.4), (0.0, 3.0)] {
                p.add_with("a.mp4".into(), info(10.0), |c| {
                    c.in_s = a;
                    c.out_s = b;
                });
            }
            p
        };
        let cuts = |p: &Project| -> Vec<f64> {
            (1..=p.clips.len())
                .map(|i| p.clips[..i].iter().map(Clip::timeline_len).sum())
                .collect()
        };
        let close = |a: &[f64], b: &[f64]| {
            assert!(
                a.len() == b.len() && a.iter().zip(b).all(|(x, y)| (x - y).abs() < 1e-3),
                "{a:?} {b:?}"
            );
        };
        // Nearest: cuts at 2.1 and 5.65; the end stays as long as it was.
        let mut p = make();
        assert_eq!(p.cut_to_beats(&beats, 0), 2);
        close(&cuts(&p), &[2.25, 5.75, 8.75]);
        assert_eq!(p.clips[1].in_s, 1.0, "only the ends move");
        assert_eq!(p.cut_to_beats(&beats, 0), 0, "nothing left to move");
        // Every 2 beats, the first clip from before the first beat.
        let mut p = make();
        p.cut_to_beats(&beats, 2);
        close(&cuts(&p), &[0.75, 1.75, 2.75]);
        // Not enough footage: the last beat it reaches.
        let mut p = make();
        p.clips[0].info.duration = 2.0;
        p.clips[0].out_s = 2.0;
        p.cut_to_beats(&beats, 8);
        close(&cuts(&p), &[1.75, 5.75, 9.75]);
        // Speed and ramps are respected.
        let mut p = make();
        p.clips[0].speed = 2.0;
        p.clips[1].speed_ramp = Default::default();
        p.clips[1].speed_ramp.set(0.0, 1.0);
        p.clips[1].speed_ramp.set(3.4, 3.0);
        p.cut_to_beats(&beats, 0);
        for t in &cuts(&p)[..2] {
            assert!(beats.iter().any(|b| (b - t).abs() < 2e-3), "{t}");
        }
        assert_eq!(make().cut_to_beats(&[], 1), 0);
    }

    #[test]
    fn markers_toggle_and_navigate() {
        let mut p = project();
        p.toggle_marker(5.0, 0.05);
        p.toggle_marker(2.0, 0.05);
        assert_eq!(p.markers, vec![2.0, 5.0]);
        assert_eq!(p.marker_from(2.0, true), Some(5.0));
        assert_eq!(p.marker_from(5.0, false), Some(2.0));
        assert_eq!(p.marker_from(5.0, true), None);
        p.toggle_marker(5.03, 0.05); // on a marker: removes it
        assert_eq!(p.markers, vec![2.0]);
    }

    #[test]
    fn pasted_copies_get_new_ids_and_keep_settings() {
        let mut p = project();
        p.clips[0].speed = 2.0;
        let src = p.clips[0].clone();
        let id = p.insert_copy(1, src.clone());
        assert_eq!(p.clips.len(), 3);
        assert_eq!(p.clips[1].id, id);
        assert_ne!(id, src.id);
        assert_eq!(p.clips[1].speed, 2.0);
        assert_eq!(p.duration(), 14.0);

        let t = p.add_title(crate::titles::Title {
            start: 1.0,
            end: 4.0,
            ..Default::default()
        });
        let copy = p.titles[p.title_index(t).unwrap()].clone();
        let t2 = p.paste_title(copy, 6.0);
        let pasted = &p.titles[p.title_index(t2).unwrap()];
        assert_ne!(t, t2);
        assert_eq!((pasted.start, pasted.end), (6.0, 9.0));

        let pip = p.add_pip("c.mp4".into(), info(3.0), 0.0);
        let copy = p.pips[p.pip_index(pip).unwrap()].clone();
        let pip2 = p.paste_pip(copy, 5.0);
        assert_ne!(pip, pip2);
        assert_eq!(p.pips[p.pip_index(pip2).unwrap()].start, 5.0);
        // Ids stay unique across clips and PiPs.
        assert!(p.clips.iter().all(|c| c.id != pip2));
    }

    #[test]
    fn pips_go_on_the_lowest_free_track() {
        let mut p = project(); // 14 s
        let track = |p: &Project, id| p.pips[p.pip_index(id).unwrap()].track;
        let a = p.add_pip("a.mp4".into(), info(4.0), 0.0); // 0..4
        let b = p.add_pip("b.mp4".into(), info(4.0), 2.0); // 2..6, over a
        let c = p.add_pip("c.mp4".into(), info(2.0), 5.0); // 5..7, next to a
        let d = p.add_pip_on("d.mp4".into(), info(2.0), 5.0, 1); // 5..7, b is on 1
        assert_eq!([a, b, c, d].map(|id| track(&p, id)), [0, 1, 0, 2]);
        assert_eq!(p.pip_tracks(), 3);
        // Kept in track order: the order they're drawn in.
        assert!(p.pips.windows(2).all(|w| w[0].track <= w[1].track));

        // Up goes past busy tracks (to a new one); down to the nearest free one.
        assert!(p.move_pip_track(c, true));
        assert_eq!(track(&p, c), 3);
        assert!(p.move_pip_track(c, false));
        assert_eq!(track(&p, c), 0);
        assert!(!p.move_pip_track(a, false));

        // Moved onto a: c goes up to the first track free of everyone (d only
        // touches it), and nothing else moves.
        let i = p.pip_index(c).unwrap();
        p.pips[i].start = 3.0; // 3..5
        p.touch();
        assert_eq!([a, b, c, d].map(|id| track(&p, id)), [0, 1, 2, 2]);

        // Edited with clear_pip first, the edited PiP is the one that moves:
        // c put back on a's track (over a) goes up again; a stays.
        let i = p.pip_index(c).unwrap();
        p.pips[i].track = 0;
        p.clear_pip(c);
        p.touch();
        assert_eq!([a, c].map(|id| track(&p, id)), [0, 2]);

        // An emptied track closes up.
        let i = p.pip_index(b).unwrap();
        p.pips.remove(i);
        p.touch();
        assert_eq!([a, c, d].map(|id| track(&p, id)), [0, 1, 1]);
        assert_eq!(p.pip_tracks(), 2);
    }

    #[test]
    fn move_and_remove() {
        let mut p = project();
        let b = p.clips[1].id;
        p.move_clip(1, 0);
        assert_eq!(p.clips[0].id, b);
        p.remove(0);
        assert_eq!(p.clips.len(), 1);
        assert_eq!(p.duration(), 10.0);
    }

    #[test]
    fn rotation_swaps_display_size() {
        let mut p = project();
        p.clips[0].rotation = Rotation::R90;
        assert_eq!(p.clips[0].display_size(), (720, 1280));
    }

    #[test]
    fn captions_follow_trim_and_speed() {
        use crate::subtitles::{Caption, Word};
        let mut p = project();
        let w = |t: &str, s: f64, e: f64| Word {
            text: t.into(),
            start: s,
            end: e,
        };
        p.clips[0].captions = vec![
            Caption {
                translation: None,
                words: vec![w("önce", 0.5, 1.5)],
            }, // trimmed away
            Caption {
                translation: None,
                words: vec![w("bir", 2.5, 3.0), w("iki", 3.0, 4.0)],
            },
        ];
        p.clips[0].in_s = 2.0;
        p.clips[0].speed = 2.0;
        p.clips[1].captions = vec![Caption {
            translation: None,
            words: vec![w("son", 1.0, 2.0)],
        }];
        let tl = p.timeline_captions();
        assert_eq!(tl.len(), 2);
        assert_eq!((tl[0].0, tl[0].1, tl[0].2.as_str()), (0.25, 1.0, "bir iki"));
        // Clip 0 lasts (10-2)/2 = 4s, so clip 1's caption starts at 4 + 1.
        assert_eq!((tl[1].0, tl[1].1), (5.0, 6.0));
        assert_eq!(p.caption_at(0.6), Some((0, 1, 1)));
        assert_eq!(p.caption_at(5.5), Some((1, 0, 0)));
    }

    #[test]
    fn auto_cut_splits_clip_and_keeps_captions_in_range() {
        use crate::subtitles::{Caption, Word};
        let mut p = project();
        let id = p.clips[0].id;
        let w = |t: &str, s: f64, e: f64| Word {
            text: t.into(),
            start: s,
            end: e,
        };
        p.clips[0].captions = vec![
            Caption {
                translation: None,
                words: vec![w("bir", 1.0, 1.5), w("ııı", 1.6, 2.0)],
            },
            Caption {
                translation: None,
                words: vec![w("iki", 6.0, 6.5)],
            },
        ];
        p.apply_cut(0, &[(0.9, 1.6), (5.9, 6.6)], true);
        assert_eq!(p.clips.len(), 3);
        assert_eq!(p.clips[0].id, id);
        assert_ne!(p.clips[1].id, id);
        assert_eq!((p.clips[1].in_s, p.clips[1].out_s), (5.9, 6.6));
        assert_eq!(p.clips[0].captions.len(), 1);
        assert_eq!(p.clips[0].captions[0].text(), "bir");
        assert_eq!(p.clips[1].captions[0].text(), "iki");
        assert!((p.duration() - (0.7 + 0.7 + 4.0)).abs() < 1e-9);
    }

    #[test]
    fn media_area_insert_relink_and_usage() {
        let mut p = project();
        assert_eq!(
            p.add_media(&["a.mp4".into(), "x.mp4".into(), "a.mp4".into()]),
            2
        );
        assert_eq!(p.add_media(&["x.mp4".into()]), 0);
        // Insert in the middle of the timeline.
        p.insert(1, "x.mp4".into(), info(2.0));
        let names: Vec<_> = p
            .clips
            .iter()
            .map(|c| c.path.display().to_string())
            .collect();
        assert_eq!(names, ["a.mp4", "x.mp4", "b.mp4"]);
        p.insert(99, "y.mp4".into(), info(1.0));
        assert_eq!(p.clips.last().unwrap().path, std::path::Path::new("y.mp4"));
        assert!(p.uses(std::path::Path::new("x.mp4")));
        assert!(!p.uses(std::path::Path::new("unused.mp4")));
        // Moving a file (e.g. into the library) relinks clips, music and the media list.
        p.music = Some(crate::media::music::Music {
            path: "x.mp4".into(),
            ..Default::default()
        });
        p.relink(
            std::path::Path::new("x.mp4"),
            std::path::Path::new("/lib/x.mp4"),
        );
        assert_eq!(p.clips[1].path, std::path::Path::new("/lib/x.mp4"));
        assert_eq!(
            p.music.as_ref().unwrap().path,
            std::path::Path::new("/lib/x.mp4")
        );
        assert!(p.media.contains(&"/lib/x.mp4".into()));
        assert!(!p.uses(std::path::Path::new("x.mp4")));
    }

    /// Every kind of item that holds a file counts as using it (the library
    /// refuses to delete those) and follows it when it's moved.
    #[test]
    fn every_kind_of_item_is_counted_and_relinked() {
        use crate::media::chroma::{ChromaKey, KeyBackground};
        let mut p = project();
        p.add_pip("pip.mp4".into(), info(3.0), 0.0);
        p.add_voiceover(crate::voiceover::Voiceover {
            path: "take.wav".into(),
            duration: 2.0,
            ..Default::default()
        });
        p.add_title(crate::titles::Title::image("logo.png".into(), 0.0, 2.0));
        p.add_sfx(crate::sfx::Sfx {
            sound: None,
            path: "boom.wav".into(),
            ..crate::sfx::Sfx::built_in(crate::sfx::Sound::Pop, 1.0)
        });
        p.music = Some(crate::media::music::Music {
            path: "song.mp3".into(),
            ..Default::default()
        });
        p.clips[0].key = Some(ChromaKey {
            background: KeyBackground::Image("beach.png".into()),
            ..Default::default()
        });
        for name in [
            "a.mp4",
            "pip.mp4",
            "take.wav",
            "logo.png",
            "boom.wav",
            "song.mp3",
            "beach.png",
        ] {
            let (from, to) = (PathBuf::from(name), PathBuf::from("/lib").join(name));
            assert!(p.uses(&from), "{name}");
            p.relink(&from, &to);
            assert!(!p.uses(&from) && p.uses(&to), "{name}");
        }
    }

    #[test]
    fn voiceover_captions_sit_on_the_timeline_and_win() {
        use crate::subtitles::{Caption, Word};
        let w = |t: &str, s: f64, e: f64| Word {
            text: t.into(),
            start: s,
            end: e,
        };
        let mut p = project();
        p.clips[0].captions = vec![Caption {
            translation: None,
            words: vec![w("klip", 0.0, 10.0)],
        }];
        assert!(p.has_captions());
        p.add_voiceover(crate::voiceover::Voiceover {
            path: "take.wav".into(),
            start: 4.0,
            duration: 2.0,
            captions: vec![Caption {
                translation: None,
                words: vec![w("merhaba", 0.2, 0.8), w("dünya", 0.9, 1.5)],
            }],
            ..Default::default()
        });
        // Before the take: the clip's caption.
        assert!(matches!(
            p.caption_shown(1.0),
            Some((CaptionKey::Clip(0, 0), _, 0))
        ));
        // During the take (4 s + 1.0 s = second word): the voiceover's caption.
        let (key, cap, word) = p.caption_shown(5.0).unwrap();
        assert_eq!((key, word), (CaptionKey::Voiceover(0, 0), 1));
        assert_eq!(cap.text(), "merhaba dünya");
        // SRT includes it at its timeline time, in order.
        let tl = p.timeline_captions();
        let vo = tl.iter().find(|c| c.2 == "merhaba dünya").unwrap();
        assert_eq!((vo.0, vo.1), (4.2, 5.5));
        assert!(tl.windows(2).all(|x| x[0].0 <= x[1].0));
    }

    #[test]
    fn splitting_keeps_volume_keyframes_in_place() {
        let mut p = project();
        p.clips[0].volume.set(1.0, -20.0);
        p.clips[0].volume.set(6.0, 0.0);
        assert!(p.split_at(4.0));
        // The second half starts 4 s later, so its keys move 4 s earlier (the
        // one before its start is kept, so the curve continues across the cut).
        let second: Vec<f64> = p.clips[1].volume.keys().iter().map(|k| k.t).collect();
        assert_eq!(second, [-3.0, 2.0]);
        // Same loudness at the same timeline moment, before and after the split.
        assert_eq!(
            p.clips[1].volume.value_at(1.0, 0.0),
            p.clips[0].volume.value_at(5.0, 0.0)
        );
    }

    #[test]
    fn speed_ramp_maps_time_consistently() {
        let mut p = project();
        let c = &mut p.clips[0]; // 10 s source
        // 2x for the first 4 s of source, easing to 0.5x by 6 s, then 0.5x.
        c.speed_ramp.set(0.0, 2.0);
        c.speed_ramp.set(4.0, 2.0);
        c.speed_ramp.set(6.0, 0.5);
        let c = &p.clips[0];
        let segs = c.segments();
        assert!(segs.len() > 3 && segs.len() <= MAX_SEGS);
        // Pieces are contiguous in source and timeline time.
        for w in segs.windows(2) {
            assert!((w[0].s1 - w[1].s0).abs() < 1e-9);
            assert!((w[0].t1() - w[1].t0).abs() < 1e-9);
        }
        // Length: 4 s at 2x = 2 s; ~2 s easing; 4 s at 0.5x = 8 s.
        let len = c.timeline_len();
        assert!((11.0..12.0).contains(&len), "{len}");
        // src_at and tau_at are inverses.
        for k in 0..=20 {
            let s = k as f64 * 0.5;
            assert!((c.src_at(c.tau_at(s)) - s).abs() < 1e-6, "at {s}");
        }
        assert!((c.tau_at(4.0) - 2.0).abs() < 0.02);
        // (Pieces within 3 % of each other are merged, so speeds are close, not exact.)
        assert!((c.speed_at(1.0) - 2.0).abs() < 0.05 && (c.speed_at(8.0) - 0.5).abs() < 0.02);
        // The timeline follows: the second clip starts after the ramped one.
        assert!((p.clip_start(1) - len).abs() < 1e-9);
        assert_eq!(p.locate(len + 1.0), Some((1, 1.0)));
        // The video timing filter is piecewise over the same pieces.
        let f = c.setpts(c.in_s);
        assert!(
            f.starts_with("setpts='(if(lt(") && f.ends_with("/TB'"),
            "{f}"
        );
    }

    #[test]
    fn splitting_a_ramped_clip_keeps_the_curve() {
        let mut p = project();
        p.clips[0].speed_ramp.set(0.0, 2.0);
        p.clips[0].speed_ramp.set(10.0, 0.5);
        let total = p.clips[0].timeline_len();
        let at = 2.0;
        let src = p.clips[0].src_at(at);
        assert!(p.split_at(at));
        // Same speed at the same source moment, and the same total length.
        assert!(
            (p.clips[1].speed_at(src + 0.5) - {
                let mut whole = p.clips[0].clone();
                whole.out_s = 10.0;
                whole.speed_at(src + 0.5)
            })
            .abs()
                < 0.05
        );
        let after = p.clips[0].timeline_len() + p.clips[1].timeline_len();
        assert!((after - total).abs() < 0.05, "{after} vs {total}");
    }

    /// The source's brightness encodes its own time (Y = 25.5 × seconds), so
    /// each output frame tells which source moment it shows. A ramped export
    /// and the preview decoder both follow `src_at`, the length matches, and
    /// the sound keeps its pitch: `cargo test -- --ignored ramped_clip`.
    #[test]
    #[ignore]
    fn ramped_clip_follows_the_curve_in_export_and_preview() {
        use crate::media::decoder::{Look, Poll, VideoStream};
        use crate::media::framing::{Fill, OutputFormat};
        use crate::media::probe::probe;
        use crate::util::command;
        let dir = std::env::temp_dir().join("editify_ramp");
        std::fs::create_dir_all(&dir).unwrap();
        let clock = dir.join("clock.mp4");
        assert!(
            command("ffmpeg")
                .args([
                    "-y",
                    "-loglevel",
                    "error",
                    "-f",
                    "lavfi",
                    "-i",
                    "nullsrc=s=320x180:r=25:d=10,format=gray,geq=lum='25.5*T'",
                    "-f",
                    "lavfi",
                    "-i",
                    "sine=frequency=440:duration=10",
                    "-shortest",
                    "-pix_fmt",
                    "yuv420p",
                    "-color_range",
                    "pc"
                ])
                .arg(&clock)
                .status()
                .unwrap()
                .success()
        );
        let mut p = Project::default();
        p.add(clock.clone(), probe(&clock).unwrap());
        p.clips[0].speed_ramp.set(0.0, 2.0);
        p.clips[0].speed_ramp.set(3.0, 2.0);
        p.clips[0].speed_ramp.set(5.0, 0.5);
        let c = p.clips[0].clone();
        let len = c.timeline_len();
        let out = dir.join("ramped.mp4");
        let st = command("ffmpeg")
            .args(crate::media::export::build_args(
                &p,
                &out,
                crate::media::encoder::detect().unwrap(),
            ))
            .stdout(std::process::Stdio::null())
            .status()
            .unwrap();
        assert!(st.success());
        let info = probe(&out).unwrap();
        assert!(
            (info.duration - len).abs() < 0.15,
            "length {} vs {len}",
            info.duration
        );
        // Mean luma of a frame. Brightness goes through range conversions
        // (the export is tagged limited-range), so it is calibrated against
        // the same pipeline at known times rather than assumed.
        let mean = |img: &[u8]| img.iter().map(|&v| v as f64).sum::<f64>() / img.len() as f64;
        let grab = |file: &std::path::Path, t: f64| {
            command("ffmpeg")
                .args(["-v", "error", "-ss", &t.to_string(), "-i"])
                .arg(file)
                .args([
                    "-frames:v",
                    "1",
                    "-vf",
                    "scale=32:18,format=gray",
                    "-f",
                    "rawvideo",
                    "-",
                ])
                .output()
                .unwrap()
                .stdout
        };
        let fit = |a: (f64, f64), b: (f64, f64)| {
            let k = (b.1 - a.1) / (b.0 - a.0);
            move |luma: f64| a.1 + (luma - a.0) * k
        };
        // Calibrate the export: the same clip without a ramp (time = source time).
        let mut plain = Project::default();
        plain.add(clock.clone(), probe(&clock).unwrap());
        let plain_out = dir.join("plain.mp4");
        assert!(
            command("ffmpeg")
                .args(crate::media::export::build_args(
                    &plain,
                    &plain_out,
                    crate::media::encoder::detect().unwrap()
                ))
                .stdout(std::process::Stdio::null())
                .status()
                .unwrap()
                .success()
        );
        let secs = fit(
            (mean(&grab(&plain_out, 2.0)), 2.0),
            (mean(&grab(&plain_out, 8.0)), 8.0),
        );
        let luma_secs = |img: &[u8]| secs(mean(img));
        let frame = |t: f64| grab(&out, t);
        let mut worst: f64 = 0.0;
        for k in 1..12 {
            let t = k as f64 * len / 12.0;
            let got = luma_secs(&frame(t));
            let want = c.src_at(t);
            worst = worst.max((got - want).abs());
            eprintln!("export t={t:.2}: shows {got:.2} s (curve {want:.2})");
        }
        // Luma is quantised (0.04 s per step) and frames are 1/25 s apart.
        assert!(worst < 0.3, "export off by {worst:.2} s");

        // The preview decoder started mid-clip shows the same moments.
        let look = Look {
            width: 320,
            height: 180,
            format: OutputFormat::Original,
            fill: Fill::Crop,
        };
        // Calibrated on single frames of the unramped clip.
        let still = |at: f64| {
            let mut c0 = c.clone();
            c0.speed_ramp.clear();
            let s = VideoStream::start(
                &c0,
                0.0,
                at,
                0,
                true,
                look,
                eframe::egui::Context::default(),
            )
            .unwrap();
            loop {
                if let Poll::Frame(f) = s.poll() {
                    return f.image.pixels.iter().map(|p| p.r()).collect::<Vec<u8>>();
                }
                std::thread::sleep(std::time::Duration::from_millis(2));
            }
        };
        let preview_secs = fit((mean(&still(2.0)), 2.0), (mean(&still(8.0)), 8.0));
        let src = c.src_at(len * 0.6);
        let s = VideoStream::start(
            &c,
            0.0,
            src,
            0,
            false,
            look,
            eframe::egui::Context::default(),
        )
        .unwrap();
        let t0 = std::time::Instant::now();
        let mut checked = 0;
        while checked < 10 {
            match s.poll() {
                Poll::Frame(f) => {
                    let gray: Vec<u8> = f.image.pixels.iter().map(|p| p.r()).collect();
                    let (got, want) = (preview_secs(mean(&gray)), c.src_at(f.t));
                    assert!(
                        (got - want).abs() < 0.3,
                        "preview at {:.2}: {got:.2} vs {want:.2}",
                        f.t
                    );
                    checked += 1;
                }
                Poll::Finished => break,
                Poll::Empty => std::thread::sleep(std::time::Duration::from_millis(2)),
            }
            assert!(t0.elapsed().as_secs() < 20, "preview too slow");
        }
        assert!(checked >= 10);

        // Sound: as long as the picture, still 440 Hz (pitch kept).
        let audio = command("ffmpeg")
            .args(["-v", "error", "-i"])
            .arg(&out)
            .args(["-ac", "1", "-ar", "48000", "-f", "f32le", "-"])
            .output()
            .unwrap()
            .stdout;
        let a: Vec<f32> = audio
            .as_chunks::<4>()
            .0
            .iter()
            .map(|b| f32::from_le_bytes(*b))
            .collect();
        assert!((a.len() as f64 / 48_000.0 - len).abs() < 0.15);
        let tone = |f: f64, from: f64| {
            let s = &a[(from * 48_000.0) as usize..((from + 0.5) * 48_000.0) as usize];
            let k = 2.0 * (std::f64::consts::TAU * f / 48_000.0).cos();
            let (mut s1, mut s2) = (0.0, 0.0);
            for &x in s {
                let s0 = x as f64 + k * s1 - s2;
                s2 = s1;
                s1 = s0;
            }
            (s1 * s1 + s2 * s2 - k * s1 * s2).sqrt()
        };
        for from in [0.3, len - 1.0] {
            let (at, half, double) = (tone(440.0, from), tone(220.0, from), tone(880.0, from));
            eprintln!("audio at {from:.1}s: 440 Hz {at:.0}, 220 Hz {half:.0}, 880 Hz {double:.0}");
            assert!(at > 5.0 * half.max(double), "pitch should stay at 440 Hz");
        }
    }

    #[test]
    fn music_becomes_a_speech_track() {
        let mut p = Project {
            music: Some(crate::media::music::Music {
                path: "/a/talk.m4a".into(),
                duration: 42.0,
                ..Default::default()
            }),
            ..Default::default()
        };
        let id = p.music_to_speech().expect("there was music");
        assert!(p.music.is_none());
        let v = &p.voiceovers[p.voiceover_index(id).unwrap()];
        assert_eq!(
            (v.path.to_str().unwrap(), v.start, v.duration),
            ("/a/talk.m4a", 0.0, 42.0)
        );
        assert!(
            p.voiceover_duck > 0.0,
            "the video's sound dips under the speech"
        );
        assert!(p.music_to_speech().is_none());
    }

    #[test]
    fn subtitles_come_from_speech_tracks_when_there_are_any() {
        let mut p = Project::default();
        p.add("/v/a.mp4".into(), info(10.0));
        let mut silent = info(5.0);
        silent.has_audio = false;
        p.add("/v/b.mp4".into(), silent);
        let a = p.clips[0].id;
        // No speech tracks: the clips' sound (only clips that have sound).
        assert_eq!(p.caption_sources(CaptionSource::Auto), (vec![a], vec![]));
        let v = p.add_voiceover(crate::voiceover::Voiceover {
            path: "/s/talk.wav".into(),
            duration: 8.0,
            ..Default::default()
        });
        assert_eq!(p.caption_sources(CaptionSource::Auto), (vec![], vec![v]));
        assert_eq!(p.caption_sources(CaptionSource::Video), (vec![a], vec![]));
        assert_eq!(p.caption_sources(CaptionSource::Both), (vec![a], vec![v]));
        p.clips[0].reversed = true;
        assert_eq!(p.caption_sources(CaptionSource::Both), (vec![], vec![v]));
    }
}
