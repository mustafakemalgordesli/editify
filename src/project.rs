use std::path::PathBuf;

use crate::i18n::l;
use crate::media::enhance::Analysis;
use crate::media::export::atempo_chain;
use crate::media::probe::MediaInfo;
use crate::media::transition::{Transition, TransitionKind};
use crate::subtitles::style::CaptionStyle;
use crate::subtitles::{Caption, CaptionJob};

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
}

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
        self.source_len() / self.speed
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

    /// Audio filters for this clip after trimming: enhancement, then speed.
    pub fn audio_filters(&self) -> Vec<String> {
        let mut f = Vec::new();
        if let Some(a) = self.enhance_ready() {
            f.push(crate::media::enhance::filter_chain(a));
        }
        if (self.speed - 1.0).abs() > 1e-6 {
            f.extend(atempo_chain(self.speed));
        }
        // After the speed change, the clock is the clip's timeline time.
        if self.volume.is_animated() {
            f.push(format!(
                "volume='pow(10,({})/20)':eval=frame",
                self.volume.expr("t", 0.0)
            ));
        }
        f
    }
}

#[derive(Default)]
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
    /// Text overlays, in timeline time.
    pub titles: Vec<crate::titles::Title>,
    next_title_id: u64,
    /// Bumped on every edit, so cached preview streams know to restart.
    pub revision: u64,
}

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
        }
    }

    /// Adds a picture-in-picture at timeline time `start` and returns its id.
    /// It lasts until the end of the timeline at most.
    pub fn add_pip(&mut self, path: PathBuf, info: MediaInfo, start: f64) -> u64 {
        self.next_id += 1;
        let id = self.next_id;
        let mut tmp = Project::default();
        tmp.add(path, info);
        let mut clip = tmp.clips.remove(0);
        clip.id = id;
        let room = (self.duration() - start).max(crate::project::MIN_LEN);
        clip.out_s = clip.out_s.min(clip.in_s + room);
        self.pips.push(crate::pip::Pip::new(clip, start));
        self.touch();
        id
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

    /// Whether `path` is used anywhere in the edit (a clip, the music or a
    /// green-screen background).
    pub fn uses(&self, path: &std::path::Path) -> bool {
        self.clips.iter().any(|c| {
            c.path == path
                || c.key
                    .as_ref()
                    .and_then(|k| match &k.background {
                        crate::media::chroma::KeyBackground::Image(p)
                        | crate::media::chroma::KeyBackground::Video { path: p, .. } => Some(p),
                        _ => None,
                    })
                    .is_some_and(|p| p == path)
        }) || self.music.as_ref().is_some_and(|m| m.path == path)
    }

    /// Points everything that used `from` at `to` (after a file was moved).
    pub fn relink(&mut self, from: &std::path::Path, to: &std::path::Path) {
        for c in &mut self.clips {
            if c.path == from {
                c.path = to.to_path_buf();
            }
            if let Some(p) = c.key.as_mut().and_then(|k| k.background.path_mut())
                && p == from
            {
                *p = to.to_path_buf();
            }
        }
        if let Some(m) = &mut self.music
            && m.path == from
        {
            m.path = to.to_path_buf();
        }
        for m in &mut self.media {
            if m == from {
                *m = to.to_path_buf();
            }
        }
        self.touch();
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
        let (ci, wi) = crate::subtitles::active_at(&self.clips[i].captions, src)?;
        Some((i, ci, wi))
    }

    /// The caption on screen at timeline time `t`, from a voiceover (which
    /// wins where it overlaps clip captions) or a clip, with the spoken word.
    pub fn caption_shown(&self, t: f64) -> Option<(CaptionKey, &Caption, usize)> {
        for (vi, v) in self.voiceovers.iter().enumerate() {
            if t >= v.start
                && t < v.end()
                && let Some((ci, wi)) = crate::subtitles::active_at(&v.captions, t - v.start)
            {
                return Some((CaptionKey::Voiceover(vi, ci), &v.captions[ci], wi));
            }
        }
        let (i, ci, wi) = self.caption_at(t)?;
        Some((CaptionKey::Clip(i, ci), &self.clips[i].captions[ci], wi))
    }

    /// All captions mapped to the output timeline: `(start, end, text)`.
    /// Parts trimmed away are cut off; fully hidden captions are skipped.
    pub fn timeline_captions(&self) -> Vec<(f64, f64, String)> {
        let mut out = Vec::new();
        let mut start = 0.0;
        for c in &self.clips {
            for cap in &c.captions {
                let (s, e) = (cap.start().max(c.in_s), cap.end().min(c.out_s));
                if e > s && !cap.words.is_empty() {
                    out.push((
                        start + (s - c.in_s) / c.speed,
                        start + (e - c.in_s) / c.speed,
                        cap.text(),
                    ));
                }
            }
            start += c.timeline_len();
        }
        for v in &self.voiceovers {
            for cap in &v.captions {
                if !cap.words.is_empty() && cap.start() < v.duration {
                    out.push((
                        v.start + cap.start(),
                        v.start + cap.end().min(v.duration),
                        cap.text(),
                    ));
                }
            }
        }
        out.sort_by(|a, b| a.0.total_cmp(&b.0));
        out
    }

    pub fn has_captions(&self) -> bool {
        self.clips.iter().any(|c| !c.captions.is_empty())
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
            piece.volume = original
                .volume
                .shifted(-(s - original.in_s) / original.speed);
            piece.in_s = s;
            piece.out_s = e;
            piece.captions.retain(|c| c.end() > s && c.start() < e);
            if n + 1 < keep.len() {
                piece.transition.kind = TransitionKind::None;
            }
            self.clips.insert(idx + n, piece);
        }
        self.touch();
    }

    pub fn touch(&mut self) {
        self.revision += 1;
    }

    pub fn duration(&self) -> f64 {
        self.clips.iter().map(Clip::timeline_len).sum()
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
                return Some((i, c.in_s + (t - start) * c.speed));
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
        second.volume = second.volume.shifted(-(src - c.in_s) / c.speed);
        self.clips[i].out_s = src;
        // The original transition stays at the original end (on the second half).
        self.clips[i].transition.kind = TransitionKind::None;
        self.clips.insert(i + 1, second);
        self.touch();
        true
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

#[cfg(test)]
mod tests {
    use super::*;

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
                words: vec![w("önce", 0.5, 1.5)],
            }, // trimmed away
            Caption {
                words: vec![w("bir", 2.5, 3.0), w("iki", 3.0, 4.0)],
            },
        ];
        p.clips[0].in_s = 2.0;
        p.clips[0].speed = 2.0;
        p.clips[1].captions = vec![Caption {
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
                words: vec![w("bir", 1.0, 1.5), w("ııı", 1.6, 2.0)],
            },
            Caption {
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
            words: vec![w("klip", 0.0, 10.0)],
        }];
        assert!(p.has_captions());
        p.add_voiceover(crate::voiceover::Voiceover {
            path: "take.wav".into(),
            start: 4.0,
            duration: 2.0,
            captions: vec![Caption {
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
}
