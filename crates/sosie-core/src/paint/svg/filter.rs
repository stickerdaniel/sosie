use super::canvas::{Canvas, Region};
use super::draw::{mapped, Renderer};
use super::{color, noise, style};
use crate::color::Rgba;
use crate::github::html::NodeId;
use crate::paint::ImageError;
use std::collections::HashMap;
use tiny_skia::{Point, Rect, Transform};

pub(super) struct Filter {
    kind: Kind,
    region: Region,
}

enum Kind {
    Steps(Steps),
    Shake(Shake),
}

#[derive(Default)]
struct Steps {
    list: Vec<Step>,
    spill: [u32; 2],
}

struct Step {
    act: Act,
    inputs: Vec<Input>,
    linear: bool,
    cut: bool,
    reach: [u32; 2],
}

#[derive(Clone, Copy)]
enum Input {
    Source,
    Alpha,
    Step(usize),
}

enum Act {
    Blur(f32, f32),
    Fill([u8; 4]),
    Matrix([f32; 20]),
    Merge,
    Mix(Mix),
    Shift(f32, f32),
}

#[derive(Clone, Copy)]
enum Mix {
    In,
    Out,
    Atop,
    Xor,
    Lighter,
    Arithmetic([f32; 4]),
}

#[derive(Clone, Copy)]
struct Shake {
    reach: (f32, f32),
    frequency: (f32, f32),
    channels: [usize; 2],
    to_user: Transform,
}

impl Filter {
    pub fn source(&self, shown: Region, whole: Region) -> Region {
        match &self.kind {
            Kind::Steps(steps) => {
                let region = self.region.wider(steps.spill[0], steps.spill[1]);
                let [x, y] = steps.list.last().map_or([0; 2], |step| step.reach);
                shown.wider(x, y).shared(&region).shared(&whole)
            }
            Kind::Shake(shake) => {
                let [x, y] = shake.margin();
                shown.wider(x, y)
            }
        }
    }
}

impl Act {
    fn margin(&self) -> [u32; 2] {
        match *self {
            Act::Blur(x, y) => [x, y].map(|sigma| (3.0 * sigma).ceil() as u32),
            Act::Shift(x, y) => [x, y].map(|far| far.abs().ceil() as u32),
            _ => [0; 2],
        }
    }
}

impl Steps {
    fn add(&mut self, act: Act, inputs: Vec<Input>, linear: bool, cut: bool) -> Input {
        let own = act.margin();
        let far = |k: usize, all: bool| {
            let steps = inputs.iter().filter_map(|&input| match input {
                Input::Step(i) => Some(&self.list[i]),
                _ => None,
            });
            let steps = steps.filter(|step| all || !step.cut);
            let far = steps.map(|step| step.reach[k]).max();
            far.unwrap_or(0).saturating_add(own[k])
        };
        let reach = [far(0, true), far(1, true)];
        if !cut {
            self.spill = [0, 1].map(|k| self.spill[k].max(far(k, false)));
        }
        self.list.push(Step {
            act,
            inputs,
            linear,
            cut,
            reach,
        });
        Input::Step(self.list.len() - 1)
    }

    fn uses(&self) -> Vec<usize> {
        let mut uses = vec![0; self.list.len() + 1];
        if let Some(last) = uses.last_mut() {
            *last = 1;
        }
        for (k, step) in self.list.iter().enumerate().rev() {
            if uses[k + 1] > 0 {
                for input in &step.inputs {
                    uses[input.slot()] += 1;
                }
            }
        }
        uses
    }
}

impl Input {
    fn slot(self) -> usize {
        match self {
            Input::Source | Input::Alpha => 0,
            Input::Step(k) => k + 1,
        }
    }
}

impl Mix {
    fn of(self, above: [u8; 4], below: [u8; 4]) -> [u8; 4] {
        let [s, d] = [above, below].map(|p| p.map(f32::from));
        let (sa, da) = (s[3] / 255.0, d[3] / 255.0);
        let mixed: [f32; 4] = std::array::from_fn(|k| match self {
            Mix::In => s[k] * da,
            Mix::Out => s[k] * (1.0 - da),
            Mix::Atop => s[k] * da + d[k] * (1.0 - sa),
            Mix::Xor => s[k] * (1.0 - da) + d[k] * (1.0 - sa),
            Mix::Lighter => s[k] + d[k],
            Mix::Arithmetic([k1, k2, k3, k4]) => {
                k1 * s[k] * d[k] / 255.0 + k2 * s[k] + k3 * d[k] + k4 * 255.0
            }
        });
        let alpha = mixed[3].max(0.0).min(255.0);
        mixed.map(|v| v.max(0.0).min(alpha).round() as u8)
    }
}

fn through(matrix: &[f32; 20], pixel: [u8; 4]) -> [u8; 4] {
    let [r, g, b, a] = pixel.map(f32::from);
    let color = [r, g, b].map(|v| if a > 0.0 { v / a } else { 0.0 });
    let from = [color[0], color[1], color[2], a / 255.0, 1.0];
    let row = |k: usize| -> f32 {
        let sum: f32 = (0..5).map(|i| matrix[5 * k + i] * from[i]).sum();
        sum.clamp(0.0, 1.0)
    };
    let alpha = row(3);
    let premul = |k: usize| (row(k) * alpha * 255.0).round() as u8;
    [
        premul(0),
        premul(1),
        premul(2),
        (alpha * 255.0).round() as u8,
    ]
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
        let space = match self.attr(id, "primitiveUnits") {
            Some("objectBoundingBox") => {
                let Some(b) = bbox else {
                    return Ok(None);
                };
                let (w, h) = (b.width(), b.height());
                ctm.pre_concat(Transform::from_row(w, 0.0, 0.0, h, b.x(), b.y()))
            }
            _ => ctm,
        };
        let region = self.user_region(id, "filterUnits", bbox, 16.0);
        let Some(region) = region.and_then(|r| mapped(r, ctm)) else {
            return Ok(None);
        };
        let svg = self.svg;
        let children = svg.tree.children(id).iter().copied();
        let parts: Vec<NodeId> = children.filter(|&k| svg.tree.name(k).is_some()).collect();
        let kind = match self.shaken(&parts, space)? {
            Some(shake) => Some(Kind::Shake(shake)),
            None => self.steps(&parts, space)?.map(Kind::Steps),
        };
        Ok(kind.map(|kind| Filter {
            kind,
            region: Region::around(&region),
        }))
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

    fn is_whole(&self, part: NodeId) -> bool {
        let mut sub = ["x", "y", "width", "height"].iter();
        sub.all(|name| self.attr(part, name).is_none())
    }

    fn shaken(&mut self, parts: &[NodeId], space: Transform) -> Result<Option<Shake>, ImageError> {
        let &[noise, map] = parts else {
            return Ok(None);
        };
        let tree = &self.svg.tree;
        let result = self.attr(noise, "result");
        let known = tree.name(noise) == Some("feTurbulence")
            && tree.name(map) == Some("feDisplacementMap")
            && self.is_whole(noise)
            && self.is_whole(map)
            && matches!(self.attr(map, "in"), None | Some("SourceGraphic"))
            && result.is_some()
            && self.attr(map, "in2") == result
            && self.linear(noise)?
            && self.linear(map)?;
        Ok(known.then(|| self.shake(noise, map, space)).flatten())
    }

    fn steps(&mut self, parts: &[NodeId], space: Transform) -> Result<Option<Steps>, ImageError> {
        let svg = self.svg;
        let mut steps = Steps::default();
        let mut named: HashMap<&str, Input> = HashMap::new();
        let mut last = Input::Source;
        for &part in parts {
            let linear = self.linear(part)?;
            let input = |id: NodeId, name: &str| match svg.tree.attr(id, name) {
                Some("SourceGraphic") => Input::Source,
                Some("SourceAlpha") => Input::Alpha,
                Some(name) => named.get(name).copied().unwrap_or(last),
                None => last,
            };
            let name = svg.tree.name(part).unwrap_or_default();
            if !self.is_whole(part) && (name != "feGaussianBlur" || parts.len() > 1) {
                return Ok(None);
            }
            let (one, two) = (input(part, "in"), input(part, "in2"));
            let (act, inputs) = match name {
                "feBlend" => match self.attr(part, "mode") {
                    None | Some("normal") => (Some(Act::Merge), vec![two, one]),
                    _ => (None, vec![]),
                },
                "feColorMatrix" => (self.matrix(part).map(Act::Matrix), vec![one]),
                "feComposite" => match self.mix(part) {
                    Some(None) => (Some(Act::Merge), vec![two, one]),
                    mix => (mix.flatten().map(Act::Mix), vec![one, two]),
                },
                "feDropShadow" => {
                    let shadow = self.shadow(part, linear, space);
                    let Some((x, y, tint, dx, dy)) = shadow else {
                        return Ok(None);
                    };
                    let blurred = steps.add(Act::Blur(x, y), vec![one], linear, false);
                    let tinted = steps.add(Act::Matrix(tint), vec![blurred], linear, false);
                    let shifted = steps.add(Act::Shift(dx, dy), vec![tinted], linear, false);
                    (Some(Act::Merge), vec![shifted, one])
                }
                "feFlood" => (self.flood(part, linear).map(Act::Fill), vec![]),
                "feGaussianBlur" => {
                    let sigmas = self.deviation(part, "0", space);
                    (sigmas.map(|(x, y)| Act::Blur(x, y)), vec![one])
                }
                "feMerge" => {
                    let nodes = svg.tree.children(part).iter().copied();
                    let nodes = nodes.filter(|&k| svg.tree.name(k) == Some("feMergeNode"));
                    (Some(Act::Merge), nodes.map(|k| input(k, "in")).collect())
                }
                "feOffset" => {
                    let by = self.offset(part, "0", space);
                    let whole = |v: f32| (v - 0.5).ceil();
                    let shift = by.map(|(x, y)| Act::Shift(whole(x), whole(y)));
                    (shift, vec![one])
                }
                _ => (None, vec![]),
            };
            let Some(act) = act else {
                return Ok(None);
            };
            self.budget.spend(inputs.len() as u64)?;
            last = steps.add(act, inputs, linear, true);
            match self.attr(part, "result") {
                Some("SourceGraphic" | "SourceAlpha") => return Ok(None),
                Some(name) => drop(named.insert(name, last)),
                None => {}
            }
        }
        Ok(Some(steps).filter(|steps| !steps.list.is_empty()))
    }

    fn matrix(&self, part: NodeId) -> Option<[f32; 20]> {
        if !matches!(self.attr(part, "type"), None | Some("matrix")) {
            return None;
        }
        let values = self.attr(part, "values").and_then(style::numbers);
        let identity = || std::array::from_fn(|i| f32::from(u8::from(i % 6 == 0)));
        Some(values.map_or_else(identity, |v| v.try_into().unwrap_or_else(|_| identity())))
    }

    fn mix(&self, part: NodeId) -> Option<Option<Mix>> {
        Some(match self.attr(part, "operator") {
            None | Some("over") => None,
            Some("in") => Some(Mix::In),
            Some("out") => Some(Mix::Out),
            Some("atop") => Some(Mix::Atop),
            Some("xor") => Some(Mix::Xor),
            Some("lighter") => Some(Mix::Lighter),
            Some("arithmetic") => {
                let k = |name| self.attr(part, name).map_or(Some(0.0), style::number);
                Some(Mix::Arithmetic([k("k1")?, k("k2")?, k("k3")?, k("k4")?]))
            }
            Some(_) => return None,
        })
    }

    fn flood_color(&self, part: NodeId, linear: bool) -> Option<[f32; 4]> {
        let color = match self.svg.value(part, "flood-color") {
            Some(value) => color::read(value).color()?,
            None => Rgba::BLACK.into(),
        };
        let opacity = self.svg.value(part, "flood-opacity");
        let alpha = color.alpha * opacity.and_then(style::opacity).unwrap_or(1.0);
        let [r, g, b] = match linear {
            true => color.srgb.map(noise::to_linear),
            false => color.srgb,
        };
        Some([r, g, b, alpha])
    }

    fn flood(&self, part: NodeId, linear: bool) -> Option<[u8; 4]> {
        let [r, g, b, a] = self.flood_color(part, linear)?;
        Some([r * a, g * a, b * a, a].map(|v| (v.clamp(0.0, 1.0) * 255.0).round() as u8))
    }

    fn shadow(
        &self,
        part: NodeId,
        linear: bool,
        space: Transform,
    ) -> Option<(f32, f32, [f32; 20], f32, f32)> {
        let (x, y) = self.deviation(part, "2", space)?;
        let (dx, dy) = self.offset(part, "2", space)?;
        let mut tint = [0.0; 20];
        let [r, g, b, alpha] = self.flood_color(part, linear)?;
        (tint[4], tint[9], tint[14], tint[18]) = (r, g, b, alpha);
        Some((x, y, tint, dx, dy))
    }

    fn offset(&self, part: NodeId, default: &str, space: Transform) -> Option<(f32, f32)> {
        let at = |name| style::number(self.attr(part, name).unwrap_or(default));
        let (x, y) = (at("dx")?, at("dy")?);
        Some((x * space.sx + y * space.kx, x * space.ky + y * space.sy))
    }

    fn deviation(&self, blur: NodeId, default: &str, space: Transform) -> Option<(f32, f32)> {
        let (x, y) = pair(self.attr(blur, "stdDeviation").unwrap_or(default))?;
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
        let at = match &filter.kind {
            Kind::Steps(steps) => {
                let source = std::mem::replace(layer, Canvas::reserve(0, 0, self.budget)?);
                *layer = self.run(steps, source, &filter.region.moved(-at.left, -at.top))?;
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
        layer.keep(&filter.region.moved(-at.left, -at.top));
        Ok(at)
    }
    fn run(
        &mut self,
        steps: &Steps,
        source: Canvas,
        region: &Region,
    ) -> Result<Canvas, ImageError> {
        let (w, h) = (source.w, source.h);
        let mut uses = steps.uses();
        let mut layers = vec![Some(source)];
        for (k, step) in steps.list.iter().enumerate() {
            if uses[k + 1] == 0 {
                layers.push(None);
                continue;
            }
            let mut inputs = Vec::new();
            for &input in &step.inputs {
                let slot = input.slot();
                uses[slot] -= 1;
                let held = &mut layers[slot];
                let layer = match uses[slot] {
                    0 => held.take(),
                    _ => held.as_ref().map(|c| c.copy(self.budget)).transpose()?,
                };
                let Some(mut layer) = layer else { continue };
                self.budget.spend(layer.whole().area())?;
                let linear = slot > 0 && steps.list[slot - 1].linear;
                match input {
                    Input::Alpha => layer.each(|p| [0, 0, 0, p[3]]),
                    _ if linear == step.linear => {}
                    _ if linear => layer.each(noise::encoded),
                    _ => layer.each(noise::linear),
                }
                inputs.push(layer);
            }
            let mut inputs = inputs.into_iter();
            let mut out = match inputs.next() {
                Some(first) => first,
                None => Canvas::reserve(w, h, self.budget)?,
            };
            self.budget.spend(2 * out.whole().area())?;
            match &step.act {
                Act::Blur(x, y) => out.blur(*x, *y, self.budget)?,
                Act::Fill(color) => out.each(|_| *color),
                Act::Matrix(matrix) => out.each(|p| through(matrix, p)),
                Act::Shift(x, y) => out.shift(*x, *y, self.budget)?,
                Act::Merge => {
                    for above in inputs {
                        out.composite(&above, &above.whole(), 255);
                        self.budget.release(above.bytes());
                    }
                }
                Act::Mix(mix) => {
                    for below in inputs {
                        out.with(&below, |above, below| mix.of(above, below));
                        self.budget.release(below.bytes());
                    }
                }
            }
            if step.cut {
                out.keep(region);
            }
            layers.push(Some(out));
        }
        let last = layers.pop().flatten();
        for left in layers.into_iter().flatten() {
            self.budget.release(left.bytes());
        }
        let Some(mut out) = last else {
            return Canvas::reserve(w, h, self.budget);
        };
        if steps.list.last().is_some_and(|step| step.linear) {
            self.budget.spend(out.whole().area())?;
            out.each(noise::encoded);
        }
        Ok(out)
    }
}

fn pair(value: &str) -> Option<(f32, f32)> {
    match style::numbers(value)?[..] {
        [both] => Some((both, both)),
        [x, y] => Some((x, y)),
        _ => None,
    }
}
