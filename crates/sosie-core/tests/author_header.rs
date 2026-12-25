mod common;

use common::{all_fonts, json, read};
use serde_json::Value;
use sosie_core::github::review::{render_review, render_thread, Event, Person, Review, Thread};
use sosie_core::github::{render_comment, Comment, Instant, Options, Page, Part, Role};
use sosie_core::{Fonts, Item, Radii, Rect, Theme};

const FIXTURE: &str = "tests/fixtures/github/author-header.json";
const TOLERANCE: f32 = 0.5;
const CONTENT: f32 = 19.0;
const BODY: &str = "<p>Body.</p>";

fn at(s: &str) -> Instant {
    Instant::parse(s).unwrap()
}

fn shift(r: Rect, origin: (f32, f32)) -> Rect {
    Rect {
        x: r.x - origin.0,
        y: r.y - origin.1,
        ..r
    }
}

fn rect(v: &Value) -> Rect {
    let f = |k: &str| v[k].as_f64().unwrap() as f32;
    Rect {
        x: f("x"),
        y: f("y"),
        w: f("w"),
        h: f("h"),
    }
}

#[derive(Debug)]
struct Header {
    author: Rect,
    bot: Option<Rect>,
    time: Rect,
    time_text: String,
    badges: Vec<(String, Rect)>,
    avatar: Option<Rect>,
    via: Option<Rect>,
}

impl Header {
    fn from_github(case: &Value) -> Header {
        let lines: Vec<Rect> = case["author"]
            .as_array()
            .unwrap()
            .iter()
            .map(rect)
            .collect();
        let (first, last) = (lines[0], lines[lines.len() - 1]);
        let surface = case["surface"].as_str().unwrap();
        let origin = match surface {
            "issue" => (0.0, 0.0),
            "review" => (first.x, first.y - 1.0),
            _ => {
                let h3 = rect(&case["h3"]);
                (h3.x, h3.y)
            }
        };
        let to = |r: Rect| shift(r, origin);
        Header {
            author: to(match surface {
                "issue" => first,
                _ => Rect {
                    x: first.x,
                    y: first.y,
                    w: lines.iter().map(|l| l.w).fold(0.0, f32::max),
                    h: last.y - first.y + CONTENT,
                },
            }),
            bot: case["bot"].is_object().then(|| to(rect(&case["bot"]))),
            time: to(rect(&case["time"])),
            time_text: case["time"]["text"].as_str().unwrap().to_string(),
            badges: case["badges"]
                .as_array()
                .unwrap()
                .iter()
                .map(|b| (b["text"].as_str().unwrap().to_string(), to(rect(b))))
                .collect(),
            avatar: case["avatar"]
                .is_object()
                .then(|| to(rect(&case["avatar"]))),
            via: case["via"].is_object().then(|| to(rect(&case["via"]))),
        }
    }

    fn from_parts(parts: &[Part], origin: (f32, f32)) -> Header {
        let to = |r: Rect| shift(r, origin);
        let one = |role| parts.iter().find(|p| p.role == role).unwrap();
        let badges = parts.iter().filter(|p| p.role == Role::Badge);
        Header {
            author: to(parts
                .iter()
                .filter(|p| p.role == Role::Author)
                .map(|p| p.rect)
                .reduce(|a, b| Rect {
                    w: a.w.max(b.w),
                    h: b.y + b.h - a.y,
                    ..a
                })
                .unwrap()),
            bot: badges.clone().find(|p| p.text == "Bot").map(|p| to(p.rect)),
            time: to(one(Role::Time).rect),
            time_text: one(Role::Time).text.clone(),
            badges: badges
                .filter(|p| p.text != "Bot")
                .map(|p| (p.text.clone(), to(p.rect)))
                .collect(),
            avatar: parts
                .iter()
                .find(|p| p.role == Role::Avatar)
                .map(|p| to(p.rect)),
            via: parts
                .iter()
                .find(|p| p.role == Role::Action)
                .map(|p| to(p.rect)),
        }
    }
}

struct Case<'a> {
    surface: &'a str,
    width: f32,
    login: String,
    badges: Vec<String>,
    app: Option<String>,
    created_at: Instant,
    now: Instant,
}

impl Case<'_> {
    fn person(&self) -> Person<'_> {
        Person {
            login: &self.login,
            avatar: None,
            badges: &self.badges,
        }
    }

    fn render(&self, fonts: &Fonts) -> (Vec<Part>, Rect, (f32, f32)) {
        let opts = Options::new(self.width, Theme::Light);
        match self.surface {
            "thread" => {
                let thread = Thread {
                    reactions: Default::default(),
                    path: "src/lib.rs",
                    rows: &[],
                    range: None,
                    label: None,
                    collapsed: false,
                    body_html: BODY,
                    suggestions: &[],
                    replies: &[],
                    edited: false,
                };
                let out = render_thread(
                    fonts,
                    &self.person(),
                    self.created_at,
                    self.now,
                    &thread,
                    &opts,
                )
                .unwrap();
                let g = &out.geometry.threads[0];
                let head = g.comment_header;
                let bounds = Rect {
                    x: g.rect.x,
                    w: g.rect.w,
                    ..head
                };
                (out.geometry.parts, bounds, (head.x, head.y))
            }
            "review" => {
                let review = Review {
                    reactions: Default::default(),
                    event: Event::Comment,
                    reviewer_is_author: true,
                    author: self.person(),
                    created_at: self.created_at,
                    now: self.now,
                    body_html: None,
                    threads: &[],
                    edited: false,
                };
                let out = render_review(fonts, &review, &opts).unwrap();
                let author = out
                    .geometry
                    .parts
                    .iter()
                    .find(|p| p.role == Role::Author)
                    .unwrap()
                    .rect;
                let head = out.geometry.summary.unwrap();
                (out.geometry.parts, head, (author.x, author.y - 1.0))
            }
            "issue" => {
                let comment = Comment {
                    editor: None,
                    page: Page::Issue,
                    login: &self.login,
                    avatar: None,
                    created_at: self.created_at,
                    now: self.now,
                    badges: &self.badges,
                    app: self.app.as_deref(),
                    edited: false,
                    body_html: BODY,
                    reactions: Default::default(),
                };
                let out = render_comment(fonts, &comment, &opts).unwrap();
                let head = out.geometry.header;
                (out.geometry.parts, head, (head.x, head.y))
            }
            _ => {
                let comment = Comment {
                    editor: None,
                    page: Page::Pull,
                    login: &self.login,
                    avatar: None,
                    created_at: self.created_at,
                    now: self.now,
                    badges: &self.badges,
                    app: None,
                    body_html: BODY,
                    reactions: Default::default(),
                    edited: false,
                };
                let out = render_comment(fonts, &comment, &opts).unwrap();
                let head = out.geometry.header;
                (out.geometry.parts, head, (head.x + 16.0, head.y))
            }
        }
    }
}

fn near(a: Rect, b: Rect, size: bool) -> bool {
    let d = |p: f32, q: f32| (p - q).abs() <= TOLERANCE;
    d(a.x, b.x) && d(a.y, b.y) && (!size || (d(a.w, b.w) && d(a.h, b.h)))
}

#[test]
fn author_headers_sit_where_github_draws_them() {
    let fonts = all_fonts();
    let page: Value = json(FIXTURE);
    let now = at(page["clock"].as_str().unwrap());
    let mut failures = Vec::new();
    for case in page["cases"].as_array().unwrap() {
        let surface = case["surface"].as_str().unwrap();
        let kind = case["kind"].as_str().unwrap();
        let labels: Vec<String> = case["labels"]
            .as_array()
            .unwrap()
            .iter()
            .map(|l| l.as_str().unwrap().to_string())
            .collect();
        let login = page["logins"][kind].as_str().unwrap();
        let bot = kind == "bot";
        let c = Case {
            surface,
            width: case["width"].as_f64().unwrap() as f32,
            login: match bot {
                true => format!("{login}[bot]"),
                false => login.to_string(),
            },
            badges: bot
                .then(|| "Bot".to_string())
                .into_iter()
                .chain(labels.iter().cloned())
                .collect(),
            app: case["via"]["text"]
                .as_str()
                .map(|t| t.trim_start_matches("\u{2013} with ").to_string()),
            created_at: at(page["createdAt"][surface].as_str().unwrap()),
            now,
        };
        let name = format!("{surface} {} {kind} {labels:?}", c.width);
        let want = Header::from_github(case);
        let (parts, _, origin) = c.render(&fonts);
        let got = Header::from_parts(&parts, origin);
        let mut check = |what: &str, ok: bool| {
            if !ok {
                failures.push(format!(
                    "{name}: {what}\n  sosie  {got:?}\n  github {want:?}"
                ));
            }
        };
        check("author", near(got.author, want.author, true));
        check(
            "bot label",
            match (got.bot, want.bot) {
                (Some(a), Some(b)) => near(a, b, true),
                (a, b) => a.is_none() && b.is_none(),
            },
        );
        check(
            "time",
            got.time_text == want.time_text && near(got.time, want.time, false),
        );
        check(
            "badges",
            got.badges.len() == want.badges.len()
                && got
                    .badges
                    .iter()
                    .zip(&want.badges)
                    .all(|(a, b)| a.0 == b.0 && near(a.1, b.1, true)),
        );
        if surface == "issue" {
            check(
                "app",
                match (got.via, want.via) {
                    (Some(a), Some(b)) => near(a, b, false),
                    (a, b) => a.is_none() && b.is_none(),
                },
            );
        }
        if matches!(surface, "thread" | "issue") {
            check(
                "avatar",
                match (got.avatar, want.avatar) {
                    (Some(a), Some(b)) => near(a, b, true),
                    _ => false,
                },
            );
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

fn overlaps(a: Rect, b: Rect) -> bool {
    let across = (a.x + a.w).min(b.x + b.w) - a.x.max(b.x);
    let down = (a.y + a.h).min(b.y + b.h) - a.y.max(b.y);
    across > 1.0 && down > 1.0
}

#[test]
fn header_labels_never_cover_the_author_or_the_time_at_any_width() {
    let fonts = all_fonts();
    let logins = [
        (
            "astral-automations-bot[bot]",
            vec!["Bot", "Collaborator", "Author"],
        ),
        (
            "maximilian-alexander-humboldt-2024",
            vec!["Collaborator", "Author"],
        ),
    ];
    for surface in ["thread", "comment", "review", "issue"] {
        for (login, badges) in &logins {
            let first = match surface {
                "issue" => 544,
                _ => 200,
            };
            for width in (first..=1000).step_by(3) {
                let c = Case {
                    surface,
                    width: width as f32,
                    login: login.to_string(),
                    badges: badges.iter().map(|b| b.to_string()).collect(),
                    app: None,
                    created_at: at("2026-12-09T17:58:14Z"),
                    now: at("2026-12-10T20:44:59Z"),
                };
                let (parts, head, _) = c.render(&fonts);
                let drawn: Vec<&Part> = parts
                    .iter()
                    .filter(|p| p.rect.w > 0.0 && p.rect.h > 0.0)
                    .collect();
                for (i, a) in drawn.iter().enumerate() {
                    for b in &drawn[i + 1..] {
                        assert!(
                            !overlaps(a.rect, b.rect),
                            "{surface} {login} at {width}: {:?} {:?} {:?} covers {:?} {:?} {:?}",
                            a.role,
                            a.text,
                            a.rect,
                            b.role,
                            b.text,
                            b.rect
                        );
                    }
                }
                let text = [Role::Author, Role::Action, Role::Time, Role::Badge];
                for p in drawn.iter().filter(|p| text.contains(&p.role)) {
                    assert!(
                        p.rect.x + p.rect.w <= head.x + head.w + TOLERANCE,
                        "{surface} {login} at {width}: {:?} {:?} {:?} leaves {head:?}",
                        p.role,
                        p.text,
                        p.rect
                    );
                }
            }
        }
    }
}

#[test]
fn an_issue_time_label_is_12_px_below_a_768_px_page_and_14_px_from_it() {
    let fonts = all_fonts();
    for (width, size) in [
        (390.0, 12.0),
        (600.0, 12.0),
        (767.0, 12.0),
        (768.0, 14.0),
        (800.0, 14.0),
    ] {
        let comment = Comment {
            editor: None,
            page: Page::Issue,
            login: "person",
            avatar: None,
            created_at: at("2026-12-10T12:16:08Z"),
            now: at("2026-12-10T20:44:59Z"),
            badges: &[],
            app: None,
            edited: false,
            body_html: BODY,
            reactions: Default::default(),
        };
        let out = render_comment(&fonts, &comment, &Options::new(width, Theme::Light)).unwrap();
        let time = out
            .geometry
            .parts
            .iter()
            .find(|p| p.role == Role::Time)
            .unwrap()
            .rect;
        let sizes: Vec<f32> = out
            .list
            .items
            .iter()
            .filter_map(|item| match item {
                Item::Glyphs {
                    size, x, baseline, ..
                } if (time.x - 0.5..time.x + time.w).contains(x)
                    && (time.y..time.y + time.h).contains(baseline) =>
                {
                    Some(*size)
                }
                _ => None,
            })
            .collect();
        assert!(
            !sizes.is_empty() && sizes.iter().all(|&s| s == size),
            "{width} px: time label drawn at {sizes:?}, GitHub draws {size} px"
        );
    }
}

#[test]
fn a_thread_rounds_a_bot_avatar_to_6_px_and_a_person_avatar_to_a_circle() {
    let fonts = all_fonts();
    let bytes = read(
        "tests/fixtures/github/avatars/46be5b4301bf4ac5c8d828993a4c1ba7998f0b7ca81150a681e7d78bf2f8994d.png",
    );
    for (login, badges, radius) in [
        ("app[bot]", vec!["Bot".to_string()], 6.0),
        ("person", vec![], 12.0),
    ] {
        for avatar in [None, Some(bytes.as_slice())] {
            let person = Person {
                login,
                avatar,
                badges: &badges,
            };
            let thread = Thread {
                reactions: Default::default(),
                path: "src/lib.rs",
                rows: &[],
                range: None,
                label: None,
                collapsed: false,
                body_html: BODY,
                suggestions: &[],
                replies: &[],
                edited: false,
            };
            let out = render_thread(
                &fonts,
                &person,
                at("2026-12-10T00:00:00Z"),
                at("2026-12-11T00:00:00Z"),
                &thread,
                &Options::new(390.0, Theme::Light),
            )
            .unwrap();
            let rect = out
                .geometry
                .parts
                .iter()
                .find(|p| p.role == Role::Avatar)
                .unwrap()
                .rect;
            let corners: Vec<Radii> = out
                .list
                .items
                .iter()
                .filter_map(|item| match item {
                    Item::Fill { shape, .. } if shape.rect == rect => Some(shape.radii),
                    Item::Image { rect: at, clip, .. } if *at == rect => Some(clip.radii),
                    _ => None,
                })
                .collect();
            let image = avatar.is_some();
            assert!(
                !corners.is_empty(),
                "{login}, image {image}: no avatar drawn"
            );
            assert!(
                corners.iter().all(|&r| r == Radii::all(radius)),
                "{login}, image {image}: avatar corners {corners:?}, GitHub draws {radius}"
            );
        }
    }
}

fn icon_at(items: &[Item]) -> Vec<(f32, f32)> {
    items
        .iter()
        .filter_map(|item| match item {
            Item::Polygons { polygons, .. } => {
                let low = |axis: usize| {
                    let points = polygons.iter().flatten();
                    points.map(|p| p[axis]).fold(f32::MAX, f32::min)
                };
                Some((low(0), low(1) - 2.0))
            }
            _ => None,
        })
        .collect()
}

#[test]
fn via_email_follows_the_time_of_a_mail_where_github_draws_it() {
    let fonts = all_fonts();
    let measured: Value = json("tests/fixtures/github/mail-headers.json");
    let mail = r#"<div class="email-fragment">Body.</div>"#;
    let quoted = r#"<p><code>&lt;div class="email-fragment"&gt;</code></p>"#;
    let mut failures = Vec::new();
    for case in measured["cases"].as_array().unwrap() {
        let numbers = |v: &Value| -> Vec<f32> {
            let list = v.as_array().unwrap().iter();
            list.map(|n| n.as_f64().unwrap() as f32).collect()
        };
        let login = case["login"].as_str().unwrap();
        let badges: Vec<String> = case["badges"]
            .as_array()
            .unwrap()
            .iter()
            .map(|b| b.as_str().unwrap().to_string())
            .collect();
        let width = case["width"].as_f64().unwrap() as f32;
        let draw = |body_html: &str| {
            let comment = Comment {
                editor: None,
                page: match case["page"].as_str().unwrap() {
                    "issue" => Page::Issue,
                    _ => Page::Pull,
                },
                login,
                avatar: None,
                created_at: at("2026-01-16T16:56:33Z"),
                now: at("2026-11-26T00:00:00Z"),
                badges: &badges,
                app: None,
                edited: false,
                body_html,
                reactions: Default::default(),
            };
            render_comment(&fonts, &comment, &Options::new(width, Theme::Light)).unwrap()
        };
        let out = draw(mail);
        let name = format!("{} {width} {login} {badges:?}", case["page"]);
        let head = out.geometry.header;
        let near = |got: (f32, f32), want: &[f32]| {
            (got.0 - head.x - want[0]).abs() <= TOLERANCE
                && (got.1 - head.y - want[1]).abs() <= TOLERANCE
        };
        let parts = &out.geometry.parts;
        let via = parts.iter().find(|p| p.text == "via email").unwrap().rect;
        let time = parts.iter().find(|p| p.role == Role::Time).unwrap().rect;
        let want = numbers(&case["via"]);
        if !near((via.x, via.y), &want)
            || (via.w - want[2]).abs() > TOLERANCE
            || !near((time.x, time.y), &numbers(&case["time"]))
            || (head.h - numbers(&case["head"])[1]).abs() > TOLERANCE
        {
            failures.push(format!("{name}: {via:?} {time:?} {head:?}, GitHub {case}"));
        }
        let icons = icon_at(&out.list.items);
        let found = match &case["icon"] {
            Value::Null => icons.is_empty(),
            icon => icons.iter().any(|&at| near(at, &numbers(icon))),
        };
        if !found {
            failures.push(format!("{name}: icons {icons:?}, GitHub {}", case["icon"]));
        }
        let other = draw(quoted);
        assert!(
            other.geometry.parts.iter().all(|p| p.text != "via email"),
            "{name}"
        );
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}
