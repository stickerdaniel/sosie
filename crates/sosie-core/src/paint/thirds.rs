pub(super) struct Thirds {
    pub jpeg: Vec<u8>,
    pub size: (u32, u32),
    pub coded: (u32, u32),
}

impl Thirds {
    pub fn of(jpeg: &[u8]) -> Option<Thirds> {
        let (mut at, mut frame) = (2, None);
        loop {
            let &[0xff, kind, l0, l1, first, ..] = jpeg.get(at..)? else {
                return None;
            };
            match kind {
                0xc0 | 0xc1 if frame.is_none() => frame = Some(at + 4),
                0xc0..=0xc3 | 0xc5..=0xc7 | 0xc9..=0xcb | 0xcd..=0xcf => return None,
                0x00..=0x01 | 0xd0..=0xd9 | 0xff => return None,
                0xda if first == 3 => break,
                0xda => return None,
                _ => {}
            }
            at += 2 + usize::from(u16::from_be_bytes([l0, l1]));
        }
        let mut jpeg = jpeg.to_vec();
        let &mut [_, ref mut h0, ref mut h1, ref mut w0, ref mut w1, 3, _, ref mut luma @ 0x31, _, _, 0x11, _, _, 0x11, _] =
            jpeg.get_mut(frame?..)?.first_chunk_mut::<15>()?
        else {
            return None;
        };
        let (width, height) = (
            u16::from_be_bytes([*w0, *w1]),
            u16::from_be_bytes([*h0, *h1]),
        );
        let coded = (width.div_ceil(24) * 8, height.div_ceil(8).checked_mul(24)?);
        [*w0, *w1] = coded.0.to_be_bytes();
        [*h0, *h1] = coded.1.to_be_bytes();
        *luma = 0x13;
        Some(Thirds {
            jpeg,
            size: (width.into(), height.into()),
            coded: (coded.0.into(), coded.1.into()),
        })
    }

    pub fn turned((width, height): (u32, u32)) -> Option<(u32, u32)> {
        width.is_multiple_of(3).then_some((width / 3, height * 3))
    }

    pub fn sorted(
        &self,
        turned: &[u8],
        (width, height): (u32, u32),
        block: u32,
    ) -> Option<Vec<u8>> {
        let [stride, rows] = [self.coded.0, self.coded.1].map(|side| (side / 8 * block) as usize);
        let [width, height, block] = [width, height, block].map(|side| side as usize);
        let turned = turned.as_chunks::<3>().0;
        if turned.len() != stride * rows || height * 3 > rows || width > stride * 3 {
            return None;
        }
        let line = |row: usize| &turned[row * stride..][..stride];
        let mut sorted = vec![255; width * height * 4];
        for (y, row) in sorted.chunks_exact_mut(width * 4).enumerate() {
            let thirds = [0, 1, 2].map(|third| line((y / block * 3 + third) * block + y % block));
            let colors = line(y * 3);
            for (at, pixels) in row.chunks_mut(block * 4).enumerate() {
                let lights = &thirds[at % 3][at / 3 * block..];
                let pixels = pixels.as_chunks_mut::<4>().0.iter_mut().zip(lights);
                for (x, (pixel, light)) in pixels.enumerate() {
                    let [_, blue, red] = colors[(at * block + x) / 3];
                    *pixel = [light[0], blue, red, 255];
                }
            }
        }
        Some(sorted)
    }
}

pub(super) fn mix_light(pixels: &mut [u8]) {
    for [light, blue, red, _] in pixels.as_chunks_mut::<4>().0 {
        let [cb, cr] = [*blue, *red].map(|color| i32::from(color) - 128);
        let white = (i32::from(*light) << 16) + (1 << 15);
        let mixed = [91881 * cr, -22554 * cb - 46802 * cr, 116130 * cb];
        let mixed = mixed.map(|color| ((white + color) >> 16).clamp(0, 255) as u8);
        [*light, *blue, *red] = mixed;
    }
}
