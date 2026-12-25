use super::images::Bitmap;

#[derive(Clone, Copy)]
pub(super) struct Tap {
    pub pixel: u32,
    pub near: u32,
    pub far: u32,
    sixteenths: u32,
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

    fn pixels(&self, count: u32) -> impl Iterator<Item = u32> + '_ {
        (0..count).filter(|&i| (self.from..self.to).contains(&(i as f32 + 0.5)))
    }

    fn at(&self, pixel: u32, unit: f64) -> i64 {
        let texel = self.each * (pixel as f32 + 0.5) - self.from * self.each;
        (f64::from(texel) * unit).floor() as i64
    }

    fn tap(&self, pixel: u32, at: i64) -> Tap {
        let at = at - (1 << 15);
        let texel = |i: i64| i.clamp(0, i64::from(self.texels) - 1) as u32;
        Tap {
            pixel,
            near: texel(at >> 16),
            far: texel((at >> 16) + 1),
            sixteenths: ((at >> 12) & 15) as u32,
        }
    }

    pub fn across(&self, count: u32) -> Vec<Tap> {
        const UNIT: f64 = (1u64 << 32) as f64;
        let step = (f64::from(self.each) * UNIT).floor() as i64;
        let mut pixels = self.pixels(count).peekable();
        let first = pixels.peek().map_or(0, |&p| self.at(p, UNIT));
        pixels
            .zip(0..)
            .map(|(p, k)| self.tap(p, (first + k * step) >> 16))
            .collect()
    }

    pub fn down(&self, count: u32) -> Vec<Tap> {
        const UNIT: f64 = (1u64 << 16) as f64;
        self.pixels(count)
            .map(|p| self.tap(p, self.at(p, UNIT)))
            .collect()
    }
}

pub(super) fn taps(texels: (u32, u32), (width, height): (u32, u32)) -> (Vec<Tap>, Vec<Tap>) {
    let axis = |size: u32, texels: u32| {
        let scale = size as f32 / texels as f32;
        Axis::new(0.0, scale, texels, texels)
    };
    (
        axis(width, texels.0).across(width),
        axis(height, texels.1).down(height),
    )
}

pub(super) fn mix(bitmap: &Bitmap, x: Tap, y: Tap) -> [u8; 4] {
    if x.sixteenths == 0 && y.sixteenths == 0 {
        return bitmap.texel(x.near, y.near);
    }
    let four = [
        (x.near, y.near),
        (x.far, y.near),
        (x.near, y.far),
        (x.far, y.far),
    ];
    blend(four.map(|(x, y)| bitmap.texel(x, y)), x, y)
}

pub(super) fn mix_rows(near: &[[u8; 4]], far: &[[u8; 4]], x: Tap, y: Tap) -> [u8; 4] {
    let (left, right) = (x.near as usize, x.far as usize);
    blend([near[left], near[right], far[left], far[right]], x, y)
}

fn blend(four: [[u8; 4]; 4], x: Tap, y: Tap) -> [u8; 4] {
    let (right, below) = (x.sixteenths, y.sixteenths);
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
