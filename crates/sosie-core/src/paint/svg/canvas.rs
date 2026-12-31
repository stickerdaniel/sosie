use super::super::walk::{self, Pairs};
use super::super::{coverage, curve, glyph};
use super::draw::premul;
use super::hair;
use super::outline::Outline;
use crate::limits::LimitError;
use crate::paint::curve::Figure;
use crate::paint::emoji::Sprite;
use crate::paint::ImageError;
use crate::Rgba;
use std::cell::{Cell, OnceCell};
use std::num::Wrapping;
use std::ops::{Add, AddAssign, Range, Sub};
use tiny_skia::{FillRule, LineCap, Path, PathBuilder, PathSegment, Point, Rect, Transform};

const BLOCK: u32 = 16;
const MOVE_WORK: u64 = 16;
const STEP_WORK: u64 = 4;
const SHADED_STEP_WORK: u64 = 16;
const NEAR_WHOLE: f32 = 0.125;

pub(super) fn rect_path(r: Rect) -> Figure {
    PathBuilder::from_rect(r).into()
}

pub(super) fn shared(a: Rect, b: Rect) -> Option<Rect> {
    let (left, top) = (a.left().max(b.left()), a.top().max(b.top()));
    Rect::from_ltrb(
        left,
        top,
        a.right().min(b.right()),
        a.bottom().min(b.bottom()),
    )
}

pub(super) struct Budget {
    pub work: u64,
    pub bytes: u64,
    pub nodes: u64,
    pub looks: (u64, u64),
    pub joins: u64,
}

impl Budget {
    pub fn look(&mut self) {
        let own = (self.work, self.nodes);
        (self.work, self.nodes) = std::mem::replace(&mut self.looks, own);
    }

    pub fn visit(&mut self) -> Result<(), ImageError> {
        self.nodes = self
            .nodes
            .checked_sub(1)
            .ok_or(ImageError::Limit(LimitError::SvgWork))?;
        Ok(())
    }

    pub fn spend(&mut self, pixels: u64) -> Result<(), ImageError> {
        self.work = self
            .work
            .checked_sub(pixels)
            .ok_or(ImageError::Limit(LimitError::SvgWork))?;
        Ok(())
    }

    pub fn join(&mut self, work: u64) -> Option<()> {
        let left = self.joins.checked_sub(work);
        self.joins = left.unwrap_or(0);
        left.map(|_| ())
    }

    pub fn check_bytes(&self, bytes: u64) -> Result<(), ImageError> {
        if bytes > self.bytes {
            return Err(ImageError::Limit(LimitError::SvgWork));
        }
        Ok(())
    }

    pub fn hold(&mut self, bytes: u64) -> Result<(), ImageError> {
        self.check_bytes(bytes)?;
        self.bytes -= bytes;
        Ok(())
    }

    pub fn release(&mut self, bytes: u64) {
        self.bytes += bytes;
    }

    pub fn free(&mut self, clip: Clip) {
        self.release(clip.alpha.len() as u64);
    }
}

pub(super) struct Canvas {
    pub w: u32,
    pub h: u32,
    pub px: Vec<u8>,
    edge: Option<Edge>,
    limit: Option<Region>,
    tile: bool,
    page: bool,
}

#[derive(Clone, Copy)]
struct Edge {
    frame: Rect,
    space: Transform,
}

#[derive(Clone, Copy)]
struct Run {
    frame: Rect,
    space: Transform,
}

pub(super) struct Clip<'a> {
    pub region: Region,
    pub alpha: Vec<u8>,
    soft: OnceCell<bool>,
    joined: bool,
    run: Option<Run>,
    under: Option<&'a Clip<'a>>,
    drawn: Cell<bool>,
}

impl<'a> Clip<'a> {
    pub fn hold(region: Region, alpha: Vec<u8>, budget: &mut Budget) -> Result<Self, ImageError> {
        let whole = Clip {
            region,
            alpha,
            soft: OnceCell::new(),
            joined: false,
            run: None,
            under: None,
            drawn: Cell::new(false),
        };
        let region = whole.ink();
        let clip = if region == whole.region {
            whole
        } else {
            let rows = region.rows().flat_map(|y| whole.row(y, &region));
            Clip {
                region,
                alpha: rows.copied().collect(),
                soft: OnceCell::new(),
                joined: false,
                run: None,
                under: None,
                drawn: Cell::new(false),
            }
        };
        budget.hold(clip.alpha.len() as u64)?;
        Ok(clip)
    }

    pub fn within(self, outer: Option<&Clip>, budget: &mut Budget) -> Result<Self, ImageError> {
        let Some(other) = outer else {
            return Ok(self);
        };
        let region = self.region.shared(&other.region);
        budget.spend(region.area())?;
        let mut alpha = Vec::with_capacity(region.area() as usize);
        for y in region.rows() {
            let rows = self.row(y, &region).iter().zip(other.row(y, &region));
            alpha.extend(rows.map(|(&a, &b)| ((u32::from(a) * u32::from(b) + 127) / 255) as u8));
        }
        let mut shared = Clip::hold(region, alpha, budget)?;
        shared.joined = other.joined;
        if self.soft() || other.soft() {
            shared = shared.of_path();
        }
        budget.free(self);
        Ok(shared)
    }

    pub fn of_path(mut self) -> Self {
        if self.region.top != 0 {
            self.soft = OnceCell::from(true);
        }
        self
    }

    pub fn apart_in(
        self,
        outer: Option<&'a Clip<'a>>,
        budget: &mut Budget,
    ) -> Result<Self, ImageError> {
        let clip = self.within(outer, budget)?;
        Ok(Clip {
            under: outer,
            ..clip
        })
    }

    fn run_in(&self, space: Transform) -> Option<Run> {
        let run = self.run.filter(|run| run.space == space);
        run.filter(|_| !self.drawn.get())
    }

    pub fn holds(&self, area: Rect, space: Transform) -> bool {
        let run = self.run_in(space);
        run.is_some_and(|run| shared(run.frame, area) == Some(area))
    }

    pub fn draw(&self) {
        if self.drawn.replace(true) {
            return;
        }
        if let Some(under) = self.under {
            under.draw();
        }
    }

    fn soft(&self) -> bool {
        let soft = || self.alpha.iter().any(|a| *a != 255);
        *self.soft.get_or_init(soft)
    }

    fn ink(&self) -> Region {
        let (mut left, mut right) = (self.region.w as usize, 0);
        let (mut top, mut bottom) = (None, 0);
        for (y, row) in self.region.rows().zip(self.alpha.chunks(left.max(1))) {
            if let Some(first) = row.iter().position(|a| *a != 0) {
                left = left.min(first);
                right = right.max(row.iter().rposition(|a| *a != 0).map_or(0, |x| x + 1));
                top.get_or_insert(y);
                bottom = y + 1;
            }
        }
        let x = |x: usize| self.region.left + x as i64;
        Region::within(x(left), top.unwrap_or(bottom), x(right), bottom)
    }

    fn row(&self, y: i64, within: &Region) -> &[u8] {
        let from =
            (y - self.region.top) * i64::from(self.region.w) + within.left - self.region.left;
        &self.alpha[from as usize..][..within.w as usize]
    }
}

pub(super) trait Source {
    fn at(&self, x: f32, y: f32) -> [f32; 4];

    fn over(&self, dst: &mut [u8; 4], x: f32, y: f32, c: u32) {
        over_float(dst, self.at(x, y), c);
    }

    fn solid(&self) -> Option<[u8; 4]> {
        self.faded(256)
    }

    fn faded(&self, _share: u32) -> Option<[u8; 4]> {
        None
    }
}

pub(super) struct Solid(Rgba);

impl Solid {
    pub fn new(color: Rgba, opacity: f32) -> Solid {
        let a = (f32::from(color.a) * opacity).round().clamp(0.0, 255.0) as u8;
        Solid(Rgba { a, ..color })
    }
}

impl Source for Solid {
    fn at(&self, _: f32, _: f32) -> [f32; 4] {
        levels(premul(self.0, 1.0))
    }

    fn faded(&self, share: u32) -> Option<[u8; 4]> {
        let a = ((u32::from(self.0.a) * share) >> 8) as u8;
        Some(premul(Rgba { a, ..self.0 }, 1.0))
    }
}

pub(super) fn levels(pixel: [u8; 4]) -> [f32; 4] {
    pixel.map(f32::from)
}

pub(super) fn over_dithered(dst: &mut [u8; 4], s: [f32; 4], (x, y): (u32, u32), c: u32) {
    let mixed = x ^ y;
    let bits = [mixed, x, mixed >> 1, x >> 1, mixed >> 2, x >> 2];
    let level = bits.iter().fold(0, |level, bit| level << 1 | bit & 1);
    let shift = (level as f32 * 2.0 - 63.0) / 128.0;
    let [r, g, b, a] = s;
    let [r, g, b] = [r, g, b].map(|v| (v + shift / 255.0).min(a).max(0.0));
    let share = c as f32 / 255.0;
    let left = 1.0 - a * share;
    for (d, s) in dst.iter_mut().zip([r, g, b, a]) {
        *d = ((s * share + *d as f32 / 255.0 * left) * 255.0).round_ties_even() as u8;
    }
}

fn over_float(dst: &mut [u8; 4], s: [f32; 4], c: u32) {
    let k = c as f32 / 255.0;
    let inv = 1.0 - s[3] * k / 255.0;
    for (d, sk) in dst.iter_mut().zip(s) {
        *d = (sk * k + *d as f32 * inv + 0.5).clamp(0.0, 255.0) as u8;
    }
}

pub(super) fn over_texel(dst: &mut [u8; 4], s: [u8; 4], c: u32) {
    let (share, a) = (c + 1, u32::from(s[3]));
    let hidden = 0xffff - a * share;
    let left = match c {
        255 => 256 - a,
        _ => (hidden + (hidden >> 8)) >> 8,
    };
    for (d, s) in dst.iter_mut().zip(s) {
        *d = ((u32::from(s) * share + u32::from(*d) * left) >> 8).min(255) as u8;
    }
}

const LANES: u64 = 0x00ff_00ff_00ff_00ff;

fn lanes(p: [u8; 4]) -> u64 {
    let p = u64::from(u32::from_le_bytes(p));
    let p = (p | p << 16) & 0x0000_ffff_0000_ffff;
    (p | p << 8) & LANES
}

fn scaled(p: u64, by: u64) -> u64 {
    let p = p * by + 0x0080_0080_0080_0080;
    ((p + (p >> 8 & LANES)) >> 8) & LANES
}

fn over(dst: &mut [u8; 4], s: u64, c: u32) {
    let s = (s * u64::from(c + 1)) >> 8 & LANES;
    let below = (lanes(*dst) * (256 - (s >> 48))) >> 8 & LANES;
    *dst = packed(s + below);
}

fn over_pair(dst: &mut [u8; 4], s: [u8; 4], c: u32, page: bool) {
    match s {
        _ if (page && dst[3] < 255) || s == [0, 0, 0, 255] => over(dst, lanes(s), c),
        [_, _, _, 255] => {
            let c = u64::from(c + (c >> 7));
            *dst = packed((lanes(s) * c + lanes(*dst) * (256 - c)) >> 8 & LANES);
        }
        _ => over_texel(dst, s, c),
    }
}

fn packed(p: u64) -> [u8; 4] {
    let p = (p | p >> 8) & 0x0000_ffff_0000_ffff;
    ((p | p >> 16) as u32).to_le_bytes()
}

fn raised(p: u64) -> u64 {
    ((p + LANES) >> 8) & LANES
}

fn over_in_tile(dst: &mut [u8; 4], s: u64, c: u32) {
    let s = raised(s * u64::from(c));
    *dst = packed(s + scaled(lanes(*dst), 255 - (s >> 48)));
}

fn mix_in_tile(dst: &mut [u8; 4], s: u64, c: u32) {
    let (below, a, share) = (lanes(*dst), s >> 48, u64::from(c));
    match (a, c) {
        (255, _) => *dst = packed(raised(below * (255 - share) + s * share)),
        (_, 255) => *dst = packed(s + raised(below * (255 - a))),
        _ => over_in_tile(dst, s, c),
    }
}

pub(super) type Shade = fn([u8; 4]) -> [f32; 4];
pub(super) type Cover = (Region, Vec<u8>);
pub(super) type Pixels = (Range<u32>, Range<u32>);

#[derive(Clone, Copy, Default, PartialEq)]
pub(super) struct Region {
    pub left: i64,
    pub top: i64,
    pub w: u32,
    pub h: u32,
}

impl Region {
    fn of(sprite: &Sprite) -> Region {
        Region {
            left: i64::from(sprite.left),
            top: i64::from(sprite.top),
            w: sprite.w,
            h: sprite.h,
        }
    }

    pub fn around(r: &Rect) -> Region {
        let (left, top) = (r.left().floor() as i64, r.top().floor() as i64);
        Region::within(left, top, r.right().ceil() as i64, r.bottom().ceil() as i64)
    }

    pub fn rect(&self) -> Option<Rect> {
        let [left, top, right, bottom] = self.sides();
        Rect::from_ltrb(left, top, right, bottom).filter(|_| self.area() > 0)
    }

    pub fn area(&self) -> u64 {
        u64::from(self.w) * u64::from(self.h)
    }

    fn rows(&self) -> std::ops::Range<i64> {
        self.top..self.top + i64::from(self.h)
    }

    fn within(left: i64, top: i64, right: i64, bottom: i64) -> Region {
        const FAR: i64 = 1 << 30;
        let [left, top, right, bottom] = [left, top, right, bottom].map(|v| v.clamp(-FAR, FAR));
        if right <= left || bottom <= top {
            return Region::default();
        }
        Region {
            left,
            top,
            w: (right - left) as u32,
            h: (bottom - top) as u32,
        }
    }

    pub fn shared(&self, other: &Region) -> Region {
        Region::within(
            self.left.max(other.left),
            self.top.max(other.top),
            (self.left + i64::from(self.w)).min(other.left + i64::from(other.w)),
            (self.top + i64::from(self.h)).min(other.top + i64::from(other.h)),
        )
    }

    fn sides(&self) -> curve::Sides {
        let (right, bottom) = (self.left + i64::from(self.w), self.top + i64::from(self.h));
        [self.left, self.top, right, bottom].map(|v| v as f32)
    }

    pub fn blurred_in(&self, shown: Region, x: u32, y: u32) -> Region {
        if self.area() == 0 {
            return *self;
        }
        let shown = self.wider(x, y).shared(&shown);
        if shown.area() == 0 {
            return shown;
        }
        shown.joined(&shown.wider(x, y).shared(self))
    }

    pub fn wider(&self, x: u32, y: u32) -> Region {
        let (x, y) = (i64::from(x), i64::from(y));
        let (right, bottom) = (self.left + i64::from(self.w), self.top + i64::from(self.h));
        Region::within(self.left - x, self.top - y, right + x, bottom + y)
    }

    pub fn moved(&self, x: i64, y: i64) -> Region {
        Region {
            left: self.left + x,
            top: self.top + y,
            ..*self
        }
    }

    pub fn sharp_window<'a>(
        &self,
        frame: Rect,
        ctm: Transform,
        budget: &mut Budget,
    ) -> Result<Clip<'a>, ImageError> {
        let whole = self.moved(-self.left, -self.top);
        let path = rect_path(frame).transform(ctm);
        if let Some(sides) = path.as_ref().and_then(|path| glyph::upright_rect(path)) {
            let [left, top, right, bottom] = sides.map(|v| (v + 0.5).floor() as i64);
            let region = Region::within(left, top, right, bottom).shared(&whole);
            budget.spend(region.area())?;
            budget.check_bytes(region.area())?;
            return Clip::hold(region, vec![255; region.area() as usize], budget);
        }
        whole.pixels_in(path.as_ref(), budget)
    }

    fn pixels_in<'a>(
        self,
        path: Option<&Figure>,
        budget: &mut Budget,
    ) -> Result<Clip<'a>, ImageError> {
        let mut sides = Vec::new();
        if let Some(path) = path {
            curve::parts(path, self.sides(), false, |part| {
                if let curve::Part::Line([a, b]) = part {
                    sides.extend(Side::new(a, b));
                }
            });
        }
        budget.spend(self.area())?;
        budget.check_bytes(self.area())?;
        let mut alpha = vec![0; self.area() as usize];
        let width = self.w.max(1) as usize;
        for (y, row) in self.rows().zip(alpha.chunks_exact_mut(width)) {
            let ends = sides.iter().filter_map(|side| side.at(y));
            let ends = ends.map(|x| (x - self.left).clamp(0, i64::from(self.w)) as usize);
            let (left, right) = ends.fold((row.len(), 0), |(l, r), x| (l.min(x), r.max(x)));
            row[left.min(right)..right].fill(255);
        }
        Clip::hold(self, alpha, budget)
    }

    pub fn joined(&self, other: &Region) -> Region {
        if self.area() == 0 {
            return *other;
        }
        Region::within(
            self.left.min(other.left),
            self.top.min(other.top),
            (self.left + i64::from(self.w)).max(other.left + i64::from(other.w)),
            (self.top + i64::from(self.h)).max(other.top + i64::from(other.h)),
        )
    }
}

fn placed(frame: Rect, space: Transform) -> Option<(Figure, Option<[f32; 4]>)> {
    let path = rect_path(frame).transform(space)?;
    let sides = whole_sides(&path, space);
    Some((path, sides))
}

fn whole_sides(frame: &Figure, ctm: Transform) -> Option<[f32; 4]> {
    let near = |v: &f32| (v + NEAR_WHOLE).rem_euclid(1.0) < NEAR_WHOLE * 2.0;
    glyph::upright_rect(frame).filter(|sides| !ctm.has_skew() && sides.iter().all(near))
}

impl Canvas {
    pub fn reserve(w: u32, h: u32, budget: &mut Budget) -> Result<Canvas, ImageError> {
        let bytes = u64::from(w) * u64::from(h) * 4;
        budget.hold(bytes)?;
        Ok(Canvas {
            w,
            h,
            px: vec![0; bytes as usize],
            edge: None,
            limit: None,
            tile: false,
            page: false,
        })
    }

    pub fn of_page(self) -> Canvas {
        Canvas { page: true, ..self }
    }

    pub fn of_tile(self, tile: bool) -> Canvas {
        Canvas { tile, ..self }
    }

    pub fn bytes(&self) -> u64 {
        self.px.len() as u64
    }

    fn soft_under(&self, clip: Option<&Clip>) -> bool {
        let own = |clip: &Clip| clip.soft() || (self.edge.is_some() && !clip.joined);
        clip.map_or(self.edge.is_some(), own)
    }

    pub fn within_edge(&mut self, frame: Option<Rect>, space: Transform) {
        let soft = |frame: &Rect| placed(*frame, space).is_some_and(|(_, sides)| sides.is_none());
        self.edge = frame.filter(soft).map(|frame| Edge { frame, space });
    }

    pub fn coverage(
        &self,
        path: &Figure,
        rule: FillRule,
        masked: bool,
        clip: Option<&Clip>,
        budget: &mut Budget,
    ) -> Result<Option<Cover>, ImageError> {
        let drawn = self.parts(path, rule, masked, false, clip, budget)?;
        Ok(drawn.map(|(cover, _)| cover))
    }

    fn parts(
        &self,
        path: &Figure,
        rule: FillRule,
        masked: bool,
        apart: bool,
        clip: Option<&Clip>,
        budget: &mut Budget,
    ) -> Result<Option<(Cover, Pairs)>, ImageError> {
        budget.spend(path.len() as u64)?;
        let within = clip.map_or(self.whole(), |clip| clip.region.shared(&self.whole()));
        let reach = self.reach(path);
        let beside = u32::from(masked && reach.area() > 0);
        let r = reach.wider(beside, 0).shared(&within);
        if r.area() == 0 {
            return Ok(None);
        }
        budget.spend(r.area() + scan_cost(path, r.h))?;
        budget.check_bytes(r.area())?;
        let area = walk::Area {
            left: r.left,
            top: r.top,
            w: r.w,
            h: r.h,
        };
        let runs = !masked || self.soft_under(clip);
        let apart = apart && !runs;
        let (alpha, pairs) = walk::cover(path, rule, &area, within.sides(), runs, apart);
        Ok(Some(((r, alpha), pairs)))
    }

    pub fn clip<'a>(
        &self,
        path: &Figure,
        outer: Option<&Clip>,
        budget: &mut Budget,
    ) -> Result<Clip<'a>, ImageError> {
        self.path_clip(path, FillRule::Winding, outer, budget)?
            .within(outer, budget)
    }

    pub fn path_clip<'a>(
        &self,
        path: &Figure,
        rule: FillRule,
        outer: Option<&Clip>,
        budget: &mut Budget,
    ) -> Result<Clip<'a>, ImageError> {
        let cover = self.coverage(path, rule, false, outer, budget)?;
        let (region, alpha) = cover.unwrap_or_default();
        Ok(Clip::hold(region, alpha, budget)?.of_path())
    }

    pub fn window<'a>(
        &self,
        frame: Rect,
        ctm: Transform,
        outer: Option<&'a Clip<'a>>,
        budget: &mut Budget,
    ) -> Result<Clip<'a>, ImageError> {
        let Some((path, sides)) = placed(frame, ctm) else {
            return Clip::hold(Region::default(), Vec::new(), budget);
        };
        match sides.filter(|_| !self.soft_under(outer)) {
            Some(sides) => self.whole_window(sides, outer, budget),
            None => self.clip(&path, outer, budget),
        }
    }

    pub fn hard_window<'a>(
        &self,
        frame: Rect,
        ctm: Transform,
        outer: Option<&Clip>,
        budget: &mut Budget,
    ) -> Result<Clip<'a>, ImageError> {
        let Some(path) = rect_path(frame).transform(ctm) else {
            return Clip::hold(Region::default(), Vec::new(), budget);
        };
        if let Some(sides) = glyph::upright_rect(&path) {
            return self.whole_window(sides, outer, budget);
        }
        let region = Region::around(&path.bounds()).shared(&self.whole());
        region.pixels_in(Some(&path), budget)?.within(outer, budget)
    }

    fn whole_window<'a>(
        &self,
        sides: [f32; 4],
        outer: Option<&Clip>,
        budget: &mut Budget,
    ) -> Result<Clip<'a>, ImageError> {
        let [left, top, right, bottom] = sides.map(|v| (v + 0.5).floor() as i64);
        let region = Region::within(left, top, right, bottom).shared(&self.whole());
        budget.spend(region.area())?;
        budget.check_bytes(region.area())?;
        let alpha = vec![255; region.area() as usize];
        Clip::hold(region, alpha, budget)?.within(outer, budget)
    }

    pub fn joined_window<'a>(
        &self,
        frame: Rect,
        space: Transform,
        outer: Option<&'a Clip<'a>>,
        budget: &mut Budget,
    ) -> Result<Clip<'a>, ImageError> {
        let run = outer.and_then(|outer| Some((outer.run_in(space)?, outer.under)));
        let (frame, under) = match run {
            Some((run, under)) => (shared(run.frame, frame), under),
            None => (Some(frame), outer),
        };
        let Some(frame) = frame else {
            return Clip::hold(Region::default(), Vec::new(), budget);
        };
        let edge = self
            .edge
            .filter(|edge| under.is_none() && edge.space == space);
        let clip = match edge {
            Some(edge) => self.edge_window(frame, edge, budget)?,
            None => self.window(frame, space, under, budget)?,
        };
        let run = Some(Run { frame, space });
        Ok(Clip { run, under, ..clip })
    }

    fn edge_window<'a>(
        &self,
        frame: Rect,
        edge: Edge,
        budget: &mut Budget,
    ) -> Result<Clip<'a>, ImageError> {
        let both = shared(edge.frame, frame).and_then(|both| placed(both, edge.space));
        let Some((own, (_, sides))) = placed(frame, edge.space).zip(both) else {
            return Clip::hold(Region::default(), Vec::new(), budget);
        };
        let clip = match sides {
            Some(_) => {
                let sides = own.0.bounds();
                let sides = [sides.left(), sides.top(), sides.right(), sides.bottom()];
                self.whole_window(sides, None, budget)?
            }
            None => Clip {
                soft: OnceCell::from(true),
                ..self.clip(&own.0, None, budget)?
            },
        };
        Ok(Clip {
            joined: true,
            ..clip
        })
    }

    pub fn boxed<'a>(
        &self,
        clip: Clip<'a>,
        frame: Rect,
        space: Transform,
        outer: Option<&'a Clip<'a>>,
        budget: &mut Budget,
    ) -> Result<Clip<'a>, ImageError> {
        let sides = rect_path(frame).transform(space);
        let sides = sides.and_then(|path| glyph::upright_rect(&path));
        let holds = sides.is_some_and(|[left, top, right, bottom]| {
            let (left, top) = (left.ceil() as i64, top.ceil() as i64);
            let within = Region::within(left, top, right.floor() as i64, bottom.floor() as i64);
            within.shared(&clip.region) == clip.region
        });
        if holds && outer.is_none_or(|outer| outer.run_in(space).is_none()) {
            return clip.apart_in(outer, budget);
        }
        let window = self.joined_window(frame, space, outer, budget)?;
        let under = window.under;
        let clip = clip.within(Some(&window), budget)?;
        budget.free(window);
        Ok(Clip { under, ..clip })
    }

    pub fn frame(
        &mut self,
        frame: &Frame,
        clip: Option<&Clip>,
        src: &dyn Source,
        budget: &mut Budget,
    ) -> Result<(), ImageError> {
        let r = self.whole().shared(&frame.region());
        budget.spend(r.area())?;
        budget.check_bytes(r.area())?;
        self.blend(&r, &frame.alpha(&r), |c| c, clip, src);
        Ok(())
    }

    #[allow(clippy::too_many_arguments)]
    pub fn fill(
        &mut self,
        path: &Figure,
        rule: FillRule,
        crisp: bool,
        clip: Option<&Clip>,
        src: &dyn Source,
        budget: &mut Budget,
    ) -> Result<(), ImageError> {
        let snapped;
        let path = if crisp {
            match pixel_snapped(path) {
                Some(p) => {
                    snapped = p;
                    &snapped
                }
                None => return Ok(()),
            }
        } else {
            path
        };
        if crisp {
            if let Some((r, cov)) = self.coverage(path, rule, true, clip, budget)? {
                self.blend(&r, &cov, |c| if c >= 128 { 255 } else { 0 }, clip, src);
            }
        } else if let Some(cover) = self.upright(path, clip, budget)? {
            if let Some((r, cov)) = cover {
                self.blend(&r, &cov, |c| c, clip, src);
            }
        } else {
            let apart = !self.tile && self.surrounds(path, clip);
            let color = src.solid().filter(|_| apart);
            let drawn = self.parts(path, rule, true, color.is_some(), clip, budget)?;
            if let Some(((r, cov), pairs)) = drawn {
                self.blend(&r, &cov, |c| c, clip, src);
                for ((i, c), s) in pairs.into_iter().zip(color.into_iter().cycle()) {
                    let (x, y) = (i64::from(i % r.w), i64::from(i / r.w));
                    let at = ((r.top + y) * i64::from(self.w) + r.left + x) as usize;
                    let dst = &mut self.px.as_chunks_mut::<4>().0[at];
                    over_pair(dst, s, c.into(), self.page);
                }
            }
        }
        Ok(())
    }

    pub fn stencil(
        &self,
        path: &Figure,
        rule: FillRule,
        clip: Option<&Clip>,
        budget: &mut Budget,
    ) -> Result<Option<Cover>, ImageError> {
        match self.upright(path, clip, budget)? {
            Some(cover) => Ok(cover),
            None => self.coverage(path, rule, true, clip, budget),
        }
    }

    fn upright(
        &self,
        path: &Figure,
        clip: Option<&Clip>,
        budget: &mut Budget,
    ) -> Result<Option<Option<Cover>>, ImageError> {
        let sides = glyph::upright_rect(path).filter(|_| !self.soft_under(clip));
        let Some(b) = sides.and_then(glyph::fat_rect) else {
            return Ok(None);
        };
        let r = Region {
            left: i64::from(b.left),
            top: i64::from(b.top),
            w: b.w,
            h: b.h,
        };
        budget.spend(r.area())?;
        Ok(Some(self.crop(&r, &b.data)))
    }

    pub fn crop(&self, r: &Region, alpha: &[u8]) -> Option<Cover> {
        let shown = self.whole().shared(r);
        let rows = shown.rows().map(|y| {
            let from = (y - r.top) * i64::from(r.w) + shown.left - r.left;
            &alpha[from as usize..][..shown.w as usize]
        });
        let alpha = rows.collect::<Vec<_>>().concat();
        (!alpha.is_empty()).then_some((shown, alpha))
    }

    pub fn holds(path: &Figure, side: f32) -> bool {
        let b = path.bounds();
        b.width().max(b.height()) <= side
    }

    pub fn mask(path: Figure, budget: &mut Budget) -> Result<Option<Cover>, ImageError> {
        let b = path.bounds();
        let (left, top) = (b.left().floor(), b.top().floor());
        let room = Canvas {
            w: (b.right().ceil() - left) as u32,
            h: (b.bottom().ceil() - top) as u32,
            px: Vec::new(),
            edge: None,
            limit: None,
            tile: false,
            page: false,
        };
        let Some(path) = path.moved(-left, -top) else {
            return Ok(None);
        };
        let mask = room.stencil(&path, FillRule::Winding, None, budget)?;
        Ok(mask.map(|(r, alpha)| (r.moved(left as i64, top as i64), alpha)))
    }

    #[allow(clippy::too_many_arguments)]
    pub fn hairline(
        &mut self,
        line: &Outline,
        cap: LineCap,
        share: u32,
        clip: Option<&Clip>,
        src: &dyn Source,
        budget: &mut Budget,
    ) -> Result<(), ImageError> {
        let color = src.faded(share);
        let solid = color.map(lanes);
        let alpha = color.map_or((255 * share) >> 8, |_| 255);
        let apart = color.filter(|_| !self.tile && !self.soft_under(clip));
        let shown = self.shown(clip).shared(&self.whole());
        let window = hair::Window {
            sides: shown.sides(),
            step_work: solid.map_or(SHADED_STEP_WORK, |_| STEP_WORK),
        };
        hair::trace(line, cap, &window, budget, |dot| {
            let (x, y) = dot.at;
            if let Some(color) = apart.filter(|_| dot.paired) {
                let at = (y * i64::from(self.w) + x) as usize;
                let dst = &mut self.px.as_chunks_mut::<4>().0[at];
                return over_pair(dst, color, dot.alpha, self.page);
            }
            let mut c = (dot.alpha * alpha + 127) / 255;
            if let Some(clip) = clip {
                let held = clip.row(y, &shown)[(x - shown.left) as usize];
                c = (c * u32::from(held) + 127) / 255;
            }
            self.dot((x, y), c, solid, src);
        })
    }

    fn dot(&mut self, (x, y): (i64, i64), c: u32, solid: Option<u64>, src: &dyn Source) {
        if c == 0 {
            return;
        }
        let i = (y * i64::from(self.w) + x) as usize;
        let dst = &mut self.px.as_chunks_mut::<4>().0[i];
        match solid {
            Some(s) if self.tile => mix_in_tile(dst, s, c),
            Some(s) => over(dst, s, c),
            None => src.over(dst, x as f32 + 0.5, y as f32 + 0.5, c),
        }
    }

    pub fn shown(&self, clip: Option<&Clip>) -> Region {
        let Some(clip) = clip else {
            return self.whole();
        };
        clip.draw();
        clip.region
    }

    #[allow(clippy::too_many_arguments)]
    pub fn blend(
        &mut self,
        r: &Region,
        cov: &[u8],
        shape: impl Fn(u32) -> u32,
        clip: Option<&Clip>,
        src: &dyn Source,
    ) {
        let solid = src.solid().map(lanes);
        let shown = self.shown(clip).shared(r);
        for py in shown.rows() {
            let row = (py - r.top) * i64::from(r.w) + shown.left - r.left;
            let row = &cov[row as usize..][..shown.w as usize];
            let clip = clip.map(|clip| clip.row(py, &shown));
            for (x, &c) in row.iter().enumerate() {
                let mut c = shape(u32::from(c));
                if let Some(clip) = clip {
                    c = (c * u32::from(clip[x]) + 127) / 255;
                }
                self.dot((shown.left + x as i64, py), c, solid, src);
            }
        }
    }

    pub fn cover(&self, sprite: &Sprite) -> Option<Cover> {
        let r = Region::of(sprite);
        let shown = self.whole().shared(&r);
        let mut alpha = Vec::with_capacity(shown.area() as usize);
        for py in shown.rows() {
            let row = (py - r.top) * i64::from(r.w) + shown.left - r.left;
            let row = &sprite.data[row as usize * 4..][..shown.w as usize * 4];
            alpha.extend(row.iter().skip(3).step_by(4));
        }
        (!alpha.is_empty()).then_some((shown, alpha))
    }

    pub fn stamp(&mut self, sprite: &Sprite, alpha: u32, clip: Option<&Clip>) {
        let r = Region::of(sprite);
        let shown = self.shown(clip).shared(&r);
        for py in shown.rows() {
            let row = (py - r.top) * i64::from(r.w) + shown.left - r.left;
            let row = &sprite.data[row as usize * 4..][..shown.w as usize * 4];
            let clip = clip.map(|clip| clip.row(py, &shown));
            let at = (py * i64::from(self.w) + shown.left) as usize * 4;
            let under = &mut self.px[at..][..shown.w as usize * 4];
            let pixels = under.as_chunks_mut::<4>().0.iter_mut();
            for (x, (d, s)) in pixels.zip(row.as_chunks::<4>().0).enumerate() {
                let c = clip.map_or(alpha, |clip| (alpha * u32::from(clip[x]) + 127) / 255);
                if s[3] == 0 || c == 0 {
                    continue;
                }
                over_texel(d, *s, c);
            }
        }
    }

    pub fn composite(&mut self, layer: &Canvas, at: &Region, alpha: u32, shade: Option<Shade>) {
        let shown = self.whole().shared(at);
        let own = shown.moved(-at.left, -at.top);
        let over: fn(&mut [u8; 4], [u8; 4], u32) = match self.tile {
            true => |d, s, c| over_in_tile(d, lanes(s), c),
            false => over_texel,
        };
        let mut last = (([0; 4], [0; 4]), [0; 4]);
        for (y, from) in shown.rows().zip(own.rows()) {
            let above = layer.row(from, &own);
            for (d, s) in self.row_mut(y, &shown).iter_mut().zip(above) {
                match shade {
                    _ if s[3] == 0 => {}
                    Some(shade) => {
                        if last.0 != (*d, *s) {
                            last = ((*d, *s), *d);
                            over_float(&mut last.1, shade(*s), alpha);
                        }
                        *d = last.1;
                    }
                    None => over(d, *s, alpha),
                }
            }
        }
    }

    fn row(&self, y: i64, within: &Region) -> &[[u8; 4]] {
        let from = (y * i64::from(self.w) + within.left) as usize;
        &self.px.as_chunks::<4>().0[from..][..within.w as usize]
    }

    fn row_mut(&mut self, y: i64, within: &Region) -> &mut [[u8; 4]] {
        let from = (y * i64::from(self.w) + within.left) as usize;
        &mut self.px.as_chunks_mut::<4>().0[from..][..within.w as usize]
    }

    pub fn pixels(&self, frame: &Frame) -> Pixels {
        let r = self.whole().shared(&frame.region());
        let (left, top) = (r.left as u32, r.top as u32);
        (left..left + r.w, top..top + r.h)
    }

    pub fn reach(&self, path: &Figure) -> Region {
        let [left, top, right, bottom] = walk::round_out(path);
        Region::within(left, top, right, bottom).shared(&self.whole())
    }

    fn surrounds(&self, path: &Figure, clip: Option<&Clip>) -> bool {
        let [left, top, right, bottom] = walk::round_out(path);
        let bounds = Region::within(left, top, right, bottom);
        bounds.shared(&self.shown(clip)) == bounds
    }

    pub fn whole(&self) -> Region {
        self.limit.unwrap_or(Region {
            left: 0,
            top: 0,
            w: self.w,
            h: self.h,
        })
    }

    pub fn limited(&self, limit: Region) -> Canvas {
        Canvas {
            px: Vec::new(),
            edge: None,
            limit: Some(self.whole().shared(&limit)),
            ..*self
        }
    }

    pub fn framed(&self, frame: Rect, space: Transform) -> Canvas {
        let region = placed(frame, space).map(|(path, sides)| {
            let [left, top, right, bottom] = match sides {
                Some(sides) => sides.map(|v| (v + 0.5).floor() as i64),
                None => walk::round_out(&path),
            };
            Region::within(left, top, right, bottom)
        });
        self.limited(region.unwrap_or_default())
    }

    pub fn multiply(&mut self, clip: &Clip, at: &Region) {
        let shown = clip.region.shared(at);
        let own = shown.moved(-at.left, -at.top);
        self.keep(&own);
        for (y, from) in own.rows().zip(shown.rows()) {
            let alpha = clip.row(from, &shown);
            for (p, &a) in self.row_mut(y, &own).iter_mut().zip(alpha) {
                for c in p.iter_mut() {
                    *c = ((*c as u32 * a as u32 + 127) / 255) as u8;
                }
            }
        }
    }

    pub fn soft_sides<'a>(
        &self,
        frame: Rect,
        space: Transform,
        budget: &mut Budget,
    ) -> Result<Option<Clip<'a>>, ImageError> {
        match placed(frame, space) {
            Some((path, None)) => self.clip(&path, None, budget).map(Some),
            _ => Ok(None),
        }
    }

    pub fn end_at(&mut self, sides: Option<&Clip>) {
        self.limit = sides.map(|sides| sides.region);
    }

    pub fn fade(&mut self, sides: &Clip) {
        for _ in 0..2 {
            self.multiply(sides, &self.whole());
        }
    }

    pub fn luminance(&self) -> Vec<u8> {
        self.px
            .as_chunks::<4>()
            .0
            .iter()
            .map(|p| {
                let l = 0.2125 * p[0] as f32 + 0.7154 * p[1] as f32 + 0.0721 * p[2] as f32;
                l.round().clamp(0.0, 255.0) as u8
            })
            .collect()
    }

    pub fn keep(&mut self, region: &Region) {
        let whole = self.whole();
        let kept = whole.shared(region);
        let (left, right) = (kept.left as usize, kept.left as usize + kept.w as usize);
        for y in whole.rows() {
            let held = kept.rows().contains(&y);
            let row = self.row_mut(y, &whole);
            if held {
                row[..left].fill([0; 4]);
                row[right..].fill([0; 4]);
            } else {
                row.fill([0; 4]);
            }
        }
    }

    pub fn copy(&self, budget: &mut Budget) -> Result<Canvas, ImageError> {
        budget.hold(self.bytes())?;
        Ok(Canvas {
            w: self.w,
            h: self.h,
            px: self.px.clone(),
            edge: self.edge,
            limit: self.limit,
            tile: self.tile,
            page: self.page,
        })
    }

    pub fn each(&mut self, change: impl Fn([u8; 4]) -> [u8; 4]) {
        let mut last = ([0; 4], [0; 4]);
        for pixel in self.px.as_chunks_mut::<4>().0 {
            if *pixel != last.0 {
                last = (*pixel, change(*pixel));
            }
            *pixel = last.1;
        }
    }

    pub fn displace(
        &mut self,
        [left, top]: [u32; 2],
        budget: &mut Budget,
        moved: impl Fn(i64, i64) -> (i64, i64),
    ) -> Result<(), ImageError> {
        let (w, h) = (self.w - 2 * left, self.h - 2 * top);
        let mut out = Canvas::reserve(w, h, budget)?;
        budget.spend(self.bytes())?;
        let across = w.div_ceil(BLOCK) as usize;
        let mut painted = vec![false; across * h.div_ceil(BLOCK) as usize];
        let block = BLOCK as usize;
        let blocks = |at: usize, side: u32, margin: u32| {
            let last = at.min(side as usize - 1);
            at.saturating_sub(2 * margin as usize) / block..last / block + 1
        };
        for (y, row) in self.px.chunks_exact(self.w as usize * 4).enumerate() {
            for (x, pixel) in row.as_chunks::<4>().0.iter().enumerate() {
                if pixel[3] == 0 {
                    continue;
                }
                for down in blocks(y, h, top) {
                    painted[down * across..][blocks(x, w, left)].fill(true);
                }
            }
        }
        let count = painted.iter().filter(|p| **p).count() as u64;
        budget.spend(count * u64::from(BLOCK * BLOCK) * MOVE_WORK)?;
        let source = |x: i64, y: i64| {
            let x = usize::try_from(x + i64::from(left)).ok()?;
            let y = usize::try_from(y + i64::from(top)).ok()?;
            let row = self.px.chunks_exact(self.w as usize * 4).nth(y)?;
            row.as_chunks::<4>().0.get(x).copied()
        };
        for (y, row) in out.px.chunks_exact_mut(w as usize * 4).enumerate() {
            for (x, pixel) in row.as_chunks_mut::<4>().0.iter_mut().enumerate() {
                if painted[y / block * across + x / block] {
                    let (from, down) = moved(x as i64, y as i64);
                    *pixel = source(from, down).unwrap_or_default();
                }
            }
        }
        budget.release(self.bytes());
        *self = out;
        Ok(())
    }

    pub fn blur(&mut self, sx: f32, sy: f32, budget: &mut Budget) -> Result<(), ImageError> {
        let (w, h, stride) = (self.w as usize, self.h as usize, self.w as usize * 4);
        budget.spend(6 * self.whole().area())?;
        for (sigma, n, step, lines, next) in [(sx, w, 4, h, stride), (sy, h, stride, w, 4)] {
            let Some(kernel) = Kernel::new(sigma) else {
                continue;
            };
            budget.spend(kernel.reach as u64 * lines as u64)?;
            let starts = (0..lines).map(|line| line * next);
            match kernel.window < 256 {
                true => kernel.lines::<u32>(&mut self.px, starts, n, step, budget)?,
                false => kernel.lines::<u64>(&mut self.px, starts, n, step, budget)?,
            }
        }
        Ok(())
    }
}

pub(super) struct Frame {
    outer: [i64; 4],
    inner: Option<[i64; 4]>,
}

const FARTHEST: f32 = 1e9;

fn dot8(sides: [f32; 4]) -> [i64; 4] {
    sides.map(|v| (v.clamp(-FARTHEST, FARTHEST) * 256.0) as i64)
}

fn nearest_dot8(sides: [f32; 4]) -> [i64; 4] {
    sides.map(|v| ((v.clamp(-FARTHEST, FARTHEST) * 65_536.0) as i64 + 128) >> 8)
}

fn share(from: i64, to: i64, pixel: i64) -> i64 {
    (to.min((pixel + 1) << 8) - from.max(pixel << 8)).max(0)
}

impl Frame {
    pub fn full(sides: [f32; 4]) -> Frame {
        Frame {
            outer: nearest_dot8(sides),
            inner: None,
        }
    }

    pub fn line(r: &Rect, (wx, wy): (f32, f32)) -> Frame {
        let (x, y) = (wx / 2.0, wy / 2.0);
        let mut outer = dot8([r.left() - x, r.top() - y, r.right() + x, r.bottom() + y]);
        let mut inner = dot8([r.left() + x, r.top() + y, r.right() - x, r.bottom() - y]);
        if wx < 1.0 || wy < 1.0 {
            for side in 0..4 {
                let (low, high) = if side < 2 {
                    (&mut outer[side], &mut inner[side])
                } else {
                    (&mut inner[side], &mut outer[side])
                };
                if *low >> 8 == *high >> 8 {
                    *high -= *low & 255;
                    *low &= !255;
                }
            }
        }
        let open = inner[0] < inner[2] && inner[1] < inner[3];
        Frame {
            outer,
            inner: open.then_some(inner),
        }
    }

    fn region(&self) -> Region {
        let [left, top, right, bottom] = self.outer;
        Region::within(left >> 8, top >> 8, (right + 255) >> 8, (bottom + 255) >> 8)
    }

    fn alpha(&self, region: &Region) -> Vec<u8> {
        let columns = |[left, _, right, _]: [i64; 4]| -> Vec<i64> {
            let across = region.left..region.left + i64::from(region.w);
            across.map(|x| share(left, right, x)).collect()
        };
        let (outer, inner) = (columns(self.outer), self.inner.map(columns));
        let mut alpha = Vec::with_capacity(region.area() as usize);
        for y in region.rows() {
            let row = |[_, top, _, bottom]: [i64; 4]| share(top, bottom, y);
            let high = row(self.outer);
            let hole = self.inner.map_or(0, row);
            alpha.extend(outer.iter().enumerate().map(|(x, wide)| {
                let hole = inner.as_ref().map_or(0, |inner| inner[x] * hole);
                ((wide * high - hole) >> 8).min(255) as u8
            }));
        }
        alpha
    }
}

fn pixel_snapped(path: &Path) -> Option<Figure> {
    let r = |p: Point| ((p.x + 0.5).floor(), (p.y + 0.5).floor());
    let mut pb = PathBuilder::new();
    for seg in path.segments() {
        match seg {
            PathSegment::MoveTo(p) => {
                let (x, y) = r(p);
                pb.move_to(x, y);
            }
            PathSegment::LineTo(p) => {
                let (x, y) = r(p);
                pb.line_to(x, y);
            }
            PathSegment::QuadTo(a, p) => {
                let ((ax, ay), (x, y)) = (r(a), r(p));
                pb.quad_to(ax, ay, x, y);
            }
            PathSegment::CubicTo(a, b, p) => {
                let ((ax, ay), (bx, by), (x, y)) = (r(a), r(b), r(p));
                pb.cubic_to(ax, ay, bx, by, x, y);
            }
            PathSegment::Close => pb.close(),
        }
    }
    pb.finish().map(Figure::from)
}

pub(super) const WIDEST: f32 = 532.0;

pub(super) fn scan_cost(path: &Path, rows: u32) -> u64 {
    let spans: f32 = path
        .points()
        .windows(2)
        .map(|w| (w[1].y - w[0].y).abs().min(rows as f32) + 1.0)
        .sum();
    let curves = path
        .segments()
        .filter(|s| matches!(s, PathSegment::QuadTo(..) | PathSegment::CubicTo(..)))
        .count() as u64;
    let in_a_row = (spans / rows.max(1) as f32) as u64;
    let to_sort = 1 + u64::from(in_a_row.max(1).ilog2() / 4);
    (spans * coverage::SMALL_SUBSAMPLES as f32) as u64 * to_sort
        + curves * (1 << coverage::MAX_DEPTH)
}

struct Side {
    top: i64,
    bottom: i64,
    x: i64,
    slope: i64,
}

impl Side {
    fn new(a: curve::Point, b: curve::Point) -> Option<Side> {
        let dot6 = |v: f32| (v * 64.0) as i64;
        let [a, b] = [a, b].map(|(x, y)| (dot6(x), dot6(y)));
        let ((x0, y0), (x1, y1)) = if a.1 <= b.1 { (a, b) } else { (b, a) };
        let (top, bottom) = ((y0 + 32) >> 6, (y1 + 32) >> 6);
        (top < bottom).then(|| {
            let slope = ((x1 - x0) << 16) / (y1 - y0);
            let x = x0 + ((slope * ((top << 6) + 32 - y0)) >> 16);
            Side {
                top,
                bottom,
                x: x << 10,
                slope,
            }
        })
    }

    fn at(&self, y: i64) -> Option<i64> {
        let inside = (self.top..self.bottom).contains(&y);
        inside.then(|| (self.x + self.slope * (y - self.top) + (1 << 15)) >> 16)
    }
}

struct Kernel {
    window: usize,
    last: usize,
    reach: usize,
    half: u64,
    factor: u64,
    shift: u32,
}

impl Kernel {
    fn new(sigma: f32) -> Option<Kernel> {
        let gauss = 3.0 * (2.0 * std::f32::consts::PI).sqrt() / 4.0;
        let window = (sigma.min(WIDEST) * gauss + 0.5).floor() as usize;
        let last = window + 1 - window % 2;
        let divisor = (window * window * last) as u64;
        let shift = 32 + divisor.checked_ilog2()?.saturating_sub(23);
        (window > 1).then_some(Kernel {
            window,
            last,
            reach: (2 * window + last - 3) / 2,
            half: divisor.div_ceil(2),
            factor: ((1u64 << shift) as f64 / divisor as f64).round() as u64,
            shift,
        })
    }

    fn lines<T>(
        &self,
        px: &mut [u8],
        starts: impl Iterator<Item = usize>,
        n: usize,
        step: usize,
        budget: &Budget,
    ) -> Result<(), ImageError>
    where
        T: Copy + Default + PartialEq + From<u8> + Into<u64>,
        Wrapping<T>: AddAssign + Add<Output = Wrapping<T>> + Sub<Output = Wrapping<T>>,
    {
        let (window, last, length) = (self.window, self.last, 2 * self.window + self.last);
        let longest = length + n + self.reach;
        budget.check_bytes((longest * std::mem::size_of::<[T; 4]>()) as u64)?;
        let none = [Wrapping(T::default()); 4];
        let mut sums = Vec::with_capacity(longest);
        'lines: for start in starts {
            let px = &mut px[start..];
            let (mut one, mut two, mut three) = (none, none, none);
            sums.resize(length, none);
            for i in 0..n + self.reach {
                if i < n {
                    for (one, &v) in one.iter_mut().zip(&px[i * step..][..4]) {
                        *one += Wrapping(T::from(v));
                    }
                } else if one == none {
                    continue 'lines;
                }
                for c in 0..4 {
                    two[c] += one[c];
                    three[c] += two[c];
                }
                sums.push(three);
            }
            let ends = sums.windows(length + 1).skip(self.reach);
            for (i, from) in ends.take(n).enumerate() {
                let [a, b, c] = [0, window, 2 * window].map(|back| from[length - back]);
                let [d, e, f] = [0, window, 2 * window].map(|back| from[length - last - back]);
                for (k, to) in px[i * step..][..4].iter_mut().enumerate() {
                    let sum = (a[k] + c[k] + e[k] + e[k]) - (b[k] + b[k] + d[k] + f[k]);
                    let sum: u64 = sum.0.into();
                    *to = (((sum + self.half) * self.factor) >> self.shift).min(255) as u8;
                }
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_blend_cuts_off_the_fractions_of_each_channel() {
        for (alpha, c, below) in (0..256).flat_map(|a| (0..256).map(move |c| (a, c, a * 7 % 256))) {
            let from = [0, alpha / 3, alpha, alpha];
            let to = [below, 255, 255 - below, 255 - c];
            let left = 256 - alpha * (c + 1) / 256;
            let sum = [0, 1, 2, 3].map(|k| from[k] * (c + 1) / 256 + to[k] * left / 256);
            let mut dst = to.map(|v| v as u8);
            over(&mut dst, lanes(from.map(|v| v as u8)), c);
            assert_eq!(dst.map(u32::from), sum, "{from:?} {c} {to:?}");
        }
    }
}
