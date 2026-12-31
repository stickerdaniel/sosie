use super::bounds::Bounds;
use super::length::{self, Length, Scale};
use super::outline::Outline;
use super::transform::{self, Unusable};
use super::{moment, motion, path, style};
use tiny_skia::{FillRule, Transform};

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Around {
    Fill,
    Stroke,
}

pub(super) struct Basic<'v> {
    name: String,
    inner: &'v str,
    pub frame: Around,
}

pub(super) struct Reading {
    pub em: f32,
    pub attribute: bool,
}

type Sizes = [Length; 2];

pub(super) fn find(value: &str) -> Option<Basic<'_>> {
    let mut shape = None;
    let mut frame = None;
    for word in moment::words(value) {
        let seen = match word.split_once('(') {
            Some((name, rest)) => {
                let inner = rest.strip_suffix(')')?;
                shape
                    .replace((name.to_ascii_lowercase(), inner.trim()))
                    .is_some()
            }
            None => frame.replace(framed(word)?).is_some(),
        };
        if seen {
            return None;
        }
    }
    let (name, inner) = shape?;
    let frame = frame.unwrap_or(Around::Stroke);
    Some(Basic { name, inner, frame })
}

fn framed(word: &str) -> Option<Around> {
    match word.to_ascii_lowercase().as_str() {
        "content-box" | "fill-box" | "padding-box" => Some(Around::Fill),
        "border-box" | "margin-box" | "stroke-box" => Some(Around::Stroke),
        _ => None,
    }
}

impl Basic<'_> {
    pub fn line(
        &self,
        reading: &Reading,
        area: Bounds,
    ) -> Result<(Option<Outline>, FillRule), Unusable> {
        let inner = self.inner.to_ascii_lowercase();
        let whole = |line| (line, FillRule::Winding);
        match self.name.as_str() {
            "circle" => reading.ellipse(&inner, area, true).map(whole),
            "ellipse" => reading.ellipse(&inner, area, false).map(whole),
            "inset" => reading.inset(&inner, area).map(whole),
            "path" => {
                let (rule, data) = ruled(self.inner);
                let line = motion::line(&format!("path({data})"))?;
                let (x, y) = area.at;
                let at = Transform::from_translate(x, y);
                Ok((line.map(|line| line.transform(at)), rule))
            }
            "polygon" => {
                let (rule, corners) = ruled(&inner);
                Ok((reading.polygon(corners, area)?, rule))
            }
            _ => Err(Unusable::Unsupported),
        }
    }
}

fn ruled(inner: &str) -> (FillRule, &str) {
    let first = inner.split_once(',');
    let first = first.and_then(|(word, rest)| Some((style::rule(word.trim())?, rest)));
    first.unwrap_or((FillRule::Winding, inner))
}

impl Reading {
    fn length(&self, word: &str) -> Result<Length, Unusable> {
        let own = length::read(word, &Scale::of(self.em))?;
        let bare = own.is_number && (own.is_function || own.length != Length::default());
        match bare && !self.attribute {
            true => Err(Unusable::Invalid),
            false => Ok(own.length),
        }
    }

    fn size(&self, word: &str) -> Result<Length, Unusable> {
        self.length(word)?;
        length::read(word, &Scale::of(self.em))?.size()
    }

    fn four(&self, words: &str, sizes: bool) -> Result<[Length; 4], Unusable> {
        let read = |word| match sizes {
            true => self.size(word),
            false => self.length(word),
        };
        let own = moment::words(words)
            .map(read)
            .collect::<Result<Vec<_>, _>>()?;
        match own[..] {
            [a] => Ok([a; 4]),
            [a, b] => Ok([a, b, a, b]),
            [a, b, c] => Ok([a, b, c, b]),
            [a, b, c, d] => Ok([a, b, c, d]),
            _ => Err(Unusable::Invalid),
        }
    }

    fn inset(&self, inner: &str, area: Bounds) -> Result<Option<Outline>, Unusable> {
        let words: Vec<&str> = moment::words(inner).collect();
        let round = words.iter().position(|word| *word == "round");
        let (sides, corners) = words.split_at(round.unwrap_or(words.len()));
        let [top, right, bottom, left] = self.four(&sides.join(" "), false)?;
        let radii = match corners.split_first() {
            Some((_, corners)) => self.radii(&corners.join(" "))?,
            None => [Sizes::default(); 4],
        };
        let ((x, y), (w, h)) = (area.at, area.size);
        let (left, top) = (left.of(w), top.of(h));
        let size = (w - left - right.of(w), h - top - bottom.of(h));
        let radii = radii.map(|[rx, ry]| [rx.of(w), ry.of(h)]);
        Ok(path::rounded((x + left, y + top), size, radii))
    }

    fn radii(&self, words: &str) -> Result<[Sizes; 4], Unusable> {
        let mut axes = moment::split(words, |c| c == '/');
        let across = self.four(axes.next().unwrap_or_default(), true)?;
        let down = match axes.next() {
            Some(down) => self.four(down, true)?,
            None => across,
        };
        match axes.next() {
            Some(_) => Err(Unusable::Invalid),
            None => Ok([0, 1, 2, 3].map(|i| [across[i], down[i]])),
        }
    }

    fn ellipse(&self, inner: &str, area: Bounds, even: bool) -> Result<Option<Outline>, Unusable> {
        let words: Vec<&str> = moment::words(inner).collect();
        let at = words.iter().position(|word| *word == "at");
        let (sizes, place) = words.split_at(at.unwrap_or(words.len()));
        let center = match place.split_first() {
            Some((_, place)) => {
                let scale = Scale::of(self.em);
                motion::anchor(&place.join(" "), &scale)?.ok_or(Unusable::Invalid)?
            }
            None => transform::CENTER,
        };
        let sizes = match (sizes, even) {
            ([], _) => ["closest-side"; 2],
            ([r], true) => [*r; 2],
            ([rx, ry], false) => [*rx, *ry],
            _ => return Err(Unusable::Invalid),
        };
        let (w, h) = area.size;
        let (cx, cy) = (center[0].of(w), center[1].of(h));
        let ends = [[cx.abs(), (w - cx).abs()], [cy.abs(), (h - cy).abs()]];
        let near = ends.map(|[a, b]| a.min(b));
        let far = ends.map(|[a, b]| a.max(b));
        let half = std::f32::consts::FRAC_1_SQRT_2;
        let bases = match even {
            true => [(w * half).hypot(h * half); 2],
            false => [w, h],
        };
        let mut radii = [0.0; 2];
        for (i, word) in sizes.into_iter().enumerate() {
            radii[i] = match (word, even) {
                ("closest-side", true) => near[0].min(near[1]),
                ("closest-side", false) => near[i],
                ("farthest-side", true) => far[0].max(far[1]),
                ("farthest-side", false) => far[i],
                ("closest-corner" | "farthest-corner", _) => return Err(Unusable::Unsupported),
                _ => self.size(word)?.of(bases[i]),
            };
        }
        let [rx, ry] = radii;
        let line = path::ellipse((area.at.0 + cx, area.at.1 + cy), (rx, ry));
        Ok(line.filter(|_| rx > 0.0 && ry > 0.0))
    }

    fn polygon(&self, corners: &str, area: Bounds) -> Result<Option<Outline>, Unusable> {
        let mut points = Vec::new();
        for corner in moment::items(corners) {
            let words: Vec<&str> = moment::words(corner).collect();
            let [x, y] = words[..] else {
                return Err(Unusable::Invalid);
            };
            points.push(area.at.0 + self.length(x)?.of(area.size.0));
            points.push(area.at.1 + self.length(y)?.of(area.size.1));
        }
        Ok(path::poly(&points, true))
    }
}
