//! HDR → SDR conversion.
//!
//! Phones (iPhone by default) record 10-bit HDR video in HLG or PQ with
//! BT.2020 colours. Encoded as ordinary 8-bit BT.709 video without
//! conversion it looks washed out and wrong. The bundled ffmpeg builds have
//! no zimg/zscale, so the conversion is done with a 3D LUT computed here from
//! the standard formulas (ITU-R BT.2100 HLG/PQ, BT.2087 gamut matrix, BT.709
//! OETF) and applied with ffmpeg's built-in `lut3d` filter.

use std::path::PathBuf;
use std::sync::OnceLock;

use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Transfer {
    /// Hybrid log-gamma (iPhone, broadcast).
    Hlg,
    /// Perceptual quantizer (HDR10, many Android phones).
    Pq,
}

impl Transfer {
    /// From ffprobe's `color_transfer`.
    pub fn from_ffprobe(name: &str) -> Option<Self> {
        match name {
            "arib-std-b67" => Some(Self::Hlg),
            "smpte2084" => Some(Self::Pq),
            _ => None,
        }
    }
}

/// SDR reference white in nits (BT.2408): HDR content at this level becomes
/// SDR white; brighter highlights are compressed above it.
const REFERENCE_WHITE: f64 = 203.0;
/// Where highlight compression starts (fraction of SDR white).
const KNEE: f64 = 0.75;
const LUT_SIZE: usize = 33;

fn hlg_inverse_oetf(e: f64) -> f64 {
    const A: f64 = 0.178_832_77;
    const B: f64 = 0.284_668_92;
    const C: f64 = 0.559_910_73;
    if e <= 0.5 {
        e * e / 3.0
    } else {
        (((e - C) / A).exp() + B) / 12.0
    }
}

/// PQ signal → absolute luminance in nits.
fn pq_eotf(e: f64) -> f64 {
    const M1: f64 = 2610.0 / 16384.0;
    const M2: f64 = 2523.0 / 4096.0 * 128.0;
    const C1: f64 = 3424.0 / 4096.0;
    const C2: f64 = 2413.0 / 4096.0 * 32.0;
    const C3: f64 = 2392.0 / 4096.0 * 32.0;
    let p = e.clamp(0.0, 1.0).powf(1.0 / M2);
    10000.0 * ((p - C1).max(0.0) / (C2 - C3 * p)).powf(1.0 / M1)
}

fn bt709_oetf(l: f64) -> f64 {
    let l = l.clamp(0.0, 1.0);
    if l < 0.018 {
        4.5 * l
    } else {
        1.099 * l.powf(0.45) - 0.099
    }
}

/// Soft highlight roll-off: identity below the knee, approaches 1 above it.
fn tone_map(y: f64) -> f64 {
    if y <= KNEE {
        y
    } else {
        KNEE + (1.0 - KNEE) * (1.0 - (-(y - KNEE) / (1.0 - KNEE)).exp())
    }
}

/// One non-linear BT.2020 HDR RGB value (0..1) → non-linear BT.709 SDR RGB.
pub fn convert(rgb: [f64; 3], transfer: Transfer) -> [f64; 3] {
    // 1. Display light, relative to SDR white (1.0 = reference white).
    let lin = match transfer {
        Transfer::Hlg => {
            // HLG OOTF for a 1000-nit display (γ = 1.2), scaled so that
            // reference white (75% signal) lands on 1.0.
            let s = rgb.map(hlg_inverse_oetf);
            let ys = 0.2627 * s[0] + 0.6780 * s[1] + 0.0593 * s[2];
            let gain = ys.max(1e-9).powf(0.2) * 1000.0 / REFERENCE_WHITE;
            s.map(|c| c * gain)
        }
        Transfer::Pq => rgb.map(|c| pq_eotf(c) / REFERENCE_WHITE),
    };
    // 2. Compress highlights on luminance, so hues stay put.
    let y = 0.2627 * lin[0] + 0.6780 * lin[1] + 0.0593 * lin[2];
    let k = if y > 1e-9 { tone_map(y) / y } else { 1.0 };
    let lin = lin.map(|c| c * k);
    // 3. BT.2020 → BT.709 primaries (linear light), then clip out-of-gamut colours.
    let r = 1.660_491 * lin[0] - 0.587_641 * lin[1] - 0.072_850 * lin[2];
    let g = -0.124_550 * lin[0] + 1.132_900 * lin[1] - 0.008_349 * lin[2];
    let b = -0.018_151 * lin[0] - 0.100_579 * lin[1] + 1.118_730 * lin[2];
    // 4. BT.709 encoding.
    [bt709_oetf(r), bt709_oetf(g), bt709_oetf(b)]
}

/// The LUT in Adobe .cube format (red varies fastest).
pub fn cube(transfer: Transfer) -> String {
    let n = LUT_SIZE;
    let mut s = format!("TITLE \"Editify {transfer:?} to SDR\"\nLUT_3D_SIZE {n}\n");
    for bi in 0..n {
        for gi in 0..n {
            for ri in 0..n {
                let v = |i: usize| i as f64 / (n - 1) as f64;
                let o = convert([v(ri), v(gi), v(bi)], transfer);
                s.push_str(&format!("{:.6} {:.6} {:.6}\n", o[0], o[1], o[2]));
            }
        }
    }
    s
}

/// Writes the LUT for `transfer` once per run and returns its path.
fn lut_path(transfer: Transfer) -> Option<PathBuf> {
    static HLG: OnceLock<Option<PathBuf>> = OnceLock::new();
    static PQ: OnceLock<Option<PathBuf>> = OnceLock::new();
    let cell = match transfer {
        Transfer::Hlg => &HLG,
        Transfer::Pq => &PQ,
    };
    cell.get_or_init(|| {
        let dir = std::env::temp_dir().join("editify-luts");
        std::fs::create_dir_all(&dir).ok()?;
        let path = dir.join(format!(
            "{}-to-sdr-v1.cube",
            format!("{transfer:?}").to_lowercase()
        ));
        if !path.is_file() {
            std::fs::write(&path, cube(transfer)).ok()?;
        }
        Some(path)
    })
    .clone()
}

/// A path written as a filtergraph option value: forward slashes, escaped
/// colons (Windows drive letters), quoted.
pub(crate) fn filter_path(p: &std::path::Path) -> String {
    let s = p
        .to_string_lossy()
        .replace('\\', "/")
        .replace('\'', "\\'")
        .replace(':', "\\:");
    format!("'{s}'")
}

/// Filters that turn an HDR clip into SDR BT.709 YUV, or `None` for SDR clips.
/// Goes first in a clip's chain, before rotation and scaling.
pub fn to_sdr_filter(transfer: Option<Transfer>) -> Option<String> {
    let t = transfer?;
    let lut = lut_path(t)?;
    Some(format!(
        "scale=in_color_matrix=bt2020:in_range=tv,format=rgb48le,\
         lut3d=file={}:interp=tetrahedral,\
         scale=out_color_matrix=bt709:out_range=tv,format=yuv420p",
        filter_path(&lut)
    ))
}

/// Marks frames as BT.709 SDR so players and encoders read the colours right.
pub const BT709_TAGS: &str =
    "setparams=color_primaries=bt709:color_trc=bt709:colorspace=bt709:range=tv";

#[cfg(test)]
mod tests {
    use super::*;

    fn close(a: f64, b: f64, tol: f64) -> bool {
        (a - b).abs() <= tol
    }

    #[test]
    fn black_stays_black_and_white_maps_sensibly() {
        for t in [Transfer::Hlg, Transfer::Pq] {
            let black = convert([0.0; 3], t);
            assert!(black.iter().all(|c| *c < 0.01), "{t:?} black {black:?}");
        }
        // HLG reference white (75% signal) becomes SDR white.
        let w = convert([0.75; 3], Transfer::Hlg);
        assert!(
            w.iter().all(|c| close(*c, 1.0, 0.06)),
            "HLG ref white {w:?}"
        );
        // PQ at 203 nits (signal ≈ 0.58) also becomes SDR white.
        let w = convert([0.5807; 3], Transfer::Pq);
        assert!(w.iter().all(|c| close(*c, 1.0, 0.06)), "PQ ref white {w:?}");
    }

    #[test]
    fn highlights_are_compressed_not_clipped_and_greys_stay_grey() {
        let mid = convert([0.75; 3], Transfer::Hlg)[0];
        let peak = convert([1.0; 3], Transfer::Hlg)[0];
        assert!(peak <= 1.0 && peak >= mid - 1e-9);
        let grey = convert([0.5; 3], Transfer::Hlg);
        // Greys stay neutral (within LUT precision).
        assert!(
            close(grey[0], grey[1], 1e-4) && close(grey[1], grey[2], 1e-4),
            "{grey:?}"
        );
        // Monotonic along the grey axis.
        let mut last = -1.0;
        for i in 0..=20 {
            let v = convert([i as f64 / 20.0; 3], Transfer::Pq)[0];
            assert!(v >= last - 1e-9);
            last = v;
        }
    }

    #[test]
    fn pq_curve_matches_reference_points() {
        assert!(close(pq_eotf(1.0), 10000.0, 1.0));
        assert!(close(pq_eotf(0.5081), 100.0, 1.0));
        assert!(close(hlg_inverse_oetf(0.5), 1.0 / 12.0, 1e-9));
        assert!(close(hlg_inverse_oetf(1.0), 1.0, 1e-6));
    }

    #[test]
    fn cube_has_header_and_all_points() {
        let c = cube(Transfer::Hlg);
        assert!(c.contains("LUT_3D_SIZE 33"));
        assert_eq!(
            c.lines()
                .filter(|l| l.starts_with(|ch: char| ch.is_ascii_digit()))
                .count(),
            33 * 33 * 33
        );
    }

    #[test]
    fn windows_paths_are_escaped_for_filters() {
        let p = std::path::Path::new(r"C:\Users\a\Temp\hlg.cube");
        assert_eq!(filter_path(p), r"'C\:/Users/a/Temp/hlg.cube'");
        assert!(to_sdr_filter(None).is_none());
    }

    /// End to end through the real export: grey patches written as true
    /// 10-bit HLG / PQ signals (computed with the standards' *forward*
    /// formulas, independent of the conversion code) must come out as the
    /// expected SDR levels, tagged BT.709. `cargo test -- --ignored hdr_export`.
    #[test]
    #[ignore]
    fn hdr_export_produces_expected_sdr_levels() {
        use crate::media::export::build_args;
        use crate::media::{encoder, probe::probe};
        use crate::project::Project;
        use crate::util::command;

        // Patches: display light relative to SDR reference white.
        const LEVELS: [f64; 4] = [0.1, 0.25, 0.5, 1.0];
        fn hlg_oetf(e: f64) -> f64 {
            let (a, b, c) = (0.178_832_77, 0.284_668_92, 0.559_910_73);
            if e <= 1.0 / 12.0 {
                (3.0 * e).sqrt()
            } else {
                a * (12.0 * e - b).ln() + c
            }
        }
        fn pq_inverse_eotf(nits: f64) -> f64 {
            let (m1, m2) = (2610.0 / 16384.0, 2523.0 / 4096.0 * 128.0);
            let (c1, c2, c3) = (
                3424.0 / 4096.0,
                2413.0 / 4096.0 * 32.0,
                2392.0 / 4096.0 * 32.0,
            );
            let y = (nits / 10000.0).powf(m1);
            ((c1 + c2 * y) / (1.0 + c3 * y)).powf(m2)
        }
        let signal = |t: Transfer, rel: f64| match t {
            // Grey: display light = scene^1.2 on a 1000-nit display.
            Transfer::Hlg => hlg_oetf((rel * REFERENCE_WHITE / 1000.0).powf(1.0 / 1.2)),
            Transfer::Pq => pq_inverse_eotf(rel * REFERENCE_WHITE),
        };
        let dir = std::env::temp_dir().join("editify_hdr");
        std::fs::create_dir_all(&dir).unwrap();

        for (t, trc) in [(Transfer::Hlg, "arib-std-b67"), (Transfer::Pq, "smpte2084")] {
            // Four vertical bands of 10-bit limited-range luma, neutral chroma.
            let y10: Vec<f64> = LEVELS
                .iter()
                .map(|l| 64.0 + 876.0 * signal(t, *l))
                .collect();
            let lum = format!(
                "if(lt(X,W/4),{},if(lt(X,W/2),{},if(lt(X,3*W/4),{},{})))",
                y10[0].round(),
                y10[1].round(),
                y10[2].round(),
                y10[3].round()
            );
            let src = dir.join(format!("patches_{trc}.mkv"));
            assert!(command("ffmpeg")
                .args(["-y", "-loglevel", "error", "-f", "lavfi", "-i"])
                .arg(format!(
                    "nullsrc=s=1280x720:r=30:d=1,format=yuv420p10le,geq=lum='{lum}':cb=512:cr=512,\
                     setparams=color_primaries=bt2020:color_trc={trc}:colorspace=bt2020nc:range=tv"
                ))
                .args(["-f", "lavfi", "-i", "anullsrc", "-t", "1", "-c:v", "ffv1", "-color_primaries", "bt2020",
                       "-color_trc", trc, "-colorspace", "bt2020nc", "-c:a", "aac"])
                .arg(&src)
                .status().unwrap().success());
            let info = probe(&src).unwrap();
            assert_eq!(info.hdr, Some(t), "{trc} not detected");

            let mut p = Project::default();
            p.add(src.clone(), info);
            let out = dir.join(format!("patches_{trc}_sdr.mp4"));
            assert!(
                command("ffmpeg")
                    .args(build_args(&p, &out, encoder::detect().unwrap()))
                    .stdout(std::process::Stdio::null())
                    .status()
                    .unwrap()
                    .success()
            );

            // Output is tagged SDR BT.709.
            let tags = String::from_utf8(
                command("ffprobe")
                    .args([
                        "-v",
                        "error",
                        "-select_streams",
                        "v:0",
                        "-show_entries",
                        "stream=color_transfer,color_primaries,color_space",
                        "-of",
                        "csv=p=0",
                    ])
                    .arg(&out)
                    .output()
                    .unwrap()
                    .stdout,
            )
            .unwrap();
            assert_eq!(tags.trim(), "bt709,bt709,bt709", "{trc} output tags");

            // Luma (the Y plane, limited range 16..235) at each band centre, back to 0..1.
            let raw = command("ffmpeg")
                .args(["-loglevel", "error", "-ss", "0.5", "-i"])
                .arg(&out)
                .args([
                    "-frames:v",
                    "1",
                    "-f",
                    "rawvideo",
                    "-pix_fmt",
                    "yuv420p",
                    "-",
                ])
                .output()
                .unwrap()
                .stdout;
            for (k, l) in LEVELS.iter().enumerate() {
                let x = 1280 * (2 * k + 1) / 8;
                let got = (raw[360 * 1280 + x] as f64 - 16.0) / 219.0;
                let want = bt709_oetf(tone_map(*l));
                eprintln!("{trc} level {l}: SDR {got:.3}, expected {want:.3}");
                assert!(
                    (got - want).abs() < 0.03,
                    "{trc} level {l}: got {got:.3}, want {want:.3}"
                );
            }
        }
    }
}
