use super::outline::{Outline, Piece};
use super::path;
use tiny_skia::Point;

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Kind {
    Move,
    Draw,
    Close,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Step {
    kind: Kind,
    to: Point,
    leaves: Point,
    arrives: Point,
}

impl Step {
    pub fn new(kind: Kind, from: Point, points: &[Point]) -> Step {
        let ways = || {
            let starts = std::iter::once(&from).chain(points);
            starts.zip(points).map(|(a, b)| *b - *a)
        };
        let turned = |way: &Point| !way.is_zero();
        Step {
            kind,
            to: points.last().copied().unwrap_or(from),
            leaves: ways().find(turned).unwrap_or_default(),
            arrives: ways().filter(turned).last().unwrap_or_default(),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Vertex {
    pub place: usize,
    pub at: Point,
    pub degrees: f64,
}

fn degrees(way: Point) -> f64 {
    way.y.atan2(way.x).to_degrees().into()
}

fn between(arrives: Point, leaves: Point) -> f64 {
    let (arrives, leaves) = (degrees(arrives), degrees(leaves));
    let by = match leaves - arrives {
        by if by >= 180.0 => by - 360.0,
        by if by < -180.0 => by + 360.0,
        by => by,
    };
    arrives + by / 2.0
}

pub(super) fn vertices(steps: &[Step]) -> Vec<Vertex> {
    let mut out: Vec<Vertex> = Vec::with_capacity(steps.len());
    let mut start = 0;
    for (k, step) in steps.iter().enumerate() {
        let next = steps.get(k + 1);
        let ends = next.is_none_or(|next| next.kind == Kind::Move);
        let next = match step.kind {
            Kind::Close => steps.get(start + 1),
            _ => next,
        };
        let leaves = next.map_or(step.arrives, |next| next.leaves);
        let turn = match step.kind {
            Kind::Close => between(step.arrives, leaves),
            _ if ends => degrees(step.arrives),
            Kind::Move => degrees(leaves),
            Kind::Draw => between(step.arrives, leaves),
        };
        match step.kind {
            Kind::Move => start = k,
            Kind::Close => out[start].degrees = turn,
            Kind::Draw => {}
        }
        out.push(Vertex {
            place: usize::from(k > 0),
            at: step.to,
            degrees: turn,
        });
    }
    if let Some(last) = out.last_mut() {
        last.place = 2;
    }
    out
}

pub(super) fn straight(line: &Outline) -> Vec<Step> {
    let (mut start, mut from) = (Point::zero(), Point::zero());
    let steps = line.pieces().map(|piece| {
        let (kind, to) = match piece {
            Piece::Move(p) => {
                start = p;
                (Kind::Move, p)
            }
            Piece::Close => (Kind::Close, start),
            Piece::Line(p) | Piece::Quad(_, p) | Piece::Conic(_, p, _) | Piece::Cubic(_, _, p) => {
                (Kind::Draw, p)
            }
        };
        let step = Step::new(kind, from, &[to]);
        from = to;
        step
    });
    steps.collect()
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Orient {
    Along,
    Outward,
    Fixed(f64),
}

impl Orient {
    pub fn read(value: &str) -> Orient {
        let own = value.trim();
        match own {
            "auto" => return Orient::Along,
            "auto-start-reverse" => return Orient::Outward,
            _ => {}
        }
        let (number, unit) = own.split_at(path::number_end(own.as_bytes()));
        let share = match unit {
            "" | "deg" => 1.0,
            "rad" => 1f64.to_degrees(),
            "grad" => 0.9,
            "turn" => 360.0,
            _ => return Orient::Fixed(0.0),
        };
        let number = path::number(number).unwrap_or_default();
        Orient::Fixed(f64::from(number) * share)
    }

    pub fn of(self, vertex: &Vertex) -> f64 {
        match self {
            Orient::Fixed(degrees) => degrees,
            Orient::Outward if vertex.place == 0 => vertex.degrees + 180.0,
            _ => vertex.degrees,
        }
    }
}
