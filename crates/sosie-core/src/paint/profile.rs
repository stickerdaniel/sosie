use fdeflate::BoundedDecompressionError;
use std::sync::OnceLock;

const MAX_BYTES: usize = 1 << 20;
const WORK: u64 = 1 << 15;
const LEVELS: i32 = 1 << 14;
const STEPS: i32 = 1 << 10;
const D50: [f32; 3] = [0.9642, 1.0, 0.8249];
const TO_CONES: [[f32; 3]; 3] = [
    [0.895_1, 0.266_4, -0.161_4],
    [-0.750_2, 1.713_5, 0.036_7],
    [0.038_9, -0.068_5, 1.029_6],
];
const FROM_CONES: [[f32; 3]; 3] = [
    [0.986_992_9, -0.147_054_3, 0.159_962_7],
    [0.432_305_3, 0.518_360_3, 0.049_291_2],
    [-0.008_528_7, 0.040_042_8, 0.968_486_7],
];
const FROM_D50: [[f32; 3]; 3] = [
    [3.134_112, -1.617_392_5, -0.490_633_4],
    [-0.978_787_3, 1.916_279_6, 0.033_454_714],
    [0.071_983_04, -0.228_985_85, 1.405_385_1],
];

type Points = [[f32; 2]; 4];
type Curve = [f32; 7];

const D65: [f32; 2] = [0.3127, 0.329];
const SRGB: Points = [D65, [0.64, 0.33], [0.3, 0.6], [0.15, 0.06]];
const SCREEN: Curve = [
    0.947_867_3,
    0.052_132_7,
    0.077_399_38,
    0.040_45,
    0.0,
    0.0,
    2.4,
];
const VIDEO: Curve = [
    0.909_672_4,
    0.090_327_6,
    0.222_222_22,
    0.081_242_86,
    0.0,
    0.0,
    2.222_222,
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

#[derive(Default)]
pub(super) struct Chunks<'b> {
    codes: Option<[u8; 2]>,
    icc: Option<&'b [u8]>,
    srgb: bool,
    gamma: Option<f32>,
    points: Option<Points>,
    palette: bool,
}

impl<'b> Chunks<'b> {
    pub fn read(&mut self, kind: &[u8], data: &'b [u8]) {
        let value = |i: usize| Some(number(data, 4 * i)? as f32 / 100_000.0);
        let point = |i: usize| Some([value(2 * i)?, value(2 * i + 1)?]);
        match (kind, data) {
            (b"PLTE", _) => self.palette = true,
            (b"cICP", &[colors, curve, 0, 1]) if !self.palette => {
                self.codes = self.codes.or(Some([colors, curve]));
            }
            (b"iCCP", _) => self.icc = self.icc.or(Some(data)),
            (b"sRGB", [0..=3, ..]) => self.srgb = true,
            (b"gAMA", _) => self.gamma = self.gamma.or(value(0).filter(|v| *v > 0.0)),
            (b"cHRM", _) => {
                let points = || Some([point(0)?, point(1)?, point(2)?, point(3)?]);
                self.points = self.points.or_else(points);
            }
            _ => {}
        }
    }

    pub fn profile(&self, pixels: Pixels) -> (Profile, u64) {
        let codes = self.codes.and_then(Profile::coded);
        let (icc, work) = match (self.icc, &codes) {
            (Some(chunk), None) => Profile::compressed(chunk, pixels),
            _ => (None, 0),
        };
        let table = self.codes.is_some() || self.gamma.is_some();
        let work = work + if table { WORK } else { 0 };
        let srgb = || self.srgb.then_some(Profile::Srgb);
        let gamma = || Profile::gamma(self.gamma?, self.points);
        let known = codes.or(icc).or_else(srgb).or_else(gamma);
        (known.unwrap_or(Profile::Srgb), work)
    }
}

pub(super) struct ToSrgb {
    linear: [[[i32; 3]; 256]; 3],
    encoded: &'static [u8],
}

impl Profile {
    fn compressed(chunk: &[u8], pixels: Pixels) -> (Option<Profile>, u64) {
        let name = chunk.iter().position(|&b| b == 0);
        let Some(name) = name.filter(|&n| n > 0 && chunk.get(n + 1) == Some(&0)) else {
            return (None, 0);
        };
        let work = MAX_BYTES as u64;
        match fdeflate::decompress_to_vec_bounded(&chunk[name + 2..], MAX_BYTES) {
            Ok(icc) => (read(&icc, pixels), WORK + icc.len() as u64),
            Err(BoundedDecompressionError::OutputTooLarge { .. }) => (Some(Profile::Unread), work),
            Err(BoundedDecompressionError::DecompressionError { .. }) => (None, work),
        }
    }

    fn gamma(value: f32, points: Option<Points>) -> Option<Profile> {
        if points.is_none() && (value * 2.2 - 1.0).abs() < 0.05 {
            return None;
        }
        let columns = primaries(points.unwrap_or(SRGB))?;
        let curve = parametric([1.0, 0.0, 0.0, 0.0, 0.0, 0.0, 1.0 / value]);
        Some(ToSrgb::new([curve; 3], columns).into())
    }

    fn coded([colors, curve]: [u8; 2]) -> Option<Profile> {
        let points = match colors {
            1 => Some(SRGB),
            9 => Some([D65, [0.708, 0.292], [0.17, 0.797], [0.131, 0.046]]),
            12 => Some([D65, [0.68, 0.32], [0.265, 0.69], [0.15, 0.06]]),
            4..=8 | 10 | 11 | 22 => None,
            _ => return None,
        };
        let curve = match curve {
            1 | 6 | 11 | 14 | 15 => Some(VIDEO),
            13 => Some(SCREEN),
            4 | 5 | 7 | 8 | 16..=18 => None,
            _ => return None,
        };
        let Some((columns, curve)) = points.and_then(primaries).zip(curve) else {
            return Some(Profile::Unread);
        };
        Some(ToSrgb::new([parametric(curve); 3], columns).into())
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

impl From<ToSrgb> for Profile {
    fn from(to_srgb: ToSrgb) -> Profile {
        if to_srgb.keeps_every_color() {
            Profile::Srgb
        } else {
            Profile::Other(Box::new(to_srgb))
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
        _ => return Some(Profile::Srgb),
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
    Some(to_srgb.into())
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
    Some(times(FROM_D50, xyz))
}

fn times(rows: [[f32; 3]; 3], v: [f32; 3]) -> [f32; 3] {
    rows.map(|row| row.iter().zip(v).map(|(a, b)| a * b).sum())
}

fn volume([a, b, c]: [[f32; 3]; 3]) -> f32 {
    a[0] * (b[1] * c[2] - b[2] * c[1])
        + a[1] * (b[2] * c[0] - b[0] * c[2])
        + a[2] * (b[0] * c[1] - b[1] * c[0])
}

fn primaries(points: Points) -> Option<[[f32; 3]; 3]> {
    let known = points.iter().flatten().all(|v| (0.0..=1.0).contains(v));
    let [white, r, g, b] = points.map(|[x, y]| [x, y, 1.0 - x - y]);
    let whole = volume([r, g, b]);
    (known && whole != 0.0).then_some(())?;
    let white = white.map(|v| v / white[1]);
    let parts = [[white, g, b], [r, white, b], [r, g, white]].map(|c| volume(c) / whole);
    let (from, to) = (times(TO_CONES, white), times(TO_CONES, D50));
    let shown = |color: [f32; 3], part: f32| {
        let mut cones = times(TO_CONES, color.map(|v| v * part));
        for (cone, (from, to)) in cones.iter_mut().zip(from.into_iter().zip(to)) {
            *cone *= to / from;
        }
        times(FROM_D50, times(FROM_CONES, cones))
    };
    Some([shown(r, parts[0]), shown(g, parts[1]), shown(b, parts[2])])
}

fn parametric([a, b, c, d, e, f, g]: Curve) -> [f32; 256] {
    std::array::from_fn(|i| {
        let x = i as f32 / 255.0;
        if x >= d {
            libm::powf(a * x + b, g) + e
        } else {
            c * x + f
        }
    })
}

fn curve(tag: &[u8]) -> Option<[f32; 256]> {
    let at: fn(usize) -> f32 = |i| i as f32 / 255.0;
    if tag.starts_with(b"para") {
        return Some(parametric(parameters(tag)?));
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

fn parameters(tag: &[u8]) -> Option<Curve> {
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
