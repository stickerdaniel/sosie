use std::f64::consts::FRAC_PI_2;

const QUARTERS: f64 = 10_680_707.430_881_744;
const WHOLE: i32 = 1 << 24;
const SINE: [f64; 3] = [
    -0.166_666_549_437_010_84,
    0.008_332_178_146_138_854,
    -0.000_195_172_989_813_857_25,
];
const COSINE: [f64; 4] = [
    -0.499_999_997_251_082_24,
    0.041_666_623_324_344_516,
    -0.001_388_676_379_437_604,
    2.439_045_070_356_454_2e-5,
];

pub(super) fn sine_cosine(angle: f32) -> (f32, f32) {
    if angle.is_nan() || angle.abs() >= 120.0 {
        return libm::sincosf(angle);
    }
    let angle = f64::from(angle);
    let quarter = ((angle * QUARTERS) as i32 + WHOLE / 2) >> 24;
    let rest = angle - f64::from(quarter) * FRAC_PI_2;
    let (sine, cosine) = near(rest);
    let (sine, cosine) = match quarter & 3 {
        0 => (sine, cosine),
        1 => (cosine, -sine),
        2 => (-sine, -cosine),
        _ => (-cosine, sine),
    };
    (sine as f32, cosine as f32)
}

fn near(angle: f64) -> (f64, f64) {
    let square = angle * angle;
    let (cube, fourth) = (square * angle, square * square);
    let sine = angle + cube * SINE[0];
    let cosine = 1.0 + square * COSINE[0] + fourth * COSINE[1];
    (
        sine + cube * square * (SINE[1] + square * SINE[2]),
        cosine + fourth * square * (COSINE[2] + square * COSINE[3]),
    )
}

#[cfg(test)]
mod tests {
    use super::sine_cosine;

    #[test]
    fn sines_and_cosines_have_the_bits_of_glibc_2_39() {
        let known = [
            (0x3f00_0019, 0x3ef5_776f, 0x3f60_a934),
            (0x3f2a_5a80, 0x3f1e_0e74, 0x3f49_6171),
            (0x3f4f_7707, 0x3f39_7d68, 0x3f30_6f82),
            (0x3f74_3e84, 0x3f50_d70c, 0x3f14_0f6d),
        ];
        for (angle, sine, cosine) in known {
            let [angle, sine, cosine] = [angle, sine, cosine].map(f32::from_bits);
            let bits = |(sine, cosine): (f32, f32)| [sine.to_bits(), cosine.to_bits()];
            assert_eq!(bits(sine_cosine(angle)), bits((sine, cosine)), "{angle}");
            assert_eq!(bits(sine_cosine(-angle)), bits((-sine, cosine)), "-{angle}");
        }
    }
}
