use super::canvas::{over_texel, Pixels, Source};
use super::draw::Align;
use crate::paint::images::{bilinear, half, mip_size, Bitmap, Detail, MediaInfo, Part};
use crate::paint::sampler::{mix, mix_smooth, smooth, Axis, Tap};
use crate::paint::turn::Turn;
use tiny_skia::{Point, Rect, Transform};

const OWN_SIZE: f32 = 1.0 / 32768.0;
const WHOLE_PIXEL: f32 = 1.0 / 256.0;

pub(super) struct Place {
    pub part: Part,
    pub detail: Detail,
    pub onto: Rect,
    to: Transform,
    back: Transform,
    share: f32,
}

fn from_to(from: Rect, onto: Rect) -> Transform {
    let (sx, sy) = (onto.width() / from.width(), onto.height() / from.height());
    let (tx, ty) = (onto.left() - from.left() * sx, onto.top() - from.top() * sy);
    Transform::from_row(sx, 0.0, 0.0, sy, tx, ty)
}

fn settled(to: Transform) -> Transform {
    let own_size = |scale: f32| (scale - 1.0).abs() <= OWN_SIZE;
    if to.kx != 0.0 || to.ky != 0.0 || !own_size(to.sx) || !own_size(to.sy) {
        return to;
    }
    let (x, y) = (to.tx.round(), to.ty.round());
    if (to.tx - x).abs() <= WHOLE_PIXEL && (to.ty - y).abs() <= WHOLE_PIXEL {
        return Transform::from_translate(x, y);
    }
    Transform::from_translate(to.tx, to.ty)
}

fn fit(align: Option<Align>, size: (f32, f32), frame: [f32; 4]) -> ([f32; 4], [f32; 4]) {
    let (mut from, mut onto) = ([0.0, 0.0, size.0, size.1], frame);
    let Some(align) = align else {
        return (from, onto);
    };
    let [x, y, w, h] = frame;
    let slope = size.1 / size.0;
    if align.slice {
        if h < w * slope {
            from[3] = h * (size.0 / w);
            from[1] = size.1 * align.y - from[3] * align.y;
        }
        if w < h / slope {
            from[2] = w * (size.1 / h);
            from[0] = size.0 * align.x - from[2] * align.x;
        }
    } else {
        if h > w * slope {
            onto[3] = w * slope;
            onto[1] = y + h * align.y - onto[3] * align.y;
        }
        if w > h / slope {
            onto[2] = h / slope;
            onto[0] = x + w * align.x - onto[2] * align.x;
        }
    }
    (from, onto)
}

impl Place {
    pub fn new(
        align: Option<Align>,
        info: &MediaInfo,
        frame: [f32; 4],
        ctm: Transform,
        tiled: bool,
    ) -> Option<Place> {
        let rect = |[x, y, w, h]: [f32; 4]| Rect::from_xywh(x, y, w, h);
        let turn = info.turn;
        let float = |(w, h): (u32, u32)| (w as f32, h as f32);
        let (upright, natural) = (float(info.size), float(info.natural));
        let ([x, y, w, h], onto) = fit(align, natural, frame);
        let (across, down) = (upright.0 / natural.0, upright.1 / natural.1);
        let from = [x * across, y * down, w * across, h * down];
        let (from, size) = (turn.stored(from, upright), turn.size(info.size));
        let (whole, onto) = (rect(from)?, rect(onto)?);
        let (ctm, frame) = if turn == Turn::default() {
            (ctm, onto)
        } else {
            let drawn = (onto.width(), onto.height());
            let (w, h) = turn.size(drawn);
            let turned = ctm.pre_translate(onto.left(), onto.top());
            let turned = turned.pre_concat(turn.upright(drawn));
            (turned, rect([0.0, 0.0, w, h])?)
        };
        let part = Part {
            left: whole.left().floor() as u32,
            top: whole.top().floor() as u32,
            right: (whole.right().ceil() as u32).min(size.0),
            bottom: (whole.bottom().ceil() as u32).min(size.1),
        };
        let (w, h) = part.size();
        if w == 0 || h == 0 {
            return None;
        }
        let placed = |(across, down): (f32, f32)| {
            let held = rect([
                (from[0] - part.left as f32) * across,
                (from[1] - part.top as f32) * down,
                from[2] * across,
                from[3] * down,
            ])?;
            let to = ctm.pre_concat(from_to(held, frame));
            Some((to, to.invert()?))
        };
        let (to, back) = placed((1.0, 1.0))?;
        if tiled {
            let shrink = back.sx.hypot(back.ky) * back.kx.hypot(back.sy);
            let level = (shrink.sqrt().log2() - 0.5).max(0.0);
            let kept = (w, h) == size && level as u32 <= w.max(h).ilog2();
            let level = if kept { level } else { 0.0 };
            return Some(Place {
                part,
                detail: Detail::Halves(level as u32),
                onto,
                to,
                back,
                share: level.fract(),
            });
        }
        let shown = |texels: u32, x: f32, y: f32| (texels as f32 * x.hypot(y)).round() as u32;
        let target = (shown(w, to.sx, to.ky), shown(h, to.kx, to.sy));
        let level = mip_size((w, h), target);
        let (to, back) = placed((level.0 as f32 / w as f32, level.1 as f32 / h as f32))?;
        let to = settled(to);
        Some(Place {
            part,
            detail: Detail::Level(level),
            onto,
            to,
            back,
            share: 0.0,
        })
    }

    pub fn picture(&self, level: Bitmap, pixels: Option<Pixels>) -> Box<dyn Source> {
        if matches!(self.detail, Detail::Halves(_)) {
            let (w, h) = self.part.size();
            let shrinks = self.share > 0.0 && level.width.max(level.height) > 1;
            return Box::new(Blended {
                coarse: shrinks.then(|| half(&level)),
                fine: level,
                share: self.share,
                size: (w as f32, h as f32),
                back: self.back,
            });
        }
        let to = self.to;
        let taps = match pixels {
            Some((columns, rows)) if to.kx == 0.0 && to.ky == 0.0 => Taps::Upright {
                left: columns.start,
                top: rows.start,
                across: Axis::new(to.tx, to.sx, level.width, level.width).across(columns),
                down: Axis::new(to.ty, to.sy, level.height, level.height).down(rows),
            },
            _ => Taps::Turned(self.back),
        };
        Box::new(Picture { level, taps })
    }
}

enum Taps {
    Upright {
        left: u32,
        top: u32,
        across: Vec<Tap>,
        down: Vec<Tap>,
    },
    Turned(Transform),
}

struct Picture {
    level: Bitmap,
    taps: Taps,
}

impl Picture {
    fn texel(&self, x: f32, y: f32) -> [u8; 4] {
        let level = &self.level;
        match &self.taps {
            Taps::Upright {
                left,
                top,
                across,
                down,
            } => {
                let column = across[(x as u32 - left) as usize];
                mix(level, column, down[(y as u32 - top) as usize])
            }
            Taps::Turned(back) => {
                let at = mapped(back, x, y);
                let column = smooth(at.x, level.width);
                mix_smooth(level, column, smooth(at.y, level.height))
            }
        }
    }
}

impl Source for Picture {
    fn at(&self, x: f32, y: f32) -> [f32; 4] {
        self.texel(x, y).map(f32::from)
    }

    fn over(&self, dst: &mut [u8; 4], x: f32, y: f32, c: u32) {
        over_texel(dst, self.texel(x, y), c);
    }
}

struct Blended {
    fine: Bitmap,
    coarse: Option<Bitmap>,
    share: f32,
    size: (f32, f32),
    back: Transform,
}

impl Source for Blended {
    fn at(&self, x: f32, y: f32) -> [f32; 4] {
        let at = mapped(&self.back, x, y);
        let sampled = |level: &Bitmap| {
            let (w, h) = (level.width, level.height);
            let column = (
                |v: f32| (v as u32).min(w - 1),
                at.x * (w as f32 / self.size.0),
            );
            let row = (
                |v: f32| (v as u32).min(h - 1),
                at.y * (h as f32 / self.size.1),
            );
            bilinear(|x, y| level.texel(x, y), column, row)
        };
        let fine = sampled(&self.fine);
        let Some(coarse) = &self.coarse else {
            return fine;
        };
        let coarse = sampled(coarse);
        [0, 1, 2, 3].map(|k| fine[k] + (coarse[k] - fine[k]) * self.share)
    }
}

fn mapped(back: &Transform, x: f32, y: f32) -> Point {
    let mut at = Point::from_xy(x, y);
    back.map_point(&mut at);
    at
}
