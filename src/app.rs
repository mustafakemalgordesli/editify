use crate::ui::theme::Bold;
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Instant;

use crossbeam_channel::{Receiver, Sender, unbounded};
use eframe::egui::{self, Key, TextureHandle, TextureOptions};
use rodio::{MixerDeviceSink, Player};

use crate::file_actions::PendingAction;
use crate::history::History;
use crate::i18n::l;
use crate::media::audio::AudioStream;
use crate::media::decoder::{Frame, Poll, VideoStream};
use crate::media::enhance::{self, Analysis};
use crate::media::export::{ExportJob, ExportStatus};
use crate::media::probe::probe;
use crate::project::{EnhanceState, Project};
use crate::util::ffmpeg_available;

pub const VIDEO_EXTS: &[&str] = &[
    "mp4", "mov", "m4v", "mkv", "webm", "avi", "mts", "m2ts", "flv", "wmv", "3gp",
];

/// If the shown frame falls this far behind the playhead, the decoder is restarted.
const MAX_LAG: f64 = 0.6;
/// Start decoding the next clip this long before the cut. A cold decoder
/// start measured ~0.6 s on a slow Windows CI machine (and can exceed 1 s),
/// so leave plenty of margin.
pub(crate) const PREFETCH: f64 = 2.0;
/// How long a freeze frame lasts when it's made.
const FREEZE_LEN: f64 = 2.0;
/// Minimum time between single-frame decodes while the mouse is held.
const STILL_THROTTLE: std::time::Duration = std::time::Duration::from_millis(40);

/// (clip id, media path, analysed source range, result)
type AnalysisResult = (u64, PathBuf, (f64, f64), Result<Analysis, String>);

/// Edge frames of the two clips around a transition, for blending in the preview.
struct TransitionStills {
    /// (outgoing clip id, incoming clip id, project revision)
    key: (u64, u64, u64),
    started: Instant,
    /// The outgoing clip's last frame and the incoming clip's first frame.
    a_last: Option<egui::ColorImage>,
    b_first: Option<egui::ColorImage>,
    a_stream: Option<VideoStream>,
    b_stream: Option<VideoStream>,
}

/// A clip's reversed copy, being made or ready.
pub(crate) enum Reversing {
    Making(f32),
    Ready(PathBuf),
    Failed(String),
}

/// A picture-in-picture's preview decoder and its latest picture.
pub(crate) struct PipPlayer {
    stream: Option<VideoStream>,
    revision: u64,
    single: bool,
    started: Instant,
    pending: Option<Frame>,
    /// Timeline time of the picture shown, and the playhead a still was made for.
    shown_t: f64,
    still_for: f64,
    pub texture: Option<TextureHandle>,
}

/// A title drawn to a texture, at output resolution.
pub(crate) struct TitleTexture {
    key: u64,
    pub texture: TextureHandle,
    /// Image size in output pixels.
    pub size: egui::Vec2,
}

struct ActiveVideo {
    stream: VideoStream,
    single: bool,
    started: Instant,
}

/// Progress (0..1) or the result of preparing a reversed clip copy.
type ReverseMsg = (
    crate::media::reverse::Key,
    Option<f32>,
    Option<Result<PathBuf, String>>,
);
/// An update check's result: (started by the user, latest release if newer).
type UpdateMsg = (bool, Result<Option<crate::update::Release>, String>);

pub struct EditorApp {
    pub(crate) project: Project,
    pub(crate) selected: Option<u64>,
    pub(crate) selected_title: Option<u64>,
    /// What Copy / Cut last took (pasted with Paste, ⌘V).
    pub(crate) clipboard: Option<Copied>,
    /// Title being dragged in the preview.
    pub(crate) title_drag: Option<u64>,
    pub(crate) title_textures: HashMap<u64, TitleTexture>,
    /// Rendered template previews, for the interface language they were made in.
    pub(crate) sticker_previews: Vec<TextureHandle>,
    pub(crate) template_previews: Option<(bool, Vec<TextureHandle>)>,
    /// The same for the subtitle looks.
    pub(crate) caption_previews: Option<(bool, Vec<TextureHandle>)>,
    trans_stills: Option<TransitionStills>,
    pub(crate) playhead: f64,
    pub(crate) playing: bool,
    play_anchor: (Instant, f64),

    video: Option<ActiveVideo>,
    pending: Option<Frame>,
    pub(crate) texture: Option<TextureHandle>,
    shown_t: f64,
    still_needed: bool,

    audio_out: Option<(MixerDeviceSink, Arc<Player>)>,
    audio: Option<AudioStream>,
    /// Project revision the running audio stream was started for.
    audio_rev: Option<u64>,
    /// The next clip's decoder, started shortly before the cut so the change is seamless.
    next_video: Option<ActiveVideo>,
    /// When the last single-frame (paused) decode was started; throttles scrubbing.
    last_still: Instant,

    pub(crate) export: Option<ExportJob>,
    /// The export settings window is open.
    pub(crate) export_dialog: bool,
    pub(crate) message: Option<(String, bool)>,
    pub(crate) ffmpeg_ok: bool,
    pub(crate) drag_from: Option<usize>,

    analysis_tx: Sender<AnalysisResult>,
    analysis_rx: Receiver<AnalysisResult>,

    pub(crate) history: History,
    /// Unsaved changes, as of the last history check (for the window title
    /// and autosave; decisions that matter recompute it).
    pub(crate) dirty: bool,
    /// Project revision at the last history check.
    pub(crate) checked_rev: u64,
    /// State as last saved (or opened), to tell whether there are unsaved changes.
    pub(crate) saved: crate::history::Snapshot,
    pub(crate) project_path: Option<PathBuf>,
    pub(crate) confirm: Option<PendingAction>,
    pub(crate) window_title: String,
    pub(crate) quit_allowed: bool,
    pub(crate) quit_requested: bool,

    pub(crate) inspector_tab: InspectorTab,
    pub(crate) caption_run: Option<crate::captions::CaptionRun>,
    /// Where "Create subtitles" takes the speech from.
    pub(crate) caption_source: crate::project::CaptionSource,
    /// A running audio sync: the take's id and the result.
    pub(crate) sync_job: Option<(u64, Receiver<Result<crate::media::sync::Placement, String>>)>,
    /// Audio files waiting for the user to say whether they're speech or music.
    pub(crate) audio_choice: Option<Vec<PathBuf>>,
    pub(crate) caption_overlay: Option<crate::captions::CaptionOverlay>,
    /// Caption row being edited: (clip id, caption index, text buffer).
    pub(crate) caption_edit: Option<(u64, usize, String)>,
    /// The caption edit box was just opened and should take keyboard focus.
    pub(crate) caption_edit_focus: bool,
    /// The edited line was drawn this frame (otherwise its edit is kept and closed).
    pub(crate) caption_edit_seen: bool,
    /// The subtitle band is being dragged up or down in the preview.
    pub(crate) caption_drag: bool,
    pub(crate) autocut_opts: crate::autocut::Options,
    pub(crate) autocut: Option<crate::captions::AutoCutRun>,

    pub(crate) timeline_view: crate::ui::timeline::View,
    pub(crate) trim_drag: Option<crate::ui::timeline::TrimDrag>,
    /// Beats per music file, in song time (empty = no clear beat).
    pub(crate) beats: HashMap<PathBuf, Beats>,
    beat_tx: Sender<(PathBuf, Option<Vec<f64>>)>,
    beat_rx: Receiver<(PathBuf, Option<Vec<f64>>)>,
    /// Beats per clip for "Cut to the beat" (0 = nearest beat).
    pub(crate) beats_per_clip: usize,
    /// Audio peaks per media file, for timeline waveforms.
    pub(crate) waveforms: HashMap<PathBuf, Waveform>,
    wave_tx: Sender<(PathBuf, Option<Arc<Vec<f32>>>)>,
    wave_rx: Receiver<(PathBuf, Option<Arc<Vec<f32>>>)>,

    /// For starting background work from anywhere.
    pub(crate) ctx: egui::Context,
    load_tx: Sender<Loaded>,
    load_rx: Receiver<Loaded>,
    pub(crate) media_cache: crate::media_bin::MediaCache,
    pub(crate) library: crate::library::Library,
    /// The left rail's section, whether its panel is open, and the
    /// inspector tab seen last frame (to open the matching section).
    pub(crate) section: Section,
    pub(crate) section_open: bool,
    pub(crate) last_tab: InspectorTab,
    pub(crate) media_tab: MediaTab,
    /// Selected files in the media panel.
    pub(crate) media_selection: Vec<PathBuf>,
    pub(crate) file_confirm: Option<FileConfirm>,
    pub(crate) projects_open: bool,
    pub(crate) relink: Option<crate::file_actions::Relink>,

    /// The voiceover being recorded.
    pub(crate) recorder: Option<crate::media::recorder::Recorder>,
    pub(crate) selected_voiceover: Option<u64>,
    pub(crate) selected_sfx: Option<u64>,
    /// Plays a sound effect on its own, for listening before adding it.
    listen_player: Option<Player>,
    pub(crate) selected_pip: Option<u64>,
    pub(crate) pip_players: HashMap<u64, PipPlayer>,
    /// Reversed copies of clips set to play backwards.
    pub(crate) reversing: HashMap<crate::media::reverse::Key, Reversing>,
    rev_tx: Sender<ReverseMsg>,
    rev_rx: Receiver<ReverseMsg>,
    /// PiP being dragged in the preview.
    pub(crate) pip_drag: Option<u64>,
    /// Microphone names, listed when the audio tab is first shown.
    pub(crate) mic_names: Option<Vec<String>>,
    vo_tx: Sender<(PathBuf, Result<Analysis, String>)>,
    vo_rx: Receiver<(PathBuf, Result<Analysis, String>)>,
    vo_pending: std::collections::HashSet<PathBuf>,

    pub(crate) settings: crate::autosave::Settings,
    /// When the last autosave check wrote something.
    pub(crate) autosave_at: Instant,
    /// What the last autosave wrote, to avoid rewriting unchanged work.
    pub(crate) autosaved: crate::history::Snapshot,
    pub(crate) last_autosave: Option<std::time::SystemTime>,
    /// Where this window's unsaved work is autosaved.
    pub(crate) recovery_file: crate::autosave::RecoveryFile,
    /// A recovery file from an earlier session, offered at start.
    pub(crate) recovery_offer: Option<crate::autosave::Recovery>,
    /// A newer release found by the update check (hidden once dismissed).
    pub(crate) update_available: Option<crate::update::Release>,
    /// A running update check: (started by the user, result).
    update_rx: Option<Receiver<UpdateMsg>>,
    /// The AI control (MCP) server, while it's on.
    pub(crate) mcp: Option<crate::mcp::Handle>,
    /// The AI control window is open.
    pub(crate) mcp_open: bool,
}

#[derive(Clone, Copy, PartialEq, Eq, Default)]
pub enum MediaTab {
    #[default]
    Project,
    Library,
}

/// Actions on files that need a yes first.
pub enum FileConfirm {
    /// Move these files into the global library.
    MoveToLibrary(Vec<PathBuf>),
    /// Delete this library file (its name in the library) permanently.
    DeleteFromLibrary(String),
    /// Delete this project file permanently.
    DeleteProject(PathBuf),
}

/// Files being dragged from the media panel onto the timeline.
pub struct MediaDrag(pub Vec<PathBuf>);

fn set_texture(
    ctx: &egui::Context,
    slot: &mut Option<TextureHandle>,
    id: u64,
    image: egui::ColorImage,
) {
    match slot {
        Some(t) => t.set(image, TextureOptions::LINEAR),
        None => *slot = Some(ctx.load_texture(format!("pip{id}"), image, TextureOptions::LINEAR)),
    }
}

/// Where files being read in the background will go.
#[derive(Clone, Copy)]
pub(crate) enum ProbeTarget {
    Timeline(Option<usize>),
    /// Timeline time and overlay track.
    Pips(f64, u32),
}

type ProbeResult = Result<crate::media::probe::MediaInfo, String>;

/// Files read on a worker thread, waiting to be used.
pub(crate) enum Loaded {
    Files(Vec<PathBuf>, Vec<ProbeResult>, ProbeTarget),
    Music(PathBuf, Result<f64, String>),
    /// Speech files with their lengths, to place from a timeline time.
    Speech(Vec<(PathBuf, Result<f64, String>)>, f64),
    KeyVideo(u64, PathBuf, ProbeResult),
    /// The user's own sound effect with its length, for a timeline time.
    Sfx(PathBuf, Result<f64, String>, f64),
}

pub enum Beats {
    Loading,
    Ready(Arc<Vec<f64>>),
    Failed,
}

pub enum Waveform {
    Loading,
    Ready(Arc<Vec<f32>>),
    Failed,
}

/// A copied timeline item, pasted at the playhead.
#[derive(Clone)]
pub enum Copied {
    Clip(crate::project::Clip),
    Title(crate::titles::Title),
    Pip(crate::pip::Pip),
    Sfx(crate::sfx::Sfx),
}

/// Put on the system clipboard by Copy, so ⌘V reaches Editify (the window
/// only reports a paste when the clipboard holds text) and so copying text
/// elsewhere afterwards means a paste no longer pastes the old item.
const CLIPBOARD_MARK: &str = "Editify item";
/// How far J jumps back.
const JUMP_BACK: f64 = 5.0;
/// M on a marker (within this many seconds) removes it.
const MARKER_NEAR: f64 = 0.05;

/// The sections of the left rail; each opens its panel beside the rail.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Section {
    Media,
    Audio,
    Text,
    Captions,
}

#[derive(Clone, Copy, PartialEq, Eq, Default)]
pub enum InspectorTab {
    #[default]
    Clip,
    Subtitles,
    Text,
    Music,
}

impl EditorApp {
    pub fn new(cc: &eframe::CreationContext<'_>) -> Self {
        crate::ui::theme::install(&cc.egui_ctx);
        crate::autosave::Settings::load().theme.apply(&cc.egui_ctx);

        let audio_out = rodio::DeviceSinkBuilder::open_default_sink()
            .ok()
            .map(|sink| {
                let player = Arc::new(Player::connect_new(sink.mixer()));
                (sink, player)
            });

        let ffmpeg_ok = ffmpeg_available();
        if ffmpeg_ok {
            // Encoder detection runs test encodes; do it before the first export.
            std::thread::spawn(crate::media::encoder::hevc); // detects the H.264 encoder too
        }
        let message = (!ffmpeg_ok).then(|| {
            (
                l(
                    "Uygulamayla gelen ffmpeg bulunamadı; Editify'ı yeniden indirip kurun",
                    "The bundled ffmpeg is missing; please download and install Editify again",
                )
                .to_string(),
                true,
            )
        });

        let (analysis_tx, analysis_rx) = unbounded();
        let (wave_tx, wave_rx) = unbounded();
        let (beat_tx, beat_rx) = unbounded();
        let (vo_tx, vo_rx) = unbounded();
        let (load_tx, load_rx) = unbounded();
        let (rev_tx, rev_rx) = unbounded();
        Self {
            project: Project::default(),
            selected: None,
            selected_title: None,
            clipboard: None,
            title_drag: None,
            title_textures: HashMap::new(),
            sticker_previews: Vec::new(),
            template_previews: None,
            caption_previews: None,
            trans_stills: None,
            playhead: 0.0,
            playing: false,
            play_anchor: (Instant::now(), 0.0),
            video: None,
            pending: None,
            texture: None,
            shown_t: 0.0,
            still_needed: true,
            audio_out,
            audio: None,
            audio_rev: None,
            next_video: None,
            last_still: Instant::now(),
            export: None,
            export_dialog: false,
            message,
            ffmpeg_ok,
            drag_from: None,
            analysis_tx,
            analysis_rx,
            history: History::default(),
            dirty: false,
            checked_rev: 0,
            saved: Default::default(),
            project_path: None,
            confirm: None,
            window_title: String::new(),
            quit_allowed: false,
            quit_requested: false,
            inspector_tab: InspectorTab::Clip,
            caption_run: None,
            caption_source: Default::default(),
            audio_choice: None,
            sync_job: None,
            caption_overlay: None,
            caption_edit: None,
            caption_edit_focus: false,
            caption_edit_seen: false,
            caption_drag: false,
            autocut_opts: Default::default(),
            autocut: None,
            timeline_view: Default::default(),
            trim_drag: None,
            beats: HashMap::new(),
            beat_tx,
            beat_rx,
            beats_per_clip: 0,
            waveforms: HashMap::new(),
            wave_tx,
            wave_rx,
            ctx: cc.egui_ctx.clone(),
            load_tx,
            load_rx,
            media_cache: Default::default(),
            library: crate::library::Library::open(crate::library::default_root()),
            section: Section::Media,
            section_open: true,
            last_tab: InspectorTab::Clip,
            media_tab: MediaTab::Project,
            media_selection: Vec::new(),
            file_confirm: None,
            projects_open: false,
            relink: None,
            recorder: None,
            selected_voiceover: None,
            selected_sfx: None,
            listen_player: None,
            selected_pip: None,
            pip_players: HashMap::new(),
            reversing: HashMap::new(),
            rev_tx,
            rev_rx,
            pip_drag: None,
            mic_names: None,
            vo_tx,
            vo_rx,
            vo_pending: Default::default(),
            settings: crate::autosave::Settings::load(),
            autosave_at: Instant::now(),
            autosaved: Default::default(),
            last_autosave: None,
            recovery_file: crate::autosave::RecoveryFile::new(),
            recovery_offer: crate::autosave::find_recovery(),
            update_available: None,
            update_rx: None,
            mcp: None,
            mcp_open: false,
        }
        .with_startup_update_check()
        .with_mcp()
    }

    /// Starts AI control if the user turned it on; otherwise notes that
    /// Editify is open (so `editify mcp` can say how to turn it on).
    fn with_mcp(mut self) -> Self {
        if self.settings.mcp_enabled {
            self.set_mcp(true, false);
        } else {
            crate::mcp::write_discovery(None, None);
        }
        self
    }

    /// `--mcp`: AI control on for this run (started by `editify mcp`).
    pub fn enable_mcp_for_session(&mut self) {
        self.set_mcp(true, false);
    }

    fn with_startup_update_check(mut self) -> Self {
        let s = &self.settings;
        if s.check_updates && crate::update::due(s.last_update_check, crate::update::now_secs()) {
            self.check_for_updates(false);
        }
        self
    }

    /// Looks for a newer release in the background. `manual` reports the
    /// outcome either way; the automatic check only speaks up for a new version.
    pub(crate) fn check_for_updates(&mut self, manual: bool) {
        if self.update_rx.is_some() {
            return;
        }
        let (tx, rx) = crossbeam_channel::bounded(1);
        let ctx = self.ctx.clone();
        std::thread::spawn(move || {
            let r = crate::update::check(env!("CARGO_PKG_VERSION")).map_err(|e| format!("{e:#}"));
            let _ = tx.send((manual, r));
            ctx.request_repaint();
        });
        self.update_rx = Some(rx);
        self.settings.last_update_check = crate::update::now_secs();
        self.settings.save();
    }

    fn update_update_check(&mut self) {
        let Some(rx) = &self.update_rx else { return };
        let Ok((manual, result)) = rx.try_recv() else {
            return;
        };
        self.update_rx = None;
        match result {
            Ok(Some(r)) => {
                crate::logs::info(&format!("Update available: {}", r.version));
                let skipped = self.settings.skipped_version.as_deref() == Some(r.version.as_str());
                if manual || !skipped {
                    self.update_available = Some(r);
                }
            }
            Ok(None) if manual => self.info(t!(
                "Editify güncel (sürüm {})",
                "Editify is up to date (version {})",
                env!("CARGO_PKG_VERSION")
            )),
            Ok(None) => {}
            Err(e) if manual => self.error(t!(
                "Güncelleme kontrol edilemedi: {e}",
                "Couldn't check for updates: {e}"
            )),
            Err(e) => crate::logs::info(&format!("Update check failed: {e}")),
        }
    }

    // ---------- project actions ----------

    pub(crate) fn info(&mut self, msg: impl Into<String>) {
        let msg = msg.into();
        crate::logs::info(&msg);
        self.message = Some((msg, false));
    }

    pub(crate) fn error(&mut self, msg: impl Into<String>) {
        let msg = msg.into();
        crate::logs::error(&msg);
        self.message = Some((msg, true));
    }

    /// Picks any number of video/audio files into the project's media area.
    pub(crate) fn open_dialog(&mut self) {
        let all: Vec<&str> = VIDEO_EXTS
            .iter()
            .chain(crate::media::music::AUDIO_EXTS)
            .chain(crate::media::chroma::IMAGE_EXTS)
            .copied()
            .collect();
        if let Some(files) = rfd::FileDialog::new()
            .add_filter(l("Video, ses ve fotoğraf", "Video, audio and photos"), &all)
            .add_filter(l("Tüm dosyalar", "All files"), &["*"])
            .pick_files()
        {
            self.import_media(files);
        }
    }

    /// Picks a folder and imports every video/audio file in it (and below).
    pub(crate) fn import_folder_dialog(&mut self) {
        if let Some(dir) = rfd::FileDialog::new().pick_folder() {
            self.import_media(vec![dir]);
        }
    }

    /// Puts files (folders are searched) into the project's media area.
    pub(crate) fn import_media(&mut self, items: Vec<PathBuf>) {
        const MAX: usize = 1000;
        let mut files = Vec::new();
        for p in items {
            if p.is_dir() {
                files.extend(crate::media_bin::scan_folder(&p, MAX));
            } else if crate::media_bin::kind_of(&p).is_some() {
                files.push(p);
            }
        }
        if files.is_empty() {
            self.error(l(
                "Desteklenen video, ses ya da fotoğraf dosyası yok",
                "No supported video, audio or photo files",
            ));
            return;
        }
        let added = self.project.add_media(&files);
        for f in &files {
            self.media_cache.request(&self.ctx, f);
        }
        self.section = Section::Media;
        self.section_open = true;
        self.media_tab = MediaTab::Project;
        self.info(t!(
            "{added} dosya proje medyasına eklendi",
            "{added} file(s) added to project media"
        ));
    }

    /// Adds files to the timeline (at clip position `at`, or the end).
    /// For audio files the user picks speech (a voiceover track, which gets
    /// subtitles) or background music. Files whose details aren't known yet
    /// are read in the background, then placed.
    pub(crate) fn add_to_timeline(&mut self, files: &[PathBuf], at: Option<usize>) {
        let mut videos = Vec::new();
        let mut audio = Vec::new();
        for path in files {
            if crate::media_bin::kind_of(path) == Some(crate::media_bin::Kind::Audio) {
                audio.push(path.clone());
            } else {
                videos.push(path.clone());
            }
        }
        if !audio.is_empty() {
            self.audio_choice = Some(audio);
        }
        self.probe_then(videos, ProbeTarget::Timeline(at));
    }

    /// Lines a take up with the clips' own sound, in the background.
    pub(crate) fn sync_take(&mut self, id: u64) {
        if self.sync_job.is_some() {
            return;
        }
        let Some(take) = self.project.voiceovers.iter().find(|v| v.id == id).cloned() else {
            return;
        };
        let project = self.project.clone();
        let (tx, rx) = crossbeam_channel::bounded(1);
        let ctx = self.ctx.clone();
        std::thread::spawn(move || {
            let r = crate::media::sync::find(&project, &take).map_err(|e| format!("{e:#}"));
            let _ = tx.send(r);
            ctx.request_repaint();
        });
        self.sync_job = Some((id, rx));
    }

    fn update_sync(&mut self) {
        let Some((id, rx)) = &self.sync_job else {
            return;
        };
        let Ok(result) = rx.try_recv() else { return };
        let id = *id;
        self.sync_job = None;
        match result {
            Ok(p) => {
                let Some(v) = self.project.voiceovers.iter_mut().find(|v| v.id == id) else {
                    return; // removed meanwhile
                };
                let moved = p.start - v.start;
                v.start = p.start;
                v.offset = p.offset;
                v.duration = p.duration;
                self.project.touch();
                self.selected_voiceover = Some(id);
                crate::logs::info(&format!(
                    "Synced take {id}: start {:.3}, peak {:.1}",
                    p.start, p.score
                ));
                self.info(t!(
                    "Eşlendi: kayıt {} konumuna taşındı ({:+.2} sn)",
                    "Synced: the take now starts at {} ({:+.2} s)",
                    crate::util::fmt_time(p.start),
                    moved
                ));
            }
            Err(e) => self.error(t!("Eşleme: {e}", "Sync: {e}")),
        }
    }

    /// Splits the selected take at the playhead. Returns false if no take
    /// is selected under the playhead.
    pub(crate) fn split_take_at_playhead(&mut self) -> bool {
        let Some(i) = self
            .selected_voiceover
            .and_then(|id| self.project.voiceover_index(id))
        else {
            return false;
        };
        let t = self.playhead;
        let v = &mut self.project.voiceovers[i];
        if t <= v.start || t >= v.end() {
            return false;
        }
        match v.split_at(t) {
            Some(after) => {
                let id = self.project.add_voiceover(after);
                self.selected_voiceover = Some(id);
            }
            None => self.error(l(
                "Burada bölünemez (kaydın kenarına çok yakın)",
                "Can't split here (too close to the take's edge)",
            )),
        }
        true
    }

    /// With no video on the timeline, adds a black picture `len` seconds
    /// long so sound alone can be edited, previewed and exported.
    fn black_under_sound(&mut self, len: f64) {
        if !self.project.clips.is_empty() || len <= 0.0 {
            return;
        }
        match crate::project::black_frame() {
            Ok(path) => {
                let id = self.project.add_black(path, len);
                self.selected = Some(id);
                self.seek(self.playhead);
            }
            Err(e) => self.error(t!(
                "Siyah görüntü oluşturulamadı: {e}",
                "Couldn't make the black picture: {e}"
            )),
        }
    }

    /// Places audio files as speech tracks (voiceovers), one after another
    /// from timeline time `start`, once their lengths are read.
    pub(crate) fn add_speech(&mut self, paths: Vec<PathBuf>, start: f64) {
        let (tx, ctx) = (self.load_tx.clone(), self.ctx.clone());
        std::thread::spawn(move || {
            let read = paths
                .into_iter()
                .map(|p| {
                    let r = crate::media::music::probe_audio(&p).map_err(|e| e.to_string());
                    (p, r)
                })
                .collect();
            let _ = tx.send(Loaded::Speech(read, start));
            ctx.request_repaint();
        });
    }

    /// Adds video files as picture-in-picture from timeline time `start`
    /// (one after another).
    pub(crate) fn add_pips(&mut self, files: &[PathBuf], start: f64, track: u32) {
        self.probe_then(files.to_vec(), ProbeTarget::Pips(start, track));
    }

    /// Gets every file's details (from the media cache, or by reading the
    /// files on a worker thread) and then adds them to `target`.
    fn probe_then(&mut self, files: Vec<PathBuf>, target: ProbeTarget) {
        if files.is_empty() {
            return;
        }
        let cached: Vec<Option<crate::media::probe::MediaInfo>> = files
            .iter()
            .map(|f| self.media_cache.video_info(f))
            .collect();
        if cached.iter().all(Option::is_some) {
            let infos = cached
                .into_iter()
                .map(|i| Ok(i.expect("checked")))
                .collect();
            self.place_probed(files, infos, target);
            return;
        }
        let (tx, ctx) = (self.load_tx.clone(), self.ctx.clone());
        std::thread::spawn(move || {
            let infos = files
                .iter()
                .zip(cached)
                .map(|(f, c)| {
                    c.map(Ok)
                        .unwrap_or_else(|| probe(f).map_err(|e| e.to_string()))
                })
                .collect();
            let _ = tx.send(Loaded::Files(files, infos, target));
            ctx.request_repaint();
        });
    }

    /// Adds read files to the timeline or as PiPs.
    fn place_probed(
        &mut self,
        files: Vec<PathBuf>,
        infos: Vec<Result<crate::media::probe::MediaInfo, String>>,
        target: ProbeTarget,
    ) {
        let name = |p: &PathBuf| {
            p.file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default()
        };
        match target {
            ProbeTarget::Timeline(at) => {
                let mut pos = at
                    .unwrap_or(self.project.clips.len())
                    .min(self.project.clips.len());
                let mut added = 0;
                for (path, info) in files.into_iter().zip(infos) {
                    match info {
                        Ok(info) => {
                            self.project.insert(pos, path, info);
                            pos += 1;
                            added += 1;
                        }
                        Err(e) => self.error(format!("{}: {e}", name(&path))),
                    }
                }
                if added > 0 {
                    self.selected = Some(self.project.clips[pos - 1].id);
                    self.selected_pip = None;
                    self.info(t!("{added} klip eklendi", "{added} clip(s) added"));
                    self.seek(self.playhead);
                    self.still_needed = true;
                }
            }
            ProbeTarget::Pips(start, track) => {
                let mut t = start.clamp(
                    0.0,
                    (self.project.duration() - crate::project::MIN_LEN).max(0.0),
                );
                let mut last = None;
                for (path, info) in files.into_iter().zip(infos) {
                    match info {
                        Ok(info) => {
                            let id = self.project.add_pip_on(path, info, t, track);
                            if let Some(i) = self.project.pip_index(id) {
                                t = self.project.pips[i].end();
                            }
                            last = Some(id);
                        }
                        Err(e) => self.error(format!("{}: {e}", name(&path))),
                    }
                }
                if let Some(id) = last {
                    self.selected_pip = Some(id);
                    self.inspector_tab = InspectorTab::Clip;
                    self.info(l("Resim içinde resim eklendi", "Picture-in-picture added"));
                    self.seek(self.playhead);
                }
            }
        }
    }

    /// Reads a music file's length in the background, then uses it.
    pub(crate) fn set_music(&mut self, path: PathBuf) {
        let (tx, ctx) = (self.load_tx.clone(), self.ctx.clone());
        std::thread::spawn(move || {
            let r = crate::media::music::probe_audio(&path).map_err(|e| e.to_string());
            let _ = tx.send(Loaded::Music(path, r));
            ctx.request_repaint();
        });
    }

    /// Reads a sound file's length in the background, then adds it as a
    /// sound effect at timeline time `at`.
    pub(crate) fn load_sfx(&mut self, path: PathBuf, at: f64) {
        let (tx, ctx) = (self.load_tx.clone(), self.ctx.clone());
        std::thread::spawn(move || {
            let r = crate::media::music::probe_audio(&path).map_err(|e| e.to_string());
            let _ = tx.send(Loaded::Sfx(path, r, at));
            ctx.request_repaint();
        });
    }

    /// Plays a built-in sound effect once, unless the timeline is playing.
    pub(crate) fn listen(&mut self, sound: crate::sfx::Sound) {
        use std::num::NonZero;
        let Some((sink, _)) = &self.audio_out else {
            return;
        };
        if self.playing {
            return;
        }
        let player = Player::connect_new(sink.mixer());
        player.append(rodio::buffer::SamplesBuffer::new(
            NonZero::new(crate::media::audio::CHANNELS).expect("not zero"),
            NonZero::new(crate::media::audio::RATE).expect("not zero"),
            sound.samples().concat(),
        ));
        self.listen_player = Some(player); // replaces (stops) the last one
    }

    /// Reads a green-screen background video in the background, then uses it.
    pub(crate) fn set_key_video(&mut self, clip_id: u64, path: PathBuf) {
        let (tx, ctx) = (self.load_tx.clone(), self.ctx.clone());
        std::thread::spawn(move || {
            let r = probe(&path).map_err(|e| e.to_string());
            let _ = tx.send(Loaded::KeyVideo(clip_id, path, r));
            ctx.request_repaint();
        });
    }

    /// Applies files read in the background.
    fn update_loaded(&mut self) {
        while let Ok(done) = self.load_rx.try_recv() {
            match done {
                Loaded::Files(files, infos, target) => self.place_probed(files, infos, target),
                Loaded::Music(path, Ok(duration)) => {
                    let mut m = self.project.music.take().unwrap_or_default();
                    m.path = path;
                    m.duration = duration;
                    m.offset = 0.0;
                    self.info(t!("Müzik eklendi: {}", "Music added: {}", m.name()));
                    let len = m.duration - m.offset;
                    self.project.music = Some(m);
                    self.project.touch();
                    self.black_under_sound(len);
                }
                Loaded::Music(_, Err(e)) => {
                    self.error(t!("Müzik eklenemedi: {e}", "Couldn't add the music: {e}"))
                }
                Loaded::Sfx(path, Ok(duration), at) => {
                    let id = self
                        .project
                        .add_sfx(crate::sfx::Sfx::from_file(path, duration, at));
                    self.select_sfx(id);
                }
                Loaded::Sfx(_, Err(e), _) => self.error(t!(
                    "Ses efekti eklenemedi: {e}",
                    "Couldn't add the sound effect: {e}"
                )),
                Loaded::Speech(files, start) => {
                    let mut t = start;
                    let mut added = 0;
                    for (path, r) in files {
                        match r {
                            Ok(duration) => {
                                self.project.add_media(std::slice::from_ref(&path));
                                let id = self.project.add_voiceover(crate::voiceover::Voiceover {
                                    path,
                                    start: t,
                                    duration,
                                    file_len: duration,
                                    ..Default::default()
                                });
                                self.selected_voiceover = Some(id);
                                t += duration;
                                added += 1;
                            }
                            Err(e) => self.error(t!(
                                "Ses eklenemedi: {}: {e}",
                                "Couldn't add the audio: {}: {e}",
                                path.display()
                            )),
                        }
                    }
                    if added > 0 {
                        self.black_under_sound(t);
                        self.inspector_tab = InspectorTab::Music;
                        self.info(t!(
                            "{added} konuşma kaydı eklendi. Altyazı için: Altyazı sekmesi → Altyazı oluştur",
                            "Added {added} speech track(s). For subtitles: Subtitles tab → Create subtitles"
                        ));
                    }
                }
                Loaded::KeyVideo(id, path, Ok(info)) => {
                    let key = self
                        .project
                        .index_of(id)
                        .and_then(|i| self.project.clips[i].key.as_mut());
                    if let Some(k) = key {
                        k.background = crate::media::chroma::KeyBackground::Video {
                            path,
                            duration: info.duration,
                        };
                        self.project.touch();
                        self.seek(self.playhead);
                    }
                }
                Loaded::KeyVideo(_, _, Err(e)) => self.error(e),
            }
        }
    }

    /// Moves files into the global library and points the open project at
    /// their new place. (Called after the user confirmed.)
    pub(crate) fn move_to_library(&mut self, files: &[PathBuf]) {
        let (moved, failed) = self.library.add(files);
        for (from, to) in &moved {
            // Edits not recorded yet become a step before the paths change.
            self.commit_history_now();
            self.project.relink(from, to);
            self.history.relink(from, to);
            match &mut self.clipboard {
                Some(Copied::Clip(c)) if c.path == *from => c.path = to.clone(),
                Some(Copied::Pip(p)) if p.clip.path == *from => p.clip.path = to.clone(),
                Some(Copied::Sfx(s)) if s.path == *from => s.path = to.clone(),
                Some(Copied::Title(t)) if t.image.as_ref() == Some(from) => {
                    t.image = Some(to.clone());
                }
                _ => {}
            }
            self.media_cache.forget(from);
            self.waveforms.remove(from);
            self.beats.remove(from);
            self.media_selection.retain(|p| p != from);
        }
        if failed.is_empty() {
            self.info(t!(
                "{} dosya kütüphaneye taşındı",
                "{} file(s) moved to the library",
                moved.len()
            ));
        } else {
            self.error(t!(
                "{} dosya taşındı; taşınamayanlar: {}",
                "{} file(s) moved; couldn't move: {}",
                moved.len(),
                failed.join(", ")
            ));
        }
        self.media_tab = MediaTab::Library;
        self.seek(self.playhead);
    }

    /// Projects in the recent list that mention `path` (for warnings).
    pub(crate) fn projects_using(&self, path: &std::path::Path) -> Vec<String> {
        let needle = serde_json::to_string(path).unwrap_or_default();
        self.settings
            .recent
            .iter()
            .filter(|p| Some(*p) != self.project_path.as_ref())
            .filter(|p| {
                std::fs::read_to_string(p).is_ok_and(|s| s.contains(needle.trim_matches('"')))
            })
            .filter_map(|p| p.file_stem().map(|s| s.to_string_lossy().into_owned()))
            .collect()
    }

    pub(crate) fn selected_index(&self) -> Option<usize> {
        self.selected.and_then(|id| self.project.index_of(id))
    }

    pub(crate) fn split_at_playhead(&mut self) {
        if self.project.split_at(self.playhead) {
            if let Some((i, _)) = self.project.locate(self.playhead) {
                self.selected = Some(self.project.clips[i].id);
            }
        } else {
            self.error(l(
                "Burada bölünemez (klip kenarına çok yakın)",
                "Can't split here (too close to a clip edge)",
            ));
        }
    }

    pub(crate) fn delete_selected(&mut self) {
        if let Some(i) = self.selected_index() {
            self.project.remove(i);
            let n = self.project.clips.len();
            self.selected = (n > 0).then(|| self.project.clips[i.min(n - 1)].id);
            self.seek(self.playhead.min(self.project.duration()));
        }
    }

    /// S / the Split tool: splits the selected take (Audio tab) or the clip
    /// under the playhead.
    pub(crate) fn split_key(&mut self) {
        // With a take selected in the Audio tab, S splits the take.
        let take_first = self.inspector_tab == InspectorTab::Music;
        if !(take_first && self.split_take_at_playhead()) {
            self.split_at_playhead();
        }
    }

    /// The selected sound effect, while the Audio section is open.
    fn sfx_in_focus(&self) -> Option<usize> {
        self.selected_sfx
            .filter(|_| self.inspector_tab == InspectorTab::Music)
            .and_then(|id| self.project.sfx_index(id))
    }

    /// Delete / the Delete tool: removes what is selected in the current tab
    /// (a text, a take, a PiP) or else the selected clip.
    pub(crate) fn delete_key(&mut self) {
        if let Some(i) = self.sfx_in_focus() {
            self.project.sfx.remove(i);
            self.project.touch();
            self.selected_sfx = None;
            return;
        }
        let title = self
            .selected_title
            .filter(|_| self.inspector_tab == InspectorTab::Text)
            .and_then(|id| self.project.title_index(id));
        let take = self
            .selected_voiceover
            .filter(|_| self.inspector_tab == InspectorTab::Music)
            .and_then(|id| self.project.voiceover_index(id));
        match (title, take) {
            (Some(i), _) => {
                self.project.titles.remove(i);
                self.selected_title = None;
            }
            (None, Some(i)) => {
                self.project.voiceovers.remove(i);
                self.project.touch();
                self.selected_voiceover = None;
            }
            _ => match self
                .selected_pip
                .filter(|_| self.inspector_tab == InspectorTab::Clip)
                .and_then(|id| self.project.pip_index(id))
            {
                Some(i) => {
                    self.project.pips.remove(i);
                    self.project.touch();
                    self.selected_pip = None;
                }
                None => self.delete_selected(),
            },
        }
    }

    /// What Delete would remove (the selected text, take or PiP in its tab,
    /// else the selected clip), as something that can be copied.
    fn selection_to_copy(&self) -> Option<Copied> {
        if let Some(i) = self.sfx_in_focus() {
            return Some(Copied::Sfx(self.project.sfx[i].clone()));
        }
        if let Some(i) = self
            .selected_title
            .filter(|_| self.inspector_tab == InspectorTab::Text)
            .and_then(|id| self.project.title_index(id))
        {
            return Some(Copied::Title(self.project.titles[i].clone()));
        }
        if let Some(i) = self
            .selected_pip
            .filter(|_| self.inspector_tab == InspectorTab::Clip)
            .and_then(|id| self.project.pip_index(id))
        {
            return Some(Copied::Pip(self.project.pips[i].clone()));
        }
        if self.inspector_tab == InspectorTab::Music {
            return None; // takes aren't copied
        }
        self.selected_index()
            .map(|i| Copied::Clip(self.project.clips[i].clone()))
    }

    /// ⌘C / ⌘X: copies (and with `cut`, deletes) the selected item.
    pub(crate) fn copy_selected(&mut self, ctx: &egui::Context, cut: bool) {
        let Some(item) = self.selection_to_copy() else {
            return;
        };
        self.clipboard = Some(item);
        ctx.copy_text(CLIPBOARD_MARK.to_owned());
        if cut {
            self.delete_key();
        }
    }

    /// ⌘V: pastes the copied item. A clip goes right after the clip under the
    /// playhead; a text or PiP starts at the playhead.
    pub(crate) fn paste(&mut self, clipboard_text: &str) {
        if clipboard_text.trim() != CLIPBOARD_MARK {
            return; // something else was copied since
        }
        let Some(item) = self.clipboard.clone() else {
            return;
        };
        match item {
            Copied::Clip(c) => {
                let at = match self.project.locate(self.playhead) {
                    Some((i, _)) => i + 1,
                    None => self.project.clips.len(),
                };
                self.place_clip(at, c);
            }
            Copied::Title(t) => {
                let id = self.project.paste_title(t, self.playhead);
                self.selected_title = Some(id);
            }
            Copied::Sfx(mut s) => {
                s.start = self.playhead;
                let id = self.project.add_sfx(s);
                self.select_sfx(id);
            }
            Copied::Pip(p) => {
                let id = self.project.paste_pip(p, self.playhead);
                self.selected_pip = Some(id);
                self.seek(self.playhead);
            }
        }
    }

    /// ⌘D: a copy of the selected item right after it (a clip), or starting
    /// where it ends (a text or PiP).
    pub(crate) fn duplicate_selected(&mut self) {
        match self.selection_to_copy() {
            Some(Copied::Clip(c)) => {
                let at = self.project.index_of(c.id).map_or(0, |i| i + 1);
                self.place_clip(at, c);
            }
            Some(Copied::Title(t)) => {
                let end = t.end;
                self.selected_title = Some(self.project.paste_title(t, end));
            }
            Some(Copied::Sfx(mut s)) => {
                s.start = s.end();
                let id = self.project.add_sfx(s);
                self.select_sfx(id);
            }
            Some(Copied::Pip(p)) => {
                let end = p.start + p.clip.timeline_len();
                self.selected_pip = Some(self.project.paste_pip(p, end));
                self.seek(self.playhead);
            }
            None => {}
        }
    }

    fn place_clip(&mut self, at: usize, c: crate::project::Clip) {
        let id = self.project.insert_copy(at, c);
        self.selected = Some(id);
        self.selected_pip = None;
        if let Some(i) = self.project.index_of(id) {
            self.seek(self.project.clip_start(i) + 0.01);
        }
    }

    /// Sets the selected clip's in (`is_in`) or out point to the playhead.
    pub(crate) fn mark(&mut self, is_in: bool) {
        let Some((i, src)) = self.project.locate(self.playhead) else {
            return;
        };
        let c = &mut self.project.clips[i];
        let min = crate::project::MIN_LEN;
        if is_in {
            if c.out_s - src < min {
                return;
            }
            c.in_s = src;
        } else {
            if src - c.in_s < min {
                return;
            }
            c.out_s = src;
        }
        self.selected = Some(c.id);
        self.project.touch();
        let start = self.project.clip_start(i);
        let t = if is_in {
            start
        } else {
            start + self.project.clips[i].timeline_len() - 1e-3
        };
        self.seek(t);
    }

    pub(crate) fn start_export(&mut self) {
        self.commit_caption_edit();
        if self.project.clips.is_empty() {
            self.error(l(
                "Dışa aktarılacak klip yok",
                "There are no clips to export",
            ));
            return;
        }
        if self.project.clips.iter().any(|c| {
            c.reversed
                && !matches!(
                    self.reversing.get(&crate::media::reverse::key(c)),
                    Some(Reversing::Ready(_))
                )
        }) {
            self.error(l(
                "Ters oynatılan klip hâlâ hazırlanıyor; birkaç saniye sonra tekrar deneyin",
                "A reversed clip is still being prepared; try again in a few seconds",
            ));
            return;
        }
        if self.project.clips.iter().any(|c| c.enhance_pending()) {
            self.error(l(
                "Ses analizi henüz bitmedi; birkaç saniye sonra tekrar deneyin",
                "Audio analysis isn't finished yet; try again in a few seconds",
            ));
            return;
        }
        self.export_dialog = true;
    }

    /// Asks where to save, then starts exporting with the project's settings.
    fn run_export(&mut self, _ctx: &egui::Context) {
        let ext = self.project.export.codec.extension();
        let Some(out) = rfd::FileDialog::new()
            .set_file_name(format!("editify_export.{ext}"))
            .add_filter(ext.to_uppercase(), &[ext])
            .save_file()
        else {
            return;
        };
        if let Err(e) = self.export_to(out) {
            self.error(e);
        }
    }

    /// Whether an export is running right now.
    pub(crate) fn exporting(&self) -> bool {
        let status = self.export.as_ref().map(ExportJob::status);
        matches!(status, Some(ExportStatus::Running(_)))
    }

    /// Starts exporting to `out` with the project's settings (the same checks
    /// as the Export button). The error is ready to show.
    pub(crate) fn export_to(&mut self, out: PathBuf) -> Result<(), String> {
        if self.exporting() {
            return Err(l(
                "Bir dışa aktarma zaten sürüyor",
                "An export is already running",
            )
            .into());
        }
        let same = |p: &std::path::Path| p.canonicalize().is_ok_and(|p| self.project.uses(&p));
        if self.project.uses(&out) || same(&out) {
            return Err(l(
                "Bu dosya projede kullanılıyor; dışa aktarmak için başka bir ad seçin",
                "This file is used in the project; choose another name for the export",
            )
            .into());
        }
        self.message = None;
        self.start_export();
        if let Some((m, true)) = &self.message {
            return Err(m.clone());
        }
        self.export_dialog = false;
        self.pause();
        match ExportJob::start(&self.playable_project(), out, self.ctx.clone()) {
            Ok(job) => {
                self.export = Some(job);
                Ok(())
            }
            Err(e) => Err(t!(
                "Dışa aktarma başlatılamadı: {e}",
                "Couldn't start the export: {e}"
            )),
        }
    }

    // ---------- transport ----------

    pub(crate) fn seek(&mut self, t: f64) {
        if self.recorder.is_some() {
            self.pause(); // moving the playhead ends the take
        }
        self.playhead = t.clamp(0.0, self.project.duration());
        if self.playing {
            self.play_anchor = (Instant::now(), self.playhead);
            self.video = None;
            self.next_video = None;
            self.pending = None;
            self.stop_audio();
        } else {
            self.still_needed = true;
        }
    }

    pub(crate) fn toggle_play(&mut self) {
        if self.playing {
            self.pause();
        } else if !self.project.clips.is_empty() {
            if self.playhead >= self.project.duration() - 0.01 {
                self.playhead = 0.0;
            }
            self.playing = true;
            self.play_anchor = (Instant::now(), self.playhead);
            self.video = None;
            self.next_video = None;
            self.pending = None;
            self.stop_audio();
        }
    }

    pub(crate) fn pause(&mut self) {
        // Stopping playback ends a recording.
        if let Some(r) = self.recorder.take() {
            self.finish_take(r);
        }
        self.playing = false;
        self.stop_audio();
        self.video = None;
        self.next_video = None;
        self.pending = None;
    }

    /// Drops all preview state, e.g. before switching to another project.
    pub(crate) fn reset_playback(&mut self) {
        self.pause();
        self.trans_stills = None;
        self.selected_title = None;
        self.title_drag = None;
        self.texture = None;
        self.playhead = 0.0;
        self.still_needed = true;
        self.drag_from = None;
    }

    fn stop_audio(&mut self) {
        self.audio = None;
        self.audio_rev = None;
        if let Some((_, p)) = &self.audio_out {
            p.clear();
        }
    }

    fn show_frame(&mut self, ctx: &egui::Context, f: Frame) {
        self.shown_t = f.t;
        let mut image = self.blend_transition(f.t, f.image);
        if let Some((color, amount)) = self.project.edge_cover(f.t) {
            crate::edge_fade::cover_pixels(image.as_raw_mut(), color, amount);
        }
        match &mut self.texture {
            Some(t) => t.set(image, TextureOptions::LINEAR),
            None => self.texture = Some(ctx.load_texture("preview", image, TextureOptions::LINEAR)),
        }
    }

    /// Inside a transition, mixes the frame with the other clip's edge frame.
    fn blend_transition(&self, t: f64, image: egui::ColorImage) -> egui::ColorImage {
        let Some((i, tr, p, cut)) = self.project.transition_at(t) else {
            return image;
        };
        let Some(st) = &self.trans_stills else {
            return image;
        };
        let (a_id, b_id) = (self.project.clips[i].id, self.project.clips[i + 1].id);
        if st.key != (a_id, b_id, self.project.revision) {
            return image;
        }
        let other = if t < cut { &st.b_first } else { &st.a_last };
        let Some(other) = other.as_ref().filter(|o| o.size == image.size) else {
            return image;
        };
        let (a, b) = if t < cut {
            (&image, other)
        } else {
            (other, &image)
        };
        let [w, h] = image.size;
        let mixed = crate::media::transition::blend(tr, a.as_raw(), b.as_raw(), w, h, p as f32);
        egui::ColorImage::from_rgba_unmultiplied(image.size, &mixed)
    }

    /// Keeps the edge frames of the transition around the playhead decoded
    /// (started [`PREFETCH`] ahead while playing).
    fn update_transition_stills(&mut self, ctx: &egui::Context, idx: usize) {
        let t = self.playhead;
        let lead = if self.playing { PREFETCH } else { 0.0 };
        let mut want = None;
        if idx > 0 {
            let h = self.project.transition_half(idx - 1);
            if h > 0.0 && t < self.project.clip_start(idx) + h {
                want = Some(idx - 1);
            }
        }
        if want.is_none() {
            let h = self.project.transition_half(idx);
            if h > 0.0 && t >= self.project.clip_start(idx + 1) - h - lead {
                want = Some(idx);
            }
        }
        let Some(i) = want else {
            self.trans_stills = None;
            return;
        };
        let key = (
            self.project.clips[i].id,
            self.project.clips[i + 1].id,
            self.project.revision,
        );
        // Like scrubbing: while the mouse is held (e.g. dragging a slider),
        // restart the edge decoders at most every 40 ms.
        let busy = ctx.input(|i| i.pointer.any_down())
            && self
                .trans_stills
                .as_ref()
                .is_some_and(|s| s.started.elapsed() < STILL_THROTTLE);
        if busy && self.trans_stills.as_ref().is_some_and(|s| s.key != key) {
            ctx.request_repaint_after(STILL_THROTTLE);
        } else if self.trans_stills.as_ref().is_none_or(|s| s.key != key) {
            let a = &self.project.clips[i];
            // A frame or two before the out point, so the decoder surely has one.
            let a_src =
                (a.out_s - 1.5 * a.speed_at(a.out_s) / a.info.fps.clamp(1.0, 120.0)).max(a.in_s);
            let b_src = self.project.clips[i + 1].in_s;
            let a_stream = self.start_video(ctx, i, a_src, true).map(|v| v.stream);
            let b_stream = self.start_video(ctx, i + 1, b_src, true).map(|v| v.stream);
            self.trans_stills = Some(TransitionStills {
                key,
                started: Instant::now(),
                a_last: None,
                b_first: None,
                a_stream,
                b_stream,
            });
        }
        let Some(st) = &mut self.trans_stills else {
            return;
        };
        let mut arrived = false;
        for (stream, slot) in [
            (&mut st.a_stream, &mut st.a_last),
            (&mut st.b_stream, &mut st.b_first),
        ] {
            if let Some(s) = stream {
                match s.poll() {
                    Poll::Frame(f) => {
                        *slot = Some(f.image);
                        *stream = None;
                        arrived = true;
                    }
                    Poll::Finished => *stream = None,
                    Poll::Empty => {}
                }
            }
        }
        // Paused: redraw the current frame now that it can be blended.
        if arrived && !self.playing {
            self.still_needed = true;
        }
    }

    /// Keeps each picture-in-picture's decoder in step with the playhead:
    /// streaming while playing (started [`PREFETCH`] ahead), single frames
    /// when paused or scrubbing.
    fn update_pips(&mut self, ctx: &egui::Context) {
        let (w, h, _) = crate::media::export::output_format(&self.project);
        let size = crate::media::decoder::preview_size(w, h);
        let t = self.playhead;
        let rev = self.project.revision;
        let busy = ctx.input(|i| i.pointer.any_down());
        let mut keep = Vec::new();
        for pip in &self.project.pips {
            let id = pip.id();
            let soon = self.playing && pip.start > t && pip.start - t <= PREFETCH;
            if !(pip.visible_at(t) || soon) {
                continue;
            }
            keep.push(id);
            let fps = pip.clip.info.fps.min(30.0);
            let player = self.pip_players.entry(id).or_insert_with(|| PipPlayer {
                stream: None,
                revision: u64::MAX,
                single: false,
                started: Instant::now(),
                pending: None,
                shown_t: f64::NEG_INFINITY,
                still_for: f64::NAN,
                texture: None,
            });
            let src = pip.source_at(t.max(pip.start));
            if self.playing {
                let lagging = player.started.elapsed().as_secs_f64() > MAX_LAG
                    && pip.visible_at(t)
                    && t - player.shown_t > MAX_LAG;
                if player.stream.is_none() || player.revision != rev || player.single || lagging {
                    player.stream =
                        VideoStream::start_pip(pip, src, rev, false, size, ctx.clone()).ok();
                    player.revision = rev;
                    player.single = false;
                    player.started = Instant::now();
                    player.pending = None;
                }
                loop {
                    let next = match player.pending.take() {
                        Some(f) => Poll::Frame(f),
                        None => match &player.stream {
                            Some(s) => s.poll(),
                            None => Poll::Empty,
                        },
                    };
                    match next {
                        Poll::Frame(f) if f.t <= t + 0.5 / fps => {
                            player.shown_t = f.t;
                            set_texture(ctx, &mut player.texture, id, f.image);
                        }
                        Poll::Frame(f) => {
                            player.pending = Some(f);
                            break;
                        }
                        _ => break,
                    }
                }
            } else {
                // A new still when the playhead or the edit changed (throttled while dragging).
                let stale = player.still_for != t || player.revision != rev || !player.single;
                if stale && !(busy && player.started.elapsed() < STILL_THROTTLE) {
                    player.stream =
                        VideoStream::start_pip(pip, src, rev, true, size, ctx.clone()).ok();
                    player.revision = rev;
                    player.single = true;
                    player.still_for = t;
                    player.started = Instant::now();
                    player.pending = None;
                } else if stale {
                    ctx.request_repaint_after(STILL_THROTTLE);
                }
                if let Some(s) = &player.stream
                    && let Poll::Frame(f) = s.poll()
                {
                    player.shown_t = f.t;
                    set_texture(ctx, &mut player.texture, id, f.image);
                }
            }
        }
        self.pip_players.retain(|id, _| keep.contains(id));
    }

    /// Keeps a texture for every title on screen (and the selected one).
    fn update_titles(&mut self, ctx: &egui::Context) {
        use std::hash::{Hash, Hasher};
        let (w, h, _) = crate::media::export::output_format(&self.project);
        let t = self.playhead;
        let mut keep = Vec::new();
        for title in &self.project.titles {
            if !(title.visible_at(t) || self.selected_title == Some(title.id)) {
                continue;
            }
            keep.push(title.id);
            let mut hasher = std::collections::hash_map::DefaultHasher::new();
            (
                &title.text,
                title.size.to_bits(),
                title.color,
                title.outline,
                title.boxed,
                title.box_color,
                w,
                h,
                (
                    &title.image,
                    title.sticker,
                    title.turn.to_bits(),
                    title.flip,
                ),
                title.opacity.to_bits(),
                (
                    title.font,
                    title.align,
                    title.uppercase,
                    title.shadow,
                    title.highlight,
                ),
            )
                .hash(&mut hasher);
            // A text appearing bit by bit: as much of it as shows now.
            let letters = title
                .visible_at(self.playhead)
                .then(|| title.letters_at(self.playhead))
                .flatten();
            letters.hash(&mut hasher);
            let key = hasher.finish();
            if self
                .title_textures
                .get(&title.id)
                .is_some_and(|tt| tt.key == key)
            {
                continue;
            }
            let band = title.render_part(w, h, letters);
            let size = [band.width as usize, band.height as usize];
            let image = egui::ColorImage::from_rgba_unmultiplied(size, &band.rgba);
            let texture =
                ctx.load_texture(format!("title{}", title.id), image, TextureOptions::LINEAR);
            self.title_textures.insert(
                title.id,
                TitleTexture {
                    key,
                    texture,
                    size: egui::vec2(band.width as f32, band.height as f32),
                },
            );
        }
        self.title_textures.retain(|id, _| keep.contains(id));
    }

    /// The playback clock. With an audio device it is the sound actually
    /// heard (so picture follows sound); otherwise wall-clock time.
    fn clock(&self) -> f64 {
        match &self.audio {
            Some(a) => a.position(),
            None => self.play_anchor.1 + self.play_anchor.0.elapsed().as_secs_f64(),
        }
    }

    /// Advances the playhead and keeps decoder/audio streams in sync with it.
    fn tick(&mut self, ctx: &egui::Context) {
        let dur = self.project.duration();
        let rev = self.project.revision;
        if self.playing {
            // (Re)start the timeline audio on play, after a seek or an edit.
            if self.audio_rev != Some(rev) {
                self.start_audio();
            }
            self.playhead = self.clock();
            if self.playhead >= dur - 1e-3 {
                self.playhead = dur;
                self.pause();
            }
            ctx.request_repaint();
        }
        self.playhead = self.playhead.clamp(0.0, dur);

        let Some((idx, src)) = self.project.locate(self.playhead.min(dur - 1e-3)) else {
            self.video = None;
            self.next_video = None;
            self.pending = None;
            self.stop_audio();
            if self.project.clips.is_empty() {
                self.texture = None;
            }
            return;
        };
        let (clip_id, fps) = {
            let c = &self.project.clips[idx];
            (c.id, c.info.fps.min(30.0))
        };
        self.update_transition_stills(ctx, idx);
        let matches = |v: &ActiveVideo| v.stream.clip_id == clip_id && v.stream.revision == rev;
        let stale = self.video.as_ref().is_none_or(|v| !matches(v));

        if self.playing {
            // Crossing into the next clip: use the decoder started ahead of time.
            if stale && self.next_video.as_ref().is_some_and(&matches) {
                self.video = self.next_video.take();
                self.pending = None;
            }
            let stale = self.video.as_ref().is_none_or(|v| !matches(v));
            let lagging = self.video.as_ref().is_some_and(|v| {
                v.started.elapsed().as_secs_f64() > MAX_LAG
                    && self.playhead - self.shown_t > MAX_LAG
            });
            if stale || lagging || self.video.as_ref().is_some_and(|v| v.single) {
                self.pending = None;
                self.video = self.start_video(ctx, idx, src, false);
            }
            self.prefetch_next(ctx, idx);
            loop {
                let next = match self.pending.take() {
                    Some(f) => Poll::Frame(f),
                    None => match &self.video {
                        Some(v) => v.stream.poll(),
                        None => Poll::Empty,
                    },
                };
                match next {
                    Poll::Frame(f) if f.t <= self.playhead + 0.5 / fps => self.show_frame(ctx, f),
                    Poll::Frame(f) => {
                        self.pending = Some(f);
                        break;
                    }
                    Poll::Empty | Poll::Finished => break,
                }
            }
        } else {
            // While scrubbing or dragging, start at most one decode every 40 ms;
            // the final position is always shown once the mouse is released.
            let busy =
                ctx.input(|i| i.pointer.any_down()) && self.last_still.elapsed() < STILL_THROTTLE;
            if (self.still_needed || stale) && !busy {
                self.still_needed = false;
                self.last_still = Instant::now();
                self.pending = None;
                self.video = self.start_video(ctx, idx, src, true);
            } else if self.still_needed || stale {
                ctx.request_repaint_after(STILL_THROTTLE);
            }
            if let Some(v) = &self.video
                && let Poll::Frame(f) = v.stream.poll()
            {
                self.show_frame(ctx, f);
            }
        }
    }

    /// Starts decoding the next clip [`PREFETCH`] seconds before the cut, so its
    /// first frames are already waiting when playback gets there.
    fn prefetch_next(&mut self, ctx: &egui::Context, idx: usize) {
        if idx + 1 >= self.project.clips.len() {
            return;
        }
        let end = self.project.clip_start(idx) + self.project.clips[idx].timeline_len();
        if end - self.playhead > PREFETCH {
            return;
        }
        let next = &self.project.clips[idx + 1];
        let ready = self.next_video.as_ref().is_some_and(|v| {
            v.stream.clip_id == next.id && v.stream.revision == self.project.revision
        });
        if !ready {
            let in_s = next.in_s;
            self.next_video = self.start_video(ctx, idx + 1, in_s, false);
        }
    }

    fn start_video(
        &mut self,
        ctx: &egui::Context,
        idx: usize,
        src: f64,
        single: bool,
    ) -> Option<ActiveVideo> {
        let clip = &self.playable_clip(idx);
        let start = self.project.clip_start(idx);
        let (width, height, _) = crate::media::export::output_format(&self.project);
        let look = crate::media::decoder::Look {
            width,
            height,
            format: self.project.format,
            fill: self.project.fill,
        };
        match VideoStream::start(
            clip,
            start,
            src,
            self.project.revision,
            single,
            look,
            ctx.clone(),
        ) {
            Ok(stream) => Some(ActiveVideo {
                stream,
                single,
                started: Instant::now(),
            }),
            Err(e) => {
                self.error(t!("Önizleme hatası: {e}", "Preview error: {e}"));
                None
            }
        }
    }

    /// Starts the continuous timeline audio at the playhead.
    fn start_audio(&mut self) {
        self.stop_audio();
        self.audio_rev = Some(self.project.revision);
        let Some((_, player)) = &self.audio_out else {
            return; // no audio device: the wall clock drives playback
        };
        match AudioStream::start(&self.playable_project(), self.playhead, player.clone()) {
            Ok(a) => self.audio = Some(a),
            Err(e) => self.message = Some((t!("Ses hatası: {e}", "Audio error: {e}"), true)),
        }
        // The wall clock is the fallback if audio can't start.
        self.play_anchor = (Instant::now(), self.playhead);
    }

    // ---------- audio enhancement ----------

    // ---------- reverse ----------

    /// Clip `idx` as it plays: from its reversed copy when it's set to play
    /// backwards and the copy is ready.
    pub(crate) fn playable_clip(&self, idx: usize) -> crate::project::Clip {
        let c = &self.project.clips[idx];
        if c.reversed
            && let Some(Reversing::Ready(copy)) = self.reversing.get(&crate::media::reverse::key(c))
        {
            return crate::media::reverse::playable(c, copy);
        }
        c.clone()
    }

    /// The project as it plays (reversed clips from their copies).
    pub(crate) fn playable_project(&self) -> Project {
        let mut p = self.project.clone();
        for i in 0..p.clips.len() {
            p.clips[i] = self.playable_clip(i);
        }
        p
    }

    /// Starts making reversed copies that are needed; collects finished ones.
    fn update_reverse(&mut self, ctx: &egui::Context) {
        let mut ready = false;
        while let Ok((key, progress, done)) = self.rev_rx.try_recv() {
            match (progress, done) {
                (Some(p), _) => {
                    self.reversing.insert(key, Reversing::Making(p));
                }
                (_, Some(Ok(path))) => {
                    self.reversing.insert(key, Reversing::Ready(path));
                    ready = true;
                }
                (_, Some(Err(e))) => {
                    self.error(t!("Ters çevirme: {e}", "Reversing: {e}"));
                    self.reversing.insert(key, Reversing::Failed(e));
                }
                _ => {}
            }
        }
        if ready {
            self.project.touch(); // play from the copy now
        }
        for c in self.project.clips.iter().filter(|c| c.reversed) {
            let key = crate::media::reverse::key(c);
            if self.reversing.contains_key(&key) {
                continue;
            }
            self.reversing.insert(key.clone(), Reversing::Making(0.0));
            let (clip, tx, ctx) = (c.clone(), self.rev_tx.clone(), ctx.clone());
            std::thread::spawn(move || {
                let cancel = std::sync::atomic::AtomicBool::new(false);
                let r = crate::media::reverse::make(
                    &clip,
                    |f| {
                        let _ = tx.send((key.clone(), Some(f), None));
                        ctx.request_repaint();
                    },
                    &cancel,
                )
                .map_err(|e| format!("{e:#}"));
                let _ = tx.send((key, None, Some(r)));
                ctx.request_repaint();
            });
        }
    }

    // ---------- freeze frame ----------

    /// Holds the frame at the playhead: the clip is split there and a still
    /// of that frame (looking exactly like the clip) is put in between.
    pub(crate) fn freeze_frame(&mut self) {
        let Some((idx, src)) = self.project.locate(self.playhead) else {
            return;
        };
        let c = self.project.clips[idx].clone();
        // A reversed clip shows the original from its out point backwards.
        let at = if c.reversed {
            c.in_s + c.out_s - src
        } else {
            src
        };
        let path = match crate::media::reverse::extract_frame(&c, at) {
            Ok(p) => p,
            Err(e) => {
                self.error(format!("{e:#}"));
                return;
            }
        };
        let info = match probe(&path) {
            Ok(i) => i,
            Err(e) => {
                self.error(format!("{e:#}"));
                return;
            }
        };
        let start = self.project.clip_start(idx);
        let pos = if self.project.split_at(self.playhead) {
            idx + 1
        } else if self.playhead - start < crate::project::MIN_LEN {
            idx
        } else {
            idx + 1
        };
        self.project.insert(pos, path, info);
        let f = &mut self.project.clips[pos];
        f.out_s = f.in_s + FREEZE_LEN;
        // The still looks like the clip it came from.
        f.rotation = c.rotation;
        f.framing = c.framing;
        f.grade = c.grade;
        // (Effects show as they were at that moment and go on from there.)
        f.effects = crate::media::effects::split(&mut c.effects.clone(), c.tau_at(src));
        f.key = c.key.clone();
        self.selected = Some(f.id);
        self.selected_pip = None;
        self.project.touch();
        self.info(t!(
            "Kare donduruldu ({} sn)",
            "Frame frozen ({} s)",
            crate::util::num(FREEZE_LEN)
        ));
        self.seek(self.project.clip_start(pos) + 0.01);
    }

    // ---------- voiceover ----------

    /// Starts recording a voiceover at the playhead while the timeline plays.
    pub(crate) fn start_recording(&mut self) {
        if self.recorder.is_some() || self.project.clips.is_empty() {
            return;
        }
        if self.playing {
            self.pause();
        }
        if self.playhead >= self.project.duration() - 0.1 {
            self.error(l(
                "Playhead videonun sonunda; kayda başlamak için playhead'i geriye taşıyın",
                "The playhead is at the end; move it back to record",
            ));
            return;
        }
        let path = crate::media::recorder::new_take_path();
        match crate::media::recorder::Recorder::start(
            self.settings.microphone.as_deref(),
            path,
            self.playhead,
        ) {
            Ok(r) => {
                self.recorder = Some(r);
                // Without headphones the speakers would be recorded too.
                if self.settings.mute_while_recording
                    && let Some((_, p)) = &self.audio_out
                {
                    p.set_volume(0.0);
                }
                self.toggle_play();
                self.inspector_tab = InspectorTab::Music;
            }
            Err(e) => self.error(format!("{e:#}")),
        }
    }

    /// Writes the take and places it on the timeline.
    fn finish_take(&mut self, r: crate::media::recorder::Recorder) {
        if let Some((_, p)) = &self.audio_out {
            p.set_volume(1.0);
        }
        let t_start = r.t_start;
        match r.stop() {
            Ok(take) if take.duration >= 0.2 => {
                self.project.add_media(std::slice::from_ref(&take.path));
                let id = self.project.add_voiceover(crate::voiceover::Voiceover {
                    path: take.path,
                    start: t_start,
                    duration: take.duration,
                    file_len: take.duration,
                    ..Default::default()
                });
                self.selected_voiceover = Some(id);
                self.info(t!(
                    "Seslendirme eklendi ({:.1} sn)",
                    "Voiceover added ({:.1} s)",
                    take.duration
                ));
            }
            Ok(take) => {
                let _ = std::fs::remove_file(&take.path);
            }
            Err(e) => self.error(format!("{e:#}")),
        }
    }

    /// Analyses takes for the enhancement chain in the background.
    fn update_voiceovers(&mut self, ctx: &egui::Context) {
        let mut changed = false;
        while let Ok((path, result)) = self.vo_rx.try_recv() {
            self.vo_pending.remove(&path);
            match result {
                Ok(a) => {
                    for v in self
                        .project
                        .voiceovers
                        .iter_mut()
                        .filter(|v| v.path == path)
                    {
                        v.analysis = Some(a.clone());
                        changed = true;
                    }
                }
                Err(e) => self.error(t!("Seslendirme analizi: {e}", "Voiceover analysis: {e}")),
            }
        }
        if changed {
            self.project.touch();
        }
        for v in &self.project.voiceovers {
            if v.enhance && v.analysis.is_none() && !self.vo_pending.contains(&v.path) {
                self.vo_pending.insert(v.path.clone());
                let (path, tx, ctx) = (v.path.clone(), self.vo_tx.clone(), ctx.clone());
                std::thread::spawn(move || {
                    let r = enhance::analyze(&path, None).map_err(|e| e.to_string());
                    let _ = tx.send((path, r));
                    ctx.request_repaint();
                });
            }
        }
        if self.recorder.is_some() {
            ctx.request_repaint();
        }
    }

    fn update_enhance(&mut self, ctx: &egui::Context) {
        let mut changed = false;
        while let Ok((id, path, range, result)) = self.analysis_rx.try_recv() {
            // The path check drops results from a project that has since been replaced.
            let Some(i) = self.project.index_of(id) else {
                continue;
            };
            if self.project.clips[i].path != path {
                continue;
            }
            let c = &mut self.project.clips[i];
            c.enhance_state = match result {
                Ok(analysis) => EnhanceState::Ready { range, analysis },
                Err(error) => EnhanceState::Failed { range, error },
            };
            // Only matters for playback/export if it applies to the current trim.
            changed |= c.enhance_ready().is_some();
        }
        if changed {
            self.project.touch();
        }

        for c in self.project.clips.iter_mut().filter(|c| c.needs_analysis()) {
            let range = c.range();
            c.enhance_state = EnhanceState::Analyzing { range };
            let (id, path, tx, ctx) = (c.id, c.path.clone(), self.analysis_tx.clone(), ctx.clone());
            std::thread::spawn(move || {
                let r = enhance::analyze(&path, Some((range.0, range.1 - range.0)))
                    .map_err(|e| e.to_string());
                let _ = tx.send((id, path, range, r));
                ctx.request_repaint();
            });
        }
    }

    // ---------- waveforms ----------

    /// Starts computing a file's waveform in the background (once per file).
    pub(crate) fn request_waveform(&mut self, ctx: &egui::Context, path: PathBuf) {
        if self.waveforms.contains_key(&path) {
            return;
        }
        self.waveforms.insert(path.clone(), Waveform::Loading);
        let (tx, ctx) = (self.wave_tx.clone(), ctx.clone());
        std::thread::spawn(move || {
            let peaks = crate::media::waveform::peaks(&path).ok().map(Arc::new);
            let _ = tx.send((path, peaks));
            ctx.request_repaint();
        });
    }

    /// Finds the music's beats in the background (once per file).
    fn update_beats(&mut self, ctx: &egui::Context) {
        while let Ok((path, found)) = self.beat_rx.try_recv() {
            let b = found.map_or(Beats::Failed, |b| Beats::Ready(Arc::new(b)));
            self.beats.insert(path, b);
        }
        let Some(m) = &self.project.music else {
            return;
        };
        if self.beats.contains_key(&m.path) || !m.path.is_file() {
            return;
        }
        let path = m.path.clone();
        self.beats.insert(path.clone(), Beats::Loading);
        let (tx, ctx) = (self.beat_tx.clone(), ctx.clone());
        std::thread::spawn(move || {
            let found = crate::media::beats::detect(&path).ok();
            let _ = tx.send((path, found));
            ctx.request_repaint();
        });
    }

    /// The music's beats in timeline seconds; empty until they're found.
    pub(crate) fn timeline_beats(&self) -> Vec<f64> {
        let Some(m) = &self.project.music else {
            return Vec::new();
        };
        match self.beats.get(&m.path) {
            Some(Beats::Ready(b)) => {
                crate::media::beats::on_timeline(m, b, self.project.duration())
            }
            _ => Vec::new(),
        }
    }

    fn update_waveforms(&mut self) {
        while let Ok((path, peaks)) = self.wave_rx.try_recv() {
            let w = peaks.map_or(Waveform::Failed, Waveform::Ready);
            self.waveforms.insert(path, w);
        }
    }

    // ---------- input ----------

    fn handle_input(&mut self, ctx: &egui::Context) {
        let dropped: Vec<PathBuf> = ctx.input(|i| {
            i.raw
                .dropped_files
                .iter()
                .map(|f| f.path().to_path_buf())
                .filter(|p| p.exists())
                .collect()
        });
        // Dropped subtitle files go onto the timeline; the rest is media.
        let (subs, dropped): (Vec<PathBuf>, Vec<PathBuf>) = dropped
            .into_iter()
            .partition(|p| crate::subtitles::is_subtitle_file(p));
        if let Some(path) = subs.first() {
            self.import_subtitle_file(path);
        }
        if !dropped.is_empty() {
            self.import_media(dropped);
        }

        // Cmd+Q / Ctrl+Q asks first with unsaved changes or a running export.
        if ctx.input(|i| i.modifiers.command && i.key_pressed(Key::Q)) && self.confirm.is_none() {
            self.request(PendingAction::Quit);
        }
        if ctx.egui_wants_keyboard_input()
            || self.export.is_some()
            || self.export_dialog
            || self.file_confirm.is_some()
            || self.projects_open
            || self.relink.is_some()
            || self.confirm.is_some()
            || self.recovery_offer.is_some()
        {
            return;
        }

        // Cmd shortcuts (Ctrl on other platforms).
        let (cmd, shift) = ctx.input(|i| (i.modifiers.command, i.modifiers.shift));
        if cmd {
            let (z, y, s, o, n) = ctx.input(|i| {
                (
                    i.key_pressed(Key::Z),
                    i.key_pressed(Key::Y),
                    i.key_pressed(Key::S),
                    i.key_pressed(Key::O),
                    i.key_pressed(Key::N),
                )
            });
            if (z && shift) || y {
                self.redo();
            } else if z {
                self.undo();
            }
            if s {
                if shift {
                    self.save_as();
                } else {
                    self.save();
                }
            }
            if o {
                self.request_open();
            }
            if n {
                self.request(PendingAction::New);
            }
            let (copy, cut, paste, d) = ctx.input(|i| {
                let mut copy = false;
                let mut cut = false;
                let mut paste = None;
                for e in &i.events {
                    match e {
                        egui::Event::Copy => copy = true,
                        egui::Event::Cut => cut = true,
                        egui::Event::Paste(text) => paste = Some(text.clone()),
                        _ => {}
                    }
                }
                (copy, cut, paste, i.key_pressed(Key::D))
            });
            if copy || cut {
                self.copy_selected(ctx, cut);
            }
            if let Some(text) = paste {
                self.paste(&text);
            }
            if d {
                self.duplicate_selected();
            }
            // Plain shortcuts below must not fire with Cmd held (Cmd+S is not split).
            return;
        }

        let (space, s, del, key_i, key_o, left, right, home) = ctx.input(|i| {
            (
                i.key_pressed(Key::Space),
                i.key_pressed(Key::S),
                i.key_pressed(Key::Delete) || i.key_pressed(Key::Backspace),
                i.key_pressed(Key::I),
                i.key_pressed(Key::O),
                i.key_pressed(Key::ArrowLeft),
                i.key_pressed(Key::ArrowRight),
                i.key_pressed(Key::Home),
            )
        });
        let (key_r, esc) = ctx.input(|i| (i.key_pressed(Key::R), i.key_pressed(Key::Escape)));
        if self.recorder.is_some() && (space || key_r || esc) {
            self.pause();
            return;
        }
        if key_r {
            self.start_recording();
        }
        if space {
            self.toggle_play();
        }
        if s {
            self.split_key();
        }
        if del {
            self.delete_key();
        }
        if key_i {
            self.mark(true);
        }
        if key_o {
            self.mark(false);
        }
        if home {
            self.seek(0.0);
        }
        let (j, k_down, k, key_l, m, prev_m, next_m) = ctx.input(|i| {
            (
                i.key_pressed(Key::J),
                i.key_down(Key::K),
                i.key_pressed(Key::K),
                i.key_pressed(Key::L),
                i.key_pressed(Key::M),
                i.key_pressed(Key::OpenBracket),
                i.key_pressed(Key::CloseBracket),
            )
        });
        // J / K / L: K pauses; L plays; J jumps back 5 s (playing on if it
        // was). With K held, J / L step one frame back / forward.
        if k {
            self.pause();
        }
        if k_down && (j || key_l) {
            self.pause();
            let frame = 1.0 / 30.0;
            self.seek(self.playhead + if key_l { frame } else { -frame });
        } else {
            if j {
                self.seek(self.playhead - JUMP_BACK);
            }
            if key_l && !self.playing {
                self.toggle_play();
            }
        }
        if m {
            self.project.toggle_marker(self.playhead, MARKER_NEAR);
        }
        if let Some(t) = (prev_m || next_m)
            .then(|| self.project.marker_from(self.playhead, next_m))
            .flatten()
        {
            self.seek(t);
        }
        let step = if shift { 1.0 } else { 1.0 / 30.0 };
        if left {
            self.seek(self.playhead - step);
        }
        if right {
            self.seek(self.playhead + step);
        }
    }

    /// Resolution, quality, frame rate and presets, with the expected result.
    fn export_settings_modal(&mut self, ctx: &egui::Context) {
        use crate::media::export_settings::{
            Codec, FrameRate, Preset, Quality, Resolution, human_size,
        };
        if !self.export_dialog {
            return;
        }
        let mut go = false;
        let mut close = false;
        let own = crate::media::export::output_format(&self.project);
        let duration = self.project.duration();
        let s = &mut self.project.export;
        let resp = egui::Modal::new(egui::Id::unique("export_settings")).show(ctx, |ui| {
            ui.set_width(400.0);
            ui.heading(l("Dışa aktarma ayarları", "Export settings"));
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                for p in Preset::ALL {
                    if ui
                        .selectable_label(s.preset() == Some(p), p.label())
                        .on_hover_text(p.hint())
                        .clicked()
                    {
                        *s = p.settings();
                    }
                }
            });
            ui.add_space(8.0);
            egui::Grid::new("export_settings_grid")
                .num_columns(2)
                .spacing([12.0, 8.0])
                .show(ui, |ui| {
                    ui.label(l("Çözünürlük", "Resolution"));
                    ui.horizontal(|ui| {
                        for r in Resolution::ALL {
                            ui.selectable_value(&mut s.resolution, r, r.label());
                        }
                    });
                    ui.end_row();
                    ui.label(l("Kalite", "Quality"));
                    ui.horizontal(|ui| {
                        for q in Quality::ALL {
                            ui.selectable_value(&mut s.quality, q, q.label());
                        }
                    });
                    ui.end_row();
                    ui.label(l("Kare hızı", "Frame rate"));
                    ui.horizontal(|ui| {
                        for f in FrameRate::ALL {
                            ui.selectable_value(&mut s.frame_rate, f, f.label());
                        }
                    });
                    ui.end_row();
                    ui.label(l("Biçim", "Format"));
                    ui.horizontal(|ui| {
                        let hevc = crate::media::encoder::hevc_known();
                        for c in Codec::ALL {
                            let ok = c != Codec::Hevc || hevc == Some(true);
                            let hint = match (c, hevc) {
                                (Codec::Hevc, None) => {
                                    l("Kodlayıcı denetleniyor…", "Checking the encoder…")
                                }
                                (Codec::Hevc, Some(false)) => l(
                                    "Bu sistemde HEVC kodlayıcı yok",
                                    "No HEVC encoder on this system",
                                ),
                                _ => c.hint(),
                            };
                            ui.add_enabled_ui(ok, |ui| {
                                ui.selectable_value(&mut s.codec, c, c.label())
                                    .on_hover_text(hint)
                                    .on_disabled_hover_text(hint);
                            });
                        }
                    });
                    ui.end_row();
                });
            ui.add_space(10.0);
            let (w, h, fps) = s.apply(own);
            let size = human_size(s.estimated_bytes((w, h, fps), duration));
            ui.label(
                egui::RichText::new(t!(
                    "{w}×{h} · {} fps · {} · en fazla ~{size}",
                    "{w}×{h} · {} fps · {} · up to ~{size}",
                    crate::util::num((fps * 100.0).round() / 100.0),
                    crate::util::fmt_time(duration)
                ))
                .bold(),
            );
            if s.upscales(own) {
                ui.label(
                    egui::RichText::new(l(
                        "Proje bu boyuttan küçük; görüntü büyütülür, daha net olmaz.",
                        "The project is smaller than this; the picture is enlarged, not sharper.",
                    ))
                    .small()
                    .color(ui.visuals().weak_text_color()),
                );
            }
            ui.add_space(10.0);
            ui.horizontal(|ui| {
                if ui.button(l("Dışa aktar…", "Export…")).clicked() {
                    go = true;
                }
                if ui.button(l("İptal", "Cancel")).clicked() {
                    close = true;
                }
            });
        });
        if resp.should_close() {
            close = true;
        }
        if go || close {
            self.export_dialog = false;
        }
        if go {
            self.run_export(ctx);
        }
    }

    fn export_modal(&mut self, ctx: &egui::Context) {
        let Some(job) = &self.export else { return };
        let status = job.status();
        let mut close = false;
        let mut cancel = false;
        egui::Modal::new(egui::Id::unique("export_modal")).show(ctx, |ui| {
            ui.set_width(380.0);
            match &status {
                ExportStatus::Running(p) => {
                    ui.heading(l("Dışa aktarılıyor…", "Exporting…"));
                    ui.add_space(8.0);
                    ui.add(egui::ProgressBar::new(*p).show_percentage());
                    ui.add_space(8.0);
                    if ui.button(l("İptal", "Cancel")).clicked() {
                        cancel = true;
                    }
                }
                ExportStatus::Done(path) => {
                    ui.heading(l("Tamamlandı", "Done"));
                    ui.label(path.display().to_string());
                    ui.add_space(8.0);
                    ui.horizontal(|ui| {
                        if ui
                            .button(if cfg!(windows) {
                                l("Klasörde göster", "Show in folder")
                            } else {
                                l("Finder'da göster", "Show in Finder")
                            })
                            .clicked()
                        {
                            crate::util::reveal_in_file_manager(path);
                        }
                        if ui.button(l("Kapat", "Close")).clicked() {
                            close = true;
                        }
                    });
                }
                ExportStatus::Failed(e) => {
                    ui.heading(l("Dışa aktarma başarısız", "Export failed"));
                    egui::ScrollArea::vertical()
                        .max_height(200.0)
                        .show(ui, |ui| {
                            ui.monospace(e);
                        });
                    if ui.button(l("Kapat", "Close")).clicked() {
                        close = true;
                    }
                }
                ExportStatus::Cancelled => close = true,
            }
        });
        if cancel {
            job.cancel();
            close = true;
            self.info(l("Dışa aktarma iptal edildi", "Export cancelled"));
        }
        if close {
            self.export = None;
        }
    }
}

impl eframe::App for EditorApp {
    fn on_exit(&mut self) {
        // Stops a running export and removes its unfinished file.
        self.export = None;
        self.mcp = None;
        crate::mcp::clear_discovery();
        self.shutdown_captions();
        self.autosave_on_exit();
    }

    /// Runs before every frame, and also while the window is hidden or
    /// covered (then without a frame): background results and AI control
    /// keep working when Editify isn't in front.
    fn logic(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        let ai_edit = self.drain_mcp();
        self.update_enhance(ctx);
        self.update_voiceovers(ctx);
        self.update_reverse(ctx);
        self.update_captions(ctx);
        self.update_autocut();
        self.update_waveforms();
        self.update_beats(ctx);
        self.media_cache.update(ctx);
        self.update_loaded();
        self.update_update_check();
        self.update_sync();
        if ai_edit {
            // Its own undo step, even if the user edits in the same frame
            // (or the window is hidden and no frame runs).
            self.commit_history_now();
        }
    }

    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        self.window_housekeeping(&ctx);
        self.handle_input(&ctx);
        self.tick(&ctx);
        self.update_caption_overlay(&ctx);
        self.update_titles(&ctx);
        self.update_pips(&ctx);

        self.sync_section();
        self.top_bar(ui);
        self.timeline(ui);
        self.rail(ui);
        self.section_panel(ui);
        self.inspector(ui);
        self.preview(ui);
        self.projects_modal(&ctx);
        self.relink_modal(&ctx);
        self.file_confirm_modal(&ctx);
        self.audio_choice_modal(&ctx);
        self.export_settings_modal(&ctx);
        self.export_modal(&ctx);
        self.confirm_modal(&ctx);
        self.recovery_modal(&ctx);
        self.mcp_modal(&ctx);
        self.commit_history(&ctx);
        self.autosave_tick(&ctx);
    }
}
