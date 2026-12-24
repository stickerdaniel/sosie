use super::images::Bitmap;

#[derive(Clone, Copy)]
pub(super) struct Tap {
    pub pixel: u32,
    near: u32,
    far: u32,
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

pub(super) fn mix(bitmap: &Bitmap, x: Tap, y: Tap) -> [u8; 4] {
    let texels = bitmap.premultiplied.as_chunks::<4>().0;
    let texel = |x: u32, y: u32| texels[(y * bitmap.width + x) as usize].map(u32::from);
    let (right, below) = (x.sixteenths, y.sixteenths);
    let (left, above) = (16 - right, 16 - below);
    let four = [
        (texel(x.near, y.near), left * above),
        (texel(x.far, y.near), right * above),
        (texel(x.near, y.far), left * below),
        (texel(x.far, y.far), right * below),
    ];
    std::array::from_fn(|k| (four.iter().map(|(t, w)| t[k] * w).sum::<u32>() >> 8) as u8)
}
