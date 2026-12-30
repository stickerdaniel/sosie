use super::length::Length;
use super::transform::{product, Matrix, Operation, Product};
use std::mem::discriminant;

const NEAR: f64 = 1e-5;
const SWAP: Operation = Operation::Matrix([0.0, 1.0, 1.0, 0.0, 0.0, 0.0]);
const ZERO: Length = Length::new(0.0, false);

pub(super) fn lists(from: &[Operation], to: &[Operation], t: f64) -> Option<Vec<Operation>> {
    if from == to {
        return Some(to.to_vec());
    }
    let nearer = if t < 0.5 { from } else { to };
    let mut pairs = from.iter().zip(to);
    let shared = pairs.position(|(a, b)| discriminant(a) != discriminant(b));
    let shared = shared.unwrap_or(from.len().max(to.len()));
    let mut out = Vec::with_capacity(shared + 5);
    for i in 0..shared {
        let (a, b) = (from.get(i).copied(), to.get(i).copied());
        let idle = a.or(b).map(idle)?;
        match one(a.unwrap_or(idle), b.unwrap_or(idle), t) {
            Mixed::Known(operation) => out.push(operation),
            Mixed::Apart => return Some(nearer.to_vec()),
            Mixed::Unread => return None,
        }
    }
    let rest = |of: &[Operation]| of.get(shared..).unwrap_or_default().to_vec();
    let (from, to) = (rest(from), rest(to));
    if from.is_empty() && to.is_empty() {
        return Some(out);
    }
    let sized = [&from, &to].map(|list| list.iter().any(is_sized));
    match (Parts::of(&from), Parts::of(&to)) {
        (Some(a), Some(b)) => match sized == [false; 2] {
            true => out.push(Operation::Matrix(a.mix(&b, t).row())),
            false => out.extend(placed(&from, &to, a.mix(&b, t), t)?),
        },
        _ if sized == [false; 2] => return Some(nearer.to_vec()),
        _ => out.extend(if t < 0.5 { from } else { to }),
    }
    Some(out)
}

enum Mixed {
    Known(Operation),
    Apart,
    Unread,
}

fn one(from: Operation, to: Operation, t: f64) -> Mixed {
    let blend = |a: f64, b: f64| a + (b - a) * t;
    Mixed::Known(match (from, to) {
        (Operation::Rotate(a), Operation::Rotate(b)) => Operation::Rotate(blend(a, b)),
        (Operation::RotateAt(a), Operation::RotateAt(b)) => {
            Operation::RotateAt([0, 1, 2].map(|i| blend(a[i], b[i])))
        }
        (Operation::SkewX(a), Operation::SkewX(b)) => Operation::SkewX(blend(a, b)),
        (Operation::SkewY(a), Operation::SkewY(b)) => Operation::SkewY(blend(a, b)),
        (Operation::Scale(a), Operation::Scale(b)) => {
            Operation::Scale([blend(a[0], b[0]), blend(a[1], b[1])])
        }
        (Operation::Translate(a), Operation::Translate(b)) => {
            match (a[0].mix(b[0], t), a[1].mix(b[1], t)) {
                (Some(x), Some(y)) => Operation::Translate([x, y]),
                _ => return Mixed::Unread,
            }
        }
        (from, to) => match (Parts::of(&[from]), Parts::of(&[to])) {
            (Some(a), Some(b)) => Operation::Matrix(a.mix(&b, t).row()),
            _ => return Mixed::Apart,
        },
    })
}

fn idle(of: Operation) -> Operation {
    match of {
        Operation::Matrix(_) => Operation::Matrix([1.0, 0.0, 0.0, 1.0, 0.0, 0.0]),
        Operation::Rotate(_) => Operation::Rotate(0.0),
        Operation::RotateAt([_, x, y]) => Operation::RotateAt([0.0, x, y]),
        Operation::SkewX(_) => Operation::SkewX(0.0),
        Operation::SkewY(_) => Operation::SkewY(0.0),
        Operation::Scale(_) => Operation::Scale([1.0; 2]),
        Operation::Translate(_) => Operation::Translate([ZERO; 2]),
    }
}

fn is_sized(operation: &Operation) -> bool {
    matches!(operation, Operation::Translate(by) if by.iter().any(|side| side.px().is_none()))
}

fn placed(from: &[Operation], to: &[Operation], mixed: Parts, t: f64) -> Option<[Operation; 5]> {
    let straight = |list: &[Operation]| {
        list.iter().all(|operation| match operation {
            Operation::Translate(by) => by.iter().all(|side| side.is_straight()),
            _ => true,
        })
    };
    (straight(from) && straight(to)).then_some(())?;
    let shift = |size: (f32, f32)| {
        let [a, b] = [from, to].map(|list| Matrix::from(product(list, size, (0.0, 0.0))).row());
        [4, 5].map(|at| a[at] + (b[at] - a[at]) * t)
    };
    let (still, wide, tall) = (shift((0.0, 0.0)), shift((100.0, 0.0)), shift((0.0, 100.0)));
    let share = |sized: [f64; 2], axis: usize| sized[axis] - still[axis];
    let across = [
        Length::sum(still[0], share(wide, 0)),
        Length::sum(still[1], share(tall, 1)),
    ];
    let turned = [
        Length::new(share(wide, 1), true),
        Length::new(share(tall, 0), true),
    ];
    let mixed = Parts {
        shift: [0.0; 2],
        ..mixed
    };
    Some([
        Operation::Translate(across),
        SWAP,
        Operation::Translate(turned),
        SWAP,
        Operation::Matrix(mixed.row()),
    ])
}

struct Parts {
    shift: [f64; 2],
    turn: [f64; 2],
    skew: f64,
    scale: [f64; 2],
}

impl Parts {
    fn of(list: &[Operation]) -> Option<Parts> {
        let own = product(list, (0.0, 0.0), (0.0, 0.0));
        if let Product::Upright { scale, shift } = own {
            let [scale, shift] = [scale, shift].map(|side| side.map(f64::from));
            let turned = scale[0] < 0.0 && scale[1] < 0.0;
            return (scale[0] * scale[1] != 0.0).then(|| Parts {
                shift,
                turn: if turned { [1.0, 0.0] } else { [0.0, 1.0] },
                skew: 0.0,
                scale: if turned { scale.map(|v| -v) } else { scale },
            });
        }
        let [a, b, c, d, x, y] = Matrix::from(own).row();
        let area = a * d - b * c;
        let flip = match area {
            0.0 => return None,
            area if area > 0.0 => [1.0; 2],
            _ if a < d => [-1.0, 1.0],
            _ => [1.0, -1.0],
        };
        let across = flip[0] * a.hypot(b);
        let (cos, sin) = (a / across, b / across);
        let shear = cos * c + sin * d;
        let down = flip[1] * (c - cos * shear).hypot(d - sin * shear);
        let (sin, cos) = libm::sincos(libm::atan2(sin, cos) / 2.0);
        Some(Parts {
            shift: [x, y],
            turn: [sin, cos],
            skew: shear / down,
            scale: [across, down],
        })
    }

    fn mix(&self, to: &Parts, t: f64) -> Parts {
        let blend = |a: f64, b: f64| a * (1.0 - t) + b * t;
        let both = |a: [f64; 2], b: [f64; 2]| [blend(a[0], b[0]), blend(a[1], b[1])];
        Parts {
            shift: both(self.shift, to.shift),
            turn: turned(self.turn, to.turn, t),
            skew: blend(self.skew, to.skew),
            scale: both(self.scale, to.scale),
        }
    }

    fn row(&self) -> [f64; 6] {
        let [z, w] = self.turn;
        let (cos, sin) = (1.0 - 2.0 * z * z, 2.0 * z * w);
        let (across, down) = (self.scale[0], self.scale[1]);
        [
            cos * across,
            sin * across,
            (cos * self.skew - sin) * down,
            (sin * self.skew + cos) * down,
            self.shift[0],
            self.shift[1],
        ]
    }
}

fn turned(from: [f64; 2], to: [f64; 2], t: f64) -> [f64; 2] {
    let same = from[0] * to[0] + from[1] * to[1];
    let side = if same < 0.0 { -1.0 } else { 1.0 };
    let cos = same.abs().min(1.0);
    let sin = (1.0 - cos * cos).sqrt();
    if sin < NEAR {
        return from;
    }
    let half = libm::acos(cos);
    let (a, b) = (
        side * libm::sin((1.0 - t) * half) / sin,
        libm::sin(t * half) / sin,
    );
    [0, 1].map(|i| a * from[i] + b * to[i])
}
