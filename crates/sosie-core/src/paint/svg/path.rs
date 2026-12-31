use super::marker::{Kind, Step};
use super::outline::{times, Outline, Piece, NEAR};
use super::sine::sine_cosine;
use super::tangent::tangent;
use std::f32::consts::PI;
use tiny_skia::{Point, Transform};

pub(super) fn number_end(s: &[u8]) -> usize {
    let mut i = 0;
    if matches!(s.first(), Some(b'+' | b'-')) {
        i += 1;
    }
    let digits = |i: &mut usize| {
        let start = *i;
        while s.get(*i).is_some_and(u8::is_ascii_digit) {
            *i += 1;
        }
        *i > start
    };
    let mut any = digits(&mut i);
    if s.get(i) == Some(&b'.') {
        i += 1;
        any |= digits(&mut i);
    }
    if !any {
        return 0;
    }
    if matches!(s.get(i), Some(b'e' | b'E')) {
        let mut j = i + 1;
        if matches!(s.get(j), Some(b'+' | b'-')) {
            j += 1;
        }
        if digits(&mut j) {
            i = j;
        }
    }
    i
}

pub(super) fn number(s: &str) -> Option<f32> {
    let (value, exponent) = s.split_once(['e', 'E']).unwrap_or((s, "0"));
    if s.is_empty() || number_end(s.as_bytes()) != s.len() || value.ends_with('.') {
        return None;
    }
    let size = value.trim_start_matches(['+', '-']);
    let (integer, fraction) = size.split_once('.').unwrap_or((size, ""));
    let digit = |b: u8| f32::from(b - b'0');
    let mut place = 1.0;
    let integer = integer.bytes().rev().fold(0.0, |sum, b| {
        let sum = sum + place * digit(b);
        place *= 10.0;
        sum
    });
    let mut place = 1.0;
    let fraction = fraction.bytes().fold(0.0, |sum, b| {
        place *= 0.1;
        sum + digit(b) * place
    });
    let size: f32 = integer + fraction;
    let power = libm::pow(10.0, exponent.parse().ok()?) as f32;
    let value = if value.starts_with('-') { -size } else { size } * power;
    value.is_finite().then_some(value)
}

struct Scanner<'a> {
    s: &'a [u8],
    at: usize,
}

impl<'a> Scanner<'a> {
    fn of(s: &'a str) -> Scanner<'a> {
        Scanner {
            s: s.as_bytes(),
            at: 0,
        }
    }

    fn spaces(&mut self) {
        let rest = &self.s[self.at..];
        self.at += rest.iter().take_while(|c| c.is_ascii_whitespace()).count();
    }

    fn taken(&mut self, wanted: u8) -> bool {
        let taken = self.s.get(self.at) == Some(&wanted);
        self.at += usize::from(taken);
        taken
    }

    fn separator(&mut self) -> bool {
        self.spaces();
        let comma = self.taken(b',');
        self.spaces();
        comma
    }

    fn value(&mut self) -> Option<f32> {
        self.spaces();
        let rest = &self.s[self.at..];
        let (own, after) = rest.split_at(number_end(rest));
        let own = std::str::from_utf8(own).ok()?;
        let powerless = matches!(after, [b'e' | b'E', next, ..] if !matches!(next, b'x' | b'm'));
        if powerless && !own.contains(['e', 'E']) {
            return None;
        }
        let value = number(own)?;
        self.at += own.len();
        Some(value)
    }

    fn number(&mut self) -> Option<f32> {
        let value = self.value()?;
        self.separator();
        Some(value)
    }

    fn bracketed(&mut self) -> Option<Vec<f32>> {
        let mut out = Vec::new();
        loop {
            out.push(self.value()?);
            if !self.separator() && self.s.get(self.at) == Some(&b')') {
                return Some(out);
            }
        }
    }

    fn flag(&mut self) -> Option<bool> {
        let f = match self.s.get(self.at)? {
            b'0' => false,
            b'1' => true,
            _ => return None,
        };
        self.at += 1;
        self.separator();
        Some(f)
    }

    fn command(&mut self) -> Option<u8> {
        self.spaces();
        let c = *self.s.get(self.at)?;
        c.is_ascii_alphabetic().then(|| {
            self.at += 1;
            c
        })
    }
}

pub(super) fn parse(d: &str) -> Option<Outline> {
    read(d, None).map(|(outline, _)| outline)?.drawn()
}

pub(super) fn steps(d: &str) -> Vec<Step> {
    let mut steps = Vec::new();
    read(d, Some(&mut steps));
    steps
}

pub(super) fn whole(d: &str) -> Option<Outline> {
    let (outline, whole) = read(d, None)?;
    (whole && outline.bounds().is_some()).then_some(outline)
}

fn read(d: &str, mut steps: Option<&mut Vec<Step>>) -> Option<(Outline, bool)> {
    let mut sc = Scanner::of(d);
    let mut out = Outline::default();
    let (mut x, mut y) = (0.0f32, 0.0f32);
    let (mut sx, mut sy) = (0.0f32, 0.0f32);
    let mut last_ctrl: Option<(f32, f32)> = None;
    let mut last_quad: Option<(f32, f32)> = None;
    let mut cmd = sc.command()?;
    if !matches!(cmd, b'M' | b'm') {
        return None;
    }
    loop {
        let rel = cmd.is_ascii_lowercase();
        let (ox, oy) = if rel { (x, y) } else { (0.0, 0.0) };
        let (from, mark, fresh) = (Point::from_xy(x, y), out.mark(), out.is_shut());
        let kind = match cmd.to_ascii_uppercase() {
            b'M' => Kind::Move,
            b'Z' => Kind::Close,
            _ => Kind::Draw,
        };
        let ok = (|| -> Option<()> {
            match cmd.to_ascii_uppercase() {
                b'M' => {
                    let (nx, ny) = (sc.number()? + ox, sc.number()? + oy);
                    out.move_to((nx, ny).into());
                    (x, y, sx, sy) = (nx, ny, nx, ny);
                    cmd = if rel { b'l' } else { b'L' };
                    last_ctrl = None;
                    last_quad = None;
                    return Some(());
                }
                b'L' => {
                    (x, y) = (sc.number()? + ox, sc.number()? + oy);
                    out.line_to((x, y).into());
                }
                b'H' => {
                    x = sc.number()? + ox;
                    out.line_to((x, y).into());
                }
                b'V' => {
                    y = sc.number()? + oy;
                    out.line_to((x, y).into());
                }
                b'C' | b'S' => {
                    let (x1, y1) = if cmd.eq_ignore_ascii_case(&b'C') {
                        (sc.number()? + ox, sc.number()? + oy)
                    } else {
                        mirrored(last_ctrl, (x, y))
                    };
                    let (x2, y2) = (sc.number()? + ox, sc.number()? + oy);
                    let (nx, ny) = (sc.number()? + ox, sc.number()? + oy);
                    let [a, b, end] = [(x1, y1), (x2, y2), (nx, ny)].map(Point::from);
                    out.add(Piece::Cubic(a, b, end));
                    (x, y) = (nx, ny);
                    last_ctrl = Some((x2, y2));
                    last_quad = None;
                    return Some(());
                }
                b'Q' | b'T' => {
                    let (x1, y1) = if cmd.eq_ignore_ascii_case(&b'Q') {
                        (sc.number()? + ox, sc.number()? + oy)
                    } else {
                        mirrored(last_quad, (x, y))
                    };
                    let (nx, ny) = (sc.number()? + ox, sc.number()? + oy);
                    out.add(Piece::Quad((x1, y1).into(), (nx, ny).into()));
                    (x, y) = (nx, ny);
                    last_quad = Some((x1, y1));
                    last_ctrl = None;
                    return Some(());
                }
                b'A' => {
                    let (rx, ry, rot) = (sc.number()?, sc.number()?, sc.number()?);
                    let (large, sweep) = (sc.flag()?, sc.flag()?);
                    let (nx, ny) = (sc.number()? + ox, sc.number()? + oy);
                    arc(
                        &mut out,
                        (x, y).into(),
                        (rx, ry, rot),
                        (large, sweep),
                        (nx, ny).into(),
                    );
                    (x, y) = (nx, ny);
                }
                b'Z' => {
                    out.close();
                    (x, y) = (sx, sy);
                }
                _ => return None,
            }
            last_ctrl = None;
            last_quad = None;
            Some(())
        })();
        if ok.is_none() {
            return Some((out, false));
        }
        if let Some(steps) = steps.as_deref_mut() {
            let drawn = out.since(mark + usize::from(fresh));
            let points = match kind {
                Kind::Draw if !drawn.is_empty() => drawn,
                _ => &[(x, y).into()],
            };
            steps.push(Step::new(kind, from, points));
        }
        if cmd.eq_ignore_ascii_case(&b'Z') {
            match sc.command() {
                Some(c) => cmd = c,
                None => break,
            }
            continue;
        }
        match sc.s.get(sc.at) {
            None => break,
            Some(c) if c.is_ascii_alphabetic() => cmd = sc.command()?,
            Some(_) => {}
        }
    }
    let whole = sc.at == sc.s.len();
    Some((out, whole))
}

pub(super) fn mix(from: &str, to: &str, blend: impl Fn(f32, f32) -> f32) -> Option<String> {
    if from == to {
        return Some(from.to_string());
    }
    let [mut a, mut b] = [from, to].map(|d| Scanner {
        s: d.as_bytes(),
        at: 0,
    });
    let mut out = String::new();
    loop {
        match (a.command(), b.command()) {
            (Some(c), Some(d)) if c == d && !c.eq_ignore_ascii_case(&b'A') => out.push(c.into()),
            (None, None) if a.at == a.s.len() && b.at == b.s.len() => return Some(out),
            (None, None) => out += &format!(" {}", blend(a.number()?, b.number()?)),
            _ => return None,
        }
    }
}

fn direction(angle: f32) -> Point {
    let near = |v: f32| if v.abs() <= 1.0 / 65536.0 { 0.0 } else { v };
    let (sin, cos) = sine_cosine(angle);
    Point::from_xy(near(cos), near(sin))
}

fn turn(degrees: f32) -> Transform {
    let Point { x, y } = direction(degrees * (PI / 180.0));
    Transform::from_row(x, y, -y, x, 0.0, 0.0)
}

fn mirrored(control: Option<(f32, f32)>, (x, y): (f32, f32)) -> (f32, f32) {
    control.map_or((x, y), |(cx, cy)| (x + (x - cx), y + (y - cy)))
}

fn arc(
    out: &mut Outline,
    from: Point,
    (rx, ry, rotation): (f32, f32, f32),
    (large, sweep): (bool, bool),
    to: Point,
) {
    let (mut rx, mut ry) = (rx.abs(), ry.abs());
    if from == to || rx == 0.0 || ry == 0.0 {
        out.line_to(to);
        return;
    }
    let mut middle = times(from - to, 0.5);
    turn(-rotation).map_point(&mut middle);
    let reach = middle.x * middle.x / (rx * rx) + middle.y * middle.y / (ry * ry);
    if reach > 1.0 {
        rx *= reach.sqrt();
        ry *= reach.sqrt();
    }
    let mut ends = [from, to];
    let unit = Transform::from_scale(1.0 / rx, 1.0 / ry).pre_concat(turn(-rotation));
    unit.map_points(&mut ends);
    let across = ends[1] - ends[0];
    let square = across.x * across.x + across.y * across.y;
    let mut away = (1.0 / square - 0.25).max(0.0).sqrt();
    if large == sweep {
        away = -away;
    }
    let across = times(across, away);
    let center = times(ends[0] + ends[1], 0.5) + Point::from_xy(-across.y, across.x);
    let [first, last] = ends.map(|p| p - center).map(|p| libm::atan2f(p.y, p.x));
    let mut whole = last - first;
    if whole < 0.0 && sweep {
        whole += PI * 2.0;
    } else if whole > 0.0 && !sweep {
        whole -= PI * 2.0;
    }
    if whole.abs() < PI / 1e6 {
        out.line_to(to);
        return;
    }
    let parts = (whole / (2.0 * PI / 3.0)).abs().ceil();
    let step = whole / parts;
    let tangent = tangent(0.5 * step);
    if !tangent.is_finite() {
        return;
    }
    let weight = (0.5 + sine_cosine(step).1 * 0.5).sqrt();
    let quarter = (PI / 2.0 - step.abs()).abs() <= NEAR;
    let on_grid = quarter && [rx, ry, to.x, to.y].iter().all(|v| v.fract() == 0.0);
    let place = turn(rotation).pre_scale(rx, ry);
    let mut at = first;
    for part in 1..=parts as usize {
        at += step;
        let tip = direction(at);
        let end = tip + center;
        let bend = end + Point::from_xy(tangent * tip.y, -tangent * tip.x);
        let mut points = [bend, end];
        place.map_points(&mut points);
        if on_grid {
            points = points.map(|p| Point::from_xy((p.x + 0.5).floor(), (p.y + 0.5).floor()));
        }
        let end = if part == parts as usize {
            to
        } else {
            points[1]
        };
        out.add(Piece::Conic(points[0], end, weight));
    }
}

pub(super) fn rect((x, y, w, h): (f32, f32, f32, f32), (rx, ry): (f32, f32)) -> Option<Outline> {
    if !(w > 0.0 && h > 0.0) {
        return None;
    }
    let (r, b) = (x + w, y + h);
    let (rx, ry) = (rx.min(w / 2.0), ry.min(h / 2.0));
    if rx <= 0.0 || ry <= 0.0 {
        return poly(&[x, y, r, y, r, b, x, b], true);
    }
    if rx >= (r - x) / 2.0 && ry >= (b - y) / 2.0 {
        return oval([x, y, r, b], 3);
    }
    corners([x, y, r, b], [[rx, ry]; 4])
}

pub(super) fn rounded(
    (x, y): (f32, f32),
    (w, h): (f32, f32),
    radii: [[f32; 2]; 4],
) -> Option<Outline> {
    if !(w > 0.0 && h > 0.0) {
        return None;
    }
    let [a, b, c, d] = radii;
    let sums = [
        (w, a[0] + b[0]),
        (w, d[0] + c[0]),
        (h, a[1] + d[1]),
        (h, b[1] + c[1]),
    ];
    let share = |share: f32, (side, sum): (f32, f32)| match sum > side {
        true => share.min(side / sum),
        false => share,
    };
    let share = sums.into_iter().fold(1.0, share);
    let radii = radii.map(|own| own.map(|radius| radius * share));
    match radii.iter().all(|own| *own == radii[0]) {
        true => rect((x, y, w, h), radii[0].into()),
        false => corners([x, y, x + w, y + h], radii),
    }
}

fn corners([x, y, r, b]: [f32; 4], radii: [[f32; 2]; 4]) -> Option<Outline> {
    let [[ax, ay], [bx, by], [cx, cy], [dx, dy]] = radii;
    let mut out = Outline::default();
    out.move_to((x + ax, y).into());
    for [from, corner, to] in [
        [(r - bx, y), (r, y), (r, y + by)],
        [(r, b - cy), (r, b), (r - cx, b)],
        [(x + dx, b), (x, b), (x, b - dy)],
        [(x, y + ay), (x, y), (x + ax, y)],
    ] {
        out.line_to(from.into());
        out.add(quarter(corner, to));
    }
    out.close();
    out.round()
}

fn quarter(corner: (f32, f32), to: (f32, f32)) -> Piece {
    Piece::Conic(corner.into(), to.into(), std::f32::consts::FRAC_1_SQRT_2)
}

pub(super) fn ellipse((cx, cy): (f32, f32), (rx, ry): (f32, f32)) -> Option<Outline> {
    oval([cx - rx, cy - ry, cx + rx, cy + ry], 0)
}

pub(super) fn oval([l, t, r, b]: [f32; 4], first: usize) -> Option<Outline> {
    let (cx, cy) = (l.midpoint(r), t.midpoint(b));
    let mut sides = [
        [(r, b), (cx, b)],
        [(l, b), (l, cy)],
        [(l, t), (cx, t)],
        [(r, t), (r, cy)],
    ];
    sides.rotate_left(first);
    let mut out = Outline::default();
    out.move_to(sides[3][1].into());
    for [corner, to] in sides {
        out.add(quarter(corner, to));
    }
    out.close();
    out.round()
}

pub(super) fn points(list: &str) -> Vec<f32> {
    let mut sc = Scanner::of(list);
    std::iter::from_fn(|| sc.number()).collect()
}

pub(super) fn four(list: &str) -> Option<[f32; 4]> {
    let mut sc = Scanner::of(list);
    let mut comma = false;
    let mut four = [0.0; 4];
    for value in &mut four {
        *value = sc.value()?;
        comma = sc.separator();
    }
    (!comma && sc.at == list.len()).then_some(four)
}

pub(super) fn functions(
    list: &str,
    mut read: impl FnMut(&str, &[f32]) -> Option<()>,
) -> Option<()> {
    let mut sc = Scanner::of(list);
    let mut comma = false;
    sc.spaces();
    while sc.at < list.len() {
        let rest = &list[sc.at..];
        let end = rest.find(|c: char| !c.is_ascii_alphabetic())?;
        sc.at += end;
        sc.spaces();
        if !sc.taken(b'(') {
            return None;
        }
        read(&rest[..end], &sc.bracketed()?)?;
        sc.taken(b')');
        comma = sc.separator();
    }
    (!comma).then_some(())
}

pub(super) fn poly(points: &[f32], close: bool) -> Option<Outline> {
    let (pairs, _) = points.as_chunks::<2>();
    let (first, rest) = pairs.split_first()?;
    let mut out = Outline::default();
    out.move_to(Point::from_xy(first[0], first[1]));
    for [x, y] in rest {
        out.line_to(Point::from_xy(*x, *y));
    }
    if close {
        out.close();
    }
    out.drawn()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bounds(d: &str) -> [f32; 4] {
        let b = parse(d).unwrap().bounds().unwrap();
        [b.left(), b.top(), b.right(), b.bottom()]
    }

    #[test]
    fn a_number_has_the_bits_that_chromium_reads() {
        for (written, bits) in [
            ("1.5", 0x3fc0_0000),
            ("0.786336", 0x3f49_4d50),
            ("-.029", 0xbced_916a),
            ("228.943016", 0x4364_f16a),
            ("-10e-4", 0xba83_126e),
            ("+.0905E4", 0x4462_4001),
            ("1e38", 0x7e96_7699),
            ("1e-99999999999", 0),
            (&format!("{}1", "0".repeat(38)), 0x3f80_0000),
        ] {
            assert_eq!(number(written).map(f32::to_bits), Some(bits), "{written}");
        }
        let long = format!("{}1", "0".repeat(39));
        for written in [
            "", "-", ".", "1.", "1.e2", "1e", "1e39", "0e39", "1einf", "inf", &long,
        ] {
            assert_eq!(number(written), None, "{written}");
        }
    }

    #[test]
    fn path_data_follows_relative_implicit_and_packed_numbers() {
        assert_eq!(bounds("M0 0h46.939v20H0z"), [0.0, 0.0, 46.939, 20.0]);
        assert_eq!(bounds("m1,1l2-.5.5.5"), [1.0, 0.5, 3.5, 1.0]);
        assert_eq!(bounds("M0 0 10 10"), [0.0, 0.0, 10.0, 10.0]);
        assert_eq!(bounds("M0 0L10 0L10 10 L oops"), [0.0, 0.0, 10.0, 10.0]);
    }

    #[test]
    fn an_arc_with_packed_flags_reaches_its_end_point() {
        let b = bounds("M0 10a10 10 0 0010 10");
        assert!(
            (b[2] - 10.0).abs() < 1e-4 && (b[3] - 20.0).abs() < 1e-4,
            "{b:?}"
        );
        let half = bounds("M0 0A5 5 0 0 1 10 0");
        assert!((half[1] + 5.0).abs() < 1e-3, "{half:?}");
    }
}
