mod common;

use common::{all_fonts, json};
use serde::Deserialize;
use sosie_core::github::{render_comment, Comment, Instant, Options, Page, Role};
use sosie_core::{rasterize, Corner, DisplayList, Fonts, Item, Limits, Pixmap, Rect, Theme};

const FIXTURE: &str = "tests/fixtures/github/avatar-ellipse.json";
const DPR: f32 = 2.0;
const ROW_TOLERANCE: f32 = 1.0;
const RING_TOLERANCE: f32 = 0.03;
const SPREAD: f32 = 1.0;
const SUB_PIXEL_RING: Corner = Corner { x: 1.3042, y: 13.0 };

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
    avatar: Size,
    rows: Vec<f32>,
    ring: f32,
}

#[derive(Deserialize)]
struct Size {
    w: f32,
}

impl Case {
    fn name(&self) -> String {
        format!(
            "{} {} by {:?} {:?}",
            self.width, self.login, self.editor, self.labels
        )
    }
}

struct Avatar {
    rows: Vec<f32>,
    ring: f32,
    ring_corner: Option<Corner>,
}

fn red_png() -> Vec<u8> {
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

fn device(v: f32) -> usize {
    (v * DPR).max(0.0) as usize
}

fn pixel(pm: &Pixmap, x: usize, y: usize) -> &[u8] {
    let i = (y * pm.width as usize + x) * 4;
    &pm.rgba[i..i + 3]
}

fn render(fonts: &Fonts, case: &Case, png: &[u8], created_at: Instant, now: Instant) -> Avatar {
    let comment = Comment {
        page: Page::Issue,
        login: &case.login,
        avatar: Some(png),
        created_at,
        now,
        badges: &case.labels,
        app: None,
        body_html: "<p>Body.</p>",
        reactions: Default::default(),
        edited: case.editor.is_some(),
        editor: case.editor.as_deref(),
    };
    let out = render_comment(fonts, &comment, &Options::new(case.width, Theme::Light)).unwrap();
    let a = out
        .geometry
        .parts
        .iter()
        .find(|p| p.role == Role::Avatar)
        .unwrap()
        .rect;
    let around = |r: Rect| (r.x - (a.x - 1.0)).abs() < 1.0 && (r.y - (a.y - 1.0)).abs() < 1.0;
    let ring = |item: &Item| match item {
        Item::Ring { outer, .. } if around(outer.rect) => Some(outer.radii.tl),
        _ => None,
    };
    let ring_corner = out.list.items.iter().find_map(ring);
    let plain = DisplayList {
        items: out
            .list
            .items
            .iter()
            .filter(|item| ring(item).is_none())
            .cloned()
            .collect(),
        ..out.list.clone()
    };
    let raster = |list: &DisplayList| rasterize(fonts, list, DPR, &Limits::default()).unwrap();
    let (pm, bare) = (raster(&out.list), raster(&plain));

    let (x0, x1) = (device(a.x - 2.0), device(a.x + a.w + 2.0) + 1);
    let rows: Vec<f32> = (device(a.y - 2.0)..device(a.y + a.h + 2.0) + 1)
        .map(|y| {
            (x0..x1)
                .map(|x| {
                    let p = pixel(&pm, x, y);
                    f32::from(p[0].saturating_sub(p[1])) / 255.0
                })
                .sum()
        })
        .collect();
    let first = rows.iter().position(|&n| n >= 0.05).unwrap_or(rows.len());
    let last = rows
        .iter()
        .rposition(|&n| n >= 0.05)
        .map_or(first, |i| i + 1);

    let ring = (device(a.y - 4.0)..device(a.y + a.h + 4.0))
        .flat_map(|y| (device(a.x - 4.0)..device(a.x + a.w + 4.0)).map(move |x| (x, y)))
        .map(|(x, y)| {
            let (p, q) = (pixel(&pm, x, y), pixel(&bare, x, y));
            f32::from((0..3).map(|c| p[c].abs_diff(q[c])).max().unwrap()) / 255.0
        })
        .sum();
    Avatar {
        rows: rows[first..last].to_vec(),
        ring,
        ring_corner,
    }
}

fn each_case(check: impl Fn(&Case, &Avatar) -> Option<String>) {
    let fixture: Fixture = json(FIXTURE);
    let fonts = all_fonts();
    let now = Instant::parse(&fixture.clock).unwrap();
    let created_at = Instant::parse(&fixture.created_at).unwrap();
    let png = red_png();
    let failures: Vec<String> = fixture
        .cases
        .iter()
        .filter_map(|case| check(case, &render(&fonts, case, &png, created_at, now)))
        .collect();
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

#[test]
fn a_shrunken_issue_avatar_clips_to_an_ellipse_like_github() {
    each_case(|case, got| {
        let want = &case.rows;
        let at = |v: &[f32], i: usize| v.get(i).copied().unwrap_or(0.0);
        let off = (0..got.rows.len().max(want.len()))
            .filter(|&i| (at(&got.rows, i) - at(want, i)).abs() > ROW_TOLERANCE)
            .count();
        (got.rows.len().abs_diff(want.len()) > 1 || off > 0).then(|| {
            format!(
                "{}: {off} rows off by more than {ROW_TOLERANCE} px\n  sosie  {:.2?}\n  github {want:.2?}",
                case.name(),
                got.rows
            )
        })
    });
}

#[test]
fn an_issue_avatar_ring_spreads_its_radii_like_a_css_box_shadow() {
    each_case(|case, got| {
        let checked = !(SPREAD..1.5 * SPREAD).contains(&case.avatar.w);
        (checked && (got.ring - case.ring).abs() > RING_TOLERANCE * case.ring).then(|| {
            format!(
                "{}: ring ink {:.2}, github {:.2}",
                case.name(),
                got.ring,
                case.ring
            )
        })
    });
}

#[test]
fn a_ring_around_an_avatar_narrower_than_its_spread_takes_the_css_shadow_radius() {
    each_case(|case, got| {
        let sub_pixel = case.avatar.w > 0.0 && case.avatar.w < SPREAD;
        let near = |c: Corner| {
            (c.x - SUB_PIXEL_RING.x).abs() < 0.001 && (c.y - SUB_PIXEL_RING.y).abs() < 0.001
        };
        (sub_pixel && !got.ring_corner.is_some_and(near)).then(|| {
            format!(
                "{}: ring corner {:?}, CSS spreads it to {SUB_PIXEL_RING:?}",
                case.name(),
                got.ring_corner
            )
        })
    });
}
