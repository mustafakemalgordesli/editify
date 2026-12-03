//! Picture-in-picture: a second video laid over the main timeline (a
//! webcam, a screen recording, a close-up), with its own timing, size,
//! position, shape and sound.
//!
//! A PiP wraps a [`Clip`], so trimming, speed, rotation, colour looks and
//! effects work as on main clips. Its picture is built by one filter chain
//! (shape mask and border included) used by the preview decoder and the
//! export alike, so the preview shows what will be exported.

use serde::{Deserialize, Serialize};

use crate::i18n::l;
use crate::media::color::to_sdr_filter;
use crate::media::framing::{Fill, OutputFormat, video_chain};
use crate::project::Clip;
use crate::subtitles::style::Rgba;
use crate::util::num;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Shape {
    Rect,
    #[default]
    Rounded,
    Circle,
}

impl Shape {
    pub const ALL: [Shape; 3] = [Self::Rect, Self::Rounded, Self::Circle];

    pub fn label(self) -> &'static str {
        match self {
            Self::Rect => l("Dikdörtgen", "Rectangle"),
            Self::Rounded => l("Yuvarlak köşe", "Rounded"),
            Self::Circle => l("Daire", "Circle"),
        }
    }
}

#[derive(Clone, Debug)]
pub struct Pip {
    pub clip: Clip,
    /// Overlay track, 0 = just above the main track. Higher tracks are drawn
    /// on top; PiPs on one track never overlap in time.
    pub track: u32,
    /// Timeline seconds where it appears.
    pub start: f64,
    /// Centre, as fractions of the frame (0..1).
    pub pos: (f32, f32),
    /// Width as a fraction of the frame width.
    pub size: f32,
    /// Covers the whole frame (cropped to fit, by the clip's framing), like
    /// a main clip: for B-roll. Size, position, shape and border are then
    /// ignored; position keyframes still move it.
    pub fill: bool,
    pub shape: Shape,
    /// Border width as a fraction of the PiP's width (0 = none).
    pub border: f32,
    pub border_color: Rgba,
    pub volume_db: f32,
    /// Keyframed position, size and opacity (times from `start`).
    pub anim: crate::keyframes::Anim,
}

impl Pip {
    pub fn new(clip: Clip, start: f64) -> Self {
        Self {
            clip,
            track: 0,
            start,
            pos: (0.78, 0.74),
            size: 0.36,
            fill: false,
            shape: Shape::Rounded,
            border: 0.0,
            border_color: [255, 255, 255, 255],
            volume_db: 0.0,
            anim: Default::default(),
        }
    }

    pub fn id(&self) -> u64 {
        self.clip.id
    }

    pub fn end(&self) -> f64 {
        self.start + self.clip.timeline_len()
    }

    pub fn visible_at(&self, t: f64) -> bool {
        t >= self.start && t < self.end()
    }

    /// Whether it shares any moment with `start..end` (touching ends don't count).
    pub fn overlaps(&self, start: f64, end: f64) -> bool {
        const EPS: f64 = 1e-6;
        self.start < end - EPS && start < self.end() - EPS
    }

    /// Source time showing at timeline time `t`.
    pub fn source_at(&self, t: f64) -> f64 {
        self.clip.src_at((t - self.start).max(0.0))
    }

    /// Whether two PiPs are the same edit (background state aside).
    pub fn same_edit(&self, o: &Pip) -> bool {
        let (a, b) = (&self.clip, &o.clip);
        a.id == b.id
            && a.path == b.path
            && a.in_s == b.in_s
            && a.out_s == b.out_s
            && a.speed == b.speed
            && a.muted == b.muted
            && a.rotation == b.rotation
            && a.grade == b.grade
            && a.effects == b.effects
            && self.start == o.start
            && self.track == o.track
            && self.pos == o.pos
            && self.size == o.size
            && self.fill == o.fill
            && a.framing == b.framing
            && self.shape == o.shape
            && self.border == o.border
            && self.border_color == o.border_color
            && self.volume_db == o.volume_db
            && self.anim == o.anim
            && a.volume == b.volume
    }

    /// Its centre as fractions of the frame (the middle when it fills it).
    pub fn center(&self) -> (f32, f32) {
        if self.fill { (0.5, 0.5) } else { self.pos }
    }

    /// The PiP's box in a `w`x`h` frame (even sizes; square for a circle;
    /// the whole frame when it fills it).
    pub fn box_size(&self, w: u32, h: u32) -> (u32, u32) {
        let even = |v: f64| (((v / 2.0).round() as u32) * 2).max(8);
        if self.fill {
            return (even(w as f64), even(h as f64));
        }
        let bw = even(self.size.clamp(0.05, 1.0) as f64 * w as f64);
        let (cw, ch) = self.clip.display_size();
        let bh = match self.shape {
            Shape::Circle => bw,
            _ => even(bw as f64 * ch as f64 / cw.max(1) as f64),
        };
        (bw.min(w.max(8)), bh.min(h.max(8)))
    }

    /// Filters from the decoded stream to the finished, masked RGBA box for
    /// a `w`x`h` frame. `offset` = seconds into the PiP where the stream starts.
    pub fn chain(&self, w: u32, h: u32, fps: f64, offset: f64, tag: &str) -> String {
        let c = &self.clip;
        let (pw, ph) = self.box_size(w, h);
        let border = if self.fill { 0.0 } else { self.border };
        let bw = ((border.clamp(0.0, 0.2) as f64 * pw as f64).round() as u32) & !1;
        let (iw, ih) = (pw - 2 * bw, ph - 2 * bw);
        let mut g = c.setpts(c.src_at(offset));
        if let Some(sdr) = to_sdr_filter(c.info.hdr) {
            g.push(',');
            g.push_str(&sdr);
        }
        if let Some(r) = c.rotation.filter() {
            g.push(',');
            g.push_str(r);
        }
        // A circle shows the middle square and a frame-filling PiP covers the
        // frame: any shaped format crops to the box (by the clip's framing).
        // Other shapes keep the whole picture.
        let format = if self.fill || self.shape == Shape::Circle {
            OutputFormat::Square
        } else {
            OutputFormat::Original
        };
        g.push(',');
        g.push_str(&video_chain(
            c,
            iw,
            ih,
            format,
            Fill::Crop,
            tag,
            fps,
            offset,
        ));
        g.push_str(&format!(",fps={},format=rgba", num(fps)));
        if let Some(a) = self.alpha(0.0) {
            g.push_str(&format!(",geq=r='r(X,Y)':g='g(X,Y)':b='b(X,Y)':a='{a}'"));
        }
        if bw > 0 {
            // The border: a shape of the border colour, slightly larger, under the picture.
            let [r, gg, b, _] = self.border_color;
            let mask = self
                .alpha(0.0)
                .map(|a| format!(",geq=r='r(X,Y)':g='g(X,Y)':b='b(X,Y)':a='{a}'"))
                .unwrap_or_default();
            g.push_str(&format!(
                "[{tag}pv];color=c=0x{r:02X}{gg:02X}{b:02X}:s={pw}x{ph}:r={},format=rgba{mask}[{tag}pb];\
                 [{tag}pb][{tag}pv]overlay={bw}:{bw}:shortest=1:format=auto,format=rgba",
                num(fps)
            ));
        }
        g
    }

    /// The alpha expression for the shape (`None` for a plain rectangle).
    fn alpha(&self, _inset: f64) -> Option<String> {
        if self.fill {
            return None;
        }
        match self.shape {
            Shape::Rect => None,
            Shape::Circle => {
                Some("255*clip(min(W,H)/2-hypot(X+0.5-W/2,Y+0.5-H/2)+0.5,0,1)".to_string())
            }
            Shape::Rounded => {
                // Distance outside a rectangle shrunk by the corner radius.
                let r = "(0.1*min(W,H))";
                Some(format!(
                    "255*clip({r}-hypot(max(0,abs(X+0.5-W/2)-(W/2-{r})),max(0,abs(Y+0.5-H/2)-(H/2-{r})))+0.5,0,1)"
                ))
            }
        }
    }

    /// Where the box goes in a `w`x`h` frame: overlay x / y.
    pub fn overlay_xy(&self, w: u32, h: u32) -> (i64, i64) {
        let (pw, ph) = self.box_size(w, h);
        let (cx, cy) = self.center();
        let x = (cx as f64 * w as f64 - pw as f64 / 2.0).round() as i64;
        let y = (cy as f64 * h as f64 - ph as f64 / 2.0).round() as i64;
        (x, y)
    }
}

/// The PiPs that appear in the export.
pub fn in_export(pips: &[Pip], total: f64) -> Vec<&Pip> {
    pips.iter()
        .filter(|p| p.start < total && p.clip.timeline_len() > 0.0 && p.clip.path.is_file())
        .collect()
}

/// Export video filters: each PiP (input `first + k`) laid over `[base]`;
/// returns the graph part and the final label.
pub fn overlay_filters(
    pips: &[&Pip],
    first: usize,
    base: &str,
    (w, h, fps): (u32, u32, f64),
) -> (String, String) {
    let mut g = String::new();
    let mut cur = base.to_string();
    for (k, p) in pips.iter().enumerate() {
        let tag = format!("pip{k}");
        let a = &p.anim;
        // Keyframes (times from the PiP's start): opacity and size are applied
        // to the box while its clock still starts at 0, position in the overlay.
        let mut extra = String::new();
        if a.opacity.is_animated() {
            let o = a.opacity.expr("T", 1.0);
            extra.push_str(&format!(
                ",geq=r='r(X,Y)':g='g(X,Y)':b='b(X,Y)':a='alpha(X,Y)*clip({o},0,1)'"
            ));
        }
        if a.scale.is_animated() {
            let (bw, bh) = p.box_size(w, h);
            let s = format!("max(0.01,{})", a.scale.expr("t", 1.0));
            extra.push_str(&format!(
                ",scale=w='max(2,trunc({bw}*{s}/2)*2)':h='max(2,trunc({bh}*{s}/2)*2)':eval=frame"
            ));
        }
        let (x, y) = if a.x.is_animated() || a.y.is_animated() || a.scale.is_animated() {
            let var = format!("(t-{})", num(p.start));
            (
                format!("'({})*{w}-w/2'", a.x.expr(&var, p.center().0)),
                format!("'({})*{h}-h/2'", a.y.expr(&var, p.center().1)),
            )
        } else {
            let (x, y) = p.overlay_xy(w, h);
            (x.to_string(), y.to_string())
        };
        g.push_str(&format!(
            ";[{}:v]{}{extra},setpts=PTS-STARTPTS+{}/TB[{tag}];[{cur}][{tag}]overlay=x={x}:y={y}:\
             eof_action=pass:format=auto[{tag}o]",
            first + k,
            p.chain(w, h, fps, 0.0, &tag),
            num(p.start)
        ));
        cur = format!("{tag}o");
    }
    (g, cur)
}

/// Export audio filters: PiPs with sound mixed into `[clips]` → `[out]`,
/// for a stream starting at `t0` lasting `len`. `None` if none has sound.
pub fn audio_filters(
    pips: &[&Pip],
    first: usize,
    clips: &str,
    out: &str,
    t0: f64,
    len: f64,
) -> Option<String> {
    let mut g = String::new();
    let mut labels = format!("[{clips}]");
    let mut n = 1;
    for (k, p) in pips.iter().enumerate() {
        if !p.clip.plays_audio() || p.end() <= t0 {
            continue;
        }
        // The input is already seeked to where the PiP is at `t0`.
        let delay_ms = ((p.start - t0).max(0.0) * 1000.0).round() as u64;
        g.push_str(&format!("[{}:a]asetpts=PTS-STARTPTS", first + k));
        for f in p.clip.audio_filters() {
            g.push(',');
            g.push_str(&f);
        }
        g.push_str(",aresample=48000,aformat=sample_fmts=fltp:channel_layouts=stereo");
        if p.volume_db.abs() > 0.01 {
            g.push_str(&format!(",volume={}dB", num(p.volume_db as f64)));
        }
        g.push_str(&format!(
            ",atrim=duration={},adelay={delay_ms}:all=1[pa{k}];",
            num((p.end() - t0.max(p.start)).max(0.01))
        ));
        labels.push_str(&format!("[pa{k}]"));
        n += 1;
    }
    (n > 1).then(|| {
        format!(
            "{g}{labels}amix=inputs={n}:duration=first:normalize=0,atrim=duration={}[{out}]",
            num(len.max(0.01))
        )
    })
}

/// ffmpeg inputs for PiPs, for a stream starting at timeline time `t0`.
pub fn input_args(pips: &[&Pip], t0: f64) -> Vec<String> {
    let mut a = Vec::new();
    for p in pips {
        let src = p.source_at(t0).min(p.clip.out_s);
        a.extend(crate::media::clip_input(
            &p.clip,
            src,
            (p.clip.out_s - src).max(0.04),
        ));
    }
    a
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::media::probe::MediaInfo;
    use crate::project::Project;

    fn pip() -> Pip {
        let mut p = Project::default();
        p.add(
            "cam.mp4".into(),
            MediaInfo {
                duration: 10.0,
                width: 1280,
                height: 720,
                fps: 30.0,
                has_audio: true,
                ..Default::default()
            },
        );
        Pip::new(p.clips.remove(0), 2.0)
    }

    #[test]
    fn box_and_position_follow_the_settings() {
        let mut p = pip();
        p.size = 0.25;
        p.pos = (0.5, 0.5);
        assert_eq!(p.box_size(1920, 1080), (480, 270));
        assert_eq!(p.overlay_xy(1920, 1080), (720, 405));
        p.shape = Shape::Circle;
        assert_eq!(p.box_size(1920, 1080), (480, 480));
        assert!(p.visible_at(2.0) && p.visible_at(11.9) && !p.visible_at(12.0));
        assert_eq!(p.source_at(5.0), 3.0);
    }

    #[test]
    fn chain_masks_the_shape_and_adds_a_border() {
        let mut p = pip();
        p.shape = Shape::Rect;
        let c = p.chain(1920, 1080, 30.0, 0.0, "pip0");
        assert!(
            c.contains("fps=30,format=rgba") && !c.contains("geq"),
            "{c}"
        );
        p.shape = Shape::Circle;
        p.border = 0.05;
        let c = p.chain(1920, 1080, 30.0, 0.0, "pip0");
        assert!(c.contains("hypot(X+0.5-W/2,Y+0.5-H/2)"), "{c}");
        assert!(
            c.contains("color=c=0xFFFFFF:s=692x692") && c.contains("[pip0pb][pip0pv]overlay=34:34"),
            "{c}"
        );
    }

    #[test]
    fn a_filling_pip_covers_the_frame() {
        let mut p = pip(); // 1280x720 source
        p.fill = true;
        p.shape = Shape::Circle;
        p.border = 0.1;
        p.pos = (0.2, 0.8);
        // A 9:16 frame: the whole frame, from the corner, cropped not masked.
        assert_eq!(p.box_size(1080, 1920), (1080, 1920));
        assert_eq!(p.overlay_xy(1080, 1920), (0, 0));
        let c = p.chain(1080, 1920, 30.0, 0.0, "pip0");
        assert!(
            c.contains("scale=1080:1920:force_original_aspect_ratio=increase,crop=1080:1920"),
            "{c}"
        );
        assert!(!c.contains("geq") && !c.contains("color=c="), "{c}");
    }

    #[test]
    fn export_places_and_times_each_pip() {
        let p = pip();
        let (g, last) = overlay_filters(&[&p], 3, "vj", (1920, 1080, 30.0));
        assert!(g.contains("[3:v]setpts=(PTS-STARTPTS)/1"), "{g}");
        assert!(
            g.contains("setpts=PTS-STARTPTS+2/TB[pip0];[vj][pip0]overlay="),
            "{g}"
        );
        assert_eq!(last, "pip0o");
        let a = audio_filters(&[&p], 3, "ca", "cb", 0.0, 20.0).unwrap();
        assert!(
            a.contains("adelay=2000:all=1[pa0]") && a.ends_with("[cb]"),
            "{a}"
        );
        // Preview starting inside the PiP: its sound starts mid-way, undelayed.
        let a = audio_filters(&[&p], 0, "ca", "cb", 5.0, 10.0).unwrap();
        assert!(a.contains("atrim=duration=7,adelay=0:all=1"), "{a}");
        assert_eq!(&input_args(&[&p], 5.0)[..2], ["-ss", "3"]);
    }

    /// A red PiP with a 1 kHz tone over a grey main clip with a 440 Hz tone,
    /// from 1 s to 3 s: absent before, placed and masked during, gone after;
    /// its sound only plays while it shows: `cargo test -- --ignored pip_export`.
    #[test]
    #[ignore]
    fn pip_export_places_times_and_mixes() {
        use crate::media::probe::probe;
        use crate::util::command;
        let dir = std::env::temp_dir().join("editify_pip");
        std::fs::create_dir_all(&dir).unwrap();
        let make = |name: &str, color: &str, size: &str, d: u32, f: u32| {
            let p = dir.join(name);
            assert!(
                command("ffmpeg")
                    .args(["-y", "-loglevel", "error", "-f", "lavfi", "-i"])
                    .arg(format!("color=c={color}:s={size}:r=30:d={d}"))
                    .args(["-f", "lavfi", "-i"])
                    .arg(format!("sine=frequency={f}:duration={d}"))
                    .args(["-shortest", "-pix_fmt", "yuv420p"])
                    .arg(&p)
                    .status()
                    .unwrap()
                    .success()
            );
            p
        };
        let main = make("main.mp4", "0x808080", "640x360", 4, 440);
        let cam = make("cam.mp4", "0xD02020", "320x180", 5, 1000);
        let mut p = Project::default();
        p.add(main.clone(), probe(&main).unwrap());
        let id = p.add_pip(cam.clone(), probe(&cam).unwrap(), 1.0);
        let i = p.pip_index(id).unwrap();
        p.pips[i].clip.out_s = 2.0; // shows 1..3 s
        p.pips[i].pos = (0.5, 0.5);
        p.pips[i].size = 0.25; // 160x90 box → circle 160x160
        p.pips[i].shape = Shape::Circle;
        let out = dir.join("pip.mp4");
        let st = command("ffmpeg")
            .args(crate::media::export::build_args(
                &p,
                &out,
                crate::media::encoder::detect().unwrap(),
            ))
            .stdout(std::process::Stdio::null())
            .status()
            .unwrap();
        assert!(st.success());
        assert!((probe(&out).unwrap().duration - 4.0).abs() < 0.1);
        let px = |t: f64, x: u32, y: u32| {
            let o = command("ffmpeg")
                .args(["-v", "error", "-ss", &t.to_string(), "-i"])
                .arg(&out)
                .args([
                    "-frames:v",
                    "1",
                    "-vf",
                    &format!("crop=w=2:h=2:x={x}:y={y}"),
                ])
                .args(["-f", "rawvideo", "-pix_fmt", "rgb24", "-"])
                .output()
                .unwrap()
                .stdout;
            [o[0] as i32, o[1] as i32, o[2] as i32]
        };
        let red = |c: [i32; 3]| c[0] > 170 && c[1] < 80 && c[2] < 80;
        let grey = |c: [i32; 3]| (c[0] - 128).abs() < 20 && (c[0] - c[2]).abs() < 15;
        // Centre: grey before, red during, grey after. Box corner: masked (grey).
        assert!(grey(px(0.5, 320, 180)), "before");
        assert!(red(px(2.0, 320, 180)), "during: {:?}", px(2.0, 320, 180));
        assert!(
            grey(px(2.0, 244, 104)),
            "circle corner is transparent: {:?}",
            px(2.0, 244, 104)
        );
        assert!(grey(px(3.5, 320, 180)), "after");

        // Sound: the PiP's 1 kHz tone only between 1 and 3 s.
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
        let tone = |t0: f64, t1: f64, f: f64| {
            let s = &a[(t0 * 48_000.0) as usize..(t1 * 48_000.0) as usize];
            let k = 2.0 * (std::f64::consts::TAU * f / 48_000.0).cos();
            let (mut s1, mut s2) = (0.0, 0.0);
            for &x in s {
                let s0 = x as f64 + k * s1 - s2;
                s2 = s1;
                s1 = s0;
            }
            (s1 * s1 + s2 * s2 - k * s1 * s2).sqrt() / s.len() as f64
        };
        let (before, during, after) = (
            tone(0.2, 0.8, 1000.0),
            tone(1.5, 2.5, 1000.0),
            tone(3.3, 3.9, 1000.0),
        );
        eprintln!("PiP tone: before {before:.4}, during {during:.4}, after {after:.4}");
        assert!(during > 20.0 * before.max(1e-5) && during > 20.0 * after.max(1e-5));
        assert!(
            tone(1.5, 2.5, 440.0) > 0.01,
            "the main clip's sound continues"
        );
    }

    /// The preview decoder renders the PiP box with the same chain: right
    /// size, red in the middle, transparent circle corners, and a white
    /// border ring: `cargo test -- --ignored pip_preview`.
    #[test]
    #[ignore]
    fn pip_preview_decoder_draws_the_masked_box() {
        use crate::media::decoder::{Poll, VideoStream};
        use crate::media::probe::probe;
        use crate::util::command;
        let dir = std::env::temp_dir().join("editify_pip");
        std::fs::create_dir_all(&dir).unwrap();
        let cam = dir.join("cam_red.mp4");
        assert!(
            command("ffmpeg")
                .args([
                    "-y",
                    "-loglevel",
                    "error",
                    "-f",
                    "lavfi",
                    "-i",
                    "color=c=0xD02020:s=320x180:r=30:d=3",
                    "-pix_fmt",
                    "yuv420p"
                ])
                .arg(&cam)
                .status()
                .unwrap()
                .success()
        );
        let mut p = Project::default();
        let id = p.add_pip(cam.clone(), probe(&cam).unwrap(), 0.0);
        let i = p.pip_index(id).unwrap();
        p.pips[i].shape = Shape::Circle;
        p.pips[i].size = 0.3;
        p.pips[i].border = 0.06;
        let pip = &p.pips[i];
        let (w, h) = (960, 540);
        let s = VideoStream::start_pip(pip, 1.0, 0, true, (w, h), eframe::egui::Context::default())
            .unwrap();
        let t0 = std::time::Instant::now();
        let img = loop {
            if let Poll::Frame(f) = s.poll() {
                break f.image;
            }
            assert!(t0.elapsed().as_secs() < 10, "no PiP frame");
            std::thread::sleep(std::time::Duration::from_millis(5));
        };
        let [bw, bh] = img.size;
        assert_eq!((bw as u32, bh as u32), pip.box_size(w, h));
        let at = |x: usize, y: usize| img.pixels[y * bw + x].to_srgba_unmultiplied();
        let (centre, corner, ring) = (at(bw / 2, bh / 2), at(1, 1), at(bw / 2, 3));
        eprintln!("PiP {bw}x{bh}: centre {centre:?}, corner {corner:?}, border {ring:?}");
        assert!(
            centre[0] > 170 && centre[1] < 80 && centre[3] == 255,
            "red, opaque middle"
        );
        assert_eq!(corner[3], 0, "circle corners are transparent");
        assert!(
            ring[0] > 220 && ring[1] > 220 && ring[2] > 220 && ring[3] == 255,
            "white border"
        );
    }
}
