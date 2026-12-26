//! The editor's state as JSON for AI clients.

use serde_json::{Value, json};

use crate::app::{EditorApp, Reversing};
use crate::media::export::ExportStatus;
use crate::project::EnhanceState;
use crate::subtitles::{Caption, CaptionJob};

fn caption_job(j: &CaptionJob) -> Value {
    match j {
        CaptionJob::Idle => Value::Null,
        CaptionJob::Transcribing { progress } => json!({"transcribing": progress}),
        CaptionJob::Failed(e) => json!({"failed": e}),
    }
}

fn enhance_state(s: &EnhanceState) -> Value {
    match s {
        EnhanceState::Idle => Value::Null,
        EnhanceState::Analyzing { .. } => json!("analyzing"),
        EnhanceState::Ready { .. } => json!("ready"),
        EnhanceState::Failed { error, .. } => json!({"failed": error}),
    }
}

/// An item's edits without its (possibly long) captions.
fn without_captions(mut v: Value) -> Value {
    if let Some(o) = v.as_object_mut() {
        o.remove("captions");
        if let Some(c) = o.get_mut("clip").and_then(Value::as_object_mut) {
            c.remove("captions");
            c.remove("path");
        }
        o.remove("path");
    }
    v
}

pub fn captions_json(captions: &[Caption]) -> Value {
    captions
        .iter()
        .enumerate()
        .map(|(i, c)| {
            let mut v = json!({"index": i, "start": c.start(), "end": c.end(), "text": c.text()});
            if let Some(t) = &c.translation {
                v["translation"] = json!(t);
            }
            v
        })
        .collect()
}

pub fn project_state(app: &EditorApp) -> Value {
    let p = &app.project;
    let mut start = 0.0;
    let clips: Vec<Value> = p
        .clips
        .iter()
        .enumerate()
        .map(|(i, c)| {
            let len = c.timeline_len();
            let v = json!({
                "id": c.id,
                "index": i,
                "name": c.name(),
                "path": c.path,
                "timeline_start": start,
                "timeline_end": start + len,
                "media": {
                    "duration": c.info.duration,
                    "width": c.info.width,
                    "height": c.info.height,
                    "fps": c.info.fps,
                    "has_audio": c.info.has_audio,
                    "still_image": c.info.still,
                },
                "edits": without_captions(crate::project_file::clip_edits_json(c)),
                "caption_count": c.captions.len(),
                "caption_job": caption_job(&c.caption_job),
                "enhance_state": enhance_state(&c.enhance_state),
            });
            start += len;
            v
        })
        .collect();
    let titles: Vec<Value> = p
        .titles
        .iter()
        .map(|t| {
            let mut v = serde_json::to_value(t).unwrap_or_default();
            v["id"] = json!(t.id);
            v
        })
        .collect();
    let pips: Vec<Value> = p
        .pips
        .iter()
        .map(|pip| {
            json!({
                "id": pip.id(),
                "name": pip.clip.name(),
                "path": pip.clip.path,
                "timeline_start": pip.start,
                "timeline_end": pip.end(),
                "media_duration": pip.clip.info.duration,
                "edits": without_captions(crate::project_file::pip_edits_json(pip)),
            })
        })
        .collect();
    let takes: Vec<Value> = p
        .voiceovers
        .iter()
        .map(|v| {
            let mut j = without_captions(serde_json::to_value(v).unwrap_or_default());
            j["id"] = json!(v.id);
            j["path"] = json!(v.path);
            j["timeline_end"] = json!(v.end());
            j["caption_count"] = json!(v.captions.len());
            j["caption_job"] = caption_job(&v.caption_job);
            j
        })
        .collect();
    json!({
        "project_file": app.project_path,
        "unsaved_changes": app.is_dirty(),
        "duration": p.duration(),
        "playhead": app.playhead,
        "playing": app.playing,
        "recording": app.recorder.is_some(),
        "selection": {
            "clip": app.selected,
            "title": app.selected_title,
            "pip": app.selected_pip,
            "take": app.selected_voiceover,
            "sfx": app.selected_sfx,
        },
        "format": p.format,
        "fill": p.fill,
        "export_settings": p.export,
        "caption_style": p.caption_style,
        "voiceover_duck": p.voiceover_duck,
        "dim": p.dim_amount(),
        "progress_bar": p.progress,
        "markers": p.markers,
        "clips": clips,
        "titles": titles,
        "pips": pips,
        "speech_takes": takes,
        "sound_effects": p.sfx.iter().map(|s| json!({
            "id": s.id, "sound": s.sound, "path": s.path, "start": s.start,
            "duration": s.duration, "volume_db": s.volume_db,
        })).collect::<Vec<_>>(),
        "music": p.music,
        "media_bin": p.media,
        "jobs": jobs(app),
    })
}

/// Background work, and whether any is still running (`busy`).
pub fn jobs(app: &EditorApp) -> Value {
    let p = &app.project;
    let export = app.export.as_ref().map(|j| match j.status() {
        ExportStatus::Running(f) => json!({"state": "running", "progress": f}),
        ExportStatus::Done(path) => json!({"state": "done", "file": path}),
        ExportStatus::Failed(e) => json!({"state": "failed", "error": e}),
        ExportStatus::Cancelled => json!({"state": "cancelled"}),
    });
    let export_running = app
        .export
        .as_ref()
        .is_some_and(|j| matches!(j.status(), ExportStatus::Running(_)));
    let transcribing: Vec<Value> = p
        .clips
        .iter()
        .filter_map(|c| match c.caption_job {
            CaptionJob::Transcribing { progress } => {
                Some(json!({"clip": c.id, "progress": progress}))
            }
            _ => None,
        })
        .chain(p.voiceovers.iter().filter_map(|v| match v.caption_job {
            CaptionJob::Transcribing { progress } => {
                Some(json!({"take": v.id, "progress": progress}))
            }
            _ => None,
        }))
        .collect();
    let caption_failures: Vec<Value> = p
        .clips
        .iter()
        .filter_map(|c| match &c.caption_job {
            CaptionJob::Failed(e) => Some(json!({"clip": c.id, "error": e})),
            _ => None,
        })
        .collect();
    let model_download = app
        .caption_run
        .as_ref()
        .and_then(|r| r.download)
        .map(|(done, total)| json!({"downloaded_bytes": done, "total_bytes": total}));
    let reversing: Vec<Value> = app
        .reversing
        .values()
        .filter_map(|r| match r {
            Reversing::Making(f) => Some(json!({"state": "making", "progress": f})),
            Reversing::Failed(e) => Some(json!({"state": "failed", "error": e})),
            Reversing::Ready(_) => None,
        })
        .collect();
    let reversing_running = app
        .reversing
        .values()
        .any(|r| matches!(r, Reversing::Making(_)));
    let analyzing: Vec<u64> = p
        .clips
        .iter()
        .filter(|c| c.enhance_pending())
        .map(|c| c.id)
        .collect();
    let autocut = app
        .autocut
        .as_ref()
        .map(|a| json!({"waiting_for_subtitles": a.transcribing, "analysing_sound": a.analysing}));
    let sync = app.sync_job.as_ref().map(|(id, _)| json!({"take": id}));
    let busy = export_running
        || app.caption_run.is_some()
        || app.autocut.is_some()
        || app.sync_job.is_some()
        || reversing_running
        || !analyzing.is_empty()
        || app.recorder.is_some();
    json!({
        "busy": busy,
        "export": export,
        "subtitles": {
            "running": app.caption_run.is_some(),
            "model_download": model_download,
            "transcribing": transcribing,
            "failed": caption_failures,
        },
        "auto_cut": autocut,
        "audio_sync": sync,
        "reversed_copies": reversing,
        "audio_enhance_analyzing": analyzing,
        "recording": app.recorder.is_some(),
        "last_message": app.message.as_ref().map(|(m, err)| json!({"text": m, "error": err})),
    })
}
