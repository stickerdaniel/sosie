use super::color::Color;

const NO_LENGTH: f64 = 1.0 / 32768.0;
const ON_THE_CIRCLE: f64 = 1.0 / 4096.0;

type Point = [f64; 2];

pub(super) enum Form {
    Line { start: Point, step: Point },
    Circles(Circles),
    Disc { center: Point, radius: f64 },
}

pub(super) struct Circles {
    start: Point,
    radius: f64,
    step: Point,
    growth: f64,
}

fn minus(a: Point, b: Point) -> Point {
    [a[0] - b[0], a[1] - b[1]]
}

fn dot(a: Point, b: Point) -> f64 {
    a[0] * b[0] + a[1] * b[1]
}

impl Form {
    pub fn line(start: Point, end: Point) -> Option<Form> {
        let step = minus(end, start);
        (dot(step, step).sqrt() > NO_LENGTH).then_some(Form::Line { start, step })
    }

    pub fn circles(from: (Point, f64), to: (Point, f64), pads: bool) -> Option<Form> {
        let ((start, radius), (center, last)) = (from, to);
        let (step, growth) = (minus(center, start), last - radius);
        if dot(step, step).sqrt() > NO_LENGTH || growth.abs() > NO_LENGTH {
            return Some(Form::Circles(Circles {
                start,
                radius,
                step,
                growth,
            }));
        }
        (pads && radius > NO_LENGTH).then_some(Form::Disc { center, radius })
    }

    pub fn at(&self, p: Point) -> Option<f64> {
        match self {
            Form::Line { start, step } => Some(dot(minus(p, *start), *step) / dot(*step, *step)),
            Form::Circles(circles) => circles.at(p),
            Form::Disc { center, radius } => {
                let away = minus(p, *center);
                Some(f64::from(dot(away, away) >= radius * radius))
            }
        }
    }
}

impl Circles {
    fn at(&self, p: Point) -> Option<f64> {
        let away = minus(p, self.start);
        let length = dot(self.step, self.step);
        let a = length - self.growth * self.growth;
        let b = dot(away, self.step) + self.radius * self.growth;
        let c = dot(away, away) - self.radius * self.radius;
        let drawn = |t: &f64| self.radius + t * self.growth >= 0.0;
        let touches = (length.sqrt() - self.growth.abs()).abs() < ON_THE_CIRCLE * length.sqrt();
        if touches {
            return Some(c / (2.0 * b)).filter(drawn);
        }
        let root = (b * b - a * c).sqrt();
        let (one, other) = ((b + root) / a, (b - root) / a);
        [one.max(other), one.min(other)].into_iter().find(drawn)
    }
}

pub(super) fn mean(stops: &[(f32, Color)]) -> Option<Color> {
    let (first, last) = (stops.first()?, stops.last()?);
    let ends = [(0.0, first.1), *first, *last, (1.0, last.1)];
    let mut sum = [0.0; 4];
    let pairs = stops.windows(2).chain([&ends[..2], &ends[2..]]);
    for pair in pairs {
        let share = (pair[1].0 - pair[0].0) / 2.0;
        for (_, color) in pair {
            let [r, g, b] = color.srgb;
            for (sum, v) in sum.iter_mut().zip([r, g, b, color.alpha]) {
                *sum += share * v;
            }
        }
    }
    let [r, g, b, alpha] = sum;
    let legacy = stops.iter().all(|(_, color)| color.legacy);
    Some(Color {
        srgb: [r, g, b],
        alpha,
        legacy,
    })
}
