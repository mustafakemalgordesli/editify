# Editify manual test checklist

**English** · [Türkçe](manual-test-checklist.tr.md)

Things the automated tests can't see: the interface, sound output, installation. Go through it once on each platform; next to any item that fails, add a note and, if possible, a screenshot.

As test material use **a talking video shot on a phone** (on an iPhone, leave HDR on), an mp3 song, a few photos, a transparent PNG logo and, if you have one, a green-screen clip.

## 1. Installation and first launch
- [ ] **Windows:** `Editify-…-windows-x64-setup.exe` installs; at SmartScreen, "More info → Run anyway" works. Editify appears in the Start menu.
- [ ] **Windows:** the installer asks for administrator permission (UAC) and installs into `C:\Program Files\Editify`; choosing another folder (e.g. `C:\Program Files\Something`) also works, with no "Error opening file for writing".
- [ ] **Windows:** `…-portable.zip` unzips and `Editify.exe` opens on double-click (no black console window behind it).
- [ ] **macOS:** the `.dmg` opens and Editify drags into Applications; on first launch the "Open Anyway" step works.
- [ ] The app opens in English; the title reads "Untitled — Editify"; no error at the top (especially not "ffmpeg is missing").

- [ ] Project → Help shows the version; "Check for updates" reports up to date (or a new version); "Open log folder" opens a folder with editify.log.
- [ ] macOS: download the DMG on another Mac (or with a browser, so it's quarantined): the warning offers "Open Anyway" in System Settings, not "damaged".

## 2. Adding and playing video
- [ ] "+ Add Media" adds a video to the media panel (drag and drop works too); double-clicking it puts it on the timeline.
- [ ] The preview shows a picture with **natural colours** (not washed out or grey — check an HDR video especially).
- [ ] Space plays/pauses; **sound is heard**, in sync with the picture.
- [ ] Clicking the timeline moves the playhead and updates the preview.
- [ ] The clip shows a waveform.

## 3. Media and library
- [ ] "+ Folder" with a folder of 20+ files: the window doesn't freeze, thumbnails arrive one by one.
- [ ] Drag a file between two clips on the timeline: it's inserted there. Double-click adds it at the end.
- [ ] Right-click → "Move to library…": a confirmation appears; the file leaves its old folder, appears in the library folder, and the project keeps working.
- [ ] Try to delete a library file that's in use: not allowed. Delete an unused one: it's gone from disk.
- [ ] Project → Projects… → "Delete…" another project: only its .editify file is deleted; videos and the library stay.

## 4. Editing
- [ ] ⌘C / ⌘V on a clip pastes a copy after the clip under the playhead (with its settings and subtitles); ⌘X cuts, ⌘D duplicates. The same works for a selected text or PiP.
- [ ] M adds a marker at the playhead (M again removes it); [ and ] jump between markers; markers survive save and reopen.
- [ ] J / K / L: back 5 s / pause / play; holding K and tapping J or L steps one frame.
- [ ] Clip inspector → Fade in / Fade out: the clip's sound fades at its start and end, in the preview and the export.
- [ ] S splits, Delete deletes, dragging clips reorders them.
- [ ] Dragging a clip's edge trims it; the preview shows the edge frame.
- [ ] Ctrl (⌘ on macOS) + wheel zooms the timeline; "Fit" works.
- [ ] Ctrl/⌘+Z undoes, Ctrl/⌘+Shift+Z redoes.

## 5. Speed ramps, reverse, freeze frame
- [ ] Clip tab → Speed ramp → "Hero": the clip slows down in the middle; the timeline gets longer; the sound keeps its pitch. Diamonds appear at the top of the clip.
- [ ] "Play backwards": a progress note appears, then the clip plays backwards with its sound reversed. The export matches.
- [ ] "❄ Freeze frame" in the middle of a clip: the clip splits and a 2 s still of that frame appears between the halves.

## 5b. Keyframes
- [ ] Add a text; with the playhead at its start press ◇ next to "X", then move the playhead 2 s on and drag the text in the preview: on playback the text glides smoothly between the two places. Diamonds appear on the timeline; dragging one changes the timing.
- [ ] On a clip, two "Volume (dB)" keyframes (-40 and 0): the sound fades up. The export sounds the same.

## 6. Subtitles
- [ ] Subtitles tab → "Create subtitles": the first time, a model download bar appears (~550 MB), then transcription progresses.
- [ ] **Note the time:** how many seconds did a 1-minute video take to transcribe? (Especially important on Windows.)
- [ ] Turkish characters (ğ, ş, ı, İ, ö, ü, ç) are right when the language is Turkish; the subtitle shows in the preview with the coloured word highlight.
- [ ] Click a line to fix its text; change the style (colour, size, position).

- [ ] Style: with Spoken word on "Same", the whole line shows plainly. "Coloured": the current word is coloured. "Boxed": it sits on a coloured box. "Show words as they're spoken": words appear one by one without the line shifting. The export looks the same as the preview.
- [ ] Separate speech: add a video that has only music, then a speech recording (m4a/wav) → choose "Speech / narration". "Create subtitles" (Source: Automatic) makes subtitles from the speech only; the video's music gets none. The lines show under "Speech track lines" and can be edited.
- [ ] An audio file added as music → Audio tab → "This is speech, not music": it moves to the orange lane, and "Create subtitles" uses it.

## 7. Picture-in-picture
- [ ] Right-click a video in the media → "Add as picture-in-picture": a small window appears bottom right in the preview and plays smoothly with the main video.
- [ ] Drag the PiP in the preview; in the Clip tab change its size, "Circle", border and volume.
- [ ] Drag a video onto the PiP lane on the timeline: it starts where you dropped it. In the export the PiP looks like the preview.

## 8. Voiceover
- [ ] Press ●: (on macOS the first time asks for microphone permission) the video plays and the Audio tab's time and level meter move. Stop with Space: the take appears on the orange lane.
- [ ] Play: the voiceover is heard and the video's own sound ducks. The volume and "Duck video sound" sliders work.
- [ ] "Create subtitles": the voiceover is transcribed and shows in the preview. The export has the voiceover and its subtitles.
- [ ] On Windows: recording works with Settings → Privacy → Microphone allowing desktop apps.

- [ ] Sync: a camera video whose own sound has the speech (with or without music) + the same speech recorded separately, added as speech at 0 → "Sync with video sound": the take moves to where the speech is (the message says by how much); playing back, the two sounds line up (no echo/doubling).
- [ ] Sync with an unrelated recording: says it couldn't find the speech and leaves the take where it was.
- [ ] Drag a take's edges: the waveform under the remaining part doesn't move; "Split at playhead" (and S) makes two takes that play exactly like the one before.

## 9. Auto-cut, audio, music, format
- [ ] Clip tab → "✂ Cut this clip": silences are cut and a summary appears; Ctrl/⌘+Z undoes it.
- [ ] "Enhance automatically" cleans up the sound (listen in the preview).
- [ ] Audio tab → add a song: the music ducks while someone speaks and comes back in pauses.
- [ ] Format → 9:16: the preview turns vertical; dragging the preview moves the framing; "Blurred background" works.

## 10. Text, logos and transitions
- [ ] Text/Logo tab → "+ Text": the text grows in on the preview; dragging it in the preview moves it.
- [ ] Templates: each tile shows a preview; clicking "Lower third" adds a left-aligned boxed text with an orange second line. Change its font to Playfair and back; write a word between *asterisks* and it turns the highlight colour.
- [ ] Change the text (with Turkish characters), colour/box/size/animation; the preview updates at once.
- [ ] "+ Logo / image" with a transparent PNG: it appears in a corner and the video shows through the transparent parts; the Opacity slider works.
- [ ] Click "+" between two clips: a crossfade is added. On playback it looks smooth and the sound doesn't drop.
- [ ] Set the transition to "Slide" with direction ↑, then "Circle close" and "Pixelate": with the playhead inside the transition, the preview shows the blended frame.
- [ ] In the export, texts and transitions look like the preview and the total length is unchanged.

## 11. Photos, colour, effects, green screen
- [ ] Add a few photos and drag them onto the timeline: each is 3 s; "Zoom in" makes it zoom slowly in the preview. A slideshow with transitions exports like the preview.
- [ ] Clip tab → Colour → "Cinematic": the preview changes at once; the Amount slider weakens it. Brightness / Contrast / Saturation / Warmth / Vignette respond smoothly.
- [ ] Add "VHS" and "Shake" to a clip: they show in the preview at once; the strength sliders work; the export has them too.
- [ ] Green-screen clip → "Remove green / blue screen": the screen disappears and a dark background appears. Strength / Edges and "Clean colour spill" change the result at once. An image and a video as the background look in the export like in the preview.

## 12. Theme and language
- [ ] Project → Theme → Light: panels, timeline, media list and inspector turn soft light grey; all text is readable; the preview stays black. Theme → System follows the OS light/dark mode.
- [ ] The app opens in English by default (on a Turkish system too). Project → Language / Dil → Türkçe: menus, buttons, tooltips and messages switch to Turkish at once and stay Turkish after a restart. "System language" follows the OS.

## 13. Export
- [ ] Format → MP4 (HEVC): the file is smaller than H.264 at the same settings and plays (greyed out if there's no HEVC encoder). Format → GIF: a silent, looping GIF.
- [ ] "Export" opens its settings; choosing "WhatsApp" lowers the size estimate; the file comes out at 720p.
- [ ] "Export" → progress bar → "Done" → "Show in folder / Show in Finder" opens the file.
- [ ] The MP4 plays on a phone and a computer; subtitles, music and colours look like the preview.

## 14. Robustness
- [ ] Cut the internet while the subtitle model downloads, then "Create subtitles" again: the download continues where it stopped instead of starting over.
- [ ] Move a video a project uses to another folder and open the project: a "Files not found" dialog appears; "Search a folder…" finds it and "Apply" brings the clip back.

## 15. Saving and recovery
- [ ] Save with Ctrl/⌘+S, close, reopen: everything is in place.
- [ ] Make a change and close the window → the "Unsaved changes" prompt appears. Ctrl/⌘+Q shows it too.
- [ ] Make a change, wait 30 s, force-quit the app from Task Manager / Activity Monitor → on reopening, "Restore" is offered and the work comes back.
- [ ] Open two windows, change something in both, wait 30 s, force-quit one and open a new window: only the lost window's work is offered; the other window keeps working and saving.
- [ ] Quit (Ctrl/⌘+Q) during an export: it asks first; "Stop and quit" leaves no partial file.
- [ ] Windows: a project with more than 100 clips plays and exports.

## 16. AI control (MCP)
- [ ] Project → AI control (MCP)… → turn it on: the top bar shows "● AI"; the window shows the address and setup lines. Turning it off removes "● AI".
- [ ] Add it to Claude Code with the line from the window; ask it to add a video, split it, add a title and change the colour: each change appears in the window and ⌘Z / Ctrl+Z undoes them one by one.
- [ ] With Editify closed, ask the assistant to do something: Editify opens by itself and carries it out.
- [ ] Ask for a picture of a moment (render_frame): it matches the preview.
- [ ] Ask it to export: the export progress window appears and the file plays.
- [ ] Minimise Editify and ask for a change: it still happens (visible when you bring the window back).

## Sound effects and timed effects (0.9.0)
- [ ] Audio → Sound effects: right-click plays each sound; click adds it at the playhead. All 16 sound right, none is harsh or too loud next to speech.
- [ ] Dragging a sound on the yellow lane, ⌘D, Delete and ⌘Z work; the sound plays at its place in the preview and the export.
- [ ] Add to match with a transition, a text and a Flash: three sounds appear, a second click adds none.
- [ ] Add Punch-in zoom with the playhead in mid-clip: it shows only there; ⏵| moves it; splitting the clip inside it doesn't restart it.
- [ ] Text animations Typewriter, Word by word, Bounce and Shake play smoothly in the preview and look the same in the export.
- [ ] Subtitles: each ready-made look applies with one click, keeps the position, is undone with ⌘Z, and looks the same in the export.
- [ ] Transitions Whip pan, Spin, Quick zoom, Camera shake and Glitch play smoothly in the preview and look the same in the export.
- [ ] Add a song with a clear beat: its BPM and beat ticks appear; Cut to the beat moves the cuts onto the ticks, ⌘Z undoes it; clip edges snap to ticks while trimming (Alt: free).
- [ ] Stickers: a click adds one at the playhead; drag, turn, mirror and recolour it; the progress bar fills to the end; both look the same in the export.
- [ ] Drag a text in the preview, then move the playhead: no keyframe appears by itself.
