//! Automatic speech enhancement chain, applied in this order:
//! noise reduction → EQ → compressor → de-esser → loudness normalisation → limiter.
//!
//! Analysis runs in two ffmpeg passes over the clip's audio:
//! 1. `astats` measures the noise floor, which decides whether (and how hard)
//!    noise reduction runs.
//! 2. The pre-loudness chain plus `loudnorm` in measurement mode, so the final
//!    render can use accurate two-pass, linear loudness normalisation.

use std::path::Path;
use std::process::Stdio;

use anyhow::{Context, Result, bail};

use crate::i18n::l;
use crate::util::{command, num};

pub const TARGET_I: f64 = -14.0;
pub const TARGET_TP: f64 = -1.5;
pub const TARGET_LRA: f64 = 11.0;

/// Below this noise floor the recording counts as clean and noise reduction is skipped.
const CLEAN_FLOOR_DB: f64 = -75.0;
/// The noise floor is only trusted when it sits at least this far below the
/// average level. Without real pauses (continuous music, a tone, wall-to-wall
/// talk) astats' "noise floor" is just the quietest part of the signal, and
/// denoising/gating it would damage clean audio.
const MIN_NOISE_GAP_DB: f64 = 15.0;

#[derive(Clone, Debug, PartialEq)]
pub struct Loudness {
    pub i: f64,
    pub tp: f64,
    pub lra: f64,
    pub thresh: f64,
    pub offset: f64,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Analysis {
    /// Noise floor of the raw audio in dBFS.
    pub noise_floor: f64,
    /// Average (RMS) level of the raw audio in dBFS.
    pub rms: f64,
    /// Loudness of the audio after NR/EQ/compression/de-essing.
    pub loudness: Loudness,
}

impl Analysis {
    /// Short human-readable summary for the UI / CLI.
    pub fn summary(&self) -> String {
        let nr = match noise_reduction_amount(self.noise_floor, self.rms) {
            Some(nr) => t!("gürültü azaltma {} dB", "noise reduction {} dB", num(nr)),
            None if self.noise_floor < CLEAN_FLOOR_DB => l(
                "kayıt temiz, gürültü azaltma yok",
                "clean recording, no noise reduction",
            )
            .into(),
            None => l(
                "sessiz an yok, gürültü azaltma atlandı",
                "no quiet moments, noise reduction skipped",
            )
            .into(),
        };
        t!(
            "Gürültü tabanı {:.0} dB · {nr}\nSeviye {:.1} → {} LUFS",
            "Noise floor {:.0} dB · {nr}\nLevel {:.1} → {} LUFS",
            self.noise_floor,
            self.loudness.i,
            TARGET_I
        )
    }
}

/// How many dB of noise reduction to apply, if any. Noisier recordings get
/// stronger reduction, capped to avoid artefacts.
pub fn noise_reduction_amount(noise_floor: f64, rms: f64) -> Option<f64> {
    if !noise_floor.is_finite() || noise_floor < CLEAN_FLOOR_DB {
        return None;
    }
    if !rms.is_finite() || rms - noise_floor < MIN_NOISE_GAP_DB {
        return None;
    }
    Some(((noise_floor + 80.0) * 0.4).clamp(6.0, 20.0).round())
}

/// Steps 1–4: noise reduction (+ expander), EQ, compressor, de-esser.
fn pre_chain(noise_floor: f64, rms: f64) -> Vec<String> {
    let mut f = Vec::new();
    // EQ part 1: cut rumble below the voice range before the denoiser sees it.
    f.push("highpass=f=80".to_string());
    if let Some(nr) = noise_reduction_amount(noise_floor, rms) {
        // tn=1 lets afftdn keep tracking the noise profile as it changes.
        f.push(format!(
            "afftdn=nf={}:nr={}:tn=1",
            num(noise_floor.clamp(-80.0, -20.0).round()),
            num(nr)
        ));
        // Gentle downward expander just above the noise floor: quiets the
        // residual noise between words, which the compressor would otherwise
        // bring back up. At most 20 dB of attenuation (range=0.1).
        f.push(format!(
            "agate=threshold={}dB:ratio=2:range=0.1:attack=5:release=200:knee=3",
            num((noise_floor + 10.0).round())
        ));
    }
    // EQ part 2: reduce boxiness/mud, lift presence for intelligibility.
    f.push("equalizer=f=250:t=q:w=1:g=-2".into());
    f.push("equalizer=f=3500:t=q:w=1.2:g=2.5".into());
    f.push("acompressor=threshold=-21dB:ratio=3:attack=10:release=150:knee=4:makeup=2".into());
    f.push("deesser=i=0.4:m=0.5:f=0.5:s=o".into());
    f
}

/// The full chain (steps 1–6) as comma-separated ffmpeg filters.
pub fn filter_chain(a: &Analysis) -> String {
    let l = &a.loudness;
    let mut f = pre_chain(a.noise_floor, a.rms);
    f.push(format!(
        "loudnorm=I={}:TP={}:LRA={}:measured_I={}:measured_TP={}:measured_LRA={}:\
         measured_thresh={}:offset={}:linear=true",
        num(TARGET_I),
        num(TARGET_TP),
        num(TARGET_LRA),
        num(l.i),
        num(l.tp),
        num(l.lra),
        num(l.thresh),
        num(l.offset)
    ));
    // loudnorm works at 192 kHz internally; bring it back before limiting.
    f.push("aresample=48000".into());
    // -1.5 dBFS ceiling (0.841 linear) catches any peaks loudnorm let through.
    f.push("alimiter=limit=0.841:attack=5:release=50:level=false".into());
    f.join(",")
}

fn run_pass(path: &Path, range: Option<(f64, f64)>, af: &str) -> Result<String> {
    let mut cmd = command("ffmpeg");
    cmd.args(["-hide_banner", "-nostdin", "-nostats", "-loglevel", "info"]);
    if let Some((start, len)) = range {
        cmd.args(["-ss", &num(start), "-t", &num(len)]);
    }
    let out = cmd
        .arg("-i")
        .arg(path)
        .args(["-vn", "-sn", "-map", "0:a:0", "-af", af, "-f", "null", "-"])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .output()
        .context(l(
            "ffmpeg (ses analizi) çalıştırılamadı",
            "Couldn't run ffmpeg (audio analysis)",
        ))?;
    let stderr = String::from_utf8_lossy(&out.stderr).into_owned();
    if !out.status.success() {
        let last = stderr
            .lines()
            .rev()
            .find(|l| !l.trim().is_empty())
            .unwrap_or("");
        bail!(t!(
            "Ses analizi başarısız: {last}",
            "Audio analysis failed: {last}"
        ));
    }
    Ok(stderr)
}

/// Analyses `path`, optionally only `(start, len)` seconds of it.
pub fn analyze(path: &Path, range: Option<(f64, f64)>) -> Result<Analysis> {
    let stats = run_pass(path, range, "astats")?;
    let noise_floor = parse_overall(&stats, "Noise floor dB:").unwrap_or(-100.0);
    let rms = parse_overall(&stats, "RMS level dB:").unwrap_or(-100.0);

    let mut chain = pre_chain(noise_floor, rms);
    chain.push(format!(
        "loudnorm=I={}:TP={}:LRA={}:print_format=json",
        num(TARGET_I),
        num(TARGET_TP),
        num(TARGET_LRA)
    ));
    let measured = run_pass(path, range, &chain.join(","))?;
    let loudness = parse_loudnorm(&measured)?;
    Ok(Analysis {
        noise_floor,
        rms,
        loudness,
    })
}

/// The last line with `key` is astats' Overall value.
fn parse_overall(stderr: &str, key: &str) -> Option<f64> {
    let v = stderr
        .lines()
        .rev()
        .find_map(|l| l.split_once(key).map(|(_, v)| v.trim()))?;
    let v: f64 = v.parse().ok()?;
    Some(if v.is_finite() { v } else { -100.0 })
}

fn parse_loudnorm(stderr: &str) -> Result<Loudness> {
    let start = stderr.rfind("[Parsed_loudnorm").context(l(
        "loudnorm çıktısı bulunamadı",
        "loudnorm output not found",
    ))?;
    let rest = &stderr[start..];
    let open = rest
        .find('{')
        .context(l("loudnorm JSON yok", "No loudnorm JSON"))?;
    let close = rest
        .rfind('}')
        .context(l("loudnorm JSON yok", "No loudnorm JSON"))?;
    let json: serde_json::Value = serde_json::from_str(&rest[open..=close])?;
    let get = |k: &str| -> Result<f64> {
        json.get(k)
            .and_then(|v| v.as_str())
            .and_then(|s| s.trim().parse::<f64>().ok())
            .with_context(|| {
                t!(
                    "loudnorm alanı okunamadı: {k}",
                    "Couldn't read loudnorm field: {k}"
                )
            })
    };
    let l = Loudness {
        i: get("input_i")?,
        tp: get("input_tp")?,
        lra: get("input_lra")?,
        thresh: get("input_thresh")?,
        offset: get("target_offset")?,
    };
    if !l.i.is_finite() || !l.tp.is_finite() || !l.thresh.is_finite() {
        bail!(t!(
            "Ses çok sessiz, seviye ölçülemedi",
            "The audio is too quiet to measure"
        ));
    }
    Ok(l)
}

#[cfg(test)]
mod tests {
    use super::*;

    const LOG: &str = r#"
[Parsed_astats_0 @ 0x1] Noise floor dB: -61.0
[Parsed_astats_0 @ 0x1] Overall
[Parsed_astats_0 @ 0x1] Noise floor dB: -53.162084
[Parsed_loudnorm_7 @ 0x2]
{
	"input_i" : "-24.96",
	"input_tp" : "-17.34",
	"input_lra" : "2.00",
	"input_thresh" : "-36.34",
	"output_i" : "-14.10",
	"normalization_type" : "dynamic",
	"target_offset" : "-0.04"
}
"#;

    #[test]
    fn parses_ffmpeg_logs() {
        let log = format!("{LOG}[Parsed_astats_0 @ 0x1] RMS level dB: -27.5\n");
        assert_eq!(parse_overall(&log, "Noise floor dB:"), Some(-53.162084));
        assert_eq!(parse_overall(&log, "RMS level dB:"), Some(-27.5));
        let l = parse_loudnorm(LOG).unwrap();
        assert_eq!(
            (l.i, l.tp, l.lra, l.thresh, l.offset),
            (-24.96, -17.34, 2.0, -36.34, -0.04)
        );
        assert_eq!(
            parse_overall("Noise floor dB: -inf", "Noise floor dB:"),
            Some(-100.0)
        );
    }

    #[test]
    fn silent_audio_is_an_error() {
        let log = "[Parsed_loudnorm_0 @ 0x1]\n{\"input_i\":\"-inf\",\"input_tp\":\"-inf\",\"input_lra\":\"0.00\",\"input_thresh\":\"-inf\",\"target_offset\":\"inf\"}";
        assert!(parse_loudnorm(log).is_err());
    }

    #[test]
    fn noise_reduction_scales_with_noise() {
        assert_eq!(noise_reduction_amount(-90.0, -20.0), None);
        assert_eq!(noise_reduction_amount(-70.0, -20.0), Some(6.0));
        assert_eq!(noise_reduction_amount(-50.0, -20.0), Some(12.0));
        assert_eq!(noise_reduction_amount(-30.0, -10.0), Some(20.0));
    }

    #[test]
    fn continuous_signal_is_not_denoised() {
        // A tone or wall-to-wall music: "noise floor" ≈ the signal itself.
        assert_eq!(noise_reduction_amount(-18.0, -15.0), None);
        assert_eq!(noise_reduction_amount(-40.0, -30.0), None);
    }

    #[test]
    fn chain_is_in_the_right_order() {
        let a = Analysis {
            noise_floor: -50.0,
            rms: -25.0,
            loudness: Loudness {
                i: -25.0,
                tp: -17.0,
                lra: 2.0,
                thresh: -36.0,
                offset: 0.0,
            },
        };
        let c = filter_chain(&a);
        let pos = |s: &str| c.find(s).unwrap_or_else(|| panic!("{s} missing in {c}"));
        let order = [
            "afftdn=nf=-50:nr=12",
            "agate=threshold=-40dB",
            "equalizer",
            "acompressor",
            "deesser",
            "loudnorm",
            "alimiter",
        ];
        assert!(order.windows(2).all(|w| pos(w[0]) < pos(w[1])));
        assert!(c.contains("measured_I=-25:"));

        let clean = Analysis {
            noise_floor: -90.0,
            ..a
        };
        let clean = filter_chain(&clean);
        assert!(!clean.contains("afftdn") && !clean.contains("agate"));
    }
}
