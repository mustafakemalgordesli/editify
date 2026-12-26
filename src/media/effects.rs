//! Video effects per clip (blur, glitch, shake, VHS…).
//!
//! Effects are ffmpeg filters added to the end of the clip's chain, on the
//! finished frame. Their strength is given relative to the frame size, so the
//! preview (smaller) and the export look the same. Each clip can stack
//! several; they run in the order listed.
//!
//! An effect covers the whole clip, or only a moment of it (`start`, `len`):
//! a flash on the beat, a punch-in on a word, a short glitch.

use serde::{Deserialize, Serialize};

use crate::i18n::l;
use crate::util::num;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum EffectKind {
    Blur,
    Sharpen,
    RgbSplit,
    Shake,
    Pulse,
    Grain,
    Vhs,
    Pixelate,
    Mirror,
    MirrorSplit,
    Negative,
    Echo,
    PunchIn,
    Flash,
    Glitch,
    Glow,
    LightLeak,
    Handheld,
    Bars,
    Fisheye,
    Triple,
}

impl EffectKind {
    pub const ALL: [EffectKind; 21] = [
        Self::Blur,
        Self::Sharpen,
        Self::RgbSplit,
        Self::Shake,
        Self::Pulse,
        Self::Grain,
        Self::Vhs,
        Self::Pixelate,
        Self::Mirror,
        Self::MirrorSplit,
        Self::Negative,
        Self::Echo,
        Self::PunchIn,
        Self::Flash,
        Self::Glitch,
        Self::Glow,
        Self::LightLeak,
        Self::Handheld,
        Self::Bars,
        Self::Fisheye,
        Self::Triple,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::Blur => l("Bulanıklık", "Blur"),
            Self::Sharpen => l("Keskinlik", "Sharpen"),
            Self::RgbSplit => l("RGB ayrışma", "RGB split"),
            Self::Shake => l("Sarsıntı", "Shake"),
            Self::Pulse => l("Nabız (zoom)", "Pulse (zoom)"),
            Self::Grain => l("Film greni", "Film grain"),
            Self::Vhs => "VHS",
            Self::Pixelate => l("Pikselleştir", "Pixelate"),
            Self::Mirror => l("Ayna", "Mirror"),
            Self::MirrorSplit => l("Ayna (yarım)", "Mirror (half)"),
            Self::Negative => l("Negatif", "Negative"),
            Self::Echo => l("Hayalet iz", "Echo trail"),
            Self::PunchIn => l("Ani yakınlaşma", "Punch-in zoom"),
            Self::Flash => l("Flaş", "Flash"),
            Self::Glitch => l("Glitch (bozulma)", "Glitch"),
            Self::Glow => l("Işıma", "Glow"),
            Self::LightLeak => l("Işık sızıntısı", "Light leak"),
            Self::Handheld => l("El kamerası", "Handheld camera"),
            Self::Bars => l("Sinema bantları", "Cinema bars"),
            Self::Fisheye => l("Balık gözü", "Fisheye"),
            Self::Triple => l("Üçlü ekran", "Triple screen"),
        }
    }

    /// Whether the strength slider does anything.
    pub fn has_amount(self) -> bool {
        !matches!(
            self,
            Self::Mirror | Self::MirrorSplit | Self::Negative | Self::Triple
        )
    }

    /// Effects meant for one moment (a beat, a word) and how long they last
    /// when added; the others start out covering the whole clip.
    pub fn moment(self) -> Option<f64> {
        match self {
            Self::PunchIn => Some(1.0),
            Self::Flash => Some(0.4),
            Self::Glitch => Some(0.5),
            _ => None,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Effect {
    pub kind: EffectKind,
    /// Strength, 0..1.
    #[serde(default = "half")]
    pub amount: f32,
    /// When it starts, in timeline seconds from the clip's start. Below 0
    /// for the second part of a split clip: it started before the cut.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub start: f64,
    /// How long it lasts; 0 = to the end of the clip.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub len: f64,
}

fn half() -> f32 {
    0.5
}

fn is_zero(v: &f64) -> bool {
    *v == 0.0
}

/// Shortest time an effect can be set to, seconds.
pub const MIN_EFFECT: f64 = 0.05;

impl Effect {
    pub fn new(kind: EffectKind) -> Self {
        Self {
            kind,
            amount: 0.5,
            start: 0.0,
            len: 0.0,
        }
    }

    /// An effect added while the playhead is `now` seconds into a clip:
    /// one for a moment starts there, the others cover the clip.
    pub fn at(kind: EffectKind, now: Option<f64>) -> Self {
        let mut e = Self::new(kind);
        if let (Some(len), Some(now)) = (kind.moment(), now) {
            e.start = now.max(0.0);
            e.len = len;
        }
        e
    }

    /// Whether versions before 0.9.0 couldn't show it as it is.
    pub fn is_since_0_9(&self) -> bool {
        use EffectKind::*;
        self.start != 0.0
            || self.len != 0.0
            || matches!(
                self.kind,
                PunchIn | Flash | Glitch | Glow | LightLeak | Handheld | Bars | Fisheye | Triple
            )
    }

    /// Whether it covers the clip from start to end.
    pub fn is_whole(&self) -> bool {
        self.start <= 0.0 && self.len <= 0.0
    }

    /// Whether any of it is left `t` seconds into the clip.
    fn lasts_past(&self, t: f64) -> bool {
        self.len <= 0.0 || self.start + self.len > t
    }

    /// Keeps values from a file or another program in range.
    pub fn sanitized(mut self) -> Self {
        const MAX: f64 = 86_400.0;
        self.amount = if self.amount.is_finite() {
            self.amount.clamp(0.0, 1.0)
        } else {
            0.5
        };
        self.start = if self.start.is_finite() {
            self.start.clamp(-MAX, MAX)
        } else {
            0.0
        };
        self.len = if self.len.is_finite() && self.len > 0.0 {
            self.len.clamp(MIN_EFFECT, MAX)
        } else {
            0.0
        };
        self
    }

    /// The effect as filters, limited to its time in the clip.
    fn timed_filter(&self, w: u32, h: u32, offset: f64, tag: &str) -> String {
        let fx = self.filter(w, h, offset, tag);
        if self.is_whole() {
            return fx;
        }
        // The effect runs on a copy that is shown only during its time.
        // That works for every filter, also those without `enable`.
        let t = format!("t+{}", num(offset));
        let when = if self.len > 0.0 {
            format!(
                "gte({t},{})*lt({t},{})",
                num(self.start),
                num(self.start + self.len)
            )
        } else {
            format!("gte({t},{})", num(self.start))
        };
        format!(
            "split[{tag}ta][{tag}tb];[{tag}tb]{fx}[{tag}tc];\
             [{tag}ta][{tag}tc]overlay=format=auto:enable='{when}'"
        )
    }

    /// The filters for a `w`x`h` frame. `offset` is how far into the clip the
    /// stream starts (for effects that move over time); `tag` keeps labels
    /// unique in a shared graph.
    pub fn filter(&self, w: u32, h: u32, offset: f64, tag: &str) -> String {
        let a = self.amount.clamp(0.0, 1.0) as f64;
        let (wf, hf) = (w as f64, h as f64);
        // Seconds since the effect started.
        let t = format!("(t+{})", num(offset - self.start));
        match self.kind {
            EffectKind::Blur => format!(
                "gblur=sigma={}",
                num((0.5 + a * 0.02 * hf).round().max(0.5))
            ),
            EffectKind::Sharpen => {
                // Kernel size follows the frame size (odd, 3..13).
                let k = (((hf / 216.0).round() as u32) * 2 + 3).clamp(3, 13);
                format!(
                    "unsharp=lx={k}:ly={k}:la={}",
                    num((a * 3.5 * 100.0).round() / 100.0)
                )
            }
            EffectKind::RgbSplit => {
                let d = ((a * 0.012 * wf).round() as i64).max(1);
                format!("rgbashift=rh={}:bh={d}", -d)
            }
            EffectKind::Shake => {
                // Zoom in a little and move the crop window around quickly.
                let s = 1.0 + 0.08 * a;
                let (sw, sh) = (even(wf * s), even(hf * s));
                format!(
                    "scale={sw}:{sh},crop={w}:{h}:\
                     x='(iw-ow)/2*(1+sin({t}*37.1)*sin({t}*13.7))':\
                     y='(ih-oh)/2*(1+sin({t}*29.3)*sin({t}*17.9))'"
                )
            }
            EffectKind::Pulse => {
                // Two beats a second.
                let z = num(0.1 * a);
                format!(
                    "scale=w='trunc({w}*(1+{z}*(0.5+0.5*sin(2*PI*2*{t})))/2)*2':\
                     h='trunc({h}*(1+{z}*(0.5+0.5*sin(2*PI*2*{t})))/2)*2':eval=frame,\
                     crop={w}:{h}:(iw-ow)/2:(ih-oh)/2"
                )
            }
            EffectKind::Grain => {
                format!("noise=alls={}:allf=t+u", ((a * 70.0).round() as u32).max(1))
            }
            EffectKind::Vhs => {
                let d = ((a * 0.006 * wf).round() as i64).max(1);
                format!(
                    "huesaturation=saturation={},rgbashift=rh={}:bh={d},\
                     gblur=sigma={}:sigmaV=0.1,noise=alls={}:allf=t+u",
                    num(-0.3 * a),
                    -d,
                    num((0.3 + a * 0.004 * wf).round().max(0.5)),
                    ((a * 20.0).round() as u32).max(1)
                )
            }
            EffectKind::Pixelate => {
                let n = ((a * 0.05 * hf).round() as u32).max(2);
                format!("pixelize=w={n}:h={n}")
            }
            EffectKind::Mirror => "hflip".to_string(),
            EffectKind::MirrorSplit => format!(
                "split[{tag}ma][{tag}mb];[{tag}mb]crop=iw/2:ih:0:0,hflip[{tag}mr];\
                 [{tag}ma][{tag}mr]overlay=W/2:0"
            ),
            EffectKind::Negative => "negate".to_string(),
            EffectKind::Echo => format!("tmix=frames={}", 2 + (a * 6.0).round() as u32),
            EffectKind::PunchIn => {
                // Jumps in within 0.18 s (easing out), then holds.
                let z = format!(
                    "(1+{}*(1-pow(1-min(1,max(0,{t})/0.18),3)))",
                    num(0.08 + 0.42 * a)
                );
                format!(
                    "scale=w='trunc({w}*{z}/2)*2':h='trunc({h}*{z}/2)*2':eval=frame,\
                     crop={w}:{h}:(iw-ow)/2:(ih-oh)/2"
                )
            }
            // A white burst that dies away (brightness 10 = fully white).
            EffectKind::Flash => format!("hue=b='{}*exp(-8*max(0,{t}))'", num(3.0 + 7.0 * a)),
            EffectKind::Glitch => {
                // Bursts of colour split and shifted strips, 0.25 s in every 0.9 s.
                let on = format!("lt(mod({t},0.9),0.25)");
                let d = (((0.004 + 0.016 * a) * wf).round() as i64).max(1);
                let shift = num(wf * (0.02 + 0.1 * a));
                let (h1, h2) = (even(hf / 10.0), even(hf / 16.0));
                format!(
                    "rgbashift=rh={}:bh={d}:enable='{on}',split=3[{tag}ga][{tag}gb][{tag}gc];\
                     [{tag}gb]crop={w}:{h1}:0:{y1}[{tag}gd];[{tag}gc]crop={w}:{h2}:0:{y2}[{tag}ge];\
                     [{tag}ga][{tag}gd]overlay=x='{shift}*sin(floor({t}*15)*7.3+1)':y={y1}:format=auto:enable='{on}'[{tag}gf];\
                     [{tag}gf][{tag}ge]overlay=x='{shift}*sin(floor({t}*15)*4.1+4)':y={y2}:format=auto:enable='{on}'",
                    -d,
                    y1 = even(hf * 0.22),
                    y2 = even(hf * 0.62),
                )
            }
            EffectKind::Glow => format!(
                // The blurred highlights are screened over the brightness only.
                "split[{tag}la][{tag}lb];[{tag}lb]lutyuv=y='max(0,val-maxval*0.35)*1.3',gblur=sigma={}[{tag}lc];\
                 [{tag}la][{tag}lc]blend=c0_mode=screen:c0_opacity={}",
                num((0.03 * hf).round().max(1.0)),
                num(0.2 + 0.8 * a)
            ),
            EffectKind::LightLeak => {
                // A warm glow drifting along the top, drawn small and scaled up.
                let (sw, sh) = (even((wf / 16.0).max(16.0)), even((hf / 16.0).max(16.0)));
                let tt = format!("(T+{})", num(offset - self.start));
                let light = |peak: u32, x: f64, y: f64| {
                    format!(
                        "{peak}*exp(-(pow(X/W-0.5-0.6*sin({tt}*1.3+1),2)*{}+pow(Y/H-0.2,2)*{}))",
                        num(x),
                        num(y)
                    )
                };
                format!(
                    "format=gbrp,split[{tag}ka][{tag}kb];\
                     [{tag}kb]scale={sw}:{sh},geq=r='{}':g='{}':b='{}',scale={w}:{h}:flags=bicubic[{tag}kc];\
                     [{tag}ka][{tag}kc]blend=all_mode=screen:all_opacity={}",
                    light(255, 6.0, 2.0),
                    light(120, 9.0, 3.0),
                    light(40, 12.0, 4.0),
                    num(0.2 + 0.8 * a)
                )
            }
            EffectKind::Handheld => {
                // Slow drift and a slight tilt; the zoom hides the edges.
                let s = 1.0 + 0.06 * a;
                format!(
                    "scale={}:{},rotate='{}*sin({t}*1.7)',crop={w}:{h}:\
                     x='(iw-ow)/2*(1+0.35*sin({t}*1.9)+0.25*sin({t}*4.3+1))':\
                     y='(ih-oh)/2*(1+0.35*sin({t}*2.3+2)+0.25*sin({t}*5.1))'",
                    even(wf * s),
                    even(hf * s),
                    num(0.012 * a)
                )
            }
            EffectKind::Bars => {
                // The bars slide in within 0.4 s.
                let b = format!("ih*{}*min(1,max(0,{t})/0.4)", num(0.03 + 0.17 * a));
                format!(
                    "drawbox=x=0:y=0:w=iw:h='{b}':color=black:t=fill,\
                     drawbox=x=0:y='ih-{b}':w=iw:h=ih:color=black:t=fill"
                )
            }
            EffectKind::Fisheye => {
                let k = 0.1 + 0.5 * a;
                // The bulge leaves empty corners: zoom in just past them.
                let mut z: f64 = 1.0;
                for _ in 0..20 {
                    z = 1.0 + k / (z * z);
                }
                let z = z + 0.01;
                format!(
                    "lenscorrection=k1={}:k2=0:i=bilinear,scale={}:{},crop={w}:{h}",
                    num(k),
                    even(wf * z),
                    even(hf * z)
                )
            }
            EffectKind::Triple => {
                // The middle third of the frame, three times.
                let th = ((h / 6) * 2).max(2);
                format!(
                    "crop={w}:{th},split=3[{tag}xa][{tag}xb][{tag}xc];\
                     [{tag}xa][{tag}xb][{tag}xc]vstack=3,scale={w}:{h}"
                )
            }
        }
    }
}

fn even(v: f64) -> u32 {
    (((v / 2.0).round() as u32) * 2).max(2)
}

/// All of a clip's effects as one chain, or `None`.
pub fn chain(effects: &[Effect], w: u32, h: u32, offset: f64, tag: &str) -> Option<String> {
    (!effects.is_empty()).then(|| {
        effects
            .iter()
            .enumerate()
            .map(|(i, e)| e.timed_filter(w, h, offset, &format!("{tag}e{i}")))
            .collect::<Vec<_>>()
            .join(",")
    })
}

/// Cuts a clip's effects at `cut` seconds into it: those of the part before
/// (in place) and, returned, those of the part after, so everything keeps
/// its time and an effect running over the cut goes on where it was.
pub fn split(effects: &mut Vec<Effect>, cut: f64) -> Vec<Effect> {
    let after = effects
        .iter()
        .filter(|e| e.lasts_past(cut))
        .map(|e| Effect {
            start: e.start - cut,
            ..*e
        })
        .collect();
    effects.retain(|e| e.start < cut);
    after
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn strengths_scale_with_the_frame() {
        let blur = Effect {
            amount: 0.5,
            ..Effect::new(EffectKind::Blur)
        };
        // Same look at preview size and export size: sigma scales with height.
        assert_eq!(blur.filter(1920, 1080, 0.0, "c"), "gblur=sigma=11");
        assert_eq!(blur.filter(960, 540, 0.0, "c"), "gblur=sigma=6");
        let split = Effect {
            amount: 1.0,
            ..Effect::new(EffectKind::RgbSplit)
        };
        assert_eq!(split.filter(1920, 1080, 0.0, "c"), "rgbashift=rh=-23:bh=23");
        let shake = Effect::new(EffectKind::Shake).filter(1280, 720, 2.5, "c");
        assert!(
            shake.starts_with("scale=1332:748,crop=1280:720:"),
            "{shake}"
        );
        assert!(shake.contains("sin((t+2.5)*37.1)"));
        let mirror = Effect::new(EffectKind::MirrorSplit).filter(100, 100, 0.0, "c0");
        assert!(mirror.contains("[c0mb]crop=iw/2:ih:0:0,hflip[c0mr]"));
        assert!(!EffectKind::Negative.has_amount() && EffectKind::Grain.has_amount());
    }

    #[test]
    fn a_moment_effect_shows_only_during_its_time() {
        let e = Effect::at(EffectKind::Flash, Some(2.0));
        assert_eq!((e.start, e.len), (2.0, 0.4));
        let c = chain(&[e], 640, 360, 0.5, "c").unwrap();
        assert!(c.contains("enable='gte(t+0.5,2)*lt(t+0.5,2.4)'"), "{c}");
        // The effect's own clock starts with it.
        assert!(c.contains("(t+-1.5)"), "{c}");
        // Others, and any without a playhead, cover the clip: no overlay.
        assert!(Effect::at(EffectKind::Blur, Some(2.0)).is_whole());
        assert!(Effect::at(EffectKind::Flash, None).is_whole());
        // Old project files have only kind and amount.
        let old: Effect = serde_json::from_str(r#"{"kind":"Blur","amount":0.3}"#).unwrap();
        assert!(old.is_whole());
        assert_eq!(
            serde_json::to_string(&Effect::new(EffectKind::Blur)).unwrap(),
            r#"{"kind":"Blur","amount":0.5}"#
        );
    }

    #[test]
    fn splitting_keeps_effects_in_time() {
        let timed = |start, len| Effect {
            start,
            len,
            ..Effect::new(EffectKind::Glitch)
        };
        let mut fx = vec![
            timed(1.0, 0.5),
            timed(3.8, 0.5),
            timed(6.0, 0.5),
            Effect::new(EffectKind::Blur),
        ];
        let after = split(&mut fx, 4.0);
        let times =
            |v: &[Effect]| -> Vec<(f64, f64)> { v.iter().map(|e| (e.start, e.len)).collect() };
        assert_eq!(times(&fx), [(1.0, 0.5), (3.8, 0.5), (0.0, 0.0)]);
        let got = times(&after);
        assert_eq!(got.len(), 3);
        assert!((got[0].0 + 0.2).abs() < 1e-9 && got[1] == (2.0, 0.5));
        assert!(after[2].is_whole());
    }

    #[test]
    fn effects_chain_in_order_with_unique_labels() {
        let fx = [
            Effect::new(EffectKind::MirrorSplit),
            Effect::new(EffectKind::MirrorSplit),
            Effect::new(EffectKind::Negative),
        ];
        let c = chain(&fx, 640, 360, 0.0, "c1").unwrap();
        assert!(c.contains("[c1e0ma]") && c.contains("[c1e1ma]"));
        assert!(c.ends_with(",negate"));
        assert!(chain(&[], 640, 360, 0.0, "c1").is_none());
    }
}

#[cfg(test)]
mod e2e {
    use super::*;
    use crate::media::decoder::{Look, Poll, VideoStream};
    use crate::media::encoder;
    use crate::media::export::{build_args, output_format};
    use crate::media::probe::probe;
    use crate::project::Project;
    use crate::util::command;
    use std::path::Path;
    use std::time::{Duration, Instant};

    const W: usize = 640;
    const H: usize = 360;

    fn export_frame(p: &Project, out: &Path, t: f64) -> Vec<u8> {
        let st = command("ffmpeg")
            .args(build_args(p, out, encoder::detect().unwrap()))
            .stdout(std::process::Stdio::null())
            .status()
            .unwrap();
        assert!(st.success(), "export failed");
        let f = command("ffmpeg")
            .args(["-loglevel", "error", "-ss", &t.to_string(), "-i"])
            .arg(out)
            .args(["-frames:v", "1", "-f", "rawvideo", "-pix_fmt", "rgb24", "-"])
            .output()
            .unwrap()
            .stdout;
        assert_eq!(f.len(), W * H * 3);
        f
    }

    fn preview_frame(p: &Project, t: f64) -> Vec<u8> {
        let (w, h, _) = output_format(p);
        let look = Look {
            width: w,
            height: h,
            format: p.format,
            fill: p.fill,
        };
        let ctx = eframe::egui::Context::default();
        let s = VideoStream::start(&p.clips[0], 0.0, t, p.revision, true, look, ctx).unwrap();
        let start = Instant::now();
        loop {
            if let Poll::Frame(f) = s.poll() {
                assert_eq!(f.image.size, [W, H]);
                return f
                    .image
                    .as_raw()
                    .chunks(4)
                    .flat_map(|c| [c[0], c[1], c[2]])
                    .collect();
            }
            assert!(
                start.elapsed() < Duration::from_secs(10),
                "no preview frame"
            );
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    fn mean_diff(a: &[u8], b: &[u8]) -> f64 {
        a.iter()
            .zip(b)
            .map(|(x, y)| (*x as f64 - *y as f64).abs())
            .sum::<f64>()
            / a.len() as f64
    }

    /// Every effect renders in the export, visibly changes the picture, and
    /// (where it isn't random) the preview shows the same:
    /// `cargo test -- --ignored every_effect`.
    #[test]
    #[ignore]
    fn every_effect_renders_and_matches_the_preview() {
        let dir = std::env::temp_dir().join("editify_effects");
        std::fs::create_dir_all(&dir).unwrap();
        let clip = dir.join("src.mp4");
        assert!(
            command("ffmpeg")
                .args([
                    "-y",
                    "-loglevel",
                    "error",
                    "-f",
                    "lavfi",
                    "-i",
                    "testsrc2=s=640x360:r=30:d=2",
                    "-pix_fmt",
                    "yuv420p"
                ])
                .arg(&clip)
                .status()
                .unwrap()
                .success()
        );
        let mut p = Project::default();
        p.add(clip.clone(), probe(&clip).unwrap());
        let plain = export_frame(&p, &dir.join("plain.mp4"), 1.0);
        let early_plain = export_frame(&p, &dir.join("plain.mp4"), 0.5);
        // Preview vs export with no effect: H.264 alone on this busy picture.
        let baseline = mean_diff(&plain, &preview_frame(&p, 1.0));
        eprintln!("no effect: preview vs export {baseline:.1}");
        for kind in EffectKind::ALL {
            p.clips[0].effects = vec![Effect {
                amount: 0.7,
                ..Effect::at(kind, Some(0.9))
            }];
            p.touch();
            let out = dir.join(format!("{kind:?}.mp4"));
            let got = export_frame(&p, &out, 1.0);
            let changed = mean_diff(&plain, &got);
            let random = matches!(kind, EffectKind::Grain | EffectKind::Vhs);
            // Echo averages frames, so the preview's single frame differs by design.
            let compare = !random && kind != EffectKind::Echo;
            let vs_preview = compare.then(|| mean_diff(&got, &preview_frame(&p, 1.0)));
            eprintln!(
                "{kind:?}: changes the picture by {changed:.1}, preview vs export {vs_preview:?}"
            );
            // Sharpening is subtle on purpose.
            let min = if kind == EffectKind::Sharpen {
                1.0
            } else {
                2.0
            };
            assert!(changed > min, "{kind:?} should change the picture");
            if let Some(d) = vs_preview {
                assert!(
                    d < baseline + 4.0,
                    "{kind:?}: preview and export differ by {d:.1}"
                );
            }
            if kind.moment().is_some() {
                // Before its moment the picture is untouched.
                let early = mean_diff(&export_frame(&p, &out, 0.5), &early_plain);
                assert!(early < 2.0, "{kind:?} shows too early ({early:.1})");
            }
            let d = probe(&out).unwrap().duration;
            assert!((d - 2.0).abs() < 0.1, "{kind:?}: length {d}");
        }
    }
}
