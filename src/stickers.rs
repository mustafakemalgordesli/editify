//! Ready-made stickers: arrows, marks and faces to put on the video.
//!
//! They are drawn by Editify from simple shapes (like its sound effects are
//! generated), so there is nothing to download or license and they are sharp
//! at any size. A sticker is shown as a [`crate::titles::Title`], which gives
//! it a place, time, animation and keyframes.

use std::f32::consts::{PI, TAU};

use serde::{Deserialize, Serialize};

use crate::i18n::l;
use crate::subtitles::render::{Band, over};
use crate::subtitles::style::Rgba;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Sticker {
    Arrow,
    CurvedArrow,
    Ring,
    Underline,
    Check,
    Cross,
    Question,
    Exclamation,
    Heart,
    Star,
    Fire,
    Bolt,
    Burst,
    Crown,
    Bell,
    ThumbsUp,
    Play,
    Smile,
    Laugh,
    LoveEyes,
    Wow,
    Sad,
}

const RED: Rgba = [240, 48, 56, 255];
const YELLOW: Rgba = [255, 204, 40, 255];
const GREEN: Rgba = [34, 190, 92, 255];
const BLUE: Rgba = [52, 152, 255, 255];
const WHITE: Rgba = [255, 255, 255, 255];
const DARK: Rgba = [66, 38, 16, 255];

impl Sticker {
    pub const ALL: [Sticker; 22] = [
        Self::Arrow,
        Self::CurvedArrow,
        Self::Ring,
        Self::Underline,
        Self::Check,
        Self::Cross,
        Self::Question,
        Self::Exclamation,
        Self::Heart,
        Self::Star,
        Self::Fire,
        Self::Bolt,
        Self::Burst,
        Self::Crown,
        Self::Bell,
        Self::ThumbsUp,
        Self::Play,
        Self::Smile,
        Self::Laugh,
        Self::LoveEyes,
        Self::Wow,
        Self::Sad,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::Arrow => l("Ok", "Arrow"),
            Self::CurvedArrow => l("Kıvrık ok", "Curved arrow"),
            Self::Ring => l("Daire içine al", "Ring"),
            Self::Underline => l("Altını çiz", "Underline"),
            Self::Check => l("Onay", "Check"),
            Self::Cross => l("Çarpı", "Cross"),
            Self::Question => l("Soru işareti", "Question mark"),
            Self::Exclamation => l("Ünlem", "Exclamation mark"),
            Self::Heart => l("Kalp", "Heart"),
            Self::Star => l("Yıldız", "Star"),
            Self::Fire => l("Ateş", "Fire"),
            Self::Bolt => l("Şimşek", "Lightning"),
            Self::Burst => l("Patlama", "Burst"),
            Self::Crown => l("Taç", "Crown"),
            Self::Bell => l("Bildirim zili", "Bell"),
            Self::ThumbsUp => l("Beğeni", "Thumbs up"),
            Self::Play => l("Oynat düğmesi", "Play button"),
            Self::Smile => l("Gülümseme", "Smile"),
            Self::Laugh => l("Kahkaha", "Laughing"),
            Self::LoveEyes => l("Kalp gözler", "Heart eyes"),
            Self::Wow => l("Şaşkın", "Wow"),
            Self::Sad => l("Üzgün", "Sad"),
        }
    }

    /// Its main colour to start with.
    pub fn color(self) -> Rgba {
        match self {
            Self::Check => GREEN,
            Self::Question | Self::ThumbsUp => BLUE,
            Self::Star
            | Self::Bolt
            | Self::Crown
            | Self::Bell
            | Self::Smile
            | Self::Laugh
            | Self::LoveEyes
            | Self::Wow
            | Self::Sad => YELLOW,
            Self::Fire | Self::Burst => [255, 106, 26, 255],
            _ => RED,
        }
    }

    /// The parts, lowest first, in a space of -1..1 with y pointing down.
    fn layers(self, main: Rgba) -> Vec<Layer> {
        let part = |shape, color| Layer { shape, color };
        let face = || part(Shape::Circle((0.0, 0.0), 0.96), main);
        let eye = |x: f32| part(Shape::Line(vec![(x, -0.32), (x, -0.14)], 0.2), DARK);
        let mouth = |y: f32, r: f32| {
            // The lower half of a circle.
            let mut p = arc((0.0, y), r, 0.0, PI, 16);
            p.dedup();
            Shape::Poly(p, 0.06)
        };
        let drop = |x: f32, y: f32| {
            Shape::Poly(
                path(
                    (x, y - 0.2),
                    &[
                        ((x + 0.04, y - 0.06), (x + 0.14, y), (x + 0.14, y + 0.1)),
                        (
                            (x + 0.14, y + 0.28),
                            (x - 0.14, y + 0.28),
                            (x - 0.14, y + 0.1),
                        ),
                        ((x - 0.14, y), (x - 0.04, y - 0.06), (x, y - 0.2)),
                    ],
                ),
                0.02,
            )
        };
        match self {
            Self::Arrow => vec![part(
                Shape::Poly(
                    vec![
                        (-0.94, -0.2),
                        (0.1, -0.2),
                        (0.1, -0.56),
                        (0.92, 0.0),
                        (0.1, 0.56),
                        (0.1, 0.2),
                        (-0.94, 0.2),
                    ],
                    0.05,
                ),
                main,
            )],
            Self::CurvedArrow => vec![
                part(
                    Shape::Line(
                        path((-0.85, 0.5), &[((-0.6, -0.55), (0.25, -0.75), (0.58, 0.1))]),
                        0.2,
                    ),
                    main,
                ),
                part(
                    Shape::Poly(vec![(0.22, 0.12), (0.92, -0.16), (0.74, 0.62)], 0.05),
                    main,
                ),
            ],
            Self::Ring => {
                // Drawn by hand: a bit more than a full turn, not closed.
                let turn = (0..=72)
                    .map(|i| {
                        let k = i as f32 / 72.0;
                        let a = -2.3 + k * (TAU + 0.55);
                        let r = 0.84 + 0.1 * k;
                        (r * a.cos(), 0.68 * r * a.sin())
                    })
                    .collect();
                vec![part(Shape::Line(turn, 0.09), main)]
            }
            Self::Underline => vec![part(
                Shape::Line(
                    path(
                        (-0.92, -0.02),
                        &[
                            ((-0.4, -0.14), (0.4, -0.16), (0.9, -0.1)),
                            ((0.5, -0.06), (-0.1, 0.0), (-0.45, 0.12)),
                            ((-0.1, 0.06), (0.25, 0.06), (0.5, 0.1)),
                        ],
                    ),
                    0.1,
                ),
                main,
            )],
            Self::Check => vec![
                face(),
                part(
                    Shape::Line(vec![(-0.45, 0.03), (-0.12, 0.36), (0.47, -0.32)], 0.24),
                    WHITE,
                ),
            ],
            Self::Cross => vec![
                face(),
                part(Shape::Line(vec![(-0.36, -0.36), (0.36, 0.36)], 0.24), WHITE),
                part(Shape::Line(vec![(0.36, -0.36), (-0.36, 0.36)], 0.24), WHITE),
            ],
            Self::Question => {
                let mut hook = arc((0.0, -0.26), 0.29, -PI, 0.35 * PI, 18);
                hook.extend([(0.0, 0.13), (0.0, 0.22)]);
                vec![
                    face(),
                    part(Shape::Line(hook, 0.2), WHITE),
                    part(Shape::Circle((0.0, 0.55), 0.13), WHITE),
                ]
            }
            Self::Exclamation => vec![
                face(),
                part(Shape::Line(vec![(0.0, -0.54), (0.0, 0.14)], 0.23), WHITE),
                part(Shape::Circle((0.0, 0.52), 0.14), WHITE),
            ],
            Self::Heart => vec![
                part(heart((0.0, 0.0), 0.94), main),
                part(
                    Shape::Line(arc((-0.42, -0.3), 0.26, -PI, -0.55 * PI, 8), 0.12),
                    [255, 255, 255, 190],
                ),
            ],
            Self::Star => vec![part(Shape::Poly(star(5, 0.88, 0.42), 0.09), main)],
            Self::Fire => {
                let flame = |k: f32, dy: f32| {
                    let p = path(
                        (0.0, 0.95),
                        &[
                            ((-0.62, 0.95), (-0.8, 0.5), (-0.68, 0.12)),
                            ((-0.6, -0.1), (-0.46, -0.2), (-0.43, -0.45)),
                            ((-0.25, -0.35), (-0.18, -0.2), (-0.16, -0.05)),
                            ((-0.12, -0.45), (0.0, -0.75), (0.2, -0.95)),
                            ((0.2, -0.6), (0.42, -0.4), (0.58, -0.12)),
                            ((0.86, 0.35), (0.65, 0.95), (0.0, 0.95)),
                        ],
                    );
                    p.into_iter().map(|(x, y)| (x * k, y * k + dy)).collect()
                };
                vec![
                    part(Shape::Poly(flame(1.0, 0.0), 0.02), main),
                    part(Shape::Poly(flame(0.55, 0.36), 0.02), YELLOW),
                ]
            }
            Self::Bolt => vec![part(
                Shape::Poly(
                    vec![
                        (0.24, -0.92),
                        (-0.56, 0.16),
                        (-0.06, 0.16),
                        (-0.26, 0.92),
                        (0.56, -0.22),
                        (0.06, -0.22),
                    ],
                    0.05,
                ),
                main,
            )],
            Self::Burst => vec![
                part(Shape::Poly(star(12, 0.93, 0.66), 0.03), main),
                part(Shape::Poly(star(12, 0.66, 0.46), 0.03), YELLOW),
            ],
            Self::Crown => vec![
                part(
                    Shape::Poly(
                        vec![
                            (-0.7, 0.58),
                            (-0.88, -0.32),
                            (-0.4, 0.08),
                            (0.0, -0.56),
                            (0.4, 0.08),
                            (0.88, -0.32),
                            (0.7, 0.58),
                        ],
                        0.05,
                    ),
                    main,
                ),
                part(Shape::Circle((-0.88, -0.4), 0.11), main),
                part(Shape::Circle((0.0, -0.64), 0.12), main),
                part(Shape::Circle((0.88, -0.4), 0.11), main),
                part(Shape::Circle((0.0, 0.32), 0.12), RED),
                part(Shape::Circle((-0.42, 0.34), 0.09), BLUE),
                part(Shape::Circle((0.42, 0.34), 0.09), BLUE),
            ],
            Self::Bell => vec![
                part(Shape::Circle((0.0, 0.66), 0.19), shade(main, 0.72)),
                part(Shape::Circle((0.0, -0.76), 0.13), main),
                part(
                    Shape::Poly(
                        path(
                            (-0.74, 0.52),
                            &[
                                ((-0.5, 0.3), (-0.55, -0.05), (-0.5, -0.3)),
                                ((-0.42, -0.84), (0.42, -0.84), (0.5, -0.3)),
                                ((0.55, -0.05), (0.5, 0.3), (0.74, 0.52)),
                            ],
                        ),
                        0.05,
                    ),
                    main,
                ),
                part(Shape::Circle((0.5, -0.5), 0.32), RED),
                part(
                    Shape::Line(vec![(0.42, -0.57), (0.52, -0.66), (0.52, -0.34)], 0.09),
                    WHITE,
                ),
            ],
            Self::ThumbsUp => vec![
                part(
                    Shape::Poly(
                        vec![(-0.86, 0.0), (-0.58, 0.0), (-0.58, 0.78), (-0.86, 0.78)],
                        0.07,
                    ),
                    shade(main, 0.72),
                ),
                part(
                    Shape::Poly(
                        path(
                            (-0.38, 0.02),
                            &[
                                ((-0.15, -0.12), (-0.02, -0.4), (0.0, -0.72)),
                                ((0.02, -0.98), (0.36, -0.94), (0.34, -0.56)),
                                ((0.34, -0.4), (0.3, -0.26), (0.24, -0.1)),
                                ((0.45, -0.1), (0.6, -0.1), (0.72, -0.1)),
                                ((0.98, -0.08), (0.94, 0.22), (0.8, 0.24)),
                                ((0.94, 0.32), (0.88, 0.52), (0.74, 0.52)),
                                ((0.84, 0.66), (0.74, 0.8), (0.58, 0.8)),
                                ((0.2, 0.84), (-0.15, 0.8), (-0.38, 0.7)),
                            ],
                        ),
                        0.05,
                    ),
                    main,
                ),
                part(
                    Shape::Line(vec![(0.56, 0.22), (0.78, 0.22)], 0.05),
                    shade(main, 0.72),
                ),
                part(
                    Shape::Line(vec![(0.52, 0.52), (0.72, 0.52)], 0.05),
                    shade(main, 0.72),
                ),
            ],
            Self::Play => vec![
                part(
                    Shape::Poly(
                        vec![(-0.72, -0.44), (0.72, -0.44), (0.72, 0.44), (-0.72, 0.44)],
                        0.22,
                    ),
                    main,
                ),
                part(
                    Shape::Poly(vec![(-0.2, -0.3), (0.34, 0.0), (-0.2, 0.3)], 0.04),
                    WHITE,
                ),
            ],
            Self::Smile => vec![
                face(),
                eye(-0.32),
                eye(0.32),
                part(
                    Shape::Line(arc((0.0, 0.06), 0.5, 0.12 * PI, 0.88 * PI, 18), 0.12),
                    DARK,
                ),
            ],
            Self::Laugh => {
                let shut = |x: f32| {
                    let up = arc((x, -0.1), 0.19, -0.92 * PI, -0.08 * PI, 10);
                    part(Shape::Line(up, 0.11), DARK)
                };
                vec![
                    face(),
                    shut(-0.38),
                    shut(0.38),
                    part(mouth(0.12, 0.5), DARK),
                    part(Shape::Circle((0.0, 0.52), 0.17), [255, 96, 96, 255]),
                    part(drop(-0.76, 0.12), BLUE),
                    part(drop(0.76, 0.12), BLUE),
                ]
            }
            Self::LoveEyes => vec![
                face(),
                part(heart((-0.38, -0.2), 0.32), RED),
                part(heart((0.38, -0.2), 0.32), RED),
                part(mouth(0.22, 0.42), DARK),
            ],
            Self::Wow => vec![
                face(),
                part(Shape::Circle((-0.34, -0.18), 0.2), WHITE),
                part(Shape::Circle((0.34, -0.18), 0.2), WHITE),
                part(Shape::Circle((-0.34, -0.18), 0.1), DARK),
                part(Shape::Circle((0.34, -0.18), 0.1), DARK),
                part(
                    Shape::Line(arc((-0.34, -0.4), 0.2, -0.8 * PI, -0.2 * PI, 8), 0.07),
                    DARK,
                ),
                part(
                    Shape::Line(arc((0.34, -0.4), 0.2, -0.8 * PI, -0.2 * PI, 8), 0.07),
                    DARK,
                ),
                part(Shape::Line(vec![(0.0, 0.4), (0.0, 0.52)], 0.42), DARK),
            ],
            Self::Sad => vec![
                face(),
                eye(-0.32),
                eye(0.32),
                part(
                    Shape::Line(arc((0.0, 0.74), 0.42, -0.86 * PI, -0.14 * PI, 16), 0.12),
                    DARK,
                ),
                part(drop(-0.5, 0.26), BLUE),
            ],
        }
    }

    /// Draws it so that it is `width` pixels wide before turning it `turn`
    /// degrees clockwise (mirrored first if
    /// `flip`), with a border in the `border` colour (as if cut out
    /// of paper) and a soft shadow.
    pub fn render(self, width: f32, turn: f32, flip: bool, main: Rgba, border: Rgba) -> Band {
        let unit = (width / 2.0).max(4.0);
        let (sin, cos) = turn.to_radians().sin_cos();
        let mut layers = self.layers(main);
        let mut span = (0f32, 0f32, 0f32, 0f32);
        for l in &mut layers {
            l.shape.each_point(|p| {
                let x = if flip { -p.0 } else { p.0 };
                *p = (x * cos - p.1 * sin, x * sin + p.1 * cos);
            });
            let b = l.shape.bounds();
            span = (
                span.0.min(b.0),
                span.1.min(b.1),
                span.2.max(b.2),
                span.3.max(b.3),
            );
        }
        let edge = if border[3] > 0 { BORDER } else { 0.0 };
        // Even around the centre, so turning doesn't move the sticker.
        let room = edge + SHADOW.0 + SHADOW.1 + 1.0 / unit;
        let half_w = span.2.max(-span.0) + room;
        let half_h = span.3.max(-span.1) + room;
        let w = ((half_w * unit * 2.0).ceil() as usize).max(2);
        let h = ((half_h * unit * 2.0).ceil() as usize).max(2);
        let mut rgba = vec![0u8; w * h * 4];
        let boxes: Vec<_> = layers.iter().map(|l| l.shape.bounds()).collect();
        let pixel = |x: usize, y: usize| -> [u8; 4] {
            let p = (
                (x as f32 + 0.5 - w as f32 / 2.0) / unit,
                (y as f32 + 0.5 - h as f32 / 2.0) / unit,
            );
            // Distance to the whole sticker's edge (negative inside), at `p`
            // and where the shadow falling on `p` comes from.
            let reach = edge + SHADOW.1 + 2.0 / unit;
            let near = |p: Point| {
                layers
                    .iter()
                    .zip(&boxes)
                    .filter(|(_, b)| {
                        p.0 > b.0 - reach
                            && p.1 > b.1 - reach
                            && p.0 < b.2 + reach
                            && p.1 < b.3 + reach
                    })
                    .map(|(l, _)| l.shape.distance(p))
                    .fold(f32::MAX, f32::min)
            };
            let above = near((p.0, p.1 - SHADOW.0));
            let mut c = [0f32; 4];
            over(
                &mut c,
                [0, 0, 0, 110],
                (1.0 - (above - edge) / SHADOW.1).clamp(0.0, 1.0).powi(2),
            );
            let cov = |d: f32| (0.5 - d * unit).clamp(0.0, 1.0);
            if edge > 0.0 {
                over(&mut c, border, cov(near(p) - edge));
            }
            for (l, b) in layers.iter().zip(&boxes) {
                let m = 2.0 / unit;
                if p.0 > b.0 - m && p.1 > b.1 - m && p.0 < b.2 + m && p.1 < b.3 + m {
                    over(&mut c, l.color, cov(l.shape.distance(p)));
                }
            }
            [c[0], c[1], c[2], c[3] * 255.0].map(|v| v.round() as u8)
        };
        // Large ones take a while: share the rows between a few threads.
        let threads = std::thread::available_parallelism().map_or(1, |n| n.get().min(8));
        let rows = h.div_ceil(threads);
        std::thread::scope(|s| {
            for (k, part) in rgba.chunks_mut(rows * w * 4).enumerate() {
                let pixel = &pixel;
                s.spawn(move || {
                    for (i, o) in part.as_chunks_mut::<4>().0.iter_mut().enumerate() {
                        *o = pixel(i % w, k * rows + i / w);
                    }
                });
            }
        });
        Band {
            width: w as u32,
            height: h as u32,
            rgba,
        }
    }
}

type Point = (f32, f32);

/// Width of the border around a sticker (its own half-width is 1).
const BORDER: f32 = 0.07;
/// How far the shadow falls, and how soft it is.
const SHADOW: (f32, f32) = (0.03, 0.09);

struct Layer {
    shape: Shape,
    color: Rgba,
}

enum Shape {
    Circle(Point, f32),
    /// A closed outline, grown by a radius (which rounds its corners).
    Poly(Vec<Point>, f32),
    /// A line of some width with round ends.
    Line(Vec<Point>, f32),
}

impl Shape {
    fn each_point(&mut self, f: impl FnMut(&mut Point)) {
        match self {
            Self::Circle(c, _) => std::iter::once(c).for_each(f),
            Self::Poly(p, _) | Self::Line(p, _) => p.iter_mut().for_each(f),
        }
    }

    /// Left, top, right, bottom.
    fn bounds(&self) -> (f32, f32, f32, f32) {
        let (points, r) = match self {
            Self::Circle(c, r) => (std::slice::from_ref(c), *r),
            Self::Poly(p, r) => (p.as_slice(), *r),
            Self::Line(p, w) => (p.as_slice(), w / 2.0),
        };
        let start = (f32::MAX, f32::MAX, f32::MIN, f32::MIN);
        points.iter().fold(start, |b, p| {
            (
                b.0.min(p.0 - r),
                b.1.min(p.1 - r),
                b.2.max(p.0 + r),
                b.3.max(p.1 + r),
            )
        })
    }

    /// Distance to the edge; negative inside.
    fn distance(&self, p: Point) -> f32 {
        let to_segment = |a: Point, b: Point| {
            let (ex, ey) = (b.0 - a.0, b.1 - a.1);
            let (px, py) = (p.0 - a.0, p.1 - a.1);
            let k = ((px * ex + py * ey) / (ex * ex + ey * ey).max(1e-12)).clamp(0.0, 1.0);
            (px - ex * k).hypot(py - ey * k)
        };
        match self {
            Self::Circle(c, r) => (p.0 - c.0).hypot(p.1 - c.1) - r,
            Self::Line(points, w) => {
                points
                    .windows(2)
                    .map(|s| to_segment(s[0], s[1]))
                    .fold(f32::MAX, f32::min)
                    - w / 2.0
            }
            Self::Poly(points, r) => {
                let mut inside = false;
                let mut d = f32::MAX;
                let mut a = points[points.len() - 1];
                for &b in points {
                    d = d.min(to_segment(a, b));
                    if (a.1 > p.1) != (b.1 > p.1)
                        && p.0 < (b.0 - a.0) * (p.1 - a.1) / (b.1 - a.1) + a.0
                    {
                        inside = !inside;
                    }
                    a = b;
                }
                if inside { -d - r } else { d - r }
            }
        }
    }
}

fn shade(c: Rgba, k: f32) -> Rgba {
    [
        (c[0] as f32 * k) as u8,
        (c[1] as f32 * k) as u8,
        (c[2] as f32 * k) as u8,
        c[3],
    ]
}

/// Points along a circle from angle `from` to `to` (0 = right, clockwise).
fn arc(c: Point, r: f32, from: f32, to: f32, n: usize) -> Vec<Point> {
    (0..=n)
        .map(|i| {
            let a = from + (to - from) * i as f32 / n as f32;
            (c.0 + r * a.cos(), c.1 + r * a.sin())
        })
        .collect()
}

/// Points along Bézier curves, each given as two handles and an end.
fn path(start: Point, curves: &[(Point, Point, Point)]) -> Vec<Point> {
    const N: usize = 12;
    let mut out = vec![start];
    let mut a = start;
    for &(b, c, d) in curves {
        for i in 1..=N {
            let t = i as f32 / N as f32;
            let u = 1.0 - t;
            let at = |a: f32, b: f32, c: f32, d: f32| {
                u * u * u * a + 3.0 * u * u * t * b + 3.0 * u * t * t * c + t * t * t * d
            };
            out.push((at(a.0, b.0, c.0, d.0), at(a.1, b.1, c.1, d.1)));
        }
        a = d;
    }
    out
}

fn star(points: usize, outer: f32, inner: f32) -> Vec<Point> {
    (0..points * 2)
        .map(|i| {
            let a = -PI / 2.0 + i as f32 * PI / points as f32;
            let r = if i % 2 == 0 { outer } else { inner };
            (r * a.cos(), r * a.sin())
        })
        .collect()
}

fn heart(c: Point, r: f32) -> Shape {
    let p = (0..48)
        .map(|i| {
            let t = i as f32 / 48.0 * TAU;
            let x = 16.0 * t.sin().powi(3);
            let y =
                13.0 * t.cos() - 5.0 * (2.0 * t).cos() - 2.0 * (3.0 * t).cos() - (4.0 * t).cos();
            (c.0 + r * x / 16.0, c.1 - r * (y + 2.5) / 16.0)
        })
        .collect();
    Shape::Poly(p, 0.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_sticker_draws_whole_in_its_own_colour() {
        for s in Sticker::ALL {
            let b = s.render(200.0, 0.0, false, [10, 200, 90, 255], WHITE);
            let (w, h) = (b.width as usize, b.height as usize);
            assert!((150..=250).contains(&w), "{s:?} is {w} wide");
            let at = |x: usize, y: usize| &b.rgba[(y * w + x) * 4..(y * w + x) * 4 + 4];
            let edge = (0..w)
                .flat_map(|x| [at(x, 0), at(x, h - 1)])
                .chain((0..h).flat_map(|y| [at(0, y), at(w - 1, y)]))
                .map(|p| p[3])
                .max();
            assert!(edge < Some(12), "{s:?} is cut off: {edge:?}");
            let main = b
                .rgba
                .as_chunks::<4>()
                .0
                .iter()
                .filter(|p| **p == [10, 200, 90, 255])
                .count();
            assert!(main > 800, "{s:?}: {main} pixels of its colour");
        }
        // Different pictures.
        let mut all: Vec<Vec<u8>> = Sticker::ALL
            .iter()
            .map(|s| s.render(60.0, 0.0, false, RED, WHITE).rgba)
            .collect();
        all.sort();
        all.dedup();
        assert_eq!(all.len(), Sticker::ALL.len());
    }

    #[test]
    fn turning_keeps_the_centre() {
        let flat = Sticker::Arrow.render(200.0, 0.0, false, RED, WHITE);
        let down = Sticker::Arrow.render(200.0, 90.0, false, RED, WHITE);
        assert!(flat.width > flat.height && down.height > down.width);
        // The tip (last coloured row) is at the bottom middle.
        let w = down.width as usize;
        let last = down
            .rgba
            .as_chunks::<4>()
            .0
            .iter()
            .rposition(|p| *p == RED)
            .unwrap();
        assert!((last % w).abs_diff(w / 2) < 8);
        let bare = Sticker::Arrow.render(200.0, 0.0, false, RED, [0; 4]);
        assert!(bare.width < flat.width, "no border");
        // Mirroring an arrow is the same as turning it half way.
        let left = Sticker::Arrow.render(200.0, 0.0, true, RED, [0; 4]);
        let half = Sticker::Arrow.render(200.0, 180.0, false, RED, [0; 4]);
        let solid = |b: &Band, x: u32| {
            let i = (b.height / 2 * b.width + x) as usize * 4;
            b.rgba[i..i + 4] == RED
        };
        assert_eq!((left.width, left.height), (half.width, half.height));
        assert!((0..left.width).all(|x| solid(&left, x) == solid(&half, x)));
    }

    /// Writes all of them on one picture to look at:
    /// `cargo test -- --ignored sticker_sheet`.
    #[test]
    #[ignore]
    fn sticker_sheet() {
        const CELL: usize = 170;
        let (cols, rows) = (8, 3);
        let mut img: Vec<u8> = (0..CELL * cols * CELL * rows)
            .flat_map(|i| {
                let light = (i % (CELL * cols)) / CELL % 2 == 1;
                if light {
                    [235, 235, 235, 255]
                } else {
                    [70, 90, 80, 255]
                }
            })
            .collect();
        let started = std::time::Instant::now();
        for (n, s) in Sticker::ALL.into_iter().enumerate() {
            let b = s.render(130.0, 0.0, false, s.color(), WHITE);
            let (cx, cy) = (n % cols * CELL + CELL / 2, n / cols * CELL + CELL / 2);
            for y in 0..b.height as usize {
                for x in 0..b.width as usize {
                    let p = &b.rgba[(y * b.width as usize + x) * 4..][..4];
                    let (tx, ty) = (
                        cx + x - b.width as usize / 2,
                        cy + y - b.height as usize / 2,
                    );
                    let o = &mut img[(ty * CELL * cols + tx) * 4..][..4];
                    let mut c = [o[0] as f32, o[1] as f32, o[2] as f32, 1.0];
                    over(&mut c, [p[0], p[1], p[2], 255], p[3] as f32 / 255.0);
                    for k in 0..3 {
                        o[k] = c[k].round() as u8;
                    }
                }
            }
        }
        eprintln!("22 small ones: {:?}", started.elapsed());
        let started = std::time::Instant::now();
        Sticker::Laugh.render(1600.0, 20.0, false, YELLOW, WHITE);
        eprintln!("a 1600 px one: {:?}", started.elapsed());
        let path = std::env::temp_dir().join("editify_stickers.rgba");
        std::fs::write(&path, img).unwrap();
        eprintln!("{} ({}x{})", path.display(), CELL * cols, CELL * rows);
    }
}
