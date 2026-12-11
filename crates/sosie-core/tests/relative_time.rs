mod common;

use common::json;
use serde::Deserialize;
use sosie_core::github::time::{micro_label, relative_label};
use sosie_core::github::Instant;

#[derive(Deserialize)]
struct Page {
    cases: Vec<Case>,
}

#[derive(Deserialize)]
struct Case {
    page: String,
    clock: String,
    labels: Vec<Label>,
}

#[derive(Deserialize)]
struct Label {
    hours: u32,
    datetime: String,
    relative: String,
    micro: String,
}

#[test]
fn time_labels_round_hours_into_days_like_github() {
    let page: Page = json("tests/fixtures/github/relative-time.json");
    let mut failures = Vec::new();
    for case in &page.cases {
        let now = Instant::parse(&case.clock).unwrap();
        for l in &case.labels {
            let date = Instant::parse(&l.datetime).unwrap();
            let (relative, micro) = (relative_label(date, now), micro_label(date, now));
            let want_micro = format!("{} ago", l.micro);
            if relative != l.relative || micro != want_micro {
                failures.push(format!(
                    "{} at {}, {} h: {relative:?} and {micro:?}, GitHub {:?} and {want_micro:?}",
                    case.page, case.clock, l.hours, l.relative
                ));
            }
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}
