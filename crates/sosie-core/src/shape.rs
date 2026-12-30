// Adapted from xeet (github.com/rauchg/xeet) at 095ba15, Apache-2.0; changes are listed in NOTICE.

use crate::fonts::Family;
use crate::fonts::{effective_size, Face};
use crate::text::Advances;
use harfrust::{Buffer, Direction, Feature, ShapeOptions, ShapePlan, ShaperFont, Tag};
use std::cell::RefCell;
use std::collections::{HashMap, VecDeque};
use std::hash::BuildHasherDefault;
use std::rc::Rc;

const SEPARATORS: [char; 2] = ['\u{2028}', '\u{2029}'];

#[derive(Clone, Copy, Debug)]
pub struct ShapedGlyph {
    pub id: u32,
    pub cluster: u32,
    pub adv: f32,
    pub dx: f32,
    pub dy: f32,
    pub unsafe_to_break: bool,
}

thread_local! {
    static BUFFER: RefCell<Option<Buffer>> = const { RefCell::new(None) };
    static PLANS: RefCell<PlanCache> = RefCell::new(PlanCache::empty());
}

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub enum Ligatures {
    Common,
    Off,
}

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
struct PlanKey {
    face: u16,
    rtl: bool,
    ligatures: Ligatures,
    script: Option<harfrust::Script>,
}

#[derive(Default)]
struct PlanHasher(u64);

impl std::hash::Hasher for PlanHasher {
    #[inline]
    fn finish(&self) -> u64 {
        self.0
    }

    #[inline]
    fn write(&mut self, bytes: &[u8]) {
        let (words, tail) = bytes.as_chunks::<8>();
        for &w in words {
            self.write_u64(u64::from_ne_bytes(w));
        }
        for &b in tail {
            self.write_u64(b as u64);
        }
    }

    #[inline]
    fn write_u8(&mut self, v: u8) {
        self.write_u64(v as u64);
    }

    #[inline]
    fn write_u16(&mut self, v: u16) {
        self.write_u64(v as u64);
    }

    #[inline]
    fn write_u64(&mut self, v: u64) {
        self.0 = (self.0.rotate_left(5) ^ v).wrapping_mul(0x517c_c1b7_2722_0a95);
    }
}

struct PlanCache {
    plans: HashMap<PlanKey, Rc<ShapePlan>, BuildHasherDefault<PlanHasher>>,
    order: VecDeque<PlanKey>,
}

impl PlanCache {
    const MAX: usize = 512;

    fn empty() -> Self {
        PlanCache {
            plans: HashMap::default(),
            order: VecDeque::new(),
        }
    }

    fn get(&self, key: &PlanKey) -> Option<Rc<ShapePlan>> {
        self.plans.get(key).map(Rc::clone)
    }

    fn insert(&mut self, key: PlanKey, plan: Rc<ShapePlan>) {
        while self.plans.len() >= Self::MAX {
            match self.order.pop_front() {
                Some(oldest) => {
                    self.plans.remove(&oldest);
                }
                None => break,
            }
        }
        if self.plans.insert(key, plan).is_none() {
            self.order.push_back(key);
        }
    }
}

const fn feature(tag: &[u8; 4], value: u32) -> Feature {
    Feature {
        tag: Tag::new(tag),
        value,
        start: 0,
        end: u32::MAX,
    }
}

fn features(face: &Face, ligatures: Ligatures) -> &'static [Feature] {
    static FEATURES: [Feature; 3] = [
        feature(b"chws", 1),
        feature(b"liga", 0),
        feature(b"clig", 0),
    ];
    let cjk = face.is(Family::NotoSansCjk);
    match (cjk, ligatures) {
        (true, Ligatures::Common) => &FEATURES[..1],
        (true, Ligatures::Off) => &FEATURES,
        (false, Ligatures::Common) => &[],
        (false, Ligatures::Off) => &FEATURES[1..],
    }
}

fn plan_for(
    face: &Face,
    rtl: bool,
    ligatures: Ligatures,
    script: Option<harfrust::Script>,
) -> Rc<ShapePlan> {
    let key = PlanKey {
        face: face.id,
        rtl,
        ligatures,
        script,
    };
    PLANS.with(|plans| {
        if let Some(plan) = plans.borrow().get(&key) {
            return plan;
        }
        let plan = Rc::new(ShapePlan::new(
            &face.font,
            if rtl {
                Direction::RightToLeft
            } else {
                Direction::LeftToRight
            },
            script,
            None,
            features(face, ligatures),
        ));
        if !face.is_embedded() {
            plans.borrow_mut().insert(key, Rc::clone(&plan));
        }
        plan
    })
}

#[derive(Clone, Copy)]
pub struct Excerpt<'a> {
    pub before: &'a str,
    pub text: &'a str,
    pub after: &'a str,
}

impl<'a> Excerpt<'a> {
    pub fn of(whole: &'a str, part: std::ops::Range<usize>) -> Self {
        Excerpt {
            before: &whole[..part.start],
            text: &whole[part.start..part.end],
            after: &whole[part.end..],
        }
    }
}

impl<'a> From<&'a str> for Excerpt<'a> {
    fn from(text: &'a str) -> Self {
        Excerpt::of(text, 0..text.len())
    }
}

pub fn shape(
    face: &Face,
    text: Excerpt<'_>,
    size: f32,
    advances: Advances,
    rtl: bool,
    script: Option<harfrust::Script>,
    out: &mut Vec<ShapedGlyph>,
) {
    shape_with(
        face,
        text,
        size,
        advances,
        rtl,
        Ligatures::Common,
        script,
        out,
    );
}

#[allow(clippy::too_many_arguments)]
pub fn shape_with(
    face: &Face,
    Excerpt {
        before,
        text,
        after,
    }: Excerpt<'_>,
    size: f32,
    advances: Advances,
    rtl: bool,
    ligatures: Ligatures,
    script: Option<harfrust::Script>,
    out: &mut Vec<ShapedGlyph>,
) {
    if text.is_empty() {
        return;
    }
    let size = effective_size(size);
    let mut buffer = BUFFER.with(|b| b.borrow_mut().take()).unwrap_or_default();
    buffer.clear();
    if text.contains(SEPARATORS) {
        for (i, c) in text.char_indices() {
            let c = if SEPARATORS.contains(&c) { ' ' } else { c };
            buffer.push(c as u32, i as u32);
        }
    } else {
        buffer.push_str(text);
    }
    buffer.set_pre_context(before);
    buffer.set_post_context(after);
    match script {
        Some(s) => buffer.set_script(Some(s)),
        None => buffer.guess_segment_properties(),
    }
    buffer.set_direction(if rtl {
        Direction::RightToLeft
    } else {
        Direction::LeftToRight
    });

    let shaper = ShaperFont::new(&face.font);
    let plan = plan_for(face, rtl, ligatures, buffer.script());
    let options = ShapeOptions::new()
        .features(features(face, ligatures))
        .plan(Some(&*plan));
    if harfrust::shape(&shaper, &mut buffer, options).is_ok() {
        let upem = face.upem as i64;
        let x_scale = (size * 65536.0) as i64;
        let hb_scale = |v: i64| -> i64 {
            let scaled = v * x_scale;
            (scaled + if scaled >= 0 { upem / 2 } else { -upem / 2 }) / upem
        };
        let own_scale = match face.strike_ppem {
            Some(ppem) => OwnScale::Strike(ppem as f64),
            None => {
                let char_size = (size as f64 * 64.0).floor();
                match advances {
                    Advances::Exact => OwnScale::Outline(char_size / 64.0),
                    Advances::FreeType => {
                        let char_size = char_size as i64;
                        OwnScale::Fixed((char_size * 65536 + upem / 2) / upem)
                    }
                }
            }
        };
        let infos = buffer.glyph_infos();
        let positions = buffer.glyph_positions();
        out.reserve(infos.len());
        for (info, pos) in infos.iter().zip(positions) {
            let own = shaper.glyph_h_advance(harfrust::GlyphId::new(info.glyph_id)) as i64;
            let fixed = |px: f64| (px as f32 * 65536.0) as i64;
            let own_fixed = match own_scale {
                OwnScale::Strike(ppem) => {
                    fixed((own as f64 * ppem / face.upem as f64).round() * size as f64 / ppem)
                }
                OwnScale::Outline(ft_size) => fixed(own as f64 * ft_size / face.upem as f64),
                OwnScale::Fixed(x_scale) => (own * x_scale + 32).div_euclid(64),
            };
            let adjust_fixed = hb_scale(pos.x_advance as i64 - own);
            let advance = match pos.x_advance {
                0 => 0,
                _ => own_fixed + adjust_fixed,
            };
            out.push(ShapedGlyph {
                id: info.glyph_id,
                cluster: info.cluster,
                adv: advance as f32 / 65536.0,
                dx: hb_scale(pos.x_offset as i64) as f32 / 65536.0,
                dy: hb_scale(pos.y_offset as i64) as f32 / 65536.0,
                unsafe_to_break: info.unsafe_to_break(),
            });
        }
    }
    BUFFER.with(|b| *b.borrow_mut() = Some(buffer));
}

#[derive(Clone, Copy)]
enum OwnScale {
    Strike(f64),
    Outline(f64),
    Fixed(i64),
}
