# Editify

[![Download](https://img.shields.io/github/v/release/mustafakemalgordesli/editify?label=download&color=2ea44f)](https://github.com/mustafakemalgordesli/editify/releases/latest)

**[⬇ Download the latest version](https://github.com/mustafakemalgordesli/editify/releases/latest)** · macOS (Apple Silicon): `.dmg` · Windows (x64): installer `.exe` or portable `.zip` · Linux (x64): `.AppImage`, `.deb` or `.tar.gz` · [Website](https://mustafakemalgordesli.github.io/editify/)

<a href="https://buymeacoffee.com/mustafakemalgordesli"><img src="https://cdn.buymeacoffee.com/buttons/v2/default-yellow.png" alt="Buy Me a Coffee" height="41" width="174"></a>

If Editify is useful to you, you can support its development: [buymeacoffee.com/mustafakemalgordesli](https://buymeacoffee.com/mustafakemalgordesli)

**English** · [Türkçe](README.tr.md)

A simple, **free and open-source** video editor with **no subscription**, written in Rust with egui. ffmpeg and speech recognition (Whisper) ship inside the app, so after installing Editify there is nothing else to install.

## Download and first launch
Download the file for your platform from the [GitHub Releases page](https://github.com/mustafakemalgordesli/editify/releases/latest):

- **macOS (Apple Silicon):** `Editify-<version>-macos-arm64.dmg`. Open it and drag Editify into Applications.
  The app isn't signed with an Apple Developer ID, so macOS blocks it the first time. Once only: double-click Editify, close the warning, then System Settings → Privacy & Security → at the bottom, next to "Editify was blocked", click **Open Anyway** (and confirm with your password).
- **Windows (x64):** `Editify-<version>-windows-x64-setup.exe` (installer) or `…-portable.zip` (unzip and run `Editify.exe`).
  At the SmartScreen warning, choose **More info → Run anyway**.
- **Linux (x64):** `Editify-<version>-linux-x64.AppImage` (one file: make it executable with `chmod +x` and run it), `…-linux-x64.deb` for Debian, Ubuntu, Mint and similar (`sudo apt install ./Editify-<version>-linux-x64.deb`), or `…-linux-x64.tar.gz` (unpack and run `./editify`). Needs glibc 2.35 or newer (Ubuntu 22.04, Debian 12, Fedora 36 and later). If the AppImage doesn't start, install `libfuse2` or use the tarball. Exports use the OpenH264 encoder there, so HEVC is greyed out.

**Updates:** Editify checks once a day whether a newer version is out (it only reads the latest version number from GitHub) and shows **New version: x.y.z** in the top bar, which opens the download page. **Project → Help** has **Check for updates** and the switch to turn the daily check off.

**Reporting a problem:** **Project → Help → Open log folder** and attach `editify.log`. It holds the version, your OS, the messages Editify showed and crash details; it stays on your computer (file names and paths can appear in it, so have a look before sending).

You don't need to install anything else. The first time you use automatic subtitles, the speech recognition model is downloaded once from inside the app (~550 MB); after that it works offline.

## Features
- A modern interface: the Inter typeface, Phosphor line icons, flat rounded controls and Editify's coral as the single accent colour (solid on Export, a soft tint on selected tabs and options).
  Layout: a rail on the left (**Media**, **Audio**, **Text**, **Captions**) opens each section's panel beside it (click the open one again to close it and give the preview more room); the selected clip's settings are on the right; the toolbar above the timeline has playback, Split, Freeze frame, Delete, Undo/Redo and zoom.
- Light and dark themes: the light theme uses clean, neutral near-white surfaces (none pure white) with dark-grey rather than black text, so it stays easy on the eyes. It follows the system's light/dark mode by default; **Project → Theme** picks System / Light / Dark and remembers it. The preview area stays black in both themes.
- Interface language: English by default; **Project → Language / Dil** switches to Turkish or the system language and remembers it. The command line uses the same language.
- Project media and a global library: gather files in a media area in bulk, then bring them onto the timeline (see below)
- Project manager: open recent projects, remove them from the list, or delete them
- Add videos (button or drag and drop), preview, playback with sound, scrubbing. Playback is seamless: no stutter at clip changes and no audio/video drift.
- Trimming: in/out points per clip
- Timeline: reorder clips (drag, or ◀/▶), split at the playhead, delete
- Timeline zoom, trim by dragging clip edges, audio waveforms (see below)
- Per-clip speed (0.25x–4x), **speed ramps** (speed changing smoothly within a clip, with presets), **reverse** playback, **freeze frame**, mute, 90° rotation (see below)
- Automatic audio enhancement (per clip, see below)
- Colourful automatic subtitles in English and Turkish (see below)
- Keyframe animation: position, size and opacity of texts, logos and PiPs, and clip volume, can change over time (see below)
- Picture-in-picture (PiP): a second video over the main one (webcam, screen recording, close-up), with size, position, shape, border and sound (see below)
- Voiceover recording: record narration from the microphone while the video plays; the video's sound ducks under it, the voice is enhanced automatically, and it can be transcribed into subtitles (see below)
- Background music that ducks automatically under speech (see below)
- Output format: Original, 9:16 (Reels/Shorts/TikTok), 1:1, 16:9; crop or blurred background (see below)
- Auto-cut: removes long silences and filler sounds like "um", "uh" in one click (see below)
- Photos: as timeline clips (adjustable length, slow zoom / pan); photo slideshows (see below)
- Logos and watermarks: images, including transparent PNGs, placed over the video with size, opacity and timing (see below)
- 22 ready-made stickers and a progress bar (see below)
- Text overlays: titles or captions anywhere on the video, with 7 fonts, colour, box, highlighted words, alignment, animation, and 8 ready-made templates (see below)
- Colour looks and adjustments: presets, brightness, contrast, saturation, warmth, vignette (see below)
- Green / blue screen removal: replace the background with a colour, an image or a video (see below)
- Transitions between clips: 22 kinds (whip pan; spin; quick zoom; camera shake; glitch; crossfade; through black / white / grey; dissolve; pixelate; zoom; wipe / slide / soft wipe in 4 directions; circle; masks; clock wipe; curtains) (see below)
- Video effects: blur, sharpen, RGB split, shake, pulse, film grain, VHS, pixelate, mirror, negative, echo trail, punch-in zoom, flash, glitch, glow, light leak, handheld camera, cinema bars, fisheye, triple screen; several per clip, on the whole clip or one moment (see below)
- Sound effects: 16 built-in sounds (whoosh, pop, ding, impact, riser…) or your own files, added by hand or matched to the edit in one click (see below)
- AI control: assistants like Claude or Cursor can edit through MCP, live in the window (see below)
- Undo / redo (100 steps). A whole drag or slider move counts as one step.
- Copy, cut, paste and duplicate clips, texts and PiPs (⌘C / ⌘X / ⌘V / ⌘D). A pasted clip goes after the clip under the playhead; a pasted text or PiP starts at the playhead. Settings and subtitles come along.
- Timeline markers (M) and J / K / L playback keys (see Shortcuts)
- Save and open projects as `.editify` files. Unsaved changes show a `•` in the window title, and you're asked before starting a new project, opening another, or quitting (closing the window, ⌘Q / Ctrl+Q, Alt+F4).
- Autosave and crash recovery (see below)
- HDR (HLG/PQ) videos from iPhones and other phones are converted to SDR automatically, so colours don't look washed out
- Export to MP4 (H.264 or HEVC + AAC) or an animated GIF, with a progress bar and a cancel button.
  **Export** first opens its settings: resolution (Original, 720p, 1080p, 4K), quality (Small file, Balanced, High), frame rate (Original, 24, 30, 60), format and presets (**WhatsApp**: 720p, small file; **Instagram / TikTok**: 1080p, high; **YouTube**: 1080p, high, original fps). The resulting size, length and an upper-bound file size estimate are shown. Settings are saved with the project and don't slow down the preview.
  The "Original" size comes from the chosen format or the first clip; other clips are fitted to it.
  **Format:** **MP4 (H.264)** plays everywhere. **MP4 (HEVC)** is about 40% smaller at the same quality, but older devices may not play it; it's greyed out if the computer has no HEVC encoder. **GIF** is a silent, looping animation, capped at 15 fps with the long side at 480 / 640 / 800 px for Small / Balanced / High.

## Automatic audio enhancement
Tick **Enhance automatically** in the inspector and the clip's sound is analysed in the background. Settings are chosen from the measurements, and the same chain is used in the preview and the export:

1. **Noise reduction:** the noise floor is measured with `astats`. If the recording is clean (< -75 dB) or has no quiet moments (music, constant sound), this step is skipped. Otherwise `afftdn` reduces noise by 6–20 dB depending on the noise, then a gentle expander set 10 dB above the noise floor quiets the gaps between words.
2. **EQ:** 80 Hz high-pass, -2 dB at 250 Hz (muddiness), +2.5 dB at 3.5 kHz (clarity).
3. **Compressor:** -21 dB threshold, 3:1 ratio.
4. **De-esser:** softens harsh "s" sounds.
5. **Loudness:** two-pass, linear `loudnorm` to **-14 LUFS** (the YouTube/Spotify standard).
6. **Limiter:** -1.5 dBFS ceiling.

The fixed values (EQ, compressor) are chosen for speech. For music-heavy clips it's better to leave the box off.

From the command line, without opening the editor:
```bash
cargo run --release -- enhance speech.mp4 -o speech_clean.mp4   # the picture is copied as is
cargo run --release -- enhance recording.wav -o clean.wav       # wav / flac / mp3 / m4a output works too
```

## Automatic subtitles
The **Captions** section in the left rail:

1. Choose the language (English / Turkish / Detect automatically; English by default for new projects) and click **Create subtitles**: the whole project is transcribed. **Source** says where the speech is: **Automatic** uses the speech tracks if there are any (voiceovers and audio files added as speech), otherwise the clips' own sound; or pick **Speech tracks**, **The video's own sound** or **Both**. The line under it says what will be used. Old subtitles from the source not picked are removed (undoable), so music in the video doesn't turn into text. Speech is transcribed on your computer with the Whisper large-v3-turbo model; no audio is sent to any server.
2. Words are split into short lines automatically (at most 5 words / 32 characters; a new line at sentence ends and pauses).
3. Click a line to fix its text, ✕ to delete it, or its time to jump there. Edits can be undone too.
4. **Style:** pick a **ready-made look** (Classic, Viral, Word box, One word, Karaoke, Clean bar, Yellow bar, Neon; the subtitles stay where they are) or set it yourself: **Spoken word** (same as the rest, coloured and a little larger, or on a coloured box), **At once** (how many words show at most, 1 to 6 or the whole line), **Background box**, and **Show words as they're spoken** (the line appears word by word; words keep their place, so nothing jumps). Text, highlight and outline colours; size; position (bottom/middle/top); UPPERCASE (with Turkish i/İ rules).
5. Subtitles are burned into the exported video and look exactly like the preview. **Save SRT** also gives you a separate `.srt` file.

If the model download is interrupted (lost connection or cancelled), the next try continues where it stopped; a dropped connection is retried automatically a few times.

To make an `.srt` from the command line: `editify subtitles video.mp4 -l en -o video.srt` (`-l en|tr|auto`, default `en`).

Subtitles belong to their clip or speech track: trimming, speeding up or moving it keeps them in sync.

**Speech recorded separately from the video** (a microphone or phone recording next to camera footage, or a video with only music): add the audio file and choose **Speech / narration** when Editify asks. It becomes a speech track from the playhead (move it on the orange lane to line it up), subtitles come from it, and the video's own sound dips under it. An audio file already added as music can be turned into speech in the **Audio** tab: **This is speech, not music**.

## Timeline
- **Zoom:** ⌘ (Ctrl on Windows) + scroll wheel, or pinch on a trackpad; the moment under the pointer stays in place. Top right there's a zoom slider and a **Fit** button. The wheel scrolls a zoomed timeline sideways; during playback the timeline follows the playhead.
- **Trim from the edges:** grab a clip's left or right edge and drag. The preview shows the edge frame. On clips with subtitles the edge snaps to word boundaries (hold Alt to trim freely). Each drag undoes in one step.
- **Waveforms:** each clip shows its sound's waveform, so you can see speech and silences before cutting.
- **Subtitle marks:** yellow ticks on a clip's top edge show where subtitle lines start.
- **Markers:** **M** puts a blue marker at the playhead (M on a marker removes it); **[** and **]** jump to the previous / next one. Markers stay at their second when clips change, like texts, and are saved with the project.
- **Sound fades:** clip inspector → **Fade in** / **Fade out** (seconds) fades the clip's own sound at its start and end. Splitting keeps the fade in on the first part and the fade out on the last.

## Text
**Text** section → **+ Text**: adds a 3-second text starting at the playhead. Or pick one of the **Templates** (each shown as a real preview): Big title, Lower third, Subscribe, Highlight, Quote, Cinematic, Handwritten, Neon. A template is a fully styled text you then edit.
- The text can have several lines (Enter for a new line). Turkish characters are supported.
- Start/end time, size, text colour (ready-made colours or a colour picker), outline (with or without a **shadow**) or a **background box**.
- **Fonts:** Montserrat (bold), Bebas Neue (display), Anton (condensed bold), Oswald (condensed), Playfair (serif), Pacifico (script), Caveat (handwriting). All cover Turkish letters. Subtitles can use any of them too (Subtitles tab).
- **Highlighted words:** put a word between asterisks (`this is *huge*`) and it's drawn in the highlight colour.
- **Alignment** (left / centre / right) for multi-line texts, and **UPPERCASE** (with Turkish i/İ rules).
- Position: Top / Middle / Bottom buttons, or **drag the text in the preview** wherever you want.
- Animation: None, Fade, Grow, Slide, **Typewriter** (letter by letter), **Word by word**, **Bounce**, **Shake**. Texts fade out at the end.
- Typewriter and word by word finish within the first 60% of the text's time, so there is time left to read it.
- A purple lane above the timeline shows when each text is on screen; drag it to move the text in time.
- With the Text section open, Delete removes the selected text. Texts are part of undo/redo and the project file.

Texts belong to the timeline (not to clips): changing clips leaves a text at the same second.

## Media and library
The **Media** section in the left rail has two parts:
- **Project media:** files gather here before they go on the timeline. Pick many files with **Add media** / **Files**, take every video, audio and photo file in a folder (and its subfolders) with **+ Folder**, or drop files and folders on the window. Files aren't copied; the project only remembers where they are. Thumbnails, length and resolution are prepared in the background, so adding hundreds of files doesn't freeze the window.
  **Drag** a file onto the timeline (drop it anywhere) or **double-click** it. Select several with ⌘/Ctrl and add them together. For audio files Editify asks whether they're speech (a speech track that gets subtitles) or background music. Right-click: add to timeline, add as speech, use as music, add as picture-in-picture, add as logo / watermark, move to library, remove from list, show in folder.
- **Library:** files shared by all projects. Files added to the library are **moved** into Editify's library folder (after a confirmation) and stay there: deleting a project never deletes them; only **Delete permanently…** in the library does. A file the open project uses can't be deleted, and deleting one other projects use shows a warning.

## Projects
**Project → Projects…** lists recently opened and saved projects: **Open**, remove from the list (✕, the file isn't deleted) or **Delete…**. Deleting removes only the `.editify` project file; the video/audio files it uses and library files are never touched.

## Colour
Clip inspector (right) → **Colour**:
- **Looks:** Warm, Cool, Vivid, Black & white, Vintage, Cinematic. **Amount** sets how strongly it's applied.
- **Adjustments:** Brightness, Contrast, Saturation, Warmth (-100…100) and Vignette (darker corners).
- **Reset** and **Apply to all clips**.

The look and adjustments are combined into one colour table (3D LUT) and applied with a single filter; preview and export use the same table. On a green-screen clip the colour applies to the person, not the new background.

## Effects
Clip inspector (right) → **Effects** → **+ Add effect**: Blur, Sharpen, RGB split, Shake, Pulse (zoom), Film grain, VHS, Pixelate, Mirror, Mirror (half), Negative, Echo trail, Punch-in zoom, Flash, Glitch, Glow, Light leak, Handheld camera, Cinema bars, Fisheye, Triple screen. Each effect has a strength slider; a clip can have several, ↓ changes their order and ✕ removes one. Effects scale with the frame size, so the preview looks like the export (film grain and VHS are random every frame by nature).

**Set time** limits an effect to one moment: its start (from the clip's start) and length; **⏵|** moves it to the playhead. Punch-in zoom, Flash and Glitch are added at the playhead this way by themselves. Splitting a clip keeps its effects in time.

## Sound effects
**Audio** section → **Sound effects**: click a sound to add it at the playhead, right-click to only listen. Whoosh, Fast swish, Pop, Click, Ding, Success, Wrong answer, Impact, Bass drop, Riser, Reverse hit, Glitch, Camera shutter, Typing, Heartbeat, Record scratch. Editify generates them itself, so there is nothing to download or license.
- **From a file…** adds your own sound.
- **Add to match** puts a fitting sound on each transition (whoosh, swish, impact or glitch), a pop on each text (typing for a typewriter text) and fitting sounds on Punch-in, Flash and Glitch effects set to a moment. Places that already have a sound are skipped; it undoes in one step.
- Sounds show on a yellow lane under the clips; drag one to move it, click it to set its start and volume, Delete removes it, ⌘C / ⌘V / ⌘D copy it. They stay at their second when clips change, like texts.

## Green / blue screen (background removal)
Select a clip shot in front of a green or blue screen → Clip inspector (right) → **Remove background** → **Remove green / blue screen**. The screen colour is measured from the current frame automatically (real screens are never pure green; the measured colour keys much more cleanly).
- **Green / Blue** presets, a colour picker, and **🎯 Detect** (measures again from the frame at the playhead).
- **Strength:** how close to the screen colour a shade must be to be removed. Raise it if bits of the screen remain; lower it if the person's edges disappear.
- **Edges:** edge softness; raise it a little for fine detail like hair.
- **Clean colour spill on edges:** removes the green/blue tint the screen casts on hair and edges.
- **New background:** a solid colour, an image (png, jpg, webp, bmp) or a video. The background fills the frame; a short video loops.

Preview and export use the same ffmpeg filters (`chromakey` + `despill`); what you see in the preview is what gets exported. Background files are saved with the project and looked for next to a moved project.

## Photos
Add photos (png, jpg, jpeg, webp, bmp) to the media like videos and drag them onto the timeline. A photo becomes a 3-second clip.
- **Duration:** in the clip inspector (2 / 3 / 5 / 10 s buttons, or type a value) or by dragging the clip's edge on the timeline.
- **Motion:** Zoom in, Zoom out, Pan left, Pan right. Adds a slow move so the photo doesn't look frozen. Works on video clips too.
- Transitions, colour looks, green screen, texts and subtitles work on photo clips too. Photos have no sound; add music.
- Very large photos are scaled down to a working size first, so a 12 MP photo doesn't slow down the preview.

## Stickers and progress bar
**Text** section → **Stickers**: click one to add it at the playhead for 3 seconds. There are 22: arrows, ring, underline, check, cross, question and exclamation marks, heart, star, fire, lightning, burst, crown, bell, thumbs up, play button and five faces. Editify draws them itself, so they are sharp at any size and there is nothing to license.
- Drag it in the preview to place it; set its **size**, **turn**, **mirror**, colour, outline and animation below the list. Keyframes work too.
- **Progress bar:** a thin bar at the bottom or top edge that fills up as the video plays. Set its thickness and colours.

## Logos and watermarks
**Text** section → **+ Logo / image** (or right-click an image in the media → **Add as logo / watermark**). By default the image appears in the top-right corner for the whole video.
- **Width** (% of the frame width), **Opacity** (lower it for a watermark), **Corner** buttons (↖ ↗ ↙ ↘), or drag it in the preview.
- Start/end time and animation (fade, grow, slide) work as for texts. Transparent PNGs keep their transparency.
- The opacity setting works for texts too.

## Transitions
Hover the point between two clips on the timeline and click **+**: a crossfade is added. Change its type and length (0.2–2 s) in the clip inspector's **Transition to next clip** section; **Apply to all cuts** puts the same transition between every pair of clips.

Types: crossfade; fade through black / white / grey; dissolve; pixelate; zoom in; wipe, slide and soft wipe (these three in ← → ↑ ↓ directions); circle open / close; circle and box masks; clock wipe; horizontal and vertical curtains; and for short, fast videos **whip pan** (← → ↑ ↓), **spin**, **quick zoom**, **camera shake** and **glitch** (0.3–0.6 s suits these best). The preview draws every transition with the export's own formulas; a test compares every type with a real export.

A transition spreads evenly around the cut and **doesn't change the video's total length**: in the first half the outgoing clip keeps playing while the incoming one waits on its first frame; in the second half it's the other way round. So subtitle, text and music timing doesn't shift. The sound continues through the transition. With short clips the transition is shortened automatically.

## Speed ramps, reverse and freeze frame
Clip inspector (right):
- **Speed ramp:** the speed changes smoothly within the clip — for example normal, slow motion on the key moment, then fast. Pick a preset (**Montage**, **Hero**, **Bullet**, **Speed up**, **Slow down**) or set your own keyframes with the **Speed (x)** row (◇ at the playhead; 0.1x–8x). The keyframes belong to the source video's moments, so changing the speed never moves them; on the timeline they show as diamonds at the top of the clip. The sound keeps its pitch, subtitles stay in sync, and the timeline length follows.
- **Play backwards:** the clip plays from end to start, sound included. The first time, a reversed copy is prepared in the background (in short chunks, so memory stays low); until it's ready the preview shows the clip forwards and export waits. Subtitles are hidden on reversed clips.
- **❄ Freeze frame:** splits the clip at the playhead and inserts that exact frame as a 2-second still (with the clip's colour, effects and framing). Change its length like any photo.

Preview and export use the same time mapping; tests check a ramped export frame by frame against the curve, its pitch, a reversed export and a freeze frame.

## Keyframe animation
The **horizontal / vertical position, scale and opacity** of texts, logos and PiPs, and the **volume** of clips, can change over time.
- Put the playhead on the item; in the inspector's **Animation (keyframes)** section, the **◇** button next to a property adds a keyframe at that moment. Once a property has keyframes, moving its slider or dragging the item in the preview adds or updates a keyframe at the playhead. **✕** deletes the keyframe at the playhead.
- Values change smoothly between keyframes (easing in and out).
- A clip's volume keyframes are in the clip inspector's **Volume (dB)** row: for example to dip the sound for a moment and bring it back.
- On the timeline, keyframes show as small diamonds: **click** to jump there, **drag** to change their time, **right-click** to delete.
- Preview and export use the same curve (in the export as an ffmpeg expression); a test checks that both give the same result.

## Picture-in-picture (PiP)
Right-click a video in the media → **Add as picture-in-picture** (starts at the playhead), or drag the video onto the **PiP lane** above the clips on the timeline (the lane appears while you drag).
- The PiP appears as a small window in the bottom-right of the preview; **drag** it to move it. Drag its teal bar on the timeline to move it in time.
- Selecting it opens its settings in the Clip inspector (right): start, in/out (trim), **size**, corner buttons (↖ ↗ ↙ ↘ ⊙), **shape** (rectangle, rounded corners, circle), **border** (width and colour), **sound** (mute or volume), keyframes, colour look and effects. Delete removes it.
- The PiP's sound mixes with the clips' sound and ducks with it under voiceovers.
- PiPs sit on top of the video and under subtitles and texts. Preview and export use the same filter chain (shape mask and border included).

## Voiceover
The red **●** button in the toolbar above the timeline (or the **R** key, or **Audio** section → **● Record**): the video plays from the playhead while you speak into the microphone. Stop with **Space**, **R** or **Esc**; the take lands where you started. The Audio tab shows the recording time and a level meter.
- Takes appear on an orange lane under the clips (with their waveform); drag one to move it in time, click it to edit it in the Audio section (start, volume), Delete removes it.
- **Enhance the voice automatically** (on by default): noise reduction, EQ, compressor, de-esser and loudness are applied to each take.
- **Duck video sound:** the video's own sound is turned down under a voiceover (about -12 dB by default); music ducks under narration too.
- **Create subtitles:** transcribes the take; the subtitles use the same style as clip subtitles and go into the SRT. A voiceover's subtitle replaces a clip subtitle at the same moment. Its lines can be edited in the Subtitles tab (**Speech track lines**).
- **Audio files as speech:** an audio file added as **Speech / narration** is a take like a recording (same lane, ducking, enhancement, subtitles); deleting it from the timeline never deletes the file.
- **Sync with video sound:** for speech recorded separately (a phone or a lav mic next to the camera), this button finds where the same speech is in the clips' own sound and moves the take there, to the millisecond. No clap needed; it works with music under the camera's sound too. If the recorder started before the camera, the extra part is trimmed off. If the speech isn't in the video's sound, it says so instead of guessing. Then turn **Duck video sound** up to keep the camera's sound low.
- **Trimming and splitting:** drag a take's left or right edge on the timeline (or set **Trim start** / **Length** in the Audio section); the rest of the take stays where it is, and subtitles stay on their words. **Split at playhead** (or **S** with the take selected in the Audio section) makes two takes. Nothing is cut from the file: trimmed parts can be brought back.
- **Microphone** choice and **Mute the video while recording** (keep it on without headphones, or the speakers get recorded too).
- Takes are saved as WAV files in Editify's recordings folder and added to the project media. macOS asks for microphone permission on the first recording.

## Background music
Add a song in the **Audio** section of the left rail (or drop an mp3/m4a/wav/flac/ogg file on the window). The music plays under the whole video and shows as a green lane on the timeline.

- **Duck under speech:** when someone speaks the music gets quieter automatically and comes back in the pauses. The speech drives the music level; no manual adjustment needed. At 100% the music drops by ~20 dB during speech.
- **Cut to the beat:** Editify finds the beats of the song and shows them as ticks on the music lane, with the BPM in the panel. **Cut to the beat** moves the ends of the clips so the cuts fall on beats: the nearest one, or one clip every 1, 2, 4 or 8 beats for a quick montage. While you trim, clip edges snap to beats (hold Alt to trim freely). Texts and sounds stay where they are, so do this before placing them.
- **Volume**, where in the song to **start**, **fade in / fade out** lengths, and **loop** if the video is longer.

The preview plays the same mix. Music settings can be undone and are saved with the project.

## Output format (9:16, 1:1, 16:9)
Pick the output's shape from the **Format** menu in the top bar:

- **Original:** the first clip's shape; clips of other shapes are fitted with black bars.
- **9:16 Vertical** (1080×1920), **1:1 Square** (1080×1080), **16:9 Landscape** (1920×1080).

When a clip's shape differs from the output there are two options:
- **Crop to fill:** the clip fills the frame. Choose the visible part in the clip inspector's **Framing** section (Left/Middle/Right or a slider) or by **dragging the preview**. Framing is kept per clip.
- **Blurred background:** the whole clip is visible, and the empty space is filled with a blurred copy of the same video.

The preview uses the same filters as the export, so what you see is what you get. Subtitle size adjusts to the new frame too. Format, fill mode and framing can be undone and are saved with the project.

## Auto-cut
The **Auto-cut** section in the clip inspector cleans up gaps in talking-head videos in one click:

- **Silence:** pauses longer than this are cut (default 0.6 s).
- **Padding:** breathing room left before and after speech (default 0.12 s).
- **Also cut filler sounds:** hesitation sounds like "um", "uh", "ııı", "eee". Real words like "well" or "like" are kept.

How it works: cut points come from the sound itself (its energy level), so words aren't clipped. If the clip has no subtitles, the speech is transcribed first, with a prompt that makes Whisper write filler sounds too. Only pieces of sound made up entirely of filler are cut; a filler stuck to a word stays, to be safe. Cuts are applied as normal splits and deletes: they undo in one step (⌘Z / Ctrl+Z) and subtitles stay in sync.

## AI control (MCP)
AI assistants can drive Editify through the [Model Context Protocol](https://modelcontextprotocol.io): import media, cut, add texts and subtitles, change colours and effects, export… while you watch. Every change shows in the window and can be undone (⌘Z / Ctrl+Z), one step per command.

**Turn it on:** **Project → AI control (MCP)…** → "Let AI assistants control Editify". It's off by default and the choice is remembered. The window also shows ready-to-copy setup lines. While it's on, the top bar shows **● AI** (and the command running).

**Add it to your assistant** (use the path to your Editify; the AI control window shows the exact line):
- **Claude Code:** `claude mcp add editify -- "/Applications/Editify.app/Contents/MacOS/editify" mcp`
- **Claude Desktop / Cursor** (`claude_desktop_config.json` / `.cursor/mcp.json`):
  ```json
  {"mcpServers": {"editify": {"command": "C:\\Program Files\\Editify\\editify.exe", "args": ["mcp"]}}}
  ```

`editify mcp` talks to the assistant over stdin/stdout and forwards commands to the open editor. If Editify isn't open, the first command starts it with AI control on for that session. Clients that speak HTTP can connect directly to `http://127.0.0.1:47160/mcp` with the `Authorization: Bearer …` token shown in the window (a new token each launch).

**Safety:** the server listens on this computer only (127.0.0.1), needs the token, and refuses requests from web pages. While a dialog in Editify waits for your answer, edits are refused until you close it.

**Tools** (68): an editing guide for the assistant (how the timeline works, a good workflow, recipes for common tasks and rules such as asking before discarding work); project state and jobs; app info (versions, encoders, settings, dialogs waiting for you); every accepted option with its label; reading a media file and pictures from footage before it's added; what plays at a given moment; an export size estimate and what would block an export; where the sound and the pauses are in a clip; changing Editify's settings; answering the "files not found" dialog; new / open / save, undo / redo; import media, add to the timeline as video, picture-in-picture, speech, music or logo; seek, play, pause, select; split, delete, duplicate, move, freeze frame, markers; every clip setting (trim, speed, speed ramp and volume keyframes, reverse, rotation, fades, audio enhancement, framing, colour grade, effects, transitions, green screen); texts (templates, every style field, keyframe animation); PiP, music, sound effect and speech take settings, audio sync, voiceover recording; subtitles (create, edit, style, save as .srt); auto-cut; export settings, export and cancel; waiting for background jobs; and **render_frame**, which returns a picture of any moment exactly as the export would draw it, so the assistant can check its work.

The guide, project, subtitles, jobs and app status are also offered as MCP **resources**, and three ready-made **prompts** are included: *Make a vertical short*, *Clean up a talking video* and *Review the edit*.

## Shortcuts
| Key | Action |
|---|---|
| ⌘Z / ⇧⌘Z | Undo / redo |
| ⌘S / ⇧⌘S | Save / save as |
| ⌘O / ⌘N | Open project / new project |
| Space | Play / pause |
| R | Record a voiceover (again to stop) |
| S | Split at the playhead |
| I / O | Set the in / out point of the clip under the playhead |
| Delete / Backspace | Delete the selected clip (or the selected text, PiP or take in its section) |
| ← / → | One frame back / forward (1 s with Shift) |
| Home | Go to start |
| J / K / L | Jump back 5 s / pause / play. Hold K and tap J or L for one frame back / forward |
| M | Add a marker at the playhead (or remove the one there) |
| [ / ] | Previous / next marker |
| ⌘C / ⌘X / ⌘V | Copy / cut / paste the selected clip (or the selected text or PiP in its section) |
| ⌘D | Duplicate the selected clip, text or PiP |

On Windows use Ctrl instead of ⌘.

## Autosave and recovery
- With unsaved changes, your work is saved automatically **every 30 seconds**. The top bar shows "✓ autosaved: just now".
- Projects saved before are written to their own file. You can turn this off with **Project → Autosave**; the setting is remembered.
- Projects not saved yet (or every project, with autosave off) are written to a recovery file in the app's data folder. If Editify crashes, the power goes out, or it's closed from the Dock, the next launch asks **"Unsaved work found → Restore / Delete"**. Restored work counts as unsaved until you save it.
- Quitting after saving, or choosing "Don't save", deletes the recovery file. Each open window has its own, so two windows never touch each other's; if several were lost, choosing Delete moves on to the next, and the rest are offered at the next launch.

## Moved files
If a project opens and some of its files can't be found (moved or deleted), a **Files not found** dialog opens: **Locate…** each file, or **Search a folder…** to find files with the same names in a folder (and its subfolders) automatically, then **Apply**. The project reopens with the files found; save it to write the new paths into the file. Files with the same name next to the project file are found automatically anyway.

## Project file
An `.editify` file is a small JSON file that holds only the editing decisions: media paths, in/out points, speed, mute, rotation, effects, texts and so on. Media details are read again when opening, and audio analysis is redone automatically.

## Building from source
You need Rust (rustup) and cmake (to build whisper.cpp); on macOS the Xcode Command Line Tools, on Windows the Visual Studio Build Tools, on Linux clang and the ALSA headers (Debian/Ubuntu: `sudo apt install build-essential cmake clang libclang-dev pkg-config libasound2-dev libxkbcommon-dev`).

```bash
# macOS
./scripts/build-ffmpeg-macos.sh      # builds LGPL ffmpeg into vendor/ (once)
cargo run --release
./scripts/package-macos.sh           # dist/Editify-<version>-macos-arm64.dmg
```
```powershell
# Windows
./scripts/fetch-ffmpeg-windows.ps1   # downloads LGPL ffmpeg into vendor/ (once)
cargo run --release
./scripts/package-windows.ps1        # installer .exe and portable .zip in dist/
```
```bash
# Linux
./scripts/fetch-ffmpeg-linux.sh      # downloads static LGPL ffmpeg into vendor/ (once)
cargo run --release
./scripts/package-linux.sh           # .AppImage, .deb and .tar.gz in dist/
```
Branches: work goes to `dev` (pushes there don't run CI; start a build by hand from the Actions tab → build → Run workflow). Open a pull request from `dev` to `main`: it's built and tested on all three platforms, and the packages can be downloaded from the run. When it's merged, GitHub Actions builds and tests again and publishes a Release for the version in `Cargo.toml` (tag `v<version>`), with the notes from `docs/release-notes/v<version>.md`. If that version is already released, nothing is published — bump the version in `Cargo.toml`, `packaging/macos.toml`, `packaging/windows.toml` and `packaging/linux.toml` first.

Pull requests and merges that change only the website, docs or READMEs skip the macOS/Windows/Linux builds (`scripts/app-changed.sh` decides; the skipped checks count as passed).

Website: the landing page in `site/` (plain HTML, CSS and JS, no server) is published to GitHub Pages by `.github/workflows/pages.yml` whenever `site/` changes on `main`. To preview it locally: `python3 -m http.server -d site`.

Signing: builds are signed ad hoc on macOS and unsigned on Windows until certificates are added as repository secrets; then CI signs (and notarizes) automatically. See `docs/signing.md`.

## Licences
Editify is MIT-licensed (`LICENSE`). Third-party components shipped with Editify: FFmpeg (LGPL, without GPL parts), whisper.cpp (MIT), the Whisper model (MIT), the Montserrat, Bebas Neue, Anton, Oswald, Playfair Display, Pacifico and Caveat fonts (OFL). Details in `LICENSES/THIRD-PARTY.md`; in the packages, in the `licenses/` folder.

## Layout
```
src/
  main.rs            window setup
  app.rs             app state, playback loop, shortcuts, export dialogs
  project.rs         Clip/Project model, timeline ↔ source time mapping, splitting
  history.rs         undo / redo history
  project_file.rs    saving / opening .editify files, relinking moved media
  file_actions.rs    new/open/save, undo, autosave, unsaved-changes prompts
  autosave.rs        recovery file and persistent settings
  library.rs         global library: storing files by moving them, listing, deleting
  media_bin.rs       background details + thumbnails for project media and the library
  i18n.rs            interface language: each text is an English/Turkish pair (l(), t!())
  keyframes.rs       keyframe tracks: eased value curves, conversion to ffmpeg expressions
  media/reverse.rs   reversed copies (chunked) and freeze-frame grabs
  media/sync.rs      lining a separate speech recording up with the clips' sound
  pip.rs             picture-in-picture: shape mask, border, placement, sound
  voiceover.rs       voiceover takes: mixing, ducking the video's sound
  sfx.rs             sound effects: the built-in sounds (generated), mixing, matching to the edit
  titles.rs          texts and logos: model, drawing, animation, templates, export filter
  stickers.rs        the ready-made stickers, drawn from shapes
  progress_bar.rs    the bar that fills up as the video plays
  fonts.rs           bundled fonts (OFL), bold weights for variable fonts
  captions.rs        subtitle and auto-cut jobs (in the background), preview layer, SRT
  autocut.rs         auto-cut: sound islands, filler detection, cut plan
  cli.rs             `editify enhance` / `editify subtitles` commands
  mcp/               AI control: MCP protocol, local HTTP server, `editify mcp` stdio bridge, tools
  util.rs            finding the bundled ffmpeg, platform helpers, time formatting
  logs.rs            the local log file (editify.log) and crash capture
  update.rs          the daily check for a newer release on GitHub
  subtitles/         Whisper model and transcription, line splitting, style, renderer
  media/probe.rs     duration, size, fps and audio info via ffprobe
  media/decoder.rs   preview frames (ffmpeg → raw RGBA)
  media/audio.rs     preview sound: the whole timeline as one stream, playback clock
  media/export.rs    filter_complex generation and the export job
  media/export_settings.rs  resolution, quality, frame rate, presets
  media/enhance.rs   automatic audio enhancement: analysis + filter chain
  media/encoder.rs   per-platform H.264 encoder choice
  media/color.rs     HDR (HLG/PQ) → SDR conversion (3D LUT)
  media/framing.rs   output format, crop / blurred background, photo motion
  media/music.rs     background music: level, fades, ducking under speech
  media/waveform.rs  audio peaks for timeline waveforms
  media/effects.rs   video effects (ffmpeg filters scaled to the frame)
  media/grade.rs     colour looks and adjustments (3D LUT), vignette
  media/chroma.rs    green/blue screen: key filters, new background, screen colour detection
  media/beats.rs     finds the beats of the music (onsets, tempo, dynamic programming)
  media/transition.rs  transitions (a port of xfade's blending formulas)
  media/recorder.rs  microphone recording (WAV)
  ui/                top bar + preview, left rail + section panels, timeline + toolbar, inspector, icons, theme
```

## Tests
Manual test checklist (for a real computer): [docs/manual-test-checklist.md](docs/manual-test-checklist.md).

```bash
cargo test                 # unit tests
cargo test -- --ignored    # end to end: exports, audio enhancement, subtitled export,
                           # preview = export for transitions, effects, PiP, keyframes,
                           # English/Turkish transcription (macOS, model downloaded)
```
