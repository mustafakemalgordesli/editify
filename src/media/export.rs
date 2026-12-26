//! Rendering the timeline to a single MP4 with one ffmpeg `filter_complex`.

use std::io::{BufRead, BufReader, Read, Write};
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::{Arc, Mutex};

use anyhow::{Context, Result, bail};

use super::color::{BT709_TAGS, to_sdr_filter};
use super::encoder::{self, VideoEncoder};
use super::export_settings::Codec;
use super::framing::video_chain;
use super::music::mix;
use super::{ChildHandle, kill};
use crate::i18n::l;
use crate::project::Project;
use crate::subtitles::render::{band_geometry, render};
use crate::util::{command, num};

#[derive(Clone, Debug, PartialEq)]
pub enum ExportStatus {
    Running(f32),
    Done(PathBuf),
    Failed(String),
    Cancelled,
}

/// ffmpeg's `atempo` accepts 0.5–2.0 per instance, so larger changes are chained.
pub fn atempo_chain(speed: f64) -> Vec<String> {
    let mut s = speed.clamp(0.01, 100.0);
    let mut out = Vec::new();
    while s > 2.0 {
        out.push("atempo=2".to_string());
        s /= 2.0;
    }
    while s < 0.5 {
        out.push("atempo=0.5".to_string());
        s /= 0.5;
    }
    if (s - 1.0).abs() > 1e-6 || out.is_empty() {
        out.push(format!("atempo={}", num(s)));
    }
    out
}

/// Output size and frame rate: taken from the first clip (after rotation).
/// Output size and frame rate: the chosen format's size, or the first clip's
/// (after rotation) for "Original". The frame rate follows the first clip.
pub fn output_format(project: &Project) -> (u32, u32, f64) {
    let fps = project
        .clips
        .first()
        .map_or(30.0, |c| c.info.fps.clamp(1.0, 120.0));
    if let Some((w, h)) = project.format.size() {
        return (w, h, fps);
    }
    let Some(c) = project.clips.first() else {
        return (1280, 720, 30.0);
    };
    let (w, h) = c.display_size();
    let even = |v: u32| (v / 2 * 2).max(2);
    (even(w), even(h), fps)
}

/// The export's size and frame rate: the project's own, scaled by its
/// export settings. (The preview always uses [`output_format`].)
pub fn export_format(project: &Project) -> (u32, u32, f64) {
    project.export.apply(output_format(project))
}

/// One clip's audio as `[a{i}]`: its filters (enhancement, speed), or
/// silence for muted/silent clips, cut to exactly the clip's timeline length.
/// `into`: timeline seconds of the clip already played before the stream
/// starts (preview from the middle of a clip), so its fades stay in place.
fn clip_audio_chain(c: &crate::project::Clip, i: usize, into: f64) -> String {
    let len = num(c.timeline_len());
    let mut g = String::new();
    if c.plays_audio() {
        g.push_str(&format!("[{i}:a]asetpts=PTS-STARTPTS"));
        for f in c.audio_filters() {
            g.push(',');
            g.push_str(&f);
        }
        if c.is_ramped() {
            // Each constant-speed piece gets its own (pitch-keeping) tempo,
            // then the pieces are joined and the volume curve applied.
            let segs = c.segments();
            let n = segs.len();
            let outs: String = (0..n).map(|k| format!("[r{i}s{k}]")).collect();
            g.push_str(&format!(",asplit={n}{outs};"));
            let mut joined = String::new();
            for (k, s) in segs.iter().enumerate() {
                g.push_str(&format!(
                    "[r{i}s{k}]atrim=start={}:end={},asetpts=PTS-STARTPTS,{}[r{i}t{k}];",
                    num(s.s0 - c.in_s),
                    num(s.s1 - c.in_s),
                    atempo_chain(s.v).join(",")
                ));
                joined.push_str(&format!("[r{i}t{k}]"));
            }
            g.push_str(&format!("{joined}concat=n={n}:v=0:a=1"));
            if let Some(v) = c.volume_filter() {
                g.push(',');
                g.push_str(&v);
            }
        }
        g.push_str(",aresample=48000,aformat=sample_fmts=fltp:channel_layouts=stereo");
    } else {
        g.push_str("anullsrc=r=48000:cl=stereo");
    }
    // Pad/cut so audio always matches the video length of the segment.
    g.push_str(&format!(",apad,atrim=duration={len},asetpts=PTS-STARTPTS"));
    if let Some(f) = c.fade_filter(into) {
        g.push(',');
        g.push_str(&f);
    }
    g.push_str(&format!("[a{i}];"));
    g
}

/// ffmpeg input and filter arguments that play the whole timeline's audio
/// from timeline time `t` as one continuous stream: every clip, the music
/// and its ducking, exactly as in the export. Used by preview playback, so
/// clip changes are gapless and the music never restarts.
pub fn timeline_audio_args(project: &Project, t: f64) -> Option<Vec<String>> {
    let (first, src) = project.locate(t)?;
    let mut clips: Vec<crate::project::Clip> = project.clips[first..].to_vec();
    // The stream starts inside the first clip: its keyframes move earlier.
    let into = clips[0].tau_at(src);
    clips[0].volume = clips[0].volume.shifted(-into);
    clips[0].speed_ramp = clips[0].speed_ramp.shifted(-(src - clips[0].in_s));
    clips[0].in_s = src;
    let mut a = Vec::new();
    let mut g = String::new();
    let mut concat = String::new();
    for (i, c) in clips.iter().enumerate() {
        a.extend(super::clip_input(c, c.in_s, c.source_len()));
        g.push_str(&clip_audio_chain(c, i, if i == 0 { into } else { 0.0 }));
        concat.push_str(&format!("[a{i}]"));
    }
    let n = clips.len();
    let total = project.duration();
    let voice = if project.music.is_some() { "va" } else { "out" };
    let takes = crate::voiceover::audible_from(&project.voiceovers, t);
    let pips: Vec<&crate::pip::Pip> = crate::pip::in_export(&project.pips, total)
        .into_iter()
        .filter(|p| p.end() > t)
        .collect();
    // Clips' sound (+ PiPs), then voiceovers over it, then the music under both.
    let clip_audio = if takes.is_empty() { voice } else { "ca" };
    let first_pip = n + project.music.is_some() as usize + takes.len();
    let pip_audio = crate::pip::audio_filters(&pips, first_pip, "c0", clip_audio, t, total - t);
    let joined = if pip_audio.is_some() {
        "c0"
    } else {
        clip_audio
    };
    g.push_str(&format!("{concat}concat=n={n}:v=0:a=1[{joined}]"));
    if let Some(pa) = &pip_audio {
        g.push(';');
        g.push_str(pa);
    }
    if let Some(m) = &project.music {
        a.extend(m.input_args(t));
        g.push_str(&format!(
            ";[{n}:a]{}[mus];{}",
            m.level_chain(t, total, total - t),
            mix(voice, "mus", m.duck, "out")
        ));
    }
    if !takes.is_empty() {
        let first = n + project.music.is_some() as usize;
        a.extend(crate::voiceover::input_args(&takes, t));
        g.push(';');
        g.push_str(&crate::voiceover::mix(
            &takes,
            first,
            "ca",
            voice,
            t,
            total - t,
            project.voiceover_duck,
        ));
    }
    let mut next = first_pip;
    if pip_audio.is_some() {
        a.extend(crate::pip::input_args(&pips, t));
        next += pips.len();
    }
    // Sound effects over all of it, so nothing ducks under or because of them.
    if let Some(m) = crate::sfx::Mix::new(&project.sfx, t, total) {
        a.extend(m.input_args());
        g = g.replace("[out]", "[sfxb]");
        g.push(';');
        g.push_str(&m.filters(next, "sfxb", "out"));
    }
    let af = crate::edge_fade::audio_filters(&project.opening, &project.closing, total, t);
    if !af.is_empty() {
        g = g.replace("[out]", "[edgea]");
        g.push_str(&format!(";[edgea]{af}[out]"));
    }
    a.extend(["-filter_complex".into(), g, "-map".into(), "[out]".into()]);
    Some(a)
}

/// Where the extra inputs sit after the clips: captions, then one input per
/// title, then music.
struct Inputs {
    captions: Option<usize>,
    titles: usize,
    music: Option<usize>,
    /// First voiceover input.
    voiceovers: usize,
    /// First picture-in-picture input.
    pips: usize,
    /// First sound effect input (they come last).
    sfx: usize,
}

fn inputs(project: &Project, n_titles: usize) -> Inputs {
    let n = project.clips.len();
    let captions = project.has_captions().then_some(n);
    let titles = n + captions.is_some() as usize;
    let music = project.music.as_ref().map(|_| titles + n_titles);
    let voiceovers = titles + n_titles + music.is_some() as usize;
    let pips = voiceovers + crate::voiceover::audible_from(&project.voiceovers, 0.0).len();
    Inputs {
        captions,
        titles,
        music,
        voiceovers,
        pips,
        sfx: pips + crate::pip::in_export(&project.pips, project.duration()).len(),
    }
}

/// Titles that show up in the export.
pub fn export_titles(project: &Project) -> Vec<&crate::titles::Title> {
    let total = project.duration();
    project
        .titles
        .iter()
        .filter(|t| t.has_content() && t.end > t.start && t.start < total)
        .collect()
}

/// A title with its rendered image, as fed to the export.
pub type TitleInput = (crate::titles::Title, crate::titles::Prepared);

/// The whole export graph, with `titles` (from [`prepare_titles`]) on top.
pub fn build_filter_graph(project: &Project, titles: &[TitleInput]) -> String {
    let (w, h, fps) = export_format(project);
    let n = project.clips.len();
    let layout = inputs(project, titles.len());
    let transitions = project.has_transitions();
    let mut g = String::new();
    let mut concat = String::new();
    for (i, c) in project.clips.iter().enumerate() {
        let len = num(c.timeline_len());

        g.push_str(&format!("[{i}:v]{}", c.setpts(c.in_s)));
        // HDR phone footage is converted to SDR first, before anything else.
        if let Some(sdr) = to_sdr_filter(c.info.hdr) {
            g.push(',');
            g.push_str(&sdr);
        }
        if let Some(r) = c.rotation.filter() {
            g.push(',');
            g.push_str(r);
        }
        let tag = format!("c{i}");
        let chain = video_chain(c, w, h, project.format, project.fill, &tag, fps, 0.0);
        g.push_str(&format!(
            ",{chain},setsar=1,fps={},format=yuv420p,{BT709_TAGS},trim=duration={len}",
            num(fps)
        ));
        // A transition holds the neighbouring clips' edge frames for its
        // half-length, so the overlap doesn't change the timeline's length.
        let before = if i > 0 {
            project.overlap_half(i - 1)
        } else {
            0.0
        };
        let after = project.overlap_half(i);
        if before > 0.0 || after > 0.0 {
            g.push_str(&format!(
                ",tpad=start_mode=clone:start_duration={}:stop_mode=clone:stop_duration={}",
                num(before),
                num(after)
            ));
        }
        g.push_str(&format!("[v{i}];"));

        g.push_str(&clip_audio_chain(c, i, 0.0));
        concat.push_str(&format!("[v{i}][a{i}]"));
    }
    // With music, the joined voice track is mixed with it before output.
    let voice = if project.music.is_some() {
        "va"
    } else {
        "outa"
    };
    // Voiceovers are mixed over the joined clip sound before the music.
    let takes = crate::voiceover::audible_from(&project.voiceovers, 0.0);
    let final_voice = voice;
    let voice = if takes.is_empty() { voice } else { "ca" };
    // PiPs: their pictures go over the joined video, their sound into the clips' sound.
    let pips = crate::pip::in_export(&project.pips, project.duration());
    let pip_audio =
        crate::pip::audio_filters(&pips, layout.pips, "c0", voice, 0.0, project.duration());
    let voice = if pip_audio.is_some() { "c0" } else { voice };
    let dim = project.dim_amount();
    let overlays = layout.captions.is_some()
        || !titles.is_empty()
        || !pips.is_empty()
        || dim > 0.0
        || project.progress.on;
    let mut video = if overlays { "vj" } else { "outv" }.to_string();
    if transitions {
        // Video: clips joined pairwise, with xfade where a transition is set.
        let mut cur = "v0".to_string();
        let mut acc = project.clips[0].timeline_len() + project.overlap_half(0);
        for i in 1..n {
            let out = if i + 1 == n {
                video.clone()
            } else {
                format!("x{i}")
            };
            let h = project.overlap_half(i - 1);
            let seg = project.clips[i].timeline_len() + h + project.overlap_half(i);
            if h > 0.0
                && let Some(xfade) = project.clips[i - 1].transition.xfade()
            {
                g.push_str(&format!(
                    "[{cur}][v{i}]xfade=transition={}:duration={}:offset={}[{out}];",
                    xfade,
                    num(2.0 * h),
                    num(acc - 2.0 * h)
                ));
                acc += seg - 2.0 * h;
            } else {
                g.push_str(&format!("[{cur}][v{i}]concat=n=2:v=1:a=0[{out}];"));
                acc += seg;
            }
            cur = out;
        }
        // Camera-like transitions move the joined picture around their cut.
        let mut cut = 0.0;
        for (i, c) in project.clips.iter().enumerate() {
            cut += c.timeline_len();
            let half = project.transition_half(i);
            let when = (cut - half, 2.0 * half);
            if half > 0.0
                && let Some(f) = c.transition.motion_filter(when, (w, h), &format!("k{i}"))
            {
                // The joined video is only ever an output so far.
                g = g.replace(&format!("[{video}];"), &format!("[mv{i}];"));
                g.push_str(&format!("[mv{i}]{f}[{video}];"));
            }
        }
        let audio: String = (0..n).map(|i| format!("[a{i}]")).collect();
        g.push_str(&format!("{audio}concat=n={n}:v=0:a=1[{voice}]"));
    } else {
        g.push_str(&format!("{concat}concat=n={n}:v=1:a=1[{video}][{voice}]"));
    }
    if let Some(pa) = &pip_audio {
        g.push(';');
        g.push_str(pa);
    }
    if !pips.is_empty() {
        let (pg, last) = crate::pip::overlay_filters(&pips, layout.pips, &video, (w, h, fps));
        g.push_str(&pg);
        video = last;
    }
    if !takes.is_empty() {
        g.push(';');
        g.push_str(&crate::voiceover::mix(
            &takes,
            layout.voiceovers,
            "ca",
            final_voice,
            0.0,
            project.duration(),
            project.voiceover_duck,
        ));
    }
    let voice = final_voice;
    if dim > 0.0 {
        // Dimming: over the video and PiPs, under subtitles and titles.
        g.push_str(&format!(
            ";[{video}]drawbox=x=0:y=0:w=iw:h=ih:color=black@{}:t=fill[vdim]",
            num(dim as f64)
        ));
        video = "vdim".into();
    }
    if let Some(ci) = layout.captions {
        // Captions arrive as an extra RGBA input, streamed by
        // `write_caption_frames`, and are laid over the video.
        let (_, top) = band_geometry(&project.caption_style, w, h);
        g.push_str(&format!(
            ";[{video}][{ci}:v]overlay=0:{top}:eof_action=pass:format=auto[vc]"
        ));
        video = "vc".into();
    }
    for (k, (t, img)) in titles.iter().enumerate() {
        let out = format!("vt{k}");
        g.push(';');
        g.push_str(&t.overlay_filter(
            layout.titles + k,
            &video,
            &out,
            (w, h, fps),
            (img.width, img.height),
        ));
        video = out;
    }
    if project.progress.on {
        g.push(';');
        g.push_str(
            &project
                .progress
                .filter(&video, "vpb", (w, h, fps), project.duration()),
        );
        video = "vpb".into();
    }
    if overlays {
        g.push_str(&format!(";[{video}]format=yuv420p[outv]"));
    }
    if let (Some(m), Some(mi)) = (&project.music, layout.music) {
        let total = project.duration();
        g.push_str(&format!(
            ";[{mi}:a]{}[mus];{}",
            m.level_chain(0.0, total, total),
            mix(voice, "mus", m.duck, "outa")
        ));
    }
    if let Some(m) = crate::sfx::Mix::new(&project.sfx, 0.0, project.duration()) {
        // `[outa]` is only ever an output, so it can be renamed.
        g = g.replace("[outa]", "[sfxb]");
        g.push(';');
        g.push_str(&m.filters(layout.sfx, "sfxb", "outa"));
    }
    // Opening and closing: over everything (titles and captions fade too).
    let total = project.duration();
    let vf = crate::edge_fade::video_filters(&project.opening, &project.closing, total);
    if !vf.is_empty() {
        // `[outv]` and `[outa]` are only ever outputs, so they can be renamed.
        let af = crate::edge_fade::audio_filters(&project.opening, &project.closing, total, 0.0);
        g = g.replace("[outv]", "[edgev]").replace("[outa]", "[edgea]");
        g.push_str(&format!(";[edgev]{vf}[outv];[edgea]{af}[outa]"));
    }
    g
}

/// Renders the export's titles to image files. A title that can't be
/// written is left out rather than failing the export.
pub fn prepare_titles(project: &Project) -> Vec<TitleInput> {
    let (w, h, _) = export_format(project);
    export_titles(project)
        .into_iter()
        .filter_map(|t| Some((t.clone(), crate::titles::prepare(t, w, h).ok()?)))
        .collect()
}

/// The caption layer's input arguments (raw RGBA band frames on stdin).
fn caption_input_args(project: &Project) -> Vec<String> {
    let (w, h, fps) = export_format(project);
    let (band_h, _) = band_geometry(&project.caption_style, w, h);
    [
        "-f".to_string(),
        "rawvideo".into(),
        "-pix_fmt".into(),
        "rgba".into(),
        "-video_size".into(),
        format!("{w}x{band_h}"),
        "-framerate".into(),
        num(fps),
        "-i".into(),
        "pipe:0".into(),
    ]
    .to_vec()
}

/// Streams the caption layer: one band image per output frame, re-rendered
/// only when the visible caption or highlighted word changes.
pub fn write_caption_frames(project: &Project, out: &mut impl Write) -> std::io::Result<()> {
    let (w, h, fps) = export_format(project);
    let (band_h, _) = band_geometry(&project.caption_style, w, h);
    let blank = vec![0u8; (w * band_h * 4) as usize];
    let frames = (project.duration() * fps).ceil() as u64 + 1;
    let mut last_key = None;
    let mut current = blank.clone();
    for n in 0..frames {
        let shown = project.caption_shown(n as f64 / fps);
        let key = shown.map(|(k, _, word)| (k, word));
        if key != last_key {
            current = match shown {
                Some((_, caption, word)) => {
                    render(caption, Some(word), &project.caption_style, w, h).rgba
                }
                None => blank.clone(),
            };
            last_key = key;
        }
        out.write_all(&current)?;
    }
    out.flush()
}

/// What the caption writer thread needs: the clips, the caption style and
/// everything the output size depends on (format, fill, export settings).
fn caption_layer(project: &Project) -> Project {
    let mut layer = Project::default();
    layer.set_clips(project.clips.clone());
    layer.caption_style = project.caption_style.clone();
    layer.format = project.format;
    layer.fill = project.fill;
    layer.export = project.export;
    layer
}

/// Every input of the export (clips, captions, titles, music, takes, PiPs,
/// sound effects),
/// in the order the filter graph expects, with the prepared titles.
fn input_args(project: &Project) -> (Vec<String>, Vec<TitleInput>) {
    let mut a = Vec::new();
    for c in &project.clips {
        a.extend(super::clip_input(c, c.in_s, c.source_len()));
    }
    if project.has_captions() {
        a.extend(caption_input_args(project));
    }
    let titles = prepare_titles(project);
    for (_, t) in &titles {
        a.extend(t.input_args());
    }
    if let Some(m) = &project.music {
        a.extend(m.input_args(0.0));
    }
    let takes = crate::voiceover::audible_from(&project.voiceovers, 0.0);
    a.extend(crate::voiceover::input_args(&takes, 0.0));
    let pips = crate::pip::in_export(&project.pips, project.duration());
    a.extend(crate::pip::input_args(&pips, 0.0));
    if let Some(m) = crate::sfx::Mix::new(&project.sfx, 0.0, project.duration()) {
        a.extend(m.input_args());
    }
    (a, titles)
}

/// Renders the frame at timeline time `t` exactly as the export would, as a
/// PNG at most `max_width` pixels wide.
pub fn render_still(project: &Project, t: f64, out: &Path, max_width: u32) -> Result<()> {
    if project.clips.is_empty() {
        bail!(t!("Timeline boş", "The timeline is empty"));
    }
    let (_, _, fps) = export_format(project);
    let t = t.clamp(0.0, (project.duration() - 1.0 / fps.max(1.0)).max(0.0));
    let mut a: Vec<String> = ["-y", "-hide_banner", "-nostdin", "-loglevel", "error"]
        .map(String::from)
        .to_vec();
    let (inputs, titles) = input_args(project);
    a.extend(inputs);
    let mut graph = build_filter_graph(project, &titles);
    graph.push_str(&format!(
        ";[outv]trim=start={},setpts=PTS-STARTPTS,scale='min(iw,{})':-2,format=rgb24[still];\
         [outa]anullsink",
        num(t),
        max_width.max(16)
    ));
    a.extend(["-filter_complex".into(), graph]);
    a.extend(
        [
            "-map",
            "[still]",
            "-frames:v",
            "1",
            "-c:v",
            "png",
            "-f",
            "image2",
        ]
        .map(String::from),
    );
    a.push(out.to_string_lossy().into_owned());
    let captions = project.has_captions();
    let mut cmd = command("ffmpeg");
    let _graph = super::graph_file::add_args(&mut cmd, a)?;
    let mut child = cmd
        .stdin(if captions {
            Stdio::piped()
        } else {
            Stdio::null()
        })
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
        .context(l("ffmpeg başlatılamadı", "Couldn't start ffmpeg"))?;
    if captions && let Some(mut stdin) = child.stdin.take() {
        let layer = caption_layer(project);
        std::thread::spawn(move || {
            let _ = write_caption_frames(&layer, &mut stdin);
        });
    }
    let output = child.wait_with_output()?;
    if !output.status.success() || !out.is_file() {
        let e = String::from_utf8_lossy(&output.stderr).trim().to_string();
        bail!(if e.is_empty() {
            "ffmpeg failed".to_string()
        } else {
            e
        });
    }
    Ok(())
}

/// What the first loudness pass measured (ffmpeg loudnorm's `input_*`).
#[derive(Clone, Debug, PartialEq)]
pub struct Loudness {
    pub i: f64,
    pub tp: f64,
    pub lra: f64,
    pub thresh: f64,
    pub offset: f64,
}

impl Loudness {
    /// Reads loudnorm's JSON report from ffmpeg's log. `None` if missing or
    /// the sound is silent (nothing to normalise).
    pub fn parse(log: &str) -> Option<Self> {
        let start = log.rfind("\"input_i\"").and_then(|i| log[..i].rfind('{'))?;
        let end = start + log[start..].find('}')?;
        let v: serde_json::Value = serde_json::from_str(&log[start..=end]).ok()?;
        let f = |k: &str| -> Option<f64> {
            let x: f64 = v.get(k)?.as_str()?.trim().parse().ok()?;
            x.is_finite().then_some(x)
        };
        Some(Self {
            i: f("input_i")?,
            tp: f("input_tp")?,
            lra: f("input_lra")?,
            thresh: f("input_thresh")?,
            offset: f("target_offset")?,
        })
        .filter(|m| m.i > -70.0)
    }

    /// The second pass: normalises to `target` LUFS with these measurements
    /// (linear, so the sound's dynamics are kept where possible).
    pub fn filter(&self, target: f64) -> String {
        format!(
            "loudnorm=I={}:TP={}:LRA=11:measured_I={}:measured_TP={}:measured_LRA={}:\
             measured_thresh={}:offset={}:linear=true:print_format=none,aresample=48000",
            num(target),
            num(super::export_settings::TRUE_PEAK),
            num(self.i),
            num(self.tp),
            num(self.lra),
            num(self.thresh),
            num(self.offset)
        )
    }
}

/// The first loudness pass: plays the timeline's mixed sound (exactly as
/// exported) through loudnorm's analyser into nothing.
pub fn loudness_measure_args(project: &Project, target: f64) -> Option<Vec<String>> {
    let mut a: Vec<String> = ["-y", "-hide_banner", "-nostdin", "-nostats"]
        .map(String::from)
        .to_vec();
    a.extend(["-progress".into(), "pipe:1".into()]);
    let mut audio = timeline_audio_args(project, 0.0)?;
    let k = audio.iter().position(|x| x == "-filter_complex")? + 1;
    audio[k] = format!(
        "{};[pre]loudnorm=I={}:TP={}:LRA=11:print_format=json[out]",
        audio[k].replace("[out]", "[pre]"),
        num(target),
        num(super::export_settings::TRUE_PEAK)
    );
    a.extend(audio);
    a.extend(["-f", "null", "-"].map(String::from));
    Some(a)
}

#[cfg(test)]
pub fn build_args(project: &Project, out: &Path, enc: VideoEncoder) -> Vec<String> {
    build_args_with(project, out, enc, None)
}

/// [`build_args`], normalising the sound with first-pass measurements.
pub fn build_args_with(
    project: &Project,
    out: &Path,
    enc: VideoEncoder,
    loudness: Option<&Loudness>,
) -> Vec<String> {
    let mut a: Vec<String> = [
        "-y",
        "-hide_banner",
        "-nostdin",
        "-loglevel",
        "error",
        "-nostats",
    ]
    .map(String::from)
    .to_vec();
    a.extend(["-progress".into(), "pipe:1".into()]);
    let (inputs, titles) = input_args(project);
    a.extend(inputs);
    let mut graph = build_filter_graph(project, &titles);
    if project.export.codec == Codec::Gif {
        // One palette for the whole animation (diff mode favours what moves),
        // and no sound.
        graph.push_str(
            ";[outv]split[gv0][gv1];[gv0]palettegen=stats_mode=diff[gpal];\
             [gv1][gpal]paletteuse=dither=bayer:bayer_scale=4[gifv];[outa]anullsink",
        );
        a.extend(["-filter_complex".into(), graph]);
        a.extend(["-map", "[gifv]", "-loop", "0", "-f", "gif"].map(String::from));
        a.push(out.to_string_lossy().into_owned());
        return a;
    }
    if let (Some(m), Some(target)) = (loudness, project.export.loudness_target()) {
        // `[outa]` is only ever an output, so it can be renamed.
        graph = graph.replace("[outa]", "[prenorm]");
        graph.push_str(&format!(";[prenorm]{}[outa]", m.filter(target)));
    }
    a.extend(["-filter_complex".into(), graph]);
    a.extend(["-map", "[outv]", "-map", "[outa]"].map(String::from));
    let (w, h, fps) = export_format(project);
    a.extend(enc.args(w, h, fps, &project.export));
    // Tag the output as SDR BT.709 so players don't guess the colours.
    a.extend(
        [
            "-color_primaries",
            "bt709",
            "-color_trc",
            "bt709",
            "-colorspace",
            "bt709",
        ]
        .map(String::from),
    );
    a.extend(["-c:a", "aac", "-b:a", "192k", "-movflags", "+faststart"].map(String::from));
    a.push(out.to_string_lossy().into_owned());
    a
}

pub struct ExportJob {
    pub status: Arc<Mutex<ExportStatus>>,
    child: ChildHandle,
    /// The unfinished file (see [`part_path`]).
    part: PathBuf,
}

impl ExportJob {
    pub fn start(project: &Project, out: PathBuf, ctx: eframe::egui::Context) -> Result<Self> {
        if project.clips.is_empty() {
            bail!(t!("Timeline boş", "The timeline is empty"));
        }
        let enc = encoder::detect().context(l(
            "Bu sistemde kullanılabilir bir H.264 kodlayıcı bulunamadı",
            "No usable H.264 encoder found on this system",
        ))?;
        if project.export.codec == Codec::Hevc && !encoder::hevc() {
            bail!(l(
                "Bu sistemde HEVC kodlayıcı yok; MP4 (H.264) seçin",
                "No HEVC encoder on this system; choose MP4 (H.264)",
            ));
        }
        let part = part_path(&out);
        let status = Arc::new(Mutex::new(ExportStatus::Running(0.0)));
        let child: ChildHandle = Arc::new(Mutex::new(None));
        let Some(target) = project.export.loudness_target() else {
            run_export(project, out, enc, None, &status, &child, ctx, (0.0, 1.0))?;
            return Ok(Self {
                status,
                child,
                part,
            });
        };
        // Loudness: a first pass measures the mixed sound, then the export
        // normalises it. Both run in the background.
        let measure_args = loudness_measure_args(project, target);
        let project = project.clone();
        let (status_t, child_t) = (status.clone(), child.clone());
        std::thread::spawn(move || {
            // The measuring pass takes the first part of the progress bar.
            const SHARE: f32 = 0.15;
            let measured = match measure_args {
                Some(a) => {
                    measure_loudness(a, project.duration(), &status_t, &child_t, &ctx, SHARE)
                }
                None => Ok(None),
            };
            if *status_t.lock().unwrap() == ExportStatus::Cancelled {
                return;
            }
            let result = measured.and_then(|m| {
                run_export(
                    &project,
                    out,
                    enc,
                    m.as_ref(),
                    &status_t,
                    &child_t,
                    ctx.clone(),
                    (SHARE, 1.0),
                )
            });
            if let Err(e) = result {
                let mut s = status_t.lock().unwrap();
                if *s != ExportStatus::Cancelled {
                    *s = ExportStatus::Failed(format!("{e:#}"));
                }
                ctx.request_repaint();
            }
        });
        Ok(Self {
            status,
            child,
            part,
        })
    }

    pub fn status(&self) -> ExportStatus {
        self.status.lock().unwrap().clone()
    }

    pub fn cancel(&self) {
        let was = std::mem::replace(&mut *self.status.lock().unwrap(), ExportStatus::Cancelled);
        kill(&self.child);
        // Here too, as the app may be quitting. A finished export that
        // couldn't be moved into place stays.
        if matches!(was, ExportStatus::Running(_)) {
            let _ = std::fs::remove_file(&self.part);
        }
    }
}

/// Where the export is written until it's complete, next to `out` (so moving
/// it into place is instant). The extension stays: ffmpeg goes by it.
fn part_path(out: &Path) -> PathBuf {
    let mut name = out.file_stem().unwrap_or_default().to_os_string();
    name.push(".editify-part");
    if let Some(ext) = out.extension() {
        name.push(".");
        name.push(ext);
    }
    out.with_file_name(name)
}

/// Moves the complete export into place, replacing an earlier file.
fn finish(part: &Path, out: PathBuf) -> ExportStatus {
    match std::fs::rename(part, &out) {
        Ok(()) => ExportStatus::Done(out),
        // E.g. the earlier file is open in a player on Windows. The video
        // itself is fine, so it's kept.
        Err(e) => ExportStatus::Failed(t!(
            "Video hazır ama {} yerine konamadı ({e}). Şurada duruyor: {}",
            "The video is ready but couldn't replace {} ({e}). It's here: {}",
            out.display(),
            part.display()
        )),
    }
}

/// Runs the export's ffmpeg (with first-pass `loudness` measurements, if
/// any), reporting progress into `span` of the bar and the end into `status`.
#[allow(clippy::too_many_arguments)]
fn run_export(
    project: &Project,
    out: PathBuf,
    enc: VideoEncoder,
    loudness: Option<&Loudness>,
    status: &Arc<Mutex<ExportStatus>>,
    child_h: &ChildHandle,
    ctx: eframe::egui::Context,
    span: (f32, f32),
) -> Result<()> {
    let total = project.duration().max(0.001);
    let captions = project.has_captions();
    let part = part_path(&out);
    let mut cmd = command("ffmpeg");
    let args = build_args_with(project, &part, enc, loudness);
    let graph = super::graph_file::add_args(&mut cmd, args)?;
    let mut child = cmd
        .stdin(if captions {
            Stdio::piped()
        } else {
            Stdio::null()
        })
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .context(l("ffmpeg başlatılamadı", "Couldn't start ffmpeg"))?;
    let stdout = child
        .stdout
        .take()
        .context(l("ffmpeg çıktısı yok", "No output from ffmpeg"))?;
    let mut stderr = child
        .stderr
        .take()
        .context(l("ffmpeg hata çıktısı yok", "No error output from ffmpeg"))?;
    if captions {
        let mut stdin = child
            .stdin
            .take()
            .context(l("ffmpeg girdisi yok", "No input pipe to ffmpeg"))?;
        let layer = caption_layer(project);
        // A write error just means ffmpeg stopped (finished, failed or cancelled).
        std::thread::spawn(move || {
            let _ = write_caption_frames(&layer, &mut stdin);
        });
    }
    *child_h.lock().unwrap() = Some(child);
    // Cancelled while starting: stop it now.
    if *status.lock().unwrap() == ExportStatus::Cancelled {
        kill(child_h);
        let _ = std::fs::remove_file(&part);
        return Ok(());
    }
    let (status, child) = (status.clone(), child_h.clone());

    let err_text = Arc::new(Mutex::new(String::new()));
    let err_t = err_text.clone();
    std::thread::spawn(move || {
        let mut s = String::new();
        let _ = stderr.read_to_string(&mut s);
        *err_t.lock().unwrap() = s;
    });

    let (status_t, child_t) = (status.clone(), child.clone());
    std::thread::spawn(move || {
        for line in BufReader::new(stdout).lines().map_while(Result::ok) {
            // `out_time_ms` is actually microseconds, same as `out_time_us`.
            if let Some(v) = line
                .strip_prefix("out_time_us=")
                .or(line.strip_prefix("out_time_ms="))
                && let Ok(us) = v.trim().parse::<f64>()
            {
                let p = (us / 1e6 / total).clamp(0.0, 1.0) as f32;
                let p = span.0 + p * (span.1 - span.0);
                let mut s = status_t.lock().unwrap();
                if matches!(*s, ExportStatus::Running(_)) {
                    *s = ExportStatus::Running(p);
                }
                ctx.request_repaint();
            }
        }
        // stdout closed: ffmpeg is exiting. Take it out so waiting doesn't hold the lock.
        let taken = child_t.lock().unwrap().take();
        let exit = taken.map(|mut c| c.wait());
        drop(graph);
        let mut s = status_t.lock().unwrap();
        if *s == ExportStatus::Cancelled {
            let _ = std::fs::remove_file(&part);
        } else {
            *s = match exit {
                Some(Ok(code)) if code.success() => finish(&part, out),
                _ => {
                    let _ = std::fs::remove_file(&part);
                    // Give the stderr reader a moment to finish.
                    std::thread::sleep(std::time::Duration::from_millis(100));
                    let e = err_text.lock().unwrap().trim().to_string();
                    ExportStatus::Failed(if e.is_empty() {
                        l("ffmpeg başarısız oldu", "ffmpeg failed").into()
                    } else {
                        e
                    })
                }
            };
        }
        ctx.request_repaint();
    });

    Ok(())
}

/// The first loudness pass: runs `args` (from [`loudness_measure_args`]),
/// reporting progress into the first `share` of the bar. `Ok(None)` when
/// cancelled or the sound is silent.
fn measure_loudness(
    args: Vec<String>,
    total: f64,
    status: &Arc<Mutex<ExportStatus>>,
    child_h: &ChildHandle,
    ctx: &eframe::egui::Context,
    share: f32,
) -> Result<Option<Loudness>> {
    let mut cmd = command("ffmpeg");
    let _graph = super::graph_file::add_args(&mut cmd, args)?;
    let mut child = cmd
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .context(l("ffmpeg başlatılamadı", "Couldn't start ffmpeg"))?;
    let stdout = child.stdout.take().context("no ffmpeg output")?;
    let mut stderr = child.stderr.take().context("no ffmpeg error output")?;
    *child_h.lock().unwrap() = Some(child);
    if *status.lock().unwrap() == ExportStatus::Cancelled {
        kill(child_h);
        return Ok(None);
    }
    let log = std::thread::spawn(move || {
        let mut s = String::new();
        let _ = stderr.read_to_string(&mut s);
        s
    });
    let total = total.max(0.001);
    for line in BufReader::new(stdout).lines().map_while(Result::ok) {
        if let Some(v) = line
            .strip_prefix("out_time_us=")
            .or(line.strip_prefix("out_time_ms="))
            && let Ok(us) = v.trim().parse::<f64>()
        {
            let p = (us / 1e6 / total).clamp(0.0, 1.0) as f32 * share;
            let mut s = status.lock().unwrap();
            if matches!(*s, ExportStatus::Running(_)) {
                *s = ExportStatus::Running(p);
            }
            ctx.request_repaint();
        }
    }
    let taken = child_h.lock().unwrap().take();
    let exit = taken.map(|mut c| c.wait());
    let log = log.join().unwrap_or_default();
    match exit {
        // Taken by cancel.
        None => Ok(None),
        Some(Ok(code)) if code.success() => Ok(Loudness::parse(&log)),
        _ => bail!(
            "{}: {}",
            l("Ses seviyesi ölçülemedi", "Couldn't measure the loudness"),
            log.lines()
                .rev()
                .find(|l| !l.trim().is_empty())
                .unwrap_or("ffmpeg failed")
        ),
    }
}

impl Drop for ExportJob {
    fn drop(&mut self) {
        if matches!(self.status(), ExportStatus::Running(_)) {
            self.cancel();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::media::probe::MediaInfo;
    use crate::project::Rotation;

    fn info(w: u32, h: u32, audio: bool) -> MediaInfo {
        MediaInfo {
            duration: 10.0,
            width: w,
            height: h,
            fps: 30.0,
            has_audio: audio,
            hdr: None,
            still: false,
        }
    }

    /// Exports `p` as the app does and waits for the end; `cancel` stops it
    /// once the unfinished file is there.
    fn run_job(p: &Project, out: &Path, cancel: bool) -> ExportStatus {
        let job = ExportJob::start(p, out.to_path_buf(), Default::default()).unwrap();
        let t = std::time::Instant::now();
        while matches!(job.status(), ExportStatus::Running(_)) {
            assert!(t.elapsed().as_secs() < 60, "too slow");
            if cancel && part_path(out).exists() {
                assert_eq!(std::fs::read(out).unwrap(), b"earlier video");
                job.cancel();
            }
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        // Until the job's threads are done with the file.
        std::thread::sleep(std::time::Duration::from_millis(300));
        job.status()
    }

    /// An earlier video is only replaced by a complete one, and nothing
    /// unfinished stays behind. The project is long enough that its filter
    /// graph goes to ffmpeg in a file.
    #[test]
    #[ignore = "end to end: needs ffmpeg"]
    fn only_a_complete_export_replaces_the_file() {
        let dir = std::env::temp_dir().join(format!("editify_part_{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let src = dir.join("src.mp4");
        let made = command("ffmpeg")
            .args(["-y", "-loglevel", "error", "-f", "lavfi", "-i"])
            .args(["testsrc2=s=320x180:r=30:d=10", "-f", "lavfi", "-i"])
            .args(["sine=d=10", "-c:v", "mpeg4", "-c:a", "aac"])
            .arg(&src)
            .status()
            .unwrap();
        assert!(made.success());
        let info = crate::media::probe::probe(&src).unwrap();
        let mut p = Project::default();
        for i in 0..80 {
            p.add(src.clone(), info.clone());
            let c = p.clips.last_mut().unwrap();
            c.in_s = (i as f64 * 0.37) % 9.0;
            c.out_s = c.in_s + 0.2;
        }
        let out = dir.join("video.mp4");
        std::fs::write(&out, b"earlier video").unwrap();
        let files = || {
            let mut n: Vec<_> = std::fs::read_dir(&dir)
                .unwrap()
                .map(|e| e.unwrap().file_name().into_string().unwrap())
                .collect();
            n.sort();
            n
        };

        assert_eq!(run_job(&p, &out, true), ExportStatus::Cancelled);
        assert_eq!(std::fs::read(&out).unwrap(), b"earlier video");
        assert_eq!(files(), ["src.mp4", "video.mp4"]);

        let mut broken = p.clone();
        broken.clips[40].path = dir.join("gone.mp4");
        assert!(matches!(
            run_job(&broken, &out, false),
            ExportStatus::Failed(_)
        ));
        assert_eq!(std::fs::read(&out).unwrap(), b"earlier video");
        assert_eq!(files(), ["src.mp4", "video.mp4"]);

        // Also with the loudness pass first.
        p.export.loudness_lufs = Some(-14);
        assert_eq!(run_job(&p, &out, false), ExportStatus::Done(out.clone()));
        let made = crate::media::probe::probe(&out).unwrap();
        assert!((made.duration - 16.0).abs() < 0.3, "{}", made.duration);
        assert_eq!(files(), ["src.mp4", "video.mp4"]);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn atempo_chains_outside_range() {
        assert_eq!(atempo_chain(1.0), vec!["atempo=1"]);
        assert_eq!(atempo_chain(1.5), vec!["atempo=1.5"]);
        assert_eq!(atempo_chain(4.0), vec!["atempo=2", "atempo=2"]);
        assert_eq!(atempo_chain(0.25), vec!["atempo=0.5", "atempo=0.5"]);
        assert_eq!(atempo_chain(3.0), vec!["atempo=2", "atempo=1.5"]);
    }

    #[test]
    fn filter_graph_covers_every_clip() {
        let mut p = Project::default();
        p.add("a.mp4".into(), info(1280, 720, true));
        p.add("b.mp4".into(), info(640, 480, false));
        p.clips[0].speed = 2.0;
        p.clips[0].in_s = 2.0;
        p.clips[1].muted = true;
        p.clips[1].rotation = Rotation::R90;

        let g = build_filter_graph(&p, &[]);
        assert!(g.contains("[0:v]setpts=(PTS-STARTPTS)/2,scale=1280:720"));
        assert!(g.contains("[0:a]asetpts=PTS-STARTPTS,atempo=2,"));
        assert!(g.contains("trim=duration=4[v0]"));
        assert!(g.contains("[1:v]setpts=(PTS-STARTPTS)/1,transpose=1,scale=1280:720"));
        assert!(g.contains(
            "anullsrc=r=48000:cl=stereo,apad,atrim=duration=10,asetpts=PTS-STARTPTS[a1]"
        ));
        assert!(!g.contains("[1:a]"));
        assert!(g.ends_with("[v0][a0][v1][a1]concat=n=2:v=1:a=1[outv][outa]"));
    }

    #[test]
    fn output_format_follows_first_clip_rotation() {
        let mut p = Project::default();
        p.add("a.mp4".into(), info(1921, 1080, true));
        p.clips[0].rotation = Rotation::R270;
        assert_eq!(output_format(&p), (1080, 1920, 30.0));
    }

    #[test]
    fn args_seek_each_input() {
        let mut p = Project::default();
        p.add("a.mp4".into(), info(1280, 720, true));
        p.clips[0].in_s = 1.5;
        p.clips[0].out_s = 4.0;
        let a = build_args(&p, Path::new("out.mp4"), VideoEncoder::X264);
        let i = a.iter().position(|x| x == "-ss").unwrap();
        assert_eq!(&a[i..i + 6], ["-ss", "1.5", "-t", "2.5", "-i", "a.mp4"]);
        assert_eq!(a.last().unwrap(), "out.mp4");
    }

    /// A still of the timeline comes out as a PNG of the requested width.
    #[test]
    #[ignore]
    fn renders_a_still_frame() {
        let dir = std::env::temp_dir().join(format!("editify_still_{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let src = dir.join("src.mp4");
        let ok = command("ffmpeg")
            .args([
                "-y",
                "-loglevel",
                "error",
                "-f",
                "lavfi",
                "-i",
                "testsrc=size=640x360:rate=30:duration=2",
            ])
            .args([
                "-f",
                "lavfi",
                "-i",
                "sine=frequency=440:duration=2",
                "-shortest",
            ])
            .arg(&src)
            .status()
            .unwrap()
            .success();
        assert!(ok);
        let mut p = Project::default();
        p.add(src.clone(), crate::media::probe::probe(&src).unwrap());
        p.add_title(crate::titles::Title::default());
        let out = dir.join("still.png");
        render_still(&p, 1.0, &out, 320).unwrap();
        let png = std::fs::read(&out).unwrap();
        assert_eq!(&png[1..4], b"PNG");
        let width = u32::from_be_bytes(png[16..20].try_into().unwrap());
        assert_eq!(width, 320);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn loudness_report_is_read_and_turned_into_a_second_pass() {
        let log = "[Parsed_loudnorm_1 @ 0x1]\n{\n\t\"input_i\" : \"-27.61\",\n\t\"input_tp\" : \"-4.47\",\n\t\"input_lra\" : \"18.06\",\n\t\"input_thresh\" : \"-39.20\",\n\t\"output_i\" : \"-16.58\",\n\t\"target_offset\" : \"0.58\"\n}\n";
        let m = Loudness::parse(log).unwrap();
        assert_eq!((m.i, m.tp, m.offset), (-27.61, -4.47, 0.58));
        let f = m.filter(-14.0);
        assert!(f.starts_with("loudnorm=I=-14:TP=-1.5:") && f.contains("measured_I=-27.61"));
        assert!(f.contains("linear=true") && f.ends_with("aresample=48000"));
        // Silence can't be normalised.
        assert!(Loudness::parse(&log.replace("-27.61", "-inf")).is_none());
        assert!(Loudness::parse("no report").is_none());
    }

    #[test]
    fn dim_and_loudness_join_the_graph() {
        let mut p = Project::default();
        p.add("/tmp/a.mp4".into(), info(640, 360, true));
        p.dim = 0.25;
        let g = build_filter_graph(&p, &[]);
        assert!(
            g.contains("drawbox=x=0:y=0:w=iw:h=ih:color=black@0.25:t=fill"),
            "{g}"
        );
        assert!(g.contains("[outv]"));
        p.export.loudness_lufs = Some(-14);
        let args = loudness_measure_args(&p, -14.0).unwrap();
        let fc = &args[args.iter().position(|a| a == "-filter_complex").unwrap() + 1];
        assert!(fc.ends_with("[pre]loudnorm=I=-14:TP=-1.5:LRA=11:print_format=json[out]"));
        let m = Loudness {
            i: -30.0,
            tp: -10.0,
            lra: 5.0,
            thresh: -40.0,
            offset: 0.0,
        };
        let a = build_args_with(&p, Path::new("/tmp/o.mp4"), VideoEncoder::X264, Some(&m));
        let fc = &a[a.iter().position(|x| x == "-filter_complex").unwrap() + 1];
        assert!(fc.contains("[prenorm]loudnorm=I=-14") && fc.ends_with("[outa]"));
        assert_eq!(fc.matches("[outa]").count(), 1);
    }

    /// Loudness, dimming, CRF and bilingual subtitles in a real export:
    /// `cargo test -- --ignored youtube_ready`.
    #[test]
    #[ignore]
    fn youtube_ready_export() {
        use crate::media::probe::probe;
        use crate::subtitles::{Caption, Word};
        let dir = std::env::temp_dir().join("editify_e2e_yt");
        std::fs::create_dir_all(&dir).unwrap();
        let src = dir.join("grey.mp4");
        assert!(
            command("ffmpeg")
                .args(["-y", "-loglevel", "error", "-f", "lavfi", "-i"])
                .arg("color=c=0x808080:s=640x360:r=25:d=4")
                .args([
                    "-f",
                    "lavfi",
                    "-i",
                    "sine=frequency=330:duration=4,volume=-28dB"
                ])
                .args(["-shortest", "-pix_fmt", "yuv420p"])
                .arg(&src)
                .status()
                .unwrap()
                .success()
        );
        let mut p = Project::default();
        p.add(src.clone(), probe(&src).unwrap());
        p.dim = 0.25;
        p.export.crf = Some(20);
        p.export.loudness_lufs = Some(-14);
        p.caption_style.bilingual = true;
        p.clips[0].captions = vec![Caption {
            translation: Some("Merhaba dünya".into()),
            words: vec![Word {
                text: "Hello world".into(),
                start: 2.0,
                end: 3.5,
            }],
        }];
        let out = dir.join("yt.mp4");
        let job = ExportJob::start(&p, out.clone(), eframe::egui::Context::default()).unwrap();
        let started = std::time::Instant::now();
        let mut seen_progress = 0.0f32;
        loop {
            match job.status() {
                ExportStatus::Running(v) => seen_progress = seen_progress.max(v),
                ExportStatus::Done(_) => break,
                s => panic!("{s:?}"),
            }
            assert!(started.elapsed().as_secs() < 120, "export took too long");
            std::thread::sleep(std::time::Duration::from_millis(50));
        }
        // Loudness: measured again on the result.
        let o = command("ffmpeg")
            .args(["-hide_banner", "-nostats", "-i"])
            .arg(&out)
            .args(["-af", "loudnorm=print_format=json", "-f", "null", "-"])
            .output()
            .unwrap();
        let m = Loudness::parse(&String::from_utf8_lossy(&o.stderr)).unwrap();
        eprintln!("output loudness {} LUFS, peak {} dBTP", m.i, m.tp);
        assert!((m.i + 14.0).abs() < 1.0, "loudness {}", m.i);
        assert!(m.tp <= -1.0, "true peak {}", m.tp);
        // A frame as RGB, at time `t`.
        let frame = |t: &str| -> Vec<u8> {
            command("ffmpeg")
                .args(["-loglevel", "error", "-ss", t, "-i"])
                .arg(&out)
                .args(["-frames:v", "1", "-f", "rawvideo", "-pix_fmt", "rgb24", "-"])
                .output()
                .unwrap()
                .stdout
        };
        // Grey 128 darkened by 25 % ≈ 96.
        let f = frame("0.5");
        let mid = (180 * 640 + 320) * 3;
        assert!((f[mid] as i32 - 96).abs() <= 6, "dimmed grey is {}", f[mid]);
        // While the subtitle shows: white text above, yellow translation below.
        let f = frame("2.5");
        let rows_with = |want: &dyn Fn(&[u8]) -> bool| -> Vec<usize> {
            (0..360)
                .filter(|y| f[y * 640 * 3..(y + 1) * 640 * 3].chunks(3).any(want))
                .collect()
        };
        let white = rows_with(&|p| p[0] > 235 && p[1] > 235 && p[2] > 235);
        let yellow = rows_with(&|p| p[0] > 220 && p[1] > 180 && p[2] < 90);
        assert!(!white.is_empty() && !yellow.is_empty(), "both lines drawn");
        assert!(
            white.iter().sum::<usize>() / white.len() < yellow.iter().sum::<usize>() / yellow.len(),
            "translation under the text"
        );
    }

    /// Renders real files with ffmpeg: `cargo test -- --ignored`.
    #[test]
    #[ignore]
    fn end_to_end_export() {
        use crate::media::probe::probe;

        let dir = std::env::temp_dir().join("editify_e2e");
        std::fs::create_dir_all(&dir).unwrap();
        let a = dir.join("a.mp4");
        let b = dir.join("b.mp4");
        let ff = |args: &[&str]| {
            assert!(command("ffmpeg").args(args).status().unwrap().success());
        };
        ff(&[
            "-y",
            "-loglevel",
            "error",
            "-f",
            "lavfi",
            "-i",
            "testsrc=duration=10:size=1280x720:rate=30",
            "-f",
            "lavfi",
            "-i",
            "sine=frequency=440:duration=10",
            "-shortest",
            "-pix_fmt",
            "yuv420p",
            a.to_str().unwrap(),
        ]);
        ff(&[
            "-y",
            "-loglevel",
            "error",
            "-f",
            "lavfi",
            "-i",
            "testsrc2=duration=6:size=640x480:rate=25",
            "-pix_fmt",
            "yuv420p",
            b.to_str().unwrap(),
        ]);

        let mut p = Project::default();
        p.add(a.clone(), probe(&a).unwrap());
        p.add(b.clone(), probe(&b).unwrap());
        // a: trimmed 2..8 at 2x -> 3s; split into two pieces. b: muted + rotated -> 6s.
        p.clips[0].in_s = 2.0;
        p.clips[0].out_s = 8.0;
        p.clips[0].speed = 2.0;
        assert!(p.split_at(1.0));
        p.clips[2].rotation = Rotation::R90;
        p.clips[2].muted = true;
        p.move_clip(2, 0);
        assert!((p.duration() - 9.0).abs() < 1e-6);

        let out = dir.join("out.mp4");
        let ok = command("ffmpeg")
            .args(build_args(&p, &out, encoder::detect().unwrap()))
            .stdout(Stdio::null())
            .status()
            .unwrap();
        assert!(ok.success());

        // First clip is b rotated 90° -> 480x640 output.
        let info = probe(&out).unwrap();
        assert_eq!((info.width, info.height), (480, 640));
        assert!(info.has_audio);
        assert!(
            (info.duration - 9.0).abs() < 0.2,
            "duration {}",
            info.duration
        );
    }

    /// The video's opening and closing, with a transition in between.
    /// Renders with ffmpeg: `cargo test -- --ignored`.
    #[test]
    #[ignore]
    fn opening_and_closing_export() {
        use crate::edge_fade::{EdgeColor, EdgeFade};
        use crate::media::probe::probe;

        let dir = std::env::temp_dir().join("editify_edges");
        std::fs::create_dir_all(&dir).unwrap();
        let src = dir.join("src.mp4");
        assert!(
            command("ffmpeg")
                .args(["-y", "-loglevel", "error", "-f", "lavfi", "-i"])
                .arg("color=c=0x808080:s=320x240:r=30:d=4")
                .args(["-f", "lavfi", "-i", "sine=frequency=440:duration=4"])
                .args(["-shortest", "-pix_fmt", "yuv420p"])
                .arg(&src)
                .status()
                .unwrap()
                .success()
        );
        let mut p = Project::default();
        p.add(src.clone(), probe(&src).unwrap());
        p.add(src.clone(), probe(&src).unwrap());
        p.clips[0].transition.kind = crate::media::transition::TransitionKind::Fade;
        p.opening = EdgeFade {
            color: EdgeColor::Black,
            duration: 1.0,
        };
        p.closing = EdgeFade {
            color: EdgeColor::White,
            duration: 1.0,
        };

        let out = dir.join("out.mp4");
        let ok = command("ffmpeg")
            .args(build_args(&p, &out, encoder::detect().unwrap()))
            .stdout(Stdio::null())
            .status()
            .unwrap();
        assert!(ok.success());
        let info = probe(&out).unwrap();
        assert!(
            (info.duration - 8.0).abs() < 0.2,
            "duration {}",
            info.duration
        );

        // Mean grey level of the exported picture at `t`.
        let grey = |t: f64| {
            let raw = command("ffmpeg")
                .args(["-loglevel", "error", "-ss", &num(t), "-i"])
                .arg(&out)
                .args(["-frames:v", "1", "-f", "rawvideo", "-pix_fmt", "gray", "-"])
                .output()
                .unwrap()
                .stdout;
            raw.iter().map(|&v| v as f64).sum::<f64>() / raw.len() as f64
        };
        assert!(grey(0.0) < 20.0, "starts black: {}", grey(0.0));
        assert!(
            (grey(4.0) - 128.0).abs() < 20.0,
            "middle untouched: {}",
            grey(4.0)
        );
        assert!(grey(7.95) > 230.0, "ends white: {}", grey(7.95));
        // The sound rises at the start too.
        let level = |t: f64| {
            let o = command("ffmpeg")
                .args(["-hide_banner", "-ss", &num(t), "-t", "0.1", "-i"])
                .arg(&out)
                .args(["-af", "volumedetect", "-f", "null", "-"])
                .output()
                .unwrap();
            let e = String::from_utf8_lossy(&o.stderr).into_owned();
            let v = e.split("mean_volume: ").nth(1).unwrap();
            v.split(' ').next().unwrap().parse::<f64>().unwrap()
        };
        assert!(
            level(0.0) < level(4.0) - 10.0,
            "{} vs {}",
            level(0.0),
            level(4.0)
        );
    }

    /// Speech alone (no video): exported over the black picture. Renders
    /// with ffmpeg: `cargo test -- --ignored`.
    #[test]
    #[ignore]
    fn speech_without_video_exports_over_black() {
        use crate::media::probe::probe;

        let dir = std::env::temp_dir().join("editify_black");
        std::fs::create_dir_all(&dir).unwrap();
        let wav = dir.join("speech.wav");
        assert!(
            command("ffmpeg")
                .args(["-y", "-loglevel", "error", "-f", "lavfi", "-i"])
                .arg("sine=frequency=300:duration=4")
                .arg(&wav)
                .status()
                .unwrap()
                .success()
        );
        let mut p = Project::default();
        p.add_voiceover(crate::voiceover::Voiceover {
            path: wav,
            duration: 4.0,
            file_len: 4.0,
            enhance: false,
            fade_in: 0.5,
            fade_out: 1.0,
            ..Default::default()
        });
        p.add_black(crate::project::black_frame().unwrap(), 4.0);

        let out = dir.join("out.mp4");
        let ok = command("ffmpeg")
            .args(build_args(&p, &out, encoder::detect().unwrap()))
            .stdout(Stdio::null())
            .status()
            .unwrap();
        assert!(ok.success());
        let info = probe(&out).unwrap();
        assert_eq!((info.width, info.height), crate::project::BLACK_SIZE);
        assert!(info.has_audio, "the speech is in the export");
        assert!(
            (info.duration - 4.0).abs() < 0.2,
            "duration {}",
            info.duration
        );

        // The picture is black.
        let png = dir.join("frame.png");
        render_still(&p, 2.0, &png, 64).unwrap();
        let raw = command("ffmpeg")
            .args(["-loglevel", "error", "-i"])
            .arg(&png)
            .args(["-f", "rawvideo", "-pix_fmt", "gray", "-"])
            .output()
            .unwrap()
            .stdout;
        assert!(!raw.is_empty() && raw.iter().all(|&v| v < 20));
    }

    #[test]
    fn fades_follow_the_clip_even_from_the_middle() {
        let mut p = Project::default();
        p.add("a.mp4".into(), info(1280, 720, true));
        assert!(p.clips[0].fade_filter(0.0).is_none());
        p.clips[0].fade_in = 1.0;
        p.clips[0].fade_out = 2.0;
        let f = p.clips[0].fade_filter(0.0).unwrap();
        assert_eq!(
            f,
            "volume='clip((t+0)/1,0,1)*clip((10-t)/2,0,1)':eval=frame"
        );
        // Starting 4 s in: the fade-in is long done, the fade-out still ends
        // the clip (6 s of stream left).
        let mut late = p.clips[0].clone();
        late.in_s = 4.0;
        assert_eq!(
            late.fade_filter(4.0).unwrap(),
            "volume='clip((t+4)/1,0,1)*clip((6-t)/2,0,1)':eval=frame"
        );
    }

    /// HEVC and GIF exports: right codec, size, frame rate; GIF has no sound.
    #[test]
    #[ignore]
    fn hevc_and_gif_export() {
        use crate::media::export_settings::Codec;
        use crate::media::probe::probe;
        let dir = std::env::temp_dir().join("editify_e2e");
        std::fs::create_dir_all(&dir).unwrap();
        let src = dir.join("hd3.mp4");
        let ok = command("ffmpeg")
            .args([
                "-y",
                "-loglevel",
                "error",
                "-f",
                "lavfi",
                "-i",
                "testsrc2=s=1280x720:r=30:d=2",
                "-f",
                "lavfi",
                "-i",
                "sine=frequency=440:duration=2",
                "-shortest",
                "-pix_fmt",
                "yuv420p",
            ])
            .arg(&src)
            .status()
            .unwrap();
        assert!(ok.success());
        let mut p = Project::default();
        p.add(src.clone(), probe(&src).unwrap());
        let enc = crate::media::encoder::detect().unwrap();
        let stream = |f: &Path, what: &str| {
            let o = command("ffprobe")
                .args(["-v", "error", "-select_streams", what, "-show_entries"])
                .args([
                    "stream=codec_name,width,height,r_frame_rate",
                    "-of",
                    "csv=p=0",
                ])
                .arg(f)
                .output()
                .unwrap();
            String::from_utf8_lossy(&o.stdout).trim().to_string()
        };
        let run = |p: &Project, out: &Path| {
            let st = command("ffmpeg")
                .args(build_args(p, out, enc))
                .stdout(std::process::Stdio::null())
                .status()
                .unwrap();
            assert!(st.success(), "{}", out.display());
        };

        if crate::media::encoder::hevc() {
            p.export.codec = Codec::Hevc;
            let out = dir.join("hevc.mp4");
            run(&p, &out);
            let v = stream(&out, "v:0");
            eprintln!("hevc: {v}");
            assert!(v.starts_with("hevc,1280,720"), "{v}");
            assert!(stream(&out, "a:0").starts_with("aac"));
        } else {
            eprintln!("no HEVC encoder here; skipping the HEVC part");
        }

        p.export.codec = Codec::Gif;
        let out = dir.join("anim.gif");
        run(&p, &out);
        let v = stream(&out, "v:0");
        eprintln!("gif: {v}");
        assert!(v.starts_with("gif,640,360,15/1"), "{v}");
        assert_eq!(stream(&out, "a"), "");
    }

    /// Clip fades: silent at the very start and end, full in the middle.
    #[test]
    #[ignore]
    fn clip_fades_export() {
        use crate::media::probe::probe;
        let dir = std::env::temp_dir().join("editify_e2e");
        std::fs::create_dir_all(&dir).unwrap();
        let src = dir.join("tone4.mp4");
        let ok = command("ffmpeg")
            .args([
                "-y",
                "-loglevel",
                "error",
                "-f",
                "lavfi",
                "-i",
                "color=c=gray:s=160x120:r=25:d=4",
                "-f",
                "lavfi",
                "-i",
                "sine=frequency=440:duration=4",
                "-shortest",
                "-pix_fmt",
                "yuv420p",
            ])
            .arg(&src)
            .status()
            .unwrap();
        assert!(ok.success());
        let mut p = Project::default();
        p.add(src.clone(), probe(&src).unwrap());
        p.clips[0].fade_in = 1.0;
        p.clips[0].fade_out = 1.0;
        let out = dir.join("faded.mp4");
        let st = command("ffmpeg")
            .args(build_args(
                &p,
                &out,
                crate::media::encoder::detect().unwrap(),
            ))
            .stdout(std::process::Stdio::null())
            .status()
            .unwrap();
        assert!(st.success());
        let audio = command("ffmpeg")
            .args(["-v", "error", "-i"])
            .arg(&out)
            .args(["-ac", "1", "-ar", "48000", "-f", "f32le", "-"])
            .output()
            .unwrap()
            .stdout;
        let a: Vec<f32> = audio
            .as_chunks::<4>()
            .0
            .iter()
            .map(|b| f32::from_le_bytes(*b))
            .collect();
        let rms = |t0: f64, t1: f64| {
            let s = &a[(t0 * 48_000.0) as usize..((t1 * 48_000.0) as usize).min(a.len())];
            (s.iter().map(|x| (*x as f64).powi(2)).sum::<f64>() / s.len() as f64).sqrt()
        };
        let (start, mid, end) = (rms(0.0, 0.1), rms(1.8, 2.2), rms(3.85, 3.95));
        eprintln!("rms start {start:.4}, middle {mid:.4}, end {end:.4}");
        assert!(start < mid * 0.15, "fade in");
        assert!(end < mid * 0.2, "fade out");
    }

    /// Export with the enhancement chain on: output must land on -14 LUFS.
    #[test]
    #[ignore]
    fn end_to_end_enhanced_export() {
        use crate::media::enhance::{TARGET_I, analyze};
        use crate::media::probe::probe;
        use crate::project::EnhanceState;

        let dir = std::env::temp_dir().join("editify_e2e");
        std::fs::create_dir_all(&dir).unwrap();
        let src = dir.join("quiet_noisy.mp4");
        let ok = command("ffmpeg")
            .args([
                "-y",
                "-loglevel",
                "error",
                "-f",
                "lavfi",
                "-i",
                "testsrc=duration=8:size=320x240:rate=25",
                "-f",
                "lavfi",
                "-i",
                "sine=frequency=300:duration=8,volume='0.15*lt(mod(t,2),1.2)':eval=frame",
                "-f",
                "lavfi",
                "-i",
                "anoisesrc=a=0.004:c=pink:d=8",
                "-filter_complex",
                "[1][2]amix=inputs=2:normalize=0[a]",
                "-map",
                "0:v",
                "-map",
                "[a]",
                "-shortest",
                "-pix_fmt",
                "yuv420p",
            ])
            .arg(&src)
            .status()
            .unwrap();
        assert!(ok.success());

        let mut p = Project::default();
        p.add(src.clone(), probe(&src).unwrap());
        p.clips[0].in_s = 1.0;
        p.clips[0].out_s = 7.0;
        p.clips[0].enhance = true;
        assert!(p.clips[0].needs_analysis());
        let range = p.clips[0].range();
        let analysis = analyze(&src, Some((range.0, range.1 - range.0))).unwrap();
        p.clips[0].enhance_state = EnhanceState::Ready { range, analysis };
        assert!(p.clips[0].enhance_ready().is_some());
        assert!(build_filter_graph(&p, &[]).contains("loudnorm="));

        let out = dir.join("enhanced_out.mp4");
        let ok = command("ffmpeg")
            .args(build_args(&p, &out, encoder::detect().unwrap()))
            .stdout(Stdio::null())
            .status()
            .unwrap();
        assert!(ok.success());

        let log = command("ffmpeg")
            .args(["-hide_banner", "-nostdin", "-i"])
            .arg(&out)
            .args([
                "-vn",
                "-af",
                "loudnorm=print_format=json",
                "-f",
                "null",
                "-",
            ])
            .output()
            .unwrap();
        let log = String::from_utf8_lossy(&log.stderr);
        let i: f64 = log
            .lines()
            .find_map(|l| l.trim().strip_prefix("\"input_i\" : \""))
            .and_then(|v| v.trim_end_matches(['"', ',']).parse().ok())
            .expect("loudness measured");
        assert!((i - TARGET_I).abs() < 1.0, "output loudness {i}");
    }

    fn with_caption(p: &mut Project) {
        use crate::subtitles::{Caption, Word};
        p.clips[0].captions = vec![Caption {
            translation: None,
            words: vec![
                Word {
                    text: "Merhaba".into(),
                    start: 1.0,
                    end: 1.6,
                },
                Word {
                    text: "dünya".into(),
                    start: 1.6,
                    end: 2.4,
                },
            ],
        }];
    }

    #[test]
    fn captions_add_an_overlay_input() {
        let mut p = Project::default();
        p.add("a.mp4".into(), info(1280, 720, true));
        with_caption(&mut p);
        let g = build_filter_graph(&p, &[]);
        assert!(g.contains("[vj][1:v]overlay=0:"), "{g}");
        assert!(g.ends_with("[outv]"));
        let a = build_args(&p, Path::new("o.mp4"), VideoEncoder::X264);
        let i = a.iter().position(|x| x == "pipe:0").unwrap();
        assert_eq!(a[i - 1], "-i");
        assert!(a.contains(&"rgba".to_string()));
    }

    #[test]
    fn caption_stream_has_one_band_per_frame() {
        let mut p = Project::default();
        p.add(
            "a.mp4".into(),
            MediaInfo {
                duration: 3.0,
                width: 320,
                height: 240,
                fps: 10.0,
                has_audio: false,
                hdr: None,
                still: false,
            },
        );
        with_caption(&mut p);
        let mut buf = Vec::new();
        write_caption_frames(&p, &mut buf).unwrap();
        let (bh, _) = band_geometry(&p.caption_style, 320, 240);
        let frame = (320 * bh * 4) as usize;
        assert_eq!(buf.len(), frame * 31);
        // Frame 0 (t=0) is empty, frame 12 (t=1.2) shows the caption.
        assert!(buf[..frame].iter().all(|b| *b == 0));
        assert!(buf[12 * frame..13 * frame].iter().any(|b| *b != 0));
    }

    /// Burned-in captions appear in the exported video: `cargo test -- --ignored`.
    #[test]
    #[ignore]
    fn end_to_end_captioned_export() {
        use crate::media::probe::probe;
        use crate::subtitles::render::band_geometry;
        let dir = std::env::temp_dir().join("editify_e2e");
        std::fs::create_dir_all(&dir).unwrap();
        let src = dir.join("blue.mp4");
        // Plain blue video: any white/yellow pixels must come from captions.
        assert!(
            command("ffmpeg")
                .args([
                    "-y",
                    "-loglevel",
                    "error",
                    "-f",
                    "lavfi",
                    "-i",
                    "color=c=blue:s=640x360:r=25:d=4",
                    "-f",
                    "lavfi",
                    "-i",
                    "anullsrc=r=48000:cl=stereo",
                    "-t",
                    "4",
                    "-pix_fmt",
                    "yuv420p"
                ])
                .arg(&src)
                .status()
                .unwrap()
                .success()
        );
        let mut p = Project::default();
        p.add(src.clone(), probe(&src).unwrap());
        with_caption(&mut p);
        let out = dir.join("captioned.mp4");
        let mut child = command("ffmpeg")
            .args(build_args(&p, &out, encoder::detect().unwrap()))
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .spawn()
            .unwrap();
        let mut stdin = child.stdin.take().unwrap();
        write_caption_frames(&p, &mut stdin).unwrap();
        drop(stdin);
        assert!(child.wait().unwrap().success());

        let frame_at = |t: &str| {
            command("ffmpeg")
                .args(["-loglevel", "error", "-ss", t, "-i"])
                .arg(&out)
                .args(["-frames:v", "1", "-f", "rawvideo", "-pix_fmt", "rgb24", "-"])
                .output()
                .unwrap()
                .stdout
        };
        let (bh, top) = band_geometry(&p.caption_style, 640, 360);
        let bright_in_band = |f: &[u8]| {
            f.as_chunks::<3>()
                .0
                .iter()
                .enumerate()
                .filter(|(i, px)| {
                    let y = (*i / 640) as u32;
                    y >= top && y < top + bh && px[0] > 200 && px[1] > 180
                })
                .count()
        };
        assert_eq!(
            bright_in_band(&frame_at("0.3")),
            0,
            "no caption before speech"
        );
        assert!(
            bright_in_band(&frame_at("1.2")) > 300,
            "caption visible while spoken"
        );
        assert!(
            bright_in_band(&frame_at("3.5")) == 0,
            "caption gone after hold"
        );
    }

    #[test]
    fn vertical_format_crops_every_clip_to_1080x1920() {
        use crate::media::framing::{Fill, OutputFormat};
        let mut p = Project::default();
        p.add("a.mp4".into(), info(1920, 1080, true));
        p.add("b.mp4".into(), info(1080, 1920, true));
        p.format = OutputFormat::Vertical;
        assert_eq!(output_format(&p).0, 1080);
        assert_eq!(output_format(&p).1, 1920);
        let g = build_filter_graph(&p, &[]);
        assert!(g.contains("[0:v]setpts=(PTS-STARTPTS)/1,scale=1080:1920:force_original_aspect_ratio=increase,crop="));
        assert!(g.contains("[1:v]setpts=(PTS-STARTPTS)/1,scale=1080:1920:force_original_aspect_ratio=increase,crop="));
        p.fill = Fill::Blur;
        let g = build_filter_graph(&p, &[]);
        assert!(
            g.contains("split[c0f][c0b];") && g.contains("split[c1f][c1b];"),
            "{g}"
        );
    }

    /// Landscape test video exported as 9:16 three ways, for checking frames:
    /// `cargo test -- --ignored vertical_exports`.
    #[test]
    #[ignore]
    fn vertical_exports() {
        use crate::media::framing::{Fill, OutputFormat};
        use crate::media::probe::probe;
        let dir = std::env::temp_dir().join("editify_e2e");
        std::fs::create_dir_all(&dir).unwrap();
        let src = dir.join("wide.mp4");
        assert!(
            command("ffmpeg")
                .args([
                    "-y",
                    "-loglevel",
                    "error",
                    "-f",
                    "lavfi",
                    "-i",
                    "testsrc2=s=1280x720:r=25:d=2",
                    "-f",
                    "lavfi",
                    "-i",
                    "anullsrc=r=48000:cl=stereo",
                    "-t",
                    "2",
                    "-pix_fmt",
                    "yuv420p"
                ])
                .arg(&src)
                .status()
                .unwrap()
                .success()
        );
        for (name, fill, framing) in [
            ("left", Fill::Crop, -1.0),
            ("right", Fill::Crop, 1.0),
            ("blur", Fill::Blur, 0.0),
        ] {
            let mut p = Project::default();
            p.add(src.clone(), probe(&src).unwrap());
            p.format = OutputFormat::Vertical;
            p.fill = fill;
            p.clips[0].framing = (framing, 0.0);
            let out = dir.join(format!("vertical_{name}.mp4"));
            assert!(
                command("ffmpeg")
                    .args(build_args(&p, &out, encoder::detect().unwrap()))
                    .stdout(Stdio::null())
                    .status()
                    .unwrap()
                    .success()
            );
            let i = probe(&out).unwrap();
            assert_eq!((i.width, i.height), (1080, 1920), "{name}");
        }
    }

    #[test]
    fn music_is_the_last_input_and_is_mixed() {
        use crate::media::music::Music;
        let mut p = Project::default();
        p.add("a.mp4".into(), info(1280, 720, true));
        p.music = Some(Music {
            path: "song.mp3".into(),
            duration: 100.0,
            ..Music::default()
        });
        let g = build_filter_graph(&p, &[]);
        assert!(g.contains("concat=n=1:v=1:a=1[outv][va]"), "{g}");
        assert!(g.contains("[1:a]aresample=48000"), "{g}");
        assert!(g.contains("[mus][va_sc]sidechaincompress"));
        assert!(g.ends_with("[outa]"));
        // With captions, the caption layer is input 1 and the music input 2.
        with_caption(&mut p);
        let g = build_filter_graph(&p, &[]);
        assert!(
            g.contains("[2:a]aresample=48000") && g.contains("[vj][1:v]overlay"),
            "{g}"
        );
        let a = build_args(&p, Path::new("o.mp4"), VideoEncoder::X264);
        let pipe = a.iter().position(|x| x == "pipe:0").unwrap();
        let song = a.iter().position(|x| x == "song.mp3").unwrap();
        assert!(pipe < song);
    }

    /// Music dips under speech: `cargo test -- --ignored music_ducks_under_speech`.
    #[cfg(target_os = "macos")]
    #[test]
    #[ignore]
    fn music_ducks_under_speech() {
        use crate::media::music::{Music, probe_audio};
        use crate::media::probe::probe;
        let dir = std::env::temp_dir().join("editify_music");
        std::fs::create_dir_all(&dir).unwrap();
        // Voice: speech, then 3 s of silence.
        let speech = dir.join("speech.aiff");
        if !crate::testing::say(
            "Yelda",
            "Merhaba arkadaşlar, bugün size yeni bir özellik göstereceğim. [[slnc 3000]] Tamam.",
            &speech,
        ) {
            return;
        }
        let video = dir.join("talk.mp4");
        assert!(
            command("ffmpeg")
                .args([
                    "-y",
                    "-loglevel",
                    "error",
                    "-f",
                    "lavfi",
                    "-i",
                    "color=c=gray:s=640x360:r=25",
                    "-i"
                ])
                .arg(&speech)
                .args(["-shortest", "-pix_fmt", "yuv420p", "-c:a", "aac"])
                .arg(&video)
                .status()
                .unwrap()
                .success()
        );
        // "Music": a steady 50 Hz tone, below the voice so it can be measured on its own.
        let song = dir.join("tone.m4a");
        assert!(
            command("ffmpeg")
                .args([
                    "-y",
                    "-loglevel",
                    "error",
                    "-f",
                    "lavfi",
                    "-i",
                    "sine=frequency=50:duration=20",
                    "-c:a",
                    "aac"
                ])
                .arg(&song)
                .status()
                .unwrap()
                .success()
        );

        let tone_level = |duck: f32, from: f64, len: f64| -> f64 {
            let mut p = Project::default();
            p.add(video.clone(), probe(&video).unwrap());
            p.music = Some(Music {
                path: song.clone(),
                duration: probe_audio(&song).unwrap(),
                duck,
                volume_db: -6.0,
                fade_in: 0.0,
                fade_out: 0.0,
                ..Music::default()
            });
            let out = dir.join(format!("mixed_{duck}.mp4"));
            assert!(
                command("ffmpeg")
                    .args(build_args(&p, &out, encoder::detect().unwrap()))
                    .stdout(Stdio::null())
                    .status()
                    .unwrap()
                    .success()
            );
            let log = command("ffmpeg")
                .args([
                    "-hide_banner",
                    "-nostdin",
                    "-ss",
                    &num(from),
                    "-t",
                    &num(len),
                    "-i",
                ])
                .arg(&out)
                .args([
                    "-vn",
                    "-af",
                    "lowpass=f=70,lowpass=f=70,astats",
                    "-f",
                    "null",
                    "-",
                ])
                .output()
                .unwrap();
            String::from_utf8_lossy(&log.stderr)
                .lines()
                .rev()
                .find_map(|l| {
                    l.split_once("RMS level dB:")
                        .and_then(|(_, v)| v.trim().parse().ok())
                })
                .unwrap()
        };
        // Speech runs ~0-4 s, silence ~4.5-6.5 s.
        let (talk_ducked, quiet_ducked) = (tone_level(1.0, 1.0, 2.5), tone_level(1.0, 5.0, 1.0));
        let (talk_plain, quiet_plain) = (tone_level(0.0, 1.0, 2.5), tone_level(0.0, 5.0, 1.0));
        eprintln!(
            "ducked: talk {talk_ducked:.1} dB / pause {quiet_ducked:.1} dB; plain: talk {talk_plain:.1} / pause {quiet_plain:.1}"
        );
        assert!(
            quiet_ducked - talk_ducked > 6.0,
            "music should dip under speech"
        );
        assert!(
            (quiet_plain - talk_plain).abs() < 2.0,
            "no ducking when it is off"
        );
    }

    #[test]
    fn inputs_stay_in_order_with_captions_titles_and_music() {
        use crate::media::music::Music;
        use crate::media::transition::{Transition, TransitionKind};
        use crate::titles::{Prepared, Title};
        let mut p = Project::default();
        p.add("a.mp4".into(), info(1280, 720, true));
        p.add("b.mp4".into(), info(1280, 720, true));
        p.clips[0].transition = Transition {
            kind: TransitionKind::Wipe,
            duration: 1.0,
            ..Default::default()
        };
        with_caption(&mut p);
        p.music = Some(Music {
            path: "song.mp3".into(),
            duration: 100.0,
            ..Music::default()
        });
        let img = |n: &str| Prepared {
            path: n.into(),
            width: 200,
            height: 80,
            steps: false,
        };
        let titles = vec![
            (Title::default(), img("t1.rgba")),
            (Title::default(), img("t2.rgba")),
        ];
        let g = build_filter_graph(&p, &titles);
        // Clips 0-1, captions 2, titles 3-4, music 5.
        assert!(
            g.contains(
                "tpad=start_mode=clone:start_duration=0:stop_mode=clone:stop_duration=0.5[v0]"
            ),
            "{g}"
        );
        assert!(
            g.contains("[v0][v1]xfade=transition=wipeleft:duration=1:offset=9.5[vj]"),
            "{g}"
        );
        assert!(g.contains("[a0][a1]concat=n=2:v=0:a=1[va]"), "{g}");
        assert!(g.contains("[vj][2:v]overlay=0:"), "{g}");
        assert!(
            g.contains("[3:v]loop") && g.contains("[vc][t3]overlay"),
            "{g}"
        );
        assert!(
            g.contains("[4:v]loop") && g.contains("[vt0][t4]overlay"),
            "{g}"
        );
        assert!(g.contains("[vt1]format=yuv420p[outv]"), "{g}");
        assert!(g.contains("[5:a]aresample"), "{g}");
        assert!(g.ends_with("[outa]"));
    }

    #[test]
    fn plain_cuts_between_transitions_are_concatenated() {
        use crate::media::transition::{Transition, TransitionKind};
        let mut p = Project::default();
        for name in ["a.mp4", "b.mp4", "c.mp4"] {
            p.add(name.into(), info(640, 360, false));
        }
        p.clips[1].transition = Transition {
            kind: TransitionKind::Fade,
            duration: 2.0,
            ..Default::default()
        };
        let g = build_filter_graph(&p, &[]);
        assert!(g.contains("[v0][v1]concat=n=2:v=1:a=0[x1]"), "{g}");
        // Clip 1 is 10 s plus 1 s held at its end; the fade starts 1 s before the cut.
        assert!(
            g.contains("[x1][v2]xfade=transition=fade:duration=2:offset=19[outv]"),
            "{g}"
        );
        assert!((p.duration() - 30.0).abs() < 1e-9);
    }

    /// Titles, a transition and music in one export:
    /// `cargo test -- --ignored titles_and_transitions_export`.
    #[test]
    #[ignore]
    fn titles_and_transitions_export() {
        use crate::media::music::Music;
        use crate::media::probe::probe;
        use crate::media::transition::{Transition, TransitionKind};
        use crate::titles::{Animation, Title};
        let dir = std::env::temp_dir().join("editify_titles");
        std::fs::create_dir_all(&dir).unwrap();
        let make = |name: &str, color: &str| {
            let p = dir.join(name);
            assert!(
                command("ffmpeg")
                    .args(["-y", "-loglevel", "error", "-f", "lavfi", "-i"])
                    .arg(format!("color=c={color}:s=640x360:r=30:d=2"))
                    .args(["-f", "lavfi", "-i", "sine=frequency=440:duration=2"])
                    .args(["-shortest", "-pix_fmt", "yuv420p"])
                    .arg(&p)
                    .status()
                    .unwrap()
                    .success()
            );
            p
        };
        let (a, b) = (make("a.mp4", "gray"), make("b.mp4", "0x205020"));
        let song = dir.join("song.m4a");
        assert!(
            command("ffmpeg")
                .args([
                    "-y",
                    "-loglevel",
                    "error",
                    "-f",
                    "lavfi",
                    "-i",
                    "sine=f=220:d=8"
                ])
                .arg(&song)
                .status()
                .unwrap()
                .success()
        );
        let mut p = Project::default();
        p.add(a.clone(), probe(&a).unwrap());
        p.add(b.clone(), probe(&b).unwrap());
        p.clips[0].transition = Transition {
            kind: TransitionKind::Slide,
            duration: 0.8,
            ..Default::default()
        };
        p.music = Some(Music {
            path: song,
            duration: 8.0,
            ..Music::default()
        });
        let boxed = Title {
            text: "TEST".into(),
            start: 0.5,
            end: 3.5,
            pos: (0.5, 0.5),
            boxed: true,
            box_color: [255, 0, 0, 255],
            animation: Animation::None,
            ..Title::default()
        };
        p.add_title(boxed.clone());
        p.add_title(Title {
            text: "Merhaba".into(),
            start: 1.0,
            end: 2.0,
            animation: Animation::Pop,
            ..Title::default()
        });
        let out = dir.join("out.mp4");
        let status = command("ffmpeg")
            .args(build_args(&p, &out, encoder::detect().unwrap()))
            .stdout(Stdio::null())
            .status()
            .unwrap();
        assert!(status.success());
        let info = probe(&out).unwrap();
        assert!(
            (info.duration - 4.0).abs() < 0.1,
            "duration {}",
            info.duration
        );
        assert!(info.has_audio);

        // A point inside the red box, left of the text.
        let band = boxed.render(640, 360);
        let (x, y) = (320 - band.width / 2 + 4, 180);
        let pixel = |t: f64| {
            let o = command("ffmpeg")
                .args(["-loglevel", "error", "-ss", &t.to_string(), "-i"])
                .arg(&out)
                .args(["-frames:v", "1", "-f", "rawvideo", "-pix_fmt", "rgb24", "-"])
                .output()
                .unwrap();
            let i = ((y * 640 + x) * 3) as usize;
            [o.stdout[i], o.stdout[i + 1], o.stdout[i + 2]]
        };
        let on = pixel(2.0);
        let off = pixel(0.2);
        eprintln!("box pixel at 2.0 s: {on:?}, at 0.2 s: {off:?}");
        assert!(on[0] > 200 && on[1] < 60 && on[2] < 60, "{on:?}");
        assert!(off[0] < 160, "{off:?}");
    }

    /// The caption writer must produce frames of the size the export reads,
    /// also in 9:16 and at a scaled export resolution.
    #[test]
    fn caption_layer_matches_the_export_size() {
        use crate::media::export_settings::Resolution;
        use crate::media::framing::OutputFormat;
        let mut p = Project::default();
        p.add("a.mp4".into(), info(1920, 1080, true));
        p.clips[0].out_s = 1.0;
        with_caption(&mut p);
        p.format = OutputFormat::Vertical;
        p.export.resolution = Resolution::P720;
        let args = caption_input_args(&p);
        let size = &args[args.iter().position(|a| a == "-video_size").unwrap() + 1];
        let (w, h) = size.split_once('x').unwrap();
        let (w, h): (usize, usize) = (w.parse().unwrap(), h.parse().unwrap());
        assert_eq!(w, 720);
        let mut buf = Vec::new();
        write_caption_frames(&caption_layer(&p), &mut buf).unwrap();
        let frames = (p.duration() * 30.0).ceil() as usize + 1;
        assert_eq!(buf.len(), w * h * 4 * frames);
    }

    #[test]
    fn export_settings_scale_the_whole_graph() {
        use crate::media::export_settings::{FrameRate, Quality, Resolution};
        let mut p = Project::default();
        p.add("a.mp4".into(), info(1920, 1080, true));
        p.export.resolution = Resolution::P720;
        p.export.frame_rate = FrameRate::F24;
        p.export.quality = Quality::High;
        assert_eq!(export_format(&p), (1280, 720, 24.0));
        // The preview keeps the project's own size.
        assert_eq!(output_format(&p), (1920, 1080, 30.0));
        let g = build_filter_graph(&p, &[]);
        assert!(g.contains("scale=1280:720") && g.contains("fps=24"), "{g}");
        let a = build_args(&p, Path::new("o.mp4"), VideoEncoder::VideoToolbox);
        assert!(a.contains(&"4423k".to_string()), "{a:?}");
    }
}
