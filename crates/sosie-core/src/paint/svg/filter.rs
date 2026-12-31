use super::bounds::Bounds;
use super::canvas::{rect_path, Canvas, Region, Source};
use super::draw::{mapped, Renderer};
use super::graph::Graph;
use super::mix::{Hue, Tone};
use super::transform::Space;
use super::{layer, noise, style};
use crate::github::html::NodeId;
use crate::paint::{images, ImageError};
use tiny_skia::{FillRule, Point, Rect, Transform};

const SAMPLE_WORK: u64 = 8;
const LAYER_SIDE: u32 = 2_048;
pub(super) const SHARP: f32 = 0.03;

pub(super) struct Filter {
    kind: Kind,
    linear: bool,
    region: Region,
    pub space: Space,
    turn: Option<Turn>,
    pub turned: Option<Rect>,
}

struct Turn {
    out: Transform,
    back: Transform,
}

impl Turn {
    fn split(ctm: Transform, (x, y): (f32, f32)) -> Option<(Space, Turn)> {
        let (sx, sy) = scales(ctm);
        let (sx, sy) = (sx * x, sy * y);
        let out = ctm.pre_scale(1.0 / sx, 1.0 / sy);
        let back = out.invert().filter(|_| ctm.has_skew())?;
        let scale = Transform::from_scale(sx, sy);
        Some((scale.into(), Turn { out, back }))
    }

    fn source(&self, shown: Region) -> Region {
        let around = shown.rect().and_then(|shown| mapped(shown, self.back));
        around.map_or(Region::default(), |r| Region::around(&r).wider(1, 1))
    }
}

struct Turned<'c> {
    layer: &'c Canvas,
    frame: Region,
    back: Transform,
    tone: Tone,
    rest: Option<(f32, f32)>,
}

impl Source for Turned<'_> {
    fn at(&self, x: f32, y: f32) -> [f32; 4] {
        let mut p = Point::from_xy(x, y);
        self.back.map_point(&mut p);
        let within = |v: f32, from: i64, side: u32| {
            (v as i64).clamp(from, from + i64::from(side) - 1) as u32
        };
        let texels = self.layer.px.as_chunks::<4>().0;
        let texel = |x: u32, y: u32| texels[y as usize * self.layer.w as usize + x as usize];
        let column = |v| within(v, self.frame.left, self.frame.w);
        let row = |v| within(v, self.frame.top, self.frame.h);
        self.tone.shown(match self.rest {
            Some((dx, dy)) => {
                let (x, y) = ((p.x - dx).floor(), (p.y - dy).floor());
                texel(column(x), row(y)).map(f32::from)
            }
            None => images::bilinear(texel, (column, p.x), (row, p.y)),
        })
    }
}

enum Kind {
    Graph(Graph),
    Shake(Shake),
}

#[derive(Clone, Copy)]
struct Shake {
    reach: (f32, f32),
    frequency: (f32, f32),
    channels: [usize; 2],
    to_user: Transform,
}

impl Filter {
    pub fn share_of(&self, at: Region, shown: Region) -> Option<(f32, f32)> {
        let most = LAYER_SIDE.max(shown.w.max(shown.h).saturating_mul(2));
        let too_large = self.turn.is_some() && at.w.max(at.h) > most;
        let share = |side: u32| most.min(side) as f32 / side as f32;
        too_large.then(|| (share(at.w), share(at.h)))
    }

    fn drawn(&self, drawn: Option<Option<Rect>>) -> Option<Region> {
        let ctm = self.space.rounded();
        drawn.map(|area| area.map_or(Region::default(), |area| layer::pixels(area, ctm)))
    }

    pub fn is_turned(&self) -> bool {
        self.turn.is_some()
    }

    pub fn source(&self, shown: Region, drawn: Option<Option<Rect>>) -> Region {
        let drawn = self.drawn(drawn);
        match &self.kind {
            Kind::Graph(graph) => {
                let (shown, drawn) = match &self.turn {
                    Some(turn) => (turn.source(shown), drawn.map(|drawn| drawn.wider(1, 1))),
                    None => (shown, drawn),
                };
                graph.source(shown, drawn)
            }
            Kind::Shake(shake) => {
                let [x, y] = shake.margin();
                shown.wider(x, y)
            }
        }
    }
}

impl Shake {
    fn margin(&self) -> [u32; 2] {
        [self.reach.0, self.reach.1].map(|reach| (reach / 2.0).ceil() as u32)
    }
}

impl Renderer<'_> {
    pub(super) fn filter(
        &mut self,
        id: NodeId,
        bbox: Option<Bounds>,
        space: Space,
        share: (f32, f32),
    ) -> Result<Option<Filter>, ImageError> {
        let parts: Vec<NodeId> = self.primitives(id).collect();
        if parts.is_empty() || self.is_flat(id, bbox) {
            return Ok(Some(Filter {
                kind: Kind::Graph(Graph::source_in(Region::default())),
                linear: false,
                region: Region::default(),
                space: space.settled(),
                turn: None,
                turned: None,
            }));
        }
        let split = Turn::split(space.rounded(), share);
        let split = split.filter(|_| !parts.iter().all(|&k| self.keeps_colors(k)));
        let (space, turn) = match split {
            Some((space, turn)) => (space, Some(turn)),
            None => (space.settled(), None),
        };
        let ctm = space.rounded();
        let Some(own) = self.user_region(id, "filterUnits", bbox, 16.0) else {
            return Ok(None);
        };
        let boxed = self.attr(id, "primitiveUnits") == Some("objectBoundingBox");
        let units = match (boxed, bbox) {
            (false, _) => ctm,
            (true, Some(bbox)) => ctm.pre_concat(bbox.units().into()),
            (true, None) => return Ok(None),
        };
        let shake = self.shake(&parts, units);
        let kind = match shake {
            Some(_) if turn.is_some() => return Ok(None),
            Some(shake) => {
                for &part in &parts {
                    if !self.linear(part)? {
                        return Ok(None);
                    }
                }
                Kind::Shake(shake)
            }
            None => match self.graph(&parts, (units, bbox.filter(|_| boxed)), own, ctm)? {
                Some(graph) => Kind::Graph(graph),
                None => return Ok(None),
            },
        };
        let Some(region) = mapped(own, ctm) else {
            return Ok(None);
        };
        let (linear, region) = match &kind {
            Kind::Graph(graph) => {
                let last = graph.last();
                let region = last.region.unwrap_or(Region::around(&region));
                (last.linear, region)
            }
            Kind::Shake(_) => (true, Region::around(&region)),
        };
        let turned = ctm.has_skew() && (ctm.sx != 0.0 || ctm.sy != 0.0);
        Ok(Some(Filter {
            kind,
            linear,
            region,
            space,
            turn,
            turned: turned.then_some(own),
        }))
    }

    fn primitives(&self, id: NodeId) -> impl Iterator<Item = NodeId> + use<'_> {
        let tree = &self.svg.tree;
        let children = tree.children(id).iter().copied();
        children.filter(|&k| tree.name(k).is_some_and(|name| name.starts_with("fe")))
    }

    fn is_flat(&self, id: NodeId, bbox: Option<Bounds>) -> bool {
        let flat = |side| {
            let side = self.attr(id, side);
            side.and_then(|v| style::length(v, 16.0, 1.0))
                .is_some_and(|v| v <= 0.0)
        };
        let of_box = self.attr(id, "filterUnits") != Some("userSpaceOnUse");
        let flat_box = bbox.is_some_and(|b| b.is_flat());
        flat("width") || flat("height") || (of_box && flat_box)
    }

    pub(super) fn linear(&mut self, id: NodeId) -> Result<bool, ImageError> {
        let mut at = Some(id);
        while let Some(id) = at {
            self.budget.spend(self.svg.weight(id))?;
            let space = self.svg.value(id, "color-interpolation-filters");
            match space.unwrap_or_default().to_ascii_lowercase().as_str() {
                "auto" | "srgb" => return Ok(false),
                "initial" | "linearrgb" => return Ok(true),
                _ => at = self.svg.tree.parent(id),
            }
        }
        Ok(true)
    }

    fn has_no_box(&self, part: NodeId) -> bool {
        let mut sub = ["x", "y", "width", "height"].iter();
        sub.all(|name| self.attr(part, name).is_none())
    }

    fn keeps_colors(&self, part: NodeId) -> bool {
        let values = self.attr(part, "values").and_then(style::numbers);
        let identity = (0..20).map(|i| f32::from(u8::from(i % 6 == 0)));
        self.has_no_box(part)
            && self.svg.tree.name(part) == Some("feColorMatrix")
            && matches!(self.attr(part, "type"), None | Some("matrix"))
            && values.is_none_or(|v| v.into_iter().eq(identity))
    }

    fn shake(&self, parts: &[NodeId], space: Transform) -> Option<Shake> {
        let &[noise, map] = parts else {
            return None;
        };
        let named = |id: NodeId, name: &str| self.svg.tree.name(id) == Some(name);
        let result = self.attr(noise, "result");
        let of_source = matches!(self.attr(map, "in"), None | Some("SourceGraphic"));
        let linked = result.is_some() && self.attr(map, "in2") == result;
        let plain = parts.iter().all(|&part| self.has_no_box(part));
        let chain = named(noise, "feTurbulence") && named(map, "feDisplacementMap");
        (chain && plain && of_source && linked).then_some(())?;
        let is = |name: &str, default: &str| {
            let value = self.attr(noise, name).unwrap_or(default);
            value.trim() == default
        };
        let known = self.attr(noise, "type") == Some("fractalNoise")
            && is("numOctaves", "1")
            && is("seed", "0")
            && is("stitchTiles", "noStitch");
        let upright = space.kx == 0.0 && space.ky == 0.0 && space.sx > 0.0 && space.sy > 0.0;
        let scale = style::number(self.attr(map, "scale")?)?;
        let channel = |name| match self.attr(map, name) {
            Some("R") => Some(0),
            Some("G") => Some(1),
            Some("B") => Some(2),
            _ => None,
        };
        let channels = [channel("xChannelSelector")?, channel("yChannelSelector")?];
        let frequency = pair(self.attr(noise, "baseFrequency")?)?;
        let reach = (scale * space.sx, scale * space.sy);
        let near = (0.0..=32.0).contains(&reach.0) && (0.0..=32.0).contains(&reach.1);
        let waves = frequency.0 >= 0.0 && frequency.1 >= 0.0;
        (known && upright && near && waves).then_some(Shake {
            reach,
            frequency,
            channels,
            to_user: space.invert()?,
        })
    }

    pub(super) fn filtered(
        &mut self,
        filter: &Filter,
        layer: &mut Canvas,
        (at, shown): (Region, Region),
        drawn: Option<Option<Rect>>,
    ) -> Result<(Region, Tone), ImageError> {
        let drawn = filter.drawn(drawn);
        let (mut tone, mut rest) = (Tone::default(), None);
        let at = match &filter.kind {
            Kind::Graph(graph) => {
                let blank = Canvas::reserve(0, 0, self.budget)?;
                let source = std::mem::replace(layer, blank);
                let edges = drawn.filter(|_| !filter.is_turned());
                let drawn = graph.draw(source, (at, edges), self.budget)?;
                (*layer, tone, rest) = (drawn.canvas, drawn.tone, drawn.rest);
                at
            }
            Kind::Shake(shake) => {
                let moved = |x: i64, y: i64| {
                    let (x, y) = ((x + shown.left) as f32, (y + shown.top) as f32);
                    let mut at = Point::from_xy(x + 0.5, y + 0.5);
                    shake.to_user.map_point(&mut at);
                    let (fx, fy) = shake.frequency;
                    let noise = noise::fractal((at.x + 0.5) * fx, (at.y + 0.5) * fy);
                    let [dx, dy] = shake.channels.map(|k| noise[k] - 0.5);
                    (
                        (x + 0.5 + dx * shake.reach.0).floor() as i64 - shown.left,
                        (y + 0.5 + dy * shake.reach.1).floor() as i64 - shown.top,
                    )
                };
                layer.displace(shake.margin(), self.budget, moved)?;
                layer.each(|p| noise::linear(p).map(|v| v.round() as u8));
                shown
            }
        };
        if filter.linear {
            tone.then(Hue::Encoded);
        }
        if let Some(turn) = &filter.turn {
            let at = self.turned(filter, (turn, tone, rest), layer, (at, shown))?;
            return Ok((at, Tone::default()));
        }
        layer.keep(&filter.region.moved(-at.left, -at.top));
        Ok((at, tone))
    }

    fn turned(
        &mut self,
        filter: &Filter,
        (turn, tone, rest): (&Turn, Tone, Option<(f32, f32)>),
        layer: &mut Canvas,
        (at, shown): (Region, Region),
    ) -> Result<Region, ImageError> {
        let frame = at.shared(&filter.region);
        let path = frame.rect().and_then(|r| rect_path(r).transform(turn.out));
        let reach = path.as_ref().map(|path| Region::around(&path.bounds()));
        let out = reach.unwrap_or_default().shared(&shown);
        let mut drawn = Canvas::reserve(out.w, out.h, self.budget)?;
        let (left, top) = (out.left as f32, out.top as f32);
        if let Some(path) = path.and_then(|path| path.moved(-left, -top)) {
            let source = Turned {
                layer,
                frame: frame.moved(-at.left, -at.top),
                back: turn
                    .back
                    .pre_translate(left, top)
                    .post_translate(-at.left as f32, -at.top as f32),
                tone,
                rest,
            };
            self.budget.spend(SAMPLE_WORK * out.area())?;
            drawn.fill(&path, FillRule::Winding, false, None, &source, self.budget)?;
        }
        self.budget.release(layer.bytes());
        *layer = drawn;
        Ok(out)
    }
}

pub(super) fn scales(space: Transform) -> (f32, f32) {
    let Transform { sx, ky, kx, sy, .. } = space;
    ((sx * sx + ky * ky).sqrt(), (kx * kx + sy * sy).sqrt())
}

pub(super) fn pair(value: &str) -> Option<(f32, f32)> {
    match style::numbers(value)?[..] {
        [both] => Some((both, both)),
        [x, y] => Some((x, y)),
        _ => None,
    }
}
