//! Editor-side subtitle work: running transcription in the background,
//! keeping the preview's caption overlay up to date, and saving .srt files.

use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use crossbeam_channel::{Receiver, Sender, unbounded};
use eframe::egui::{self, ColorImage, TextureHandle, TextureOptions};

use crate::app::EditorApp;
use crate::i18n::l;
use crate::media::export::output_format;
use crate::subtitles::render::{band_geometry, render};
use crate::subtitles::transcribe::{Transcriber, transcribe};
use crate::subtitles::{Caption, CaptionJob, Language, model, segment, to_srt};

pub enum CaptionEvent {
    Download(u64, u64),
    Progress(u64, f32),
    Done(u64, PathBuf, Result<Vec<Caption>, String>),
    /// The whole batch ended; an error here applies to every remaining clip.
    Finished(Option<String>),
}

pub struct CaptionRun {
    pub cancel: Arc<AtomicBool>,
    /// Model download progress `(done, total)` while it is being fetched.
    pub download: Option<(u64, u64)>,
    rx: Receiver<CaptionEvent>,
    handle: Option<std::thread::JoinHandle<()>>,
}

/// The caption overlay shown on top of the preview.
pub struct CaptionOverlay {
    key: String,
    pub texture: TextureHandle,
    /// Band position and height as fractions of the video height.
    pub top: f32,
    pub height: f32,
}

struct Job {
    id: u64,
    path: PathBuf,
    range: (f64, f64),
    /// Keep hesitation words (for auto-cut).
    verbatim: bool,
}

fn run_batch(
    jobs: Vec<Job>,
    language: Language,
    tx: Sender<CaptionEvent>,
    cancel: Arc<AtomicBool>,
    ctx: egui::Context,
) {
    let send = |e: CaptionEvent| {
        let _ = tx.send(e);
        ctx.request_repaint();
    };
    if !model::is_installed() {
        let tx2 = tx.clone();
        let ctx2 = ctx.clone();
        let mut last = 0u64;
        let r = model::download(
            |done, total| {
                // Report about every 2 MB to keep the UI responsive without flooding it.
                if done - last > 2 << 20 || done == total {
                    last = done;
                    let _ = tx2.send(CaptionEvent::Download(done, total));
                    ctx2.request_repaint();
                }
            },
            &cancel,
        );
        if let Err(e) = r {
            send(CaptionEvent::Finished(Some(format!("{e:#}"))));
            return;
        }
    }
    let transcriber = match Transcriber::load(&model::path()) {
        Ok(t) => t,
        Err(e) => {
            send(CaptionEvent::Finished(Some(format!("{e:#}"))));
            return;
        }
    };
    for job in jobs {
        if cancel.load(Ordering::Relaxed) {
            break;
        }
        let (tx3, ctx3, id) = (tx.clone(), ctx.clone(), job.id);
        let result = transcribe(
            &transcriber,
            &job.path,
            job.range,
            language,
            job.verbatim,
            move |p| {
                let _ = tx3.send(CaptionEvent::Progress(id, p));
                ctx3.request_repaint();
            },
            cancel.clone(),
        )
        .map(|words| segment::group(&words))
        .map_err(|e| format!("{e:#}"));
        send(CaptionEvent::Done(job.id, job.path, result));
    }
    // Free the model (and its GPU resources) before reporting the end.
    drop(transcriber);
    let cancelled = cancel.load(Ordering::Relaxed);
    send(CaptionEvent::Finished(
        cancelled.then(|| l("İptal edildi", "Cancelled").to_string()),
    ));
}

/// Job ids with this bit set belong to voiceover takes, not clips.
const VOICEOVER_JOB: u64 = 1 << 62;

impl EditorApp {
    /// Transcribes a voiceover take into subtitles (in the take's own time).
    pub(crate) fn transcribe_voiceover(&mut self, id: u64) {
        if self.caption_run.is_some() || self.autocut.is_some() {
            self.error(l(
                "Önce süren işin bitmesini bekleyin",
                "Wait for the running job to finish first",
            ));
            return;
        }
        let Some(v) = self.project.voiceovers.iter_mut().find(|v| v.id == id) else {
            return;
        };
        v.caption_job = CaptionJob::Transcribing { progress: 0.0 };
        let jobs = vec![Job {
            id: VOICEOVER_JOB | id,
            path: v.path.clone(),
            range: (v.offset, v.duration),
            verbatim: false,
        }];
        self.run_caption_jobs(&self.ctx.clone(), jobs);
    }

    /// "Create subtitles": transcribes the whole project from `source`.
    /// Subtitles from the sources that weren't picked are removed, so music
    /// in the video doesn't show up as text next to the speech (undoable).
    pub(crate) fn start_project_captions(&mut self, ctx: &egui::Context) {
        if self.caption_run.is_some() || self.autocut.is_some() {
            self.error(l(
                "Önce süren işin bitmesini bekleyin",
                "Wait for the running job to finish first",
            ));
            return;
        }
        let source = self.caption_source;
        let (clips, takes) = self.project.caption_sources(source);
        if clips.is_empty() && takes.is_empty() {
            self.error(l(
                "Altyazı için ses yok: sesli bir video ya da konuşma kaydı ekleyin",
                "Nothing to transcribe: add a video with sound or a speech track",
            ));
            return;
        }
        let (speech, video) = source.resolve(!self.project.voiceovers.is_empty());
        let mut jobs = Vec::new();
        for c in &mut self.project.clips {
            if clips.contains(&c.id) {
                c.caption_job = CaptionJob::Transcribing { progress: 0.0 };
                jobs.push(Job {
                    id: c.id,
                    path: c.path.clone(),
                    range: (c.in_s, c.source_len()),
                    verbatim: false,
                });
            } else if !video {
                c.captions.clear();
                c.caption_job = CaptionJob::Idle;
            }
        }
        for v in &mut self.project.voiceovers {
            if takes.contains(&v.id) {
                v.caption_job = CaptionJob::Transcribing { progress: 0.0 };
                jobs.push(Job {
                    id: VOICEOVER_JOB | v.id,
                    path: v.path.clone(),
                    range: (v.offset, v.duration),
                    verbatim: false,
                });
            } else if !speech {
                v.captions.clear();
                v.caption_job = CaptionJob::Idle;
            }
        }
        self.project.touch();
        self.run_caption_jobs(ctx, jobs);
    }

    /// Starts transcribing the given clips (only those with audio).
    pub(crate) fn start_captions(&mut self, ctx: &egui::Context, ids: &[u64], verbatim: bool) {
        if self.caption_run.is_some() {
            return;
        }
        let mut jobs = Vec::new();
        for c in self
            .project
            .clips
            .iter_mut()
            .filter(|c| ids.contains(&c.id))
        {
            if !c.info.has_audio {
                c.caption_job =
                    CaptionJob::Failed(l("Bu klipte ses yok", "This clip has no audio").into());
                continue;
            }
            c.caption_job = CaptionJob::Transcribing { progress: 0.0 };
            jobs.push(Job {
                id: c.id,
                path: c.path.clone(),
                range: (c.in_s, c.source_len()),
                verbatim,
            });
        }
        if jobs.is_empty() {
            return;
        }
        self.run_caption_jobs(ctx, jobs);
    }

    fn run_caption_jobs(&mut self, ctx: &egui::Context, jobs: Vec<Job>) {
        let (tx, rx) = unbounded();
        let cancel = Arc::new(AtomicBool::new(false));
        let language = self.project.caption_style.language;
        let (c2, ctx2) = (cancel.clone(), ctx.clone());
        let handle = std::thread::spawn(move || run_batch(jobs, language, tx, c2, ctx2));
        self.caption_run = Some(CaptionRun {
            cancel,
            download: None,
            rx,
            handle: Some(handle),
        });
    }

    pub(crate) fn cancel_captions(&mut self) {
        if let Some(run) = &self.caption_run {
            run.cancel.store(true, Ordering::Relaxed);
        }
    }

    /// Stops a running batch and waits for it, so the model is freed before
    /// the process exits (ggml's Metal backend aborts otherwise).
    pub(crate) fn shutdown_captions(&mut self) {
        if let Some(mut run) = self.caption_run.take() {
            run.cancel.store(true, Ordering::Relaxed);
            if let Some(h) = run.handle.take() {
                let _ = h.join();
            }
        }
    }

    pub(crate) fn update_captions(&mut self, ctx: &egui::Context) {
        let Some(run) = &mut self.caption_run else {
            return;
        };
        let mut finished = None;
        let mut transcribed = Vec::new();
        while let Ok(ev) = run.rx.try_recv() {
            match ev {
                CaptionEvent::Download(done, total) => run.download = Some((done, total)),
                CaptionEvent::Progress(id, p) if id & VOICEOVER_JOB != 0 => {
                    run.download = None;
                    let id = id & !VOICEOVER_JOB;
                    if let Some(v) = self.project.voiceovers.iter_mut().find(|v| v.id == id) {
                        v.caption_job = CaptionJob::Transcribing { progress: p };
                    }
                }
                CaptionEvent::Done(id, path, result) if id & VOICEOVER_JOB != 0 => {
                    let id = id & !VOICEOVER_JOB;
                    if let Some(v) = self
                        .project
                        .voiceovers
                        .iter_mut()
                        .find(|v| v.id == id && v.path == path)
                    {
                        match result {
                            Ok(caps) => {
                                v.captions = caps;
                                v.caption_job = CaptionJob::Idle;
                            }
                            Err(e) => v.caption_job = CaptionJob::Failed(e),
                        }
                    }
                }
                CaptionEvent::Progress(id, p) => {
                    run.download = None;
                    if let Some(c) = self.project.clips.iter_mut().find(|c| c.id == id) {
                        c.caption_job = CaptionJob::Transcribing { progress: p };
                    }
                }
                CaptionEvent::Done(id, path, result) => {
                    // The path check ignores results for a project that was replaced meanwhile.
                    if let Some(c) = self
                        .project
                        .clips
                        .iter_mut()
                        .find(|c| c.id == id && c.path == path)
                    {
                        match result {
                            Ok(caps) => {
                                c.captions = caps;
                                c.caption_job = CaptionJob::Idle;
                                transcribed.push(id);
                            }
                            Err(e) => c.caption_job = CaptionJob::Failed(e),
                        }
                    }
                }
                CaptionEvent::Finished(err) => finished = Some(err),
            }
        }
        // Clips transcribed for auto-cut move on to sound analysis.
        for id in transcribed {
            if self
                .autocut
                .as_ref()
                .is_some_and(|a| a.transcribing.contains(&id))
            {
                self.analyse_for_cut(ctx, id);
            }
        }
        if let Some(err) = finished {
            self.caption_run = None;
            let for_autocut = self.autocut.as_mut().is_some_and(|a| {
                a.transcribing.clear();
                true
            });
            let jobs = self
                .project
                .clips
                .iter_mut()
                .map(|c| &mut c.caption_job)
                .chain(
                    self.project
                        .voiceovers
                        .iter_mut()
                        .map(|v| &mut v.caption_job),
                );
            for job in jobs {
                if matches!(job, CaptionJob::Transcribing { .. }) {
                    *job = match &err {
                        Some(e) => CaptionJob::Failed(e.clone()),
                        None => CaptionJob::Idle,
                    };
                }
            }
            match err {
                Some(e) => self.error(t!("Altyazı: {e}", "Subtitles: {e}")),
                None if for_autocut => {} // reported when the cut is done
                None => {
                    let n: usize = self
                        .project
                        .clips
                        .iter()
                        .map(|c| c.captions.len())
                        .sum::<usize>()
                        + self
                            .project
                            .voiceovers
                            .iter()
                            .map(|v| v.captions.len())
                            .sum::<usize>();
                    let ps = crate::i18n::plural_s(n);
                    self.info(t!(
                        "Altyazı hazır ({n} satır)",
                        "Subtitles ready ({n} line{ps})"
                    ));
                }
            }
        }
    }

    // ---------- auto-cut ----------

    /// Auto-cuts the given clips. Clips without captions are transcribed first
    /// (keeping hesitation words); then each clip's sound is analysed in the
    /// background and the cut is applied.
    pub(crate) fn auto_cut(&mut self, ctx: &egui::Context, ids: &[u64]) {
        if self.caption_run.is_some() || self.autocut.is_some() {
            self.error(l(
                "Önce süren işin bitmesini bekleyin",
                "Wait for the running job to finish first",
            ));
            return;
        }
        let (tx, rx) = unbounded();
        self.autocut = Some(AutoCutRun {
            tx,
            rx,
            transcribing: Vec::new(),
            analysing: Vec::new(),
            summary: CutSummary::default(),
        });
        let mut to_transcribe = Vec::new();
        for &id in ids {
            let Some(c) = self.project.clips.iter().find(|c| c.id == id) else {
                continue;
            };
            if !c.info.has_audio {
                continue;
            }
            if c.captions.is_empty() {
                to_transcribe.push(id);
            } else {
                self.analyse_for_cut(ctx, id);
            }
        }
        if !to_transcribe.is_empty() {
            self.autocut.as_mut().unwrap().transcribing = to_transcribe.clone();
            self.start_captions(ctx, &to_transcribe, true);
        }
        self.update_autocut();
    }

    fn analyse_for_cut(&mut self, ctx: &egui::Context, id: u64) {
        let Some(run) = &mut self.autocut else { return };
        let Some(c) = self.project.clips.iter().find(|c| c.id == id) else {
            return;
        };
        run.transcribing.retain(|t| *t != id);
        run.analysing.push(id);
        let (tx, ctx, path, range) = (run.tx.clone(), ctx.clone(), c.path.clone(), c.range());
        std::thread::spawn(move || {
            let r = crate::autocut::speech_islands(&path, (range.0, range.1 - range.0))
                .map_err(|e| format!("{e:#}"));
            let _ = tx.send((id, path, range, r));
            ctx.request_repaint();
        });
    }

    /// Applies finished analyses and reports once every clip is done.
    pub(crate) fn update_autocut(&mut self) {
        let Some(run) = &mut self.autocut else { return };
        let mut results = Vec::new();
        while let Ok(r) = run.rx.try_recv() {
            run.analysing.retain(|a| *a != r.0);
            results.push(r);
        }
        for (id, path, range, result) in results {
            let still_same = self
                .project
                .clips
                .iter()
                .any(|c| c.id == id && c.path == path && c.range() == range);
            match result {
                Ok(islands) if still_same => {
                    let r = self.cut_clip(id, &islands);
                    if let Some(run) = &mut self.autocut {
                        run.summary.add(r);
                    }
                }
                Ok(_) => {} // clip edited or removed meanwhile
                Err(e) => self.error(t!("Otomatik kesme: {e}", "Auto-cut: {e}")),
            }
        }
        let done = self
            .autocut
            .as_ref()
            .is_some_and(|a| a.transcribing.is_empty() && a.analysing.is_empty());
        if done {
            let run = self.autocut.take().unwrap();
            self.report_cut(&run.summary);
        }
    }

    /// Cuts one clip from its sound islands and caption words. Returns what was removed.
    fn cut_clip(&mut self, id: u64, islands: &[(f64, f64)]) -> Option<(usize, usize, f64)> {
        let idx = self.project.index_of(id)?;
        let c = &self.project.clips[idx];
        let words: Vec<_> = c
            .captions
            .iter()
            .flat_map(|cap| cap.words.iter().cloned())
            .collect();
        let opts = self.autocut_opts;
        let plan = crate::autocut::plan(&words, islands, c.in_s, c.out_s, &opts)?;
        let before = c.timeline_len();
        let removed = before - plan.kept() / c.avg_speed();
        if removed < 0.05 {
            return Some((0, 0, 0.0));
        }
        self.project.apply_cut(idx, &plan.keep, opts.remove_fillers);
        self.seek(self.playhead.min(self.project.duration()));
        Some((plan.silences, plan.fillers, removed))
    }

    fn report_cut(&mut self, s: &CutSummary) {
        if s.clips == 0 {
            if self.message.as_ref().is_none_or(|(_, err)| !err) {
                self.error(l(
                    "Otomatik kesme: konuşma bulunamadı",
                    "Auto-cut: no speech found",
                ));
            }
        } else if s.removed < 0.05 {
            self.info(l(
                "Otomatik kesme: kesilecek sessizlik ya da dolgu sesi yok",
                "Auto-cut: no silences or filler words to cut",
            ));
        } else {
            self.info(t!("Otomatik kesme: {} sessizlik, {} dolgu sesi kesildi (−{:.1} sn). Geri almak için {}", "Auto-cut: removed {} silence(s) and {} filler word(s) (−{:.1} s). Press {} to undo",
                s.silences,
                s.fillers,
                s.removed,
                crate::util::shortcut("Z", false)
            ));
        }
    }

    /// Re-renders the preview's caption image when what should be shown changes.
    pub(crate) fn update_caption_overlay(&mut self, ctx: &egui::Context) {
        let Some((which, caption, word)) = self.project.caption_shown(self.playhead) else {
            self.caption_overlay = None;
            return;
        };
        let style = &self.project.caption_style;
        let key = format!("{which:?}/{word}/{}/{style:?}", caption.text());
        if self.caption_overlay.as_ref().is_some_and(|o| o.key == key) {
            return;
        }
        // Render at preview resolution: sizes are relative to the frame, so
        // it looks exactly like the export, just smaller.
        let (w, h, _) = output_format(&self.project);
        let scale = (960.0 / w as f32).min(1.0);
        let (pw, ph) = (
            ((w as f32 * scale) as u32).max(2),
            ((h as f32 * scale) as u32).max(2),
        );
        let band = render(caption, Some(word), style, pw, ph);
        let (band_h, top) = band_geometry(style, pw, ph);
        let image = ColorImage::from_rgba_unmultiplied(
            [band.width as usize, band.height as usize],
            &band.rgba,
        );
        let texture = match self.caption_overlay.take() {
            Some(mut o) => {
                o.texture.set(image, TextureOptions::LINEAR);
                o.texture
            }
            None => ctx.load_texture("captions", image, TextureOptions::LINEAR),
        };
        self.caption_overlay = Some(CaptionOverlay {
            key,
            texture,
            top: top as f32 / ph as f32,
            height: band_h as f32 / ph as f32,
        });
    }

    /// Picks an .srt / .vtt file and puts its subtitles on the timeline.
    pub(crate) fn open_srt(&mut self) {
        if let Some(path) = rfd::FileDialog::new()
            .add_filter(l("Altyazı", "Subtitles"), crate::subtitles::SUBTITLE_EXTS)
            .pick_file()
        {
            self.import_subtitle_file(&path);
        }
    }

    /// Replaces the project's subtitles with those in an .srt / .vtt file,
    /// in timeline time (undoable).
    pub(crate) fn import_subtitle_file(&mut self, path: &std::path::Path) {
        self.import_subtitle_file_with(path, false);
    }

    /// Like [`Self::import_subtitle_file`]; with `bilingual`, a cue's second
    /// and later lines become its translation (and the style shows it).
    pub(crate) fn import_subtitle_file_with(&mut self, path: &std::path::Path, bilingual: bool) {
        if self.caption_run.is_some() || self.autocut.is_some() {
            self.error(l(
                "Önce süren işin bitmesini bekleyin",
                "Wait for the running job to finish first",
            ));
            return;
        }
        if self.project.clips.is_empty() {
            self.error(l(
                "Önce timeline'a video ya da ses ekleyin; altyazı onun üstüne yerleşir",
                "Add a video or audio to the timeline first; the subtitles go over it",
            ));
            return;
        }
        let cues = std::fs::read(path)
            .map_err(|e| e.to_string())
            .and_then(|b| crate::subtitles::parse_srt_lines(&String::from_utf8_lossy(&b)));
        let cues = match cues {
            Ok(c) => c,
            Err(e) => {
                self.error(t!(
                    "Altyazı okunamadı: {}: {e}",
                    "Couldn't read the subtitles: {}: {e}",
                    path.display()
                ));
                return;
            }
        };
        let cues: Vec<_> = cues
            .into_iter()
            .map(|(a, b, mut lines)| {
                if bilingual && lines.len() > 1 {
                    let rest = lines.split_off(1).join(" ");
                    (a, b, lines.remove(0), Some(rest))
                } else {
                    (a, b, lines.join(" "), None)
                }
            })
            .collect();
        if bilingual && cues.iter().any(|c| c.3.is_some()) {
            self.project.caption_style.bilingual = true;
        }
        let (placed, skipped) = self.project.import_cues(&cues);
        self.inspector_tab = crate::app::InspectorTab::Subtitles;
        if skipped > 0 {
            self.info(t!(
                "{placed} altyazı yüklendi; {skipped} tanesi videonun bitişinden sonra olduğu için alınmadı",
                "Loaded {placed} subtitle(s); {skipped} start after the video ends and were left out"
            ));
        } else {
            self.info(t!(
                "{placed} altyazı yüklendi (eski altyazıların yerine). Stil: Altyazı sekmesi",
                "Loaded {placed} subtitle(s) (replacing the old ones). Style: Subtitles tab"
            ));
        }
        self.seek(self.playhead);
    }

    pub(crate) fn save_srt(&mut self) {
        self.commit_caption_edit();
        let items = self.project.timeline_captions();
        if items.is_empty() {
            self.error(l(
                "Kaydedilecek altyazı yok",
                "There are no subtitles to save",
            ));
            return;
        }
        let name = self
            .project_path
            .as_ref()
            .and_then(|p| p.file_stem())
            .map(|s| format!("{}.srt", s.to_string_lossy()))
            .unwrap_or_else(|| l("altyazi.srt", "subtitles.srt").into());
        if let Some(path) = rfd::FileDialog::new()
            .set_file_name(name)
            .add_filter("SubRip", &["srt"])
            .save_file()
        {
            self.write_srt(&path);
        }
    }

    /// Writes every subtitle, in timeline time, to an .srt file.
    pub(crate) fn write_srt(&mut self, path: &std::path::Path) {
        let bilingual = self.project.caption_style.bilingual;
        self.write_srt_with(path, bilingual);
    }

    /// Writes the subtitles; with `bilingual`, each translation goes on the
    /// cue's second line.
    pub(crate) fn write_srt_with(&mut self, path: &std::path::Path, bilingual: bool) {
        self.commit_caption_edit();
        let items: Vec<(f64, f64, String)> = self
            .project
            .timeline_captions_bilingual()
            .into_iter()
            .map(|(s, e, t, tr)| match tr.filter(|_| bilingual) {
                Some(tr) => (s, e, format!("{t}\n{tr}")),
                None => (s, e, t),
            })
            .collect();
        if items.is_empty() {
            self.error(l(
                "Kaydedilecek altyazı yok",
                "There are no subtitles to save",
            ));
            return;
        }
        match std::fs::write(path, to_srt(&items)) {
            Ok(()) => self.info(t!(
                "Altyazı kaydedildi: {}",
                "Subtitles saved: {}",
                path.display()
            )),
            Err(e) => self.error(t!("Kaydedilemedi: {e}", "Couldn't save: {e}")),
        }
    }
}

/// (clip id, media path, analysed source range, sound islands)
type IslandResult = (u64, PathBuf, (f64, f64), Result<Vec<(f64, f64)>, String>);

pub struct AutoCutRun {
    tx: Sender<IslandResult>,
    rx: Receiver<IslandResult>,
    /// Waiting for speech recognition.
    pub transcribing: Vec<u64>,
    /// Waiting for sound analysis.
    pub analysing: Vec<u64>,
    summary: CutSummary,
}

#[derive(Default)]
struct CutSummary {
    clips: usize,
    silences: usize,
    fillers: usize,
    removed: f64,
}

impl CutSummary {
    fn add(&mut self, r: Option<(usize, usize, f64)>) {
        if let Some((s, f, r)) = r {
            self.clips += 1;
            self.silences += s;
            self.fillers += f;
            self.removed += r;
        }
    }
}
