use super::images::Bitmap;
use std::ops::Range;

const SPAN: u32 = 127;

#[derive(Clone, Copy)]
pub(super) struct Tap {
    pub pixel: u32,
    pub near: u32,
    pub far: u32,
    weight: u32,
}

fn tap(pixel: u32, at: i64, texels: u32, bits: u32) -> Tap {
    let at = at - (1 << 15);
    let texel = |i: i64| i.clamp(0, i64::from(texels) - 1) as u32;
    Tap {
        pixel,
        near: texel(at >> 16),
        far: texel((at >> 16) + 1),
        weight: ((at & 0xffff) >> (16 - bits)) as u32,
    }
}

pub(super) fn smooth(at: f32, texels: u32) -> Tap {
    tap(0, (at * 65536.0 + 0.5).floor() as i64, texels, 16)
}

pub(super) struct Axis {
    from: f32,
    to: f32,
    each: f32,
    texels: u32,
}

impl Axis {
    pub fn new(from: f32, scale: f32, size: u32, texels: u32) -> Axis {
        Axis {
            from,
            to: from + size as f32 * scale,
            each: 1.0 / (scale * (size as f32 / texels as f32)),
            texels,
        }
    }

    pub fn inside(&self, count: u32) -> Range<u32> {
        let ends = self.from.min(self.to)..self.from.max(self.to);
        let held = |&i: &u32| ends.contains(&(i as f32 + 0.5));
        let first = (0..count).find(held).unwrap_or(count);
        first..(first..count).find(|i| !held(i)).unwrap_or(count)
    }

    fn at(&self, pixel: u32, unit: f64) -> i64 {
        let texel = self.each * (pixel as f32 + 0.5) - self.from * self.each;
        (f64::from(texel) * unit).floor() as i64
    }

    pub fn across(&self, pixels: Range<u32>) -> Vec<Tap> {
        const UNIT: f64 = (1u64 << 32) as f64;
        let step = (f64::from(self.each) * UNIT) as i64;
        let start = pixels.start;
        pixels
            .map(|p| {
                let k = (p - start) % SPAN;
                let first = self.at(p - k, UNIT);
                tap(p, (first + i64::from(k) * step) >> 16, self.texels, 4)
            })
            .collect()
    }

    fn smooth(&self, pixels: Range<u32>) -> Vec<Tap> {
        let at = |pixel: u32| self.each * (pixel as f32 + 0.5) - self.from * self.each;
        pixels
            .map(|pixel| Tap {
                pixel,
                ..smooth(at(pixel), self.texels)
            })
            .collect()
    }

    pub fn down(&self, pixels: Range<u32>) -> Vec<Tap> {
        const UNIT: f64 = (1u64 << 16) as f64;
        pixels
            .map(|p| tap(p, self.at(p, UNIT), self.texels, 4))
            .collect()
    }
}

pub(super) struct Upright<'a> {
    bitmap: &'a Bitmap,
    pub across: Vec<Tap>,
    pub down: Vec<Tap>,
}

impl Upright<'_> {
    pub fn new(
        bitmap: &Bitmap,
        [x, y, w, h]: [f32; 4],
        (columns, rows): (u32, u32),
    ) -> Upright<'_> {
        let turn = bitmap.turn;
        let (wide, high) = bitmap.upright_size();
        let whole = turn.size(bitmap.whole());
        let axis = |from: f32, length: f32, (whole, texels): (u32, u32), back: bool| {
            let scale = length / share(whole, texels);
            if back {
                Axis::new(from + length, -scale, texels, texels)
            } else {
                Axis::new(from, scale, texels, texels)
            }
        };
        let across = axis(x, w, (whole.0, wide), turn.from_right);
        let down = axis(y, h, (whole.1, high), turn.from_bottom);
        let (columns, rows) = (across.inside(columns), down.inside(rows));
        let (across, down) = if turn.swaps {
            (across.smooth(columns), down.smooth(rows))
        } else {
            (across.across(columns), down.down(rows))
        };
        Upright {
            bitmap,
            across,
            down,
        }
    }

    pub fn texel(&self, across: Tap, down: Tap) -> [u8; 4] {
        if self.bitmap.turn.swaps {
            mix_smooth(self.bitmap, down, across)
        } else {
            mix(self.bitmap, across, down)
        }
    }
}

fn share(whole: u32, level: u32) -> f32 {
    whole as f32 * (level as f32 / whole as f32)
}

pub(super) fn taps(
    whole: (u32, u32),
    level: (u32, u32),
    (width, height): (u32, u32),
) -> (Vec<Tap>, Vec<Tap>) {
    let axis = |size: u32, whole: u32, texels: u32| {
        let scale = size as f32 / share(whole, texels);
        Axis::new(0.0, scale, texels, texels)
    };
    (
        axis(width, whole.0, level.0).across(0..width),
        axis(height, whole.1, level.1).down(0..height),
    )
}

pub(super) fn level_taps(texels: (u32, u32), size: (u32, u32)) -> (Vec<Tap>, Vec<Tap>) {
    let axis = |size: u32, texels: u32| {
        let at = |pixel: u32| {
            let halves = (2 * i64::from(pixel) + 1) * i64::from(texels);
            ((halves << 16) + i64::from(size)) / (2 * i64::from(size))
        };
        (0..size).map(|p| tap(p, at(p), texels, 16)).collect()
    };
    (axis(size.0, texels.0), axis(size.1, texels.1))
}

fn around(bitmap: &Bitmap, x: Tap, y: Tap) -> [[u8; 4]; 4] {
    let four = [
        (x.near, y.near),
        (x.far, y.near),
        (x.near, y.far),
        (x.far, y.far),
    ];
    four.map(|(x, y)| bitmap.texel(x, y))
}

pub(super) fn mix(bitmap: &Bitmap, x: Tap, y: Tap) -> [u8; 4] {
    if x.weight == 0 && y.weight == 0 {
        return bitmap.texel(x.near, y.near);
    }
    blend(around(bitmap, x, y), x, y)
}

pub(super) fn mix_smooth(bitmap: &Bitmap, x: Tap, y: Tap) -> [u8; 4] {
    blend_level(around(bitmap, x, y), x, y)
}

pub(super) fn blend(four: [[u8; 4]; 4], x: Tap, y: Tap) -> [u8; 4] {
    let (right, below) = (x.weight, y.weight);
    let (left, above) = (16 - right, 16 - below);
    let weights = [left * above, right * above, left * below, right * below];
    std::array::from_fn(|k| {
        let sum: u32 = four
            .iter()
            .zip(weights)
            .map(|(t, w)| u32::from(t[k]) * w)
            .sum();
        (sum >> 8) as u8
    })
}

pub(super) fn blend_level([a, b, c, d]: [[u8; 4]; 4], x: Tap, y: Tap) -> [u8; 4] {
    let part = |tap: Tap, of: i32| ((tap.weight as i32 - (1 << 15)) * of + (1 << 14)) >> 15;
    let across = |left: u8, right: u8| {
        let (left, right) = (i32::from(left), i32::from(right));
        (part(x, (right - left) << 7) + ((right + left) << 7) + 1) >> 1
    };
    std::array::from_fn(|k| {
        let (above, below) = (across(a[k], b[k]), across(c[k], d[k]));
        ((part(y, below - above) + below + above + 128) >> 8) as u8
    })
}
