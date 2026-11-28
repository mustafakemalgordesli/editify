//! Snapshot-based undo/redo for the timeline.
//!
//! The app calls [`History::commit`] once per frame while no drag is in
//! progress. If the clips changed since the last commit, the previous state
//! becomes an undo step. That way a whole slider drag is one step, and every
//! edit path (buttons, shortcuts, timeline drags) is covered without each one
//! having to record itself.

use crate::project::Clip;

const MAX_STEPS: usize = 100;

/// Whether two timelines are the same as far as the user's edits go.
/// Background state such as audio analysis results is ignored.
pub fn same_edits(a: &[Clip], b: &[Clip]) -> bool {
    a.len() == b.len()
        && a.iter().zip(b).all(|(x, y)| {
            x.id == y.id
                && x.path == y.path
                && x.in_s == y.in_s
                && x.out_s == y.out_s
                && x.speed == y.speed
                && x.muted == y.muted
                && x.rotation == y.rotation
                && x.enhance == y.enhance
        })
}

#[derive(Default)]
pub struct History {
    undo: Vec<Vec<Clip>>,
    redo: Vec<Vec<Clip>>,
    committed: Vec<Clip>,
}

impl History {
    /// Forgets all steps and starts from `clips`.
    pub fn reset(&mut self, clips: &[Clip]) {
        self.undo.clear();
        self.redo.clear();
        self.committed = clips.to_vec();
    }

    /// Records `clips` as the current state. Returns true if a new undo step was added.
    pub fn commit(&mut self, clips: &[Clip]) -> bool {
        if same_edits(&self.committed, clips) {
            // Keep background updates (e.g. finished analyses) without a new step.
            self.committed = clips.to_vec();
            return false;
        }
        let prev = std::mem::replace(&mut self.committed, clips.to_vec());
        self.undo.push(prev);
        if self.undo.len() > MAX_STEPS {
            self.undo.remove(0);
        }
        self.redo.clear();
        true
    }

    /// Steps back. `current` is committed first so an unrecorded change isn't lost.
    pub fn undo(&mut self, current: &[Clip]) -> Option<Vec<Clip>> {
        self.commit(current);
        let prev = self.undo.pop()?;
        let now = std::mem::replace(&mut self.committed, prev.clone());
        self.redo.push(now);
        Some(prev)
    }

    pub fn redo(&mut self, current: &[Clip]) -> Option<Vec<Clip>> {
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
        };
        p.add("a.mp4".into(), info.clone());
        p.add("b.mp4".into(), info);
        p
    }

    #[test]
    fn undo_and_redo_walk_through_steps() {
        let mut p = project();
        let mut h = History::default();
        h.reset(&p.clips);
        assert!(!h.can_undo());

        p.clips[0].speed = 2.0;
        assert!(h.commit(&p.clips));
        p.remove(1);
        assert!(h.commit(&p.clips));

        p.clips = h.undo(&p.clips).unwrap();
        assert_eq!(p.clips.len(), 2);
        assert_eq!(p.clips[0].speed, 2.0);
        p.clips = h.undo(&p.clips).unwrap();
        assert_eq!(p.clips[0].speed, 1.0);
        assert!(h.undo(&p.clips).is_none());

        p.clips = h.redo(&p.clips).unwrap();
        assert_eq!(p.clips[0].speed, 2.0);
        p.clips = h.redo(&p.clips).unwrap();
        assert_eq!(p.clips.len(), 1);
        assert!(!h.can_redo());
    }

    #[test]
    fn repeated_changes_before_commit_are_one_step() {
        let mut p = project();
        let mut h = History::default();
        h.reset(&p.clips);
        // A slider drag: many changes, committed once when the drag ends.
        for s in [1.1, 1.3, 1.7, 2.0] {
            p.clips[0].speed = s;
        }
        assert!(h.commit(&p.clips));
        p.clips = h.undo(&p.clips).unwrap();
        assert_eq!(p.clips[0].speed, 1.0);
        assert!(!h.can_undo());
    }

    #[test]
    fn background_state_is_not_an_edit() {
        let mut p = project();
        let mut h = History::default();
        h.reset(&p.clips);
        p.clips[0].enhance_state = EnhanceState::Analyzing { range: (0.0, 10.0) };
        assert!(!h.commit(&p.clips));
        assert!(!h.can_undo());
    }

    #[test]
    fn new_edit_clears_redo() {
        let mut p = project();
        let mut h = History::default();
        h.reset(&p.clips);
        p.clips[0].muted = true;
        h.commit(&p.clips);
        p.clips = h.undo(&p.clips).unwrap();
        assert!(h.can_redo());
        p.clips[1].muted = true;
        h.commit(&p.clips);
        assert!(!h.can_redo());
    }

    #[test]
    fn uncommitted_change_is_kept_on_undo() {
        let mut p = project();
        let mut h = History::default();
        h.reset(&p.clips);
        p.clips[0].muted = true; // not committed yet
        p.clips = h.undo(&p.clips).unwrap();
        assert!(!p.clips[0].muted);
        p.clips = h.redo(&p.clips).unwrap();
        assert!(p.clips[0].muted);
    }
}
