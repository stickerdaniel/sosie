use super::glyph::quantize;
use super::images::{half, Bitmap};
use super::sampler::{mix, mix_smooth, smooth, Axis};
use crate::fonts::{Face, Synthetic};
use skrifa::bitmap::{BitmapData, BitmapStrikes};
use skrifa::instance::Size;
use skrifa::GlyphId;
use std::collections::HashMap;
use std::sync::{Arc, Mutex, OnceLock};
use tiny_skia::{Point, Transform};

pub(crate) struct Sprite {
    pub w: u32,
    pub h: u32,
    pub left: i32,
    pub top: i32,
    pub data: Vec<u8>,
}

struct Strike {
    ppem: f32,
    bearing_x: f32,
    bearing_y: f32,
    w: u32,
    h: u32,
    levels: Mutex<Vec<Arc<Bitmap>>>,
}

const LONGEST: u32 = 4096;
pub(crate) const LARGEST: f32 = 3200.0;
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
    let premultiplied = buf[..info.buffer_size()]
        .as_chunks::<4>()
        .0
        .iter()
        .flat_map(|&[r, g, b, a]| {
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
        levels: Mutex::new(vec![Arc::new(Bitmap {
            width: info.width,
            height: info.height,
            premultiplied,
            ..Bitmap::default()
        })]),
    })
}

impl Strike {
    fn level(&self, n: usize) -> Arc<Bitmap> {
        let mut levels = self.levels.lock().unwrap_or_else(|e| e.into_inner());
        while levels.len() <= n {
            let prev = Arc::clone(&levels[levels.len() - 1]);
            levels.push(Arc::new(half(&prev)));
        }
        Arc::clone(&levels[n])
    }
}

pub(crate) fn sprite(
    (face, style): (&Face, Synthetic),
    glyph: u32,
    size_dev: f32,
    x: f32,
    y: f32,
) -> Option<Sprite> {
    let lean = -style.slant() * size_dev;
    placed(
        face,
        glyph,
        Transform::from_row(size_dev, 0.0, lean, size_dev, x, y),
    )
}

pub(crate) fn placed(face: &Face, glyph: u32, to: Transform) -> Option<Sprite> {
    let area = (to.sx * to.sy - to.kx * to.ky).abs();
    if !to.is_finite() || !area.is_finite() || area <= 0.0 {
        return None;
    }
    let st = strike(face, glyph, area.sqrt())?;
    let level = to.kx == 0.0 && to.ky == 0.0;
    let x = if to.sx == 0.0 && to.sy == 0.0 {
        to.tx.round()
    } else {
        quantize(to.tx)
    };
    let y = if level {
        to.ty.round()
    } else {
        quantize(to.ty)
    };
    let (partx, party) = (x - x.floor(), y - y.floor());
    let down = area / to.sx.hypot(to.ky);
    let fx = (to.sx * partx + to.kx * party) / down;
    let fy = (to.ky * partx + to.sy * party) / down;
    let [sx, ky, kx, sy] = [to.sx, to.ky, to.kx, to.sy].map(|v| v / st.ppem);
    let to = Transform::from_row(sx, ky, kx, sy, fx, fy).pre_translate(st.bearing_x, -st.bearing_y);
    let (sw, sh) = (st.w as f32, st.h as f32);
    let mut ends = [(0.0, 0.0), (sw, 0.0), (sw, sh), (0.0, sh)].map(Point::from);
    to.map_points(&mut ends);
    let least = |of: fn(&Point) -> f32| ends.iter().map(of).fold(f32::INFINITY, f32::min).floor();
    let most = |of: fn(&Point) -> f32| ends.iter().map(of).fold(f32::NEG_INFINITY, f32::max).ceil();
    let (left, top) = (least(|p| p.x), least(|p| p.y));
    let (w, h) = ((most(|p| p.x) - left) as u32, (most(|p| p.y) - top) as u32);
    if w == 0 || h == 0 || w > LONGEST || h > LONGEST {
        return None;
    }
    let s = area.sqrt() / st.ppem;
    let mut n = 0;
    while n < 16 && s * (2u32 << n) as f32 <= 1.0 {
        n += 1;
    }
    let lvl = st.level(n);
    let mut data = vec![0u8; (w * h * 4) as usize];
    let mut set = |x: u32, y: u32, color: [u8; 4]| {
        let o = ((y * w + x) * 4) as usize;
        data[o..o + 4].copy_from_slice(&color);
    };
    if level {
        let across = Axis::new(to.tx - left, to.sx, st.w, lvl.width);
        let across = across.across(across.inside(w));
        let down = Axis::new(to.ty - top, to.sy, st.h, lvl.height);
        for ty in down.down(down.inside(h)) {
            for &tx in &across {
                set(tx.pixel, ty.pixel, mix(&lvl, tx, ty));
            }
        }
    } else {
        let back = to.post_translate(-left, -top).invert()?;
        let (kx, ky) = (lvl.width as f32 / sw, lvl.height as f32 / sh);
        for y in 0..h {
            for x in 0..w {
                let mut at = Point::from_xy(x as f32 + 0.5, y as f32 + 0.5);
                back.map_point(&mut at);
                if (0.0..sw).contains(&at.x) && (0.0..sh).contains(&at.y) {
                    let (tx, ty) = (smooth(at.x * kx, lvl.width), smooth(at.y * ky, lvl.height));
                    set(x, y, mix_smooth(&lvl, tx, ty));
                }
            }
        }
    }
    Some(Sprite {
        w,
        h,
        left: (x.floor() + left) as i32,
        top: (y.floor() + top) as i32,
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
                let s = sprite((face, Synthetic::of(0)), glyph, size as f32, x, 0.0).unwrap();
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
                assert!(sprite((face, Synthetic::of(0)), glyph, 32.0, 0.0, 0.0).is_none());
            }
            let cache = strikes().lock().unwrap_or_else(|e| e.into_inner());
            assert!(missing
                .into_iter()
                .all(|g| !cache.map.contains_key(&(face.id, g))));
        });
    }
}
