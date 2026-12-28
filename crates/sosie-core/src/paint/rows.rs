use super::images::{Bitmap, ImageError, Part};
use super::sampler::{Tap, Upright};

const CHANNELS: usize = 4;

pub(super) trait Rows {
    fn size(&self) -> (u32, u32);
    fn next(&mut self, out: &mut [u8]) -> Result<(), ImageError>;
}

pub(super) struct Whole<'a> {
    rows: std::slice::ChunksExact<'a, u8>,
    size: (u32, u32),
}

impl<'a> Whole<'a> {
    pub fn new(bitmap: &'a Bitmap) -> Whole<'a> {
        Whole {
            rows: bitmap
                .premultiplied
                .chunks_exact((bitmap.width as usize * CHANNELS).max(1)),
            size: (bitmap.width, bitmap.height),
        }
    }
}

impl Rows for Whole<'_> {
    fn size(&self) -> (u32, u32) {
        self.size
    }

    fn next(&mut self, out: &mut [u8]) -> Result<(), ImageError> {
        if let Some(row) = self.rows.next() {
            out.copy_from_slice(row);
        }
        Ok(())
    }
}

pub(super) struct Cut<R> {
    from: R,
    part: Part,
    row: Vec<u8>,
    above: u32,
}

impl<R: Rows> Cut<R> {
    pub fn new(from: R, part: Part) -> Cut<R> {
        Cut {
            row: vec![0; from.size().0 as usize * CHANNELS],
            from,
            above: part.top,
            part,
        }
    }
}

impl<R: Rows> Rows for Cut<R> {
    fn size(&self) -> (u32, u32) {
        self.part.size()
    }

    fn next(&mut self, out: &mut [u8]) -> Result<(), ImageError> {
        for _ in 0..=std::mem::take(&mut self.above) {
            self.from.next(&mut self.row)?;
        }
        out.copy_from_slice(&self.row[self.part.left as usize * CHANNELS..][..out.len()]);
        Ok(())
    }
}

fn weights(texels: u32) -> &'static [u32] {
    match texels {
        1 => &[1],
        _ if texels.is_multiple_of(2) => &[1, 1],
        _ => &[1, 2, 1],
    }
}

pub(super) struct Halved<R> {
    from: R,
    row: Vec<u8>,
    sums: Vec<u32>,
    started: bool,
}

impl<R: Rows> Halved<R> {
    pub fn new(from: R) -> Halved<R> {
        let (width, _) = from.size();
        let row = vec![0; width as usize * CHANNELS];
        let sums = vec![0; (width as usize / 2).max(1) * CHANNELS];
        Halved {
            from,
            row,
            sums,
            started: false,
        }
    }

    fn add(&mut self, across: &[u32], weight: u32) {
        let texels = self.row.as_chunks::<CHANNELS>().0;
        let sums = self.sums.as_chunks_mut::<CHANNELS>().0;
        for (x, sum) in sums.iter_mut().enumerate() {
            for (texel, w) in texels[2 * x..].iter().zip(across) {
                for (s, &c) in sum.iter_mut().zip(texel) {
                    *s += u32::from(c) * w * weight;
                }
            }
        }
    }
}

impl<R: Rows> Rows for Halved<R> {
    fn size(&self) -> (u32, u32) {
        let (width, height) = self.from.size();
        ((width / 2).max(1), (height / 2).max(1))
    }

    fn next(&mut self, out: &mut [u8]) -> Result<(), ImageError> {
        let (width, height) = self.from.size();
        let (across, down) = (weights(width), weights(height));
        self.sums.fill(0);
        for (k, &weight) in down.iter().enumerate() {
            let shared = k == 0 && down.len() == 3 && self.started;
            if !shared {
                self.from.next(&mut self.row)?;
            }
            self.add(across, weight);
        }
        self.started = true;
        let total = across.iter().sum::<u32>() * down.iter().sum::<u32>();
        for (o, sum) in out.iter_mut().zip(&self.sums) {
            *o = (sum / total) as u8;
        }
        Ok(())
    }
}

pub(super) struct Scaled<R, B> {
    from: R,
    blend: B,
    across: Vec<Tap>,
    down: std::vec::IntoIter<Tap>,
    size: (u32, u32),
    near: Vec<u8>,
    far: Vec<u8>,
    read: u32,
}

impl<R: Rows, B> Scaled<R, B> {
    pub fn new(from: R, (across, down): (Vec<Tap>, Vec<Tap>), blend: B) -> Scaled<R, B> {
        let row = vec![0; from.size().0 as usize * CHANNELS];
        Scaled {
            from,
            blend,
            size: (across.len() as u32, down.len() as u32),
            across,
            down: down.into_iter(),
            near: row.clone(),
            far: row,
            read: 0,
        }
    }
}

impl<R, B> Rows for Scaled<R, B>
where
    R: Rows,
    B: Fn([[u8; CHANNELS]; 4], Tap, Tap) -> [u8; CHANNELS],
{
    fn size(&self) -> (u32, u32) {
        self.size
    }

    fn next(&mut self, out: &mut [u8]) -> Result<(), ImageError> {
        let Some(tap) = self.down.next() else {
            return Ok(());
        };
        while self.read <= tap.far {
            std::mem::swap(&mut self.near, &mut self.far);
            self.from.next(&mut self.far)?;
            self.read += 1;
        }
        let above = if tap.near == tap.far {
            &self.far
        } else {
            &self.near
        };
        let (above, below) = (above.as_chunks().0, self.far.as_chunks().0);
        let out = out.as_chunks_mut::<CHANNELS>().0;
        for (o, &x) in out.iter_mut().zip(&self.across) {
            let (left, right) = (x.near as usize, x.far as usize);
            let four = [above[left], above[right], below[left], below[right]];
            *o = (self.blend)(four, x, tap);
        }
        Ok(())
    }
}

pub(super) struct Turned<'a> {
    picture: Upright<'a>,
    row: usize,
}

impl<'a> Turned<'a> {
    pub fn new(picture: Upright<'a>) -> Turned<'a> {
        Turned { picture, row: 0 }
    }
}

impl Rows for Turned<'_> {
    fn size(&self) -> (u32, u32) {
        let Upright { across, down, .. } = &self.picture;
        (across.len() as u32, down.len() as u32)
    }

    fn next(&mut self, out: &mut [u8]) -> Result<(), ImageError> {
        let Upright { across, down, .. } = &self.picture;
        let out = out.as_chunks_mut::<CHANNELS>().0;
        for (o, &x) in out.iter_mut().zip(across) {
            *o = self.picture.texel(x, down[self.row]);
        }
        self.row += 1;
        Ok(())
    }
}

impl<R: Rows + ?Sized> Rows for Box<R> {
    fn size(&self) -> (u32, u32) {
        (**self).size()
    }

    fn next(&mut self, out: &mut [u8]) -> Result<(), ImageError> {
        (**self).next(out)
    }
}

pub(super) fn collect(mut rows: impl Rows) -> Result<Bitmap, ImageError> {
    let (width, height) = rows.size();
    let row = width as usize * CHANNELS;
    let mut premultiplied = vec![0; row * height as usize];
    for out in premultiplied.chunks_exact_mut(row.max(1)) {
        rows.next(out)?;
    }
    Ok(Bitmap {
        width,
        height,
        premultiplied,
        ..Bitmap::default()
    })
}

pub(super) fn packed(mut rows: impl Rows) -> Result<Bitmap, ImageError> {
    let (width, height) = rows.size();
    let area = width as usize * height as usize;
    let mut premultiplied = Vec::with_capacity(area * 3);
    let mut opaque = true;
    let mut row = vec![0; width as usize * CHANNELS];
    for _ in 0..height {
        rows.next(&mut row)?;
        let texels = row.as_chunks::<CHANNELS>().0;
        if opaque && texels.iter().any(|t| t[3] != 255) {
            opaque = false;
            let known = premultiplied.as_chunks::<3>().0;
            let mut whole = Vec::with_capacity(area * CHANNELS);
            whole.extend(known.iter().flat_map(|&[r, g, b]| [r, g, b, 255]));
            premultiplied = whole;
        }
        if opaque {
            premultiplied.extend(texels.iter().flat_map(|&[r, g, b, _]| [r, g, b]));
        } else {
            premultiplied.extend_from_slice(&row);
        }
    }
    Ok(Bitmap {
        width,
        height,
        premultiplied,
        ..Bitmap::default()
    })
}
