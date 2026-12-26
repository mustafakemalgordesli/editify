//! `.editify` project files: the timeline's edit decisions as JSON.
//!
//! Only edits are stored. Media info is re-read with ffprobe on open and audio
//! analysis is redone automatically, so a project never holds stale data.

use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail};
use serde::{Deserialize, Serialize};

use crate::i18n::l;
use crate::media::chroma::{ChromaKey, KeyBackground};
use crate::media::export_settings::ExportSettings;
use crate::media::framing::{Fill, Motion, OutputFormat};
use crate::media::grade::Grade;
use crate::media::music::Music;
use crate::media::probe::{MediaInfo, probe};
use crate::media::transition::{self, Transition};
use crate::project::{MIN_LEN, Project, Rotation};
use crate::subtitles::Caption;
use crate::subtitles::style::CaptionStyle;
use crate::titles::Title;

pub const EXTENSION: &str = "editify";
const VERSION: u32 = 4;
/// Written when nothing in the project needs version 4 (sound effects, and
/// effects, transitions, stickers, the progress bar, text animations and subtitle looks added since 0.9.0), so older versions can open it.
const VERSION_BEFORE_SFX: u32 = 3;

/// What a project file mentions but couldn't be loaded, because its media
/// wasn't found. It isn't on the timeline, but every save writes it back in
/// its place, so the edits return once the files do.
#[derive(Clone, Debug, Default)]
pub struct Missing {
    clips: Vec<MissingClip>,
    pips: Vec<MissingPip>,
    voiceovers: Vec<crate::voiceover::Voiceover>,
    sfx: Vec<crate::sfx::Sfx>,
    /// Written only while the project has no other music.
    music: Option<Music>,
}

#[derive(Clone, Debug)]
struct MissingClip {
    clip: FileClip,
    /// Ids of the loaded clips after it, nearest first.
    before: Vec<u64>,
}

#[derive(Clone, Debug)]
struct MissingPip {
    pip: FilePip,
    /// Ids of the loaded PiPs on its track, and on the tracks above it.
    beside: Vec<u64>,
    below: Vec<u64>,
}

impl Missing {
    /// Whether one of the missing items uses `path`.
    pub fn uses(&self, path: &Path) -> bool {
        self.clips.iter().any(|m| m.clip.path == path)
            || self.pips.iter().any(|m| m.pip.clip.path == path)
            || self.voiceovers.iter().any(|v| v.path == path)
            || self.sfx.iter().any(|s| s.path == path)
            || self.music.as_ref().is_some_and(|m| m.path == path)
    }

    /// The project's clips with the missing ones back in their places.
    fn with_clips(&self, project: &Project) -> Vec<FileClip> {
        // The nearest later clip that still exists marks the place; else the end.
        let place = |m: &MissingClip| {
            let at = m.before.iter().find_map(|id| project.index_of(*id));
            at.unwrap_or(project.clips.len())
        };
        let mut out = Vec::new();
        for i in 0..=project.clips.len() {
            let here = self.clips.iter().filter(|m| place(m) == i);
            out.extend(here.map(|m| m.clip.clone()));
            out.extend(project.clips.get(i).map(stored_clip));
        }
        out
    }

    /// The project's PiPs plus the missing ones, on tracks that keep what
    /// was drawn over what.
    fn with_pips(&self, project: &Project) -> Vec<FilePip> {
        let mut tracks: Vec<u32> = project.pips.iter().map(|p| p.track).collect();
        let mut out: Vec<FilePip> = project.pips.iter().map(file_pip).collect();
        let index = |id: &u64| project.pip_index(*id);
        for m in &self.pips {
            let beside = m.beside.iter().find_map(index).map(|i| tracks[i]);
            let above = m.below.iter().filter_map(index).map(|i| tracks[i]).min();
            let track = beside.or(above).unwrap_or_else(|| {
                let top = tracks.iter().max().map_or(0, |t| t + 1);
                top.min(MAX_TRACK)
            });
            if beside.is_none() && above.is_some() {
                // A track of its own, under those it was drawn under.
                for t in tracks.iter_mut().filter(|t| **t >= track) {
                    *t += 1;
                }
            }
            tracks.push(track);
            out.push(m.pip.clone());
        }
        for (p, t) in out.iter_mut().zip(tracks) {
            p.track = Some(t);
        }
        out
    }
}

/// The stand-in while a green-screen background's file is missing.
const NO_BACKGROUND: KeyBackground = KeyBackground::Color([20, 20, 24, 255]);

/// A clip as written to disk: a background whose file is missing is kept,
/// unless another one was chosen since.
fn stored_clip(c: &crate::project::Clip) -> FileClip {
    let mut fc = file_clip(c);
    if let Some(k) = &mut fc.key
        && k.background == NO_BACKGROUND
        && let Some(b) = k.missing_background.take()
    {
        k.background = b;
    }
    fc
}

fn needed_version(project: &Project) -> u32 {
    let clips = project
        .clips
        .iter()
        .chain(project.pips.iter().map(|p| &p.clip));
    let missing = &project.missing;
    let mut missing_clips = missing
        .clips
        .iter()
        .map(|m| &m.clip)
        .chain(missing.pips.iter().map(|m| &m.pip.clip));
    let new_text = |t: &Title| {
        use crate::titles::Animation::*;
        t.sticker.is_some() || matches!(t.animation, Typewriter | Words | Bounce | Shake)
    };
    let new_transition = |c: &crate::project::Clip| c.transition.kind.is_since_0_9();
    if project.sfx.is_empty()
        && missing.sfx.is_empty()
        && !missing_clips
            .any(|c| c.transition.kind.is_since_0_9() || c.effects.iter().any(|e| e.is_since_0_9()))
        && project.progress.is_off()
        && !project.clips.iter().any(new_transition)
        && !project.titles.iter().any(new_text)
        && !project.caption_style.is_since_0_9()
        && !clips.flat_map(|c| &c.effects).any(|e| e.is_since_0_9())
    {
        VERSION_BEFORE_SFX
    } else {
        VERSION
    }
}

#[derive(Clone, Serialize, Deserialize, Debug, PartialEq)]
struct FileClip {
    path: PathBuf,
    in_s: f64,
    out_s: f64,
    speed: f64,
    muted: bool,
    rotation: u32,
    #[serde(default)]
    enhance: bool,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    captions: Vec<Caption>,
    #[serde(default)]
    framing: (f32, f32),
    #[serde(default, skip_serializing_if = "Transition::is_none")]
    transition: Transition,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    key: Option<ChromaKey>,
    #[serde(default, skip_serializing_if = "Grade::is_neutral")]
    grade: Grade,
    #[serde(default)]
    motion: Motion,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    effects: Vec<crate::media::effects::Effect>,
    #[serde(default, skip_serializing_if = "is_still")]
    volume: crate::keyframes::Track,
    #[serde(default, skip_serializing_if = "is_still")]
    speed_ramp: crate::keyframes::Track,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    reversed: bool,
    #[serde(default, skip_serializing_if = "is_zero")]
    fade_in: f64,
    #[serde(default, skip_serializing_if = "is_zero")]
    fade_out: f64,
}

fn is_zero(v: &f64) -> bool {
    *v == 0.0
}

fn is_still(t: &crate::keyframes::Track) -> bool {
    !t.is_animated()
}

/// A picture-in-picture as stored: the clip's edits plus placement.
#[derive(Clone, Serialize, Deserialize, Debug)]
struct FilePip {
    clip: FileClip,
    /// Overlay track; files from before tracks have none (see [`open`]).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    track: Option<u32>,
    start: f64,
    pos: (f32, f32),
    size: f32,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    fill: bool,
    #[serde(default)]
    shape: crate::pip::Shape,
    #[serde(default)]
    border: f32,
    #[serde(default = "white")]
    border_color: [u8; 4],
    #[serde(default)]
    volume_db: f32,
    #[serde(default)]
    anim: crate::keyframes::Anim,
}

fn white() -> [u8; 4] {
    [255, 255, 255, 255]
}

fn file_clip(c: &crate::project::Clip) -> FileClip {
    FileClip {
        path: c.path.clone(),
        in_s: c.in_s,
        out_s: c.out_s,
        speed: c.speed,
        muted: c.muted,
        rotation: c.rotation.degrees(),
        enhance: c.enhance,
        captions: c.captions.clone(),
        framing: c.framing,
        transition: c.transition,
        key: c.key.clone(),
        grade: c.grade,
        motion: c.motion,
        effects: c.effects.clone(),
        volume: c.volume.clone(),
        speed_ramp: c.speed_ramp.clone(),
        reversed: c.reversed,
        fade_in: c.fade_in,
        fade_out: c.fade_out,
    }
}

/// Copies stored clip edits onto `c`, keeping every value in range (the
/// source may have changed since saving, or the edits came from outside).
fn apply_clip_edits(c: &mut crate::project::Clip, fc: FileClip) {
    let dur = c.info.duration;
    // The source may have changed since saving; keep the trim valid.
    c.in_s = fc.in_s.clamp(0.0, (dur - MIN_LEN).max(0.0));
    c.out_s = fc.out_s.clamp(c.in_s + MIN_LEN, dur.max(c.in_s + MIN_LEN));
    c.speed = if fc.speed.is_finite() {
        fc.speed.clamp(0.25, 4.0)
    } else {
        1.0
    };
    c.muted = fc.muted;
    c.rotation = Rotation::from_degrees(fc.rotation);
    c.enhance = fc.enhance;
    c.captions = fc.captions;
    c.framing = (fc.framing.0.clamp(-1.0, 1.0), fc.framing.1.clamp(-1.0, 1.0));
    c.transition = fc.transition;
    c.key = fc.key;
    let mut g = fc.grade;
    for v in [
        &mut g.brightness,
        &mut g.contrast,
        &mut g.saturation,
        &mut g.warmth,
    ] {
        *v = if v.is_finite() {
            v.clamp(-1.0, 1.0)
        } else {
            0.0
        };
    }
    g.amount = if g.amount.is_finite() {
        g.amount.clamp(0.0, 1.0)
    } else {
        1.0
    };
    g.vignette = if g.vignette.is_finite() {
        g.vignette.clamp(0.0, 1.0)
    } else {
        0.0
    };
    c.grade = g;
    c.motion = fc.motion;
    c.volume = fc.volume.sanitized();
    c.speed_ramp = fc.speed_ramp.sanitized();
    c.reversed = fc.reversed;
    let fade = |v: f64| {
        if v.is_finite() {
            v.clamp(0.0, crate::project::MAX_FADE)
        } else {
            0.0
        }
    };
    c.fade_in = fade(fc.fade_in);
    c.fade_out = fade(fc.fade_out);
    c.effects = fc.effects.iter().map(|e| e.sanitized()).collect();
    c.transition.duration = c
        .transition
        .duration
        .clamp(transition::MIN_DURATION, transition::MAX_DURATION);
}

/// Highest overlay track a file may ask for (guards against huge numbers).
const MAX_TRACK: u32 = 99;

/// Copies stored PiP edits onto `p`, keeping every value in range.
fn apply_pip_edits(p: &mut crate::pip::Pip, fp: FilePip) {
    let dur = p.clip.info.duration;
    p.start = if fp.start.is_finite() {
        fp.start.max(0.0)
    } else {
        p.start
    };
    if let Some(t) = fp.track {
        p.track = t.min(MAX_TRACK);
    }
    let c = &mut p.clip;
    c.in_s = fp.clip.in_s.clamp(0.0, (dur - MIN_LEN).max(0.0));
    c.out_s = fp
        .clip
        .out_s
        .clamp(c.in_s + MIN_LEN, dur.max(c.in_s + MIN_LEN));
    c.speed = if fp.clip.speed.is_finite() {
        fp.clip.speed.clamp(0.25, 4.0)
    } else {
        1.0
    };
    c.muted = fp.clip.muted;
    c.rotation = Rotation::from_degrees(fp.clip.rotation);
    c.grade = fp.clip.grade;
    c.effects = fp.clip.effects.iter().map(|e| e.sanitized()).collect();
    let (fx, fy) = fp.clip.framing;
    if fx.is_finite() && fy.is_finite() {
        c.framing = (fx.clamp(-1.0, 1.0), fy.clamp(-1.0, 1.0));
    }
    p.pos = (fp.pos.0.clamp(0.0, 1.0), fp.pos.1.clamp(0.0, 1.0));
    p.size = fp.size.clamp(0.05, 1.0);
    p.fill = fp.fill;
    p.shape = fp.shape;
    p.border = if fp.border.is_finite() {
        fp.border.clamp(0.0, 0.2)
    } else {
        0.0
    };
    p.border_color = fp.border_color;
    p.anim = fp.anim.sanitized();
    p.volume_db = if fp.volume_db.is_finite() {
        fp.volume_db.clamp(-30.0, 12.0)
    } else {
        0.0
    };
}

/// Keeps a title's values in range (after loading or an outside edit).
/// Its start and end must be finite.
pub(crate) fn sanitize_title(t: &mut Title) {
    t.start = t.start.max(0.0);
    t.end = t.end.max(t.start + crate::titles::MIN_LEN);
    let max_size = if t.is_picture() { 1.0 } else { 0.3 };
    t.size = if t.size.is_finite() {
        t.size.clamp(0.02, max_size)
    } else {
        0.08
    };
    t.opacity = if t.opacity.is_finite() {
        t.opacity.clamp(0.0, 1.0)
    } else {
        1.0
    };
    t.pos = (t.pos.0.clamp(0.0, 1.0), t.pos.1.clamp(0.0, 1.0));
    t.turn = if t.turn.is_finite() {
        t.turn.clamp(-360.0, 360.0)
    } else {
        0.0
    };
    t.anim = t.anim.sanitized();
}

/// Keeps a take's values in range. Its start and duration must be finite.
pub(crate) fn sanitize_voiceover(v: &mut crate::voiceover::Voiceover) {
    v.start = v.start.max(0.0);
    // Offsets from a damaged file fall back to the untrimmed take.
    if !(v.offset.is_finite() && v.offset >= 0.0) {
        v.offset = 0.0;
    }
    if !(v.file_len.is_finite() && v.file_len >= 0.0) {
        v.file_len = 0.0;
    }
    v.volume_db = if v.volume_db.is_finite() {
        v.volume_db.clamp(-30.0, 12.0)
    } else {
        0.0
    };
    for f in [&mut v.fade_in, &mut v.fade_out] {
        *f = if f.is_finite() {
            f.clamp(0.0, crate::project::MAX_FADE)
        } else {
            0.0
        };
    }
}

/// A clip's edits as JSON (the same fields a project file stores).
pub(crate) fn clip_edits_json(c: &crate::project::Clip) -> serde_json::Value {
    serde_json::to_value(file_clip(c)).unwrap_or_default()
}

/// A PiP's edits as JSON (the same fields a project file stores).
pub(crate) fn pip_edits_json(p: &crate::pip::Pip) -> serde_json::Value {
    serde_json::to_value(file_pip(p)).unwrap_or_default()
}

/// Changes the fields named in `patch` (same shape as [`clip_edits_json`]);
/// the rest stay. The media file can't be swapped this way.
pub(crate) fn patch_clip(c: &mut crate::project::Clip, patch: &serde_json::Value) -> Result<()> {
    let mut v = serde_json::to_value(file_clip(c))?;
    crate::util::merge_json(&mut v, patch);
    let mut fc: FileClip = serde_json::from_value(v).context("invalid clip fields")?;
    fc.path = c.path.clone();
    // Not part of the JSON.
    if let (Some(new), Some(old)) = (&mut fc.key, &c.key) {
        new.missing_background = old.missing_background.clone();
    }
    apply_clip_edits(c, fc);
    Ok(())
}

/// Changes the fields named in `patch` (same shape as [`pip_edits_json`]).
pub(crate) fn patch_pip(p: &mut crate::pip::Pip, patch: &serde_json::Value) -> Result<()> {
    let mut v = serde_json::to_value(file_pip(p))?;
    crate::util::merge_json(&mut v, patch);
    let mut fp: FilePip = serde_json::from_value(v).context("invalid picture-in-picture fields")?;
    fp.clip.path = p.clip.path.clone();
    apply_pip_edits(p, fp);
    Ok(())
}

fn file_pip(p: &crate::pip::Pip) -> FilePip {
    FilePip {
        clip: file_clip(&p.clip),
        track: Some(p.track),
        start: p.start,
        pos: p.pos,
        size: p.size,
        fill: p.fill,
        shape: p.shape,
        border: p.border,
        border_color: p.border_color,
        volume_db: p.volume_db,
        anim: p.anim.clone(),
    }
}

#[derive(Serialize, Deserialize, Debug)]
struct ProjectFile {
    version: u32,
    clips: Vec<FileClip>,
    #[serde(default)]
    caption_style: CaptionStyle,
    #[serde(default)]
    format: OutputFormat,
    #[serde(default)]
    fill: Fill,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    music: Option<Music>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    titles: Vec<Title>,
    #[serde(default)]
    export: ExportSettings,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    media: Vec<PathBuf>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    voiceovers: Vec<crate::voiceover::Voiceover>,
    #[serde(default)]
    voiceover_duck: f32,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    sound_effects: Vec<crate::sfx::Sfx>,
    #[serde(default, skip_serializing_if = "is_zero_f32")]
    dim: f32,
    #[serde(
        default,
        skip_serializing_if = "crate::progress_bar::ProgressBar::is_off"
    )]
    progress_bar: crate::progress_bar::ProgressBar,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pips: Vec<FilePip>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    markers: Vec<f64>,
    #[serde(default, skip_serializing_if = "edge_off")]
    opening: crate::edge_fade::EdgeFade,
    #[serde(default, skip_serializing_if = "edge_off")]
    closing: crate::edge_fade::EdgeFade,
    /// In a recovery file: the project file this autosave belongs to, if any.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    autosave_of: Option<PathBuf>,
}

fn is_zero_f32(v: &f32) -> bool {
    *v == 0.0
}

fn edge_off(f: &crate::edge_fade::EdgeFade) -> bool {
    !f.is_on()
}

fn to_json(project: &Project, autosave_of: Option<&Path>) -> Result<String> {
    let file = ProjectFile {
        autosave_of: autosave_of.map(Path::to_path_buf),
        version: needed_version(project),
        clips: project.missing.with_clips(project),
        caption_style: project.caption_style.clone(),
        format: project.format,
        fill: project.fill,
        music: project.music.clone().or(project.missing.music.clone()),
        titles: project.titles.clone(),
        export: project.export,
        media: project.media.clone(),
        voiceovers: [&project.voiceovers[..], &project.missing.voiceovers].concat(),
        voiceover_duck: project.voiceover_duck,
        sound_effects: [&project.sfx[..], &project.missing.sfx].concat(),
        dim: project.dim_amount(),
        progress_bar: project.progress,
        markers: project.markers.clone(),
        opening: project.opening,
        closing: project.closing,
        pips: project.missing.with_pips(project),
    };
    Ok(serde_json::to_string_pretty(&file)?)
}

pub fn save(project: &Project, path: &Path) -> Result<()> {
    save_with(project, path, None)
}

/// Saves `project`; `autosave_of` marks a recovery copy of that project file.
pub fn save_with(project: &Project, path: &Path, autosave_of: Option<&Path>) -> Result<()> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)
            .with_context(|| t!("{} oluşturulamadı", "Couldn't create {}", dir.display()))?;
    }
    let json = to_json(project, autosave_of)?;
    // Write to a temp file first so a failed save never truncates the project.
    let tmp = path.with_extension("editify.tmp");
    std::fs::write(&tmp, json)
        .with_context(|| t!("{} yazılamadı", "Couldn't write {}", tmp.display()))?;
    std::fs::rename(&tmp, path).with_context(|| format!("{} kaydedilemedi", path.display()))?;
    Ok(())
}

/// A project loaded from disk. Items whose media is missing are kept in
/// [`Project::missing`].
pub struct Loaded {
    pub project: Project,
    /// Media that couldn't be found, as stored in the file.
    pub missing: Vec<PathBuf>,
    /// Set when this was a recovery file: the project file it was autosaved from.
    pub autosave_of: Option<PathBuf>,
}

/// Finds a clip's media: the stored path, or a file with the same name next to
/// the project (for projects moved together with their media).
fn resolve(stored: &Path, project_dir: &Path) -> Option<PathBuf> {
    if stored.is_file() {
        return Some(stored.to_path_buf());
    }
    let beside = project_dir.join(stored.file_name()?);
    beside.is_file().then_some(beside)
}

fn from_json(
    json: &str,
    project_dir: &Path,
    remap: &std::collections::HashMap<PathBuf, PathBuf>,
    probe: impl Fn(&Path) -> Result<MediaInfo>,
    probe_music: impl Fn(&Path) -> Result<f64>,
) -> Result<Loaded> {
    let unreadable = || l("Proje dosyası okunamadı", "Couldn't read the project file");
    // The version comes first: a newer file may hold values this version
    // can't read at all.
    #[derive(Deserialize)]
    struct Header {
        version: u32,
    }
    let header: Header = serde_json::from_str(json).with_context(unreadable)?;
    if header.version > VERSION {
        bail!(t!(
            "Bu proje Editify'ın daha yeni bir sürümüyle kaydedilmiş",
            "This project was saved by a newer version of Editify"
        ));
    }
    let file: ProjectFile = serde_json::from_str(json).with_context(unreadable)?;
    let mut project = Project::default();
    project.caption_style = file.caption_style;
    project.format = file.format;
    project.fill = file.fill;
    project.export = file.export;
    // Files the user located by hand come first, then the usual lookup.
    let find = |p: &Path| {
        remap
            .get(p)
            .filter(|r| r.is_file())
            .cloned()
            .or_else(|| resolve(p, project_dir))
    };
    let mut missing: Vec<PathBuf> = Vec::new();
    for fc in file.clips {
        let Some((path, info)) = find(&fc.path).and_then(|p| probe(&p).ok().map(|i| (p, i))) else {
            missing.push(fc.path.clone());
            project.missing.clips.push(MissingClip {
                clip: fc,
                before: Vec::new(),
            });
            continue;
        };
        // The key's background image/video is looked up like the clips.
        let mut key = fc.key;
        if let Some(k) = &mut key
            && let Some(p) = k.background.path_mut()
        {
            match find(p) {
                Some(found) => *p = found,
                None => {
                    missing.push(p.clone());
                    k.missing_background = Some(k.background.clone());
                    k.background = NO_BACKGROUND;
                }
            }
        }
        project.add_with(path, info, |c| apply_clip_edits(c, FileClip { key, ..fc }));
        let id = project.clips.last().expect("just added").id;
        for m in &mut project.missing.clips {
            m.before.push(id);
        }
    }
    // Media-area files are found like clips; missing ones stay listed (shown as missing).
    project.media = file
        .media
        .into_iter()
        .map(|p| find(&p).unwrap_or(p))
        .collect();
    // PiPs: the media is found like clips.
    let mut stored_tracks: Vec<(u64, u32)> = Vec::new();
    for fp in file.pips {
        let name = fp.clip.path.clone();
        let has_track = fp.track.is_some();
        let Some((path, info)) = find(&fp.clip.path).and_then(|p| probe(&p).ok().map(|i| (p, i)))
        else {
            missing.push(name);
            project.missing.pips.push(MissingPip {
                pip: fp,
                beside: Vec::new(),
                below: Vec::new(),
            });
            continue;
        };
        if !(fp.start.is_finite() && fp.size.is_finite()) {
            continue;
        }
        let id = project.add_pip(path, info, fp.start.max(0.0));
        let i = project.pip_index(id).expect("just added");
        let mut pip = project.pips.remove(i);
        apply_pip_edits(&mut pip, fp);
        if !has_track {
            // Saved before tracks, when PiPs were drawn in list order: go
            // above every earlier PiP it overlaps, so the picture stays the same.
            pip.track = project
                .pips
                .iter()
                .filter(|q| q.overlaps(pip.start, pip.end()))
                .map(|q| q.track + 1)
                .max()
                .unwrap_or(0);
        }
        stored_tracks.push((id, pip.track));
        project.pips.push(pip);
    }
    for m in &mut project.missing.pips {
        let Some(track) = m.pip.track else { continue };
        let ids = |keep: &dyn Fn(u32) -> bool| {
            let on = stored_tracks.iter().filter(|(_, t)| keep(*t));
            on.map(|(id, _)| *id).collect()
        };
        m.beside = ids(&|t| t == track);
        m.below = ids(&|t| t > track);
    }
    project.settle_pips();
    // Takes are found like clips.
    for mut v in file.voiceovers {
        match find(&v.path) {
            Some(p) if v.start.is_finite() && v.duration.is_finite() && v.duration > 0.0 => {
                v.path = p;
                sanitize_voiceover(&mut v);
                project.add_voiceover(v);
            }
            Some(_) => {} // damaged times
            None => {
                missing.push(v.path.clone());
                project.missing.voiceovers.push(v);
            }
        }
    }
    for mut s in file.sound_effects {
        if !(s.start.is_finite() && s.duration.is_finite()) {
            continue;
        }
        if s.sound.is_none() {
            match find(&s.path) {
                Some(p) => s.path = p,
                None => {
                    missing.push(s.path.clone());
                    project.missing.sfx.push(s);
                    continue;
                }
            }
        }
        s.sanitize();
        project.add_sfx(s);
    }
    project.markers = file
        .markers
        .into_iter()
        .filter(|m| m.is_finite() && *m >= 0.0)
        .collect();
    project.markers.sort_by(f64::total_cmp);
    for (to, mut from) in [
        (&mut project.opening, file.opening),
        (&mut project.closing, file.closing),
    ] {
        from.sanitize();
        *to = from;
    }
    project.progress = file.progress_bar;
    project.progress.sanitize();
    project.dim = if file.dim.is_finite() {
        file.dim.clamp(0.0, Project::MAX_DIM)
    } else {
        0.0
    };
    project.voiceover_duck = if file.voiceover_duck.is_finite() {
        file.voiceover_duck.clamp(0.0, 1.0)
    } else {
        crate::voiceover::DEFAULT_DUCK
    };
    for mut t in file.titles {
        if !(t.start.is_finite() && t.end.is_finite()) {
            continue;
        }
        sanitize_title(&mut t);
        // An image overlay's file is looked up like the clips.
        if let Some(img) = &t.image {
            match find(img) {
                Some(found) => t.image = Some(found),
                None => missing.push(img.clone()),
            }
        }
        project.add_title(t);
    }
    if let Some(mut m) = file.music {
        // Same lookup as clips; the length is re-read in case the file changed.
        match find(&m.path).map(|p| (probe_music(&p), p)) {
            Some((Ok(d), p)) => {
                m.path = p;
                m.duration = d;
                m.offset = m.offset.clamp(0.0, d);
                project.music = Some(m);
            }
            _ => {
                missing.push(m.path.clone());
                project.missing.music = Some(m);
            }
        }
    }
    Ok(Loaded {
        project,
        missing,
        autosave_of: file.autosave_of,
    })
}

pub fn open(path: &Path) -> Result<Loaded> {
    open_with(path, &Default::default())
}

/// Opens a project, using `remap` (stored path → new place) for media the
/// user located by hand.
pub fn open_with(
    path: &Path,
    remap: &std::collections::HashMap<PathBuf, PathBuf>,
) -> Result<Loaded> {
    let json = std::fs::read_to_string(path)
        .with_context(|| t!("{} açılamadı", "Couldn't open {}", path.display()))?;
    let dir = path.parent().unwrap_or(Path::new("."));
    from_json(&json, dir, remap, probe, crate::media::music::probe_audio)
}

/// Looks for files with the same names as `missing` in `dir` and its
/// subfolders. Returns stored path → found path.
pub fn search_folder(
    missing: &[PathBuf],
    dir: &Path,
) -> std::collections::HashMap<PathBuf, PathBuf> {
    let mut wanted: std::collections::HashMap<std::ffi::OsString, Vec<&PathBuf>> =
        Default::default();
    for m in missing {
        if let Some(n) = m.file_name() {
            wanted.entry(n.to_os_string()).or_default().push(m);
        }
    }
    let mut found = std::collections::HashMap::new();
    let mut stack = vec![(dir.to_path_buf(), 0)];
    let mut seen = 0usize;
    while let Some((d, depth)) = stack.pop() {
        let Ok(rd) = std::fs::read_dir(&d) else {
            continue;
        };
        for e in rd.flatten() {
            seen += 1;
            if seen > 200_000 {
                return found; // don't crawl a whole disk
            }
            let p = e.path();
            if p.is_dir() {
                if depth < 8
                    && !p
                        .file_name()
                        .is_some_and(|n| n.to_string_lossy().starts_with('.'))
                {
                    stack.push((p, depth + 1));
                }
            } else if let Some(stored) = p.file_name().and_then(|n| wanted.get(n)) {
                for s in stored {
                    found.entry((*s).clone()).or_insert_with(|| p.clone());
                }
            }
        }
    }
    found
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::media::grade::Preset;

    fn info(d: f64) -> MediaInfo {
        MediaInfo {
            duration: d,
            width: 640,
            height: 360,
            fps: 30.0,
            has_audio: true,
            hdr: None,
            still: false,
        }
    }

    fn temp_dir(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("editify_pf_{name}_{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn only_projects_using_new_features_need_a_new_editify() {
        use crate::media::effects::{Effect, EffectKind};
        let mut p = Project::default();
        p.add_black("/x.png".into(), 4.0);
        p.clips[0].effects = vec![Effect::new(EffectKind::Blur)];
        assert_eq!(needed_version(&p), 3);
        p.clips[0].effects = vec![Effect::new(EffectKind::Glow)];
        assert_eq!(needed_version(&p), 4);
        p.clips[0].effects = vec![Effect {
            len: 1.0,
            ..Effect::new(EffectKind::Blur)
        }];
        assert_eq!(needed_version(&p), 4);
        p.clips[0].effects.clear();
        p.add_title(Title::default());
        assert_eq!(needed_version(&p), 3);
        p.titles[0].animation = crate::titles::Animation::Bounce;
        assert_eq!(needed_version(&p), 4);
        p.titles.clear();
        p.clips[0].transition.kind = transition::TransitionKind::Whip;
        assert_eq!(needed_version(&p), 4);
        p.clips[0].transition.kind = transition::TransitionKind::Fade;
        p.caption_style.words_shown = 3;
        assert_eq!(needed_version(&p), 4);
        p.caption_style.words_shown = 0;
        assert_eq!(needed_version(&p), 3);
        p.progress.on = true;
        assert_eq!(needed_version(&p), 4);
        p.progress.on = false;
        p.add_sfx(crate::sfx::Sfx::built_in(crate::sfx::Sound::Pop, 1.0));
        assert_eq!(needed_version(&p), 4);
    }

    #[test]
    fn stickers_and_the_progress_bar_are_saved() {
        let dir = std::env::temp_dir().join("editify_sticker_file");
        std::fs::create_dir_all(&dir).unwrap();
        let mut p = Project::default();
        p.add_title(Title {
            turn: -45.0,
            flip: true,
            ..Title::sticker(crate::stickers::Sticker::Fire, true)
        });
        assert_eq!(needed_version(&p), 4);
        p.progress.on = true;
        p.progress.top = true;
        let file = dir.join("p.editify");
        save(&p, &file).unwrap();
        let back = open(&file).unwrap().project;
        assert_eq!(back.progress, p.progress);
        let (a, b) = (&back.titles[0], &p.titles[0]);
        assert_eq!(
            (a.sticker, a.turn, a.flip, a.size),
            (b.sticker, b.turn, b.flip, b.size)
        );
        assert!(a.is_picture() && a.has_content());
        // A plain text's part of the file is as before.
        let plain = serde_json::to_string(&Title::default()).unwrap();
        assert!(
            !["sticker", "turn", "flip"]
                .iter()
                .any(|k| plain.contains(k))
        );
    }

    /// Opens `json` with `gone` missing on disk.
    fn load_without(json: &str, dir: &Path, gone: &[&str]) -> Loaded {
        let hidden = |n: &str| dir.join(format!("{n}.away"));
        for n in gone {
            std::fs::rename(dir.join(n), hidden(n)).unwrap();
        }
        let l = from_json(
            json,
            dir,
            &Default::default(),
            |_| Ok(info(10.0)),
            |_| Ok(60.0),
        )
        .unwrap();
        for n in gone {
            std::fs::rename(hidden(n), dir.join(n)).unwrap();
        }
        l
    }

    fn names(p: &Project) -> Vec<String> {
        p.clips.iter().map(|c| c.name()).collect()
    }

    /// Four clips a-d, plus one of everything else that holds a file.
    fn full_project(dir: &Path) -> Project {
        let file = |n: &str| {
            std::fs::write(dir.join(n), b"x").unwrap();
            dir.join(n)
        };
        let mut p = Project::default();
        for n in ["a.mp4", "b.mp4", "c.mp4", "d.mp4"] {
            p.add(file(n), info(10.0));
        }
        p.clips[1].speed = 2.0;
        p.clips[1].in_s = 3.0;
        p.clips[0].key = Some(ChromaKey {
            background: KeyBackground::Image(file("beach.png")),
            ..Default::default()
        });
        p.add_pip(file("under.mp4"), info(5.0), 1.0);
        p.add_pip(file("over.mp4"), info(5.0), 2.0);
        p.add_voiceover(crate::voiceover::Voiceover {
            path: file("take.wav"),
            start: 1.25,
            duration: 3.5,
            ..Default::default()
        });
        p.add_sfx(crate::sfx::Sfx {
            sound: None,
            path: file("boom.wav"),
            ..crate::sfx::Sfx::built_in(crate::sfx::Sound::Pop, 1.0)
        });
        p.add_title(Title::image(file("logo.png"), 0.0, 4.0));
        p.music = Some(Music {
            path: file("song.mp3"),
            duration: 60.0,
            volume_db: -9.0,
            ..Default::default()
        });
        p
    }

    const ALL_BUT_A: [&str; 10] = [
        "b.mp4",
        "c.mp4",
        "d.mp4",
        "beach.png",
        "under.mp4",
        "over.mp4",
        "take.wav",
        "boom.wav",
        "logo.png",
        "song.mp3",
    ];

    #[test]
    fn saving_without_the_media_loses_nothing() {
        let dir = temp_dir("missing_all");
        let json = to_json(&full_project(&dir), None).unwrap();
        let l = load_without(&json, &dir, &ALL_BUT_A);
        assert_eq!(l.missing.len(), ALL_BUT_A.len());
        assert_eq!(names(&l.project), ["a.mp4"]);
        assert!(l.project.uses(&dir.join("take.wav")));
        // Nothing was edited, so the file comes out the same, however often
        // it's saved while the files are away.
        let again = to_json(&l.project, None).unwrap();
        assert_eq!(again, json);
        let l = load_without(&again, &dir, &ALL_BUT_A);
        assert_eq!(to_json(&l.project, None).unwrap(), json);
        // With every file gone too.
        let mut all = ALL_BUT_A.to_vec();
        all.push("a.mp4");
        let l = load_without(&json, &dir, &all);
        assert!(l.project.clips.is_empty());
        assert_eq!(to_json(&l.project, None).unwrap(), json);
    }

    #[test]
    fn missing_items_return_to_their_places_after_edits() {
        let dir = temp_dir("missing_edit");
        let json = to_json(&full_project(&dir), None).unwrap();
        let mut p = load_without(&json, &dir, &["b.mp4", "beach.png", "under.mp4"]).project;
        assert_eq!(names(&p), ["a.mp4", "c.mp4", "d.mp4"]);
        // Split the clip before the gap, delete the one after it, and patch
        // the clip whose background is missing.
        assert!(p.split_at(4.0));
        let c = p.clips.iter().position(|c| c.name() == "c.mp4").unwrap();
        p.remove(c);
        patch_clip(&mut p.clips[0], &serde_json::json!({"muted": true})).unwrap();
        let back = load_without(&to_json(&p, None).unwrap(), &dir, &[]);
        assert!(back.missing.is_empty());
        let q = back.project;
        assert_eq!(names(&q), ["a.mp4", "a.mp4", "b.mp4", "d.mp4"]);
        assert_eq!((q.clips[2].speed, q.clips[2].in_s), (2.0, 3.0));
        for c in &q.clips[..2] {
            let k = c.key.as_ref().unwrap();
            assert_eq!(k.background, KeyBackground::Image(dir.join("beach.png")));
        }
        // Still drawn under the other PiP.
        let order: Vec<_> = q.pips.iter().map(|p| (p.clip.name(), p.track)).collect();
        assert_eq!(order, [("under.mp4".into(), 0), ("over.mp4".into(), 1)]);
    }

    #[test]
    fn replaced_or_removed_missing_media_stays_away() {
        let dir = temp_dir("missing_drop");
        let json = to_json(&full_project(&dir), None).unwrap();
        // New music and a new background win over the missing ones.
        let mut p = load_without(&json, &dir, &["song.mp3", "beach.png"]).project;
        let music = Music {
            path: dir.join("take.wav"),
            duration: 5.0,
            ..Default::default()
        };
        p.music = Some(music);
        let green = KeyBackground::Color([0, 255, 0, 255]);
        p.clips[0].key.as_mut().unwrap().background = green.clone();
        let q = load_without(&to_json(&p, None).unwrap(), &dir, &[]).project;
        assert_eq!(q.music.unwrap().path, dir.join("take.wav"));
        assert_eq!(q.clips[0].key.as_ref().unwrap().background, green);
        // Removed on purpose: not saved any more.
        let mut l = load_without(&json, &dir, &ALL_BUT_A);
        l.project.forget_missing(&l.missing);
        let q = load_without(&to_json(&l.project, None).unwrap(), &dir, &[]).project;
        assert_eq!(names(&q), ["a.mp4"]);
        assert!(q.pips.is_empty() && q.voiceovers.is_empty() && q.sfx.is_empty());
        assert!(q.titles.is_empty() && q.music.is_none());
    }

    #[test]
    fn a_newer_file_says_so_even_with_unknown_values() {
        let mut p = Project::default();
        p.add_black("/x.png".into(), 4.0);
        let json = to_json(&p, None).unwrap();
        let newer = json
            .replace("\"version\": 3", "\"version\": 99")
            .replace("\"motion\": \"None\"", "\"motion\": \"FromTheFuture\"");
        assert!(newer.contains("99") && newer.contains("FromTheFuture"));
        let open = |j: &str| {
            let none = Default::default();
            let r = from_json(j, Path::new("."), &none, |_| Ok(info(1.0)), |_| Ok(1.0));
            format!("{:#}", r.err().unwrap())
        };
        let e = open(&newer);
        assert!(
            e.contains("newer version") || e.contains("daha yeni"),
            "{e}"
        );
        // The same value in a file of this version is still an error.
        let e = open(&newer.replace("99", "3"));
        assert!(e.contains("FromTheFuture"), "{e}");
    }

    #[test]
    fn patches_change_only_named_fields_and_stay_in_range() {
        let mut p = Project::default();
        p.add(PathBuf::from("/media/a.mp4"), info(10.0));
        let c = &mut p.clips[0];
        c.muted = true;
        patch_clip(
            c,
            &serde_json::json!({
                "speed": 99.0,
                "out_s": 50.0,
                "grade": {"preset": "Warm"},
                "effects": [{"kind": "Blur", "amount": 3.0}],
                "path": "/elsewhere.mp4",
                "rotation": 90
            }),
        )
        .unwrap();
        assert_eq!(c.speed, 4.0);
        assert_eq!(c.out_s, 10.0);
        assert!(c.muted, "untouched fields stay");
        assert_eq!(c.grade.preset, Preset::Warm);
        assert_eq!(c.effects[0].amount, 1.0);
        assert_eq!(
            c.path,
            PathBuf::from("/media/a.mp4"),
            "the file can't be swapped"
        );
        assert_eq!(c.rotation, Rotation::R90);
        assert!(patch_clip(c, &serde_json::json!({"speed": "fast"})).is_err());

        let id = p.add_pip(PathBuf::from("/media/b.mp4"), info(5.0), 1.0);
        let i = p.pip_index(id).unwrap();
        patch_pip(
            &mut p.pips[i],
            &serde_json::json!({"start": 2.5, "size": 9.0, "clip": {"muted": true}}),
        )
        .unwrap();
        assert_eq!(p.pips[i].start, 2.5);
        assert_eq!(p.pips[i].size, 1.0);
        assert!(p.pips[i].clip.muted);
        assert_eq!(p.pips[i].id(), id);
    }

    #[test]
    fn round_trips_edits() {
        let dir = temp_dir("rt");
        let media = dir.join("a.mp4");
        std::fs::write(&media, b"x").unwrap();

        let mut p = Project::default();
        p.add(media.clone(), info(10.0));
        let c = &mut p.clips[0];
        c.in_s = 1.5;
        c.out_s = 6.0;
        c.speed = 2.0;
        c.muted = true;
        c.rotation = Rotation::R270;
        c.enhance = true;
        c.captions = vec![Caption {
            translation: None,
            words: vec![crate::subtitles::Word {
                text: "Merhaba".into(),
                start: 2.0,
                end: 2.5,
            }],
        }];
        p.caption_style.position = crate::subtitles::style::Position::Top;
        p.format = OutputFormat::Vertical;
        p.fill = Fill::Blur;
        p.clips[0].framing = (-0.5, 0.25);
        p.clips[0].transition = Transition {
            kind: transition::TransitionKind::Circle,
            duration: 1.2,
            ..Default::default()
        };
        p.export = crate::media::export_settings::Preset::WhatsApp.settings();
        let take = dir.join("take.wav");
        std::fs::write(&take, b"x").unwrap();
        p.add_voiceover(crate::voiceover::Voiceover {
            path: take.clone(),
            start: 1.25,
            duration: 3.5,
            volume_db: -2.0,
            ..Default::default()
        });
        p.voiceover_duck = 0.4;
        p.add_sfx(crate::sfx::Sfx::built_in(crate::sfx::Sound::Ding, 2.5));
        p.markers = vec![1.5, 4.0];
        let pid = p.add_pip(media.clone(), info(10.0), 1.5);
        {
            let pi = p.pip_index(pid).unwrap();
            let pp = &mut p.pips[pi];
            pp.clip.in_s = 2.0;
            pp.clip.out_s = 4.0;
            pp.shape = crate::pip::Shape::Circle;
            pp.border = 0.04;
            pp.pos = (0.2, 0.3);
            pp.volume_db = -6.0;
            pp.anim.x.set(0.5, 0.1);
            pp.anim.x.set(1.5, 0.9);
        }
        p.clips[0].speed_ramp.set(0.0, 2.0);
        p.clips[0].speed_ramp.set(2.0, 0.5);
        p.clips[0].reversed = true;
        p.clips[0].fade_in = 0.5;
        p.clips[0].fade_out = 1.25;
        p.clips[0].volume.set(0.0, -20.0);
        p.clips[0].volume.set(1.0, 0.0);
        let unused = dir.join("broll.mp4");
        std::fs::write(&unused, b"x").unwrap();
        p.add_media(&[media.clone(), unused.clone(), media.clone()]);
        let bg = dir.join("beach.png");
        std::fs::write(&bg, b"x").unwrap();
        p.clips[0].effects = vec![crate::media::effects::Effect {
            amount: 0.8,
            start: 1.0,
            len: 0.5,
            ..crate::media::effects::Effect::new(crate::media::effects::EffectKind::Vhs)
        }];
        p.clips[0].grade = Grade {
            preset: Preset::Cinematic,
            amount: 0.7,
            warmth: -0.4,
            vignette: 0.5,
            ..Grade::default()
        };
        p.clips[0].key = Some(ChromaKey {
            strength: 0.3,
            background: KeyBackground::Image(bg.clone()),
            ..ChromaKey::default()
        });
        let logo = dir.join("logo.png");
        std::fs::write(&logo, b"x").unwrap();
        p.add_title(Title {
            opacity: 0.5,
            ..Title::image(logo.clone(), 0.0, 4.0)
        });
        p.add_title(Title {
            text: "Başlık\nikinci satır".into(),
            start: 1.0,
            end: 2.5,
            boxed: true,
            ..Title::default()
        });
        let song = dir.join("song.mp3");
        std::fs::write(&song, b"x").unwrap();
        p.music = Some(crate::media::music::Music {
            path: song,
            duration: 1.0,
            volume_db: -18.0,
            ..Default::default()
        });

        let json = to_json(&p, None).unwrap();
        let loaded = from_json(
            &json,
            &dir,
            &Default::default(),
            |_| Ok(info(10.0)),
            |_| Ok(60.0),
        )
        .unwrap();
        assert!(loaded.missing.is_empty());
        let c = &loaded.project.clips[0];
        assert_eq!(
            (c.in_s, c.out_s, c.speed, c.muted, c.enhance),
            (1.5, 6.0, 2.0, true, true)
        );
        assert_eq!(c.rotation, Rotation::R270);
        assert_eq!(c.path, media);
        assert_eq!(c.captions[0].text(), "Merhaba");
        assert_eq!(c.framing, (-0.5, 0.25));
        assert_eq!(c.transition.kind, transition::TransitionKind::Circle);
        assert_eq!(c.transition.duration, 1.2);
        assert_eq!(
            loaded.project.export,
            crate::media::export_settings::Preset::WhatsApp.settings()
        );
        assert_eq!(loaded.project.media, vec![media.clone(), unused]);
        let vo = &loaded.project.voiceovers[0];
        assert_eq!(
            (vo.path.as_path(), vo.start, vo.duration, vo.volume_db),
            (take.as_path(), 1.25, 3.5, -2.0)
        );
        assert_eq!(loaded.project.voiceover_duck, 0.4);
        assert_eq!(loaded.project.markers, vec![1.5, 4.0]);
        assert_eq!(loaded.project.clips[0].volume.keys().len(), 2);
        assert_eq!(loaded.project.clips[0].speed_ramp.keys().len(), 2);
        assert!(loaded.project.clips[0].reversed);
        assert_eq!(loaded.project.clips[0].fade_in, 0.5);
        assert_eq!(loaded.project.clips[0].fade_out, 1.25);
        let pp = &loaded.project.pips[0];
        assert!((pp.anim.x.value_at(1.0, 0.0) - 0.5).abs() < 1e-5);
        assert_eq!((pp.start, pp.clip.in_s, pp.clip.out_s), (1.5, 2.0, 4.0));
        assert_eq!(
            (pp.shape, pp.border, pp.pos, pp.volume_db),
            (crate::pip::Shape::Circle, 0.04, (0.2, 0.3), -6.0)
        );
        assert_eq!(c.effects[0].kind, crate::media::effects::EffectKind::Vhs);
        assert_eq!(c.effects[0].amount, 0.8);
        assert_eq!((c.effects[0].start, c.effects[0].len), (1.0, 0.5));
        let s = &loaded.project.sfx;
        assert_eq!(s.len(), 1);
        assert_eq!(s[0].sound, Some(crate::sfx::Sound::Ding));
        assert_eq!((s[0].start, s[0].volume_db), (2.5, -6.0));
        assert!(s[0].id > 0);
        assert_eq!(c.grade.preset, Preset::Cinematic);
        assert_eq!(
            (c.grade.amount, c.grade.warmth, c.grade.vignette),
            (0.7, -0.4, 0.5)
        );
        let k = c.key.as_ref().unwrap();
        assert_eq!(k.strength, 0.3);
        assert_eq!(k.background, KeyBackground::Image(bg));
        let logo_t = &loaded.project.titles[0];
        assert_eq!(
            (logo_t.image.as_deref(), logo_t.opacity),
            (Some(logo.as_path()), 0.5)
        );
        let t = &loaded.project.titles[1];
        assert_eq!(
            (t.text.as_str(), t.start, t.end),
            ("Başlık\nikinci satır", 1.0, 2.5)
        );
        assert!(t.boxed && t.id != 0);
        let m = loaded.project.music.as_ref().unwrap();
        assert_eq!((m.volume_db, m.duration), (-18.0, 60.0));
        assert_eq!(
            (loaded.project.format, loaded.project.fill),
            (OutputFormat::Vertical, Fill::Blur)
        );
        assert_eq!(
            loaded.project.caption_style.position,
            crate::subtitles::style::Position::Top
        );
    }

    /// PiPs saved before tracks keep looking the same: each goes above the
    /// earlier ones it overlaps (they used to be drawn in list order).
    /// Tracks are saved and read back.
    #[test]
    fn gives_old_pips_tracks_and_keeps_them() {
        let dir = temp_dir("tracks");
        std::fs::write(dir.join("e.mp4"), b"x").unwrap();
        let path = serde_json::to_string(&dir.join("e.mp4")).unwrap();
        let clip = |out: f64| {
            format!(
                r#"{{"path":{path},"in_s":0,"out_s":{out},"speed":1,"muted":false,"rotation":0}}"#
            )
        };
        let pip = |start: f64, out: f64| {
            format!(
                r#"{{"clip":{},"start":{start},"pos":[0.5,0.5],"size":0.3}}"#,
                clip(out)
            )
        };
        // a 0..4, b 2..6 (over a), c 5..7 (over b only, but drawn above it).
        let json = format!(
            r#"{{"version":3,"clips":[{}],"pips":[{},{},{}]}}"#,
            clip(10.0),
            pip(0.0, 4.0),
            pip(2.0, 4.0),
            pip(5.0, 2.0)
        );
        let open = |json: &str| {
            from_json(
                json,
                &dir,
                &Default::default(),
                |_| Ok(info(10.0)),
                |_| Ok(60.0),
            )
            .unwrap()
            .project
        };
        let p = open(&json);
        let tracks = |p: &crate::project::Project| {
            let mut v: Vec<(f64, u32)> = p.pips.iter().map(|q| (q.start, q.track)).collect();
            v.sort_by(|x, y| x.0.total_cmp(&y.0));
            v.into_iter().map(|(_, t)| t).collect::<Vec<_>>()
        };
        assert_eq!(tracks(&p), [0, 1, 2]);

        let mut p = p;
        p.pips[0].fill = true;
        p.pips[0].clip.framing = (0.5, -1.0);
        let saved = to_json(&p, None).unwrap();
        assert!(saved.contains(r#""track": 2"#), "{saved}");
        let back = open(&saved);
        assert_eq!(tracks(&back), [0, 1, 2]);
        // Filling the frame (and which part shows) is kept too.
        let filled: Vec<_> = back.pips.iter().filter(|q| q.fill).collect();
        assert_eq!(filled.len(), 1);
        assert_eq!(filled[0].clip.framing, (0.5, -1.0));
    }

    #[test]
    fn opens_version_1_files() {
        let dir = temp_dir("v1");
        std::fs::write(dir.join("e.mp4"), b"x").unwrap();
        let json = format!(
            r#"{{"version":1,"clips":[{{"path":{},"in_s":0,"out_s":3,"speed":1,"muted":false,"rotation":0}}]}}"#,
            serde_json::to_string(&dir.join("e.mp4")).unwrap()
        );
        let loaded = from_json(
            &json,
            &dir,
            &Default::default(),
            |_| Ok(info(3.0)),
            |_| Ok(60.0),
        )
        .unwrap();
        assert!(loaded.project.clips[0].captions.is_empty());
        assert_eq!(loaded.project.caption_style, CaptionStyle::default());
    }

    #[test]
    fn finds_moved_media_next_to_project_and_reports_missing() {
        let dir = temp_dir("mv");
        std::fs::write(dir.join("b.mp4"), b"x").unwrap();
        let json = r#"{"version":1,"clips":[
            {"path":"/old/place/b.mp4","in_s":0,"out_s":5,"speed":1,"muted":false,"rotation":0},
            {"path":"/old/place/gone.mp4","in_s":0,"out_s":5,"speed":1,"muted":false,"rotation":0}
        ]}"#;
        let loaded = from_json(
            json,
            &dir,
            &Default::default(),
            |_| Ok(info(5.0)),
            |_| Ok(60.0),
        )
        .unwrap();
        assert_eq!(loaded.project.clips.len(), 1);
        assert_eq!(loaded.project.clips[0].path, dir.join("b.mp4"));
        assert_eq!(loaded.missing, vec![PathBuf::from("/old/place/gone.mp4")]);
    }

    #[test]
    fn clamps_trim_to_shorter_source() {
        let dir = temp_dir("cl");
        std::fs::write(dir.join("c.mp4"), b"x").unwrap();
        let json = format!(
            r#"{{"version":1,"clips":[{{"path":{},"in_s":2,"out_s":30,"speed":9,"muted":false,"rotation":45}}]}}"#,
            // JSON-escaped, so Windows backslashes stay valid.
            serde_json::to_string(&dir.join("c.mp4")).unwrap()
        );
        let loaded = from_json(
            &json,
            &dir,
            &Default::default(),
            |_| Ok(info(8.0)),
            |_| Ok(60.0),
        )
        .unwrap();
        let c = &loaded.project.clips[0];
        assert_eq!((c.in_s, c.out_s, c.speed), (2.0, 8.0, 4.0));
        assert_eq!(c.rotation, Rotation::R0);
    }

    #[test]
    fn rejects_newer_versions_and_garbage() {
        let dir = temp_dir("bad");
        assert!(
            from_json(
                r#"{"version":99,"clips":[]}"#,
                &dir,
                &Default::default(),
                |_| Ok(info(1.0)),
                |_| Ok(60.0)
            )
            .is_err()
        );
        assert!(
            from_json(
                "not json",
                &dir,
                &Default::default(),
                |_| Ok(info(1.0)),
                |_| Ok(60.0)
            )
            .is_err()
        );
    }

    #[test]
    fn save_writes_readable_file() {
        let dir = temp_dir("sv");
        let media = dir.join("d.mp4");
        std::fs::write(&media, b"x").unwrap();
        let mut p = Project::default();
        p.add(media, info(4.0));
        let file = dir.join("proj.editify");
        save(&p, &file).unwrap();
        let json = std::fs::read_to_string(&file).unwrap();
        assert!(
            from_json(
                &json,
                &dir,
                &Default::default(),
                |_| Ok(info(4.0)),
                |_| Ok(60.0)
            )
            .unwrap()
            .project
            .clips
            .len()
                == 1
        );
        assert!(!dir.join("proj.editify.tmp").exists());
    }

    #[test]
    fn relinks_files_the_user_located() {
        let dir = temp_dir("relink");
        let elsewhere = dir.join("new place");
        std::fs::create_dir_all(elsewhere.join("deep")).unwrap();
        let found = elsewhere.join("deep").join("gone.mp4");
        std::fs::write(&found, b"x").unwrap();
        let json = r#"{"version":3,"clips":[{"path":"/old/place/gone.mp4","in_s":0,"out_s":2,"speed":1,"muted":false,"rotation":0}]}"#;
        // Without help it is missing; searching a folder finds it by name.
        let loaded = from_json(
            json,
            &dir,
            &Default::default(),
            |_| Ok(info(5.0)),
            |_| Ok(60.0),
        )
        .unwrap();
        assert_eq!(loaded.missing, vec![PathBuf::from("/old/place/gone.mp4")]);
        let remap = search_folder(&loaded.missing, &elsewhere);
        assert_eq!(
            remap.get(&PathBuf::from("/old/place/gone.mp4")),
            Some(&found)
        );
        let loaded = from_json(json, &dir, &remap, |_| Ok(info(5.0)), |_| Ok(60.0)).unwrap();
        assert!(loaded.missing.is_empty());
        assert_eq!(loaded.project.clips[0].path, found);
    }
}
