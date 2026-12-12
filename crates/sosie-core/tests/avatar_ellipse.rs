mod common;

use common::{all_fonts, json};
use serde::Deserialize;
use sosie_core::github::{render_comment, Comment, Instant, Options, Page, Role};
use sosie_core::{rasterize, Limits, Theme};

const FIXTURE: &str = "tests/fixtures/github/avatar-ellipse.json";
const DPR: f32 = 2.0;
const ROW_TOLERANCE: f32 = 1.0;

#[derive(Deserialize)]
struct Fixture {
    clock: String,
    #[serde(rename = "createdAt")]
    created_at: String,
    cases: Vec<Case>,
}

#[derive(Deserialize)]
struct Case {
    width: f32,
    login: String,
    editor: Option<String>,
    labels: Vec<String>,
    rows: Vec<f32>,
}

fn red_avatar() -> Vec<u8> {
    let mut out = Vec::new();
    let mut encoder = png::Encoder::new(&mut out, 24, 24);
    encoder.set_color(png::ColorType::Rgb);
    encoder
        .write_header()
        .unwrap()
        .write_image_data(&[255, 0, 0].repeat(24 * 24))
        .unwrap();
    out
}

fn red_rows(case: &Case, avatar: &[u8], created_at: Instant, now: Instant) -> Vec<f32> {
    let fonts = all_fonts();
    let comment = Comment {
        page: Page::Issue,
        login: &case.login,
        avatar: Some(avatar),
        created_at,
        now,
        badges: &case.labels,
        app: None,
        body_html: "<p>Body.</p>",
        reactions: Default::default(),
        edited: case.editor.is_some(),
        editor: case.editor.as_deref(),
    };
    let out = render_comment(&fonts, &comment, &Options::new(case.width, Theme::Light)).unwrap();
    let a = out
        .geometry
        .parts
        .iter()
        .find(|p| p.role == Role::Avatar)
        .unwrap()
        .rect;
    let pm = rasterize(&fonts, &out.list, DPR, &Limits::default()).unwrap();
    let px = |v: f32| (v * DPR).max(0.0) as usize;
    let (x0, x1) = (px(a.x - 2.0), px(a.x + a.w + 2.0) + 1);
    let (y0, y1) = (px(a.y - 2.0), px(a.y + a.h + 2.0) + 1);
    let rows: Vec<f32> = (y0..y1)
        .map(|y| {
            (x0..x1)
                .map(|x| {
                    let i = (y * pm.width as usize + x) * 4;
                    f32::from(pm.rgba[i].saturating_sub(pm.rgba[i + 1])) / 255.0
                })
                .sum()
        })
        .collect();
    let first = rows.iter().position(|&n| n >= 0.05).unwrap_or(rows.len());
    let last = rows
        .iter()
        .rposition(|&n| n >= 0.05)
        .map_or(first, |i| i + 1);
    rows[first..last].to_vec()
}

#[test]
fn a_shrunken_issue_avatar_clips_to_an_ellipse_like_github() {
    let fixture: Fixture = json(FIXTURE);
    let now = Instant::parse(&fixture.clock).unwrap();
    let created_at = Instant::parse(&fixture.created_at).unwrap();
    let avatar = red_avatar();
    let mut failures = Vec::new();
    for case in &fixture.cases {
        let got = red_rows(case, &avatar, created_at, now);
        let want = &case.rows;
        let rows = got.len().max(want.len());
        let at = |v: &[f32], i: usize| v.get(i).copied().unwrap_or(0.0);
        let off = (0..rows)
            .filter(|&i| (at(&got, i) - at(want, i)).abs() > ROW_TOLERANCE)
            .count();
        if got.len().abs_diff(want.len()) > 1 || off > 0 {
            failures.push(format!(
                "{} {} by {:?} {:?}: {off} rows off by more than {ROW_TOLERANCE} px\n  sosie  {got:.2?}\n  github {want:.2?}",
                case.width, case.login, case.editor, case.labels
            ));
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}
