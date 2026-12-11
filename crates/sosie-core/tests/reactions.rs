mod common;

use common::gates::BLOCK_EDGE;
use common::{all_fonts, json};
use serde::Deserialize;
use sosie_core::github::review::{render_review, Event, Person, Review, Thread};
use sosie_core::github::{
    render_comment, Comment, Instant, Options, Page, Reaction, ReactionGeometry, Reactions,
};
use sosie_core::{Rect, Theme};
use std::collections::BTreeMap;

const BODY: &str = "<p>Body.</p>";

#[derive(Deserialize)]
struct Fixture {
    cases: Vec<Case>,
}

#[derive(Deserialize)]
struct Case {
    owner: String,
    surface: String,
    width: f32,
    reactions: BTreeMap<String, u32>,
    top: f32,
    left: f32,
    height: f32,
    pills: Vec<[f32; 2]>,
    hidden: Vec<String>,
    all: Option<[f32; 3]>,
    below: Option<f32>,
}

impl Case {
    fn reactions(&self) -> Reactions {
        self.reactions
            .iter()
            .fold(Reactions::NONE, |out, (key, &count)| {
                let r = Reaction::ALL
                    .into_iter()
                    .find(|r| r.key() == key)
                    .unwrap_or_else(|| panic!("{}: reaction {key}", self.owner));
                out.with(r, count)
            })
    }
}

struct Drawn {
    body: Rect,
    row: ReactionGeometry,
    bottom: f32,
}

fn at(s: &str) -> Instant {
    Instant::parse(s).unwrap()
}

fn draw(case: &Case) -> Drawn {
    let fonts = all_fonts();
    let opts = Options::new(case.width, Theme::Light);
    let reactions = case.reactions();
    match case.surface.as_str() {
        "comment" | "issue" => {
            let page = if case.surface == "issue" {
                Page::Issue
            } else {
                Page::Pull
            };
            let out = render_comment(
                &fonts,
                &Comment {
                    editor: None,
                    page,
                    login: "octocat",
                    avatar: None,
                    created_at: at("2026-12-01T12:00:00Z"),
                    now: at("2026-12-02T12:00:00Z"),
                    badges: &[],
                    app: None,
                    body_html: BODY,
                    reactions,
                    edited: false,
                },
                &opts,
            )
            .unwrap();
            Drawn {
                body: out.geometry.body,
                row: out.geometry.reactions.expect("a reaction row"),
                bottom: out.report.height,
            }
        }
        "review" | "thread" => {
            let threads = [Thread {
                path: "src/main.rs",
                label: None,
                collapsed: false,
                rows: &[],
                range: None,
                body_html: BODY,
                suggestions: &[],
                replies: &[],
                reactions,
                edited: false,
            }];
            let thread = case.surface == "thread";
            let out = render_review(
                &fonts,
                &Review {
                    event: Event::Comment,
                    reviewer_is_author: false,
                    author: Person {
                        login: "octocat",
                        avatar: None,
                        badges: &[],
                    },
                    created_at: at("2026-12-01T12:00:00Z"),
                    now: at("2026-12-02T12:00:00Z"),
                    body_html: (!thread).then_some(BODY),
                    threads: if thread { &threads } else { &[] },
                    reactions: if thread { Reactions::NONE } else { reactions },
                    edited: false,
                },
                &opts,
            )
            .unwrap();
            if thread {
                let t = &out.geometry.threads[0];
                Drawn {
                    body: t.body,
                    row: t.reactions.clone().expect("a reaction row"),
                    bottom: f32::NAN,
                }
            } else {
                let b = out.geometry.body.expect("a review body");
                Drawn {
                    body: b.body,
                    row: b.reactions.expect("a reaction row"),
                    bottom: b.rect.y + b.rect.h,
                }
            }
        }
        other => panic!("surface {other}"),
    }
}

fn near(a: f32, b: f32) -> bool {
    (a - b).abs() <= BLOCK_EDGE
}

#[test]
fn reaction_rows_sit_where_github_draws_them() {
    let fixture: Fixture = json("tests/fixtures/github/reactions.json");
    assert_eq!(fixture.cases.len(), 34);
    let mut failures = Vec::new();
    for case in &fixture.cases {
        let key = format!("{} {} at {}", case.surface, case.owner, case.width);
        let d = draw(case);
        let row = &d.row;
        let mut off = Vec::new();
        let mut check = |what: &str, got: f32, want: f32| {
            if !near(got, want) {
                off.push(format!("{key}: {what} {got} against {want}"));
            }
        };
        check("top", row.row.y - (d.body.y + d.body.h), case.top);
        check("left", row.row.x - d.body.x, case.left);
        check("height", row.row.h, case.height);
        if let Some(below) = case.below {
            check("below", d.bottom - (row.row.y + row.row.h), below);
        }
        if row.pills.len() != case.pills.len() {
            failures.extend(off);
            failures.push(format!(
                "{key}: {} pills against {}",
                row.pills.len(),
                case.pills.len()
            ));
            continue;
        }
        for (i, (pill, [x, w])) in row.pills.iter().zip(&case.pills).enumerate() {
            check(&format!("pill {i} x"), pill.rect.x - row.row.x, *x);
            check(&format!("pill {i} width"), pill.rect.w, *w);
        }
        let drawn: Vec<&str> = row.pills.iter().map(|p| p.reaction.key()).collect();
        let hidden: Vec<&str> = case
            .reactions()
            .0
            .iter()
            .zip(Reaction::ALL)
            .filter(|&(&c, r)| c > 0 && !drawn.contains(&r.key()))
            .map(|(_, r)| r.key())
            .collect();
        if hidden != case.hidden {
            failures.push(format!("{key}: hides {hidden:?} against {:?}", case.hidden));
        }
        match (row.all, case.all) {
            (None, None) => {}
            (Some(link), Some([x, y, w])) => {
                check("all x", link.x - row.row.x, x);
                check("all y", link.y - row.row.y, y);
                check("all width", link.w, w);
            }
            (got, want) => failures.push(format!("{key}: link {got:?} against {want:?}")),
        }
        failures.extend(off);
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

#[test]
fn collapsed_rows_keep_the_pills_chromium_keeps_by_rounded_width() {
    let case = Case {
        owner: "offset-width".into(),
        surface: "comment".into(),
        width: 435.0,
        reactions: Reaction::ALL
            .into_iter()
            .map(|r| (r.key().to_string(), 1237))
            .collect(),
        top: 0.0,
        left: 0.0,
        height: 0.0,
        pills: Vec::new(),
        hidden: Vec::new(),
        all: None,
        below: None,
    };
    let row = draw(&case).row;
    let drawn: Vec<&str> = row.pills.iter().map(|p| p.reaction.key()).collect();
    assert_eq!(drawn, ["+1", "-1", "laugh"]);
    let link = row.all.expect("an All reactions link");
    assert!(
        near(link.x - row.row.x, 202.40625),
        "{}",
        link.x - row.row.x
    );
}

#[test]
fn collapse_budget_keeps_the_rounding_of_github_script() {
    let case = Case {
        owner: "js-budget".into(),
        surface: "comment".into(),
        width: 410.0,
        reactions: Reaction::ALL
            .into_iter()
            .map(|r| (r.key().to_string(), 1))
            .collect(),
        top: 0.0,
        left: 0.0,
        height: 0.0,
        pills: Vec::new(),
        hidden: Vec::new(),
        all: None,
        below: None,
    };
    let row = draw(&case).row;
    let drawn: Vec<&str> = row.pills.iter().map(|p| p.reaction.key()).collect();
    assert_eq!(drawn, ["+1", "-1", "laugh"]);
    let link = row.all.expect("an All reactions link");
    assert!(near(link.x - row.row.x, 140.625), "{}", link.x - row.row.x);
}
