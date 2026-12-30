use super::bounds::Bounds;
use super::canvas::Region;
use std::f64::consts::PI;
use std::fmt::Write;
use tiny_skia::{Rect, Transform};

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(super) struct Length {
    value: f64,
    percent: bool,
}

impl Length {
    pub const fn new(value: f64, percent: bool) -> Length {
        Length { value, percent }
    }

    pub fn mix(self, to: Length, t: f64) -> Option<Length> {
        let percent = match (self.value == 0.0, to.value == 0.0) {
            (true, _) => to.percent,
            (_, true) => self.percent,
            _ if self.percent == to.percent => self.percent,
            _ => return None,
        };
        let value = self.value + (to.value - self.value) * t;
        Some(Length { value, percent })
    }

    pub fn write(self) -> String {
        let unit = if self.percent { "%" } else { "px" };
        format!("{}{unit}", self.value)
    }

    pub fn of(self, side: f32) -> f32 {
        match self.percent {
            true => side * self.value as f32 / 100.0,
            false => self.value as f32,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Operation {
    Matrix([f64; 6]),
    Rotate(f64),
    RotateAt([f64; 3]),
    Scale([f64; 2]),
    SkewX(f64),
    SkewY(f64),
    Translate([Length; 2]),
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Unusable {
    Invalid,
    Unsupported,
}

const ZERO: Length = Length {
    value: 0.0,
    percent: false,
};
const HALF: Length = Length {
    value: 50.0,
    percent: true,
};
const WHOLE: Length = Length {
    value: 100.0,
    percent: true,
};
const SPATIAL: [&str; 11] = [
    "matrix3d",
    "perspective",
    "rotate3d",
    "rotatex",
    "rotatey",
    "rotatez",
    "scale3d",
    "scalez",
    "skew",
    "translate3d",
    "translatez",
];
const RELATIVE: [&str; 15] = [
    "ch", "em", "ex", "ic", "lh", "rem", "rlh", "vb", "vh", "vi", "vmax", "vmin", "vw", "cap",
    "rex",
];

fn split(s: &str) -> Option<(f64, String)> {
    let end = super::path::number_end(s.as_bytes());
    let value = s[..end].parse().ok().filter(|v: &f64| v.is_finite())?;
    Some((value, s[end..].to_ascii_lowercase()))
}

fn length(s: &str) -> Result<Length, Unusable> {
    let (value, unit) = split(s).ok_or(Unusable::Invalid)?;
    let px = |scale: f64| Length {
        value: value * scale,
        percent: false,
    };
    match unit.as_str() {
        "%" => Ok(Length {
            value,
            percent: true,
        }),
        "" if value == 0.0 => Ok(ZERO),
        "px" => Ok(px(1.0)),
        "pt" => Ok(px(4.0 / 3.0)),
        "pc" => Ok(px(16.0)),
        "in" => Ok(px(96.0)),
        "cm" => Ok(px(96.0 / 2.54)),
        "mm" => Ok(px(96.0 / 25.4)),
        "q" => Ok(px(96.0 / 101.6)),
        unit if RELATIVE.contains(&unit) => Err(Unusable::Unsupported),
        _ => Err(Unusable::Invalid),
    }
}

pub(super) fn distance(value: &str) -> Result<Length, Unusable> {
    match value.to_ascii_lowercase().as_str() {
        "initial" | "revert" | "revert-layer" | "unset" => Ok(ZERO),
        v if v == "inherit" || v.contains('(') => Err(Unusable::Unsupported),
        v => length(v),
    }
}

pub(super) fn angle(s: &str) -> Result<f64, Unusable> {
    let (value, unit) = split(s).ok_or(Unusable::Invalid)?;
    match unit.as_str() {
        "deg" => Ok(value),
        "" if value == 0.0 => Ok(0.0),
        "grad" => Ok(value * 0.9),
        "rad" => Ok(value.to_degrees()),
        "turn" => Ok(value * 360.0),
        _ => Err(Unusable::Invalid),
    }
}

fn number(s: &str) -> Result<f64, Unusable> {
    match split(s) {
        Some((value, unit)) if unit.is_empty() => Ok(value),
        Some((_, unit)) if unit == "%" => Err(Unusable::Unsupported),
        _ => Err(Unusable::Invalid),
    }
}

pub(super) fn css(value: &str) -> Result<Vec<Operation>, Unusable> {
    let value = value.trim().to_ascii_lowercase();
    match value.as_str() {
        "none" | "initial" | "unset" => return Ok(Vec::new()),
        "inherit" | "revert" | "revert-layer" => return Err(Unusable::Unsupported),
        "" => return Err(Unusable::Invalid),
        _ => {}
    }
    let mut out = Vec::new();
    let mut rest = value.as_str();
    while !rest.is_empty() {
        let (name, tail) = rest.split_once('(').ok_or(Unusable::Invalid)?;
        let (args, tail) = tail.split_once(')').ok_or(Unusable::Invalid)?;
        if args.contains('(') || matches!(name, "var" | "env") || SPATIAL.contains(&name) {
            return Err(Unusable::Unsupported);
        }
        let args: Vec<&str> = args.split(',').map(str::trim).collect();
        out.push(match (name, args.as_slice()) {
            ("translate", [x]) | ("translatex", [x]) => Operation::Translate([length(x)?, ZERO]),
            ("translate", [x, y]) => Operation::Translate([length(x)?, length(y)?]),
            ("translatey", [y]) => Operation::Translate([ZERO, length(y)?]),
            ("scale", [s]) => Operation::Scale([number(s)?; 2]),
            ("scale", [x, y]) => Operation::Scale([number(x)?, number(y)?]),
            ("scalex", [x]) => Operation::Scale([number(x)?, 1.0]),
            ("scaley", [y]) => Operation::Scale([1.0, number(y)?]),
            ("rotate", [a]) => Operation::Rotate(angle(a)?),
            ("skewx", [a]) => Operation::SkewX(angle(a)?),
            ("skewy", [a]) => Operation::SkewY(angle(a)?),
            ("matrix", [a, b, c, d, e, f]) => Operation::Matrix([
                number(a)?,
                number(b)?,
                number(c)?,
                number(d)?,
                number(e)?,
                number(f)?,
            ]),
            _ => return Err(Unusable::Invalid),
        });
        rest = tail.trim_start();
    }
    Ok(out)
}

pub(super) fn attribute(value: &str) -> Vec<Operation> {
    let px = |value: f32| Length {
        value: value.into(),
        percent: false,
    };
    let mut out = Vec::new();
    let valid = super::path::functions(value, |name, args| {
        out.push(match (name, args) {
            ("translate", &[x]) => Operation::Translate([px(x), ZERO]),
            ("translate", &[x, y]) => Operation::Translate([px(x), px(y)]),
            ("scale", &[s]) => Operation::Scale([s.into(); 2]),
            ("scale", &[x, y]) => Operation::Scale([x.into(), y.into()]),
            ("rotate", &[a]) => Operation::Rotate(a.into()),
            ("rotate", &[a, x, y]) => Operation::RotateAt([a, x, y].map(f64::from)),
            ("skewX", &[a]) => Operation::SkewX(a.into()),
            ("skewY", &[a]) => Operation::SkewY(a.into()),
            ("matrix", &[a, b, c, d, e, f]) => Operation::Matrix([a, b, c, d, e, f].map(f64::from)),
            _ => return None,
        });
        Some(())
    });
    valid.map_or_else(Vec::new, |()| out)
}

pub(super) fn mix(from: &[Operation], to: &[Operation], t: f64) -> Option<Vec<Operation>> {
    if from == to {
        return Some(from.to_vec());
    }
    let blend = |a: f64, b: f64| a + (b - a) * t;
    let one = |a: Operation, b: Operation| {
        Some(match (a, b) {
            (Operation::Rotate(a), Operation::Rotate(b)) => Operation::Rotate(blend(a, b)),
            (Operation::SkewX(a), Operation::SkewX(b)) => Operation::SkewX(blend(a, b)),
            (Operation::SkewY(a), Operation::SkewY(b)) => Operation::SkewY(blend(a, b)),
            (Operation::Scale(a), Operation::Scale(b)) => {
                Operation::Scale([blend(a[0], b[0]), blend(a[1], b[1])])
            }
            (Operation::Translate(a), Operation::Translate(b)) => {
                let axis = |a: Length, b: Length| {
                    let same = a.percent == b.percent || a.value == 0.0 || b.value == 0.0;
                    same.then(|| Length {
                        value: blend(a.value, b.value),
                        percent: if b.value == 0.0 { a.percent } else { b.percent },
                    })
                };
                Operation::Translate([axis(a[0], b[0])?, axis(a[1], b[1])?])
            }
            _ => return None,
        })
    };
    let idle = |of: Operation| match of {
        Operation::Rotate(_) => Operation::Rotate(0.0),
        Operation::SkewX(_) => Operation::SkewX(0.0),
        Operation::SkewY(_) => Operation::SkewY(0.0),
        Operation::Scale(_) => Operation::Scale([1.0; 2]),
        Operation::Translate(_) => Operation::Translate([ZERO; 2]),
        other => other,
    };
    (0..from.len().max(to.len()))
        .map(|i| match (from.get(i).copied(), to.get(i).copied()) {
            (Some(a), Some(b)) => one(a, b),
            (Some(a), None) => one(a, idle(a)),
            (None, Some(b)) => one(idle(b), b),
            (None, None) => None,
        })
        .collect()
}

pub(super) fn write(operations: &[Operation]) -> String {
    let mut out = String::new();
    let unit = |l: Length| if l.percent { "%" } else { "px" };
    for operation in operations {
        let _ = match *operation {
            Operation::Matrix([a, b, c, d, e, f]) => {
                write!(out, "matrix({a},{b},{c},{d},{e},{f})")
            }
            Operation::Rotate(a) => write!(out, "rotate({a}deg)"),
            Operation::RotateAt([a, x, y]) => write!(
                out,
                "translate({x}px,{y}px)rotate({a}deg)translate({}px,{}px)",
                -x, -y
            ),
            Operation::Scale([x, y]) => write!(out, "scale({x},{y})"),
            Operation::SkewX(a) => write!(out, "skewX({a}deg)"),
            Operation::SkewY(a) => write!(out, "skewY({a}deg)"),
            Operation::Translate([x, y]) => write!(
                out,
                "translate({}{},{}{})",
                x.value,
                unit(x),
                y.value,
                unit(y)
            ),
        };
    }
    if out.is_empty() {
        out.push_str("none");
    }
    out
}

fn resolved([x, y]: [Length; 2], (w, h): (f32, f32)) -> (f32, f32) {
    (x.of(w), y.of(h))
}

#[derive(Clone, Copy)]
enum Product {
    Upright { scale: [f32; 2], shift: [f32; 2] },
    Turned(Matrix),
}

impl Product {
    fn moved(self, (x, y): (f32, f32)) -> Product {
        match self {
            Product::Upright { scale, shift } => Product::Upright {
                scale,
                shift: [shift[0] + x * scale[0], shift[1] + y * scale[1]],
            },
            Product::Turned(matrix) => Product::Turned(matrix.pre_concat(Matrix::translate(x, y))),
        }
    }

    fn scaled(self, (x, y): (f32, f32)) -> Product {
        match self {
            Product::Upright { scale, shift } => Product::Upright {
                scale: [scale[0] * x, scale[1] * y],
                shift,
            },
            Product::Turned(matrix) => Product::Turned(matrix.pre_concat(Matrix::scale(x, y))),
        }
    }

    fn turned(self, by: Matrix) -> Product {
        Product::Turned(Matrix::from(self).pre_concat(by))
    }

    fn rotated(self, degrees: f64) -> Product {
        match degrees % 360.0 {
            0.0 => self,
            _ => self.turned(Matrix::rotate(degrees)),
        }
    }
}

impl From<Product> for Matrix {
    fn from(product: Product) -> Matrix {
        match product {
            Product::Upright { scale, shift } => {
                Matrix::translate(shift[0], shift[1]).pre_concat(Matrix::scale(scale[0], scale[1]))
            }
            Product::Turned(matrix) => matrix,
        }
    }
}

pub(super) fn matrix(operations: &[Operation], size: (f32, f32), origin: (f32, f32)) -> Matrix {
    let moves = |operation: &Operation| matches!(operation, Operation::Translate(_));
    let (x, y) = match operations.iter().all(moves) {
        true => (0.0, 0.0),
        false => origin,
    };
    let start = Product::Upright {
        scale: [1.0; 2],
        shift: [x, y],
    };
    let steps = operations
        .iter()
        .fold(start, |product, operation| match *operation {
            Operation::Matrix(m) => product.turned(Matrix::from_row(m)),
            Operation::Rotate(a) => product.rotated(a),
            Operation::RotateAt([a, x, y]) => {
                let (x, y) = (x as f32, y as f32);
                product.moved((x, y)).rotated(a).moved((-x, -y))
            }
            Operation::Scale([x, y]) => product.scaled((x as f32, y as f32)),
            Operation::SkewX(0.0) | Operation::SkewY(0.0) => product,
            Operation::SkewX(a) => product.turned(Matrix::skew_x(a)),
            Operation::SkewY(a) => product.turned(Matrix::skew_y(a)),
            Operation::Translate(by) => product.moved(resolved(by, size)),
        });
    steps.moved((-x, -y)).into()
}

#[derive(Clone, Copy, PartialEq)]
pub(super) struct Matrix(pub [f64; 6]);

impl Default for Matrix {
    fn default() -> Matrix {
        Matrix::scale(1.0, 1.0)
    }
}

impl From<Matrix> for Transform {
    fn from(Matrix(m): Matrix) -> Transform {
        let [sx, ky, kx, sy, tx, ty] = m.map(|v| v as f32);
        Transform::from_row(sx, ky, kx, sy, tx, ty)
    }
}

impl Matrix {
    pub fn from_row(row: [f64; 6]) -> Matrix {
        Matrix(row)
    }

    pub fn translate(x: f32, y: f32) -> Matrix {
        Matrix([1.0, 0.0, 0.0, 1.0, x.into(), y.into()])
    }

    pub fn scale(x: f32, y: f32) -> Matrix {
        Matrix([x.into(), 0.0, 0.0, y.into(), 0.0, 0.0])
    }

    pub fn skew_x(degrees: f64) -> Matrix {
        Matrix([1.0, 0.0, slope(degrees), 1.0, 0.0, 0.0])
    }

    pub fn skew_y(degrees: f64) -> Matrix {
        Matrix([1.0, slope(degrees), 0.0, 1.0, 0.0, 0.0])
    }

    pub fn rotate(degrees: f64) -> Matrix {
        let (sin, cos) = match degrees.rem_euclid(360.0) {
            0.0 => (0.0, 1.0),
            90.0 => (1.0, 0.0),
            180.0 => (0.0, -1.0),
            270.0 => (-1.0, 0.0),
            _ => libm::sincos(degrees * (PI / 180.0)),
        };
        Matrix([cos, sin, -sin, cos, 0.0, 0.0])
    }

    pub fn only_moves(&self) -> bool {
        self.0[..4] == [1.0, 0.0, 0.0, 1.0]
    }

    pub fn around(self, (x, y): (f32, f32)) -> Matrix {
        let there = Matrix::translate(x, y);
        there.pre_concat(self).pre_concat(Matrix::translate(-x, -y))
    }

    pub fn pre_concat(self, Matrix([a, b, c, d, e, f]): Matrix) -> Matrix {
        let Matrix([sx, ky, kx, sy, tx, ty]) = self;
        let at = |x: f64, y: f64| (sx * x + kx * y, ky * x + sy * y);
        let ((a, b), (c, d), (e, f)) = (at(a, b), at(c, d), at(e, f));
        Matrix([a, b, c, d, e + tx, f + ty])
    }

    pub fn mapped(self, area: Rect) -> Option<Rect> {
        let Matrix([sx, ky, kx, sy, tx, ty]) = self;
        let across = [area.left(), area.right()].map(f64::from);
        let down = [area.top(), area.bottom()].map(f64::from);
        let ends = |a: f64, b: f64, by: f64| {
            let [(near, far), (above, below)] =
                [across.map(|v| v * a), down.map(|v| v * b)].map(|[u, v]| (u.min(v), u.max(v)));
            [near + above + by, far + below + by].map(|v| v as f32)
        };
        let ([left, right], [top, bottom]) = (ends(sx, kx, tx), ends(ky, sy, ty));
        Rect::from_ltrb(left, top, right, bottom)
    }
}

#[derive(Clone, Copy)]
pub(super) struct Space {
    start: Transform,
    since: Matrix,
    corner: (i64, i64),
}

impl From<Transform> for Space {
    fn from(start: Transform) -> Space {
        Space {
            start,
            since: Matrix::default(),
            corner: (0, 0),
        }
    }
}

impl Space {
    pub fn of_image(outer: Space, [x, y, w, h]: [f32; 4], size: (f32, f32)) -> Space {
        let whole = whole(size);
        let part = |to: f32, side: f32, whole: f32| to / (side * (whole / side));
        let (sx, sy) = (part(w, size.0, whole.0), part(h, size.1, whole.1));
        outer.placed(Transform::from_row(sx, 0.0, 0.0, sy, x, y))
    }

    pub fn pre_concat(self, own: Matrix) -> Space {
        let since = self.since.pre_concat(own);
        Space { since, ..self }
    }

    pub fn placed(self, inner: Transform) -> Space {
        let outer = self.settled();
        Space {
            start: joined(outer.start, inner),
            ..outer
        }
    }

    pub fn settled(self) -> Space {
        Space {
            start: joined(self.start, self.since.into()),
            since: Matrix::default(),
            ..self
        }
    }

    pub fn within(self, layer: &Region) -> Space {
        let (left, top) = self.corner;
        Space {
            corner: (left + layer.left, top + layer.top),
            ..self
        }
    }

    pub fn rounded(self) -> Transform {
        let whole = self.settled().start;
        Transform {
            tx: whole.tx - self.corner.0 as f32,
            ty: whole.ty - self.corner.1 as f32,
            ..whole
        }
    }
}

pub(super) fn whole((w, h): (f32, f32)) -> (f32, f32) {
    (w.round().max(1.0), h.round().max(1.0))
}

pub(super) fn snap(size: (f32, f32)) -> Matrix {
    let (whole, inner) = (whole(size), laid_out(size));
    Matrix::scale(whole.0 / inner.0, whole.1 / inner.1)
}

pub(super) fn laid_out((w, h): (f32, f32)) -> (f32, f32) {
    let floored = |side: f32| (side * 64.0).floor() / 64.0;
    (floored(w), floored(h))
}

fn joined(outer: Transform, own: Transform) -> Transform {
    let x = |x: f32, y: f32, z: f32| outer.sx * x + (outer.kx * y + z);
    let y = |x: f32, y: f32, z: f32| outer.ky * x + (outer.sy * y + z);
    Transform {
        sx: x(own.sx, own.ky, 0.0),
        ky: y(own.sx, own.ky, 0.0),
        kx: x(own.kx, own.sy, 0.0),
        sy: y(own.kx, own.sy, 0.0),
        tx: x(own.tx, own.ty, outer.tx),
        ty: y(own.tx, own.ty, outer.ty),
    }
}

fn slope(degrees: f64) -> f64 {
    libm::tan(degrees * (PI / 180.0))
}

pub(super) type Origin = [Length; 2];

pub(super) const CENTER: Origin = [HALF; 2];

pub(super) fn origin(value: &str, attribute: bool) -> Result<Option<Origin>, Unusable> {
    let value = value.trim().to_ascii_lowercase();
    match value.as_str() {
        "initial" | "unset" => return Ok(None),
        "inherit" | "revert" | "revert-layer" => return Err(Unusable::Unsupported),
        v if v.contains('(') => return Err(Unusable::Unsupported),
        _ => {}
    }
    let words: Vec<&str> = value.split_ascii_whitespace().collect();
    if words.is_empty() || words.len() > 3 {
        return Err(Unusable::Invalid);
    }
    let vertical = |w: &str| matches!(w, "top" | "bottom");
    let turned = vertical(words[0]) || matches!(words.get(1), Some(&("left" | "right")));
    let mut at = CENTER;
    for (i, &word) in words.iter().take(2).enumerate() {
        let axis = usize::from((i == 1) != turned);
        at[axis] = match (word, axis) {
            ("left", 0) | ("top", 1) => ZERO,
            ("right", 0) | ("bottom", 1) => WHOLE,
            ("center", _) => HALF,
            _ if turned => return Err(Unusable::Invalid),
            _ => match split(word) {
                Some((value, unit)) if attribute && unit.is_empty() => Length {
                    value,
                    percent: false,
                },
                _ => length(word)?,
            },
        };
    }
    Ok(Some(at))
}

pub(super) fn point(origin: Origin, area: Bounds) -> (f32, f32) {
    let (x, y) = resolved(origin, area.size);
    (area.at.0 + x, area.at.1 + y)
}
