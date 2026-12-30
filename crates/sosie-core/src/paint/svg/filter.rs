use super::canvas::{Canvas, Region, WIDEST};
use super::draw::{mapped, Renderer};
use super::{noise, style};
use crate::github::html::NodeId;
use crate::paint::ImageError;
use tiny_skia::{Point, Rect, Transform};

pub(super) struct Filter {
    kind: Kind,
    linear: bool,
    region: Region,
    pub turned: Option<Rect>,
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
    pub fn source(&self, shown: Region, drawn: Option<Region>) -> Region {
        match self.kind {
            Kind::Keep => {
                let shown = shown.shared(&self.region);
                drawn.map_or(shown, |drawn| drawn.shared(&shown))
            }
            Kind::Blur(x, y) | Kind::Glow(x, y) | Kind::Layer(x, y) => {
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
        ctm: Transform,
    ) -> Result<Option<Filter>, ImageError> {
        let parts: Vec<NodeId> = self.primitives(id).collect();
        if parts.is_empty() || self.is_flat(id, bbox) {
            return Ok(Some(Filter {
                kind: Kind::Keep,
                linear: false,
                region: Region::default(),
                turned: None,
            }));
        }
        let Some(mut filter) = self.chain(id, bbox, ctm) else {
            return Ok(None);
        };
        if matches!(filter.kind, Kind::Keep) {
            filter.linear = false;
            return Ok(Some(filter));
        }
        let blurs = matches!(filter.kind, Kind::Blur(..) | Kind::Layer(..));
        let first = if blurs { parts.len() - 1 } else { 0 };
        for &part in &parts[first..] {
            filter.linear &= self.linear(part)?;
        }
        let known = filter.linear || blurs;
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

    fn chain(&self, id: NodeId, bbox: Option<Rect>, ctm: Transform) -> Option<Filter> {
        let space = match self.attr(id, "primitiveUnits") {
            Some("objectBoundingBox") => {
                let b = bbox?;
                let (w, h) = (b.width(), b.height());
                ctm.pre_concat(Transform::from_row(w, 0.0, 0.0, h, b.x(), b.y()))
            }
            _ => ctm,
        };
        let kind = self.kind(id, space)?;
        let own = self.user_region(id, "filterUnits", bbox, 16.0)?;
        let turned = ctm.has_skew() && (ctm.sx != 0.0 || ctm.sy != 0.0);
        Some(Filter {
            kind,
            linear: true,
            region: Region::around(&mapped(own, ctm)?),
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
        let whole = |k: NodeId| {
            let mut sub = ["x", "y", "width", "height"].iter();
            sub.all(|name| self.attr(k, name).is_none())
        };
        let plain = parts.iter().all(|&k| whole(k));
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
            _ if self
                .primitives(id)
                .all(|k| whole(k) && self.keeps_colors(k)) =>
            {
                Some(Kind::Keep)
            }
            _ => None,
        }
    }

    fn keeps_colors(&self, part: NodeId) -> bool {
        let values = self.attr(part, "values").and_then(style::numbers);
        let identity = (0..20).map(|i| f32::from(u8::from(i % 6 == 0)));
        self.svg.tree.name(part) == Some("feColorMatrix")
            && matches!(self.attr(part, "type"), None | Some("matrix"))
            && values.is_none_or(|v| v.into_iter().eq(identity))
    }

    fn deviation(&self, blur: NodeId, space: Transform) -> Option<(f32, f32)> {
        let (x, y) = pair(self.attr(blur, "stdDeviation").unwrap_or("0"))?;
        let (sx, sy) = space.get_scale();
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
    ) -> Result<Region, ImageError> {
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
                layer.composite(&source, &source.whole(), 255);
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
                layer.each(|p| noise::encoded(noise::linear(p)));
                shown
            }
        };
        if linear {
            layer.each(noise::encoded);
        }
        layer.keep(&filter.region.moved(-at.left, -at.top));
        Ok(at)
    }
}

fn pair(value: &str) -> Option<(f32, f32)> {
    match style::numbers(value)?[..] {
        [both] => Some((both, both)),
        [x, y] => Some((x, y)),
        _ => None,
    }
}
