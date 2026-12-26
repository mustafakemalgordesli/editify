//! Tools for finding things out (about the app, media files, a moment of
//! the timeline, the export, the sound) and for the app around the project
//! (settings, the "files not found" dialog).

use std::path::PathBuf;

use anyhow::{Context, Result, anyhow, bail};
use serde_json::{Value, json};

use super::tools::*;
use crate::app::EditorApp;

/// The dialog in the editor window that waits for the user, if any.
pub fn open_dialog(app: &EditorApp) -> Value {
    if app.confirm.is_some() {
        json!({"dialog": "unsaved_changes", "blocks_edits": true,
               "note": "Editify asks the user whether to save before continuing."})
    } else if let Some(r) = &app.relink {
        json!({"dialog": "files_not_found", "blocks_edits": true, "missing": r.missing,
               "found": r.found, "note": "Use relink_media to locate the files or skip."})
    } else if app.recovery_offer.is_some() {
        json!({"dialog": "recover_unsaved_work", "blocks_edits": true,
               "note": "Editify offers to restore work from a crash; the user decides."})
    } else if let Some(files) = &app.audio_choice {
        json!({"dialog": "speech_or_music", "blocks_edits": true, "files": files,
               "note": "The user is asked whether audio files are speech or music."})
    } else if app.file_confirm.is_some() {
        json!({"dialog": "file_confirm", "blocks_edits": true,
               "note": "The user is asked to confirm moving or deleting files."})
    } else if app.export_dialog {
        json!({"dialog": "export_settings", "blocks_edits": false})
    } else {
        Value::Null
    }
}

fn label_list<T: serde::Serialize + Copy>(all: &[T], label: impl Fn(T) -> &'static str) -> Value {
    all.iter()
        .map(|v| json!({"value": v, "label": label(*v)}))
        .collect()
}

/// One still from a media file at source time `t`, as PNG bytes.
fn media_still(path: &std::path::Path, t: f64, max_width: u32) -> Result<Vec<u8>> {
    let out = crate::util::command("ffmpeg")
        .args(["-hide_banner", "-nostdin", "-loglevel", "error"])
        .args(["-ss", &crate::util::num(t.max(0.0)), "-i"])
        .arg(path)
        .args(["-frames:v", "1", "-vf"])
        .arg(format!("scale='min(iw,{max_width})':-2,format=rgb24"))
        .args(["-c:v", "png", "-f", "image2pipe", "pipe:1"])
        .output()
        .context("couldn't run ffmpeg")?;
    if !out.status.success() || out.stdout.len() < 8 {
        let e = String::from_utf8_lossy(&out.stderr).trim().to_string();
        bail!(if e.is_empty() {
            format!("no picture at {t:.2} s")
        } else {
            e
        });
    }
    Ok(out.stdout)
}

pub(super) fn tools() -> &'static [Tool] {
    &[
        Tool {
            name: "get_editing_guide",
            description: "How to edit with these tools: how the timeline works, a good order of \
                steps, recipes for common tasks (vertical video, subtitles, removing pauses, colour, \
                green screen) and rules to follow. Read it once before a bigger edit.",
            schema: none,
            read_only: true,
            destructive: false,
            run: |_, _| Ok(Output::Json(Value::String(super::protocol::GUIDE.into()))),
        },
        Tool {
            name: "get_app_info",
            description: "About Editify itself: version, platform, whether ffmpeg, the H.264 and \
                HEVC encoders and the speech recognition model are available, interface settings, \
                microphones, how many undo/redo steps there are, and any dialog in the window that \
                waits for the user (while one does, edits are refused).",
            schema: none,
            read_only: true,
            destructive: false,
            run: |ui, _| {
                let microphones = crate::media::recorder::input_names();
                let h264 = crate::media::encoder::detect().map(|e| format!("{e:?}"));
                json(ui.read(move |app| {
                    let (undo, redo) = app.history.steps();
                    let client = app
                        .mcp
                        .as_ref()
                        .and_then(|h| h.activity.client.lock().ok().and_then(|c| c.clone()));
                    let s = &app.settings;
                    Ok(json!({
                        "version": env!("CARGO_PKG_VERSION"),
                        "platform": std::env::consts::OS,
                        "arch": std::env::consts::ARCH,
                        "ffmpeg_available": app.ffmpeg_ok,
                        "h264_encoder": h264,
                        "hevc_encoder_available": crate::media::encoder::hevc_known(),
                        "speech_model_installed": crate::subtitles::model::is_installed(),
                        "settings": {
                            "language": s.language,
                            "theme": s.theme,
                            "autosave_project": s.autosave_project,
                            "microphone": s.microphone,
                            "mute_while_recording": s.mute_while_recording,
                            "check_updates": s.check_updates,
                        },
                        "microphones": microphones,
                        "undo_steps": undo,
                        "redo_steps": redo,
                        "project_file": app.project_path,
                        "open_dialog": open_dialog(app),
                        "connected_client": client,
                        "update_available": app.update_available.as_ref().map(|r| &r.version),
                    }))
                }))
            },
        },
        Tool {
            name: "list_options",
            description: "Every value the editor's choice fields accept, with their labels: \
                effects, sound effects, transitions and directions, colour presets, motions, output formats and \
                fills, fonts, text animations and alignment, PiP shapes, subtitle modes, positions \
                and languages, export settings and presets, speed ramp presets, subtitle looks and text templates.",
            schema: none,
            read_only: true,
            destructive: false,
            run: |_, _| {
                use crate::fonts::FontChoice;
                use crate::media::effects::EffectKind;
                use crate::media::export_settings::{
                    Codec, FrameRate, Preset as ExportPreset, Quality, Resolution,
                };
                use crate::media::framing::{Fill, Motion, OutputFormat};
                use crate::media::grade::Preset;
                use crate::media::transition::{Direction, TransitionKind};
                use crate::subtitles::style::{Mode, Position};
                use crate::titles::{Align, Animation};
                Ok(Output::Json(json!({
                    "effects": label_list(&EffectKind::ALL, EffectKind::label),
                    "sound_effects": label_list(&crate::sfx::Sound::ALL, crate::sfx::Sound::label),
                    "transitions": label_list(&TransitionKind::ALL, TransitionKind::label),
                    "transition_directions": names(&Direction::ALL),
                    "grade_presets": label_list(&Preset::ALL, Preset::label),
                    "motions": label_list(&Motion::ALL, Motion::label),
                    "output_formats": label_list(&OutputFormat::ALL, OutputFormat::label),
                    "fills": label_list(&[Fill::Crop, Fill::Blur], Fill::label),
                    "fonts": label_list(&FontChoice::ALL, FontChoice::label),
                    "title_animations": label_list(&Animation::ALL, Animation::label),
                    "stickers": label_list(&crate::stickers::Sticker::ALL, crate::stickers::Sticker::label),
                    "title_align": names(&[Align::Left, Align::Center, Align::Right]),
                    "pip_shapes": label_list(&crate::pip::Shape::ALL, crate::pip::Shape::label),
                    "caption_modes": names(&Mode::ALL),
                    "caption_templates": crate::subtitles::style::templates().into_iter().enumerate()
                        .map(|(i, (name, look))| json!({"index": i, "name": name, "style": look}))
                        .collect::<Vec<_>>(),
                    "caption_positions": names(&Position::ALL),
                    "caption_languages": names(&[crate::subtitles::Language::Auto, crate::subtitles::Language::English, crate::subtitles::Language::Turkish]),
                    "export_resolutions": label_list(&Resolution::ALL, Resolution::label),
                    "export_qualities": label_list(&Quality::ALL, Quality::label),
                    "export_frame_rates": label_list(&FrameRate::ALL, FrameRate::label),
                    "export_codecs": label_list(&Codec::ALL, Codec::label),
                    "export_presets": ExportPreset::ALL.iter().map(|p| json!({
                        "value": format!("{p:?}"), "label": p.label(), "settings": p.settings()})).collect::<Vec<_>>(),
                    "speed_ramp_presets": crate::project::ramp_presets().into_iter().enumerate()
                        .map(|(i, (name, keys))| json!({"index": i, "name": name,
                            "keys_as_fraction_of_clip": keys.iter().map(|(f, v)| json!({"at": f, "speed": v})).collect::<Vec<_>>()}))
                        .collect::<Vec<_>>(),
                    "title_templates": crate::titles::templates().into_iter().enumerate()
                        .map(|(i, (name, dur, _))| json!({"index": i, "name": name, "duration": dur}))
                        .collect::<Vec<_>>(),
                    "rotation_degrees": [0, 90, 180, 270],
                })))
            },
        },
        Tool {
            name: "probe_media",
            description: "Reads a media file without adding it: kind (video, image, audio), \
                duration, size, frame rate, whether it has sound, HDR, file size.",
            schema: || {
                object(
                    json!({"path": text("Absolute path of the file.")}),
                    &["path"],
                )
            },
            read_only: true,
            destructive: false,
            run: |_, a| {
                use crate::media_bin::{Kind, kind_of};
                let path = existing_path(req_str(a, "path")?)?;
                let bytes = std::fs::metadata(&path).map(|m| m.len()).ok();
                let v = match kind_of(&path) {
                    Some(Kind::Audio) => {
                        let d = crate::media::music::probe_audio(&path)?;
                        json!({"kind": "audio", "duration": d})
                    }
                    Some(k) => {
                        let m = crate::media::probe::probe(&path)?;
                        json!({
                            "kind": if k == Kind::Image || m.still { "image" } else { "video" },
                            "duration": if m.still { Value::Null } else { json!(m.duration) },
                            "width": m.width,
                            "height": m.height,
                            "fps": m.fps,
                            "has_audio": m.has_audio,
                            "hdr": m.hdr.is_some(),
                        })
                    }
                    None => bail!(
                        "{} isn't a supported video, audio or image file",
                        path.display()
                    ),
                };
                let mut v = v;
                v["path"] = json!(path);
                v["bytes"] = json!(bytes);
                Ok(Output::Json(v))
            },
        },
        Tool {
            name: "preview_media",
            description: "Pictures from a video or image file (not the timeline): at the given \
                source `times`, or `count` evenly spaced ones (default 6, at most 12). Use it to \
                see what footage shows before editing; use render_frame for the edited timeline.",
            schema: || {
                object(
                    json!({
                        "path": text("Absolute path of the video or image."),
                        "times": {"type": "array", "items": {"type": "number"}, "description": "Source seconds."},
                        "count": {"type": "integer", "minimum": 1, "maximum": 12},
                        "max_width": {"type": "integer", "minimum": 64, "maximum": 1280, "description": "Default 480."},
                    }),
                    &["path"],
                )
            },
            read_only: true,
            destructive: false,
            run: |_, a| {
                let path = existing_path(req_str(a, "path")?)?;
                let width = opt_u64(a, "max_width")?.unwrap_or(480).clamp(64, 1280) as u32;
                let info = crate::media::probe::probe(&path)?;
                let times: Vec<f64> = match a.get("times").filter(|v| !v.is_null()) {
                    Some(v) => parse(v, "times")?,
                    None if info.still => vec![0.0],
                    None => {
                        let n = opt_u64(a, "count")?.unwrap_or(6).clamp(1, 12) as usize;
                        (0..n)
                            .map(|i| info.duration * (i as f64 + 0.5) / n as f64)
                            .collect()
                    }
                };
                if times.is_empty() || times.len() > 12 {
                    bail!("give 1 to 12 times");
                }
                let items = times
                    .into_iter()
                    .map(|t| {
                        let t = t.clamp(0.0, (info.duration - 0.05).max(0.0));
                        media_still(&path, t, width).map(|png| (png, json!({"source_time": t})))
                    })
                    .collect::<Result<Vec<_>>>()?;
                Ok(Output::Images(items))
            },
        },
        Tool {
            name: "whats_at",
            description: "What plays at timeline time `t` (default: the playhead): the clip (with \
                its source time), a transition, visible titles and PiPs, speech takes, the \
                subtitle showing, and nearby markers.",
            schema: || object(json!({"t": num("Timeline seconds.")}), &[]),
            read_only: true,
            destructive: false,
            run: |ui, a| {
                let t = opt_f64(a, "t")?;
                json(ui.read(move |app| {
                    let p = &app.project;
                    let t = t.unwrap_or(app.playhead);
                    let clip = p.locate(t).map(|(i, src)| {
                        let c = &p.clips[i];
                        json!({"id": c.id, "index": i, "name": c.name(), "source_time": src,
                               "timeline_start": p.clip_start(i) + 0.0, "timeline_end": p.clip_start(i) + c.timeline_len()})
                    });
                    let transition = p.transition_at(t).map(|(i, tr, ..)| {
                        json!({"from_clip": p.clips[i].id, "to_clip": p.clips.get(i + 1).map(|c| c.id), "transition": tr})
                    });
                    let titles: Vec<Value> = p.titles.iter().filter(|x| t >= x.start && t < x.end)
                        .map(|x| json!({"id": x.id, "text": x.text, "image": x.image, "sticker": x.sticker})).collect();
                    let pips: Vec<Value> = p.pips.iter().filter(|x| x.visible_at(t))
                        .map(|x| json!({"id": x.id(), "name": x.clip.name(), "source_time": x.source_at(t)})).collect();
                    let takes: Vec<Value> = p.voiceovers.iter().filter(|v| t >= v.start && t < v.end())
                        .map(|v| json!({"id": v.id, "file_time": v.file_at(t)})).collect();
                    let sfx: Vec<Value> = p.sfx.iter().filter(|s| t >= s.start && t < s.end())
                        .map(|s| json!({"id": s.id, "name": s.name()})).collect();
                    let caption = p.caption_shown(t).map(|(_, c, _)| c.text());
                    let markers: Vec<f64> = p.markers.iter().copied().filter(|m| (m - t).abs() <= 2.0).collect();
                    Ok(json!({
                        "t": t, "duration": p.duration(), "clip": clip, "transition": transition,
                        "titles": titles, "pips": pips, "speech_takes": takes, "sound_effects": sfx,
                        "music_playing": p.music.is_some(), "subtitle": caption, "markers_within_2s": markers,
                    }))
                }))
            },
        },
        Tool {
            name: "get_export_estimate",
            description: "What an export with the current settings would produce: size, frame \
                rate, length, an upper-bound file size, whether it scales the picture up, and \
                anything that would stop it from starting right now.",
            schema: none,
            read_only: true,
            destructive: false,
            run: |ui, _| {
                json(ui.read(|app| {
                    use crate::media::export::{export_format, output_format};
                    use crate::media::export_settings::Codec;
                    let p = &app.project;
                    let (w, h, fps) = export_format(p);
                    let fps = if p.export.codec == Codec::Gif { fps.min(15.0) } else { fps };
                    let mut blockers = Vec::new();
                    if p.clips.is_empty() {
                        blockers.push("the timeline is empty");
                    }
                    if p.clips.iter().any(|c| c.enhance_pending()) {
                        blockers.push("audio analysis for enhancement is still running");
                    }
                    if p.clips.iter().any(|c| c.reversed && !matches!(
                        app.reversing.get(&crate::media::reverse::key(c)),
                        Some(crate::app::Reversing::Ready(_))))
                    {
                        blockers.push("a reversed clip is still being prepared");
                    }
                    if p.export.codec == Codec::Hevc && crate::media::encoder::hevc_known() == Some(false) {
                        blockers.push("this computer has no HEVC encoder; choose H264");
                    }
                    let busy = app.export.as_ref().is_some_and(|j| {
                        matches!(j.status(), crate::media::export::ExportStatus::Running(_))
                    });
                    if busy {
                        blockers.push("an export is already running");
                    }
                    Ok(json!({
                        "settings": p.export,
                        "width": w, "height": h, "fps": fps,
                        "duration": p.duration(),
                        "estimated_bytes_at_most": p.export.estimated_bytes((w, h, fps), p.duration()),
                        "upscales": p.export.upscales(output_format(p)),
                        "file_extension": p.export.codec.extension(),
                        "has_sound": p.export.codec != Codec::Gif,
                        "can_start": blockers.is_empty(),
                        "blockers": blockers,
                    }))
                }))
            },
        },
        Tool {
            name: "get_beats",
            description: "The beats of the background music in timeline seconds, with its tempo \
                (bpm). Empty when the music has no clear beat. Useful for placing cuts, texts \
                and effects; `cut_to_beat` moves the cuts for you.",
            schema: none,
            read_only: true,
            destructive: false,
            run: |ui, _| {
                let (song, beats) = music_beats(ui)?;
                let bpm = crate::media::beats::bpm(&beats);
                json(ui.read(move |app| {
                    let total = app.project.duration();
                    let t = crate::media::beats::on_timeline(&song, &beats, total);
                    Ok(json!({"bpm": bpm, "beats": t}))
                }))
            },
        },
        Tool {
            name: "cut_to_beat",
            description: "Trims or extends the ends of the clips so the cuts fall on the \
                background music's beats. `every` 0 (default) moves each cut to the nearest \
                beat; 1..32 makes each clip last that many beats (quick montage). Clips with too \
                little footage end on an earlier beat. Texts, sounds and overlays stay where \
                they are, so do this before adding them. It can cut into speech.",
            schema: || {
                object(
                    json!({"every": {"type": "integer", "minimum": 0, "maximum": 32, "description": "Beats per clip; 0 = nearest beat."}}),
                    &[],
                )
            },
            read_only: false,
            destructive: false,
            run: |ui, a| {
                let every = opt_u64(a, "every")?.unwrap_or(0) as usize;
                if every > 32 {
                    bail!("every must be 0..32");
                }
                let (song, beats) = music_beats(ui)?;
                if beats.is_empty() {
                    bail!("this music has no clear beat");
                }
                json(ui.edit(move |app| {
                    if app
                        .project
                        .music
                        .as_ref()
                        .is_none_or(|m| m.path != song.path)
                    {
                        bail!("the music changed; try again");
                    }
                    let n = app.project.cut_to_music(&beats, every);
                    Ok(json!({"ok": true, "clips_changed": n}))
                }))
            },
        },
        Tool {
            name: "analyze_audio",
            description: "Finds where there is sound and where there are pauses in a clip or \
                speech take (the same analysis auto-cut uses), in timeline seconds, plus the \
                silences longer than `min_silence` (default 0.5 s). Useful for planning cuts.",
            schema: || {
                object(
                    json!({
                        "kind": kind_schema(&["clip", "take"]),
                        "id": int("Item id."),
                        "min_silence": num("Shortest pause to report, seconds."),
                    }),
                    &["kind", "id"],
                )
            },
            read_only: true,
            destructive: false,
            run: |ui, a| {
                let kind = req_str(a, "kind")?.to_string();
                let id = req_u64(a, "id")?;
                let min_silence = opt_f64(a, "min_silence")?.unwrap_or(0.5).max(0.05);
                let (tx, rx) = crossbeam_channel::bounded(1);
                ui.read(move |app| {
                    let p = &app.project;
                    // (file, source range, item for mapping back to the timeline)
                    let job = match kind.as_str() {
                        "clip" => {
                            let i = p
                                .index_of(id)
                                .ok_or_else(|| anyhow!("no clip with id {id}"))?;
                            let c = p.clips[i].clone();
                            if !c.info.has_audio {
                                bail!("this clip has no sound");
                            }
                            let start = p.clip_start(i);
                            (c.path.clone(), c.range(), Mapping::Clip(Box::new(c), start))
                        }
                        "take" => {
                            let i = p
                                .voiceover_index(id)
                                .ok_or_else(|| anyhow!("no speech take with id {id}"))?;
                            let v = &p.voiceovers[i];
                            (
                                v.path.clone(),
                                (v.offset, v.offset + v.duration),
                                Mapping::Take(v.start, v.offset),
                            )
                        }
                        k => bail!("unknown kind {k}"),
                    };
                    let _ = tx.send(job);
                    Ok(Value::Null)
                })?;
                let (path, range, map): (PathBuf, (f64, f64), Mapping) =
                    rx.recv().context("the editor didn't answer")?;
                let islands = crate::autocut::speech_islands(&path, (range.0, range.1 - range.0))?;
                let to_t = |s: f64| match &map {
                    Mapping::Clip(c, start) => start + c.tau_at(s),
                    Mapping::Take(start, offset) => start + s - offset,
                };
                let sound: Vec<Value> = islands
                    .iter()
                    .map(|(a, b)| json!({"start": to_t(*a), "end": to_t(*b), "source_start": a, "source_end": b}))
                    .collect();
                let mut silences = Vec::new();
                let mut prev = range.0;
                for (a, b) in islands.iter().chain(std::iter::once(&(range.1, range.1))) {
                    if a - prev >= min_silence {
                        silences.push(
                            json!({"start": to_t(prev), "end": to_t(*a), "length": a - prev}),
                        );
                    }
                    prev = prev.max(*b);
                }
                Ok(Output::Json(json!({"sound": sound, "silences": silences})))
            },
        },
        Tool {
            name: "apply_speed_ramp",
            description: "Applies a ready-made speed ramp to a clip (name or index from \
                list_options speed_ramp_presets), or removes the ramp with preset \"none\".",
            schema: || {
                object(
                    json!({"id": int("Clip id."), "preset": {"type": ["string", "integer"], "description": "Preset name or index, or \"none\"."}}),
                    &["id", "preset"],
                )
            },
            read_only: false,
            destructive: false,
            run: |ui, a| {
                let id = req_u64(a, "id")?;
                let preset = a.get("preset").cloned().unwrap_or(Value::Null);
                let keys = if preset
                    .as_str()
                    .is_some_and(|s| s.eq_ignore_ascii_case("none"))
                {
                    None
                } else {
                    let all = crate::project::ramp_presets();
                    let found = match (preset.as_u64(), preset.as_str()) {
                        (Some(i), _) => all.into_iter().nth(i as usize),
                        (_, Some(n)) => all
                            .into_iter()
                            .find(|(name, _)| name.eq_ignore_ascii_case(n)),
                        _ => None,
                    };
                    Some(found.context("no such speed ramp; see list_options")?.1)
                };
                json(ui.edit(move |app| {
                    let i = clip_index(app, id)?;
                    let c = &mut app.project.clips[i];
                    let len = c.source_len();
                    c.speed_ramp.clear();
                    for (f, v) in keys.into_iter().flatten() {
                        c.speed_ramp.set(f * len, v);
                    }
                    refresh(app);
                    Ok(json!({"ok": true, "timeline_length": app.project.clips[i].timeline_len()}))
                }))
            },
        },
        Tool {
            name: "relink_media",
            description: "Answers the \"files not found\" dialog shown after opening a project \
                whose media moved: `found` maps stored paths to where the files are now, \
                `search_folder` looks for files with the same names in a folder (and below), \
                `skip` opens the project without the missing files. Found files are applied \
                right away.",
            schema: || {
                object(
                    json!({
                        "found": {"type": "object", "additionalProperties": {"type": "string"}, "description": "Stored path → new absolute path."},
                        "search_folder": text("Absolute folder path to search."),
                        "skip": boolean("Continue without the missing files. Their edits stay saved in the project and return when the files do."),
                    }),
                    &[],
                )
            },
            read_only: false,
            destructive: false,
            run: |ui, a| {
                let found: Vec<(PathBuf, PathBuf)> = match a.get("found").and_then(Value::as_object)
                {
                    Some(m) => m
                        .iter()
                        .map(|(k, v)| {
                            let to = v.as_str().context("`found` values must be paths")?;
                            Ok((PathBuf::from(k), existing_path(to)?))
                        })
                        .collect::<Result<_>>()?,
                    None => Vec::new(),
                };
                let folder = opt_str(a, "search_folder")?
                    .map(existing_path)
                    .transpose()?;
                let skip = opt_bool(a, "skip")?.unwrap_or(false);
                // The dialog blocks edits, so this runs as a read (it replaces the project anyway).
                json(ui.read(move |app| {
                    let r = app
                        .relink
                        .as_mut()
                        .context("there is no \"files not found\" dialog open")?;
                    for (from, to) in found {
                        if !r.missing.contains(&from) {
                            bail!("{} isn't one of the missing files", from.display());
                        }
                        r.found.insert(from, to);
                    }
                    if let Some(dir) = folder {
                        let still: Vec<PathBuf> =
                            r.missing.iter().filter(|m| !r.found.contains_key(*m)).cloned().collect();
                        r.found.extend(crate::project_file::search_folder(&still, &dir));
                    }
                    if skip {
                        let n = app.relink.take().map_or(0, |r| r.missing.len());
                        return Ok(json!({"ok": true, "opened_without": n}));
                    }
                    if !app.relink.as_ref().is_some_and(|r| !r.found.is_empty()) {
                        bail!("none of the missing files were found");
                    }
                    app.apply_relink();
                    Ok(json!({
                        "ok": true,
                        "still_missing": app.relink.as_ref().map(|r| r.missing.clone()).unwrap_or_default(),
                        "note": "The project file keeps the old paths until it is saved.",
                    }))
                }))
            },
        },
        Tool {
            name: "update_app_settings",
            description: "Changes Editify's own settings: language (English, Turkish, Auto), \
                theme (System, Light, Dark), autosave_project, microphone (a name from \
                get_app_info, or null for the system default), mute_while_recording, check_updates.",
            schema: || {
                object(
                    json!({
                        "language": {"enum": ["English", "Turkish", "Auto"]},
                        "theme": {"enum": ["System", "Light", "Dark"]},
                        "autosave_project": {"type": "boolean"},
                        "microphone": {"type": ["string", "null"]},
                        "mute_while_recording": {"type": "boolean"},
                        "check_updates": {"type": "boolean"},
                    }),
                    &[],
                )
            },
            read_only: false,
            destructive: false,
            run: |ui, a| {
                const ALLOWED: [&str; 6] = [
                    "language",
                    "theme",
                    "autosave_project",
                    "microphone",
                    "mute_while_recording",
                    "check_updates",
                ];
                let mut p = serde_json::Map::new();
                for (k, v) in a.as_object().into_iter().flatten() {
                    if !ALLOWED.contains(&k.as_str()) {
                        bail!("`{k}` can't be changed here");
                    }
                    p.insert(k.clone(), v.clone());
                }
                let p = Value::Object(p);
                json(ui.read(move |app| {
                    let s: crate::autosave::Settings = patch_value(&app.settings, &p)?;
                    if s.language != app.settings.language {
                        crate::i18n::apply(s.language);
                    }
                    if s.theme != app.settings.theme {
                        s.theme.apply(&app.ctx);
                    }
                    app.settings = s;
                    app.settings.save();
                    Ok(json!({"ok": true}))
                }))
            },
        },
    ]
}

/// The background music and its beats in song time, found now if the editor
/// hasn't yet (not on the window's thread: it takes a moment).
fn music_beats(ui: &crate::mcp::Ui) -> Result<(crate::media::music::Music, Vec<f64>)> {
    let (tx, rx) = crossbeam_channel::bounded(1);
    ui.read(move |app| {
        let m = app.project.music.clone();
        let m = m.ok_or_else(|| anyhow!("the project has no background music"))?;
        let known = match app.beats.get(&m.path) {
            Some(crate::app::Beats::Ready(b)) => Some(b.to_vec()),
            _ => None,
        };
        let _ = tx.send((m, known));
        Ok(Value::Null)
    })?;
    let (m, known) = rx.recv().context("the editor didn't answer")?;
    let beats = match known {
        Some(b) => b,
        None => crate::media::beats::detect(&m.path)?,
    };
    Ok((m, beats))
}

/// How source times of an analysed item map to the timeline.
enum Mapping {
    /// The clip and where it starts on the timeline.
    Clip(Box<crate::project::Clip>, f64),
    /// A take's start and offset into its file.
    Take(f64, f64),
}
