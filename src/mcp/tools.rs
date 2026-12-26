//! The tools AI clients can call: their descriptions, input schemas and
//! what they do. Slow preparation (reading media files, rendering frames)
//! happens on the request's thread; changes to the project run on the UI
//! thread through [`Ui::edit`].

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use anyhow::{Context, Result, anyhow, bail};
use serde::Serialize;
use serde::de::DeserializeOwned;
use serde_json::{Value, json};

use super::Ui;
use super::state;
use crate::app::{EditorApp, InspectorTab};
use crate::util::merge_json;

/// What a tool gives back.
pub enum Output {
    Json(Value),
    /// A PNG picture, with a short JSON note.
    Image {
        png: Vec<u8>,
        note: Value,
    },
    /// Several PNG pictures, each with its note.
    Images(Vec<(Vec<u8>, Value)>),
}

pub(super) struct Tool {
    pub name: &'static str,
    pub description: &'static str,
    pub schema: fn() -> Value,
    /// Only looks; changes nothing.
    pub read_only: bool,
    /// May remove or overwrite things outside undo (files on disk, unsaved work).
    pub destructive: bool,
    pub run: fn(&Ui, &Value) -> Result<Output>,
}

// ---------- schema helpers ----------

pub(super) fn object(props: Value, required: &[&str]) -> Value {
    json!({"type": "object", "properties": props, "required": required})
}

pub(super) fn none() -> Value {
    object(json!({}), &[])
}

/// The serde names of an enum's values, for a JSON Schema `enum`.
pub(super) fn names<T: Serialize>(all: &[T]) -> Value {
    serde_json::to_value(all).unwrap_or_default()
}

pub(super) fn kind_schema(kinds: &[&str]) -> Value {
    json!({"type": "string", "enum": kinds, "description": "Which kind of item `id` refers to."})
}

pub(super) fn num(desc: &str) -> Value {
    json!({"type": "number", "description": desc})
}

pub(super) fn int(desc: &str) -> Value {
    json!({"type": "integer", "minimum": 0, "description": desc})
}

pub(super) fn text(desc: &str) -> Value {
    json!({"type": "string", "description": desc})
}

pub(super) fn boolean(desc: &str) -> Value {
    json!({"type": "boolean", "description": desc})
}

pub(super) fn patch(desc: &str) -> Value {
    json!({"type": "object", "description": desc, "additionalProperties": true})
}

pub(super) fn paths(desc: &str) -> Value {
    json!({"type": "array", "items": {"type": "string"}, "minItems": 1, "description": desc})
}

// ---------- argument helpers ----------

pub(super) fn opt_f64(a: &Value, key: &str) -> Result<Option<f64>> {
    match a.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(v) => v
            .as_f64()
            .filter(|f| f.is_finite())
            .map(Some)
            .ok_or_else(|| anyhow!("`{key}` must be a number")),
    }
}

pub(super) fn req_f64(a: &Value, key: &str) -> Result<f64> {
    opt_f64(a, key)?.ok_or_else(|| anyhow!("`{key}` is required"))
}

pub(super) fn opt_u64(a: &Value, key: &str) -> Result<Option<u64>> {
    match a.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(v) => v
            .as_u64()
            .map(Some)
            .ok_or_else(|| anyhow!("`{key}` must be a whole number")),
    }
}

pub(super) fn req_u64(a: &Value, key: &str) -> Result<u64> {
    opt_u64(a, key)?.ok_or_else(|| anyhow!("`{key}` is required"))
}

pub(super) fn opt_bool(a: &Value, key: &str) -> Result<Option<bool>> {
    match a.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(v) => v
            .as_bool()
            .map(Some)
            .ok_or_else(|| anyhow!("`{key}` must be true or false")),
    }
}

pub(super) fn opt_str<'a>(a: &'a Value, key: &str) -> Result<Option<&'a str>> {
    match a.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(v) => v
            .as_str()
            .map(Some)
            .ok_or_else(|| anyhow!("`{key}` must be a string")),
    }
}

pub(super) fn req_str<'a>(a: &'a Value, key: &str) -> Result<&'a str> {
    opt_str(a, key)?.ok_or_else(|| anyhow!("`{key}` is required"))
}

pub(super) fn opt_ids(a: &Value, key: &str) -> Result<Option<Vec<u64>>> {
    match a.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::Array(v)) => v
            .iter()
            .map(|x| x.as_u64().ok_or_else(|| anyhow!("`{key}` must hold ids")))
            .collect::<Result<_>>()
            .map(Some),
        _ => bail!("`{key}` must be a list of ids"),
    }
}

pub(super) fn abs_path(s: &str) -> Result<PathBuf> {
    let p = PathBuf::from(s);
    if !p.is_absolute() {
        bail!("`{s}` isn't an absolute path");
    }
    Ok(p)
}

pub(super) fn existing_path(s: &str) -> Result<PathBuf> {
    let p = abs_path(s)?;
    if !p.exists() {
        bail!("file not found: {s}");
    }
    Ok(p)
}

pub(super) fn req_paths(a: &Value, key: &str) -> Result<Vec<PathBuf>> {
    let list = a
        .get(key)
        .and_then(Value::as_array)
        .ok_or_else(|| anyhow!("`{key}` must be a list of paths"))?;
    if list.is_empty() {
        bail!("`{key}` is empty");
    }
    list.iter()
        .map(|v| {
            v.as_str()
                .ok_or_else(|| anyhow!("`{key}` must hold strings"))
                .and_then(existing_path)
        })
        .collect()
}

pub(super) fn req_patch(a: &Value) -> Result<Value> {
    let p = a.get("patch").cloned().unwrap_or(Value::Null);
    if !p.is_object() {
        bail!("`patch` must be an object with the fields to change");
    }
    Ok(p)
}

/// Applies a partial JSON object to any serde value.
pub(super) fn patch_value<T: Serialize + DeserializeOwned>(cur: &T, p: &Value) -> Result<T> {
    let mut v = serde_json::to_value(cur)?;
    merge_json(&mut v, p);
    serde_json::from_value(v).map_err(|e| anyhow!("invalid fields: {e}"))
}

pub(super) fn parse<T: DeserializeOwned>(v: &Value, what: &str) -> Result<T> {
    serde_json::from_value(v.clone()).map_err(|e| anyhow!("invalid {what}: {e}"))
}

// ---------- editor helpers ----------

pub(super) fn clip_index(app: &EditorApp, id: u64) -> Result<usize> {
    app.project
        .index_of(id)
        .ok_or_else(|| anyhow!("no clip with id {id}"))
}

pub(super) fn title_index(app: &EditorApp, id: u64) -> Result<usize> {
    app.project
        .title_index(id)
        .ok_or_else(|| anyhow!("no title with id {id}"))
}

pub(super) fn pip_index(app: &EditorApp, id: u64) -> Result<usize> {
    app.project
        .pip_index(id)
        .ok_or_else(|| anyhow!("no picture-in-picture with id {id}"))
}

pub(super) fn take_index(app: &EditorApp, id: u64) -> Result<usize> {
    app.project
        .voiceover_index(id)
        .ok_or_else(|| anyhow!("no speech take with id {id}"))
}

pub(super) fn sfx_index(app: &EditorApp, id: u64) -> Result<usize> {
    app.project
        .sfx_index(id)
        .ok_or_else(|| anyhow!("no sound effect with id {id}"))
}

/// The editor's last message, to pass on what an action reported.
pub(super) fn message(app: &EditorApp) -> Value {
    app.message
        .as_ref()
        .map(|(m, err)| json!({"text": m, "error": err}))
        .unwrap_or(Value::Null)
}

/// Runs an action that reports failure through the editor's message line.
pub(super) fn report(app: &mut EditorApp, action: impl FnOnce(&mut EditorApp)) -> Result<Value> {
    app.message = None;
    action(app);
    match &app.message {
        Some((m, true)) => bail!("{m}"),
        _ => Ok(json!({"ok": true, "message": message(app)})),
    }
}

pub(super) fn refresh(app: &mut EditorApp) {
    app.project.touch();
    app.seek(app.playhead);
}

pub(super) fn json(v: Result<Value>) -> Result<Output> {
    v.map(Output::Json)
}

pub(super) fn ok() -> Result<Value> {
    Ok(json!({"ok": true}))
}

// ---------- tools ----------

pub(super) const PROJECT_STATE_HINT: &str = "Call get_project_state to see the result.";

pub(super) fn tools() -> &'static [Tool] {
    &[
        // ----- project -----
        Tool {
            name: "get_project_state",
            description: "Everything about the open project: clips in timeline order (with ids, \
                timeline start/end, media info and all edits), titles, pictures-in-picture, speech \
                takes, music, markers, output format, export and caption settings, playhead, \
                selection, unsaved changes and background jobs.",
            schema: none,
            read_only: true,
            destructive: false,
            run: |ui, _| json(ui.read(|app| Ok(state::project_state(app)))),
        },
        Tool {
            name: "new_project",
            description: "Replaces the open project with an empty one. Fails if there are unsaved \
                changes unless discard_changes is true (save_project first to keep them).",
            schema: || {
                object(
                    json!({"discard_changes": boolean("Throw away unsaved changes.")}),
                    &[],
                )
            },
            read_only: false,
            destructive: true,
            run: |ui, a| {
                let discard = opt_bool(a, "discard_changes")?.unwrap_or(false);
                json(ui.edit(move |app| {
                    if app.is_dirty() && !discard {
                        bail!(
                            "the project has unsaved changes; save it or pass discard_changes: true"
                        );
                    }
                    app.new_project_now();
                    ok()
                }))
            },
        },
        Tool {
            name: "open_project",
            description: "Opens an .editify project file. Fails if there are unsaved changes \
                unless discard_changes is true.",
            schema: || {
                object(
                    json!({
                        "path": text("Absolute path of the .editify file."),
                        "discard_changes": boolean("Throw away unsaved changes in the open project."),
                    }),
                    &["path"],
                )
            },
            read_only: false,
            destructive: true,
            run: |ui, a| {
                let path = existing_path(req_str(a, "path")?)?;
                let discard = opt_bool(a, "discard_changes")?.unwrap_or(false);
                json(ui.edit(move |app| {
                    if app.is_dirty() && !discard {
                        bail!(
                            "the project has unsaved changes; save it or pass discard_changes: true"
                        );
                    }
                    report(app, |app| {
                        app.perform(crate::file_actions::PendingAction::Open(path))
                    })?;
                    let missing = app.relink.as_ref().map(|r| r.missing.clone());
                    Ok(json!({
                        "ok": true,
                        "clips": app.project.clips.len(),
                        "missing_media": missing,
                        "note": missing.as_ref().map(|_| "Some media files weren't found; Editify \
                            shows a dialog to locate them; answer it with relink_media (or the \
                            user can). Edits are refused until it is closed."),
                    }))
                }))
            },
        },
        Tool {
            name: "save_project",
            description: "Saves the project to its file, or to `path` (Save As). A new project needs a path.",
            schema: || {
                object(
                    json!({"path": text("Absolute path to save to (.editify is added if missing). Optional when the project already has a file.")}),
                    &[],
                )
            },
            read_only: false,
            destructive: true,
            run: |ui, a| {
                let path = opt_str(a, "path")?.map(abs_path).transpose()?;
                json(ui.read(move |app| {
                    let mut path = match path.or_else(|| app.project_path.clone()) {
                        Some(p) => p,
                        None => bail!("the project has no file yet; pass `path`"),
                    };
                    if path
                        .extension()
                        .is_none_or(|e| e != crate::project_file::EXTENSION)
                    {
                        path.set_extension(crate::project_file::EXTENSION);
                    }
                    report(app, |app| {
                        app.save_to(path.clone());
                    })?;
                    Ok(json!({"ok": true, "file": path}))
                }))
            },
        },
        Tool {
            name: "list_recent_projects",
            description: "Recently opened or saved project files, newest first.",
            schema: none,
            read_only: true,
            destructive: false,
            run: |ui, _| {
                json(ui.read(|app| {
                    Ok(app
                        .settings
                        .recent
                        .iter()
                        .map(|p| json!({"path": p, "exists": p.is_file()}))
                        .collect())
                }))
            },
        },
        Tool {
            name: "undo",
            description: "Undoes the last change (yours or the user's).",
            schema: none,
            read_only: false,
            destructive: false,
            run: |ui, _| json(ui.edit(|app| report(app, EditorApp::undo))),
        },
        Tool {
            name: "redo",
            description: "Redoes the last undone change.",
            schema: none,
            read_only: false,
            destructive: false,
            run: |ui, _| json(ui.edit(|app| report(app, EditorApp::redo))),
        },
        Tool {
            name: "set_project_settings",
            description: "Output shape and how footage fills it, how much other sound is \
                lowered under speech takes, and `dim`: a dark layer over the whole picture \
                (under subtitles and titles) so text stays readable. \
                `progress_bar`: a bar on the frame's edge that fills up as the video plays.",
            schema: || {
                use crate::media::framing::{Fill, OutputFormat};
                object(
                    json!({
                        "format": {"enum": names(&OutputFormat::ALL), "description": "Output aspect: Original, Vertical (9:16), Square (1:1) or Landscape (16:9)."},
                        "fill": {"enum": names(&[Fill::Crop, Fill::Blur]), "description": "When the footage doesn't match the format: crop it, or fit it over a blurred copy."},
                        "voiceover_duck": num("0..1: how much clip sound and music are lowered while a speech take plays."),
                        "dim": num("0..0.9: how much the picture is darkened (0.25 = a 25 % black layer; 0 = off)."),
                        "progress_bar": {
                            "type": "object",
                            "description": "Fields to change: on (bool), top (true: top edge, false: bottom), height (0.004..0.05 of the frame height), color and track (the part not reached yet) as [r,g,b,a].",
                            "additionalProperties": true,
                        },
                    }),
                    &[],
                )
            },
            read_only: false,
            destructive: false,
            run: |ui, a| {
                let format = a
                    .get("format")
                    .filter(|v| !v.is_null())
                    .map(|v| parse(v, "format"))
                    .transpose()?;
                let fill = a
                    .get("fill")
                    .filter(|v| !v.is_null())
                    .map(|v| parse(v, "fill"))
                    .transpose()?;
                let duck = opt_f64(a, "voiceover_duck")?;
                let dim = opt_f64(a, "dim")?;
                if dim
                    .is_some_and(|d| !(0.0..=crate::project::Project::MAX_DIM as f64).contains(&d))
                {
                    bail!("dim must be 0..0.9");
                }
                let bar = a.get("progress_bar").cloned().filter(|v| !v.is_null());
                json(ui.edit(move |app| {
                    if let Some(b) = &bar {
                        app.project.progress = patch_value(&app.project.progress, b)?;
                        app.project.progress.sanitize();
                    }
                    if let Some(d) = dim {
                        app.project.dim = d as f32;
                    }
                    if let Some(f) = format {
                        app.project.format = f;
                    }
                    if let Some(f) = fill {
                        app.project.fill = f;
                    }
                    if let Some(d) = duck {
                        app.project.voiceover_duck = d.clamp(0.0, 1.0) as f32;
                    }
                    refresh(app);
                    ok()
                }))
            },
        },
        // ----- media -----
        Tool {
            name: "import_media",
            description: "Adds video, audio and image files (folders are searched) to the \
                project's media bin. Use add_to_timeline to put them on the timeline.",
            schema: || {
                object(
                    json!({"paths": paths("Absolute paths of files or folders.")}),
                    &["paths"],
                )
            },
            read_only: false,
            destructive: false,
            run: |ui, a| {
                let files = req_paths(a, "paths")?;
                json(ui.edit(move |app| report(app, |app| app.import_media(files))))
            },
        },
        Tool {
            name: "list_media",
            description: "Files in the project's media bin (with what Editify has read about \
                them) and in the user's global media library.",
            schema: none,
            read_only: true,
            destructive: false,
            run: |ui, _| {
                json(ui.read(|app| {
                    use crate::media_bin::Info;
                    let bin: Vec<Value> = app
                        .project
                        .media
                        .iter()
                        .map(|p| {
                            let info = match app.media_cache.info(p) {
                                Some(Info::Video(m)) => json!({"kind": if m.still {"image"} else {"video"}, "duration": m.duration, "width": m.width, "height": m.height, "has_audio": m.has_audio}),
                                Some(Info::Audio { duration }) => json!({"kind": "audio", "duration": duration}),
                                Some(Info::Failed(e)) => json!({"error": e}),
                                Some(Info::Pending) | None => json!({"kind": "pending"}),
                            };
                            json!({"path": p, "exists": p.exists(), "info": info, "on_timeline": app.project.uses(p)})
                        })
                        .collect();
                    let library: Vec<Value> = app
                        .library
                        .entries
                        .iter()
                        .map(|e| json!({"path": app.library.path_of(e), "bytes": e.bytes}))
                        .collect();
                    Ok(json!({"media_bin": bin, "library": library}))
                }))
            },
        },
        Tool {
            name: "add_to_timeline",
            description: "Puts files on the timeline. role: `video` (video or photo clips, \
                inserted at clip `index` or at the end), `pip` (picture-in-picture from timeline \
                time `start`, on overlay `track`), `speech` (voiceover/speech audio takes from `start`; these get \
                subtitles), `music` (background music, one file) or `overlay` (an image such as a \
                logo, shown from `start` to `end`). `start` defaults to the playhead.",
            schema: || {
                object(
                    json!({
                        "paths": paths("Absolute paths of the files."),
                        "role": {"enum": ["video", "pip", "speech", "music", "overlay"]},
                        "index": int("For video: clip position to insert at (0 = first). Default: the end."),
                        "start": num("For pip, speech and overlay: timeline seconds."),
                        "track": int("For pip: overlay track (0 = just above the main video; higher tracks are drawn on top). If it is taken at that time, the next free track above is used. Default 0."),
                        "end": num("For overlay: timeline seconds where it disappears (default: the end of the video)."),
                    }),
                    &["paths", "role"],
                )
            },
            read_only: false,
            destructive: false,
            run: add_to_timeline,
        },
        Tool {
            name: "move_to_library",
            description: "Moves media files from where they are into the user's global Editify \
                media library folder (they are moved on disk; projects are pointed at the new place).",
            schema: || {
                object(
                    json!({"paths": paths("Absolute paths of the files.")}),
                    &["paths"],
                )
            },
            read_only: false,
            destructive: true,
            run: |ui, a| {
                let files = req_paths(a, "paths")?;
                json(ui.edit(move |app| report(app, |app| app.move_to_library(&files))))
            },
        },
        // ----- playback and selection -----
        Tool {
            name: "seek",
            description: "Moves the playhead to a timeline time (seconds).",
            schema: || object(json!({"t": num("Timeline seconds.")}), &["t"]),
            read_only: true,
            destructive: false,
            run: |ui, a| {
                let t = req_f64(a, "t")?;
                json(ui.read(move |app| {
                    app.seek(t);
                    Ok(json!({"playhead": app.playhead}))
                }))
            },
        },
        Tool {
            name: "play",
            description: "Starts playback in the editor's preview from the playhead.",
            schema: none,
            read_only: true,
            destructive: false,
            run: |ui, _| {
                json(ui.read(|app| {
                    if !app.playing {
                        app.toggle_play();
                    }
                    Ok(json!({"playing": app.playing}))
                }))
            },
        },
        Tool {
            name: "pause",
            description: "Stops playback (and ends a voiceover recording).",
            schema: none,
            read_only: true,
            destructive: false,
            run: |ui, _| {
                json(ui.read(|app| {
                    app.pause();
                    Ok(json!({"playing": false, "playhead": app.playhead}))
                }))
            },
        },
        Tool {
            name: "select",
            description: "Selects an item in the editor so the user sees it in the inspector.",
            schema: || {
                object(
                    json!({"kind": kind_schema(&["clip", "title", "pip", "take", "sfx"]), "id": int("Item id.")}),
                    &["kind", "id"],
                )
            },
            read_only: true,
            destructive: false,
            run: |ui, a| {
                let kind = req_str(a, "kind")?.to_string();
                let id = req_u64(a, "id")?;
                json(ui.read(move |app| {
                    match kind.as_str() {
                        "clip" => {
                            let i = clip_index(app, id)?;
                            app.selected = Some(id);
                            app.selected_pip = None;
                            app.inspector_tab = InspectorTab::Clip;
                            let t = app.project.clip_start(i) + 0.01;
                            app.seek(t);
                        }
                        "title" => {
                            title_index(app, id)?;
                            app.selected_title = Some(id);
                            app.inspector_tab = InspectorTab::Text;
                        }
                        "pip" => {
                            pip_index(app, id)?;
                            app.selected_pip = Some(id);
                            app.inspector_tab = InspectorTab::Clip;
                        }
                        "take" => {
                            take_index(app, id)?;
                            app.selected_voiceover = Some(id);
                            app.selected_sfx = None;
                            app.inspector_tab = InspectorTab::Music;
                        }
                        "sfx" => {
                            sfx_index(app, id)?;
                            app.select_sfx(id);
                        }
                        k => bail!("unknown kind {k}"),
                    }
                    ok()
                }))
            },
        },
        // ----- timeline edits -----
        Tool {
            name: "split",
            description: "Splits the clip under timeline time `t` in two (kind clip), or a speech \
                take (kind take; `id` picks the take, else the one under `t`). `t` defaults to the playhead.",
            schema: || {
                object(
                    json!({
                        "t": num("Timeline seconds."),
                        "kind": {"enum": ["clip", "take"], "description": "Default: clip."},
                        "id": int("For a take: its id."),
                    }),
                    &[],
                )
            },
            read_only: false,
            destructive: false,
            run: |ui, a| {
                let t = opt_f64(a, "t")?;
                let kind = opt_str(a, "kind")?.unwrap_or("clip").to_string();
                let id = opt_u64(a, "id")?;
                json(ui.edit(move |app| {
                    let t = t.unwrap_or(app.playhead);
                    match kind.as_str() {
                        "clip" => {
                            if !app.project.split_at(t) {
                                bail!("can't split there (no clip, or too close to a clip edge)");
                            }
                            let (i, _) = app.project.locate(t).context("no clip at t")?;
                            let after = app.project.clips[i].id;
                            let before = i.checked_sub(1).map(|b| app.project.clips[b].id);
                            app.selected = Some(after);
                            app.seek(t);
                            Ok(json!({"ok": true, "before_id": before, "after_id": after}))
                        }
                        "take" => {
                            let i = match id {
                                Some(id) => take_index(app, id)?,
                                None => app
                                    .project
                                    .voiceovers
                                    .iter()
                                    .position(|v| t > v.start && t < v.end())
                                    .context("no speech take at t")?,
                            };
                            let after = app.project.voiceovers[i]
                                .split_at(t)
                                .context("can't split there (outside the take or too close to its edge)")?;
                            let new_id = app.project.add_voiceover(after);
                            Ok(json!({"ok": true, "before_id": app.project.voiceovers[i].id, "after_id": new_id}))
                        }
                        k => bail!("unknown kind {k}"),
                    }
                }))
            },
        },
        Tool {
            name: "delete_item",
            description: "Removes a clip (later clips move up), title/overlay, picture-in-picture, speech take or sound effect.",
            schema: || {
                object(
                    json!({"kind": kind_schema(&["clip", "title", "pip", "take", "sfx"]), "id": int("Item id.")}),
                    &["kind", "id"],
                )
            },
            read_only: false,
            destructive: false,
            run: |ui, a| {
                let kind = req_str(a, "kind")?.to_string();
                let id = req_u64(a, "id")?;
                json(ui.edit(move |app| {
                    match kind.as_str() {
                        "clip" => {
                            let i = clip_index(app, id)?;
                            app.project.remove(i);
                            if app.selected == Some(id) {
                                app.selected = app
                                    .project
                                    .clips
                                    .get(i.min(app.project.clips.len().saturating_sub(1)))
                                    .map(|c| c.id);
                            }
                        }
                        "title" => {
                            let i = title_index(app, id)?;
                            app.project.titles.remove(i);
                            if app.selected_title == Some(id) {
                                app.selected_title = None;
                            }
                        }
                        "pip" => {
                            let i = pip_index(app, id)?;
                            app.project.pips.remove(i);
                            if app.selected_pip == Some(id) {
                                app.selected_pip = None;
                            }
                        }
                        "take" => {
                            let i = take_index(app, id)?;
                            app.project.voiceovers.remove(i);
                            if app.selected_voiceover == Some(id) {
                                app.selected_voiceover = None;
                            }
                        }
                        "sfx" => {
                            let i = sfx_index(app, id)?;
                            app.project.sfx.remove(i);
                        }
                        k => bail!("unknown kind {k}"),
                    }
                    app.project.touch();
                    let t = app.playhead.min(app.project.duration());
                    app.seek(t);
                    ok()
                }))
            },
        },
        Tool {
            name: "duplicate_item",
            description: "Copies a clip (placed right after it), title or picture-in-picture \
                (starting where the original ends).",
            schema: || {
                object(
                    json!({"kind": kind_schema(&["clip", "title", "pip"]), "id": int("Item id.")}),
                    &["kind", "id"],
                )
            },
            read_only: false,
            destructive: false,
            run: |ui, a| {
                let kind = req_str(a, "kind")?.to_string();
                let id = req_u64(a, "id")?;
                json(ui.edit(move |app| {
                    let new_id = match kind.as_str() {
                        "clip" => {
                            let i = clip_index(app, id)?;
                            let c = app.project.clips[i].clone();
                            app.project.insert_copy(i + 1, c)
                        }
                        "title" => {
                            let t = app.project.titles[title_index(app, id)?].clone();
                            let end = t.end;
                            app.project.paste_title(t, end)
                        }
                        "pip" => {
                            let p = app.project.pips[pip_index(app, id)?].clone();
                            let end = p.end();
                            app.project.paste_pip(p, end)
                        }
                        k => bail!("unknown kind {k}"),
                    };
                    refresh(app);
                    Ok(json!({"ok": true, "new_id": new_id}))
                }))
            },
        },
        Tool {
            name: "move_clip",
            description: "Moves a clip to another position in the clip order (0 = first).",
            schema: || {
                object(
                    json!({"id": int("Clip id."), "to_index": int("New position.")}),
                    &["id", "to_index"],
                )
            },
            read_only: false,
            destructive: false,
            run: |ui, a| {
                let id = req_u64(a, "id")?;
                let to = req_u64(a, "to_index")? as usize;
                json(ui.edit(move |app| {
                    let from = clip_index(app, id)?;
                    let to = to.min(app.project.clips.len() - 1);
                    app.project.move_clip(from, to);
                    refresh(app);
                    ok()
                }))
            },
        },
        Tool {
            name: "freeze_frame",
            description: "Holds the frame at timeline time `t` (default: the playhead) for 2 \
                seconds: the clip is split there and a still is inserted.",
            schema: || object(json!({"t": num("Timeline seconds.")}), &[]),
            read_only: false,
            destructive: false,
            run: |ui, a| {
                let t = opt_f64(a, "t")?;
                json(ui.edit(move |app| {
                    if let Some(t) = t {
                        app.seek(t);
                    }
                    report(app, EditorApp::freeze_frame)?;
                    Ok(json!({"ok": true, "still_clip_id": app.selected}))
                }))
            },
        },
        Tool {
            name: "set_markers",
            description: "Replaces the timeline markers with these times (seconds).",
            schema: || {
                object(
                    json!({"times": {"type": "array", "items": {"type": "number"}}}),
                    &["times"],
                )
            },
            read_only: false,
            destructive: false,
            run: |ui, a| {
                let times: Vec<f64> = parse(a.get("times").unwrap_or(&Value::Null), "times")?;
                json(ui.edit(move |app| {
                    let mut m: Vec<f64> = times
                        .into_iter()
                        .filter(|t| t.is_finite() && *t >= 0.0)
                        .collect();
                    m.sort_by(f64::total_cmp);
                    m.dedup();
                    app.project.markers = m;
                    app.project.touch();
                    ok()
                }))
            },
        },
        // ----- clip properties -----
        Tool {
            name: "update_clip",
            description: "Changes a clip's edits. `patch` holds only the fields to change, same \
                names as `edits` in get_project_state: in_s/out_s (trim, source seconds), speed \
                (0.25-4), muted, rotation (0/90/180/270), enhance (speech clean-up), framing \
                ([x,y] -1..1, which part stays visible when cropped), transition (into the next \
                clip: {kind, duration, direction}), key (green screen: {color, strength, softness, \
                despill, background} or null), grade ({preset, amount, brightness, contrast, \
                saturation, warmth, vignette}), motion (slow zoom/pan), effects ([{kind, amount, start, len}], \
                applied in order; start and len are seconds from the clip's start for an effect on one \
                moment such as Flash, PunchIn or Glitch, len 0 = to the end), volume (keyframes [{t, v}] in dB, t from the clip's start), \
                speed_ramp (keyframes [{t, v}], t in source seconds from in_s), reversed, \
                fade_in/fade_out (seconds). Values are kept in range.",
            schema: || {
                use crate::media::effects::EffectKind;
                use crate::media::framing::Motion;
                use crate::media::grade::Preset;
                use crate::media::transition::{Direction, TransitionKind};
                object(
                    json!({
                        "id": int("Clip id."),
                        "patch": {
                            "type": "object",
                            "additionalProperties": true,
                            "properties": {
                                "in_s": num("Source seconds where the clip starts."),
                                "out_s": num("Source seconds where it ends."),
                                "speed": num("0.25-4."),
                                "muted": {"type": "boolean"},
                                "rotation": {"enum": [0, 90, 180, 270]},
                                "enhance": boolean("Automatic speech enhancement."),
                                "reversed": boolean("Play backwards."),
                                "fade_in": num("Sound fade-in seconds (0-10)."),
                                "fade_out": num("Sound fade-out seconds (0-10)."),
                                "motion": {"enum": names(&Motion::ALL)},
                                "transition": {"type": "object", "properties": {
                                    "kind": {"enum": names(&TransitionKind::ALL)},
                                    "duration": {"type": "number"},
                                    "direction": {"enum": names(&Direction::ALL)}}},
                                "grade": {"type": "object", "properties": {
                                    "preset": {"enum": names(&Preset::ALL)},
                                    "amount": num("0..1"), "brightness": num("-1..1"), "contrast": num("-1..1"),
                                    "saturation": num("-1..1"), "warmth": num("-1..1"), "vignette": num("0..1")}},
                                "effects": {"type": "array", "items": {"type": "object", "properties": {
                                    "kind": {"enum": names(&EffectKind::ALL)}, "amount": num("0..1"),
                                    "start": num("Seconds from the clip's start (default 0)."),
                                    "len": num("Seconds it lasts (default 0: to the clip's end).")}}},
                            }
                        },
                    }),
                    &["id", "patch"],
                )
            },
            read_only: false,
            destructive: false,
            run: |ui, a| {
                let id = req_u64(a, "id")?;
                let p = req_patch(a)?;
                json(ui.edit(move |app| {
                    let i = clip_index(app, id)?;
                    crate::project_file::patch_clip(&mut app.project.clips[i], &p)?;
                    refresh(app);
                    Ok(json!({"ok": true, "edits": state_edits(&app.project.clips[i])}))
                }))
            },
        },
        Tool {
            name: "apply_grade_to_all",
            description: "Copies one clip's colour grade to every clip.",
            schema: || object(json!({"id": int("Clip whose grade is copied.")}), &["id"]),
            read_only: false,
            destructive: false,
            run: |ui, a| {
                let id = req_u64(a, "id")?;
                json(ui.edit(move |app| {
                    let g = app.project.clips[clip_index(app, id)?].grade;
                    for c in &mut app.project.clips {
                        c.grade = g;
                    }
                    refresh(app);
                    ok()
                }))
            },
        },
        Tool {
            name: "detect_chroma_key",
            description: "Turns on green/blue screen removal for a clip and measures the screen \
                colour (at timeline time `t` if given, else the playhead or the clip's middle).",
            schema: || {
                object(
                    json!({"id": int("Clip id."), "t": num("Timeline seconds inside the clip.")}),
                    &["id"],
                )
            },
            read_only: false,
            destructive: false,
            run: |ui, a| {
                let id = req_u64(a, "id")?;
                let t = opt_f64(a, "t")?;
                json(ui.edit(move |app| {
                    let i = clip_index(app, id)?;
                    if let Some(t) = t {
                        app.seek(t);
                    }
                    report(app, |app| app.detect_key(i, true))?;
                    Ok(json!({"ok": true, "key": app.project.clips[i].key}))
                }))
            },
        },
        Tool {
            name: "set_key_background",
            description: "What shows behind a green-screen clip: a colour [r,g,b,a], an image file \
                or a video file. Turns the key on if needed.",
            schema: || {
                object(
                    json!({
                        "id": int("Clip id."),
                        "color": {"type": "array", "items": {"type": "integer", "minimum": 0, "maximum": 255}, "minItems": 4, "maxItems": 4},
                        "image": text("Absolute path of an image."),
                        "video": text("Absolute path of a video."),
                    }),
                    &["id"],
                )
            },
            read_only: false,
            destructive: false,
            run: |ui, a| {
                use crate::media::chroma::KeyBackground;
                let id = req_u64(a, "id")?;
                let bg = if let Some(v) = opt_str(a, "video")? {
                    let path = existing_path(v)?;
                    let info = crate::media::probe::probe(&path)?;
                    KeyBackground::Video {
                        path,
                        duration: info.duration,
                    }
                } else if let Some(i) = opt_str(a, "image")? {
                    KeyBackground::Image(existing_path(i)?)
                } else if let Some(c) = a.get("color") {
                    KeyBackground::Color(parse(c, "color")?)
                } else {
                    bail!("give color, image or video");
                };
                json(ui.edit(move |app| {
                    let i = clip_index(app, id)?;
                    let k = app.project.clips[i]
                        .key
                        .get_or_insert_with(Default::default);
                    k.background = bg;
                    refresh(app);
                    ok()
                }))
            },
        },
        // ----- titles -----
        Tool {
            name: "list_title_templates",
            description: "Ready-made text styles for add_title (by index or name).",
            schema: none,
            read_only: true,
            destructive: false,
            run: |_, _| {
                Ok(Output::Json(
                    crate::titles::templates()
                        .into_iter()
                        .enumerate()
                        .map(|(i, (name, dur, t))| json!({"index": i, "name": name, "duration": dur, "title": t}))
                        .collect(),
                ))
            },
        },
        Tool {
            name: "add_title",
            description: "Adds text, or a `sticker` (arrow, ring, heart, emoji face...), over the \
                video. A sticker takes the fields size (its width, fraction of frame width), color \
                (main colour), outline (border), turn (degrees clockwise; Arrow points right at 0) \
                and flip. Optionally starts from a template (index or \
                name from list_title_templates). `fields` sets any title field: text (*word* uses \
                the highlight colour; \\n for new lines), pos [x,y] 0..1 (centre), size (fraction \
                of frame height), color/outline/box_color/highlight [r,g,b,a], boxed, animation, \
                opacity, font, align, uppercase, shadow, anim (keyframes {x,y,scale,opacity}: \
                [{t,v}], t from the title's start).",
            schema: || {
                use crate::fonts::FontChoice;
                use crate::titles::{Align, Animation};
                object(
                    json!({
                        "text": text("The text."),
                        "sticker": {"enum": names(&crate::stickers::Sticker::ALL), "description": "A ready-made sticker instead of text."},
                        "start": num("Timeline seconds (default: the playhead)."),
                        "end": num("Timeline seconds (default: start + the template's length, or 3 s)."),
                        "template": {"description": "Template index or name.", "type": ["integer", "string"]},
                        "fields": {
                            "type": "object",
                            "additionalProperties": true,
                            "properties": {
                                "animation": {"enum": names(&Animation::ALL)},
                                "font": {"enum": names(&FontChoice::ALL)},
                                "align": {"enum": names(&[Align::Left, Align::Center, Align::Right])},
                            }
                        },
                    }),
                    &[],
                )
            },
            read_only: false,
            destructive: false,
            run: add_title,
        },
        Tool {
            name: "update_title",
            description: "Changes a title or image overlay. `patch` holds only the fields to \
                change (same names as in get_project_state's titles, e.g. text, start, end, pos, \
                size, color, animation, font, anim).",
            schema: || {
                object(
                    json!({"id": int("Title id."), "patch": patch("Fields to change.")}),
                    &["id", "patch"],
                )
            },
            read_only: false,
            destructive: false,
            run: |ui, a| {
                let id = req_u64(a, "id")?;
                let p = req_patch(a)?;
                json(ui.edit(move |app| {
                    let i = title_index(app, id)?;
                    let mut t: crate::titles::Title = patch_value(&app.project.titles[i], &p)?;
                    if !(t.start.is_finite() && t.end.is_finite()) {
                        bail!("start and end must be numbers");
                    }
                    t.id = id;
                    crate::project_file::sanitize_title(&mut t);
                    app.project.titles[i] = t;
                    app.project.touch();
                    ok()
                }))
            },
        },
        // ----- picture-in-picture -----
        Tool {
            name: "update_pip",
            description: "Changes a picture-in-picture. `patch` holds only the fields to change \
                (same names as `edits` in get_project_state): start (timeline seconds), track \
                (overlay track; higher is drawn on top; if taken at that time, the next free \
                track above), fill (true: covers the whole frame like a main clip, for \
                B-roll; cropped by clip.framing; size, pos, shape and border are then ignored), \
                pos [x,y] \
                0..1 (centre), size (fraction of frame width), shape, border, border_color, \
                volume_db, anim (keyframes), and clip fields (in_s, out_s, speed, muted, rotation, \
                framing, grade, effects) under `clip`.",
            schema: || {
                object(
                    json!({
                        "id": int("PiP id."),
                        "patch": {"type": "object", "additionalProperties": true, "properties": {
                            "shape": {"enum": names(&crate::pip::Shape::ALL)}}},
                    }),
                    &["id", "patch"],
                )
            },
            read_only: false,
            destructive: false,
            run: |ui, a| {
                let id = req_u64(a, "id")?;
                let p = req_patch(a)?;
                json(ui.edit(move |app| {
                    let i = pip_index(app, id)?;
                    crate::project_file::patch_pip(&mut app.project.pips[i], &p)?;
                    app.project.clear_pip(id);
                    refresh(app);
                    ok()
                }))
            },
        },
        // ----- music -----
        Tool {
            name: "update_music",
            description: "Changes the background music: offset (seconds into the file where it \
                starts), volume_db, duck (0..1, lowered under speech), fade_in, fade_out, looped. \
                Add music with add_to_timeline role music.",
            schema: || object(json!({"patch": patch("Fields to change.")}), &["patch"]),
            read_only: false,
            destructive: false,
            run: |ui, a| {
                let p = req_patch(a)?;
                json(ui.edit(move |app| {
                    let cur = app.project.music.as_ref().context("there is no music")?;
                    let mut m: crate::media::music::Music = patch_value(cur, &p)?;
                    m.path = cur.path.clone();
                    m.duration = cur.duration;
                    m.offset = if m.offset.is_finite() {
                        m.offset.clamp(0.0, m.duration)
                    } else {
                        0.0
                    };
                    let fade = |v: f32| {
                        if v.is_finite() {
                            v.clamp(0.0, 10.0)
                        } else {
                            0.0
                        }
                    };
                    m.fade_in = fade(m.fade_in);
                    m.fade_out = fade(m.fade_out);
                    m.volume_db = if m.volume_db.is_finite() {
                        m.volume_db.clamp(-40.0, 12.0)
                    } else {
                        -10.0
                    };
                    m.duck = if m.duck.is_finite() {
                        m.duck.clamp(0.0, 1.0)
                    } else {
                        0.7
                    };
                    app.project.music = Some(m);
                    app.project.touch();
                    ok()
                }))
            },
        },
        Tool {
            name: "remove_music",
            description: "Removes the background music.",
            schema: none,
            read_only: false,
            destructive: false,
            run: |ui, _| {
                json(ui.edit(|app| {
                    app.project.music = None;
                    app.project.touch();
                    ok()
                }))
            },
        },
        Tool {
            name: "music_to_speech",
            description: "Turns the background music track into a speech take (so it gets subtitles).",
            schema: none,
            read_only: false,
            destructive: false,
            run: |ui, _| {
                json(ui.edit(|app| {
                    let id = app.project.music_to_speech().context("there is no music")?;
                    Ok(json!({"ok": true, "take_id": id}))
                }))
            },
        },
        // ----- sound effects -----
        Tool {
            name: "add_sound_effect",
            description: "Adds a short sound at timeline time `t` (default: the playhead): a built-in \
                one (`sound`: whoosh, pop, ding, riser…) or the user's own audio file (`path`). Its \
                accent falls on `t` (a whoosh starts a little earlier so it peaks there).",
            schema: || {
                object(
                    json!({
                        "sound": {"enum": names(&crate::sfx::Sound::ALL)},
                        "path": text("Absolute path of an audio file, instead of `sound`."),
                        "t": num("Timeline seconds."),
                        "volume_db": num("-30..12. Default -6 for built-in sounds, 0 for files."),
                    }),
                    &[],
                )
            },
            read_only: false,
            destructive: false,
            run: |ui, a| {
                use crate::sfx::{Sfx, Sound};
                let t = opt_f64(a, "t")?;
                let volume = opt_f64(a, "volume_db")?;
                let sound: Option<Sound> = match a.get("sound") {
                    None | Some(Value::Null) => None,
                    Some(v) => Some(parse(v, "sound")?),
                };
                let file = match opt_str(a, "path")? {
                    Some(p) => {
                        let p = existing_path(p)?;
                        let d = crate::media::music::probe_audio(&p)?;
                        Some((p, d))
                    }
                    None => None,
                };
                json(ui.edit(move |app| {
                    if app.project.clips.is_empty() {
                        bail!("the timeline is empty: add a video first");
                    }
                    let t = t.unwrap_or(app.playhead);
                    let mut s = match (sound, file) {
                        (Some(s), None) => Sfx::built_in(s, t - s.accent()),
                        (None, Some((p, d))) => Sfx::from_file(p, d, t),
                        _ => bail!("give either `sound` or `path`"),
                    };
                    if let Some(v) = volume {
                        s.volume_db = v as f32;
                    }
                    s.sanitize();
                    let start = s.start;
                    let id = app.project.add_sfx(s);
                    Ok(json!({"ok": true, "id": id, "start": start}))
                }))
            },
        },
        Tool {
            name: "update_sound_effect",
            description: "Changes a sound effect: start (timeline seconds) or volume_db (-30..12).",
            schema: || {
                object(
                    json!({"id": int("Sound effect id."), "start": num("Timeline seconds."), "volume_db": num("-30..12.")}),
                    &["id"],
                )
            },
            read_only: false,
            destructive: false,
            run: |ui, a| {
                let id = req_u64(a, "id")?;
                let start = opt_f64(a, "start")?;
                let volume = opt_f64(a, "volume_db")?;
                json(ui.edit(move |app| {
                    let i = sfx_index(app, id)?;
                    let s = &mut app.project.sfx[i];
                    s.start = start.unwrap_or(s.start);
                    s.volume_db = volume.map_or(s.volume_db, |v| v as f32);
                    s.sanitize();
                    app.project.touch();
                    ok()
                }))
            },
        },
        Tool {
            name: "add_matching_sounds",
            description: "Puts fitting sound effects on the edit in one step: a fitting sound (whoosh, swish, impact, glitch) on each \
                transition, a pop on each text, and matching sounds on PunchIn, Flash and Glitch \
                effects that have a set time. Places that already have a sound are skipped.",
            schema: none,
            read_only: false,
            destructive: false,
            run: |ui, _| {
                json(ui.edit(|app| {
                    let n = app.project.add_matching_sfx();
                    Ok(json!({"ok": true, "added": n}))
                }))
            },
        },
        // ----- speech takes -----
        Tool {
            name: "update_voiceover",
            description: "Changes a speech take: start (timeline seconds), offset (seconds trimmed \
                from the file's front), duration (seconds played), volume_db, enhance.",
            schema: || {
                object(
                    json!({"id": int("Take id."), "patch": patch("Fields to change.")}),
                    &["id", "patch"],
                )
            },
            read_only: false,
            destructive: false,
            run: |ui, a| {
                let id = req_u64(a, "id")?;
                let p = req_patch(a)?;
                json(ui.edit(move |app| {
                    let i = take_index(app, id)?;
                    let cur = &app.project.voiceovers[i];
                    let mut v: crate::voiceover::Voiceover = patch_value(cur, &p)?;
                    if !(v.start.is_finite() && v.duration.is_finite()) {
                        bail!("start and duration must be numbers");
                    }
                    v.id = cur.id;
                    v.path = cur.path.clone();
                    v.file_len = cur.file_len;
                    v.analysis = cur.analysis.clone();
                    v.caption_job = cur.caption_job.clone();
                    crate::project_file::sanitize_voiceover(&mut v);
                    let max = (v.file_len() - v.offset).max(0.1);
                    v.duration = v.duration.clamp(0.1, max);
                    app.project.voiceovers[i] = v;
                    app.project.touch();
                    ok()
                }))
            },
        },
        Tool {
            name: "sync_take",
            description: "Lines a speech take up with the clips' own sound (background job; see get_jobs).",
            schema: || object(json!({"id": int("Take id.")}), &["id"]),
            read_only: false,
            destructive: false,
            run: |ui, a| {
                let id = req_u64(a, "id")?;
                json(ui.edit(move |app| {
                    take_index(app, id)?;
                    if app.sync_job.is_some() {
                        bail!("an audio sync is already running");
                    }
                    app.sync_take(id);
                    Ok(json!({"ok": true, "started": true}))
                }))
            },
        },
        Tool {
            name: "start_recording",
            description: "Starts recording a voiceover from the microphone at the playhead while \
                the timeline plays. Stop with stop_recording.",
            schema: none,
            read_only: false,
            destructive: false,
            run: |ui, _| {
                json(ui.edit(|app| {
                    report(app, EditorApp::start_recording)?;
                    if app.recorder.is_none() {
                        bail!("recording didn't start (is the timeline empty?)");
                    }
                    Ok(json!({"ok": true, "recording": true}))
                }))
            },
        },
        Tool {
            name: "stop_recording",
            description: "Stops the voiceover recording and places the take.",
            schema: none,
            read_only: false,
            destructive: false,
            run: |ui, _| {
                json(ui.edit(|app| {
                    if app.recorder.is_none() {
                        bail!("not recording");
                    }
                    report(app, EditorApp::pause)?;
                    Ok(json!({"ok": true, "take_id": app.selected_voiceover}))
                }))
            },
        },
        // ----- subtitles -----
        Tool {
            name: "generate_captions",
            description: "Creates subtitles with speech recognition (background job; the model \
                is downloaded once, ~550 MB). Default: the whole project, from `source`. Or only \
                `clip_ids`, or one speech take `take_id`. `verbatim` keeps filler words.",
            schema: || {
                object(
                    json!({
                        "source": {"enum": ["Auto", "Speech", "Video", "Both"], "description": "Auto: speech takes if any, else the clips' sound."},
                        "clip_ids": {"type": "array", "items": {"type": "integer"}},
                        "take_id": int("A speech take."),
                        "verbatim": boolean("Keep hesitations (um, uh)."),
                        "language": {"enum": names(&[crate::subtitles::Language::Auto, crate::subtitles::Language::English, crate::subtitles::Language::Turkish])},
                    }),
                    &[],
                )
            },
            read_only: false,
            destructive: false,
            run: |ui, a| {
                use crate::project::CaptionSource;
                let source = match opt_str(a, "source")? {
                    None | Some("Auto") => CaptionSource::Auto,
                    Some("Speech") => CaptionSource::Speech,
                    Some("Video") => CaptionSource::Video,
                    Some("Both") => CaptionSource::Both,
                    Some(s) => bail!("unknown source {s}"),
                };
                let clip_ids = opt_ids(a, "clip_ids")?;
                let take = opt_u64(a, "take_id")?;
                let verbatim = opt_bool(a, "verbatim")?.unwrap_or(false);
                let language: Option<crate::subtitles::Language> = a
                    .get("language")
                    .filter(|v| !v.is_null())
                    .map(|v| parse(v, "language"))
                    .transpose()?;
                json(ui.edit(move |app| {
                    if app.caption_run.is_some() {
                        bail!("subtitles are already being made; see get_jobs");
                    }
                    if let Some(l) = language {
                        app.project.caption_style.language = l;
                    }
                    let ctx = app.ctx.clone();
                    report(app, |app| match (take, clip_ids) {
                        (Some(id), _) => app.transcribe_voiceover(id),
                        (None, Some(ids)) => app.start_captions(&ctx, &ids, verbatim),
                        (None, None) => {
                            app.caption_source = source;
                            app.start_project_captions(&ctx);
                        }
                    })?;
                    Ok(json!({"ok": true, "started": app.caption_run.is_some(), "message": message(app)}))
                }))
            },
        },
        Tool {
            name: "cancel_captions",
            description: "Stops making subtitles.",
            schema: none,
            read_only: false,
            destructive: false,
            run: |ui, _| {
                json(ui.edit(|app| {
                    app.cancel_captions();
                    ok()
                }))
            },
        },
        Tool {
            name: "get_captions",
            description: "Subtitles of one clip or speech take (with indexes for edit_caption; \
                times in the item's source seconds), or without arguments all subtitles in \
                timeline time. A bilingual subtitle also has its `translation`.",
            schema: || {
                object(
                    json!({"kind": kind_schema(&["clip", "take"]), "id": int("Item id.")}),
                    &[],
                )
            },
            read_only: true,
            destructive: false,
            run: |ui, a| {
                let kind = opt_str(a, "kind")?.unwrap_or("clip").to_string();
                let id = opt_u64(a, "id")?;
                json(ui.read(move |app| {
                    let p = &app.project;
                    Ok(match (id, kind.as_str()) {
                        (None, _) => p
                            .timeline_captions_bilingual()
                            .into_iter()
                            .map(|(s, e, t, tr)| match tr {
                                Some(tr) => {
                                    json!({"start": s, "end": e, "text": t, "translation": tr})
                                }
                                None => json!({"start": s, "end": e, "text": t}),
                            })
                            .collect(),
                        (Some(id), "clip") => {
                            state::captions_json(&p.clips[clip_index(app, id)?].captions)
                        }
                        (Some(id), "take") => {
                            state::captions_json(&p.voiceovers[take_index(app, id)?].captions)
                        }
                        (_, k) => bail!("unknown kind {k}"),
                    })
                }))
            },
        },
        Tool {
            name: "edit_caption",
            description: "Changes the words and/or the translation (second-language line) of \
                one subtitle (index from get_captions). Empty text removes the subtitle; an \
                empty translation removes the translation.",
            schema: || {
                object(
                    json!({"kind": kind_schema(&["clip", "take"]), "id": int("Item id."), "index": int("Caption index."), "text": text("New text (timing is kept)."), "translation": text("Second-language line shown under it when the style is bilingual.")}),
                    &["kind", "id", "index"],
                )
            },
            read_only: false,
            destructive: false,
            run: |ui, a| {
                let kind = req_str(a, "kind")?.to_string();
                let id = req_u64(a, "id")?;
                let index = req_u64(a, "index")? as usize;
                let new_text = opt_str(a, "text")?.map(str::to_string);
                let translation = opt_str(a, "translation")?.map(|t| t.trim().to_string());
                if new_text.is_none() && translation.is_none() {
                    bail!("give `text` and/or `translation`");
                }
                json(ui.edit(move |app| {
                    let caps = match kind.as_str() {
                        "clip" => {
                            let i = clip_index(app, id)?;
                            &mut app.project.clips[i].captions
                        }
                        "take" => {
                            let i = take_index(app, id)?;
                            &mut app.project.voiceovers[i].captions
                        }
                        k => bail!("unknown kind {k}"),
                    };
                    if index >= caps.len() {
                        bail!("no caption {index} (there are {})", caps.len());
                    }
                    if let Some(t) = translation {
                        caps[index].translation = (!t.is_empty()).then_some(t);
                    }
                    match &new_text {
                        Some(t) if t.trim().is_empty() => {
                            caps.remove(index);
                        }
                        Some(t) => caps[index].set_text(t),
                        None => {}
                    }
                    app.project.touch();
                    ok()
                }))
            },
        },
        Tool {
            name: "update_caption_style",
            description: "Changes how subtitles look (same fields as caption_style in \
                get_project_state: mode (Line, Highlight = spoken word coloured, Box = spoken word on \
                a box in the highlight colour), reveal, words_shown (at most this many words on \
                screen at once, 1..4 suits short vertical videos; 0 = whole line), background \
                ([r,g,b,a] box behind the subtitle, alpha 0 = none), text/highlight/outline colours, size, position, \
                offset (fine vertical shift as a fraction of the video height, + is down), \
                uppercase, language, font). Bilingual subtitles: bilingual (true shows each \
                subtitle's translation as a second line), secondary_text (its RGBA colour, \
                e.g. [255,214,10,255] yellow), secondary_size (its size relative to size, \
                0.3..1.5, e.g. 0.7) and secondary_uppercase. Colours are [r,g,b,a] 0..255. \
                `template` applies a ready-made look first (index from `caption_templates` in \
                list_options), keeping position, language and bilingual settings; \
                `patch` then changes single fields.",
            schema: || {
                use crate::subtitles::style::Position;
                object(
                    json!({"template": {"type": "integer", "minimum": 0, "description": "Index of a ready-made look."}, "patch": {"type": "object", "additionalProperties": true, "properties": {
                        "mode": {"enum": names(&crate::subtitles::style::Mode::ALL)},
                        "words_shown": {"type": "integer", "minimum": 0, "maximum": 20},
                        "position": {"enum": names(&Position::ALL)},
                        "font": {"enum": names(&crate::fonts::FontChoice::ALL)},
                        "bilingual": {"type": "boolean"},
                        "secondary_text": {"type": "array", "items": {"type": "integer", "minimum": 0, "maximum": 255}, "minItems": 4, "maxItems": 4},
                        "secondary_size": {"type": "number", "minimum": 0.3, "maximum": 1.5},
                        "secondary_uppercase": {"type": "boolean"}}}}),
                    &[],
                )
            },
            read_only: false,
            destructive: false,
            run: |ui, a| {
                let look = match opt_u64(a, "template")? {
                    Some(i) => Some(
                        crate::subtitles::style::templates()
                            .into_iter()
                            .nth(i as usize)
                            .ok_or_else(|| anyhow!("there is no subtitle look {i}"))?
                            .1,
                    ),
                    None => None,
                };
                let p = if look.is_some() && a.get("patch").is_none_or(Value::is_null) {
                    json!({})
                } else {
                    req_patch(a)?
                };
                json(ui.edit(move |app| {
                    let mut style = app.project.caption_style.clone();
                    if let Some(look) = &look {
                        style.apply_look(look);
                    }
                    let style = patch_value(&style, &p)?;
                    if style.words_shown > 20 {
                        bail!("words_shown must be 0..20");
                    }
                    if !(0.3..=1.5).contains(&style.secondary_size) {
                        bail!("secondary_size must be 0.3..1.5");
                    }
                    app.project.caption_style = style;
                    app.project.touch();
                    ok()
                }))
            },
        },
        Tool {
            name: "export_srt",
            description: "Writes all subtitles (timeline time) to a SubRip .srt file. With \
                `bilingual` (default: the caption style's), each translation is the cue's second line.",
            schema: || {
                object(
                    json!({"path": text("Absolute path of the .srt file."), "bilingual": boolean("Put translations on a second line.")}),
                    &["path"],
                )
            },
            read_only: true,
            destructive: true,
            run: |ui, a| {
                let path = abs_path(req_str(a, "path")?)?;
                let bilingual = opt_bool(a, "bilingual")?;
                json(ui.read(move |app| {
                    let bilingual = bilingual.unwrap_or(app.project.caption_style.bilingual);
                    report(app, |app| app.write_srt_with(&path, bilingual))?;
                    Ok(json!({"ok": true, "file": path}))
                }))
            },
        },
        Tool {
            name: "import_srt",
            description: "Loads a SubRip .srt or WebVTT .vtt file as the project's subtitles \
                (timeline time), replacing the existing ones. Each cue goes onto the clips it \
                plays over; cues after the end of the timeline are left out. With `bilingual`, \
                a cue's first line is its text and the next lines its translation (and the \
                style is switched to bilingual).",
            schema: || {
                object(
                    json!({"path": text("Absolute path of the .srt or .vtt file."), "bilingual": boolean("Two-line cues: line 1 text, line 2 translation.")}),
                    &["path"],
                )
            },
            read_only: false,
            destructive: true,
            run: |ui, a| {
                let path = abs_path(req_str(a, "path")?)?;
                let bilingual = opt_bool(a, "bilingual")?.unwrap_or(false);
                json(ui.edit(move |app| {
                    report(app, |app| app.import_subtitle_file_with(&path, bilingual))
                }))
            },
        },
        Tool {
            name: "align_script",
            description: "Puts your script's exact words on the subtitles, timed by speech \
                recognition. Run generate_captions first (and wait_for_jobs): its recognised \
                words give the timing; this replaces their text with the script's (misheard, \
                missing and extra words are lined up). Give `script` as text, one subtitle per \
                line, optionally `Hello world | Merhaba` for a translation (bilingual \
                subtitles), or `lines` as a list. With per_line false the words are grouped into \
                subtitles automatically (translations are then ignored). Default: every clip and \
                speech take with subtitles; or one item with kind and id. Undoable.",
            schema: || {
                object(
                    json!({
                        "script": text("The script: one subtitle per line; `text | translation` adds a second-language line."),
                        "lines": {"type": "array", "description": "Instead of script: one entry per subtitle, a string or {text, translation}.", "items": {"anyOf": [
                            {"type": "string"},
                            {"type": "object", "properties": {"text": {"type": "string"}, "translation": {"type": "string"}}, "required": ["text"]}]}},
                        "per_line": boolean("Each line is one subtitle (default true)."),
                        "bilingual": boolean("Show translations (default: true when any line has one)."),
                        "kind": kind_schema(&["clip", "take"]),
                        "id": int("Only this clip or speech take."),
                    }),
                    &[],
                )
            },
            read_only: false,
            destructive: false,
            run: |ui, a| {
                use crate::subtitles::align::{Owner, ScriptLine, parse_lines};
                let lines: Vec<ScriptLine> = match (opt_str(a, "script")?, a.get("lines")) {
                    (Some(s), None | Some(Value::Null)) => parse_lines(s),
                    (None, Some(Value::Array(items))) => items
                        .iter()
                        .map(|v| match v {
                            Value::String(t) => Ok(ScriptLine {
                                text: t.trim().into(),
                                translation: None,
                            }),
                            Value::Object(o) => Ok(ScriptLine {
                                text: o
                                    .get("text")
                                    .and_then(Value::as_str)
                                    .context("each line needs `text`")?
                                    .trim()
                                    .into(),
                                translation: o
                                    .get("translation")
                                    .and_then(Value::as_str)
                                    .map(str::trim)
                                    .filter(|t| !t.is_empty())
                                    .map(String::from),
                            }),
                            _ => bail!("each line is a string or {{text, translation}}"),
                        })
                        .collect::<Result<_>>()?,
                    (Some(_), Some(_)) => bail!("give `script` or `lines`, not both"),
                    _ => bail!("give `script` (text) or `lines` (a list)"),
                };
                let lines: Vec<ScriptLine> =
                    lines.into_iter().filter(|l| !l.text.is_empty()).collect();
                let per_line = opt_bool(a, "per_line")?.unwrap_or(true);
                let has_translation = per_line && lines.iter().any(|l| l.translation.is_some());
                let bilingual = opt_bool(a, "bilingual")?.unwrap_or(has_translation);
                let kind = opt_str(a, "kind")?.map(str::to_string);
                let id = opt_u64(a, "id")?;
                json(ui.edit(move |app| {
                    if app.caption_run.is_some() {
                        bail!("subtitles are still being made; wait_for_jobs first");
                    }
                    let only = match (kind.as_deref(), id) {
                        (_, None) => None,
                        (Some("take"), Some(id)) => Some(Owner::Take(take_index(app, id)?)),
                        (None | Some("clip"), Some(id)) => Some(Owner::Clip(clip_index(app, id)?)),
                        (Some(k), _) => bail!("unknown kind {k}"),
                    };
                    let r = app
                        .project
                        .align_script(&lines, per_line, only)
                        .map_err(|e| anyhow!(e))?;
                    app.project.caption_style.bilingual = bilingual;
                    app.project.touch();
                    let share = r.matched as f64 / r.words.max(1) as f64;
                    let mut out = json!({
                        "ok": true,
                        "captions": r.captions,
                        "script_words": r.words,
                        "matched_words": r.matched,
                        "recognised_words": r.heard,
                        "bilingual": bilingual,
                    });
                    if share < 0.6 {
                        out["warning"] = json!(format!(
                            "only {:.0} % of the script's words were heard; check the result with get_captions and render_frame",
                            share * 100.0
                        ));
                    }
                    Ok(out)
                }))
            },
        },
        // ----- auto-cut -----
        Tool {
            name: "auto_cut",
            description: "Cuts out pauses (and optionally filler words) from clips using speech \
                recognition and sound analysis (background job). Default: every clip.",
            schema: || {
                object(
                    json!({
                        "clip_ids": {"type": "array", "items": {"type": "integer"}},
                        "min_silence": num("Pauses longer than this many seconds are cut (default 0.6)."),
                        "padding": num("Seconds kept before and after speech (default 0.12)."),
                        "remove_fillers": boolean("Also cut um/uh."),
                    }),
                    &[],
                )
            },
            read_only: false,
            destructive: false,
            run: |ui, a| {
                let ids = opt_ids(a, "clip_ids")?;
                let min_silence = opt_f64(a, "min_silence")?;
                let padding = opt_f64(a, "padding")?;
                let fillers = opt_bool(a, "remove_fillers")?;
                json(ui.edit(move |app| {
                    if app.autocut.is_some() {
                        bail!("auto-cut is already running; see get_jobs");
                    }
                    let o = &mut app.autocut_opts;
                    if let Some(v) = min_silence {
                        o.min_silence = v.clamp(0.1, 10.0);
                    }
                    if let Some(v) = padding {
                        o.padding = v.clamp(0.0, 2.0);
                    }
                    if let Some(v) = fillers {
                        o.remove_fillers = v;
                    }
                    let ids = match ids {
                        Some(ids) => {
                            for id in &ids {
                                clip_index(app, *id)?;
                            }
                            ids
                        }
                        None => app.project.clips.iter().map(|c| c.id).collect(),
                    };
                    let ctx = app.ctx.clone();
                    report(app, |app| app.auto_cut(&ctx, &ids))
                }))
            },
        },
        // ----- export -----
        Tool {
            name: "update_export_settings",
            description: "Export settings: a `preset` (WhatsApp, Social, YouTube) and/or a `patch` \
                of resolution, quality, frame_rate, codec (H264 = MP4, Hevc = smaller MP4, Gif), \
                crf (constant quality 0..51 on x264's scale, e.g. 20; overrides quality; null = \
                use quality) and loudness_lufs (e.g. -14 for YouTube: the sound is measured in a \
                first pass and normalised with ffmpeg loudnorm in the second, true peak -1.5 \
                dBTP; null = off). A preset resets crf and loudness_lufs unless the patch sets them.",
            schema: || {
                use crate::media::export_settings::{Codec, FrameRate, Quality, Resolution};
                object(
                    json!({
                        "preset": {"enum": ["WhatsApp", "Social", "YouTube"]},
                        "patch": {"type": "object", "properties": {
                            "resolution": {"enum": names(&Resolution::ALL)},
                            "quality": {"enum": names(&Quality::ALL)},
                            "frame_rate": {"enum": names(&FrameRate::ALL)},
                            "codec": {"enum": names(&Codec::ALL)},
                            "crf": {"type": ["integer", "null"], "minimum": 0, "maximum": 51},
                            "loudness_lufs": {"type": ["integer", "null"], "minimum": -40, "maximum": -5}}},
                    }),
                    &[],
                )
            },
            read_only: false,
            destructive: false,
            run: |ui, a| {
                use crate::media::export_settings::Preset;
                let preset = match opt_str(a, "preset")? {
                    None => None,
                    Some("WhatsApp") => Some(Preset::WhatsApp),
                    Some("Social") => Some(Preset::Social),
                    Some("YouTube") => Some(Preset::YouTube),
                    Some(p) => bail!("unknown preset {p}"),
                };
                let p = a.get("patch").cloned().filter(|v| !v.is_null());
                json(ui.edit(move |app| {
                    let mut s = preset.map_or(app.project.export, Preset::settings);
                    if let Some(p) = &p {
                        s = patch_value(&s, p)?;
                    }
                    s.validate().map_err(|e| anyhow!(e))?;
                    app.project.export = s;
                    Ok(json!({"ok": true, "export_settings": s}))
                }))
            },
        },
        Tool {
            name: "export_video",
            description: "Exports the timeline to a video file with the export settings \
                (background job; follow it with get_jobs or wait_for_jobs). The file extension \
                is set from the codec.",
            schema: || {
                object(
                    json!({
                        "path": text("Absolute path of the output file."),
                        "overwrite": boolean("Replace the file if it exists."),
                    }),
                    &["path"],
                )
            },
            read_only: false,
            destructive: true,
            run: |ui, a| {
                let path = abs_path(req_str(a, "path")?)?;
                let overwrite = opt_bool(a, "overwrite")?.unwrap_or(false);
                json(ui.read(move |app| {
                    let mut path = path;
                    path.set_extension(app.project.export.codec.extension());
                    if path.exists() && !overwrite {
                        bail!(
                            "{} exists; pass overwrite: true to replace it",
                            path.display()
                        );
                    }
                    if path.parent().is_none_or(|d| !d.is_dir()) {
                        bail!("the folder for {} doesn't exist", path.display());
                    }
                    app.export_to(path.clone()).map_err(|e| anyhow!(e))?;
                    Ok(json!({"ok": true, "file": path, "started": true}))
                }))
            },
        },
        Tool {
            name: "cancel_export",
            description: "Stops a running export.",
            schema: none,
            read_only: false,
            destructive: false,
            run: |ui, _| {
                json(ui.read(|app| {
                    let job = app.export.take().context("no export is running")?;
                    job.cancel();
                    ok()
                }))
            },
        },
        // ----- jobs and looking -----
        Tool {
            name: "get_jobs",
            description: "Background work: export, subtitles (and model download), auto-cut, \
                audio sync, reversed copies, audio analysis, recording. `busy` is true while any runs.",
            schema: none,
            read_only: true,
            destructive: false,
            run: |ui, _| json(ui.read(|app| Ok(state::jobs(app)))),
        },
        Tool {
            name: "wait_for_jobs",
            description: "Waits until no background job runs (or `timeout_s` passes, default 60, \
                at most 300), then returns get_jobs.",
            schema: || object(json!({"timeout_s": num("Seconds to wait at most.")}), &[]),
            read_only: true,
            destructive: false,
            run: |ui, a| {
                let timeout = opt_f64(a, "timeout_s")?.unwrap_or(60.0).clamp(1.0, 300.0);
                let started = Instant::now();
                loop {
                    let mut jobs = ui.read(|app| Ok(state::jobs(app)))?;
                    let busy = jobs["busy"].as_bool().unwrap_or(false);
                    if !busy || started.elapsed().as_secs_f64() >= timeout {
                        jobs["timed_out"] = json!(busy);
                        return Ok(Output::Json(jobs));
                    }
                    std::thread::sleep(Duration::from_millis(500));
                }
            },
        },
        Tool {
            name: "render_frame",
            description: "A picture of the video at timeline time `t` (default: the playhead), \
                rendered exactly as the export would (titles, subtitles, PiPs, effects).",
            schema: || {
                object(
                    json!({
                        "t": num("Timeline seconds."),
                        "max_width": {"type": "integer", "minimum": 64, "maximum": 1920, "description": "Largest width in pixels (default 960)."},
                    }),
                    &[],
                )
            },
            read_only: true,
            destructive: false,
            run: |ui, a| {
                let t = opt_f64(a, "t")?;
                let width = opt_u64(a, "max_width")?.unwrap_or(960).clamp(64, 1920) as u32;
                let (tx, rx) = crossbeam_channel::bounded(1);
                ui.read(move |app| {
                    let _ = tx.send((app.playable_project(), t.unwrap_or(app.playhead)));
                    Ok(Value::Null)
                })?;
                let (project, t) = rx.recv().context("the editor didn't send the project")?;
                let png = super::render::frame_png(&project, t, width)?;
                Ok(Output::Image {
                    png,
                    note: json!({"t": t, "duration": project.duration()}),
                })
            },
        },
    ]
}

pub(super) fn state_edits(c: &crate::project::Clip) -> Value {
    let mut v = crate::project_file::clip_edits_json(c);
    if let Some(o) = v.as_object_mut() {
        o.remove("captions");
        o.remove("path");
    }
    v
}

pub(super) fn add_to_timeline(ui: &Ui, a: &Value) -> Result<Output> {
    use crate::media_bin::{Kind, kind_of};
    let files = req_paths(a, "paths")?;
    let role = req_str(a, "role")?.to_string();
    let index = opt_u64(a, "index")?.map(|i| i as usize);
    let start = opt_f64(a, "start")?;
    let end = opt_f64(a, "end")?;
    let track = opt_u64(a, "track")?.unwrap_or(0).min(99) as u32;
    let name = |p: &Path| p.display().to_string();
    // Read the files here, off the UI thread.
    enum Read {
        Media(Vec<(PathBuf, crate::media::probe::MediaInfo)>),
        Audio(Vec<(PathBuf, f64)>),
        Images(Vec<PathBuf>),
    }
    let read = match role.as_str() {
        "video" | "pip" => Read::Media(
            files
                .iter()
                .map(|p| {
                    if kind_of(p) == Some(Kind::Audio) || kind_of(p).is_none() {
                        bail!("{} isn't a video or photo", name(p));
                    }
                    let info = crate::media::probe::probe(p)
                        .with_context(|| format!("couldn't read {}", name(p)))?;
                    Ok((p.clone(), info))
                })
                .collect::<Result<_>>()?,
        ),
        "speech" | "music" => {
            if role == "music" && files.len() != 1 {
                bail!("music takes one file");
            }
            Read::Audio(
                files
                    .iter()
                    .map(|p| {
                        let d = crate::media::music::probe_audio(p)
                            .with_context(|| format!("couldn't read the sound of {}", name(p)))?;
                        Ok((p.clone(), d))
                    })
                    .collect::<Result<_>>()?,
            )
        }
        "overlay" => {
            for p in &files {
                if kind_of(p) != Some(Kind::Image) {
                    bail!("{} isn't an image", name(p));
                }
            }
            Read::Images(files.clone())
        }
        r => bail!("unknown role {r}"),
    };
    json(ui.edit(move |app| {
        app.project.add_media(&files);
        for f in &files {
            app.media_cache.request(&app.ctx.clone(), f);
        }
        let t0 = start.unwrap_or(app.playhead).max(0.0);
        let mut ids = Vec::new();
        match (role.as_str(), read) {
            ("video", Read::Media(items)) => {
                let first = index
                    .unwrap_or(app.project.clips.len())
                    .min(app.project.clips.len());
                for (pos, (path, info)) in (first..).zip(items) {
                    app.project.insert(pos, path, info);
                    ids.push(app.project.clips[pos].id);
                }
                app.selected = ids.last().copied();
                app.selected_pip = None;
            }
            ("pip", Read::Media(items)) => {
                let mut t = t0.min((app.project.duration() - crate::project::MIN_LEN).max(0.0));
                for (path, info) in items {
                    let id = app.project.add_pip_on(path, info, t, track);
                    t = app.project.pips[pip_index(app, id)?].end();
                    ids.push(id);
                }
                app.selected_pip = ids.last().copied();
            }
            ("speech", Read::Audio(items)) => {
                let mut t = t0;
                for (path, duration) in items {
                    let id = app.project.add_voiceover(crate::voiceover::Voiceover {
                        path,
                        start: t,
                        duration,
                        file_len: duration,
                        ..Default::default()
                    });
                    t += duration;
                    ids.push(id);
                }
                app.selected_voiceover = ids.last().copied();
            }
            ("music", Read::Audio(mut items)) => {
                let (path, duration) = items.remove(0);
                let mut m = app.project.music.take().unwrap_or_default();
                m.path = path;
                m.duration = duration;
                m.offset = 0.0;
                app.project.music = Some(m);
            }
            ("overlay", Read::Images(items)) => {
                for path in items {
                    let end = end
                        .unwrap_or(app.project.duration())
                        .max(t0 + crate::titles::MIN_LEN);
                    let id = app
                        .project
                        .add_title(crate::titles::Title::image(path, t0, end));
                    ids.push(id);
                }
                app.selected_title = ids.last().copied();
            }
            _ => unreachable!("read matches the role"),
        }
        refresh(app);
        Ok(json!({"ok": true, "ids": ids, "duration": app.project.duration()}))
    }))
}

pub(super) fn add_title(ui: &Ui, a: &Value) -> Result<Output> {
    let start = opt_f64(a, "start")?;
    let end = opt_f64(a, "end")?;
    let text_arg = opt_str(a, "text")?.map(String::from);
    let fields = a.get("fields").cloned().filter(|v| !v.is_null());
    let (mut title, len) = match a.get("template") {
        _ if let Some(s) = a.get("sticker").filter(|v| !v.is_null()) => {
            let kind = parse(s, "sticker")?;
            // Sized for the frame below, unless `fields` sets a size.
            (crate::titles::Title::sticker(kind, true), 3.0)
        }
        None | Some(Value::Null) => (crate::titles::Title::default(), 3.0),
        Some(v) => {
            let all = crate::titles::templates();
            let found = match (v.as_u64(), v.as_str()) {
                (Some(i), _) => all.into_iter().nth(i as usize),
                (_, Some(n)) => all
                    .into_iter()
                    .find(|(name, ..)| name.eq_ignore_ascii_case(n)),
                _ => None,
            };
            let (_, len, t) = found.context("no such template; see list_title_templates")?;
            (t, len)
        }
    };
    if let Some(f) = &fields {
        title = patch_value(&title, f)?;
    }
    if let Some(t) = text_arg {
        title.text = t;
    }
    let sized = fields.as_ref().is_some_and(|f| f.get("size").is_some());
    json(ui.edit(move |app| {
        if let Some(kind) = title.sticker.filter(|_| !sized) {
            title.size = crate::titles::Title::sticker(kind, app.is_portrait()).size;
        }
        let s = start.unwrap_or(app.playhead).max(0.0);
        title.start = s;
        title.end = end.unwrap_or(s + len);
        crate::project_file::sanitize_title(&mut title);
        let id = app.project.add_title(title);
        app.selected_title = Some(id);
        app.inspector_tab = InspectorTab::Text;
        app.project.touch();
        Ok(json!({"ok": true, "id": id}))
    }))
}

// ---------- catalogue ----------

/// Every tool: the editing ones here and the extra ones.
fn all() -> impl Iterator<Item = &'static Tool> {
    tools().iter().chain(super::tools_extra::tools())
}

/// "get_project_state" → "Get project state".
fn title(name: &str) -> String {
    let words = name.replace('_', " ");
    let mut c = words.chars();
    c.next()
        .map(|f| f.to_uppercase().collect::<String>() + c.as_str())
        .unwrap_or_default()
}

pub fn exists(name: &str) -> bool {
    all().any(|t| t.name == name)
}

/// The `tools/list` entries.
pub fn list() -> Vec<Value> {
    all()
        .map(|t| {
            json!({
                "name": t.name,
                "title": title(t.name),
                "description": t.description.split_whitespace().collect::<Vec<_>>().join(" "),
                "inputSchema": (t.schema)(),
                "annotations": {
                    "readOnlyHint": t.read_only,
                    "destructiveHint": t.destructive,
                    "openWorldHint": false,
                },
            })
        })
        .collect()
}

/// Runs a tool; the result is a `tools/call` result (errors included).
pub fn call(name: &str, args: &Value, ui: &Ui) -> Value {
    let Some(tool) = all().find(|t| t.name == name) else {
        return json!({"content": [{"type": "text", "text": format!("unknown tool: {name}")}], "isError": true});
    };
    match (tool.run)(ui, args) {
        Ok(Output::Json(v)) => {
            let text = match v {
                Value::String(s) => s,
                v => serde_json::to_string_pretty(&v).unwrap_or_default(),
            };
            json!({"content": [{"type": "text", "text": text}], "isError": false})
        }
        Ok(Output::Image { png, note }) => json!({
            "content": [
                {"type": "image", "data": super::render::base64(&png), "mimeType": "image/png"},
                {"type": "text", "text": note.to_string()},
            ],
            "isError": false,
        }),
        Ok(Output::Images(items)) => {
            let content: Vec<Value> = items
                .iter()
                .flat_map(|(png, note)| {
                    [
                        json!({"type": "text", "text": note.to_string()}),
                        json!({"type": "image", "data": super::render::base64(png), "mimeType": "image/png"}),
                    ]
                })
                .collect();
            json!({"content": content, "isError": false})
        }
        Err(e) => {
            crate::logs::info(&format!("MCP tool {name} failed: {e:#}"));
            json!({
                "content": [{"type": "text", "text": format!("Error: {e:#}. {PROJECT_STATE_HINT}")}],
                "isError": true,
            })
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn schemas_are_objects_and_names_unique() {
        let mut seen = std::collections::HashSet::new();
        for t in all() {
            assert!(seen.insert(t.name), "duplicate {}", t.name);
            let s = (t.schema)();
            assert_eq!(s["type"], "object", "{}", t.name);
            for r in s["required"].as_array().unwrap() {
                let r = r.as_str().unwrap();
                assert!(
                    s["properties"].get(r).is_some(),
                    "{}: required {r} not described",
                    t.name
                );
            }
        }
    }

    #[test]
    fn patches_merge_into_serde_values() {
        use crate::media::export_settings::{Codec, ExportSettings};
        use crate::media::grade::{Grade, Preset};
        let g: Grade = patch_value(
            &Grade::default(),
            &json!({"preset": "Warm", "contrast": 0.3}),
        )
        .unwrap();
        assert_eq!(g.preset, Preset::Warm);
        assert!((g.contrast - 0.3).abs() < 1e-6);
        let s: ExportSettings =
            patch_value(&ExportSettings::default(), &json!({"codec": "Gif"})).unwrap();
        assert_eq!(s.codec, Codec::Gif);
        assert_eq!(s.resolution, ExportSettings::default().resolution);
        let t: crate::titles::Title = patch_value(
            &crate::titles::Title::default(),
            &json!({"text": "Hi", "pos": [0.5, 0.9]}),
        )
        .unwrap();
        assert_eq!(t.text, "Hi");
        assert_eq!(t.pos, (0.5, 0.9));
        assert!(patch_value::<Grade>(&Grade::default(), &json!({"preset": "Nope"})).is_err());
    }

    #[test]
    fn arguments_are_checked() {
        let a = json!({"t": "x", "id": -1, "p": "relative/file.mp4"});
        assert!(opt_f64(&a, "t").is_err());
        assert!(opt_u64(&a, "id").is_err());
        assert!(opt_f64(&a, "missing").unwrap().is_none());
        assert!(abs_path("relative/file.mp4").is_err());
        assert!(req_patch(&json!({"patch": 3})).is_err());
    }
}
