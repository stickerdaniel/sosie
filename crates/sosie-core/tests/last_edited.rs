mod common;

use common::{all_fonts, hex, json};
use serde::Deserialize;
use sosie_core::github::{render_comment, Comment, Instant, Options, Page, Part, Role};
use sosie_core::{rasterize, Fonts, Item, Limits, Rect, Rgba, Theme};

const FIXTURE: &str = "tests/fixtures/github/last-edited.json";
const TOLERANCE: f32 = 0.5;
const DPR: f32 = 2.0;
const ISSUE_EDITS_MARGIN: f32 = 8.0;

#[derive(Deserialize)]
struct Fixture {
    clock: String,
    #[serde(rename = "createdAt")]
    created_at: String,
    colors: Colors,
    cases: Vec<Case>,
}

#[derive(Deserialize)]
struct Colors {
    light: String,
    dark: String,
}

#[derive(Clone, Copy, Deserialize)]
struct Bounds {
    x: f32,
    y: f32,
    w: f32,
    h: f32,
}

impl From<Bounds> for Rect {
    fn from(b: Bounds) -> Rect {
        Rect {
            x: b.x,
            y: b.y,
            w: b.w,
            h: b.h,
        }
    }
}

#[derive(Deserialize)]
struct Case {
    width: f32,
    login: String,
    editor: String,
    labels: Vec<String>,
    header: Bounds,
    avatar: Bounds,
    author: Bounds,
    edits: Bounds,
    button: Bounds,
    caret: Bounds,
    badges: Vec<Badge>,
    menu: Bounds,
}

#[derive(Deserialize)]
struct Badge {
    text: String,
    #[serde(flatten)]
    rect: Bounds,
}

fn rgb(css: &str) -> String {
    let n: Vec<u8> = css
        .trim_start_matches("rgb(")
        .trim_end_matches(')')
        .split(", ")
        .map(|v| v.parse().unwrap())
        .collect();
    format!("#{:02x}{:02x}{:02x}", n[0], n[1], n[2])
}

fn near(a: Rect, b: impl Into<Rect>) -> bool {
    let b = b.into();
    [(a.x, b.x), (a.y, b.y), (a.w, b.w), (a.h, b.h)]
        .iter()
        .all(|(x, y)| (x - y).abs() <= TOLERANCE)
}

const CARET_INK: Rect = Rect {
    x: 4.427,
    y: 7.0,
    w: 7.146,
    h: 3.896,
};

#[test]
fn an_issue_comment_draws_last_edited_by_where_github_draws_it() {
    let fixture: Fixture = json(FIXTURE);
    let fonts = all_fonts();
    let now = Instant::parse(&fixture.clock).unwrap();
    let created_at = Instant::parse(&fixture.created_at).unwrap();
    let mut failures = Vec::new();
    for case in &fixture.cases {
        for (theme, css) in [
            (Theme::Light, &fixture.colors.light),
            (Theme::Dark, &fixture.colors.dark),
        ] {
            let comment = issue_comment(case, created_at, now, Some(&case.editor));
            let out = render_comment(&fonts, &comment, &Options::new(case.width, theme)).unwrap();
            let head = out.geometry.header;
            let to = |r: Rect| Rect {
                x: r.x - head.x,
                y: r.y - head.y,
                ..r
            };
            let name = format!(
                "{} {} by {} {:?} {theme:?}",
                case.width, case.login, case.editor, case.labels
            );
            let mut check = |what: &str, got: String, want: String, ok: bool| {
                if !ok {
                    failures.push(format!("{name}: {what}\n  sosie  {got}\n  github {want}"));
                }
            };
            let parts = &out.geometry.parts;
            let one = |role| parts.iter().find(|p: &&Part| p.role == role);
            let shown = case.edits.w >= 1.0;
            let edited = one(Role::Edited).map(|p| to(p.rect));
            check(
                "button",
                format!("{edited:?}"),
                format!("{:?}", shown.then_some(Rect::from(case.button))),
                match (edited, shown) {
                    (Some(r), true) => near(r, case.button),
                    (got, false) => got.is_none(),
                    (None, true) => false,
                },
            );
            let header = Rect {
                x: 0.0,
                y: 0.0,
                ..to(head)
            };
            check(
                "header",
                format!("{header:?}"),
                format!("{:?}", Rect::from(case.header)),
                near(header, case.header),
            );
            for (what, role, want) in [
                ("avatar", Role::Avatar, case.avatar),
                ("author", Role::Author, case.author),
                ("menu", Role::Control, case.menu),
            ] {
                let got = one(role).map(|p| to(p.rect));
                check(
                    what,
                    format!("{got:?}"),
                    format!("{:?}", Rect::from(want)),
                    got.is_some_and(|r| near(r, want)),
                );
            }
            let badges: Vec<(String, Rect)> = parts
                .iter()
                .filter(|p| p.role == Role::Badge)
                .map(|p| (p.text.clone(), to(p.rect)))
                .collect();
            check(
                "badges",
                format!("{badges:?}"),
                format!(
                    "{:?}",
                    case.badges
                        .iter()
                        .map(|b| (&b.text, Rect::from(b.rect)))
                        .collect::<Vec<_>>()
                ),
                badges.len() == case.badges.len()
                    && badges
                        .iter()
                        .zip(&case.badges)
                        .all(|(a, b)| a.0 == b.text && near(a.1, b.rect)),
            );
            let muted = hex(&rgb(css));
            let mut clip = None;
            let carets: Vec<Rect> = out
                .list
                .items
                .iter()
                .filter_map(|item| match item {
                    Item::ClipText { rect } => {
                        clip = *rect;
                        None
                    }
                    Item::Icon { place, color, .. } if *color == muted => {
                        let ink = (place.tx + CARET_INK.x, place.tx + CARET_INK.x + CARET_INK.w);
                        let shown = clip.map_or(ink, |c| (ink.0.max(c.x), ink.1.min(c.x + c.w)));
                        (shown.1 > shown.0).then_some(to(Rect {
                            x: shown.0,
                            y: place.ty + CARET_INK.y,
                            w: shown.1 - shown.0,
                            h: CARET_INK.h,
                        }))
                    }
                    _ => None,
                })
                .collect();
            let ink_left = case.caret.x + CARET_INK.x;
            let ink_x = ink_left.max(case.edits.x);
            let ink_right = (ink_left + CARET_INK.w).min(case.edits.x + case.edits.w);
            let ink = (ink_right > ink_x).then_some(Rect {
                x: ink_x,
                y: case.caret.y + CARET_INK.y,
                w: ink_right - ink_x,
                h: CARET_INK.h,
            });
            check(
                "caret",
                format!("{carets:?}"),
                format!("{ink:?}"),
                match (carets.as_slice(), ink) {
                    ([got], Some(want)) => {
                        (got.x - want.x).abs() <= 1.0
                            && (got.x + got.w - want.x - want.w).abs() <= 1.0
                            && (got.y - want.y).abs() <= 1.0
                    }
                    (got, None) => got.is_empty(),
                    _ => false,
                },
            );
            let glyphs: Vec<(f32, Rgba)> = out
                .list
                .items
                .iter()
                .filter_map(|item| match item {
                    Item::Glyphs {
                        x, baseline, color, ..
                    } if (head.y + case.button.y..head.y + case.button.y + case.button.h)
                        .contains(baseline)
                        && (*x - head.x - case.button.x - 9.0).abs() <= TOLERANCE =>
                    {
                        Some((*x - head.x, *color))
                    }
                    _ => None,
                })
                .collect();
            check(
                "text color",
                format!("{glyphs:?}"),
                css.clone(),
                !shown || (!glyphs.is_empty() && glyphs.iter().all(|g| g.1 == muted)),
            );
            let warned = out
                .report
                .warnings
                .iter()
                .any(|w| w.element == "edit-history");
            check("warning", format!("{warned}"), "false".into(), !warned);
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

fn issue_comment<'a>(
    case: &'a Case,
    created_at: Instant,
    now: Instant,
    editor: Option<&'a str>,
) -> Comment<'a> {
    Comment {
        page: Page::Issue,
        login: &case.login,
        avatar: None,
        created_at,
        now,
        badges: &case.labels,
        app: None,
        body_html: "<p>Body.</p>",
        reactions: Default::default(),
        edited: editor.is_some(),
        editor,
    }
}

fn header_pixels(fonts: &Fonts, comment: &Comment, width: f32, right: f32) -> Vec<u8> {
    let out = render_comment(fonts, comment, &Options::new(width, Theme::Light)).unwrap();
    let head = out.geometry.header;
    let pm = rasterize(fonts, &out.list, DPR, &Limits::default()).unwrap();
    let px = |v: f32| (v * DPR).round() as usize;
    let (x0, x1) = (px(head.x), px(head.x + right));
    (px(head.y)..px(head.y + head.h))
        .flat_map(|y| {
            let row = y * pm.width as usize * 4;
            pm.rgba[row + x0 * 4..row + x1 * 4].to_vec()
        })
        .collect()
}

#[test]
fn a_narrow_issue_header_paints_nothing_of_the_marker_left_of_its_container() {
    let fixture: Fixture = json(FIXTURE);
    let fonts = all_fonts();
    let now = Instant::parse(&fixture.clock).unwrap();
    let created_at = Instant::parse(&fixture.created_at).unwrap();
    let mut failures = Vec::new();
    for case in fixture.cases.iter().filter(|c| c.width < 544.0) {
        let marked = issue_comment(case, created_at, now, Some(&case.editor));
        let plain = issue_comment(case, created_at, now, None);
        let left = case.edits.x;
        if header_pixels(&fonts, &marked, case.width, left)
            != header_pixels(&fonts, &plain, case.width, left)
        {
            failures.push(format!(
                "{} {} by {} {:?}: the marker paints left of x {left}",
                case.width, case.login, case.editor, case.labels
            ));
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

#[test]
fn an_author_column_clips_the_login_past_its_width() {
    let fixture: Fixture = json(FIXTURE);
    let fonts = all_fonts();
    let now = Instant::parse(&fixture.clock).unwrap();
    let created_at = Instant::parse(&fixture.created_at).unwrap();
    let mut checked = 0;
    let mut failures = Vec::new();
    for case in fixture.cases.iter().filter(|c| c.width >= 544.0) {
        let column = case.edits.x - ISSUE_EDITS_MARGIN - case.author.x;
        if case.author.w - column < 1.0 {
            continue;
        }
        checked += 1;
        let comment = issue_comment(case, created_at, now, Some(&case.editor));
        let out =
            render_comment(&fonts, &comment, &Options::new(case.width, Theme::Light)).unwrap();
        let head = out.geometry.header;
        let pm = rasterize(&fonts, &out.list, DPR, &Limits::default()).unwrap();
        let px = |v: f32| (v * DPR).round() as usize;
        let (x0, x1) = (
            px(head.x + case.author.x + column.max(0.0)) + 1,
            px(head.x + case.author.x + case.author.w),
        );
        let (y0, y1) = (
            px(head.y + case.author.y),
            px(head.y + case.author.y + case.author.h),
        );
        let at = |x: usize, y: usize| {
            let i = (y * pm.width as usize + x) * 4;
            pm.rgba[i..i + 4].to_vec()
        };
        let canvas = at(x0, y0);
        let inked = (y0..y1)
            .flat_map(|y| (x0..x1).map(move |x| (x, y)))
            .filter(|&(x, y)| at(x, y) != canvas)
            .count();
        if inked > 0 {
            failures.push(format!(
                "{} {} by {} {:?}: {inked} pixels of the login past the {column} px column",
                case.width, case.login, case.editor, case.labels
            ));
        }
    }
    assert!(checked > 0);
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}
