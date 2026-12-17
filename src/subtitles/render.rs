//! Draws a caption into a transparent RGBA band. The same output is shown in
//! the preview and burned into exports, so what you see is what you get.

use ab_glyph::{Font, FontRef, PxScale, ScaleFont, point};

use super::Caption;
use super::style::{CaptionStyle, Mode, Rgba, uppercase};

const MAX_LINES: usize = 2;
const LINE_SPACING: f32 = 1.15;
const ACTIVE_SCALE: f32 = 1.1;
/// Space between the main lines and the translation, in main-line font heights.
const SECONDARY_GAP: f32 = 0.3;

/// Where the caption band sits in a `w`x`h` frame: `(band height, top y)`.
/// The band has a fixed size for a given style, so exports can stream it.
pub fn band_geometry(style: &CaptionStyle, w: u32, h: u32) -> (u32, u32) {
    let px = font_px(style, w, h);
    let mut lines = LINE_SPACING * MAX_LINES as f32 + 0.6;
    if style.bilingual {
        // Room for a two-line translation under the main lines.
        lines += SECONDARY_GAP + style.secondary_scale() * LINE_SPACING * MAX_LINES as f32;
    }
    let band_h = ((px * lines).ceil() as u32).min(h).max(2);
    let band_h = band_h + band_h % 2;
    let center = style.center() * h as f32;
    let top = (center - band_h as f32 / 2.0).clamp(0.0, (h - band_h) as f32) as u32;
    (band_h, top & !1)
}

fn font_px(style: &CaptionStyle, w: u32, h: u32) -> f32 {
    // Portrait videos would get huge text from height alone; cap by width too.
    (style.size * h as f32)
        .min(style.size * 1.6 * w as f32)
        .max(8.0)
}

pub struct Band {
    pub width: u32,
    pub height: u32,
    /// Straight (non-premultiplied) RGBA.
    pub rgba: Vec<u8>,
}

struct Placed {
    index: usize,
    text: String,
    x: f32,
    line: usize,
    width: f32,
    active: bool,
}

/// Renders `caption` (with word `active` highlighted) for a `w`x`h` video.
pub fn render(
    caption: &Caption,
    active: Option<usize>,
    style: &CaptionStyle,
    w: u32,
    h: u32,
) -> Band {
    let (band_h, _) = band_geometry(style, w, h);
    let base_px = font_px(style, w, h);
    let mut px = base_px;
    let font = style.font.font();
    let max_w = w as f32 * 0.86;

    let words: Vec<String> = caption
        .words
        .iter()
        .map(|wd| {
            if style.uppercase {
                uppercase(&wd.text, style.language)
            } else {
                wd.text.clone()
            }
        })
        .collect();

    // Wrap into at most MAX_LINES; shrink the font until it fits.
    let placed = loop {
        let sf = font.as_scaled(PxScale::from(px));
        let space = sf.h_advance(font.glyph_id(' '));
        let width_of = |s: &str| {
            let mut wsum = 0.0;
            let mut prev = None;
            for c in s.chars() {
                let id = font.glyph_id(c);
                if let Some(p) = prev {
                    wsum += sf.kern(p, id);
                }
                wsum += sf.h_advance(id);
                prev = Some(id);
            }
            wsum
        };
        // In highlight mode every word gets room for its grown size, so the
        // line neither overlaps nor shifts as the highlight moves.
        let grow = if style.mode == Mode::Highlight {
            ACTIVE_SCALE
        } else {
            1.0
        };
        let mut lines: Vec<Vec<(usize, f32)>> = vec![Vec::new()];
        let mut line_w = 0.0;
        for (i, wd) in words.iter().enumerate() {
            let ww = width_of(wd) * grow;
            let needed = if lines.last().unwrap().is_empty() {
                ww
            } else {
                line_w + space + ww
            };
            if needed > max_w && !lines.last().unwrap().is_empty() {
                lines.push(Vec::new());
                line_w = ww;
            } else {
                line_w = needed;
            }
            lines.last_mut().unwrap().push((i, ww));
        }
        if lines.len() <= MAX_LINES || px <= 10.0 {
            let mut placed = Vec::new();
            for (li, line) in lines.iter().enumerate() {
                let total: f32 = line.iter().map(|(_, ww)| ww).sum::<f32>()
                    + space * (line.len().saturating_sub(1)) as f32;
                let mut x = (w as f32 - total) / 2.0;
                for &(i, ww) in line {
                    placed.push(Placed {
                        index: i,
                        text: words[i].clone(),
                        x,
                        line: li,
                        width: ww,
                        active: style.mode == Mode::Highlight && active == Some(i),
                    });
                    x += ww + space;
                }
            }
            break (placed, lines.len());
        }
        px *= 0.9;
    };
    let (placed, n_lines) = placed;

    // The translation line(s), wrapped on their own at their own size.
    let translation = caption
        .translation
        .as_deref()
        .map(str::trim)
        .filter(|t| style.bilingual && !t.is_empty())
        .map(|t| {
            if style.secondary_uppercase {
                uppercase(t, super::Language::Auto)
            } else {
                t.to_string()
            }
        });
    let (sec_lines, sec_px) = match &translation {
        Some(t) => wrap_plain(&font, t, base_px * style.secondary_scale(), max_w),
        None => (Vec::new(), 0.0),
    };

    let (bw, bh) = (w as usize, band_h as usize);
    let mut fill = vec![0f32; bw * bh];
    let mut hi = vec![0f32; bw * bh];
    let mut sec = vec![0f32; bw * bh];
    let line_h = px * LINE_SPACING;
    let ascent = font.as_scaled(PxScale::from(px)).ascent();
    let main_h = line_h * (n_lines as f32 - 1.0) + px;
    let gap = base_px * SECONDARY_GAP;
    let sec_h = if sec_lines.is_empty() {
        0.0
    } else {
        gap + sec_px * LINE_SPACING * (sec_lines.len() as f32 - 1.0) + sec_px
    };
    let top = (bh as f32 - main_h - sec_h) / 2.0;
    let sec_ascent = font.as_scaled(PxScale::from(sec_px.max(1.0))).ascent();
    for (j, line) in sec_lines.iter().enumerate() {
        let lw = text_width(&font, sec_px, line);
        let baseline = top + main_h + gap + j as f32 * sec_px * LINE_SPACING + sec_ascent;
        draw_text(
            &font,
            sec_px,
            line,
            (w as f32 - lw) / 2.0,
            baseline,
            &mut sec,
            bw,
            bh,
        );
    }

    for p in &placed {
        // Word-by-word: words not yet spoken keep their place but aren't drawn.
        if style.reveal && active.is_some_and(|a| p.index > a) {
            continue;
        }
        let scale = if p.active { px * ACTIVE_SCALE } else { px };
        let sf = font.as_scaled(PxScale::from(scale));
        // Centre the word (at its current size) in its reserved box.
        let natural = {
            let mut wsum = 0.0;
            let mut prev = None;
            for c in p.text.chars() {
                let id = font.glyph_id(c);
                if let Some(pr) = prev {
                    wsum += sf.kern(pr, id);
                }
                wsum += sf.h_advance(id);
                prev = Some(id);
            }
            wsum
        };
        let mut x = p.x + (p.width - natural) / 2.0;
        let baseline = top + p.line as f32 * line_h + ascent * (scale / px) - (scale - px) / 2.0;
        let target = if p.active { &mut hi } else { &mut fill };
        let mut prev = None;
        for c in p.text.chars() {
            let id = font.glyph_id(c);
            if let Some(pr) = prev {
                x += sf.kern(pr, id);
            }
            let glyph = id.with_scale_and_position(scale, point(x, baseline));
            if let Some(outline) = font.outline_glyph(glyph) {
                let b = outline.px_bounds();
                outline.draw(|gx, gy, cov| {
                    let (xx, yy) = (b.min.x as i32 + gx as i32, b.min.y as i32 + gy as i32);
                    if xx >= 0 && yy >= 0 && (xx as usize) < bw && (yy as usize) < bh {
                        let i = yy as usize * bw + xx as usize;
                        target[i] = (target[i] + cov).min(1.0);
                    }
                });
            }
            x += sf.h_advance(id);
            prev = Some(id);
        }
    }

    // The translation is drawn as text of its own colour: merge it in.
    let any_sec = sec.iter().any(|v| *v > 0.0);
    let rgba = compose_with(
        &fill,
        &hi,
        any_sec.then_some((sec.as_slice(), style.secondary_text)),
        bw,
        bh,
        px,
        Colors {
            text: style.text,
            highlight: style.highlight,
            outline: style.outline,
            shadow: true,
        },
    );
    Band {
        width: w,
        height: band_h,
        rgba,
    }
}

/// Wraps plain `text` into at most [`MAX_LINES`] lines no wider than
/// `max_w`, shrinking from `px` until it fits. Returns the lines and the size.
fn wrap_plain(font: &FontRef, text: &str, mut px: f32, max_w: f32) -> (Vec<String>, f32) {
    let words: Vec<&str> = text.split_whitespace().collect();
    loop {
        let space = text_width(font, px, " ");
        let mut lines: Vec<String> = Vec::new();
        let mut line_w = 0.0;
        for wd in &words {
            let ww = text_width(font, px, wd);
            match lines.last_mut() {
                Some(line) if line_w + space + ww <= max_w => {
                    line.push(' ');
                    line.push_str(wd);
                    line_w += space + ww;
                }
                _ => {
                    lines.push(wd.to_string());
                    line_w = ww;
                }
            }
        }
        if lines.len() <= MAX_LINES || px <= 8.0 {
            return (lines, px);
        }
        px *= 0.9;
    }
}

/// Colours for [`compose`].
pub(crate) struct Colors {
    pub text: Rgba,
    pub highlight: Rgba,
    pub outline: Rgba,
    pub shadow: bool,
}

/// Turns glyph coverage (`fill` in the text colour, `hi` in the highlight
/// colour) into straight RGBA with an outline and a soft drop shadow.
pub(crate) fn compose(
    fill: &[f32],
    hi: &[f32],
    bw: usize,
    bh: usize,
    px: f32,
    colors: Colors,
) -> Vec<u8> {
    compose_with(fill, hi, None, bw, bh, px, colors)
}

/// [`compose`] with an optional third layer of text in its own colour.
pub(crate) fn compose_with(
    fill: &[f32],
    hi: &[f32],
    extra: Option<(&[f32], Rgba)>,
    bw: usize,
    bh: usize,
    px: f32,
    colors: Colors,
) -> Vec<u8> {
    // Outline: dilate the combined text coverage with a disc.
    let r = (px * 0.13).max(2.0);
    let ri = r.ceil() as i32;
    let offsets: Vec<(i32, i32, f32)> = (-ri..=ri)
        .flat_map(|dy| (-ri..=ri).map(move |dx| (dx, dy)))
        .filter_map(|(dx, dy)| {
            let d = ((dx * dx + dy * dy) as f32).sqrt();
            (d <= r + 0.5).then(|| (dx, dy, (r + 0.5 - d).clamp(0.0, 1.0)))
        })
        .collect();
    let text_cov: Vec<f32> = fill
        .iter()
        .zip(hi)
        .enumerate()
        .map(|(i, (a, b))| (a + b + extra.map_or(0.0, |(e, _)| e[i])).min(1.0))
        .collect();
    let mut stroke = vec![0f32; bw * bh];
    if colors.outline[3] > 0 || colors.shadow {
        for y in 0..bh {
            for x in 0..bw {
                let c = text_cov[y * bw + x];
                if c <= 0.0 {
                    continue;
                }
                for &(dx, dy, wgt) in &offsets {
                    let (xx, yy) = (x as i32 + dx, y as i32 + dy);
                    if xx >= 0 && yy >= 0 && (xx as usize) < bw && (yy as usize) < bh {
                        let i = yy as usize * bw + xx as usize;
                        let v = c * wgt;
                        if v > stroke[i] {
                            stroke[i] = v;
                        }
                    }
                }
            }
        }
    }

    // Soft drop shadow: the outline shape, shifted down, at partial opacity.
    let shift = (r * 0.8).round() as usize;
    let shadow_at = |i: usize| -> f32 {
        let (x, y) = (i % bw, i / bw);
        if colors.shadow && y >= shift {
            stroke[(y - shift) * bw + x] * 0.45
        } else {
            0.0
        }
    };

    let mut rgba = vec![0u8; bw * bh * 4];
    for i in 0..bw * bh {
        let shadow = shadow_at(i);
        if stroke[i] <= 0.0 && shadow <= 0.0 && text_cov[i] <= 0.0 {
            continue;
        }
        let mut px4 = [0f32; 4];
        over(&mut px4, [0, 0, 0, 255], shadow);
        over(&mut px4, colors.outline, stroke[i]);
        over(&mut px4, colors.text, fill[i]);
        over(&mut px4, colors.highlight, hi[i]);
        if let Some((e, col)) = extra {
            over(&mut px4, col, e[i]);
        }
        rgba[i * 4] = px4[0].round() as u8;
        rgba[i * 4 + 1] = px4[1].round() as u8;
        rgba[i * 4 + 2] = px4[2].round() as u8;
        rgba[i * 4 + 3] = (px4[3] * 255.0).round() as u8;
    }
    rgba
}

/// Straight-alpha "over" of colour `col` at coverage `a` onto `dst` (RGB 0..255, A 0..1).
pub(crate) fn over(dst: &mut [f32; 4], col: Rgba, a: f32) {
    let a = a * col[3] as f32 / 255.0;
    if a <= 0.0 {
        return;
    }
    let out_a = a + dst[3] * (1.0 - a);
    for k in 0..3 {
        dst[k] = (col[k] as f32 * a + dst[k] * dst[3] * (1.0 - a)) / out_a.max(1e-6);
    }
    dst[3] = out_a;
}

/// Width of `text` at `px` pixels, with kerning.
pub(crate) fn text_width(font: &FontRef, px: f32, text: &str) -> f32 {
    let sf = font.as_scaled(PxScale::from(px));
    let mut wsum = 0.0;
    let mut prev = None;
    for c in text.chars() {
        let id = font.glyph_id(c);
        if let Some(p) = prev {
            wsum += sf.kern(p, id);
        }
        wsum += sf.h_advance(id);
        prev = Some(id);
    }
    wsum
}

/// The font's ascent at `px` pixels.
pub(crate) fn ascent(font: &FontRef, px: f32) -> f32 {
    font.as_scaled(PxScale::from(px)).ascent()
}

/// Adds the glyph coverage of `text` (left edge `x`, on `baseline`) to `target`.
#[allow(clippy::too_many_arguments)]
pub(crate) fn draw_text(
    font: &FontRef,
    px: f32,
    text: &str,
    mut x: f32,
    baseline: f32,
    target: &mut [f32],
    bw: usize,
    bh: usize,
) {
    let sf = font.as_scaled(PxScale::from(px));
    let mut prev = None;
    for c in text.chars() {
        let id = font.glyph_id(c);
        if let Some(pr) = prev {
            x += sf.kern(pr, id);
        }
        let glyph = id.with_scale_and_position(px, point(x, baseline));
        if let Some(outline) = font.outline_glyph(glyph) {
            let b = outline.px_bounds();
            outline.draw(|gx, gy, cov| {
                let (xx, yy) = (b.min.x as i32 + gx as i32, b.min.y as i32 + gy as i32);
                if xx >= 0 && yy >= 0 && (xx as usize) < bw && (yy as usize) < bh {
                    let i = yy as usize * bw + xx as usize;
                    target[i] = (target[i] + cov).min(1.0);
                }
            });
        }
        x += sf.h_advance(id);
        prev = Some(id);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::subtitles::Word;

    fn cap(text: &str) -> Caption {
        Caption {
            translation: None,
            words: text
                .split(' ')
                .enumerate()
                .map(|(i, t)| Word {
                    text: t.into(),
                    start: i as f64,
                    end: i as f64 + 0.9,
                })
                .collect(),
        }
    }

    fn colored_pixels(b: &Band, col: Rgba) -> usize {
        b.rgba
            .as_chunks::<4>()
            .0
            .iter()
            .filter(|p| p[3] == 255 && p[0] == col[0] && p[1] == col[1] && p[2] == col[2])
            .count()
    }

    #[test]
    fn band_has_fixed_size_and_stays_in_frame() {
        let s = CaptionStyle::default();
        let (bh, top) = band_geometry(&s, 1920, 1080);
        assert!(bh > 0 && top + bh <= 1080);
        let b = render(&cap("Merhaba dünya"), Some(0), &s, 1920, 1080);
        assert_eq!((b.width, b.height), (1920, bh));
        assert_eq!(b.rgba.len(), (1920 * bh * 4) as usize);
    }

    #[test]
    fn words_appear_as_they_are_spoken() {
        let s = CaptionStyle {
            reveal: true,
            ..CaptionStyle::default()
        };
        let text = cap("Bir iki üç");
        let first = colored_pixels(&render(&text, Some(0), &s, 1280, 720), s.text);
        let two = colored_pixels(&render(&text, Some(1), &s, 1280, 720), s.text);
        let all = colored_pixels(&render(&text, Some(2), &s, 1280, 720), s.text);
        assert!(
            first > 0 && first < two && two < all,
            "{first} < {two} < {all}"
        );
        // Off: the whole line from the first word.
        let plain = CaptionStyle::default();
        let whole = colored_pixels(&render(&text, Some(0), &plain, 1280, 720), plain.text);
        assert_eq!(whole, all);
        // Words that appeared don't move: the first word's pixels are the same.
        let a = render(&text, Some(0), &s, 1280, 720);
        let b = render(&text, Some(2), &s, 1280, 720);
        let left = (0..a.height as usize)
            .flat_map(|y| (0..400).map(move |x| (y * 1280 + x) * 4))
            .all(|i| a.rgba[i..i + 4] == b.rgba[i..i + 4]);
        assert!(left, "the first word stays in place");
    }

    #[test]
    fn active_word_is_highlighted() {
        let s = CaptionStyle {
            mode: Mode::Highlight,
            ..CaptionStyle::default()
        };
        let with = render(&cap("Şimdi izleyin"), Some(1), &s, 1280, 720);
        assert!(colored_pixels(&with, s.highlight) > 100);
        assert!(colored_pixels(&with, s.text) > 100);
        let line = CaptionStyle {
            mode: Mode::Line,
            ..s.clone()
        };
        let without = render(&cap("Şimdi izleyin"), Some(1), &line, 1280, 720);
        assert_eq!(colored_pixels(&without, s.highlight), 0);
    }

    #[test]
    fn long_text_wraps_and_fits() {
        let s = CaptionStyle::default();
        let b = render(
            &cap("Bu çok uzun bir altyazı satırı ekranın genişliğine sığmayacak kadar uzun"),
            None,
            &s,
            720,
            1280,
        );
        // Nothing drawn in the outer 2% margins: text was wrapped/shrunk to fit.
        let margin = (720.0 * 0.02) as usize;
        for row in b.rgba.as_chunks::<{ 720 * 4 }>().0.iter() {
            assert!(
                row[..margin * 4]
                    .as_chunks::<4>()
                    .0
                    .iter()
                    .all(|p| p[3] == 0)
            );
            assert!(
                row[(720 - margin) * 4..]
                    .as_chunks::<4>()
                    .0
                    .iter()
                    .all(|p| p[3] == 0)
            );
        }
    }

    #[test]
    fn translation_line_has_its_own_colour_and_size() {
        let s = CaptionStyle {
            bilingual: true,
            ..CaptionStyle::default()
        };
        let mut c = cap("Hello world");
        c.translation = Some("Merhaba dünya".into());
        let b = render(&c, Some(0), &s, 1280, 720);
        let rows = |col: Rgba| -> Vec<usize> {
            (0..b.height as usize)
                .filter(|y| {
                    b.rgba[y * 1280 * 4..(y + 1) * 1280 * 4]
                        .as_chunks::<4>()
                        .0
                        .iter()
                        .any(|p| p[3] == 255 && p[..3] == col[..3])
                })
                .collect()
        };
        let (white, yellow) = (rows(s.text), rows(s.secondary_text));
        assert!(!white.is_empty() && !yellow.is_empty());
        assert!(
            white.iter().max() < yellow.iter().min(),
            "translation sits under the words"
        );
        assert!(yellow.len() < white.len(), "translation is smaller");
        // Off: no translation drawn, and the band is smaller.
        let plain = CaptionStyle::default();
        let b2 = render(&c, Some(0), &plain, 1280, 720);
        assert_eq!(colored_pixels(&b2, s.secondary_text), 0);
        assert!(b2.height < b.height);
    }

    #[test]
    fn turkish_glyphs_render() {
        let s = CaptionStyle {
            uppercase: true,
            ..CaptionStyle::default()
        };
        let b = render(&cap("ğüşıöç"), None, &s, 1280, 720);
        assert!(colored_pixels(&b, s.text) > 200);
    }
}
