use super::canvas::Region;
use super::draw::{mapped, union, Renderer, UNRENDERED};
use super::style::{self, Paint, Style};
use super::transform::Matrix;
use crate::github::html::NodeId;
use std::f64::consts::SQRT_2;
use tiny_skia::{LineCap, LineJoin, Rect, Transform};

const EDGE: f32 = 1e-3;

#[derive(Default)]
pub(super) struct Extent {
    run: Option<(Matrix, Rect)>,
    whole: Option<Rect>,
    draws: usize,
    apart: bool,
}

impl Extent {
    pub fn folds(&self) -> bool {
        self.draws == 1 && !self.apart
    }

    pub fn joined(&self, other: Option<Rect>) -> Option<Rect> {
        union(self.whole, other)
    }

    fn draw(&mut self, at: Matrix, area: Rect, draws: usize) {
        self.draws += draws;
        self.apart |= at != Matrix::default();
        let Some(area) = enclosing(area) else {
            return;
        };
        if self.run.is_some_and(|(space, _)| space != at) {
            self.end();
        }
        let run = self.run.map(|(_, run)| run);
        self.run = union(run, Some(area)).map(|run| (at, run));
    }

    fn end(&mut self) {
        if let Some((at, run)) = self.run.take() {
            self.join(at, Some(run));
        }
    }

    fn join(&mut self, at: Matrix, area: Option<Rect>) {
        self.whole = union(self.whole, area.and_then(|area| at.mapped(area)));
    }
}

pub(super) fn enclosing(r: Rect) -> Option<Rect> {
    let (left, top) = (r.left().floor(), r.top().floor());
    let (right, bottom) = (r.right().ceil(), r.bottom().ceil());
    Rect::from_ltrb(left, top, right, bottom).filter(|r| r.width() > 0.0 && r.height() > 0.0)
}

pub(super) fn pixels(area: Rect, ctm: Transform) -> Region {
    let sides = mapped(area, ctm).and_then(|r| {
        let (left, top) = (r.left() + EDGE, r.top() + EDGE);
        Rect::from_ltrb(left, top, r.right() - EDGE, r.bottom() - EDGE)
    });
    sides.map_or(Region::default(), |sides| Region::around(&sides))
}

fn outset(tag: &str, style: &Style, width: f32) -> f32 {
    let half = width / 2.0;
    let bent = matches!(tag, "path" | "polygon" | "polyline");
    let square = style.cap == LineCap::Square && (bent || tag == "line");
    let miter = f64::from(style.miter);
    let share = if bent && style.join == LineJoin::Miter && !(square && miter < SQRT_2) {
        miter.max(1.0)
    } else if square {
        SQRT_2
    } else {
        1.0
    };
    (f64::from(half) * share) as f32
}

impl Renderer<'_> {
    pub fn extent(&mut self, id: NodeId, tag: &str, style: &Style) -> Option<Extent> {
        if id == self.svg.root {
            return None;
        }
        let (level, uses, bytes) = (self.level, self.uses.len(), self.budget.bytes);
        let (viewport, space) = (self.viewport, self.space);
        self.budget.look();
        let seen = self.group(id, tag, style);
        self.budget.look();
        self.uses.truncate(uses);
        (self.level, self.budget.bytes) = (level, bytes);
        (self.viewport, self.space) = (viewport, space);
        seen
    }

    fn group(&mut self, id: NodeId, tag: &str, style: &Style) -> Option<Extent> {
        let mut extent = Extent::default();
        self.inner(id, tag, style, Matrix::default(), &mut extent)?;
        extent.end();
        Some(extent)
    }

    fn part_of(
        &mut self,
        id: NodeId,
        parent: &Style,
        at: Matrix,
        extent: &mut Extent,
    ) -> Option<()> {
        let svg = self.svg;
        let Some(tag) = svg.tree.name(id).filter(|t| !UNRENDERED.contains(t)) else {
            return Some(());
        };
        self.charge(id).ok()?;
        if svg.value(id, "display") == Some("none") {
            return Some(());
        }
        self.enter().ok()?;
        let style = self.styled(id, parent).ok()?;
        let own = self.own_transform(id, &style).ok()?.0;
        let mut own = own.pre_concat(self.offset(id, &style));
        let saved = (self.viewport, self.space);
        let mut clipped = self.refers(id, "clip-path");
        if tag == "svg" {
            let Some((frame, inside, viewport)) = self.window(id, &style).ok()? else {
                self.level -= 1;
                return Some(());
            };
            own = own.pre_concat(inside);
            self.viewport = viewport;
            clipped |= frame.is_some();
        }
        self.space = self.space.pre_concat(own);
        self.effect(id, tag, &style, at.pre_concat(own), clipped, extent)?;
        (self.viewport, self.space) = saved;
        self.level -= 1;
        Some(())
    }

    fn effect(
        &mut self,
        id: NodeId,
        tag: &str,
        style: &Style,
        at: Matrix,
        clipped: bool,
        extent: &mut Extent,
    ) -> Option<()> {
        let svg = self.svg;
        if self.refers(id, "filter") {
            return None;
        }
        let mask = self.refer(id, "mask", "mask");
        let opacity = svg.value(id, "opacity").and_then(style::opacity);
        if mask.is_none() && opacity.is_none_or(|opacity| opacity >= 1.0) {
            let draws = extent.draws;
            if clipped {
                extent.end();
            }
            self.inner(id, tag, style, at, extent)?;
            if clipped {
                extent.end();
                extent.apart |= extent.draws > draws;
            }
            return Some(());
        }
        let veil = match mask {
            Some(mask) => {
                let bbox = self.bbox(id, style).ok()?;
                enclosing(self.mask_region(mask, bbox, style.size).ok()??)
            }
            None => None,
        };
        let inner = self.group(id, tag, style)?;
        extent.end();
        extent.draws += inner.draws;
        extent.apart |= inner.draws > 0;
        extent.join(at, inner.joined(veil));
        Some(())
    }

    fn inner(
        &mut self,
        id: NodeId,
        tag: &str,
        style: &Style,
        at: Matrix,
        extent: &mut Extent,
    ) -> Option<()> {
        let svg = self.svg;
        match tag {
            "g" | "a" | "svg" => {
                for &k in svg.tree.children(id) {
                    self.part_of(k, style, at, extent)?;
                }
            }
            "switch" => {
                if let Some(k) = self.first(id) {
                    self.part_of(k, style, at, extent)?;
                }
            }
            "use" => {
                if let Some(target) = self.used(id) {
                    self.uses.push(target);
                    let outer = self.lend(style);
                    let part = self.part_of(target, style, at, extent);
                    self.lent = outer;
                    part?;
                    self.uses.pop();
                }
            }
            "text" | "foreignObject" => return None,
            _ if !style.visible => {}
            "image" => {
                if let Some(area) = self.bbox(id, style).ok()?.and_then(|b| b.rect()) {
                    extent.draw(at, area, 1);
                }
            }
            _ if self.marks(tag, style).iter().any(Option::is_some) => return None,
            _ => {
                let line = self.geometry(id, tag, style, false);
                let Some(area) = line.and_then(|line| line.tight_box()) else {
                    return Some(());
                };
                let width = style.stroke_width.of(self.diagonal());
                let stroked = width > 0.0 && self.paints(&style.stroke);
                let draws = usize::from(self.paints(&style.fill)) + usize::from(stroked);
                let wide = match style.stroke {
                    Paint::None => Some(area),
                    _ => {
                        let by = outset(tag, style, width);
                        area.outset(by, by)
                    }
                };
                if draws > 0 {
                    extent.draw(at, wide?, draws);
                }
            }
        }
        Some(())
    }

    fn paints(&self, paint: &Paint) -> bool {
        match paint {
            Paint::None => false,
            Paint::Server(key, fallback) => {
                self.paints(fallback) || self.svg.ids.contains_key(&**key)
            }
            _ => true,
        }
    }
}
