use super::canvas::Canvas;
use super::draw::{Done, Renderer};
use super::{noise, style};
use crate::github::html::NodeId;
use crate::paint::ImageError;
use tiny_skia::{Point, Rect, Transform};

pub(super) struct Filter {
    kind: Kind,
    linear: bool,
    region: [i64; 4],
}

#[derive(Clone, Copy)]
enum Kind {
    Blur(f32, f32),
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
    pub fn margin(&self) -> u32 {
        match self.kind {
            Kind::Shake(Shake { reach: (x, y), .. }) => (x.max(y) / 2.0).ceil() as u32 + 1,
            _ => 0,
        }
    }
}

impl Renderer<'_> {
    pub(super) fn filter(
        &mut self,
        id: NodeId,
        bbox: Option<Rect>,
        ctm: Transform,
    ) -> Result<Option<Filter>, ImageError> {
        let Some(mut filter) = self.chain(id, bbox, ctm) else {
            return Ok(None);
        };
        let svg = self.svg;
        for &part in svg.tree.children(id) {
            if svg.tree.name(part).is_some() {
                filter.linear &= self.linear(part)?;
            }
        }
        let known = filter.linear || matches!(filter.kind, Kind::Blur(..));
        Ok(known.then_some(filter))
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
        let r = self.region(id, "filterUnits", ctm, bbox, 16.0)?;
        Some(Filter {
            kind,
            linear: true,
            region: [
                r.left().floor() as i64,
                r.top().floor() as i64,
                r.right().ceil() as i64,
                r.bottom().ceil() as i64,
            ],
        })
    }

    fn kind(&self, id: NodeId, space: Transform) -> Option<Kind> {
        let tree = &self.svg.tree;
        let elements = |id: NodeId| {
            let children = tree.children(id).iter().copied();
            children.filter(|&k| tree.name(k).is_some())
        };
        let parts: Vec<NodeId> = elements(id).take(3).collect();
        let names: Vec<&str> = parts.iter().filter_map(|&k| tree.name(k)).collect();
        let of_source =
            |k: NodeId, name: &str| matches!(self.attr(k, name), None | Some("SourceGraphic"));
        let linked = |k: NodeId, name: &str| {
            let result = self.attr(parts[0], "result");
            result.is_some() && self.attr(k, name) == result
        };
        let plain = parts.iter().all(|&k| {
            let mut sub = ["x", "y", "width", "height"].iter();
            sub.all(|name| self.attr(k, name).is_none())
        });
        match (&names[..], &parts[..]) {
            (["feGaussianBlur"], &[blur]) if of_source(blur, "in") => {
                let (x, y) = self.deviation(blur, space)?;
                Some(Kind::Blur(x, y))
            }
            (["feGaussianBlur", "feMerge"], &[blur, merge]) if plain && of_source(blur, "in") => {
                let nodes: Vec<NodeId> = elements(merge).take(3).collect();
                let &[below, above] = &nodes[..] else {
                    return None;
                };
                let source = self.attr(above, "in") == Some("SourceGraphic");
                let (x, y) = self.deviation(blur, space)?;
                (linked(below, "in") && source).then_some(Kind::Glow(x, y))
            }
            (["feTurbulence", "feDisplacementMap"], &[noise, map])
                if plain && of_source(map, "in") && linked(map, "in2") =>
            {
                self.shake(noise, map, space).map(Kind::Shake)
            }
            _ => None,
        }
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

    pub(super) fn filtered(&mut self, filter: &Filter, layer: &mut Canvas) -> Done {
        let linear = filter.linear && !matches!(filter.kind, Kind::Shake(_));
        if linear {
            self.budget.spend(layer.bytes() / 4)?;
            layer.each(noise::linear);
        }
        match filter.kind {
            Kind::Blur(x, y) => layer.blur(x, y, filter.region, self.budget)?,
            Kind::Glow(x, y) => {
                let source = layer.copy(self.budget)?;
                layer.blur(x, y, filter.region, self.budget)?;
                layer.composite(&source, 255);
                self.budget.release(source.bytes());
            }
            Kind::Shake(shake) => {
                let moved = |x: i64, y: i64| {
                    let mut at = Point::from_xy(x as f32 + 0.5, y as f32 + 0.5);
                    shake.to_user.map_point(&mut at);
                    let (fx, fy) = shake.frequency;
                    let noise = noise::fractal((at.x + 0.5) * fx, (at.y + 0.5) * fy);
                    let [dx, dy] = shake.channels.map(|k| noise[k] - 0.5);
                    (
                        (x as f32 + 0.5 + dx * shake.reach.0).floor() as i64,
                        (y as f32 + 0.5 + dy * shake.reach.1).floor() as i64,
                    )
                };
                layer.displace(filter.margin(), self.budget, moved)?;
                layer.each(|p| noise::encoded(noise::linear(p)));
            }
        }
        if linear {
            layer.each(noise::encoded);
        }
        layer.keep(filter.region);
        Ok(())
    }
}

fn pair(value: &str) -> Option<(f32, f32)> {
    match style::numbers(value)?[..] {
        [both] => Some((both, both)),
        [x, y] => Some((x, y)),
        _ => None,
    }
}
