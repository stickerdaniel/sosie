use super::canvas::{levels, Canvas, Region};
use super::noise;

const HUE_WORK: u64 = 8;
const SPREAD_WORK: u64 = 4;
const MOST_HUES: usize = 8;

#[derive(Clone, Default)]
pub(super) struct Tone(Vec<Hue>);

#[derive(Clone)]
pub(super) enum Hue {
    Linear,
    Encoded,
    Colors(Box<[f32; 20]>),
}

impl Tone {
    pub fn then(&mut self, hue: Hue) {
        match (self.0.last(), &hue) {
            (Some(Hue::Linear), Hue::Encoded) | (Some(Hue::Encoded), Hue::Linear) => {
                self.0.pop();
            }
            _ => self.0.push(hue),
        }
    }

    pub fn work(&self) -> u64 {
        self.0.len() as u64 * HUE_WORK
    }

    pub fn is_long(&self) -> bool {
        self.0.len() >= MOST_HUES
    }

    pub fn is_plain(&self) -> bool {
        self.0.is_empty()
    }

    pub fn of(&self, pixel: [u8; 4]) -> [f32; 4] {
        match self.0.split_first() {
            None => levels(pixel),
            Some((Hue::Linear, rest)) => onward(rest, noise::linear(pixel)),
            Some((Hue::Encoded, rest)) => onward(rest, noise::encoded(pixel)),
            Some(_) => self.shown(levels(pixel)),
        }
    }

    pub fn shown(&self, color: [f32; 4]) -> [f32; 4] {
        onward(&self.0, color)
    }

    pub fn settle(self, canvas: &mut Canvas) {
        let of_alpha = |by: &[f32; 20]| (0..4).all(|k| by[k * 5..][..3] == [0.0; 3]);
        let whole = |p| self.of(p).map(|v| (v + 0.5) as u8);
        match self.0.first() {
            None => {}
            Some(Hue::Colors(by)) if of_alpha(by) => {
                let known: Vec<[u8; 4]> = (0..=255).map(|a| whole([0, 0, 0, a])).collect();
                for pixel in canvas.px.as_chunks_mut::<4>().0 {
                    *pixel = known[usize::from(pixel[3])];
                }
            }
            Some(_) => canvas.each(whole),
        }
    }
}

fn onward(hues: &[Hue], color: [f32; 4]) -> [f32; 4] {
    hues.iter().fold(color, |[r, g, b, a], hue| {
        let share = if a > 0.0 { 1.0 / a } else { 0.0 };
        let own = [r, g, b].map(|c| (c * share).min(1.0));
        let ([r, g, b], a) = match hue {
            Hue::Linear => (own.map(noise::straight), a),
            Hue::Encoded => (own.map(noise::curve), a),
            Hue::Colors(by) => {
                let color = [own[0], own[1], own[2], a / 255.0, 1.0];
                let row = |k: usize| by[k * 5..][..5].iter().zip(color).map(|(m, c)| m * c);
                let shown = |k| row(k).sum::<f32>().clamp(0.0, 1.0);
                ([shown(0), shown(1), shown(2)], shown(3) * 255.0)
            }
        };
        [r * a, g * a, b * a, a]
    })
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Mix {
    Normal,
    Multiply,
    Screen,
    Overlay,
    Darken,
    Lighten,
    HardLight,
    Difference,
    Exclusion,
    In,
    Out,
    Atop,
    Xor,
    Lighter,
    Arithmetic([f32; 4]),
}

impl Mix {
    pub fn mode(name: &str) -> Option<Mix> {
        Some(match name {
            "multiply" => Mix::Multiply,
            "screen" => Mix::Screen,
            "overlay" => Mix::Overlay,
            "darken" => Mix::Darken,
            "lighten" => Mix::Lighten,
            "hard-light" => Mix::HardLight,
            "difference" => Mix::Difference,
            "exclusion" => Mix::Exclusion,
            "color" | "color-burn" | "color-dodge" | "hue" | "luminosity" | "saturation"
            | "soft-light" => return None,
            _ => Mix::Normal,
        })
    }

    fn channel(self, (s, sa): (f32, f32), (d, da): (f32, f32)) -> f32 {
        let hard = |s: f32, sa: f32, d: f32, da: f32| {
            let shared = match 2.0 * s <= sa {
                true => 2.0 * s * d,
                false => sa * da - 2.0 * (da - d) * (sa - s),
            };
            s * (1.0 - da) + d * (1.0 - sa) + shared
        };
        match self {
            Mix::Normal => s + d * (1.0 - sa),
            Mix::Multiply => s * (1.0 - da) + d * (1.0 - sa) + s * d,
            Mix::Screen => s + d - s * d,
            Mix::Overlay => hard(d, da, s, sa),
            Mix::Darken => s + d - (s * da).max(d * sa),
            Mix::Lighten => s + d - (s * da).min(d * sa),
            Mix::HardLight => hard(s, sa, d, da),
            Mix::Difference => s + d - 2.0 * (s * da).min(d * sa),
            Mix::Exclusion => s + d - 2.0 * s * d,
            Mix::In => s * da,
            Mix::Out => s * (1.0 - da),
            Mix::Atop => s * da + d * (1.0 - sa),
            Mix::Xor => s * (1.0 - da) + d * (1.0 - sa),
            Mix::Lighter => s + d,
            Mix::Arithmetic([both, above, below, all]) => {
                both * s * d + above * s + below * d + all
            }
        }
    }

    fn of(self, above: [f32; 4], below: [f32; 4]) -> [u8; 4] {
        let [s, d] = [above, below].map(|p| p.map(|v| v * (1.0 / 255.0)));
        let mut own = [0, 1, 2, 3].map(|k| self.channel((s[k], s[3]), (d[k], d[3])));
        if matches!(self, Mix::Difference | Mix::Exclusion) {
            own[3] = s[3] + d[3] - s[3] * d[3];
        }
        own.map(byte)
    }

    fn whole(self, above: [u8; 4], below: [u8; 4]) -> Option<[u8; 4]> {
        let [s, d] = [above, below].map(|p| p.map(u32::from));
        let (sa, da) = (s[3], d[3]);
        let share = |v: u32| v.div_ceil(256);
        let hard = |top: u32, ta: u32, low: u32, la: u32| match 2 * top <= ta {
            true => 2 * top * low,
            false => ta * la - 2 * (ta - top) * (la - low),
        };
        let of = |s: u32, d: u32| {
            let apart = s * (255 - da) + d * (255 - sa);
            Some(match self {
                Mix::Multiply => share(apart + s * d),
                Mix::Overlay => share(apart + hard(d, da, s, sa)),
                Mix::HardLight => share(apart + hard(s, sa, d, da)),
                Mix::Darken => s + d - share((s * da).max(d * sa)),
                Mix::Lighten => s + d - share((s * da).min(d * sa)),
                Mix::Difference => s + d - 2 * share((s * da).min(d * sa)),
                Mix::Exclusion => s + d - 2 * share(s * d),
                _ => return None,
            })
        };
        let [r, g, b] = [0, 1, 2].map(|k| of(s[k], d[k]));
        let alpha = sa + share(da * (255 - sa));
        Some([r?, g?, b?, alpha].map(|v| v.min(255) as u8))
    }

    fn is_whole(self) -> bool {
        self.whole([0; 4], [0; 4]).is_some()
    }

    pub fn onto(self, above: (&Canvas, Tone), below: (&mut Canvas, Tone)) {
        let ((above, tone), (below, own)) = (above, below);
        match (self, tone.is_plain() && own.is_plain()) {
            (Mix::Arithmetic(by), true) => pairs(above, below, |s, d| {
                Mix::Arithmetic(by).of(levels(s), levels(d))
            }),
            (_, true) if self.is_whole() => {
                pairs(above, below, |s, d| self.whole(s, d).unwrap_or_default());
            }
            _ => pairs(above, below, |s, d| self.of(tone.of(s), own.of(d))),
        }
    }
}

fn pairs(above: &Canvas, below: &mut Canvas, of: impl Fn([u8; 4], [u8; 4]) -> [u8; 4]) {
    let mut last = (([0; 4], [0; 4]), of([0; 4], [0; 4]));
    let from = above.px.as_chunks::<4>().0;
    for (d, s) in below.px.as_chunks_mut::<4>().0.iter_mut().zip(from) {
        if last.0 != (*s, *d) {
            last = ((*s, *d), of(*s, *d));
        }
        *d = last.1;
    }
}

pub(super) fn rounded(v: f32) -> f32 {
    f32::from(byte(v)) / 255.0
}

fn byte(v: f32) -> u8 {
    (v * 255.0 + 0.5) as u8
}

pub(super) fn bounded([r, g, b, a]: [u8; 4]) -> [u8; 4] {
    [r.min(a), g.min(a), b.min(a), a]
}

pub(super) const ALPHA: [f32; 20] = {
    let mut only = [0.0; 20];
    only[18] = 1.0;
    only
};

pub(super) fn tint([r, g, b, a]: [f32; 4]) -> [f32; 20] {
    let mut tint = [0.0; 20];
    (tint[4], tint[9], tint[14], tint[18]) = (r, g, b, a);
    tint
}

pub(super) fn saturate(s: f32) -> [f32; 20] {
    let row = |own: usize| {
        let weights = [0.213, 0.715, 0.072];
        [0, 1, 2].map(|k| match k == own {
            true => weights[k] + (1.0 - weights[k]) * s,
            false => weights[k] - weights[k] * s,
        })
    };
    rows([row(0), row(1), row(2)])
}

pub(super) fn turn(degrees: f32) -> [f32; 20] {
    let (sin, cos) = libm::sincosf(degrees.to_radians());
    let turned = |[light, c, s]: [f32; 3]| light + cos * c + sin * s;
    rows(
        [
            [
                [0.213, 0.787, -0.213],
                [0.715, -0.715, -0.715],
                [0.072, -0.072, 0.928],
            ],
            [
                [0.213, -0.213, 0.143],
                [0.715, 0.285, 0.140],
                [0.072, -0.072, -0.283],
            ],
            [
                [0.213, -0.213, -0.787],
                [0.715, -0.715, 0.715],
                [0.072, 0.928, 0.072],
            ],
        ]
        .map(|row| row.map(turned)),
    )
}

pub(super) const LUMINANCE: [f32; 20] = {
    let mut only = [0.0; 20];
    (only[15], only[16], only[17]) = (0.2125, 0.7154, 0.0721);
    only
};

fn rows(rows: [[f32; 3]; 3]) -> [f32; 20] {
    let mut out = [0.0; 20];
    for (k, row) in rows.iter().enumerate() {
        out[k * 5..][..3].copy_from_slice(row);
    }
    out[18] = 1.0;
    out
}

type Offset = (f32, f32);

pub(super) fn moved(
    from: &Canvas,
    to: &mut Canvas,
    by: Offset,
    edges: Option<Region>,
) -> Option<Offset> {
    let near = |v: f32| (v + 0.5).floor();
    let (left, top) = (near(by.0), near(by.1));
    let rest = (by.0 - left, by.1 - top);
    let at = to.whole().moved(left as i64, top as i64);
    to.composite(from, &at, 255, None);
    if let Some(edges) = edges {
        let edges = edges.moved(left as i64, top as i64);
        let (w, h) = (to.w as usize, to.h as usize);
        let across = (edges.left, edges.left + i64::from(edges.w) - 1);
        let down = (edges.top, edges.top + i64::from(edges.h) - 1);
        fade_trail(to, (by.0, rest.0), across, (w, 1), (h, w));
        fade_trail(to, (by.1, rest.1), down, (h, w), (w, 1));
    }
    Some(rest)
}

fn fade_trail(
    canvas: &mut Canvas,
    (by, rest): Offset,
    (first, last): (i64, i64),
    (n, step): (usize, usize),
    (lines, next): (usize, usize),
) {
    let (edge, past, out) = match by > 0.0 {
        true => (first, -rest, first - 1),
        false => (last, rest, last + 1),
    };
    let (at, share) = match past > 0.0 {
        true => (out, past),
        false => (edge, 1.0 + past),
    };
    let within = |i: i64| usize::try_from(i).ok().filter(|i| *i < n);
    let Some((edge, at)) = within(edge).zip(within(at)).filter(|_| rest != 0.0) else {
        return;
    };
    let texels = canvas.px.as_chunks_mut::<4>().0;
    for line in (0..lines).map(|line| line * next) {
        let texel = texels[line + edge * step];
        texels[line + at * step] = texel.map(|v| (f32::from(v) * share + 0.5) as u8);
    }
}

pub(super) fn glided(from: &Canvas, to: &mut Canvas, (dx, dy): Offset) {
    let (left, top) = (dx.floor(), dy.floor());
    let (across, down) = (dx - left, dy - top);
    let (w, h) = (from.w as usize, from.h as usize);
    let texels = from.px.as_chunks::<4>().0;
    let line = |y: i64| {
        let y = usize::try_from(y).ok().filter(|y| *y < h);
        y.map(|y| &texels[y * w..][..w])
    };
    let texel = |line: Option<&[[u8; 4]]>, x: i64| {
        let x = usize::try_from(x).ok();
        x.and_then(|x| line?.get(x)).copied().unwrap_or_default()
    };
    for (y, row) in to.px.as_chunks_mut::<4>().0.chunks_exact_mut(w).enumerate() {
        let y = y as i64 - top as i64;
        let (own, above) = (line(y), line(y - 1));
        for (x, pixel) in row.iter_mut().enumerate() {
            let x = x as i64 - left as i64;
            let near = [
                texel(own, x),
                texel(own, x - 1),
                texel(above, x),
                texel(above, x - 1),
            ];
            *pixel = [0, 1, 2, 3].map(|k| {
                let [a, b, c, d] = near.map(|p| f32::from(p[k]));
                let (own, above) = (a + (b - a) * across, c + (d - c) * across);
                (own + (above - own) * down + 0.5) as u8
            });
        }
    }
}

pub(super) fn spread_work(canvas: &Canvas, [rx, ry]: [u32; 2]) -> u64 {
    let (w, h) = (u64::from(canvas.w), u64::from(canvas.h));
    let side = |radius: u32, n: u64, lines: u64| lines * (n + 4 * u64::from(radius)) * SPREAD_WORK;
    side(rx, w, h) + side(ry, h, w)
}

pub(super) fn spread(canvas: &mut Canvas, [rx, ry]: [u32; 2], grows: bool) {
    let (w, h) = (canvas.w as usize, canvas.h as usize);
    let texels = canvas.px.as_chunks_mut::<4>().0;
    for (radius, n, step, lines, next) in [(rx, w, 1, h, w), (ry, h, w, w, 1)] {
        if radius == 0 {
            continue;
        }
        let radius = radius as usize;
        let window = 2 * radius + 1;
        let both = |a: [u8; 4], b: [u8; 4]| match grows {
            true => [0, 1, 2, 3].map(|k| a[k].max(b[k])),
            false => [0, 1, 2, 3].map(|k| a[k].min(b[k])),
        };
        let mut line = vec![[0; 4]; (n + 2 * radius).next_multiple_of(window)];
        let mut ahead = line.clone();
        for from in (0..lines).map(|line| line * next) {
            for (i, held) in line[radius..][..n].iter_mut().enumerate() {
                *held = texels[from + i * step];
            }
            ahead.copy_from_slice(&line);
            for (own, ahead) in line.chunks_mut(window).zip(ahead.chunks_mut(window)) {
                for i in 1..window {
                    own[i] = both(own[i - 1], own[i]);
                    ahead[window - 1 - i] = both(ahead[window - i], ahead[window - 1 - i]);
                }
            }
            for i in 0..n {
                texels[from + i * step] = both(ahead[i], line[i + window - 1]);
            }
            line.fill([0; 4]);
        }
    }
}
