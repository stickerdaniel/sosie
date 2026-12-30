use super::canvas::Budget;
use super::outline::{split, Curve, Outline, Piece, NEAR};
use crate::paint::ImageError;
use tiny_skia::Point;

const CHORD_ERROR: f32 = 0.5;
const SMALLEST_STEP: f32 = 1.0 / 256.0;
const CHORD_WORK: u64 = 1 << 7;
const DASH_WORK: u64 = 1 << 10;

struct Chord {
    end: f32,
    curve: usize,
    to: f32,
}

pub(super) struct Track {
    curves: Vec<Curve>,
    chords: Vec<Chord>,
    start: Point,
    pub length: f32,
}

impl Track {
    pub fn new(line: &Outline, scale: f32, budget: &mut Budget) -> Result<Track, ImageError> {
        let mut curves = line.curves().peekable();
        let start = curves.peek().map(Curve::start).or(line.first());
        let mut track = Track {
            curves: Vec::new(),
            chords: Vec::new(),
            start: start.unwrap_or_default(),
            length: 0.0,
        };
        for curve in curves {
            let before = track.length;
            let error = CHORD_ERROR / scale;
            match curve {
                Curve::Line([a, b]) => track.grow(a.distance(b), 1.0),
                Curve::Quad(p) => track.halve(p, (0.0, 1.0), error, budget)?,
                Curve::Cubic(p) => track.halve(p, (0.0, 1.0), error, budget)?,
                Curve::Conic([a, _, b], _) => {
                    track.halve_conic(&curve, [(0.0, a), (1.0, b)], error, budget)?;
                }
            }
            if track.length > before {
                track.curves.push(curve);
            }
            budget.check_bytes(track.bytes())?;
        }
        Ok(track)
    }

    fn grow(&mut self, chord: f32, to: f32) {
        let end = self.length + chord;
        if end > self.length {
            self.length = end;
            self.chords.push(Chord {
                end,
                curve: self.curves.len(),
                to,
            });
        }
    }

    fn halve<const N: usize>(
        &mut self,
        p: [Point; N],
        (from, step): (f32, f32),
        error: f32,
        budget: &mut Budget,
    ) -> Result<(), ImageError> {
        budget.spend(CHORD_WORK)?;
        if step <= SMALLEST_STEP || !bent(&p, error) {
            self.grow(p[0].distance(p[N - 1]), from + step);
            return Ok(());
        }
        let ([first, second], half) = (split(p, 0.5), step / 2.0);
        self.halve(first, (from, half), error, budget)?;
        self.halve(second, (from + half, half), error, budget)
    }

    fn halve_conic(
        &mut self,
        curve: &Curve,
        [from, to]: [(f32, Point); 2],
        error: f32,
        budget: &mut Budget,
    ) -> Result<(), ImageError> {
        budget.spend(CHORD_WORK)?;
        let half = (from.0 + to.0) / 2.0;
        let middle = curve.at(half).0;
        if !middle.is_finite() {
            return Ok(());
        }
        let ends = from.1 + to.1;
        let off = far(middle, Point::from_xy(ends.x * 0.5, ends.y * 0.5));
        if to.0 - from.0 <= SMALLEST_STEP || off <= error {
            self.grow(from.1.distance(to.1), to.0);
            return Ok(());
        }
        self.halve_conic(curve, [from, (half, middle)], error, budget)?;
        self.halve_conic(curve, [(half, middle), to], error, budget)
    }

    fn bytes(&self) -> u64 {
        let curves = std::mem::size_of_val(&self.curves[..]);
        (curves + std::mem::size_of_val(&self.chords[..])) as u64
    }

    fn place(&self, distance: f32) -> Option<(usize, f32)> {
        let i = self.chords.partition_point(|c| c.end < distance);
        let chord = self.chords.get(i)?;
        let before = i.checked_sub(1).map(|i| &self.chords[i]);
        let begin = before.map_or(0.0, |c| c.end);
        let from = before
            .filter(|c| c.curve == chord.curve)
            .map_or(0.0, |c| c.to);
        let t = from + (chord.to - from) * (distance - begin) / (chord.end - begin);
        t.is_finite().then_some((chord.curve, t))
    }

    pub fn at(&self, distance: f32) -> Option<(Point, f32)> {
        if !(0.0..=self.length).contains(&distance) {
            return None;
        }
        let Some((curve, t)) = self.place(distance) else {
            return Some((self.start, 0.0));
        };
        let (point, along) = self.curves[curve].at(t);
        Some((point, along.y.atan2(along.x).to_degrees()))
    }

    pub fn end(&self) -> Point {
        self.at(self.length).map_or(self.start, |(point, _)| point)
    }

    fn cut(&self, from: f32, to: f32, opens: bool, out: &mut Outline) {
        let ends = (self.place(from), self.place(to.min(self.length)));
        let (Some((first, from)), Some((last, to))) = ends else {
            return;
        };
        if opens {
            out.move_to(self.curves[first].at(from).0);
        }
        for i in first..=last {
            let from = if i == first { from } else { 0.0 };
            let to = if i == last { to } else { 1.0 };
            if from != to {
                if let Some(piece) = self.curves[i].part(from, to) {
                    out.add(piece);
                }
            } else if let Some(at) = out.last() {
                out.line_to(at);
            }
        }
    }
}

fn far(a: Point, b: Point) -> f32 {
    (a.x - b.x).abs().max((a.y - b.y).abs())
}

fn bent(p: &[Point], error: f32) -> bool {
    match *p {
        [a, b, c] => {
            let off = |a: f32, b: f32, c: f32| (b * 0.5 - (a + c) * 0.5 * 0.5).abs();
            off(a.x, b.x, c.x).max(off(a.y, b.y, c.y)) > error
        }
        [a, b, c, d] => {
            let off = |p: Point, t: f32| far(p, super::outline::between(a, d, t)) > error;
            off(b, 1.0 / 3.0) || off(c, 2.0 / 3.0)
        }
        _ => false,
    }
}

pub(super) fn dashed(
    line: &Outline,
    (dash, offset): (&[f32], f32),
    scale: f32,
    budget: &mut Budget,
) -> Result<Option<Outline>, ImageError> {
    let period: f32 = dash.iter().sum();
    let counts = period > 0.0 && period.is_finite() && offset.is_finite();
    if !counts || dash.iter().any(|d| *d < 0.0) {
        return Ok(Some(line.clone()));
    }
    let phase = phase(period, offset);
    let (first, begun) = first_dash(dash, phase);
    let mut lines = opened(line);
    if let Some(lines) = lines.as_mut().filter(|_| line.closed() && first % 2 == 0) {
        let length = Track::new(line, scale, budget)?.length;
        if ends_in_dash(dash, (length + phase) % period) {
            lines.append(&corner(line));
        }
    }
    let line = lines.as_ref().unwrap_or(line);
    let mut out = Outline::default();
    for contour in line.contours() {
        let track = Track::new(&contour, scale, budget)?;
        let closed = contour.closed();
        let (mut at, mut index, mut length) = (0.0, first, f64::from(begun));
        let mut drawn = false;
        while at < f64::from(track.length) {
            budget.spend(DASH_WORK)?;
            drawn = index % 2 == 0 && !(closed && at == 0.0 && index == first);
            if drawn {
                track.cut(at as f32, (at + length) as f32, true, &mut out);
            }
            at += length;
            index = (index + 1) % dash.len();
            length = f64::from(dash[index]);
        }
        if closed && first % 2 == 0 && track.length > 0.0 {
            track.cut(0.0, begun, !drawn, &mut out);
        }
    }
    Ok(out.drawn())
}

fn opened(line: &Outline) -> Option<Outline> {
    if !line.dot() && line.upright_rect().is_none() {
        return None;
    }
    let mut out = Outline::default();
    for (piece, curve) in line.steps() {
        let Some(curve) = curve else {
            continue;
        };
        let (from, mut to) = (curve.start(), curve.end());
        if from == to {
            if matches!(piece, Piece::Close) {
                continue;
            }
            to.x += to.x.max(1.001) * NEAR;
        }
        if out.last() != Some(from) {
            out.move_to(from);
        }
        out.line_to(to);
    }
    Some(out)
}

fn corner(line: &Outline) -> Outline {
    let sides: Vec<Curve> = line.curves().filter(|side| !side.still()).collect();
    let mut out = Outline::default();
    if let [first, .., last] = &sides[..] {
        let at = first.start();
        let near = |p: Point| at - Point::from_xy((at.x - p.x) * NEAR, (at.y - p.y) * NEAR);
        out.move_to(near(last.start()));
        out.line_to(at);
        out.line_to(near(first.end()));
    }
    out
}

fn ends_in_dash(dash: &[f32], mut phase: f32) -> bool {
    for (i, length) in dash.iter().enumerate() {
        if phase > *length {
            phase -= length;
        } else {
            return i % 2 == 0 && phase > 0.0;
        }
    }
    false
}

fn phase(period: f32, offset: f32) -> f32 {
    if offset >= 0.0 {
        return if offset < period {
            offset
        } else {
            offset % period
        };
    }
    let back = if -offset > period {
        -offset % period
    } else {
        -offset
    };
    Some(period - back).filter(|p| *p != period).unwrap_or(0.0)
}

fn first_dash(dash: &[f32], mut phase: f32) -> (usize, f32) {
    for (i, length) in dash.iter().enumerate() {
        if phase > *length || (phase == *length && phase != 0.0) {
            phase -= length;
        } else {
            return (i, length - phase);
        }
    }
    (0, dash[0])
}
