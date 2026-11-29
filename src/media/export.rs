//! Rendering the timeline to a single MP4 with one ffmpeg `filter_complex`.

use std::io::{BufRead, BufReader, Read, Write};
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::{Arc, Mutex};

use anyhow::{Context, Result, bail};

use super::color::{BT709_TAGS, to_sdr_filter};
use super::encoder::{self, VideoEncoder};
use super::framing::video_chain;
use super::music::mix;
use super::{ChildHandle, kill};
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

/// One clip's audio as `[a{i}]`: its filters (enhancement, speed), or
/// silence for muted/silent clips, cut to exactly the clip's timeline length.
fn clip_audio_chain(c: &crate::project::Clip, i: usize) -> String {
    let len = num(c.timeline_len());
    let mut g = String::new();
    if c.plays_audio() {
        g.push_str(&format!("[{i}:a]asetpts=PTS-STARTPTS"));
        for f in c.audio_filters() {
            g.push(',');
            g.push_str(&f);
        }
        g.push_str(",aresample=48000,aformat=sample_fmts=fltp:channel_layouts=stereo");
    } else {
        g.push_str("anullsrc=r=48000:cl=stereo");
    }
    // Pad/cut so audio always matches the video length of the segment.
    g.push_str(&format!(
        ",apad,atrim=duration={len},asetpts=PTS-STARTPTS[a{i}];"
    ));
    g
}

/// ffmpeg input and filter arguments that play the whole timeline's audio
/// from timeline time `t` as one continuous stream: every clip, the music
/// and its ducking, exactly as in the export. Used by preview playback, so
/// clip changes are gapless and the music never restarts.
pub fn timeline_audio_args(project: &Project, t: f64) -> Option<Vec<String>> {
    let (first, src) = project.locate(t)?;
    let mut clips: Vec<crate::project::Clip> = project.clips[first..].to_vec();
    clips[0].in_s = src;
    let mut a = Vec::new();
    let mut g = String::new();
    let mut concat = String::new();
    for (i, c) in clips.iter().enumerate() {
        a.extend([
            "-ss".into(),
            num(c.in_s),
            "-t".into(),
            num(c.source_len()),
            "-i".into(),
        ]);
        a.push(c.path.to_string_lossy().into_owned());
        g.push_str(&clip_audio_chain(c, i));
        concat.push_str(&format!("[a{i}]"));
    }
    let n = clips.len();
    let voice = if project.music.is_some() { "va" } else { "out" };
    g.push_str(&format!("{concat}concat=n={n}:v=0:a=1[{voice}]"));
    if let Some(m) = &project.music {
        let total = project.duration();
        a.extend(m.input_args(t));
        g.push_str(&format!(
            ";[{n}:a]{}[mus];{}",
            m.level_chain(t, total, total - t),
            mix(voice, "mus", m.duck, "out")
        ));
    }
    a.extend(["-filter_complex".into(), g, "-map".into(), "[out]".into()]);
    Some(a)
}

pub fn build_filter_graph(project: &Project) -> String {
    let (w, h, fps) = output_format(project);
    let mut g = String::new();
    let mut concat = String::new();
    for (i, c) in project.clips.iter().enumerate() {
        let len = num(c.timeline_len());

        g.push_str(&format!("[{i}:v]setpts=(PTS-STARTPTS)/{}", num(c.speed)));
        // HDR phone footage is converted to SDR first, before anything else.
        if let Some(sdr) = to_sdr_filter(c.info.hdr) {
            g.push(',');
            g.push_str(&sdr);
        }
        if let Some(r) = c.rotation.filter() {
            g.push(',');
            g.push_str(r);
        }
        let chain = video_chain(c, w, h, project.format, project.fill, &format!("c{i}"));
        g.push_str(&format!(
            ",{chain},setsar=1,fps={},format=yuv420p,{BT709_TAGS},trim=duration={len}[v{i}];",
            num(fps)
        ));

        g.push_str(&clip_audio_chain(c, i));
        concat.push_str(&format!("[v{i}][a{i}]"));
    }
    let n = project.clips.len();
    // With music, the joined voice track is mixed with it before output.
    let voice = if project.music.is_some() {
        "va"
    } else {
        "outa"
    };
    if project.has_captions() {
        // Captions arrive as an extra RGBA input (index = number of clips),
        // streamed by `write_caption_frames`, and are laid over the video.
        let (_, top) = band_geometry(&project.caption_style, w, h);
        g.push_str(&format!(
            "{concat}concat=n={n}:v=1:a=1[cv][{voice}];\
             [cv][{n}:v]overlay=0:{top}:eof_action=pass:format=auto,format=yuv420p[outv]"
        ));
    } else {
        g.push_str(&format!("{concat}concat=n={n}:v=1:a=1[outv][{voice}]"));
    }
    if let Some(m) = &project.music {
        // Music is the last input: after the clips and the caption layer.
        let mi = n + project.has_captions() as usize;
        let total = project.duration();
        g.push_str(&format!(
            ";[{mi}:a]{}[mus];{}",
            m.level_chain(0.0, total, total),
            mix(voice, "mus", m.duck, "outa")
        ));
    }
    g
}

/// The caption layer's input arguments (raw RGBA band frames on stdin).
fn caption_input_args(project: &Project) -> Vec<String> {
    let (w, h, fps) = output_format(project);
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
    let (w, h, fps) = output_format(project);
    let (band_h, _) = band_geometry(&project.caption_style, w, h);
    let blank = vec![0u8; (w * band_h * 4) as usize];
    let frames = (project.duration() * fps).ceil() as u64 + 1;
    let mut last_key = None;
    let mut current = blank.clone();
    for n in 0..frames {
        let key = project.caption_at(n as f64 / fps);
        if key != last_key {
            current = match key {
                Some((ci, cap, word)) => {
                    let caption = &project.clips[ci].captions[cap];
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

pub fn build_args(project: &Project, out: &Path, enc: VideoEncoder) -> Vec<String> {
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
    for c in &project.clips {
        a.extend([
            "-ss".into(),
            num(c.in_s),
            "-t".into(),
            num(c.source_len()),
            "-i".into(),
            c.path.to_string_lossy().into_owned(),
        ]);
    }
    if project.has_captions() {
        a.extend(caption_input_args(project));
    }
    if let Some(m) = &project.music {
        a.extend(m.input_args(0.0));
    }
    a.extend(["-filter_complex".into(), build_filter_graph(project)]);
    a.extend(["-map", "[outv]", "-map", "[outa]"].map(String::from));
    let (w, h, fps) = output_format(project);
    a.extend(enc.args(w, h, fps));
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
}

impl ExportJob {
    pub fn start(project: &Project, out: PathBuf, ctx: eframe::egui::Context) -> Result<Self> {
        if project.clips.is_empty() {
            bail!("Timeline boş");
        }
        let enc = encoder::detect()
            .context("Bu sistemde kullanılabilir bir H.264 kodlayıcı bulunamadı")?;
        let total = project.duration().max(0.001);
        let captions = project.has_captions();
        let mut child = command("ffmpeg")
            .args(build_args(project, &out, enc))
            .stdin(if captions {
                Stdio::piped()
            } else {
                Stdio::null()
            })
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .context("ffmpeg başlatılamadı")?;
        let stdout = child.stdout.take().context("ffmpeg çıktısı yok")?;
        let mut stderr = child.stderr.take().context("ffmpeg hata çıktısı yok")?;
        if captions {
            let mut stdin = child.stdin.take().context("ffmpeg girdisi yok")?;
            let mut layer = Project::default();
            layer.set_clips(project.clips.clone());
            layer.caption_style = project.caption_style.clone();
            // A write error just means ffmpeg stopped (finished, failed or cancelled).
            std::thread::spawn(move || {
                let _ = write_caption_frames(&layer, &mut stdin);
            });
        }
        let child: ChildHandle = Arc::new(Mutex::new(Some(child)));
        let status = Arc::new(Mutex::new(ExportStatus::Running(0.0)));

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
            let mut s = status_t.lock().unwrap();
            if *s != ExportStatus::Cancelled {
                *s = match exit {
                    Some(Ok(code)) if code.success() => ExportStatus::Done(out),
                    _ => {
                        // Give the stderr reader a moment to finish.
                        std::thread::sleep(std::time::Duration::from_millis(100));
                        let e = err_text.lock().unwrap().trim().to_string();
                        ExportStatus::Failed(if e.is_empty() {
                            "ffmpeg başarısız oldu".into()
                        } else {
                            e
                        })
                    }
                };
            }
            ctx.request_repaint();
        });

        Ok(Self { status, child })
    }

    pub fn status(&self) -> ExportStatus {
        self.status.lock().unwrap().clone()
    }

    pub fn cancel(&self) {
        *self.status.lock().unwrap() = ExportStatus::Cancelled;
        kill(&self.child);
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
        }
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

        let g = build_filter_graph(&p);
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
        assert!(build_filter_graph(&p).contains("loudnorm="));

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
        let g = build_filter_graph(&p);
        assert!(g.contains("[cv][1:v]overlay=0:"), "{g}");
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
        let g = build_filter_graph(&p);
        assert!(g.contains("[0:v]setpts=(PTS-STARTPTS)/1,scale=1080:1920:force_original_aspect_ratio=increase,crop="));
        assert!(g.contains("[1:v]setpts=(PTS-STARTPTS)/1,scale=1080:1920:force_original_aspect_ratio=increase,crop="));
        p.fill = Fill::Blur;
        let g = build_filter_graph(&p);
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
        let g = build_filter_graph(&p);
        assert!(g.contains("concat=n=1:v=1:a=1[outv][va]"), "{g}");
        assert!(g.contains("[1:a]aresample=48000"), "{g}");
        assert!(g.contains("[mus][va_sc]sidechaincompress"));
        assert!(g.ends_with("[outa]"));
        // With captions, the caption layer is input 1 and the music input 2.
        with_caption(&mut p);
        let g = build_filter_graph(&p);
        assert!(
            g.contains("[2:a]aresample=48000") && g.contains("[cv][1:v]overlay"),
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
}
