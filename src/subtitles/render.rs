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
    // Only the group of words being spoken, if the style asks for it.
    let n = style.words_shown as usize;
    if let Some(a) = active
        && n > 0
        && caption.words.len() > n
    {
        let first = (a.min(caption.words.len() - 1) / n) * n;
        let mut group = caption.clone();
        group.words = caption.words.iter().skip(first).take(n).cloned().collect();
        return render(&group, Some(a - first), style, w, h);
    }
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
        let mut space = sf.h_advance(font.glyph_id(' '));
        if style.mode == Mode::Box {
            // Room for the box around a word.
            space = space.max(px * 0.36);
        }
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
        // A single long word in a big size may be wider than the frame allows.
        let widest = lines
            .iter()
            .flatten()
            .map(|(_, ww)| *ww)
            .fold(0.0, f32::max);
        if (lines.len() <= MAX_LINES && widest <= max_w) || px <= 10.0 {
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
    // The word on a box is drawn apart: an outline would hide its box.
    let mut boxed = vec![0f32; if style.mode == Mode::Box { bw * bh } else { 0 }];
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
        let target = if p.active {
            &mut hi
        } else if style.mode == Mode::Box && active == Some(p.index) {
            &mut boxed
        } else {
            &mut fill
        };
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

    // The box under the whole subtitle, and the spoken word's.
    let mut under = None;
    let mut word_box = None;
    if style.background[3] > 0 {
        let text_w = placed
            .iter()
            .map(|p| {
                (p.x - w as f32 / 2.0)
                    .abs()
                    .max((p.x + p.width - w as f32 / 2.0).abs())
            })
            .chain(sec_lines.iter().map(|l| text_width(&font, sec_px, l) / 2.0))
            .fold(0.0, f32::max);
        if text_w > 0.0 {
            let mid = w as f32 / 2.0;
            under = Some(RoundBox {
                x: (mid - text_w - px * 0.35, mid + text_w + px * 0.35),
                y: (top - px * 0.12, top + main_h + sec_h + px * 0.12),
                radius: px * 0.25,
                color: style.background,
            });
        }
    }
    if style.mode == Mode::Box
        && let Some(p) = placed.iter().find(|p| active == Some(p.index))
    {
        let y = top + p.line as f32 * line_h;
        word_box = Some(RoundBox {
            x: (p.x - px * 0.16, p.x + p.width + px * 0.16),
            y: (y - px * 0.08, y + px * 1.08),
            radius: px * 0.2,
            color: style.highlight,
        });
    }

    // The translation is drawn as text of its own colour: merge it in.
    let any_sec = sec.iter().any(|v| *v > 0.0);
    let mut rgba = compose_with(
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
            // A shadow would only smudge the bar.
            shadow: style.background[3] == 0,
        },
    );
    if let Some(b) = &under {
        put_under(&mut rgba, bw, b);
    }
    if let Some(b) = &word_box {
        for (i, p) in rgba.as_chunks_mut::<4>().0.iter_mut().enumerate() {
            let cov = b.coverage(i % bw, i / bw);
            if cov <= 0.0 && boxed[i] <= 0.0 {
                continue;
            }
            let mut dst = [p[0] as f32, p[1] as f32, p[2] as f32, p[3] as f32 / 255.0];
            over(&mut dst, b.color, cov);
            over(&mut dst, style.text, boxed[i]);
            *p = to_bytes(dst);
        }
    }
    Band {
        width: w,
        height: band_h,
        rgba,
    }
}

/// A few words in `look`, cropped to what's drawn (for the style cards).
pub fn sample(look: &CaptionStyle) -> Band {
    let words = crate::i18n::l("Bu çok iyi", "This is great")
        .split(' ')
        .map(|t| super::Word {
            text: t.into(),
            start: 0.0,
            end: 1.0,
        })
        .collect();
    let caption = Caption {
        translation: None,
        words,
    };
    let look = CaptionStyle {
        size: 0.2,
        ..look.clone()
    };
    // The last word, so looks that build up the line show all of it.
    let b = render(&caption, Some(2), &look, 640, 360);
    let w = b.width as usize;
    let drawn = |i: &usize| b.rgba[i * 4 + 3] > 0;
    let all = 0..b.rgba.len() / 4;
    let x0 = all.clone().filter(drawn).map(|i| i % w).min().unwrap_or(0);
    let x1 = all
        .clone()
        .filter(drawn)
        .map(|i| i % w)
        .max()
        .unwrap_or(w - 1);
    let y0 = all.clone().find(drawn).map_or(0, |i| i / w);
    let y1 = all
        .rev()
        .find(drawn)
        .map_or(b.height as usize - 1, |i| i / w);
    Band {
        width: (x1 - x0 + 1) as u32,
        height: (y1 - y0 + 1) as u32,
        rgba: (y0..=y1)
            .flat_map(|y| &b.rgba[(y * w + x0) * 4..(y * w + x1 + 1) * 4])
            .copied()
            .collect(),
    }
}

/// A filled box with rounded corners, in pixels.
pub(crate) struct RoundBox {
    /// Left and right edge.
    pub x: (f32, f32),
    /// Top and bottom edge.
    pub y: (f32, f32),
    pub radius: f32,
    pub color: Rgba,
}

impl RoundBox {
    /// How much of pixel (`x`, `y`) the box covers.
    fn coverage(&self, x: usize, y: usize) -> f32 {
        let ((x0, x1), (y0, y1)) = (self.x, self.y);
        let r = self.radius.min((y1 - y0) / 2.0).min((x1 - x0) / 2.0);
        let (fx, fy) = (x as f32 + 0.5, y as f32 + 0.5);
        let dx = (x0 + r - fx).max(fx - (x1 - r)).max(0.0);
        let dy = (y0 + r - fy).max(fy - (y1 - r)).max(0.0);
        (r - dx.hypot(dy) + 0.5).clamp(0.0, 1.0)
    }
}

/// A pixel from [`over`] as bytes.
fn to_bytes(p: [f32; 4]) -> [u8; 4] {
    [p[0], p[1], p[2], p[3] * 255.0].map(|v| v.round() as u8)
}

/// Puts a box under an RGBA image `bw` pixels wide.
pub(crate) fn put_under(rgba: &mut [u8], bw: usize, b: &RoundBox) {
    for (i, p) in rgba.as_chunks_mut::<4>().0.iter_mut().enumerate() {
        let cov = b.coverage(i % bw, i / bw);
        if cov <= 0.0 {
            continue;
        }
        let mut dst = [0f32; 4];
        over(&mut dst, b.color, cov);
        over(&mut dst, [p[0], p[1], p[2], 255], p[3] as f32 / 255.0);
        *p = to_bytes(dst);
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
    fn spoken_word_gets_a_box_that_moves() {
        let s = CaptionStyle {
            mode: Mode::Box,
            highlight: [124, 58, 237, 255],
            ..CaptionStyle::default()
        };
        let text = cap("Bir iki üç");
        // The box's left and right edge.
        let span = |word| {
            let b = render(&text, Some(word), &s, 1280, 720);
            let xs: Vec<usize> = (0..b.rgba.len() / 4)
                .filter(|i| b.rgba[i * 4..i * 4 + 4] == s.highlight)
                .map(|i| i % 1280)
                .collect();
            (*xs.iter().min().unwrap(), *xs.iter().max().unwrap())
        };
        let (a, b, c) = (span(0), span(1), span(2));
        assert!(a.0 < a.1 && a.1 < b.0 && b.1 < c.0, "{a:?} {b:?} {c:?}");
        // The text stays in its own colour.
        let r = render(&text, Some(0), &s, 1280, 720);
        assert!(colored_pixels(&r, s.text) > 300);
    }

    #[test]
    fn background_sits_behind_the_whole_line() {
        let s = CaptionStyle {
            background: [255, 0, 0, 255],
            outline: [0, 0, 0, 0],
            ..CaptionStyle::default()
        };
        let b = render(&cap("Merhaba dünya"), Some(0), &s, 1280, 720);
        assert!(colored_pixels(&b, s.background) > 5000);
        assert!(colored_pixels(&b, s.text) > 300);
        assert_eq!(b.rgba[3], 0, "the rest of the band stays clear");
    }

    #[test]
    fn only_the_spoken_group_of_words_shows() {
        let s = CaptionStyle {
            words_shown: 2,
            ..CaptionStyle::default()
        };
        let whole = CaptionStyle::default();
        let text = cap("Bir iki üç dört beş");
        for (word, group) in [(0, "Bir iki"), (1, "Bir iki"), (2, "üç dört"), (4, "beş")] {
            let got = render(&text, Some(word), &s, 1280, 720);
            let want = render(&cap(group), Some(0), &whole, 1280, 720);
            assert!(got.rgba == want.rgba, "word {word} shows {group}");
        }
    }

    #[test]
    fn a_long_word_in_a_big_size_fits_the_frame() {
        for (name, look) in crate::subtitles::style::templates() {
            let b = render(
                &cap("Çekoslovakyalılaştıramadıklarımızdan"),
                Some(0),
                &look,
                1080,
                1920,
            );
            let edge = (0..b.height as usize)
                .flat_map(|y| [y * 1080, y * 1080 + 1079])
                .all(|i| b.rgba[i * 4 + 3] == 0);
            assert!(edge, "{name}");
        }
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
