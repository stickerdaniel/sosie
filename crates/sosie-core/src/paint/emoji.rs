use super::glyph::quantize;
use crate::fonts::Face;
use skrifa::bitmap::{BitmapData, BitmapStrikes};
use skrifa::instance::Size;
use skrifa::GlyphId;
use std::collections::HashMap;
use std::sync::{Arc, Mutex, OnceLock};

pub(crate) struct Sprite {
    pub w: u32,
    pub h: u32,
    pub left: i32,
    pub top: i32,
    pub data: Vec<u8>,
}

struct Level {
    w: u32,
    h: u32,
    texels: Vec<[u8; 4]>,
}

struct Strike {
    ppem: f32,
    bearing_x: f32,
    bearing_y: f32,
    w: u32,
    h: u32,
    levels: Mutex<Vec<Arc<Level>>>,
}

const CACHE_BYTES: usize = 64 << 20;

#[derive(Default)]
struct StrikeCache {
    map: HashMap<(u16, u32), Arc<Strike>>,
    bytes: usize,
}

fn strikes() -> &'static Mutex<StrikeCache> {
    static CACHE: OnceLock<Mutex<StrikeCache>> = OnceLock::new();
    CACHE.get_or_init(|| Mutex::new(StrikeCache::default()))
}

fn strike(face: &Face, glyph: u32, size_dev: f32) -> Option<Arc<Strike>> {
    let key = (face.id, glyph);
    if let Some(s) = strikes()
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .map
        .get(&key)
    {
        return Some(s.clone());
    }
    let decoded = Arc::new(decode(face, glyph, size_dev)?);
    let bytes = 2 * decoded.w as usize * decoded.h as usize * 4;
    let mut cache = strikes().lock().unwrap_or_else(|e| e.into_inner());
    if cache.bytes + bytes > CACHE_BYTES {
        cache.map.clear();
        cache.bytes = 0;
    }
    cache.bytes += bytes;
    cache.map.insert(key, decoded.clone());
    Some(decoded)
}

fn decode(face: &Face, glyph: u32, size_dev: f32) -> Option<Strike> {
    let font = face.font_ref();
    let strikes = BitmapStrikes::new(&font);
    let bg = strikes.glyph_for_size(Size::new(size_dev), GlyphId::new(glyph))?;
    let BitmapData::Png(data) = bg.data else {
        return None;
    };
    let mut dec = png::Decoder::new(std::io::Cursor::new(data));
    dec.set_transformations(png::Transformations::EXPAND | png::Transformations::ALPHA);
    let mut rd = dec.read_info().ok()?;
    let mut buf = vec![0; rd.output_buffer_size()?];
    let info = rd.next_frame(&mut buf).ok()?;
    if info.color_type != png::ColorType::Rgba || info.bit_depth != png::BitDepth::Eight {
        return None;
    }
    let texels = buf[..info.buffer_size()]
        .as_chunks::<4>()
        .0
        .iter()
        .map(|&[r, g, b, a]| {
            let [r, g, b] = [r, g, b].map(|c| ((u32::from(c) * u32::from(a) + 127) / 255) as u8);
            [r, g, b, a]
        })
        .collect();
    Some(Strike {
        ppem: bg.ppem_y,
        bearing_x: bg.inner_bearing_x,
        bearing_y: bg.inner_bearing_y,
        w: info.width,
        h: info.height,
        levels: Mutex::new(vec![Arc::new(Level {
            w: info.width,
            h: info.height,
            texels,
        })]),
    })
}

impl Strike {
    fn level(&self, n: usize) -> Arc<Level> {
        let mut levels = self.levels.lock().unwrap_or_else(|e| e.into_inner());
        while levels.len() <= n {
            let prev = Arc::clone(&levels[levels.len() - 1]);
            levels.push(Arc::new(halve(&prev)));
        }
        Arc::clone(&levels[n])
    }
}

fn halve(l: &Level) -> Level {
    let (w, h) = ((l.w / 2).max(1), (l.h / 2).max(1));
    let at = |x: u32, y: u32| l.texels[(y.min(l.h - 1) * l.w + x.min(l.w - 1)) as usize];
    let texels = (0..h)
        .flat_map(|y| (0..w).map(move |x| (2 * x, 2 * y)))
        .map(|(x, y)| {
            let four = [at(x, y), at(x + 1, y), at(x, y + 1), at(x + 1, y + 1)];
            std::array::from_fn(|k| (four.iter().map(|t| u32::from(t[k])).sum::<u32>() / 4) as u8)
        })
        .collect();
    Level { w, h, texels }
}

#[derive(Clone, Copy)]
struct Tap {
    pixel: u32,
    near: u32,
    far: u32,
    sixteenths: u32,
}

struct Axis {
    from: f32,
    to: f32,
    each: f32,
    texels: u32,
}

impl Axis {
    fn new(from: f32, scale: f32, size: u32, texels: u32) -> Axis {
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

    fn across(&self, count: u32) -> Vec<Tap> {
        const UNIT: f64 = (1u64 << 32) as f64;
        let step = (f64::from(self.each) * UNIT).floor() as i64;
        let mut pixels = self.pixels(count).peekable();
        let first = pixels.peek().map_or(0, |&p| self.at(p, UNIT));
        pixels
            .zip(0..)
            .map(|(p, k)| self.tap(p, (first + k * step) >> 16))
            .collect()
    }

    fn down(&self, count: u32) -> Vec<Tap> {
        const UNIT: f64 = (1u64 << 16) as f64;
        self.pixels(count)
            .map(|p| self.tap(p, self.at(p, UNIT)))
            .collect()
    }
}

fn mix(l: &Level, x: Tap, y: Tap) -> [u8; 4] {
    let texel = |x: u32, y: u32| l.texels[(y * l.w + x) as usize].map(u32::from);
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

pub(crate) fn sprite(face: &Face, glyph: u32, size_dev: f32, x: f32, y: f32) -> Option<Sprite> {
    if !size_dev.is_finite() || size_dev <= 0.0 || !x.is_finite() || !y.is_finite() {
        return None;
    }
    let st = strike(face, glyph, size_dev)?;
    let s = size_dev / st.ppem;
    let (x, y) = (quantize(x), y.round());
    let ox = x - x.floor() + st.bearing_x * s;
    let oy = -st.bearing_y * s;
    let (left, top) = (ox.floor(), oy.floor());
    let w = ((ox + st.w as f32 * s).ceil() - left) as u32;
    let h = ((oy + st.h as f32 * s).ceil() - top) as u32;
    if w == 0 || h == 0 || w > 4096 || h > 4096 {
        return None;
    }
    let mut n = 0;
    while n < 16 && s * (2u32 << n) as f32 <= 1.0 {
        n += 1;
    }
    let lvl = st.level(n);
    let across = Axis::new(ox - left, s, st.w, lvl.w).across(w);
    let mut data = vec![0u8; (w * h * 4) as usize];
    for ty in Axis::new(oy - top, s, st.h, lvl.h).down(h) {
        for &tx in &across {
            let o = ((ty.pixel * w + tx.pixel) * 4) as usize;
            data[o..o + 4].copy_from_slice(&mix(&lvl, tx, ty));
        }
    }
    Some(Sprite {
        w,
        h,
        left: (x.floor() + left) as i32,
        top: (y + top) as i32,
        data,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Fonts, Pack};
    use skrifa::MetadataProvider;

    fn with_emoji(check: impl Fn(&Face)) {
        let mut fonts = Fonts::new();
        let bytes = std::fs::read(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../assets/fonts/NotoColorEmoji.ttf"
        ))
        .unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(fonts.register(bytes), Ok(Pack::Emoji));
        let face = (0..10)
            .filter_map(|id| fonts.face(id))
            .find(|f| f.is_emoji())
            .unwrap_or_else(|| panic!("emoji face not loaded"));
        check(face);
    }

    #[test]
    fn a_square_emoji_is_opaque_inside_at_every_weight() {
        with_emoji(|face| {
            let glyph = face.font_ref().charmap().map('\u{1f7e5}').unwrap().to_u32();
            for (size, x) in (14..60).flat_map(|size| [0.0, 0.25, 0.5, 0.75].map(|x| (size, x))) {
                let s = sprite(face, glyph, size as f32, x, 0.0).unwrap();
                let middle = |side: u32| side / 4..side - side / 4;
                for (x, y) in middle(s.h).flat_map(|y| middle(s.w).map(move |x| (x, y))) {
                    let alpha = s.data[((y * s.w + x) * 4 + 3) as usize];
                    assert_eq!(alpha, 255, "{size} px, pixel {x}, {y}");
                }
            }
        });
    }

    #[test]
    fn a_missing_emoji_glyph_leaves_no_cache_entry() {
        with_emoji(|face| {
            let missing = 1_000_000..1_004_096u32;
            for glyph in missing.clone() {
                assert!(sprite(face, glyph, 32.0, 0.0, 0.0).is_none());
            }
            let cache = strikes().lock().unwrap_or_else(|e| e.into_inner());
            assert!(missing
                .into_iter()
                .all(|g| !cache.map.contains_key(&(face.id, g))));
        });
    }
}
