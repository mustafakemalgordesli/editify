//! Video effects per clip (blur, glitch, shake, VHS…).
//!
//! Effects are ffmpeg filters added to the end of the clip's chain, on the
//! finished frame. Their strength is given relative to the frame size, so the
//! preview (smaller) and the export look the same. Each clip can stack
//! several; they run in the order listed.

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
}

impl EffectKind {
    pub const ALL: [EffectKind; 12] = [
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
        }
    }

    /// Whether the strength slider does anything.
    pub fn has_amount(self) -> bool {
        !matches!(self, Self::Mirror | Self::MirrorSplit | Self::Negative)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Effect {
    pub kind: EffectKind,
    /// Strength, 0..1.
    pub amount: f32,
}

impl Effect {
    pub fn new(kind: EffectKind) -> Self {
        Self { kind, amount: 0.5 }
    }

    /// The filters for a `w`x`h` frame. `offset` is how far into the clip the
    /// stream starts (for effects that move over time); `tag` keeps labels
    /// unique in a shared graph.
    pub fn filter(&self, w: u32, h: u32, offset: f64, tag: &str) -> String {
        let a = self.amount.clamp(0.0, 1.0) as f64;
        let (wf, hf) = (w as f64, h as f64);
        let t = format!("(t+{})", num(offset));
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
            .map(|(i, e)| e.filter(w, h, offset, &format!("{tag}e{i}")))
            .collect::<Vec<_>>()
            .join(",")
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn strengths_scale_with_the_frame() {
        let blur = Effect {
            kind: EffectKind::Blur,
            amount: 0.5,
        };
        // Same look at preview size and export size: sigma scales with height.
        assert_eq!(blur.filter(1920, 1080, 0.0, "c"), "gblur=sigma=11");
        assert_eq!(blur.filter(960, 540, 0.0, "c"), "gblur=sigma=6");
        let split = Effect {
            kind: EffectKind::RgbSplit,
            amount: 1.0,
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
        // Preview vs export with no effect: H.264 alone on this busy picture.
        let baseline = mean_diff(&plain, &preview_frame(&p, 1.0));
        eprintln!("no effect: preview vs export {baseline:.1}");
        for kind in EffectKind::ALL {
            p.clips[0].effects = vec![Effect { kind, amount: 0.7 }];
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
            let d = probe(&out).unwrap().duration;
            assert!((d - 2.0).abs() < 0.1, "{kind:?}: length {d}");
        }
    }
}
