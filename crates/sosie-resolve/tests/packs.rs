use base64::{engine::general_purpose::STANDARD, Engine};
use serde_json::Value;
use sosie_core::github::{Options, Origin as CoreOrigin};
use sosie_core::{Fonts, Item, Limits, Pack, Theme};
use sosie_resolve::model::{Html, Image, MarkdownSurface, Origin};
use sosie_resolve::{draw, Resolved};
use std::collections::HashSet;

mod common;
use common::recorded::{read, root};

fn all_fonts() -> Fonts {
    fonts_of(&Pack::LAZY)
}

fn fonts_of(packs: &[Pack]) -> Fonts {
    let mut fonts = Fonts::new();
    for asset in packs.iter().filter_map(|p| p.asset()) {
        fonts
            .register(read(asset))
            .unwrap_or_else(|e| panic!("{asset}: {e}"));
    }
    fonts
}

fn markdown(html: &str) -> Resolved {
    Resolved::Markdown(MarkdownSurface {
        page: None,
        now: None,
        body: Html {
            html: html.to_string(),
            origin: Origin::MarkdownEndpoint,
        },
        resolve: None,
        media: Default::default(),
    })
}

fn json_files(dir: &str) -> Vec<String> {
    let mut names: Vec<String> = std::fs::read_dir(root().join(dir))
        .unwrap_or_else(|e| panic!("{dir}: {e}"))
        .map(|e| e.unwrap().file_name().into_string().unwrap())
        .filter(|n| n.ends_with(".json"))
        .map(|n| format!("{dir}/{n}"))
        .collect();
    names.sort();
    names
}

fn surfaces() -> Vec<(String, Resolved)> {
    let mut out = Vec::new();
    for path in json_files("tests/fixtures/github/markdown") {
        let v: Value = serde_json::from_slice(&read(&path)).unwrap();
        out.push((path, markdown(v["markdownHtml"].as_str().unwrap())));
    }
    for dir in [
        "tests/fixtures/github/review/resolved",
        "tests/fixtures/github/review-tasks/resolved",
    ] {
        for path in json_files(dir) {
            let resolved = Resolved::parse(&read(&path)).unwrap_or_else(|e| panic!("{path}: {e}"));
            out.push((path, resolved));
        }
    }
    out
}

const ITALIC: [Pack; 4] = [
    Pack::SansItalic,
    Pack::SansBoldItalic,
    Pack::MonoItalic,
    Pack::MonoBoldItalic,
];

fn drawn_italic_packs(resolved: &Resolved, fonts: &Fonts) -> HashSet<Pack> {
    let opts = Options {
        origin: CoreOrigin::MarkdownEndpoint,
        ..Options::new(454.0, Theme::Light)
    };
    let drawn = draw::layout(resolved, fonts, &opts).unwrap();
    drawn
        .list
        .items
        .iter()
        .filter_map(|item| match item {
            Item::Glyphs { face, .. } => fonts.face(*face).map(|f| f.pack()),
            _ => None,
        })
        .filter(|pack| ITALIC.contains(pack))
        .collect()
}

#[test]
fn the_packs_of_a_surface_hold_the_italic_faces_it_draws() {
    let fonts = all_fonts();
    let mut seen = HashSet::new();
    for (path, resolved) in surfaces() {
        let needed: HashSet<Pack> = draw::packs(&resolved, &Limits::default())
            .unwrap()
            .into_iter()
            .collect();
        let drawn = drawn_italic_packs(&resolved, &fonts);
        assert!(
            drawn.is_subset(&needed),
            "{path}: draws {drawn:?}, packs {needed:?}"
        );
        seen.extend(drawn);
    }
    assert_eq!(seen, HashSet::from(ITALIC));
}

#[test]
fn italic_text_draws_the_same_with_its_packs_as_with_all_fonts() {
    let all = all_fonts();
    for (html, want) in [
        ("<p>plain <strong>bold</strong></p>", &[][..]),
        ("<p>an <em>italic</em> word</p>", &[Pack::SansItalic]),
        ("<p>an <i>italic</i> word</p>", &[Pack::SansItalic]),
        (
            "<p><em>one <strong>two</strong></em></p>",
            &[Pack::SansItalic, Pack::SansBoldItalic],
        ),
        ("<h2>A <em>title</em></h2>", &[Pack::SansBoldItalic]),
        (
            "<table><thead><tr><th><em>head</em></th></tr></thead><tbody><tr><td>x</td></tr></tbody></table>",
            &[Pack::SansBoldItalic],
        ),
    ] {
        let resolved = markdown(html);
        let packs = draw::packs(&resolved, &Limits::default()).unwrap();
        assert_eq!(packs, want, "{html}");
        let requested = fonts_of(&packs);
        for theme in [Theme::Light, Theme::Dark] {
            let opts = Options::new(390.0, theme);
            let out = draw::layout(&resolved, &requested, &opts).unwrap();
            assert!(
                out.list == draw::layout(&resolved, &all, &opts).unwrap().list,
                "{html}"
            );
        }
    }
}

#[test]
fn a_layout_without_packs_names_the_packs_it_needs() {
    let mut seen = HashSet::new();
    for (path, resolved) in surfaces() {
        let fonts = Fonts::new();
        let opts = Options::new(454.0, Theme::Light);
        let Ok(_) = draw::layout(&resolved, &fonts, &opts) else {
            panic!("{path}");
        };
        let packs = draw::packs_after(&resolved, &fonts);
        let expected = draw::packs_for(&resolved, &opts, None).unwrap();
        assert_eq!(packs, expected, "{path}");
        seen.extend(packs);
    }
    assert!(seen.contains(&Pack::Emoji), "{seen:?}");
}

#[test]
fn an_italic_diff_row_needs_the_italic_mono_pack() {
    let mut v: Value = serde_json::from_slice(&read(
        "tests/fixtures/github/review/resolved/r1-context.json",
    ))
    .unwrap();
    let packs = |v: &Value| {
        let resolved = Resolved::parse(&serde_json::to_vec(v).unwrap()).unwrap();
        draw::packs(&resolved, &Limits::default()).unwrap()
    };
    assert_eq!(packs(&v), []);
    v["thread"]["rows"][1]["html"] = Value::from(r#"*<span class="pl-mi">x</span>*"#);
    assert_eq!(packs(&v), [Pack::MonoItalic]);
}

#[test]
fn italic_code_needs_the_italic_mono_pack_of_its_weight() {
    let italic = &[Pack::MonoItalic][..];
    let bold = [Pack::SansBoldItalic, Pack::MonoBoldItalic];
    let recorded: Value =
        serde_json::from_slice(&read("tests/fixtures/github/permalink-snippet.json")).unwrap();
    let snippet = recorded["cases"][0]["bodyHtml"]
        .as_str()
        .unwrap()
        .replace("pl-smi", "pl-mi");
    for (html, want) in [
        ("<p><em><code>x</code></em></p>", italic),
        ("<p><i><tt>x</tt></i></p>", italic),
        (
            "<p><strong><em>a <a href=\"https://x.y\"><code>x</code></a></em></strong></p>",
            &bold,
        ),
        ("<h3><em><code>x</code></em></h3>", &[Pack::MonoBoldItalic]),
        ("<dl><dt><code>x</code></dt></dl>", &bold),
        ("<dl><dd><code>x</code></dd></dl>", &[]),
        (
            "<div class=\"highlight\"><pre><span class=\"pl-mi\">*x*</span></pre></div>",
            italic,
        ),
        (&snippet, italic),
        ("<p><code>x</code> and <em>y</em></p>", &[Pack::SansItalic]),
        (
            "<div class=\"highlight\"><pre><span class=\"pl-mb\">**x**</span></pre></div>",
            &[],
        ),
    ] {
        assert_eq!(
            draw::packs(&markdown(html), &Limits::default()).unwrap(),
            want,
            "{html}"
        );
    }
}

#[test]
fn an_issue_comment_needs_the_pack_its_app_name_draws_with() {
    let comment = |app: Option<&str>| {
        let mut v = serde_json::json!({
            "kind": "comment",
            "page": "issue",
            "author": { "login": "app[bot]", "badges": ["Bot"] },
            "createdAt": "2026-12-10T12:16:08Z",
            "now": "2026-12-10T20:44:59Z",
            "body": { "html": "<p>Plain.</p>", "origin": "posted" }
        });
        if let Some(app) = app {
            v["app"] = app.into();
        }
        Resolved::parse(v.to_string().as_bytes()).unwrap()
    };
    let opts = Options::new(800.0, Theme::Light);
    let with_app = comment(Some("《好东西》4K-CHINESE"));
    let packs = draw::packs(&with_app, &Limits::default()).unwrap();
    assert_eq!(packs, [Pack::Cjk]);
    assert!(
        draw::layout(&with_app, &fonts_of(&packs), &opts)
            .unwrap()
            .list
            == draw::layout(&with_app, &all_fonts(), &opts).unwrap().list,
        "the app name draws other glyphs with {packs:?} than with all fonts"
    );
    assert_eq!(draw::packs(&comment(None), &Limits::default()).unwrap(), []);
}

#[test]
fn a_footnote_back_link_needs_the_emoji_pack_it_draws_with() {
    let opts = Options {
        origin: CoreOrigin::MarkdownEndpoint,
        ..Options::new(454.0, Theme::Light)
    };
    let render = |resolved: &Resolved, packs: &[Pack]| {
        draw::layout(resolved, &fonts_of(packs), &opts)
            .unwrap()
            .list
    };
    let v: Value =
        serde_json::from_slice(&read("tests/fixtures/github/markdown/f09-footnote.json")).unwrap();
    let footnote = markdown(v["markdownHtml"].as_str().unwrap());
    let packs = draw::packs(&footnote, &Limits::default()).unwrap();
    assert!(
        render(&footnote, &packs) == render(&footnote, &Pack::LAZY),
        "f09-footnote with {packs:?} draws other glyphs than with all fonts"
    );

    let plain = markdown("<p>Back to the text. <a href=\"#x\">&lt;-</a></p>");
    assert_eq!(draw::packs(&plain, &Limits::default()).unwrap(), []);
}

#[test]
fn text_symbols_that_only_the_emoji_and_cjk_fonts_cover_need_the_packs_they_draw_with() {
    let opts = Options {
        origin: CoreOrigin::MarkdownEndpoint,
        ..Options::new(454.0, Theme::Light)
    };
    let render = |resolved: &Resolved, packs: &[Pack]| {
        draw::layout(resolved, &fonts_of(packs), &opts)
            .unwrap()
            .list
    };
    let symbols = markdown(
        r#"<p dir="auto">Text ↖ Ⓜ ▶ ☀ ☎ ☝ ⚠ ✂ ➡ ⤴ ⬅ ㊗ ㊙ 🅰 🅿 🈂 🈷 and <g-emoji class="g-emoji" alias="warning">⚠️</g-emoji> ☀️ with VS16.</p>"#,
    );
    let packs = draw::packs(&symbols, &Limits::default()).unwrap();
    assert_eq!(packs, [Pack::Emoji, Pack::Cjk]);
    assert!(
        render(&symbols, &packs) == render(&symbols, &Pack::LAZY),
        "the symbols with {packs:?} draw other glyphs than with all fonts"
    );
}

#[test]
fn thai_and_lao_paragraphs_need_the_word_lists_and_fonts_they_draw_with() {
    let opts = Options {
        origin: CoreOrigin::MarkdownEndpoint,
        ..Options::new(454.0, Theme::Light)
    };
    let render = |resolved: &Resolved, packs: &[Pack]| {
        draw::layout(resolved, &fonts_of(packs), &opts)
            .unwrap()
            .list
    };
    let paragraphs = markdown(
        "<p dir=\"auto\">ภาษาไทย หรือ ภาษาไทยกลาง เป็นภาษาในกลุ่มภาษาไท สาขาย่อยเชียงแสน ซึ่งเป็นกลุ่มย่อยของตระกูลภาษาขร้า-ไท และเป็นภาษาราชการ และภาษาประจำชาติของประเทศไทย มีการสันนิษฐานว่าภาษาในตระกูลนี้มีถิ่นกำเนิดจากทางตอนใต้ของประเทศจีน และนักภาษาศาสตร์บางส่วนเสนอว่า ภาษาไทยน่าจะมีความเชื่อมโยงกับตระกูลภาษาออสโตร-เอเชียติก ตระกูลภาษาออสโตรนีเซียน และตระกูลภาษาจีน-ทิเบต</p><p dir=\"auto\">ນະຄອນຫຼວງວຽງຈັນ ແມ່ນເມືອງຫຼວງຂອງປະເທດລາວ ແລະ ເປັນເມືອງທີ່ໃຫຍ່ທີ່ສຸດຂອງປະເທດ. ຕັ້ງຢູ່ພາກກາງຂອງປະເທດ ມີເມືອງເອກແມ່ນເມືອງຈັນທະບູລີ ນະຄອນຫຼວງ\u{200b}ວຽງຈັນມີພື້ນທີ່ 3,920 km2 ແລະ ມີປະຊາກອນ 948,446 ຄົນ</p>",
    );
    let packs = draw::packs(&paragraphs, &Limits::default()).unwrap();
    assert_eq!(
        packs,
        [Pack::ThaiWords, Pack::LaoWords, Pack::Lao, Pack::Thai]
    );
    assert!(
        render(&paragraphs, &packs) == render(&paragraphs, &Pack::LAZY),
        "the paragraphs with {packs:?} break other than with all packs"
    );
    assert!(
        render(&paragraphs, &[]) != render(&paragraphs, &packs),
        "the paragraphs draw the same without their packs"
    );
}

#[test]
fn shared_marks_draw_with_the_requested_packs_as_with_all_packs() {
    let opts = Options::new(454.0, Theme::Light);
    let mut sets: std::collections::HashMap<Vec<Pack>, Fonts> = Default::default();
    let mut pixels = |resolved: &Resolved, packs: &[Pack]| {
        let fonts = sets
            .entry(packs.to_vec())
            .or_insert_with(|| fonts_of(packs));
        let list = draw::layout(resolved, fonts, &opts).unwrap().list;
        sosie_core::rasterize(fonts, &list, 2.0, &Limits::default())
            .unwrap()
            .rgba
    };
    let mut wrong = Vec::new();
    for word in ["हिंदी", "বাংলা", "தமிழ்", "ქართული", "Հայերեն"]
    {
        for mark in ["।", "॥ 1 ॥", "॑", "᳐", "ꣳ", "₹500", "։"] {
            for html in [
                format!("<p>{word}</p><pre>{mark}</pre>"),
                format!("<p>{word}</p><p>{mark}</p>"),
                format!("<ul><li>{word}</li><li>{mark}</li></ul>"),
                format!("<table><tr><td>{word}</td><td>{mark}</td></tr></table>"),
            ] {
                let resolved = markdown(&html);
                let packs = draw::packs(&resolved, &Limits::default()).unwrap();
                if pixels(&resolved, &packs) != pixels(&resolved, &Pack::LAZY) {
                    wrong.push(format!("{html} with {packs:?}"));
                }
            }
        }
    }
    assert!(
        wrong.is_empty(),
        "{} surfaces draw other pixels with their packs:\n{}",
        wrong.len(),
        wrong.join("\n")
    );
}

#[test]
fn only_the_requested_output_has_to_fit_the_pixel_budget() {
    let resolved = markdown("<p>हिंदी</p>");
    let limits = Limits {
        max_pixels: 10_000,
        ..Limits::web()
    };
    let packs = draw::packs(&resolved, &limits).unwrap();
    assert_eq!(packs, [Pack::Devanagari]);
    let fonts = fonts_of(&packs);
    let mut opts = Options {
        limits,
        dpr: 1.0,
        ..Options::new(390.0, Theme::Light)
    };
    let out = draw::layout(&resolved, &fonts, &opts).unwrap();
    assert_eq!(out.report.height, 21.0);
    opts.dpr = 2.0;
    assert!(matches!(
        draw::layout(&resolved, &fonts, &opts),
        Err(draw::DrawError::Limit(
            sosie_core::LimitError::Pixels { .. }
        ))
    ));
}

#[test]
fn a_broken_dark_picture_needs_the_packs_for_its_alt_text() {
    let mut resolved = markdown(
        r#"<picture><source media="(prefers-color-scheme: dark)" srcset="dark.png"><img src="light.png" alt="हिंदी 🚀"></picture>"#,
    );
    let loaded = Image::Loaded {
        bytes: STANDARD.encode(read("assets/chromium/broken-image.png")),
    };
    let limits = Limits::web();
    for url in ["light.png", "dark.png"] {
        resolved.images_mut().insert(url.into(), loaded.clone());
    }
    assert_eq!(draw::packs(&resolved, &limits).unwrap(), []);
    resolved
        .images_mut()
        .insert("dark.png".into(), Image::Broken);
    let packs = draw::packs(&resolved, &limits).unwrap();
    assert_eq!(packs, [Pack::Emoji, Pack::Devanagari]);
    let requested = fonts_of(&packs);
    let all = all_fonts();
    for theme in [Theme::Light, Theme::Dark] {
        let opts = Options::new(390.0, theme);
        let out = draw::layout(&resolved, &requested, &opts).unwrap();
        assert!(out.list == draw::layout(&resolved, &all, &opts).unwrap().list);
    }
}

#[test]
fn the_same_packs_cover_a_loaded_picture_and_its_wide_alt_text() {
    let mut resolved = markdown(
        r#"<p><themed-picture><picture><img src="a.png" width="1600" style="aspect-ratio: 1 / 18" alt="हिंदी 🙂"></picture></themed-picture>।</p>"#,
    );
    resolved.images_mut().insert(
        "a.png".into(),
        Image::Loaded {
            bytes: STANDARD.encode(read("assets/chromium/broken-image.png")),
        },
    );
    let narrow = Options {
        limits: Limits::web(),
        ..Options::new(390.0, Theme::Light)
    };
    let wide = Options {
        limits: Limits::web(),
        ..Options::new(1011.0, Theme::Dark)
    };
    assert_eq!(
        draw::packs_for(&resolved, &narrow, None).unwrap(),
        [Pack::Bengali]
    );
    assert_eq!(
        draw::packs_for(&resolved, &wide, None).unwrap(),
        [Pack::Emoji, Pack::Devanagari]
    );
    let packs = draw::packs_for(&resolved, &narrow, Some(&wide)).unwrap();
    assert_eq!(packs, [Pack::Emoji, Pack::Bengali, Pack::Devanagari]);
    assert_eq!(draw::packs(&resolved, &Limits::web()).unwrap(), packs);
    let requested = fonts_of(&packs);
    let all = all_fonts();
    for opts in [&narrow, &wide] {
        let out = draw::layout(&resolved, &requested, opts).unwrap();
        assert!(out.list == draw::layout(&resolved, &all, opts).unwrap().list);
    }
}

#[test]
fn image_fallback_uses_the_requested_pixel_ratio_and_font_scale() {
    let mut resolved = markdown(r#"<img src="a.png" width="200" height="12000" alt="हिंदी 🙂">"#);
    resolved.images_mut().insert(
        "a.png".into(),
        Image::Loaded {
            bytes: STANDARD.encode(read("assets/chromium/broken-image.png")),
        },
    );
    for (dpr, font_scale, expected) in [
        (2.0, 1.0, &[][..]),
        (3.0, 1.0, &[Pack::Emoji, Pack::Devanagari]),
        (2.0, 1.5, &[Pack::Emoji, Pack::Devanagari]),
        (4.0, 0.5, &[]),
    ] {
        let opts = Options {
            dpr,
            font_scale,
            ..Options::new(390.0, Theme::Light)
        };
        assert_eq!(draw::packs_for(&resolved, &opts, None).unwrap(), expected);
    }
}

#[test]
fn a_zero_width_space_needs_no_script_pack() {
    let packs = draw::packs(&markdown("<p>hello\u{200b}world</p>"), &Limits::default()).unwrap();
    assert_eq!(packs, []);
}
