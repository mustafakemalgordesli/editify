//! Editor-side subtitle work: running transcription in the background,
//! keeping the preview's caption overlay up to date, and saving .srt files.

use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use crossbeam_channel::{Receiver, Sender, unbounded};
use eframe::egui::{self, ColorImage, TextureHandle, TextureOptions};

use crate::app::EditorApp;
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
        cancelled.then(|| "İptal edildi".to_string()),
    ));
}

impl EditorApp {
    /// Starts transcribing the given clips (only those with audio).
    pub(crate) fn start_captions(&mut self, ctx: &egui::Context, ids: &[u64]) {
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
                c.caption_job = CaptionJob::Failed("Bu klipte ses yok".into());
                continue;
            }
            c.caption_job = CaptionJob::Transcribing { progress: 0.0 };
            jobs.push(Job {
                id: c.id,
                path: c.path.clone(),
                range: (c.in_s, c.source_len()),
            });
        }
        if jobs.is_empty() {
            return;
        }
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

    pub(crate) fn update_captions(&mut self) {
        let Some(run) = &mut self.caption_run else {
            return;
        };
        let mut finished = None;
        while let Ok(ev) = run.rx.try_recv() {
            match ev {
                CaptionEvent::Download(done, total) => run.download = Some((done, total)),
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
                            }
                            Err(e) => c.caption_job = CaptionJob::Failed(e),
                        }
                    }
                }
                CaptionEvent::Finished(err) => finished = Some(err),
            }
        }
        if let Some(err) = finished {
            self.caption_run = None;
            for c in &mut self.project.clips {
                if matches!(c.caption_job, CaptionJob::Transcribing { .. }) {
                    c.caption_job = match &err {
                        Some(e) => CaptionJob::Failed(e.clone()),
                        None => CaptionJob::Idle,
                    };
                }
            }
            match err {
                Some(e) => self.error(format!("Altyazı: {e}")),
                None => {
                    let n: usize = self.project.clips.iter().map(|c| c.captions.len()).sum();
                    self.info(format!("Altyazı hazır ({n} satır)"));
                }
            }
        }
    }

    /// Re-renders the preview's caption image when what should be shown changes.
    pub(crate) fn update_caption_overlay(&mut self, ctx: &egui::Context) {
        let Some((ci, cap, word)) = self.project.caption_at(self.playhead) else {
            self.caption_overlay = None;
            return;
        };
        let caption = &self.project.clips[ci].captions[cap];
        let style = &self.project.caption_style;
        let key = format!("{ci}/{cap}/{word}/{}/{style:?}", caption.text());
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

    pub(crate) fn save_srt(&mut self) {
        let items = self.project.timeline_captions();
        if items.is_empty() {
            self.error("Kaydedilecek altyazı yok");
            return;
        }
        let name = self
            .project_path
            .as_ref()
            .and_then(|p| p.file_stem())
            .map(|s| format!("{}.srt", s.to_string_lossy()))
            .unwrap_or_else(|| "altyazi.srt".into());
        let Some(path) = rfd::FileDialog::new()
            .set_file_name(name)
            .add_filter("SubRip", &["srt"])
            .save_file()
        else {
            return;
        };
        match std::fs::write(&path, to_srt(&items)) {
            Ok(()) => self.info(format!("Altyazı kaydedildi: {}", path.display())),
            Err(e) => self.error(format!("Kaydedilemedi: {e}")),
        }
    }
}
