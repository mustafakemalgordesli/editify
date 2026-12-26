//! Snapshot-based undo/redo for the timeline.
//!
//! The app calls [`History::commit`] once per frame while no drag is in
//! progress. If the edits changed since the last commit, the previous state
//! becomes an undo step. That way a whole slider drag is one step, and every
//! edit path (buttons, shortcuts, timeline drags) is covered without each one
//! having to record itself.

use crate::media::framing::{Fill, OutputFormat};
use crate::media::music::Music;
use crate::project::Clip;
use crate::subtitles::style::CaptionStyle;

use std::path::{Path, PathBuf};

const MAX_STEPS: usize = 100;

/// Everything the user can undo: the clips and the project's caption style.
#[derive(Clone, Debug, Default)]
pub struct Snapshot {
    pub clips: Vec<Clip>,
    pub style: CaptionStyle,
    pub format: OutputFormat,
    pub fill: Fill,
    pub music: Option<Music>,
    pub titles: Vec<crate::titles::Title>,
    pub media: Vec<std::path::PathBuf>,
    pub voiceovers: Vec<crate::voiceover::Voiceover>,
    pub voiceover_duck: f32,
    pub sfx: Vec<crate::sfx::Sfx>,
    pub pips: Vec<crate::pip::Pip>,
    pub markers: Vec<f64>,
    pub opening: crate::edge_fade::EdgeFade,
    pub closing: crate::edge_fade::EdgeFade,
    pub dim: f32,
    pub progress: crate::progress_bar::ProgressBar,
}

impl Snapshot {
    /// Points everything that used `from` at `to` (after a file was moved).
    pub fn relink(&mut self, from: &Path, to: &Path) {
        let clips = self.clips.iter_mut();
        let pips = self.pips.iter_mut().map(|p| &mut p.clip);
        let mut paths: Vec<&mut PathBuf> = Vec::new();
        for c in clips.chain(pips) {
            paths.push(&mut c.path);
            if let Some(k) = &mut c.key {
                paths.extend(k.background.path_mut());
                paths.extend(k.missing_background.as_mut().and_then(|b| b.path_mut()));
            }
        }
        paths.extend(self.voiceovers.iter_mut().map(|v| &mut v.path));
        paths.extend(self.titles.iter_mut().filter_map(|t| t.image.as_mut()));
        paths.extend(self.music.as_mut().map(|m| &mut m.path));
        paths.extend(self.sfx.iter_mut().map(|s| &mut s.path));
        paths.extend(self.media.iter_mut());
        for p in paths.into_iter().filter(|p| *p == from) {
            *p = to.to_path_buf();
        }
    }
}

/// Whether two states are the same as far as the user's edits go.
/// Background state such as audio analysis or transcription progress is ignored.
pub fn same_edits(a: &Snapshot, b: &Snapshot) -> bool {
    a.style == b.style
        && a.format == b.format
        && a.fill == b.fill
        && a.music == b.music
        && a.titles == b.titles
        && a.media == b.media
        && a.voiceover_duck == b.voiceover_duck
        && a.sfx == b.sfx
        && a.markers == b.markers
        && a.opening == b.opening
        && a.closing == b.closing
        && a.dim == b.dim
        && a.progress == b.progress
        && a.pips.len() == b.pips.len()
        && a.pips.iter().zip(&b.pips).all(|(x, y)| x.same_edit(y))
        && a.voiceovers.len() == b.voiceovers.len()
        && a.voiceovers
            .iter()
            .zip(&b.voiceovers)
            .all(|(x, y)| x.same_edit(y))
        && a.clips.len() == b.clips.len()
        && a.clips.iter().zip(&b.clips).all(|(x, y)| {
            x.id == y.id
                && x.path == y.path
                && x.in_s == y.in_s
                && x.out_s == y.out_s
                && x.speed == y.speed
                && x.muted == y.muted
                && x.rotation == y.rotation
                && x.enhance == y.enhance
                && x.captions == y.captions
                && x.framing == y.framing
                && x.transition == y.transition
                && x.key == y.key
                && x.grade == y.grade
                && x.motion == y.motion
                && x.effects == y.effects
                && x.volume == y.volume
                && x.speed_ramp == y.speed_ramp
                && x.reversed == y.reversed
                && x.fade_in == y.fade_in
                && x.fade_out == y.fade_out
        })
}

#[derive(Default)]
pub struct History {
    undo: Vec<Snapshot>,
    redo: Vec<Snapshot>,
    committed: Snapshot,
}

impl History {
    /// How many steps can be undone and redone.
    pub fn steps(&self) -> (usize, usize) {
        (self.undo.len(), self.redo.len())
    }

    /// Forgets all steps and starts from `state`.
    pub fn reset(&mut self, state: &Snapshot) {
        self.undo.clear();
        self.redo.clear();
        self.committed = state.clone();
    }

    /// Follows a file that was moved on disk, in every step: undoing must not
    /// bring back a path where nothing is any more. (So the move itself can't
    /// be undone.)
    pub fn relink(&mut self, from: &Path, to: &Path) {
        for s in self.undo.iter_mut().chain(&mut self.redo) {
            s.relink(from, to);
        }
        self.committed.relink(from, to);
    }

    /// Records `state` as current. Returns true if a new undo step was added.
    pub fn commit(&mut self, state: &Snapshot) -> bool {
        if same_edits(&self.committed, state) {
            // Keep background updates (e.g. finished analyses) without a new step.
            self.committed = state.clone();
            return false;
        }
        let prev = std::mem::replace(&mut self.committed, state.clone());
        self.undo.push(prev);
        if self.undo.len() > MAX_STEPS {
            self.undo.remove(0);
        }
        self.redo.clear();
        true
    }

    /// Steps back. `current` is committed first so an unrecorded change isn't lost.
    pub fn undo(&mut self, current: &Snapshot) -> Option<Snapshot> {
        self.commit(current);
        let prev = self.undo.pop()?;
        let now = std::mem::replace(&mut self.committed, prev.clone());
        self.redo.push(now);
        Some(prev)
    }

    pub fn redo(&mut self, current: &Snapshot) -> Option<Snapshot> {
        self.commit(current);
        let next = self.redo.pop()?;
        let now = std::mem::replace(&mut self.committed, next.clone());
        self.undo.push(now);
        Some(next)
    }

    pub fn can_undo(&self) -> bool {
        !self.undo.is_empty()
    }

    pub fn can_redo(&self) -> bool {
        !self.redo.is_empty()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::media::probe::MediaInfo;
    use crate::project::{EnhanceState, Project};

    fn project() -> Project {
        let mut p = Project::default();
        let info = MediaInfo {
            duration: 10.0,
            width: 640,
            height: 360,
            fps: 30.0,
            has_audio: true,
            hdr: None,
            still: false,
        };
        p.add("a.mp4".into(), info.clone());
        p.add("b.mp4".into(), info);
        p
    }

    #[test]
    fn undo_and_redo_walk_through_steps() {
        let mut p = project();
        let mut h = History::default();
        h.reset(&p.snapshot());
        assert!(!h.can_undo());

        p.clips[0].speed = 2.0;
        assert!(h.commit(&p.snapshot()));
        p.remove(1);
        assert!(h.commit(&p.snapshot()));

        p.clips = h.undo(&p.snapshot()).unwrap().clips;
        assert_eq!(p.clips.len(), 2);
        assert_eq!(p.clips[0].speed, 2.0);
        p.clips = h.undo(&p.snapshot()).unwrap().clips;
        assert_eq!(p.clips[0].speed, 1.0);
        assert!(h.undo(&p.snapshot()).is_none());

        p.clips = h.redo(&p.snapshot()).unwrap().clips;
        assert_eq!(p.clips[0].speed, 2.0);
        p.clips = h.redo(&p.snapshot()).unwrap().clips;
        assert_eq!(p.clips.len(), 1);
        assert!(!h.can_redo());
    }

    #[test]
    fn undo_and_redo_follow_a_moved_file() {
        let (from, to) = (Path::new("a.mp4"), Path::new("/lib/a.mp4"));
        let mut p = project();
        let mut h = History::default();
        h.reset(&p.snapshot());
        p.clips[0].speed = 2.0;
        h.commit(&p.snapshot());
        p.clips[0].speed = 3.0;
        h.commit(&p.snapshot());
        p.clips = h.undo(&p.snapshot()).unwrap().clips;

        p.relink(from, to);
        h.relink(from, to);
        assert!(!h.commit(&p.snapshot()), "the move is not a step");
        let next = h.redo(&p.snapshot()).unwrap();
        assert_eq!((next.clips[0].speed, &*next.clips[0].path), (3.0, to));
        h.undo(&next).unwrap();
        let first = h.undo(&p.snapshot()).unwrap();
        assert_eq!((first.clips[0].speed, &*first.clips[0].path), (1.0, to));
    }

    #[test]
    fn repeated_changes_before_commit_are_one_step() {
        let mut p = project();
        let mut h = History::default();
        h.reset(&p.snapshot());
        // A slider drag: many changes, committed once when the drag ends.
        for s in [1.1, 1.3, 1.7, 2.0] {
            p.clips[0].speed = s;
        }
        assert!(h.commit(&p.snapshot()));
        p.clips = h.undo(&p.snapshot()).unwrap().clips;
        assert_eq!(p.clips[0].speed, 1.0);
        assert!(!h.can_undo());
    }

    #[test]
    fn background_state_is_not_an_edit() {
        let mut p = project();
        let mut h = History::default();
        h.reset(&p.snapshot());
        p.clips[0].enhance_state = EnhanceState::Analyzing { range: (0.0, 10.0) };
        assert!(!h.commit(&p.snapshot()));
        assert!(!h.can_undo());
    }

    #[test]
    fn style_and_caption_edits_are_undoable() {
        use crate::subtitles::{Caption, Word};
        let mut p = project();
        let mut h = History::default();
        h.reset(&p.snapshot());
        p.caption_style.uppercase = !p.caption_style.uppercase;
        assert!(h.commit(&p.snapshot()));
        p.clips[0].captions = vec![Caption {
            translation: None,
            words: vec![Word {
                text: "selam".into(),
                start: 0.0,
                end: 1.0,
            }],
        }];
        assert!(h.commit(&p.snapshot()));
        let s = h.undo(&p.snapshot()).unwrap();
        assert!(s.clips[0].captions.is_empty());
        let s = h.undo(&s).unwrap();
        assert_eq!(s.style, crate::subtitles::style::CaptionStyle::default());
    }

    #[test]
    fn new_edit_clears_redo() {
        let mut p = project();
        let mut h = History::default();
        h.reset(&p.snapshot());
        p.clips[0].muted = true;
        h.commit(&p.snapshot());
        p.clips = h.undo(&p.snapshot()).unwrap().clips;
        assert!(h.can_redo());
        p.clips[1].muted = true;
        h.commit(&p.snapshot());
        assert!(!h.can_redo());
    }

    #[test]
    fn uncommitted_change_is_kept_on_undo() {
        let mut p = project();
        let mut h = History::default();
        h.reset(&p.snapshot());
        p.clips[0].muted = true; // not committed yet
        p.clips = h.undo(&p.snapshot()).unwrap().clips;
        assert!(!p.clips[0].muted);
        p.clips = h.redo(&p.snapshot()).unwrap().clips;
        assert!(p.clips[0].muted);
    }

    #[test]
    fn format_and_framing_are_undoable() {
        use crate::media::framing::{Fill, OutputFormat};
        let mut p = project();
        let mut h = History::default();
        h.reset(&p.snapshot());
        p.format = OutputFormat::Vertical;
        assert!(h.commit(&p.snapshot()));
        p.clips[0].framing = (0.5, 0.0);
        p.fill = Fill::Blur;
        assert!(h.commit(&p.snapshot()));
        let s = h.undo(&p.snapshot()).unwrap();
        assert_eq!(
            (s.format, s.fill, s.clips[0].framing),
            (OutputFormat::Vertical, Fill::Crop, (0.0, 0.0))
        );
        let s = h.undo(&s).unwrap();
        assert_eq!(s.format, OutputFormat::Original);
    }

    #[test]
    fn music_changes_are_undoable() {
        use crate::media::music::Music;
        let mut p = project();
        let mut h = History::default();
        h.reset(&p.snapshot());
        p.music = Some(Music {
            path: "s.mp3".into(),
            duration: 10.0,
            ..Music::default()
        });
        assert!(h.commit(&p.snapshot()));
        p.music.as_mut().unwrap().volume_db = -20.0;
        assert!(h.commit(&p.snapshot()));
        let s = h.undo(&p.snapshot()).unwrap();
        assert_eq!(
            s.music.as_ref().unwrap().volume_db,
            Music::default().volume_db
        );
        assert!(h.undo(&s).unwrap().music.is_none());
    }
}
