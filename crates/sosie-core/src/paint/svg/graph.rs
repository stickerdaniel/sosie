use super::bounds::Bounds;
use super::canvas::{shared, Budget, Canvas, Region, WIDEST};
use super::draw::{mapped, Renderer};
use super::filter::{pair, scales, SHARP};
use super::mix::{self, Hue, Mix, Tone};
use super::{color, noise, style};
use crate::github::html::NodeId;
use crate::paint::ImageError;
use crate::Rgba;
use std::collections::HashMap;
use tiny_skia::{Rect, Transform};

const STEP_WORK: u64 = 64;
const PIXEL_WORK: u64 = 2;
const WIDEST_SPREAD: f32 = 256.0;
const SLACK: f32 = 1e-3;
const FARTHEST: f32 = 1_048_576.0;

#[derive(Clone)]
pub(super) struct Part {
    step: Step,
    pub linear: bool,
    around: Option<Rect>,
    pub region: Option<Region>,
}

#[derive(Clone)]
enum Step {
    Source,
    Clear,
    Unread,
    Cut(usize),
    Flood([f32; 4]),
    Colors(usize, Box<[f32; 20]>),
    Blur(usize, (f32, f32)),
    Move(usize, (f32, f32), bool),
    Spread(usize, [u32; 2], bool),
    Mix(usize, usize, Mix),
    Stack(Vec<usize>),
}

impl Step {
    fn inputs(&self) -> Vec<usize> {
        match self {
            Step::Source | Step::Clear | Step::Unread | Step::Flood(_) => Vec::new(),
            Step::Cut(of)
            | Step::Colors(of, _)
            | Step::Blur(of, _)
            | Step::Move(of, ..)
            | Step::Spread(of, ..) => vec![*of],
            Step::Mix(above, below, _) => vec![*above, *below],
            Step::Stack(parts) => parts.clone(),
        }
    }

    fn reach(&self, at: Region, back: bool) -> Region {
        match *self {
            Step::Blur(_, (x, y)) => {
                let [x, y] = [x, y].map(|sigma| (3.0 * sigma.min(WIDEST)).ceil() as u32);
                at.wider(x, y)
            }
            Step::Move(_, (x, y), _) => {
                let way = if back { -1.0 } else { 1.0 };
                let whole = [x, y].map(|v| (way * v).round() as i64);
                at.moved(whole[0], whole[1]).wider(1, 1)
            }
            Step::Spread(_, [x, y], _) => at.wider(x, y),
            _ => at,
        }
    }

    fn is_open(&self) -> bool {
        matches!(self, Step::Mix(_, _, Mix::Arithmetic(_)))
    }

    fn fills(&self) -> bool {
        match self {
            Step::Flood(_) => true,
            Step::Colors(_, by) => by[19] > 0.0,
            Step::Mix(_, _, Mix::Arithmetic(by)) => by[3] > 0.0,
            _ => false,
        }
    }
}

fn within(at: Region, limit: Option<Region>) -> Region {
    limit.map_or(at, |limit| at.shared(&limit))
}

fn pixels(r: Rect) -> Region {
    let (left, top) = ((r.left() + SLACK).floor(), (r.top() + SLACK).floor());
    let (right, bottom) = ((r.right() - SLACK).ceil(), (r.bottom() - SLACK).ceil());
    let own = Rect::from_ltrb(left, top, right, bottom);
    own.map_or(Region::default(), |own| Region::around(&own))
}

fn joined(a: Rect, b: Rect) -> Rect {
    let (left, top) = (a.left().min(b.left()), a.top().min(b.top()));
    let (right, bottom) = (a.right().max(b.right()), a.bottom().max(b.bottom()));
    Rect::from_ltrb(left, top, right, bottom).unwrap_or(a)
}

pub(super) struct Held {
    pub canvas: Canvas,
    pub tone: Tone,
    pub rest: Option<(f32, f32)>,
}

impl Held {
    fn copy(&self, budget: &mut Budget) -> Result<Held, ImageError> {
        Ok(Held {
            canvas: self.canvas.copy(budget)?,
            tone: self.tone.clone(),
            rest: self.rest,
        })
    }
}

#[derive(Clone)]
pub(super) struct Graph {
    parts: Vec<Part>,
}

impl Graph {
    pub fn source_in(region: Region) -> Graph {
        let part = |step, region| Part {
            step,
            linear: false,
            around: None,
            region,
        };
        Graph {
            parts: vec![part(Step::Source, None), part(Step::Cut(0), Some(region))],
        }
    }

    pub fn last(&self) -> &Part {
        &self.parts[self.parts.len() - 1]
    }

    fn inked(&self, drawn: Option<Region>) -> Vec<Option<Region>> {
        let mut inked: Vec<Option<Region>> = Vec::with_capacity(self.parts.len());
        for part in &self.parts {
            let own = match &part.step {
                Step::Source => drawn,
                step if step.fills() => part.region,
                step => {
                    let inputs = step.inputs();
                    let all = inputs.iter().map(|&k| inked[k]);
                    let all = all.reduce(|a, b| Some(a?.joined(&b?)));
                    let own = all.unwrap_or(Some(Region::default()));
                    own.map(|own| match own.area() {
                        0 => own,
                        _ => step.reach(own, false),
                    })
                }
            };
            inked.push(match own {
                Some(own) => Some(within(own, part.region)),
                None => part.region,
            });
        }
        inked
    }

    pub fn source(&self, shown: Region, drawn: Option<Region>) -> Region {
        let inked = self.inked(drawn);
        let mut needed = vec![Region::default(); self.parts.len()];
        let mut whole = Region::default();
        *needed.last_mut().unwrap() = shown;
        for (k, part) in self.parts.iter().enumerate().rev() {
            let own = within(within(needed[k], part.region), inked[k]);
            if own.area() == 0 {
                continue;
            }
            whole = whole.joined(&own);
            for of in part.step.inputs() {
                needed[of] = needed[of].joined(&part.step.reach(own, true));
            }
        }
        whole
    }

    pub fn draw(
        &self,
        source: Canvas,
        (at, drawn): (Region, Option<Region>),
        budget: &mut Budget,
    ) -> Result<Held, ImageError> {
        let mut uses = vec![0_u32; self.parts.len()];
        for of in self.parts.iter().flat_map(|part| part.step.inputs()) {
            uses[of] += 1;
        }
        let (w, h) = (source.w, source.h);
        let area = source.bytes() / 4;
        let tile = source.is_tile();
        let blank =
            |budget: &mut Budget| Canvas::reserve(w, h, budget).map(|own| own.of_tile(tile));
        let mut source = Some(source);
        let shown = self.shown_as_drawn(&uses);
        let inked = self.inked(drawn);
        let mut done: Vec<Option<Held>> = Vec::with_capacity(self.parts.len());
        for (part, shown) in self.parts.iter().zip(shown) {
            let mut take = |of: usize, budget: &mut Budget| -> Result<Held, ImageError> {
                uses[of] -= 1;
                let from = &self.parts[of];
                let mut own = match (uses[of], &done[of]) {
                    (1.., Some(own)) => own.copy(budget)?,
                    _ => done[of].take().unwrap(),
                };
                if from.step.is_open() && !part.step.is_open() {
                    own.canvas.each(mix::bounded);
                }
                if from.linear != part.linear {
                    own.tone.then(match part.linear {
                        true => Hue::Linear,
                        false => Hue::Encoded,
                    });
                }
                budget.spend(area * own.tone.work())?;
                Ok(own)
            };
            let mut settled = |of: usize, budget: &mut Budget| {
                take(of, budget).map(|mut own| {
                    own.tone.settle(&mut own.canvas);
                    own.canvas
                })
            };
            budget.spend(area * PIXEL_WORK)?;
            let (mut tone, mut rest) = (Tone::default(), None);
            let mut own = match &part.step {
                Step::Source => source.take().unwrap(),
                Step::Clear | Step::Unread => blank(budget)?,
                Step::Cut(of) => {
                    let own = take(*of, budget)?;
                    (tone, rest) = (own.tone, own.rest);
                    own.canvas
                }
                Step::Flood(color) => {
                    let mut own = blank(budget)?;
                    own.px.fill(255);
                    tone.then(Hue::Colors(Box::new(mix::tint(*color))));
                    own
                }
                Step::Colors(of, by) => {
                    let own = take(*of, budget)?;
                    (tone, rest) = (own.tone, own.rest);
                    tone.then(Hue::Colors(by.clone()));
                    own.canvas
                }
                Step::Blur(of, (x, y)) => {
                    let mut own = settled(*of, budget)?;
                    own.blur(*x, *y, budget)?;
                    own
                }
                Step::Move(of, by, smooth) => {
                    let from = take(*of, budget)?;
                    let mut own = blank(budget)?;
                    if *smooth {
                        mix::glided(&from.canvas, &mut own, *by);
                    } else {
                        let edges = inked[*of].filter(|_| shown && drawn.is_some());
                        let edges = edges.map(|edges| edges.moved(-at.left, -at.top));
                        rest = mix::moved(&from.canvas, &mut own, *by, edges);
                        rest = rest.filter(|rest| *rest != (0.0, 0.0));
                    }
                    budget.release(from.canvas.bytes());
                    tone = from.tone;
                    own
                }
                Step::Spread(of, by, grows) => {
                    let mut own = settled(*of, budget)?;
                    budget.spend(mix::spread_work(&own, *by))?;
                    mix::spread(&mut own, *by, *grows);
                    own
                }
                Step::Mix(above, below, by) => {
                    let above = take(*above, budget)?;
                    let mut below = take(*below, budget)?;
                    budget.spend(area * PIXEL_WORK)?;
                    by.onto((&above.canvas, above.tone), (&mut below.canvas, below.tone));
                    budget.release(above.canvas.bytes());
                    below.canvas
                }
                Step::Stack(parts) => match &parts[..] {
                    [] => blank(budget)?,
                    [lowest, others @ ..] => {
                        let mut own = settled(*lowest, budget)?;
                        for &of in others {
                            let Held { canvas, tone, .. } = take(of, budget)?;
                            budget.spend(area)?;
                            let tone = Some(&tone).filter(|tone| !tone.is_plain());
                            own.composite(&canvas, &canvas.whole(), 255, tone);
                            budget.release(canvas.bytes());
                        }
                        own
                    }
                },
            };
            if let Some(region) = part.region {
                if part.step.fills() && !matches!(part.step, Step::Flood(_)) {
                    std::mem::take(&mut tone).settle(&mut own);
                }
                own.keep(&region.moved(-at.left, -at.top));
            }
            if tone.is_long() {
                std::mem::take(&mut tone).settle(&mut own);
            }
            done.push(Some(Held {
                canvas: own,
                tone,
                rest,
            }));
        }
        let mut last = done.pop().flatten().unwrap();
        budget.spend(area * last.tone.work())?;
        if self.last().step.is_open() {
            last.canvas.each(mix::bounded);
        }
        Ok(last)
    }

    fn shown_as_drawn(&self, uses: &[u32]) -> Vec<bool> {
        let mut shown = vec![false; self.parts.len()];
        *shown.last_mut().unwrap() = true;
        for (k, part) in self.parts.iter().enumerate().rev() {
            let passes = match part.step {
                Step::Stack(_) => true,
                Step::Cut(_) | Step::Colors(..) => shown[k],
                _ => false,
            };
            for of in part.step.inputs() {
                shown[of] |= passes && uses[of] == 1;
            }
        }
        shown
    }

    fn reached(self) -> Option<Graph> {
        let mut kept = vec![false; self.parts.len()];
        *kept.last_mut()? = true;
        for (k, part) in self.parts.iter().enumerate().rev() {
            if kept[k] {
                part.step
                    .inputs()
                    .into_iter()
                    .for_each(|of| kept[of] = true);
            }
        }
        let mut places = Vec::with_capacity(kept.len());
        let mut parts = Vec::new();
        for (mut part, kept) in self.parts.into_iter().zip(kept) {
            places.push(parts.len());
            if !kept {
                continue;
            }
            let place = |of: &mut usize| *of = places[*of];
            match &mut part.step {
                Step::Unread => return None,
                Step::Source | Step::Clear | Step::Flood(_) => {}
                Step::Cut(of)
                | Step::Colors(of, _)
                | Step::Blur(of, _)
                | Step::Move(of, ..)
                | Step::Spread(of, ..) => place(of),
                Step::Mix(above, below, _) => [above, below].into_iter().for_each(place),
                Step::Stack(of) => of.iter_mut().for_each(place),
            }
            parts.push(part);
        }
        Some(Graph { parts })
    }
}

struct Names<'a> {
    known: HashMap<&'a str, usize>,
    last: usize,
}

impl Names<'_> {
    fn get(&self, name: Option<&str>) -> usize {
        match name {
            Some("SourceGraphic") => SOURCE,
            Some("SourceAlpha") => SOURCE_ALPHA,
            Some("FillPaint" | "StrokePaint") => PAINT,
            Some(name) => self.known.get(name).copied().unwrap_or(self.last),
            None => self.last,
        }
    }
}

const SOURCE: usize = 0;
const SOURCE_ALPHA: usize = 1;
const PAINT: usize = 2;
const BUILT_IN: [&str; 4] = ["SourceGraphic", "SourceAlpha", "FillPaint", "StrokePaint"];

impl Renderer<'_> {
    pub(super) fn graph(
        &mut self,
        primitives: &[NodeId],
        (units, boxed): (Transform, Option<Bounds>),
        own: Rect,
        ctm: Transform,
    ) -> Result<Option<Graph>, ImageError> {
        let built_in = |step| Part {
            step,
            linear: false,
            around: None,
            region: None,
        };
        let alpha = Step::Colors(SOURCE, Box::new(mix::ALPHA));
        let mut graph = Graph {
            parts: vec![
                built_in(Step::Source),
                built_in(alpha),
                built_in(Step::Unread),
            ],
        };
        let mut names = Names {
            known: HashMap::new(),
            last: SOURCE,
        };
        for &id in primitives {
            self.budget.spend(STEP_WORK)?;
            let linear = self.linear(id)?;
            let name = self.svg.tree.name(id);
            let step = match name {
                Some("feDropShadow") => {
                    let of = names.get(self.attr(id, "in"));
                    self.shadow(id, units, of, &mut graph.parts, linear)
                }
                _ => self.step(id, units, &names, &graph.parts),
            };
            let step = step.unwrap_or(Step::Unread);
            let parts = &graph.parts;
            let from = match name {
                Some("feBlend") => vec![
                    names.get(self.attr(id, "in")),
                    names.get(self.attr(id, "in2")),
                ],
                _ => step.inputs(),
            };
            let alone = from.is_empty() || from.iter().any(|&of| parts[of].around.is_none());
            let around = from.iter().filter_map(|&of| parts[of].around);
            let around = around.reduce(joined);
            let around = around.filter(|_| !alone).unwrap_or(own);
            let around = self.subregion(id, boxed, around);
            let step = around.map_or(Step::Unread, |_| step);
            let around = around.unwrap_or(own);
            let region = shared(around, own).and_then(|r| mapped(r, ctm));
            let linear = match &step {
                Step::Flood(_) | Step::Clear => false,
                Step::Cut(of) => parts[*of].linear,
                _ => linear,
            };
            graph.parts.push(Part {
                step,
                linear,
                around: Some(around),
                region: Some(region.map_or(Region::default(), pixels)),
            });
            let result = self.attr(id, "result").unwrap_or_default();
            if !BUILT_IN.contains(&result) {
                names.last = graph.parts.len() - 1;
                if !result.is_empty() {
                    names.known.insert(result, names.last);
                }
            }
        }
        if names.last == SOURCE {
            return Ok(Some(Graph::source_in(Region::default())));
        }
        graph.parts.truncate(names.last + 1);
        Ok(graph.reached())
    }

    fn subregion(&self, id: NodeId, boxed: Option<Bounds>, around: Rect) -> Option<Rect> {
        let side = |name: &str, axis: usize, own: f32| {
            let Some(value) = self.attr(id, name) else {
                return Some(own);
            };
            let view = [self.viewport.0, self.viewport.1][axis];
            let place = name.len() == 1;
            Some(match boxed {
                Some(boxed) => {
                    let (at, size) = ([boxed.at.0, boxed.at.1], [boxed.size.0, boxed.size.1]);
                    let start = if place { at[axis] } else { 0.0 };
                    start + style::length(value, 16.0, 1.0)? * size[axis]
                }
                None => style::length(value, 16.0, view)?,
            })
        };
        let (x, y) = (side("x", 0, around.x())?, side("y", 1, around.y())?);
        let w = side("width", 0, around.width())?;
        let h = side("height", 1, around.height())?;
        Rect::from_xywh(x, y, w, h).filter(|r| r.width() > 0.0 && r.height() > 0.0)
    }

    fn step(&self, id: NodeId, units: Transform, names: &Names, parts: &[Part]) -> Option<Step> {
        let of = |name: &str| names.get(self.attr(id, name));
        let is_clear = |of: usize| matches!(parts[of].step, Step::Clear);
        Some(match self.svg.tree.name(id)? {
            "feFlood" => match self.flood(id)? {
                [_, _, _, 0.0] => Step::Clear,
                color => Step::Flood(color),
            },
            "feColorMatrix" => {
                let values = match self.attr(id, "values") {
                    Some(values) => style::numbers(values)?,
                    None => Vec::new(),
                };
                let by = match (self.attr(id, "type"), &values[..]) {
                    (Some("saturate"), &[by]) => Some(mix::saturate(by)),
                    (Some("hueRotate"), &[by]) => Some(mix::turn(by)),
                    (Some("saturate" | "hueRotate"), _) => None,
                    (Some("luminanceToAlpha"), _) => Some(mix::LUMINANCE),
                    _ => <[f32; 20]>::try_from(values).ok(),
                };
                let changes = |by: &[f32; 20]| {
                    let same = |(k, v): (usize, &f32)| *v == f32::from(u8::from(k % 6 == 0));
                    !by.iter().enumerate().all(same)
                };
                match by.filter(changes) {
                    Some(by) => Step::Colors(of("in"), Box::new(by)),
                    None => Step::Cut(of("in")),
                }
            }
            "feOffset" => {
                let by = self.shift(id, units, 0.0)?;
                Step::Move(of("in"), by, false)
            }
            "feGaussianBlur" => {
                let (x, y) = pair(self.attr(id, "stdDeviation").unwrap_or("0"))?;
                let (sx, sy) = scales(units);
                match (x * sx, y * sy) {
                    (x, y) if x.max(y) <= SHARP => Step::Cut(of("in")),
                    by => Step::Blur(of("in"), by),
                }
            }
            "feMorphology" => {
                let (x, y) = pair(self.attr(id, "radius").unwrap_or("0"))?;
                let (sx, sy) = scales(units);
                let whole = |v: f32| (v.max(0.0) + 0.5).floor().min(WIDEST_SPREAD) as u32;
                let grows = self.attr(id, "operator") == Some("dilate");
                match [x * sx, y * sy].map(whole) {
                    [0, 0] => Step::Cut(of("in")),
                    by => Step::Spread(of("in"), by, grows),
                }
            }
            "feBlend" => {
                let by = Mix::mode(self.attr(id, "mode").unwrap_or("normal"))?;
                match (of("in"), of("in2")) {
                    (above, below) if is_clear(below) => Step::Cut(above),
                    (above, below) if is_clear(above) => Step::Cut(below),
                    (above, below) => Step::Mix(above, below, by),
                }
            }
            "feComposite" => {
                let by = match self.attr(id, "operator") {
                    Some("in") => Mix::In,
                    Some("out") => Mix::Out,
                    Some("atop") => Mix::Atop,
                    Some("xor") => Mix::Xor,
                    Some("lighter") => Mix::Lighter,
                    Some("arithmetic") => {
                        let [a, b, c, d] =
                            ["k1", "k2", "k3", "k4"].map(|k| self.number(id, k, 0.0));
                        Mix::Arithmetic([a?, b?, c?, d?])
                    }
                    _ => Mix::Normal,
                };
                Step::Mix(of("in"), of("in2"), by)
            }
            "feMerge" => {
                let tree = &self.svg.tree;
                let nodes = tree.children(id).iter();
                let nodes = nodes.filter(|&&k| tree.name(k) == Some("feMergeNode"));
                Step::Stack(nodes.map(|&k| names.get(self.attr(k, "in"))).collect())
            }
            _ => return None,
        })
    }

    fn number(&self, id: NodeId, name: &str, own: f32) -> Option<f32> {
        match self.attr(id, name) {
            Some(v) => style::number(v),
            None => Some(own),
        }
    }

    fn shift(&self, id: NodeId, units: Transform, own: f32) -> Option<(f32, f32)> {
        let (x, y) = (self.number(id, "dx", own)?, self.number(id, "dy", own)?);
        let by = (x * units.sx + y * units.kx, x * units.ky + y * units.sy);
        (by.0.abs() <= FARTHEST && by.1.abs() <= FARTHEST).then_some(by)
    }

    fn shadow(
        &self,
        id: NodeId,
        units: Transform,
        of: usize,
        parts: &mut Vec<Part>,
        linear: bool,
    ) -> Option<Step> {
        let by = self.shift(id, units, 2.0)?;
        let (x, y) = pair(self.attr(id, "stdDeviation").unwrap_or("2"))?;
        let (sx, sy) = scales(units);
        let mut color = self.flood(id)?;
        if linear {
            let [r, g, b, _] = &mut color;
            [r, g, b]
                .into_iter()
                .for_each(|v| *v = mix::rounded(noise::straight(*v)));
        }
        let around = parts[of].around;
        let first = parts.len();
        for step in [
            Step::Blur(of, (x * sx, y * sy)),
            Step::Colors(first, Box::new(mix::tint(color))),
            Step::Move(first + 1, by, true),
        ] {
            parts.push(Part {
                step,
                linear,
                around,
                region: None,
            });
        }
        Some(Step::Stack(vec![first + 2, of]))
    }

    fn flood(&self, id: NodeId) -> Option<[f32; 4]> {
        let color = match self.svg.value(id, "flood-color") {
            Some(v) if v.eq_ignore_ascii_case("currentcolor") => return None,
            Some(v) => color::read(v).color()?,
            None => Rgba::BLACK.into(),
        };
        let opacity = self.svg.value(id, "flood-opacity");
        let opacity = opacity.and_then(style::opacity).unwrap_or(1.0);
        let [r, g, b] = color.srgb;
        Some([r, g, b, color.alpha * opacity])
    }
}
