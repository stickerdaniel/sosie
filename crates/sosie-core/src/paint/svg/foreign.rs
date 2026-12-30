use super::canvas::{Canvas, Clip};
use super::draw::{Done, Renderer};
use super::style::{self, Anchor, Baseline, Embedding, Paint, Style};
use super::transform::Space;
use crate::github::html::{Node, NodeId};

const READ: [&str; 8] = [
    "color",
    "font-family",
    "font-size",
    "font-style",
    "font-weight",
    "letter-spacing",
    "line-height",
    "text-align",
];

struct Line {
    block: NodeId,
    text: Style,
    place: f32,
    width: f32,
    x: f32,
    y: f32,
}

impl Renderer<'_> {
    pub(super) fn foreign(
        &mut self,
        id: NodeId,
        style: &Style,
        space: Space,
        canvas: &mut Canvas,
        clip: Option<&Clip>,
    ) -> Done {
        if self.svg.tree.children(id).is_empty() {
            return Ok(());
        }
        if let Some(line) = self.line(id, style) {
            let mut laid = self.layout(line.block, &line.text, 1.0)?;
            let rest = line.width - laid.width();
            if rest >= 0.0 {
                laid.shift(line.x + rest * line.place, line.y);
                return self.glyphs(&laid, space, canvas, clip);
            }
        }
        self.missing.insert("foreignObject");
        Ok(())
    }

    fn line(&self, id: NodeId, style: &Style) -> Option<Line> {
        let tree = &self.svg.tree;
        let mut inside = tree.children(id).iter().filter(|&&k| match tree.node(k) {
            Node::Text(text) => !text.trim().is_empty(),
            Node::Element { .. } => true,
            _ => false,
        });
        let &block = inside.next().filter(|_| inside.next().is_none())?;
        let Node::Element { name, attrs } = tree.node(block) else {
            return None;
        };
        let words = |&k: &NodeId| tree.name(k).is_none();
        if name != "html:div"
            || !attrs.is_empty()
            || self.svg.styled
            || !tree.children(block).iter().all(words)
        {
            return None;
        }
        let (mut align, mut height) = ("start", None);
        for rule in self.attr(id, "style").unwrap_or("").split(';') {
            let Some((name, value)) = rule.split_once(':') else {
                continue;
            };
            let (name, value) = (name.trim(), value.trim());
            READ.contains(&name).then_some(())?;
            match name {
                "text-align" => align = value,
                "line-height" => height = Some(value),
                _ => {}
            }
        }
        let text = Style {
            fill: Paint::Color(style.color),
            fill_opacity: 1.0,
            stroke: Paint::None,
            anchor: if style.rtl {
                Anchor::End
            } else {
                Anchor::Start
            },
            embedding: Embedding::Normal,
            dominant: Baseline::Auto,
            baseline: Baseline::Auto,
            ..style.clone()
        };
        let face = self.fonts.primary(&text.family, text.weight, text.italic);
        let (up, down) = self.fonts.expect(face).rounded_metrics(text.size, false);
        let line = match height {
            None => up + down,
            Some(v) => match style::number(v) {
                Some(factor) => factor * text.size,
                None => style::length(v, text.size, text.size)?,
            },
        };
        let len = |name, axis| self.len(id, name, axis, text.size);
        let (width, tall) = (len("width", 0)?, len("height", 1)?);
        let place = match align {
            "start" if style.rtl => 1.0,
            "end" if style.rtl => 0.0,
            "start" | "left" => 0.0,
            "center" => 0.5,
            "end" | "right" => 1.0,
            _ => return None,
        };
        (line <= tall).then_some(Line {
            block,
            place,
            width,
            x: len("x", 0).unwrap_or(0.0),
            y: len("y", 1).unwrap_or(0.0) + ((line - up - down) / 2.0).floor() + up,
            text,
        })
    }
}
