# Editing with Editify

Editify is a video editor open on the user's computer. These tools drive that window
live: the user sees every change, and every change is one undo step (`undo`, or
Cmd/Ctrl+Z in the window).

## How the timeline works
- **Clips** (video, images) play one after another with no gaps: a magnetic timeline.
  Removing or trimming a clip moves everything after it. Change the order with `move_clip`.
- **Titles** (text and image overlays), **PiPs** (picture-in-picture videos) and
  **speech takes** (voiceover or separate audio) sit at a timeline time (`start`) and do
  not move when clips change.
- PiPs live on **overlay tracks** (`track`: 0 is just above the main video; higher tracks
  are drawn on top). PiPs on one track never overlap in time: one that would is moved up
  to the next free track, and empty tracks close up. Change a PiP's track with
  `update_pip` (`{"track": n}`) to put it in front of or behind another.
- For **B-roll** (cutaway footage over the main video), add it as a PiP and set
  `{"fill": true}`: it covers the whole frame like a main clip, cropped to fit
  (`clip.framing` picks which part shows), while the main clip's sound plays on.
- There is one **music** track; it plays under everything. While a speech take plays,
  clip sound and music get quieter (`voiceover_duck` in `set_project_settings`).
- **Sound effects** (whoosh, pop, ding, riser…) sit at timeline times too, over all other
  sound. They don't move when clips change, so add them after the cut is settled.
- Times are in seconds. Timeline times count from the start of the video. A clip's
  `in_s`/`out_s` are times in its source file. Keyframe times (`t`) count from the
  start of the item they belong to.
- Items are addressed by `id` from `get_project_state`. Ids last for this session only.
- File paths must be absolute paths on the user's computer.

## A good way to work
1. `get_project_state` to see what is there. `get_app_info` checks the setup and
   whether a dialog is waiting.
2. Before adding footage, look at it: `probe_media` (length, size, sound) and
   `preview_media` (pictures from it). Use `analyze_audio` to see where people speak
   and where the pauses are.
3. Build the edit: `add_to_timeline` (role `video`, `pip`, `speech`, `music` or
   `overlay`), then `split`, `delete_item`, `update_clip`, `add_title` and so on.
   `list_options` lists every accepted value (effects, looks, transitions, fonts,
   export presets…).
4. Check your work. `render_frame` shows a moment exactly as the export will look,
   and `whats_at` lists what plays at a time. Check after visual changes (format,
   titles, colour, PiP placement).
5. Long jobs run in the background: subtitles (`generate_captions`), `auto_cut`,
   `export_video`, `sync_take`. Wait for them with `wait_for_jobs` (or look with
   `get_jobs`) before working on their result.
6. Export with `export_video`. `get_export_estimate` tells you the size and anything
   that would stop the export. Save the project with `save_project` when the user
   wants to keep it.

## Common tasks
- **Vertical video for Reels, TikTok or Shorts:** `set_project_settings` with format
  `Vertical`, and fill `Blur` or `Crop` (the clip's `framing` picks which part stays
  in view). Then `update_export_settings` with a matching preset.
- **Remove pauses and filler words:** `auto_cut`, then `wait_for_jobs`. It needs the
  speech model (see `get_app_info`), which downloads once.
- **Subtitles:** `generate_captions`, then `wait_for_jobs`. Fix the words with
  `edit_caption` and change the look with `update_caption_style` (its `template` applies a
  ready-made look; for short vertical videos use one that shows 1-4 words at a time). They are burned into
  the export; `export_srt` writes a separate file and `import_srt` loads a
  ready-made .srt/.vtt instead of transcribing.
- **Subtitles from your script:** `generate_captions`, `wait_for_jobs`, then
  `align_script` with the script (one subtitle per line). The words on screen are the
  script's, on the timing speech recognition heard. A line `Hello world | Merhaba dünya`
  also gives a translation line.
- **Bilingual subtitles:** with translations (from `align_script`, `edit_caption`, or
  `import_srt` with bilingual), `update_caption_style` sets the second line's look:
  e.g. text white and large, the translation yellow (secondary_text) and smaller
  (secondary_size 0.7).
- **Dark layer for readable text:** `set_project_settings` with dim (0.25 = 25 %).
- **YouTube-ready sound and quality:** `update_export_settings` with a patch of
  loudness_lufs -14 (two-pass loudnorm) and crf (e.g. 20; lower is better quality).
- **Colour:** `update_clip` with `grade` (preset and sliders), then `apply_grade_to_all`
  to use the same look on every clip.
- **Montage on the beat:** add the clips and the music, then `cut_to_beat` (`every` 2 or 4
  for a quick montage, 0 to only nudge the cuts). `get_beats` gives the beat times for texts,
  `Flash` or `PunchIn`. Clips where someone speaks may get cut off: check them.
- **Punchy short-form edit:** `update_clip` with effects at a moment, e.g.
  `{"kind": "PunchIn", "amount": 0.4, "start": 2.1, "len": 1.2}` on a key word, `Flash` on a
  beat, `Glitch` before a reveal (`start` counts from the clip's start). Then
  `add_matching_sounds`, or `add_sound_effect` for single sounds. Don't overdo it: one
  accent every few seconds.
- **Stickers and progress bar:** `add_title` with `sticker` (e.g. `Arrow` with `turn` to
  point at something, `Ring` around it, `Fire`, `Laugh`) and `fields.pos`. A bar that fills
  up as the video plays: `set_project_settings` with progress_bar {"on": true}.
- **Green screen:** `detect_chroma_key` picks the key colour, and `set_key_background`
  chooses what shows behind it.
- **Speed:** `update_clip` with `speed`, or `apply_speed_ramp` for a ready-made ramp.
- **Motion and animation:** keyframes are lists of `{t, v}`. Clip `volume` is in dB. A
  title's or PiP's `anim` has `x`, `y` (centre, 0..1 of the frame), `scale` and
  `opacity` tracks.

## Rules
- Do what the user asked; don't redo the whole edit unless they want that.
- Ask before you replace or delete the user's work: `new_project` or `open_project`
  with `discard_changes`, deleting many items, or exporting over an existing file
  with `overwrite`.
- If a call says a dialog is waiting, `get_app_info` shows which one. A "files not
  found" dialog can be answered with `relink_media`. For any other dialog, ask the
  user to answer it in the window.
- If something fails, the error says why. Read `get_project_state` again before you
  try again; ids or times may have changed.
- Recording (`start_recording`) uses the user's microphone. Start it only when asked.
- Tell the user what you changed in plain words, and that they can undo it.
