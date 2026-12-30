use super::canvas::{levels, rect_path, Canvas, Region, Shade, Source, WIDEST};
use super::draw::{mapped, Renderer};
use super::transform::Space;
use super::{layer, noise, style};
use crate::github::html::NodeId;
use crate::paint::{images, ImageError};
use tiny_skia::{FillRule, Point, Rect, Transform};

const SAMPLE_WORK: u64 = 8;
const LAYER_SIDE: u32 = 2_048;
const SHARP: f32 = 0.03;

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
    linear: bool,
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
        let color = images::bilinear(texel, (column, p.x), (row, p.y));
        let [r, g, b, a] = color;
        if !self.linear || a <= 0.0 {
            return color;
        }
        let [r, g, b] = [r, g, b].map(|c| noise::curve(c / a) * a);
        [r, g, b, a]
    }
}

#[derive(Clone, Copy)]
enum Kind {
    Keep,
    Blur(f32, f32),
    Layer(f32, f32),
    Glow(f32, f32),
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

    pub fn source(&self, shown: Region, drawn: Option<Option<Rect>>) -> Region {
        let ctm = self.space.rounded();
        let drawn =
            drawn.map(|area| area.map_or(Region::default(), |area| layer::pixels(area, ctm)));
        match self.kind {
            Kind::Keep => {
                let shown = shown.shared(&self.region);
                drawn.map_or(shown, |drawn| drawn.shared(&shown))
            }
            Kind::Blur(x, y) | Kind::Glow(x, y) | Kind::Layer(x, y) => {
                let (shown, drawn) = match &self.turn {
                    Some(turn) => (turn.source(shown), drawn.map(|drawn| drawn.wider(1, 1))),
                    None => (shown, drawn),
                };
                let [x, y] = [x, y].map(|sigma| (3.0 * sigma.min(WIDEST)).ceil() as u32);
                let shown = shown.shared(&self.region);
                let at = match drawn {
                    Some(drawn) => drawn.blurred_in(shown, x, y),
                    None => shown.wider(x, y),
                };
                match self.kind {
                    Kind::Layer(..) => at.shared(&self.region),
                    _ => at,
                }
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
        bbox: Option<Rect>,
        space: Space,
        share: (f32, f32),
    ) -> Result<Option<Filter>, ImageError> {
        let parts: Vec<NodeId> = self.primitives(id).collect();
        if parts.is_empty() || self.is_flat(id, bbox) {
            return Ok(Some(Filter {
                kind: Kind::Keep,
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
        let Some(mut filter) = self.chain(id, bbox, space) else {
            return Ok(None);
        };
        if matches!(filter.kind, Kind::Keep) {
            filter.linear = false;
            return Ok(Some(filter));
        }
        if turn.is_some() && matches!(filter.kind, Kind::Shake(_)) {
            return Ok(None);
        }
        filter.turn = turn;
        let blurs = matches!(filter.kind, Kind::Blur(..) | Kind::Layer(..));
        let first = if blurs { parts.len() - 1 } else { 0 };
        for &part in &parts[first..] {
            filter.linear &= self.linear(part)?;
        }
        let known = filter.linear || blurs;
        filter.linear &= !matches!(filter.kind, Kind::Blur(x, y) if x.max(y) <= SHARP);
        Ok(known.then_some(filter))
    }

    fn primitives(&self, id: NodeId) -> impl Iterator<Item = NodeId> + use<'_> {
        let tree = &self.svg.tree;
        let children = tree.children(id).iter().copied();
        children.filter(|&k| tree.name(k).is_some_and(|name| name.starts_with("fe")))
    }

    fn is_flat(&self, id: NodeId, bbox: Option<Rect>) -> bool {
        let flat = |side| {
            let side = self.attr(id, side);
            side.and_then(|v| style::length(v, 16.0, 1.0))
                .is_some_and(|v| v <= 0.0)
        };
        let of_box = self.attr(id, "filterUnits") != Some("userSpaceOnUse");
        let flat_box = bbox.is_some_and(|b| b.width() <= 0.0 || b.height() <= 0.0);
        flat("width") || flat("height") || (of_box && flat_box)
    }

    fn linear(&mut self, id: NodeId) -> Result<bool, ImageError> {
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

    fn chain(&self, id: NodeId, bbox: Option<Rect>, space: Space) -> Option<Filter> {
        let ctm = space.rounded();
        let units = match self.attr(id, "primitiveUnits") {
            Some("objectBoundingBox") => {
                let b = bbox?;
                let (w, h) = (b.width(), b.height());
                ctm.pre_concat(Transform::from_row(w, 0.0, 0.0, h, b.x(), b.y()))
            }
            _ => ctm,
        };
        let kind = self.kind(id, units)?;
        let own = self.user_region(id, "filterUnits", bbox, 16.0)?;
        let turned = ctm.has_skew() && (ctm.sx != 0.0 || ctm.sy != 0.0);
        Some(Filter {
            kind,
            linear: true,
            region: Region::around(&mapped(own, ctm)?),
            space,
            turn: None,
            turned: turned.then_some(own),
        })
    }

    fn kind(&self, id: NodeId, space: Transform) -> Option<Kind> {
        let tree = &self.svg.tree;
        let parts: Vec<NodeId> = self.primitives(id).take(4).collect();
        let names: Vec<&str> = parts.iter().filter_map(|&k| tree.name(k)).collect();
        let of_source =
            |k: NodeId, name: &str| matches!(self.attr(k, name), None | Some("SourceGraphic"));
        let linked = |k: NodeId, name: &str, to: NodeId| {
            let result = self.attr(to, "result");
            result.is_some() && self.attr(k, name) == result
        };
        let follows =
            |k: NodeId, name: &str, to: NodeId| self.attr(k, name).is_none() || linked(k, name, to);
        let clear = |k: NodeId| {
            let opacity = self.svg.value(k, "flood-opacity");
            opacity.and_then(style::opacity) == Some(0.0)
        };
        let plain = parts.iter().all(|&k| self.has_no_box(k));
        match (&names[..], &parts[..]) {
            (["feGaussianBlur"], &[blur]) if of_source(blur, "in") => {
                let (x, y) = self.deviation(blur, space)?;
                Some(Kind::Blur(x, y))
            }
            (["feFlood", "feBlend", "feGaussianBlur"], &[flood, blend, blur])
                if plain
                    && clear(flood)
                    && matches!(self.attr(blend, "mode"), None | Some("normal"))
                    && self.attr(blend, "in") == Some("SourceGraphic")
                    && follows(blend, "in2", flood)
                    && follows(blur, "in", blend) =>
            {
                let (x, y) = self.deviation(blur, space)?;
                Some(Kind::Layer(x, y))
            }
            (["feGaussianBlur", "feMerge"], &[blur, merge]) if plain && of_source(blur, "in") => {
                let nodes: Vec<NodeId> = self.primitives(merge).take(3).collect();
                let &[below, above] = &nodes[..] else {
                    return None;
                };
                let source = self.attr(above, "in") == Some("SourceGraphic");
                let (x, y) = self.deviation(blur, space)?;
                (linked(below, "in", blur) && source).then_some(Kind::Glow(x, y))
            }
            (["feTurbulence", "feDisplacementMap"], &[noise, map])
                if plain && of_source(map, "in") && linked(map, "in2", noise) =>
            {
                self.shake(noise, map, space).map(Kind::Shake)
            }
            _ if self.primitives(id).all(|k| self.keeps_colors(k)) => Some(Kind::Keep),
            _ => None,
        }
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

    fn deviation(&self, blur: NodeId, space: Transform) -> Option<(f32, f32)> {
        let (x, y) = pair(self.attr(blur, "stdDeviation").unwrap_or("0"))?;
        let (sx, sy) = scales(space);
        Some((x * sx, y * sy))
    }

    fn shake(&self, noise: NodeId, map: NodeId, space: Transform) -> Option<Shake> {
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
        at: Region,
        shown: Region,
    ) -> Result<(Region, Option<Shade>), ImageError> {
        let linear = filter.linear && !matches!(filter.kind, Kind::Shake(_));
        if linear {
            self.budget.spend(layer.bytes() / 4)?;
            layer.each(noise::linear);
        }
        let at = match filter.kind {
            Kind::Keep => at,
            Kind::Blur(x, y) | Kind::Layer(x, y) => {
                layer.blur(x, y, self.budget)?;
                at
            }
            Kind::Glow(x, y) => {
                let source = layer.copy(self.budget)?;
                layer.blur(x, y, self.budget)?;
                layer.composite(&source, &source.whole(), 255, None);
                self.budget.release(source.bytes());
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
                layer.each(noise::linear);
                shown
            }
        };
        if let Some(turn) = &filter.turn {
            let at = self.turned(filter, turn, layer, (at, shown))?;
            return Ok((at, Some(levels)));
        }
        layer.keep(&filter.region.moved(-at.left, -at.top));
        let shaken = matches!(filter.kind, Kind::Shake(_));
        Ok((at, (linear || shaken).then_some(noise::encoded)))
    }

    fn turned(
        &mut self,
        filter: &Filter,
        turn: &Turn,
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
                linear: filter.linear,
            };
            self.budget.spend(SAMPLE_WORK * out.area())?;
            drawn.fill(&path, FillRule::Winding, false, None, &source, self.budget)?;
        }
        self.budget.release(layer.bytes());
        *layer = drawn;
        Ok(out)
    }
}

fn scales(space: Transform) -> (f32, f32) {
    let Transform { sx, ky, kx, sy, .. } = space;
    ((sx * sx + ky * ky).sqrt(), (kx * kx + sy * sy).sqrt())
}

fn pair(value: &str) -> Option<(f32, f32)> {
    match style::numbers(value)?[..] {
        [both] => Some((both, both)),
        [x, y] => Some((x, y)),
        _ => None,
    }
}
