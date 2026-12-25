use std::time::Duration;

fn fastest_pair(
    mut first: impl FnMut() -> Duration,
    mut second: impl FnMut() -> Duration,
) -> (Duration, Duration) {
    let mut fastest = (Duration::MAX, Duration::MAX);
    for _ in 0..2 {
        fastest.0 = fastest.0.min(first());
        fastest.1 = fastest.1.min(second());
    }
    fastest
}

fn ratio_settles_below(
    limit: u32,
    mut base: impl FnMut() -> Duration,
    mut measured: impl FnMut() -> Duration,
) -> Result<(), (Duration, Duration)> {
    let mut last = (Duration::ZERO, Duration::ZERO);
    for round in 0..4 {
        std::thread::sleep(Duration::from_millis(100) * round);
        last = fastest_pair(&mut base, &mut measured);
        if last.1 < last.0 * limit {
            return Ok(());
        }
    }
    Err(last)
}

pub fn assert_linear(
    what: &str,
    witness: impl FnMut() -> Duration,
    control: impl FnMut() -> Duration,
) {
    if let Err((control, witness)) = ratio_settles_below(4, control, witness) {
        panic!("{what} used {witness:?} of CPU time against its linear control's {control:?}");
    }
}

pub fn assert_scales_linearly(what: &str, n: usize, run: impl Fn(usize) -> Duration) {
    if let Err((small, large)) = ratio_settles_below(8, || run(n), || run(4 * n)) {
        panic!(
            "{what} used {large:?} of CPU time at {} units against {small:?} at {n}",
            4 * n
        );
    }
}
