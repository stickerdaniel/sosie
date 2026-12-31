use super::length::{self, Scale};
use super::path::number_end;
use super::style::{self, Decl, Style};
use super::unread::{self, LENGTHS};
use super::{Svg, BYTE_WORK};
use crate::fonts::{effective_size, Face, Fonts, EMBEDDED};
use crate::github::html::{Node, NodeId};
use crate::limits::LimitError;
use skrifa::instance::{LocationRef, Size};
use skrifa::raw::TableProvider;
use skrifa::MetadataProvider;
use std::collections::{HashMap, HashSet};
use std::fmt::Write;
use std::rc::Rc;

const TURNS: [&str; 4] = [
    "offset-anchor",
    "offset-distance",
    "transform",
    "transform-origin",
];
const SERVERS: [&str; 5] = [
    "filter",
    "linearGradient",
    "mask",
    "pattern",
    "radialGradient",
];
const TEXT_WORK: u64 = 4 * BYTE_WORK;

#[derive(Clone, Copy)]
struct Written<'v> {
    before: &'v str,
    number: &'v str,
    unit: &'v str,
}

fn written(value: &str) -> impl Iterator<Item = Written<'_>> {
    let mut rest = value;
    std::iter::from_fn(move || {
        let (start, mut at) = (rest, 0);
        while at < start.len() {
            let own = &start[at..];
            let end = number_end(own.as_bytes());
            let after = &own[end..];
            let unit = length::unit_end(after);
            if end > 0 {
                rest = &after[unit..];
                return Some(Written {
                    before: &start[..at],
                    number: &own[..end],
                    unit: &after[..unit],
                });
            }
            at += unit.max(own.chars().next().map_or(1, char::len_utf8));
        }
        None
    })
}

fn known(name: &str) -> Option<&'static str> {
    let mut names = LENGTHS.into_iter().chain(TURNS);
    names.find(|own| *own == name)
}

fn is_open(unit: &str, em: bool) -> bool {
    match unit.to_ascii_lowercase().as_str() {
        "em" => em,
        unit => length::is_relative(unit),
    }
}

fn has_open(value: &str, em: bool) -> bool {
    written(value).any(|w| is_open(w.unit, em))
}

fn own_size(name: &str, value: &str) -> Option<(f64, String)> {
    let mut parts = written(value);
    let part = parts.next().filter(|part| part.before.trim().is_empty())?;
    let unit = part.unit.to_ascii_lowercase();
    let of_font = length::is_relative(&unit) && length::view(&unit).is_none();
    let own = name == "font-size" && of_font && unit != "rem";
    let whole = part.before.len() + part.number.len() + part.unit.len() == value.trim_end().len();
    (own && whole).then_some((part.number.parse().ok()?, unit))
}

fn is_of_font(unit: &str) -> bool {
    let unit = unit.to_ascii_lowercase();
    length::is_relative(&unit) && length::view(&unit).is_none() && !unit.starts_with('r')
}

fn charge(work: &mut u64, by: u64) -> Result<(), LimitError> {
    let left = work.checked_sub(by);
    *work = left.unwrap_or(0);
    left.map(drop).ok_or(LimitError::SvgWork)
}

#[derive(Clone, Copy, PartialEq)]
enum Line {
    Normal,
    Share(f32),
    Fixed(f32),
}

impl Line {
    fn read(value: &str, size: f32) -> Option<Line> {
        if ["initial", "normal"]
            .iter()
            .any(|n| value.eq_ignore_ascii_case(n))
        {
            return Some(Line::Normal);
        }
        let scale = Scale {
            side: Some(size.into()),
            ..Scale::of(size)
        };
        let own = length::read(value, &scale).ok()?;
        let line = own.size().ok()?.of(size);
        Some(match own.is_number {
            true => Line::Share(line),
            false => Line::Fixed(line),
        })
    }
}

struct Letters {
    style: Style,
    line: Line,
}

impl Letters {
    fn first() -> Letters {
        Letters {
            style: Style::default(),
            line: Line::Normal,
        }
    }

    fn same(&self, other: &Letters) -> bool {
        let key = |own: &Letters| (own.style.size, own.style.weight, own.style.italic, own.line);
        key(self) == key(other) && self.style.names == other.style.names
    }
}

struct Around<'s> {
    own: &'s Letters,
    line: &'s Letters,
    root: &'s Letters,
}

impl Around<'_> {
    fn work(&self) -> u64 {
        let names = [self.own, self.line, self.root].map(|own| own.style.names.len());
        BYTE_WORK * names.iter().sum::<usize>() as u64
    }
}

struct Open {
    name: &'static str,
    slot: Option<u8>,
    value: String,
}

struct Units<'s> {
    svg: &'s Svg,
    fonts: &'s Fonts,
    view: (f32, f32),
}

impl Units<'_> {
    fn face(&self, style: &Style) -> &Face {
        let own = self.svg.embedded(&style.names).first().copied();
        match own.and_then(|id| id.checked_sub(EMBEDDED)) {
            Some(own) => &self.svg.fonts[usize::from(own)].1,
            None => {
                let (weight, italic) = (style.weight, style.italic);
                let id = self.fonts.primary(&style.family, weight, italic);
                self.fonts.expect(id)
            }
        }
    }

    fn of_font(&self, unit: &str, own: &Letters) -> f32 {
        let style = &own.style;
        match (unit, own.line) {
            ("em", _) => return style.size,
            ("lh", Line::Fixed(px)) => return px,
            ("lh", Line::Share(share)) => return share * style.size,
            _ => {}
        }
        let face = self.face(style);
        let font = face.font_ref();
        let size = effective_size(style.size);
        let scaled = |units: f32| units * size / face.upem;
        let glyph = |c: char| font.charmap().map(c);
        let glyphs = font.glyph_metrics(Size::unscaled(), LocationRef::default());
        let advance = |c| glyph(c).and_then(|glyph| glyphs.advance_width(glyph));
        let height = |own: Option<i16>, c| {
            let own = own.filter(|v| *v != 0).map(f32::from);
            own.or_else(|| Some(glyphs.bounds(glyph(c)?)?.y_max))
        };
        let table = font.os2().ok();
        match unit {
            "cap" => {
                let own = height(table.and_then(|t| t.s_cap_height()), 'H');
                own.map_or(face.ascent * size / face.upem, scaled)
            }
            "ch" => advance('0').map_or(0.0, scaled),
            "ex" => {
                let own = height(table.and_then(|t| t.sx_height()), 'x');
                own.map_or(style.size / 2.0, scaled)
            }
            "ic" => advance('水').map_or(style.size, scaled),
            _ => {
                let (ascent, descent) = face.rounded_metrics(style.size, false);
                let gap = font.hhea().map_or(0, |t| t.line_gap().to_i16());
                ascent + descent + scaled(gap.into()).round()
            }
        }
    }

    fn px(&self, unit: &str, around: &Around) -> f32 {
        if let Some(side) = length::view(unit) {
            let (w, h) = self.view;
            let side = match side {
                "w" | "i" => w,
                "h" | "b" => h,
                "min" => w.min(h),
                _ => w.max(h),
            };
            return side / 100.0;
        }
        match unit.strip_prefix('r') {
            Some(unit) => self.of_font(unit, around.root),
            None if unit == "lh" => self.of_font(unit, around.line),
            None => self.of_font(unit, around.own),
        }
    }

    fn text(&self, value: &str, em: bool, around: &Around) -> String {
        let mut out = String::with_capacity(value.len() * 2);
        let mut known: HashMap<String, f32> = HashMap::new();
        let mut end = 0;
        for w in written(value) {
            out.push_str(w.before);
            end += w.before.len() + w.number.len() + w.unit.len();
            let number = w.number.parse::<f64>().ok();
            match number.filter(|_| is_open(w.unit, em)) {
                Some(number) => {
                    let unit = w.unit.to_ascii_lowercase();
                    let px = known.entry(unit);
                    let px = *px.or_insert_with_key(|unit| self.px(unit, around));
                    let _ = write!(out, "{:e}px", number * f64::from(px));
                }
                None => {
                    out.push_str(w.number);
                    out.push_str(w.unit);
                }
            }
        }
        out.push_str(&value[end..]);
        out
    }
}

impl Svg {
    pub(super) fn settle(
        &mut self,
        fonts: &Fonts,
        view: (f32, f32),
        work: &mut u64,
    ) -> Result<(), LimitError> {
        if !self.has_units() {
            return Ok(());
        }
        let used = self.used();
        let targets: HashSet<NodeId> = used.values().copied().collect();
        let mut homes: HashMap<NodeId, Rc<Letters>> = HashMap::new();
        let mut uses = Vec::new();
        let mut inside: HashMap<NodeId, &'static str> = HashMap::new();
        let first = Rc::new(Letters::first());
        let mut root = Rc::clone(&first);
        let mut stack = vec![(self.root, first)];
        while let Some((id, above)) = stack.pop() {
            charge(work, self.weight(id))?;
            let open = self.open(id);
            let (sizes, others): (Vec<_>, Vec<_>) =
                open.into_iter().partition(|open| open.name == "font-size");
            for open in sizes.iter().chain(&others) {
                if written(&open.value).any(|w| is_of_font(w.unit)) {
                    let mut at = Some(id);
                    while let Some(node) = at.filter(|node| !inside.contains_key(node)) {
                        inside.insert(node, open.name);
                        at = self.tree.parent(node);
                    }
                }
            }
            if !sizes.is_empty() {
                let around = Around {
                    own: &above,
                    line: &above,
                    root: &root,
                };
                self.rewrite(id, sizes, fonts, view, &around, work)?;
            }
            let style = above.style.cascade(|p| self.value(id, p));
            let mut own = Letters {
                style,
                line: above.line,
            };
            if let Some(value) = self.declared(id, "line-height") {
                let units = Units {
                    svg: self,
                    fonts,
                    view,
                };
                let around = Around {
                    own: &own,
                    line: &above,
                    root: if id == self.root { &own } else { &root },
                };
                charge(work, around.work())?;
                let value = units.text(value, false, &around);
                charge(work, TEXT_WORK * value.len() as u64)?;
                own.line = Line::read(&value, own.style.size).unwrap_or(above.line);
            }
            let own = Rc::new(own);
            if id == self.root {
                root = Rc::clone(&own);
            }
            if !others.is_empty() {
                let around = Around {
                    own: &own,
                    line: &own,
                    root: &root,
                };
                self.rewrite(id, others, fonts, view, &around, work)?;
            }
            if let Some(&target) = used.get(&id) {
                uses.push((target, Rc::clone(&own)));
            }
            if targets.contains(&id) {
                homes.insert(id, above);
            }
            let children = self.tree.children(id).iter().copied();
            let elements = children.filter(|&k| self.tree.name(k).is_some());
            stack.extend(elements.map(|k| (k, Rc::clone(&own))));
        }
        for (target, at) in uses {
            let moved = homes.get(&target).is_some_and(|home| !home.same(&at));
            self.missing.extend(inside.get(&target).filter(|_| moved));
        }
        Ok(())
    }

    fn has_units(&self) -> bool {
        let declared = self.decls.iter().any(|decl| {
            let name = style::name(decl.prop);
            known(name).is_some() && has_open(&decl.value, TURNS.contains(&name))
        });
        let mut elements = self.weights.keys();
        declared || elements.any(|&id| self.attributes(id).next().is_some())
    }

    fn has_em(&self, id: NodeId, name: &str, declared: bool) -> bool {
        let side = id == self.root && matches!(name, "height" | "width");
        let server = SERVERS.contains(&self.tree.name(id).unwrap_or_default());
        TURNS.contains(&name) || !declared && (side || server)
    }

    fn attributes(&self, id: NodeId) -> impl Iterator<Item = (&'static str, &str)> {
        let attrs = match self.tree.node(id) {
            Node::Element { attrs, .. } => &attrs[..],
            _ => &[],
        };
        attrs.iter().filter_map(move |(name, value)| {
            let name = known(name)?;
            has_open(value, self.has_em(id, name, false)).then_some((name, value.as_str()))
        })
    }

    fn open(&self, id: NodeId) -> Vec<Open> {
        let own = self.styles.get(&id).into_iter().flatten();
        let own = own.filter_map(|&(slot, i)| {
            let (name, value) = (known(style::name(slot))?, &self.decls[i as usize].value);
            has_open(value, self.has_em(id, name, true)).then(|| Open {
                name,
                slot: Some(slot),
                value: value.clone(),
            })
        });
        let attributes = self.attributes(id).map(|(name, value)| Open {
            name,
            slot: None,
            value: value.to_string(),
        });
        own.chain(attributes).collect()
    }

    fn used(&self) -> HashMap<NodeId, NodeId> {
        let uses = self.weights.keys().copied();
        let uses = uses.filter(|&id| self.tree.name(id) == Some("use"));
        let target = |id| {
            self.ids
                .get(self.tree.attr(id, "href")?.trim().strip_prefix('#')?)
        };
        uses.filter_map(|id| Some((id, *target(id)?))).collect()
    }

    fn rewrite(
        &mut self,
        id: NodeId,
        open: Vec<Open>,
        fonts: &Fonts,
        view: (f32, f32),
        around: &Around,
        work: &mut u64,
    ) -> Result<(), LimitError> {
        charge(work, around.work())?;
        for Open { name, slot, value } in open {
            let units = Units {
                svg: self,
                fonts,
                view,
            };
            let em = self.has_em(id, name, slot.is_some());
            let value = match own_size(name, &value) {
                Some((number, unit)) if around.own.style.size > 0.0 => {
                    let own = f64::from(units.px(&unit, around));
                    format!("{}em", number * own / f64::from(around.own.style.size))
                }
                _ => units.text(&value, em, around),
            };
            charge(work, TEXT_WORK * value.len() as u64)?;
            self.missing.extend(unread::settled(name, &value));
            match slot {
                None => self.tree.set_attr(id, name, value),
                Some(slot) => {
                    let at = self.decls.len() as u32;
                    self.decls.push(Decl::new(slot, value));
                    let own = self.styles.get_mut(&id).into_iter().flatten();
                    own.filter(|own| own.0 == slot).for_each(|own| own.1 = at);
                }
            }
        }
        Ok(())
    }
}
