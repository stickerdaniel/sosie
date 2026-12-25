use fdeflate::BoundedDecompressionError;
use std::sync::OnceLock;

const MAX_BYTES: usize = 1 << 20;
const WORK: u64 = 1 << 15;
const LEVELS: i32 = 1 << 14;
const STEPS: i32 = 1 << 10;
const D50: [f32; 3] = [0.9642, 1.0, 0.8249];
const FROM_D50: [[f32; 3]; 3] = [
    [3.134_112, -1.617_392_5, -0.490_633_4],
    [-0.978_787_3, 1.916_279_6, 0.033_454_714],
    [0.071_983_04, -0.228_985_85, 1.405_385_1],
];

#[derive(Clone, Copy, PartialEq)]
pub(super) enum Pixels {
    Gray,
    Rgb,
    Cmyk,
}

pub(super) enum Profile {
    Srgb,
    Other(Box<ToSrgb>),
    Unread,
}

pub(super) struct ToSrgb {
    linear: [[[i32; 3]; 256]; 3],
    encoded: &'static [u8],
}

impl Profile {
    pub fn compressed(chunk: &[u8], pixels: Pixels) -> (Profile, u64) {
        let name = chunk.iter().position(|&b| b == 0);
        let Some(name) = name.filter(|&n| n > 0 && chunk.get(n + 1) == Some(&0)) else {
            return (Profile::Srgb, 0);
        };
        let work = MAX_BYTES as u64;
        match fdeflate::decompress_to_vec_bounded(&chunk[name + 2..], MAX_BYTES) {
            Ok(icc) => Profile::new(&icc, pixels),
            Err(BoundedDecompressionError::OutputTooLarge { .. }) => (Profile::Unread, work),
            Err(BoundedDecompressionError::DecompressionError { .. }) => (Profile::Srgb, work),
        }
    }

    pub fn new(icc: &[u8], pixels: Pixels) -> (Profile, u64) {
        let work = WORK + icc.len() as u64;
        if icc.len() > MAX_BYTES {
            return (Profile::Unread, work);
        }
        (read(icc, pixels).unwrap_or(Profile::Srgb), work)
    }

    pub fn is_unread(&self) -> bool {
        matches!(self, Profile::Unread)
    }

    pub fn convert(&self, rgba: &mut [u8]) {
        let Profile::Other(to_srgb) = self else {
            return;
        };
        let mut last = ([0; 3], to_srgb.pixel([0; 3]));
        for [r, g, b, _] in rgba.as_chunks_mut::<4>().0 {
            let color = [*r, *g, *b];
            if color != last.0 {
                last = (color, to_srgb.pixel(color));
            }
            [*r, *g, *b] = last.1;
        }
    }
}

impl ToSrgb {
    fn new(curves: [[f32; 256]; 3], columns: [[f32; 3]; 3]) -> ToSrgb {
        let limit = (i32::MAX / 4) as f32;
        let one = (LEVELS * STEPS) as f32;
        let mut linear = [[[0; 3]; 256]; 3];
        for ((out, curve), column) in linear.iter_mut().zip(curves).zip(columns) {
            for (out, x) in out.iter_mut().zip(curve) {
                *out = column.map(|c| (c * x * one).clamp(-limit, limit) as i32);
            }
        }
        ToSrgb {
            linear,
            encoded: encoded(),
        }
    }

    fn pixel(&self, [r, g, b]: [u8; 3]) -> [u8; 3] {
        let [reds, greens, blues] = &self.linear;
        let (r, g, b) = (
            reds[usize::from(r)],
            greens[usize::from(g)],
            blues[usize::from(b)],
        );
        std::array::from_fn(|k| {
            let level = (r[k] + g[k] + b[k] + STEPS / 2) / STEPS;
            self.encoded[level.clamp(0, LEVELS) as usize]
        })
    }

    fn keeps_every_color(&self) -> bool {
        let same = |color: [u8; 3]| {
            let shown = self.pixel(color);
            shown.iter().zip(color).all(|(a, b)| a.abs_diff(b) <= 1)
        };
        let part = |i: u32| (i % 6 * 51) as u8;
        (0..=255).all(|v| same([v; 3]))
            && (0..216).all(|i| same([part(i), part(i / 6), part(i / 36)]))
    }
}

fn encoded() -> &'static [u8] {
    static ENCODED: OnceLock<Vec<u8>> = OnceLock::new();
    ENCODED.get_or_init(|| {
        let level = |i| {
            let x = i as f32 / LEVELS as f32;
            let y = if x <= 0.003_130_8 {
                12.92 * x
            } else {
                1.055 * libm::powf(x, 1.0 / 2.4) - 0.055
            };
            (y * 255.0).round() as u8
        };
        (0..=LEVELS).map(level).collect()
    })
}

fn read(icc: &[u8], pixels: Pixels) -> Option<Profile> {
    let icc = icc.get(..number(icc, 0)? as usize)?;
    let count = number(icc, 128)? as usize;
    let table = icc.get(132..)?.get(..count.checked_mul(12)?)?;
    let entries = table.as_chunks::<12>().0;
    let body = |entry: &[u8; 12]| {
        let (from, len) = (number(entry, 4)? as usize, number(entry, 8)? as usize);
        icc.get(from..from.checked_add(len)?).filter(|_| len >= 4)
    };
    let d50 = (0..3).all(|k| fixed(icc, 68 + 4 * k).is_some_and(|v| (v - D50[k]).abs() <= 0.01));
    let connects = matches!(&icc[20..24], b"XYZ " | b"Lab ");
    let known = icc[8] <= 4 && &icc[36..40] == b"acsp";
    if !(known && connects && d50 && entries.iter().all(|e| body(e).is_some())) {
        return None;
    }
    let tag = |name: &[u8; 4]| entries.iter().find(|e| e[..4] == *name).and_then(body);
    let shades = match (&icc[16..20], pixels) {
        (b"GRAY", Pixels::Gray) => true,
        (b"RGB ", Pixels::Gray | Pixels::Rgb) => false,
        (b"CMYK", Pixels::Cmyk) => return Some(Profile::Unread),
        _ => return None,
    };
    let bright = |cicp: &[u8]| matches!(cicp.get(9), Some(16 | 18));
    if tag(b"A2B0").or(tag(b"A2B1")).is_some() || tag(b"cicp").is_some_and(bright) {
        return Some(Profile::Unread);
    }
    let to_srgb = if shades {
        (&icc[20..24] == b"XYZ ").then_some(())?;
        let curve = curve(tag(b"kTRC")?)?;
        ToSrgb::new([curve; 3], [[1.0; 3], [0.0; 3], [0.0; 3]])
    } else {
        ToSrgb::new(
            [
                curve(tag(b"rTRC")?)?,
                curve(tag(b"gTRC")?)?,
                curve(tag(b"bTRC")?)?,
            ],
            [
                primary(tag(b"rXYZ")?)?,
                primary(tag(b"gXYZ")?)?,
                primary(tag(b"bXYZ")?)?,
            ],
        )
    };
    Some(if to_srgb.keeps_every_color() {
        Profile::Srgb
    } else {
        Profile::Other(Box::new(to_srgb))
    })
}

fn number(b: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_be_bytes(*b.get(at..)?.first_chunk()?))
}

fn fixed(b: &[u8], at: usize) -> Option<f32> {
    Some(number(b, at)? as i32 as f32 / 65_536.0)
}

fn primary(tag: &[u8]) -> Option<[f32; 3]> {
    tag.starts_with(b"XYZ ").then_some(())?;
    let xyz = [fixed(tag, 8)?, fixed(tag, 12)?, fixed(tag, 16)?];
    Some(FROM_D50.map(|row| row.iter().zip(xyz).map(|(a, b)| a * b).sum()))
}

fn curve(tag: &[u8]) -> Option<[f32; 256]> {
    let at: fn(usize) -> f32 = |i| i as f32 / 255.0;
    if tag.starts_with(b"para") {
        let [a, b, c, d, e, f, g] = parameters(tag)?;
        return Some(std::array::from_fn(|i| {
            if at(i) >= d {
                libm::powf(a * at(i) + b, g) + e
            } else {
                c * at(i) + f
            }
        }));
    }
    tag.starts_with(b"curv").then_some(())?;
    let count = number(tag, 8)? as usize;
    let points = tag.get(12..)?.get(..count.checked_mul(2)?)?;
    let points = points.as_chunks::<2>().0;
    let point = |i: usize| f32::from(u16::from_be_bytes(points[i]));
    Some(match count {
        0 => std::array::from_fn(at),
        1 => std::array::from_fn(|i| libm::powf(at(i), point(0) / 256.0)),
        _ => std::array::from_fn(|i| {
            let x = at(i) * (count - 1) as f32;
            let low = x as usize;
            let (a, b) = (point(low), point((low + 1).min(count - 1)));
            (a + (b - a) * (x - low as f32)) / 65_535.0
        }),
    })
}

fn parameters(tag: &[u8]) -> Option<[f32; 7]> {
    let v = |i: usize| fixed(tag, 12 + 4 * i);
    let g = v(0)?;
    let [a, b, c, d, e, f] = match tag.get(8..10)? {
        [0, 0] => [1.0, 0.0, 0.0, 0.0, 0.0, 0.0],
        [0, 1] => [v(1)?, v(2)?, 0.0, -v(2)? / v(1)?, 0.0, 0.0],
        [0, 2] => [v(1)?, v(2)?, 0.0, -v(2)? / v(1)?, v(3)?, v(3)?],
        [0, 3] => [v(1)?, v(2)?, v(3)?, v(4)?, 0.0, 0.0],
        [0, 4] => [v(1)?, v(2)?, v(3)?, v(4)?, v(5)?, v(6)?],
        _ => return None,
    };
    let rises = [a, c, d, g, a * d + b]
        .iter()
        .all(|v| *v >= 0.0 && v.is_finite());
    rises.then_some([a, b, c, d, e, f, g])
}
