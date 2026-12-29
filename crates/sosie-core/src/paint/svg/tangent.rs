use std::f32::consts::FRAC_PI_4;

const FOLD: f32 = 0.674_335_5;
const SMALL: f32 = 1.0 / 8192.0;
const QUARTER: [f32; 2] = [FRAC_PI_4.next_down(), 3.774_894_7e-8];
const HALF: [f32; 2] = [1.570_785_5, 1.080_433_4e-5];
const TERMS: [f32; 13] = [
    0.333_333_34,
    0.133_333_34,
    0.053_968_254,
    0.021_869_488,
    0.008_863_24,
    0.003_592_079,
    0.001_456_209_5,
    5.880_412_6e-4,
    2.464_631_4e-4,
    7.817_944_4e-5,
    7.140_725e-5,
    -1.855_863_7e-5,
    2.590_730_6e-5,
];

pub(super) fn tangent(angle: f32) -> f32 {
    let size = angle.abs();
    let tangent = if size <= QUARTER[0] {
        near(size, 0.0, 1.0)
    } else {
        let whole = HALF[0] - size;
        let rest = whole + HALF[1];
        -near(rest, (whole - rest) + HALF[1], -1.0)
    };
    tangent.copysign(angle)
}

fn near(angle: f32, low: f32, sign: f32) -> f32 {
    if angle >= FOLD {
        let angle = (QUARTER[0] - angle) + (QUARTER[1] - low);
        if angle < SMALL {
            return sign - 2.0 * angle;
        }
        let rest = rest(angle, 0.0);
        let sum = angle + rest;
        return sign - 2.0 * (angle - (sum * sum / (sum + sign) - rest));
    }
    let rest = rest(angle, low);
    let sum = angle + rest;
    if sign > 0.0 {
        return sum;
    }
    let short = |v: f32| f32::from_bits(v.to_bits() & 0xffff_f000);
    let (high, inverse) = (short(sum), -1.0 / sum);
    let start = short(inverse);
    start + inverse * ((1.0 + start * high) + start * (rest - (high - angle)))
}

fn rest(angle: f32, low: f32) -> f32 {
    let square = angle * angle;
    let fourth = square * square;
    let sum = |first: usize| {
        let terms = TERMS[first..].iter().step_by(2).rev();
        terms.fold(0.0, |sum, term| term + fourth * sum)
    };
    let cube = square * angle;
    low + square * (cube * (sum(1) + square * sum(2)) + low) + TERMS[0] * cube
}

#[cfg(test)]
mod tests {
    use super::tangent;

    #[test]
    fn tangents_have_the_bits_of_glibc_2_39() {
        let known = [
            (0x3e99_9999, 0x3e9e_6152),
            (0x3f33_3330, 0x3f57_a030),
            (0x3f49_15b8, 0x3f80_05dd),
            (0x3f59_9979, 0x3f91_b4be),
            (0x3f7d_59b0, 0x3fc2_e1bd),
            (0x3f86_0905, 0x3fdd_ada5),
        ];
        for (angle, glibc) in known {
            let [angle, glibc] = [angle, glibc].map(f32::from_bits);
            assert_eq!(tangent(angle).to_bits(), glibc.to_bits(), "{angle}");
            assert_eq!(tangent(-angle).to_bits(), (-glibc).to_bits(), "-{angle}");
        }
    }
}
