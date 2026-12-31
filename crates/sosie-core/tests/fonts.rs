mod common;

use common::{all_fonts, hex, json, read, with_packs, MONO, SANS};
use serde::Deserialize;
use sha2::{Digest, Sha256};
use sosie_core::github::markdown::Options;
use sosie_core::github::render_markdown;
use sosie_core::{
    layout, Advances, Direction, DisplayList, Family, FamilyList, FontError, Fonts, Inline, Item,
    OverflowWrap, Pack, Paragraph, TextStyle, Theme, WhiteSpace, WordBreak,
};

#[derive(Deserialize)]
struct LockEntry {
    file: String,
    sha256: String,
    bytes: u64,
    pack: String,
}

#[derive(Deserialize)]
struct Lock {
    fonts: Vec<LockEntry>,
}

fn style(family: &str, weight: u16, italic: bool) -> TextStyle {
    TextStyle {
        family: FamilyList::parse(family),
        size: 14.0,
        line_height: 21.0,
        weight,
        italic,
        color: hex("#1f2328"),
        white_space: WhiteSpace::Normal,
        tab_size: 8,
        background: None,
        vertical_align: 0.0,
        inline_block: false,
    }
}

fn faces(fonts: &Fonts, text: &str, style: TextStyle) -> Vec<&'static str> {
    let text = text.to_string();
    faces_of(fonts, &[Inline::Text { text, style }])
}

fn faces_of(fonts: &Fonts, inlines: &[Inline]) -> Vec<&'static str> {
    let mut out: Vec<_> = drawn(fonts, inlines).into_iter().map(|d| d.1).collect();
    out.dedup();
    out
}

fn drawn(fonts: &Fonts, inlines: &[Inline]) -> Vec<(Family, &'static str)> {
    let para = Paragraph {
        width: 400.0,
        strut: style(SANS, 400, false),
        overflow_wrap: OverflowWrap::Anywhere,
        word_break: WordBreak::Normal,
        direction: Direction::Ltr,
        dpr: 1.0,
        advances: Advances::Exact,
    };
    let t = layout(fonts, &para, inlines).unwrap_or_else(|e| panic!("{e}"));
    let mut list = DisplayList::new(400.0, 100.0, hex("#ffffff"));
    t.paint(&mut list, 0.0, 0.0);
    let face = |i: &Item| match i {
        Item::Glyphs { face, .. } => fonts.face(*face).map(|f| (f.family(), f.file())),
        _ => None,
    };
    list.items.iter().filter_map(face).collect()
}

#[test]
fn lock_file_pins_every_shipped_face() {
    let lock: Lock = serde_json::from_slice(&read("assets/fonts.lock.json")).expect("lock json");
    let mut fonts = Fonts::new();
    for e in &lock.fonts {
        let data = read(&format!("assets/fonts/{}", e.file));
        assert_eq!(data.len() as u64, e.bytes, "{}", e.file);
        assert_eq!(
            format!("{:x}", Sha256::digest(&data)),
            e.sha256,
            "{}",
            e.file
        );
        let pack = fonts
            .register(data)
            .unwrap_or_else(|err| panic!("{}: {err}", e.file));
        assert_eq!(format!("{pack:?}").to_lowercase(), e.pack, "{}", e.file);
    }
    let font_packs = Pack::LAZY
        .into_iter()
        .filter(|p| p.asset().is_some_and(|a| a.starts_with("assets/fonts/")));
    for pack in std::iter::once(Pack::Core).chain(font_packs) {
        assert!(fonts.loaded(pack), "{pack:?}");
    }
    assert_eq!(lock.fonts.len(), 23);
}

#[derive(Deserialize)]
struct WordLock {
    dictionaries: Vec<WordEntry>,
}

#[derive(Deserialize)]
struct WordEntry {
    file: String,
    bytes: u64,
    sha256: String,
}

#[test]
fn dictionary_lock_pins_every_shipped_word_list() {
    let lock: WordLock =
        serde_json::from_slice(&read("assets/dictionaries.lock.json")).expect("lock json");
    let mut fonts = Fonts::new();
    for e in &lock.dictionaries {
        let data = read(&format!("assets/chromium/icu/{}", e.file));
        assert_eq!(data.len() as u64, e.bytes, "{}", e.file);
        assert_eq!(
            format!("{:x}", Sha256::digest(&data)),
            e.sha256,
            "{}",
            e.file
        );
        let pack = fonts
            .register(data)
            .unwrap_or_else(|err| panic!("{}: {err}", e.file));
        assert_eq!(pack.file(), Some(e.file.as_str()));
        assert!(fonts.loaded(pack), "{pack:?}");
    }
    assert_eq!(lock.dictionaries.len(), 4);
}

#[test]
fn a_file_outside_the_lock_is_refused() {
    let mut fonts = Fonts::new();
    let mut data = read("assets/fonts/NotoSansHebrew-Regular.ttf");
    data[100] ^= 1;
    assert!(matches!(
        fonts.register(data),
        Err(FontError::Unknown { .. })
    ));
    assert!(!fonts.loaded(Pack::Hebrew));
}

#[test]
fn lazy_packs_start_unloaded() {
    let fonts = Fonts::new();
    assert!(fonts.loaded(Pack::Core));
    for pack in Pack::LAZY {
        assert!(!fonts.loaded(pack), "{pack:?}");
    }
}

#[test]
fn weight_and_style_select_the_css_matching_face() {
    let fonts = with_packs(&Pack::SANS_ITALIC);
    assert_eq!(
        faces(&fonts, "Weight", style(SANS, 400, false)),
        ["NotoSans-Regular.ttf"]
    );
    assert_eq!(
        faces(&fonts, "Weight", style(SANS, 500, false)),
        ["NotoSans-Regular.ttf"]
    );
    assert_eq!(
        faces(&fonts, "Weight", style(SANS, 600, false)),
        ["NotoSans-Bold.ttf"]
    );
    assert_eq!(
        faces(&fonts, "Weight", style(SANS, 600, true)),
        ["NotoSans-BoldItalic.ttf"]
    );
    assert_eq!(
        faces(&fonts, "Weight", style(SANS, 300, true)),
        ["NotoSans-Italic.ttf"]
    );
    assert_eq!(
        faces(&fonts, "fn main()", style(MONO, 700, false)),
        ["LiberationMono-Bold.ttf"]
    );
    assert_eq!(
        faces(&fonts, "fn main()", style(MONO, 400, true)),
        ["LiberationMono-Regular.ttf"]
    );
    let fonts = with_packs(&Pack::MONO_ITALIC);
    assert_eq!(
        faces(&fonts, "fn main()", style(MONO, 400, true)),
        ["LiberationMono-Italic.ttf"]
    );
    assert_eq!(
        faces(&fonts, "fn main()", style(MONO, 600, true)),
        ["LiberationMono-BoldItalic.ttf"]
    );
    assert_eq!(
        faces(&fonts, "fn main()", style(MONO, 400, false)),
        ["LiberationMono-Regular.ttf"]
    );
}

#[test]
fn characters_fall_back_per_cluster_in_chromium_order() {
    let fonts = all_fonts();
    assert_eq!(
        faces(&fonts, "ok 🚀", style(SANS, 400, false)),
        ["NotoSans-Regular.ttf", "NotoColorEmoji.ttf"]
    );
    assert_eq!(
        faces(&fonts, "日本", style(MONO, 400, false)),
        ["NotoSansCJK-Regular.ttc"]
    );
    assert_eq!(
        faces(&fonts, "שלום", style(SANS, 400, false)),
        ["NotoSansHebrew-Regular.ttf"]
    );
    assert_eq!(
        faces(&fonts, "مرحبا", style(SANS, 400, false)),
        ["NotoSansArabic-Regular.ttf"]
    );
    assert_eq!(
        faces(&fonts, "Привет", style(MONO, 400, false)),
        ["LiberationMono-Regular.ttf"]
    );
}

#[test]
fn hexagons_draw_in_noto_sans_symbols2_without_a_pack() {
    let fonts = Fonts::new();
    for family in [SANS, MONO] {
        assert_eq!(
            faces(&fonts, "⬡⬢", style(family, 400, false)),
            ["NotoSansSymbols2-Subset.ttf"],
            "{family}"
        );
    }
}

#[test]
fn keycaps_and_vs16_request_the_faces_they_draw_with() {
    let all = all_fonts();
    for (text, packs, face) in [
        (
            "ក\u{fe0f}",
            &[Pack::KhmerWords, Pack::Khmer][..],
            "NotoSansKhmer-Regular.ttf",
        ),
        ("A\u{fe0f}", &[], "NotoSans-Regular.ttf"),
        ("©️", &[Pack::Emoji], "NotoColorEmoji.ttf"),
        ("⚠️", &[Pack::Emoji], "NotoColorEmoji.ttf"),
        ("1️⃣", &[Pack::Emoji], "NotoColorEmoji.ttf"),
        (
            "0\u{fe0f}\u{1f3fd}\u{20e3}",
            &[Pack::Emoji],
            "NotoColorEmoji.ttf",
        ),
        ("1\u{20e3}", &[], "NotoSans-Regular.ttf"),
        ("#\u{fe0e}\u{20e3}", &[], "NotoSans-Regular.ttf"),
        ("*\u{20e3}\u{fe0f}", &[], "NotoSans-Regular.ttf"),
        ("A\u{20e3}", &[], "NotoSans-Regular.ttf"),
        ("0\u{301}\u{fe0f}\u{20e3}", &[], "NotoSans-Regular.ttf"),
        (
            "\u{600}\u{20e3}\u{fe0f}",
            &[Pack::Arabic],
            "NotoSans-Regular.ttf",
        ),
        ("\u{20e3}", &[Pack::Emoji], "NotoColorEmoji.ttf"),
    ] {
        assert_eq!(Pack::needed_by(text), packs, "{text:?}");
        for fonts in [&all, &with_packs(packs)] {
            assert_eq!(
                faces(fonts, text, style(SANS, 400, false)),
                [face],
                "{text:?}"
            );
        }
    }
}

#[test]
fn a_keycap_mark_in_a_new_face_draws_as_a_separate_emoji() {
    let opts = Options::new(454.0, Theme::Light);
    let draw = |html: &str| {
        let preflight = Fonts::preflight();
        render_markdown(&preflight, html, &opts).unwrap();
        let fonts = with_packs(&preflight.wanted());
        let out = render_markdown(&fonts, html, &opts).unwrap();
        assert!(out.report.warnings.is_empty(), "{html}");
        let glyphs: Vec<_> = out
            .list
            .items
            .iter()
            .filter_map(|item| match item {
                Item::Glyphs { face, glyphs, .. } => {
                    Some((fonts.face(*face)?.file(), glyphs.len()))
                }
                _ => None,
            })
            .collect();
        let pixels = sosie_core::rasterize(&fonts, &out.list, opts.dpr, &opts.limits).unwrap();
        (glyphs, pixels)
    };
    for tag in ["code", "em"] {
        let mark = format!("<{tag}>&#x20E3;</{tag}>");
        for prefix in ["x ", "x"] {
            let (glyphs, _) = draw(&format!("<p>{prefix}{mark}</p>"));
            assert_eq!(glyphs.last(), Some(&("NotoColorEmoji.ttf", 1)));
        }
        let (glyphs, plain) = draw(&format!("<p>0{mark}</p>"));
        assert_eq!(
            glyphs,
            [("NotoSans-Regular.ttf", 1), ("NotoColorEmoji.ttf", 1)],
            "{tag}"
        );
        let (_, vs15) = draw(&format!("<p>0&#xFE0E;{mark}</p>"));
        assert!(plain == vs15, "{tag}");
    }
    let (glyphs, _) = draw(
        r#"<div class="highlight highlight-text-restructuredtext"><pre>*<span class="pl-mi">&#x20E3;italic</span>*</pre></div>"#,
    );
    assert!(glyphs.contains(&("NotoColorEmoji.ttf", 1)));
    assert!(glyphs.contains(&("LiberationMono-Italic.ttf", 6)));
}

#[test]
fn vs15_separates_the_keycap_digit_from_the_emoji_modifier_and_mark() {
    let fonts = with_packs(&[Pack::Emoji]);
    let draw = |text| faces(&fonts, text, style(SANS, 400, false));
    assert_eq!(draw("0\u{1f3fd}\u{20e3}"), ["NotoSans-Regular.ttf"]);
    assert_eq!(
        draw("0\u{fe0e}\u{1f3fd}\u{20e3}"),
        ["NotoSans-Regular.ttf", "NotoColorEmoji.ttf"]
    );
}

#[test]
fn an_interrupted_keycap_keeps_the_emoji_digit_and_a_text_mark() {
    for text in [
        "0\u{fe0f}\u{34f}\u{20e3}",
        "0\u{fe0f}\u{301}\u{20e3}",
        "0\u{fe0f}\u{341}\u{20e3}",
    ] {
        let fonts = with_packs(&Pack::needed_by(text));
        assert_eq!(
            faces(&fonts, text, style(SANS, 400, false)),
            ["NotoColorEmoji.ttf", "NotoSans-Regular.ttf"],
            "{text:?}"
        );
    }
}

fn noto_line(
    fonts: &Fonts,
    spans: &[(&str, bool)],
    dark: bool,
    width: f32,
    overflow_wrap: OverflowWrap,
) -> (sosie_core::TextLayout, DisplayList) {
    let (fg, bg) = if dark {
        ("#f0f6fc", "#0d1117")
    } else {
        ("#1f2328", "#ffffff")
    };
    let strut = TextStyle {
        family: FamilyList::parse(r#""Noto Sans", sans-serif"#),
        color: hex(fg),
        line_height: 24.0,
        ..style(SANS, 400, false)
    };
    let para = Paragraph {
        width,
        strut: strut.clone(),
        overflow_wrap,
        word_break: WordBreak::Normal,
        direction: Direction::Ltr,
        dpr: 2.0,
        advances: Advances::FreeType,
    };
    let inlines: Vec<Inline> = spans
        .iter()
        .map(|&(text, italic)| Inline::Text {
            text: text.into(),
            style: TextStyle {
                italic,
                ..strut.clone()
            },
        })
        .collect();
    let text = layout(fonts, &para, &inlines).unwrap();
    let mut list = DisplayList::new(100.0, text.height.max(24.0), hex(bg));
    text.paint(&mut list, 0.0, 0.0);
    (text, list)
}

fn changed(a: &sosie_core::Pixmap, b: &sosie_core::Pixmap) -> (usize, [u32; 4]) {
    let mut count = 0;
    let mut bounds = [u32::MAX, u32::MAX, 0, 0];
    for (i, (p, q)) in a.rgba.chunks(4).zip(b.rgba.chunks(4)).enumerate() {
        if p != q {
            let (x, y) = (i as u32 % a.width, i as u32 / a.width);
            count += 1;
            bounds = [
                bounds[0].min(x),
                bounds[1].min(y),
                bounds[2].max(x + 1),
                bounds[3].max(y + 1),
            ];
        }
    }
    (count, bounds)
}

#[test]
fn an_acute_after_an_emoji_draws_in_the_text_face_where_chromium_draws_it() {
    let limits = sosie_core::Limits::default();
    let all = all_fonts();
    for fonts in [&with_packs(&[Pack::Emoji]), &all] {
        for base in ["👍", "👍🏽", "⚠️", "👨‍👩‍👧", "1️⃣", "🇩🇪"] {
            for dark in [false, true] {
                let line = |text: &str| {
                    noto_line(fonts, &[(text, false)], dark, 100.0, OverflowWrap::Normal)
                };
                let (plain, list) = line(base);
                let before = sosie_core::rasterize(fonts, &list, 2.0, &limits).unwrap();
                let emoji: Vec<u32> = plain.lines[0].glyphs(0).map(|(_, _, g, _)| g.id).collect();
                let mut drawn = Vec::new();
                for (mark, bounds) in [('\u{301}', [25, 10, 32, 15]), ('\u{341}', [33, 10, 40, 15])]
                {
                    let text = format!("{base}{mark}");
                    assert_eq!(Pack::needed_by(&text), [Pack::Emoji], "{text:?}");
                    let (marked, list) = line(&text);
                    assert_eq!(marked.lines.len(), 1, "{text:?}");
                    assert_eq!(
                        marked.lines[0].ink_width, plain.lines[0].ink_width,
                        "{text:?}"
                    );
                    let glyphs: Vec<_> = marked.lines[0]
                        .glyphs(0)
                        .map(|(face, _, g, ch)| (fonts.face(face).unwrap().family(), g.id, ch))
                        .collect();
                    let (last, first) = glyphs.split_last().unwrap();
                    assert!(
                        first.iter().all(|g| g.0 == Family::NotoColorEmoji),
                        "{text:?}"
                    );
                    assert_eq!(
                        first.iter().map(|g| g.1).collect::<Vec<_>>(),
                        emoji,
                        "{text:?}"
                    );
                    assert_eq!((last.0, last.2), (Family::NotoSans, mark), "{text:?}");
                    assert_ne!(last.1, 0, "{text:?}");
                    let after = sosie_core::rasterize(fonts, &list, 2.0, &limits).unwrap();
                    assert_eq!(
                        changed(&before, &after),
                        (21, bounds),
                        "{text:?} dark {dark}"
                    );
                    drawn.push(after);
                }
                assert_eq!(
                    changed(&drawn[0], &drawn[1]),
                    (42, [25, 10, 40, 15]),
                    "{base:?}"
                );
            }
        }
    }
}

#[test]
fn the_text_acute_keeps_its_own_style_and_line_after_an_emoji() {
    let all = all_fonts();
    let emoji = with_packs(&[Pack::Emoji]);
    let italic = with_packs(&[Pack::Emoji, Pack::SansItalic]);
    for mark in ['\u{301}', '\u{341}'] {
        for (body, file) in [
            (format!("<p>👍{mark}</p>"), "NotoSans-Regular.ttf"),
            (format!("<p>👍<em>{mark}</em></p>"), "NotoSans-Italic.ttf"),
            (format!("<p><em>👍</em>{mark}</p>"), "NotoSans-Regular.ttf"),
            (format!("<p><em>👍{mark}</em></p>"), "NotoSans-Italic.ttf"),
        ] {
            let (packs, only) = if body.contains("<em>") {
                (&[Pack::Emoji, Pack::SansItalic][..], &italic)
            } else {
                (&[Pack::Emoji][..], &emoji)
            };
            for theme in [Theme::Light, Theme::Dark] {
                let opts = Options::new(200.0, theme);
                let preflight = Fonts::preflight();
                render_markdown(&preflight, &body, &opts).unwrap();
                assert_eq!(preflight.wanted(), packs, "{body}");
                for fonts in [only, &all] {
                    let out = render_markdown(fonts, &body, &opts).unwrap();
                    assert!(out.report.warnings.is_empty(), "{body}");
                    let width = out.geometry.texts[0].lines[0].width;
                    assert!((width - 17.46875).abs() <= 1.0 / 64.0, "{body}: {width}");
                    let files: Vec<_> = out
                        .list
                        .items
                        .iter()
                        .filter_map(|item| match item {
                            Item::Glyphs { face, .. } => Some(fonts.face(*face)?.file()),
                            _ => None,
                        })
                        .collect();
                    assert_eq!(files, ["NotoColorEmoji.ttf", file], "{body}");
                }
            }
        }
        let red = hex("#cf222e");
        let base = style(r#""Noto Sans", sans-serif"#, 400, false);
        let para = Paragraph {
            width: 100.0,
            strut: base.clone(),
            overflow_wrap: OverflowWrap::Normal,
            word_break: WordBreak::Normal,
            direction: Direction::Ltr,
            dpr: 2.0,
            advances: Advances::FreeType,
        };
        let spans = [
            Inline::Text {
                text: "👍".into(),
                style: base.clone(),
            },
            Inline::Text {
                text: mark.to_string(),
                style: TextStyle {
                    color: red,
                    ..base.clone()
                },
            },
        ];
        let text = layout(&emoji, &para, &spans).unwrap();
        let mut list = DisplayList::new(100.0, 24.0, hex("#ffffff"));
        text.paint(&mut list, 0.0, 0.0);
        let colors: Vec<_> = list
            .items
            .iter()
            .filter_map(|item| match item {
                Item::Glyphs { face, color, .. } => Some((emoji.face(*face)?.file(), *color)),
                _ => None,
            })
            .collect();
        assert_eq!(
            colors,
            [
                ("NotoColorEmoji.ttf", base.color),
                ("NotoSans-Regular.ttf", red)
            ]
        );
        for wrap in [OverflowWrap::Normal, OverflowWrap::Anywhere] {
            for words in [format!("x 👍{mark} y"), format!("xx👍{mark}yy")] {
                let (text, _) = noto_line(&emoji, &[(&words, false)], false, 1.0, wrap);
                let at = words.find(mark).unwrap();
                let line = text.lines.iter().find(|l| l.range.contains(&at)).unwrap();
                assert!(
                    line.range.contains(&(at - "👍".len())),
                    "{words:?} {wrap:?}"
                );
                assert!(
                    line.glyphs(0).any(|(_, _, g, ch)| ch == mark && g.id != 0),
                    "{words:?} {wrap:?}"
                );
            }
        }
    }
}

#[test]
fn only_a_mark_without_a_font_is_a_loss_after_an_emoji() {
    let opts = Options::new(200.0, Theme::Light);
    let fonts = with_packs(&[Pack::Emoji]);
    for (text, lost) in [
        ("👍\u{20d0}", Some("Inherited, 1 character")),
        ("👍\u{301}\u{20d0}", Some("Inherited, 1 character")),
        ("👨\u{301}\u{200d}👩", None),
    ] {
        let out = render_markdown(&fonts, &format!("<p>{text}</p>"), &opts).unwrap();
        let losses: Vec<_> = out.report.warnings.iter().map(|w| &*w.element).collect();
        assert_eq!(losses, Vec::from_iter(lost), "{text:?}");
    }
}

#[test]
fn vs16_keeps_the_warning_sign_in_emoji_after_a_grapheme_prefix() {
    let text = "\u{0d4e}⚠️";
    let packs = Pack::needed_by(text);
    assert_eq!(packs, [Pack::Emoji]);
    assert_eq!(
        faces(&with_packs(&packs), text, style(SANS, 400, false)),
        ["NotoSans-Regular.ttf", "NotoColorEmoji.ttf"]
    );
}

#[derive(Deserialize)]
struct SymbolRow {
    text: String,
    stack: String,
    style: String,
    faces: Vec<String>,
    width: f32,
}

#[derive(Deserialize)]
struct SymbolFaces {
    rows: Vec<SymbolRow>,
    boxes: Vec<SymbolRow>,
}

fn postscript_names(fonts: &Fonts, text: &str, style: TextStyle) -> Vec<String> {
    let lock: serde_json::Value = json("assets/fonts.lock.json");
    let listed = lock["fonts"].as_array().unwrap();
    let mut drawn: Vec<String> = faces(fonts, text, style)
        .iter()
        .map(|file| listed.iter().find(|f| f["file"] == *file).unwrap())
        .map(|f| f["postscript"].as_str().unwrap().to_string())
        .collect();
    drawn.sort_unstable();
    drawn.dedup();
    drawn
}

#[derive(Deserialize)]
struct MarkFaces {
    rows: Vec<SymbolRow>,
}

#[test]
fn a_marked_character_has_chromiums_faces_and_width_whatever_another_text_loads() {
    let all = all_fonts();
    let mut requested = std::collections::HashMap::new();
    let mut wrong = Vec::new();
    let captured: MarkFaces = json("crates/sosie-core/tests/mark-faces.json");
    for row in &captured.rows {
        let italic = row.style.starts_with("italic");
        let weight = row.style.trim_start_matches("italic ").parse().unwrap();
        let stack = if row.stack == "mono" { MONO } else { SANS };
        let mut packs = Pack::needed_by(&row.text);
        if italic {
            packs.extend(match row.stack.as_str() {
                "mono" => Pack::MONO_ITALIC,
                _ => Pack::SANS_ITALIC,
            });
        }
        let needed = requested
            .entry(packs.clone())
            .or_insert_with(|| with_packs(&packs));
        for (fonts, loaded) in [(&*needed, "needed"), (&all, "all")] {
            let style = style(stack, weight, italic);
            let drawn = postscript_names(fonts, &row.text, style.clone());
            let width = line_width(fonts, &row.text, style);
            if drawn != row.faces || (width - row.width).abs() > 1.0 / 16.0 {
                wrong.push(format!(
                    "{} in {} {}, {loaded} packs: {drawn:?} {width}, chromium {:?} {}",
                    row.text.escape_unicode(),
                    row.stack,
                    row.style,
                    row.faces,
                    row.width
                ));
            }
        }
    }
    assert!(wrong.is_empty(), "{}:\n{}", wrong.len(), wrong.join("\n"));
}

#[derive(Deserialize)]
struct CjkNames {
    rows: Vec<SymbolRow>,
    signs: String,
    pairs: std::collections::BTreeMap<String, Vec<f32>>,
}

fn drawn_names(fonts: &Fonts, text: &str, style: TextStyle) -> Vec<String> {
    let text = text.to_string();
    let name = |(family, _): (Family, _)| {
        let name = format!("{family:?}");
        match name.split_once("Cjk") {
            Some((kind, "")) => format!("{kind}CJKjp"),
            Some((kind, region)) => format!("{kind}CJK{}", region.to_lowercase()),
            None => name,
        }
    };
    let faces = drawn(fonts, &[Inline::Text { text, style }]);
    let mut names: Vec<String> = faces.into_iter().map(name).collect();
    names.sort_unstable();
    names.dedup();
    names
}

fn cjk_style(stack: &str, weight: u16) -> TextStyle {
    TextStyle {
        size: 16.0,
        ..style(stack, weight, false)
    }
}

#[test]
fn a_named_cjk_font_has_chromiums_faces_and_widths() {
    let all = all_fonts();
    let mut wrong = Vec::new();
    let captured: CjkNames = json("crates/sosie-core/tests/cjk-names.json");
    for row in &captured.rows {
        let style = cjk_style(&row.stack, row.style.parse().unwrap());
        let drawn = drawn_names(&all, &row.text, style.clone());
        let name = |face: &String| face.trim_end_matches("-Regular").to_string();
        let faces: Vec<String> = row.faces.iter().map(name).collect();
        let width = line_width(&all, &row.text, style);
        if drawn != faces || (width - row.width).abs() > 1.0 / 16.0 {
            wrong.push(format!(
                "{} in {} {}: {drawn:?} {width}, chromium {faces:?} {}",
                row.text, row.stack, row.style, row.width
            ));
        }
    }
    assert!(wrong.is_empty(), "{}:\n{}", wrong.len(), wrong.join("\n"));
}

#[test]
fn a_named_cjk_font_closes_up_its_own_punctuation() {
    let all = all_fonts();
    let mut wrong = Vec::new();
    let captured: CjkNames = json("crates/sosie-core/tests/cjk-names.json");
    let signs = || captured.signs.chars();
    let texts: Vec<String> = signs()
        .flat_map(|first| signs().map(move |second| format!("漢{first}{second}漢")))
        .collect();
    for (name, widths) in &captured.pairs {
        assert_eq!(texts.len(), widths.len(), "{name}");
        for (text, chromium) in texts.iter().zip(widths) {
            let width = line_width(&all, text, cjk_style(name, 400));
            if (width - chromium).abs() > 1.0 / 16.0 {
                wrong.push(format!("{text} in {name}: {width}, chromium {chromium}"));
            }
        }
    }
    assert!(wrong.is_empty(), "{}:\n{}", wrong.len(), wrong.join("\n"));
}

#[derive(Deserialize)]
struct ScriptRow {
    text: String,
    stack: String,
    families: Vec<String>,
}

#[derive(Deserialize)]
struct ScriptFaces {
    rows: Vec<ScriptRow>,
}

#[test]
fn script_text_has_chromiums_faces_with_the_packs_it_requests() {
    let all = all_fonts();
    let mut requested = std::collections::HashMap::new();
    let mut wrong = Vec::new();
    let captured: ScriptFaces = json("crates/sosie-core/tests/script-faces.json");
    for row in &captured.rows {
        let stack = if row.stack == "mono" { MONO } else { SANS };
        let packs = Pack::needed_by(&row.text);
        let needed = requested
            .entry(packs.clone())
            .or_insert_with(|| with_packs(&packs));
        let chromium: Vec<String> = row.families.iter().map(|f| f.replace(' ', "")).collect();
        for (fonts, loaded) in [(&*needed, "needed"), (&all, "all")] {
            let drawn: Vec<String> = postscript_names(fonts, &row.text, style(stack, 400, false))
                .iter()
                .map(|name| name.trim_end_matches("-Regular").replace("jp", "JP"))
                .collect();
            if drawn != chromium {
                wrong.push(format!(
                    "{:?} in {}, {loaded} packs: {drawn:?}, chromium {chromium:?}",
                    row.text, row.stack
                ));
            }
        }
    }
    assert!(wrong.is_empty(), "{}:\n{}", wrong.len(), wrong.join("\n"));
}

#[test]
fn a_run_of_one_font_has_one_fallback_face_across_elements() {
    let all = all_fonts();
    let plain = style(SANS, 400, false);
    let bold = style(SANS, 700, false);
    let mut red = plain.clone();
    red.color = hex("#ff0000");
    let sans = "NotoSans-Regular.ttf";
    let cjk = "NotoSansCJK-Regular.ttc";
    let bengali = "NotoSansBengali-Regular.ttf";
    let tamil = "NotoSansTamil-Regular.ttf";
    for (first, second, expected) in [
        (("1\u{20dd}", &red), ("漢", &plain), &[cjk][..]),
        (
            ("1\u{20dd}", &bold),
            ("漢", &plain),
            &["NotoSans-Bold.ttf", cjk],
        ),
        (
            ("1\u{20dd}", &plain),
            ("🚀漢", &plain),
            &[sans, "NotoColorEmoji.ttf", cjk],
        ),
        (("தமிழ்", &red), ("।", &plain), &[tamil]),
        (("தமிழ்", &bold), ("।", &plain), &[tamil, bengali]),
    ] {
        let parts = [first, second].map(|(text, style)| Inline::Text {
            text: text.to_string(),
            style: style.clone(),
        });
        let preflight = Fonts::preflight();
        faces_of(&preflight, &parts);
        for fonts in [&with_packs(&preflight.wanted()), &all] {
            assert_eq!(faces_of(fonts, &parts), expected, "{parts:?}");
        }
    }
}

#[test]
fn a_hidden_variation_selector_adds_no_width_to_an_emoji() {
    let fonts = all_fonts();
    let width = |text: &str| line_width(&fonts, text, style(SANS, 400, false));
    let alone = width("👍");
    for text in ["👍\u{fe0e}", "👍\u{fe0e}\u{301}", "👍\u{fe0f}"] {
        assert_eq!(width(text), alone, "{text:?}");
    }
}

#[test]
fn a_symbol_has_chromiums_face_and_width_whatever_packs_another_text_loads() {
    let all = all_fonts();
    let captured: SymbolFaces = json("crates/sosie-core/tests/symbol-faces.json");
    let mut wrong = Vec::new();
    for row in &captured.rows {
        let italic = row.style.starts_with("italic");
        let weight = row.style.trim_start_matches("italic ").parse().unwrap();
        let stack = if row.stack == "mono" { MONO } else { SANS };
        let mut packs = Pack::needed_by(&row.text);
        if italic {
            packs.extend(match row.stack.as_str() {
                "mono" => Pack::MONO_ITALIC,
                _ => Pack::SANS_ITALIC,
            });
        }
        let needed = with_packs(&packs);
        packs.push(Pack::Emoji);
        let emoji = with_packs(&packs);
        for (fonts, loaded) in [(&needed, "needed"), (&emoji, "emoji"), (&all, "all")] {
            let drawn = postscript_names(fonts, &row.text, style(stack, weight, italic));
            let width = line_width(fonts, &row.text, style(stack, weight, italic));
            if drawn != row.faces || (width - row.width).abs() > 1.0 / 64.0 {
                wrong.push(format!(
                    "{:?} in {} {}, {loaded} packs: {drawn:?} {width}, chromium {:?} {}",
                    row.text, row.stack, row.style, row.faces, row.width
                ));
            }
        }
    }
    assert!(wrong.is_empty(), "{}:\n{}", wrong.len(), wrong.join("\n"));
}

#[test]
fn a_symbol_that_chromium_draws_as_a_box_in_the_container_draws_in_noto_sans_math() {
    let fonts = Fonts::new();
    let captured: SymbolFaces = json("crates/sosie-core/tests/symbol-faces.json");
    assert_eq!(captured.boxes.len(), 190);
    for row in &captured.boxes {
        let italic = row.style.starts_with("italic");
        let weight = row.style.trim_start_matches("italic ").parse().unwrap();
        let (stack, primary) = if row.stack == "mono" {
            (MONO, "LiberationMono")
        } else {
            (SANS, "NotoSans-")
        };
        assert!(
            row.faces.len() == 1 && row.faces[0].starts_with(primary),
            "{:?} has a glyph in {:?} in the container",
            row.text,
            row.faces
        );
        assert_eq!(
            faces(&fonts, &row.text, style(stack, weight, italic)),
            ["NotoSansMath-Subset.ttf"],
            "{:?} in {} {}",
            row.text,
            row.stack,
            row.style
        );
    }
}

fn line_width(fonts: &Fonts, text: &str, style: TextStyle) -> f32 {
    let para = Paragraph {
        width: 400.0,
        strut: style.clone(),
        overflow_wrap: OverflowWrap::Normal,
        word_break: WordBreak::Normal,
        direction: Direction::Ltr,
        dpr: 2.0,
        advances: Advances::FreeType,
    };
    let text = Inline::Text {
        text: text.into(),
        style,
    };
    let text = layout(fonts, &para, &[text]).unwrap();
    text.lines.first().map_or(0.0, |line| line.ink_width)
}

fn khmer_line(text: &str) -> sosie_core::TextLayout {
    let fonts = all_fonts();
    let style = TextStyle {
        size: 16.0,
        line_height: 24.0,
        ..style(SANS, 400, false)
    };
    let para = Paragraph {
        width: 72.0,
        strut: style.clone(),
        overflow_wrap: OverflowWrap::Normal,
        word_break: WordBreak::Normal,
        direction: Direction::Ltr,
        dpr: 1.0,
        advances: Advances::FreeType,
    };
    let text = Inline::Text {
        text: text.into(),
        style,
    };
    layout(&fonts, &para, &[text]).unwrap()
}

fn check_minus(fonts: &Fonts, stack: &str, text: &str, expected: Family, width: f32) {
    let style = style(stack, 400, false);
    let para = Paragraph {
        width: 454.0,
        strut: style.clone(),
        overflow_wrap: OverflowWrap::Anywhere,
        word_break: WordBreak::Normal,
        direction: Direction::Auto,
        dpr: 2.0,
        advances: Advances::FreeType,
    };
    let inline = Inline::Text {
        text: text.into(),
        style,
    };
    let result = layout(fonts, &para, &[inline]).unwrap();
    assert_eq!(result.lines.len(), 1);
    let line = &result.lines[0];
    let minus = ['−', '\u{301}', '\u{341}'];
    let mut count = 0;
    for (face, _, glyph, ch) in line.glyphs(0) {
        assert_ne!(glyph.id, 0, "{text:?} in {stack}");
        if minus.contains(&ch) {
            assert_eq!(
                fonts.face(face).unwrap().family(),
                expected,
                "{text:?} in {stack}"
            );
            count += 1;
        }
    }
    assert_eq!(count, text.matches(minus).count(), "{text:?} in {stack}");
    assert!(
        (line.ink_width - width).abs() <= 1.0 / 64.0,
        "{text:?} in {stack}: {} vs {width}",
        line.ink_width
    );
}

#[test]
fn minus_respects_the_first_named_cjk_position_after_sans_serif() {
    use Family::{LiberationMono, NotoSansBengali, NotoSansCjk, NotoSansCjkCore};
    let all = all_fonts();
    let bengali = (NotoSansBengali, 40.453125);
    let cjk = (NotoSansCjk, 39.9375);
    let core = (NotoSansCjkCore, 39.9375);
    let mono = (LiberationMono, 40.5625);
    for (stack, plain, acute) in [
        ("sans-serif, monospace, Noto Sans CJK JP", mono, mono),
        ("sans-serif, Noto Sans CJK JP, monospace", core, cjk),
        (
            "sans-serif, Noto Sans Bengali, Noto Sans CJK JP",
            bengali,
            cjk,
        ),
        ("sans-serif, Noto Sans CJK JP, Noto Sans Bengali", core, cjk),
        ("sans-serif, monospace", mono, mono),
        ("sans-serif", bengali, cjk),
        ("Noto Sans, Noto Sans CJK JP, Noto Color Emoji", core, cjk),
        (
            "Noto Sans, Noto Sans Bengali, Noto Sans CJK JP",
            bengali,
            cjk,
        ),
        ("Noto Sans CJK JP, monospace", core, cjk),
        (MONO, mono, mono),
    ] {
        for (minus, (family, width)) in [("−", plain), ("−\u{301}", acute), ("−\u{341}", acute)]
        {
            check_minus(&all, stack, &format!("{minus}বাংলা"), family, width);
        }
    }
    let only = with_packs(&Pack::needed_by("−বাংলা"));
    let stack = "sans-serif, Noto Sans CJK JP, monospace";
    check_minus(&only, stack, "−বাংলা", NotoSansCjkCore, 39.9375);
    check_minus(
        &only,
        "sans-serif, Noto Sans CJK JP",
        "−বাংলা",
        NotoSansCjkCore,
        39.9375,
    );
}

#[test]
fn minus_stacks_can_differ_despite_equal_expanded_families() {
    for (a, b) in [
        (
            "sans-serif",
            "Noto Sans, Noto Sans CJK JP, Noto Color Emoji",
        ),
        (
            "sans-serif, monospace, Noto Sans CJK JP",
            "sans-serif, Noto Sans CJK JP, monospace",
        ),
        (
            "sans-serif, Noto Sans Bengali, Noto Sans CJK JP",
            "sans-serif, Noto Sans CJK JP, Noto Sans Bengali",
        ),
    ] {
        let (a, b) = (style(a, 400, false), style(b, 400, false));
        assert_eq!(a.family.families(), b.family.families());
        assert_ne!(a, b);
    }
    assert_eq!(
        FamilyList::parse("sans-serif, Noto Sans CJK JP, monospace"),
        FamilyList::parse("sans-serif, Noto Sans CJK JP, monospace, Noto Sans CJK JP")
    );
}

#[test]
fn a_symbol_requests_cjk_only_for_marks_of_that_face() {
    for text in [
        "−\u{302}",
        "−\u{301}\u{302}",
        "+\u{301}",
        "1\u{20dd}",
        "বাংলা",
    ] {
        assert!(!Pack::needed_by(text).contains(&Pack::Cjk), "{text:?}");
    }
    for text in ["−\u{301}", "−\u{341}", "−\u{300}", "→\u{301}\u{300}"] {
        assert_eq!(Pack::needed_by(text), [Pack::Cjk], "{text:?}");
    }
}

#[test]
fn a_plain_minus_in_latin_text_has_chromiums_width_without_a_pack() {
    let core = Fonts::new();
    let cjk = with_packs(&[Pack::Cjk]);
    for (text, width) in [
        ("−", 7.78125),
        ("A−B", 25.828125),
        ("1−2", 23.796875),
        ("−3.2%", 39.171875),
        ("−12 ms", 47.234375),
        ("+620/−7", 53.03125),
        ("The score fell by −3 points.", 173.875),
        ("The render time is at −56 % for the large page.", 304.375),
        ("−12 ms on the first run, −8 ms on the second.", 296.625),
        (
            "The table has the overhead, using (If / NoIf − 1) × 100.",
            351.234_38,
        ),
    ] {
        assert!(Pack::needed_by(text).is_empty(), "{text:?}");
        check_minus(&core, SANS, text, Family::NotoSansCjkCore, width);
        check_minus(&cjk, SANS, text, Family::NotoSansCjkCore, width);
    }
}

#[test]
fn minus_keeps_its_face_and_pixels_when_another_paragraph_loads_cjk() {
    use Family::{NotoSansBengali, NotoSansCjk, NotoSansDevanagari, NotoSansTamil};
    let all = all_fonts();
    let mut requested = std::collections::HashMap::new();
    for (text, family, width) in [
        ("−বাংলা", NotoSansBengali, 40.453125),
        ("বাংলা−", NotoSansBengali, 40.453125),
        ("−अ", NotoSansDevanagari, 18.421875),
        ("अ−", NotoSansDevanagari, 18.421875),
        ("−அ", NotoSansTamil, 23.703125),
        ("அ−", NotoSansTamil, 23.703125),
        ("−\u{301}", NotoSansCjk, 7.78125),
        ("−\u{341}", NotoSansCjk, 7.78125),
        ("−\u{301}বাংলা", NotoSansCjk, 39.9375),
        ("বাংলা−\u{301}", NotoSansCjk, 39.9375),
        ("−\u{341}বাংলা", NotoSansCjk, 39.9375),
        ("বাংলা−\u{341}", NotoSansCjk, 39.9375),
    ] {
        for theme in [Theme::Light, Theme::Dark] {
            let opts = Options::new(200.0, theme);
            let mut first = None;
            for tail in [
                "",
                "<p>漢</p>",
                "<p>−\u{301}</p>",
                "<p>−\u{341}</p>",
                "<p>−\u{301}</p><p>漢</p>",
                "<p>−\u{341}</p><p>漢</p>",
            ] {
                let html = format!("<p>{text}</p>{tail}");
                let preflight = Fonts::preflight();
                render_markdown(&preflight, &html, &opts).unwrap();
                let packs = preflight.wanted();
                let only = requested
                    .entry(packs.clone())
                    .or_insert_with(|| with_packs(&packs));
                for fonts in [&*only, &all] {
                    check_minus(fonts, SANS, text, family, width);
                    let out = render_markdown(fonts, &html, &opts).unwrap();
                    assert!(out.report.warnings.is_empty(), "{html}");
                    let line = &out.geometry.texts[0].lines[0];
                    assert_eq!(line.text, text);
                    assert!(
                        (line.width - width).abs() <= 1.0 / 64.0,
                        "{html}: {}",
                        line.width
                    );
                    let pixels =
                        sosie_core::rasterize(fonts, &out.list, opts.dpr, &opts.limits).unwrap();
                    let crop = &pixels.rgba[..400 * 42 * 4];
                    assert!(
                        first.get_or_insert_with(|| crop.to_vec()) == crop,
                        "{html} {theme:?} {packs:?}"
                    );
                }
            }
        }
    }
}

#[test]
fn an_armenian_full_stop_with_an_acute_keeps_its_face_with_georgian_loaded() {
    let text = "։\u{301}";
    for input in [text, "։\u{301}\nქართული"] {
        let fonts = with_packs(&Pack::needed_by(input));
        assert_eq!(
            faces(&fonts, text, style(SANS, 400, false)),
            ["NotoSans-Regular.ttf"]
        );
    }
}

#[test]
fn the_missing_armenian_full_stop_keeps_its_visible_acute_beside_georgian() {
    use sosie_core::github::{markdown::Warning, WarningCode};
    let all = all_fonts();
    let georgian = (Family::NotoSansGeorgian, false);
    let missing = (Family::NotoSans, true);
    let acute = (Family::NotoSans, false);
    for (body, width, expected) in [
        ("<p>ა։</p>", 16.09375, &[georgian, missing, acute][..]),
        ("<p>։ა</p>", 16.09375, &[missing, acute, georgian]),
        ("<p>։</p>", 8.40625, &[missing, acute]),
        ("<p>։</p><p>ა</p>", 8.40625, &[missing, acute, georgian]),
    ] {
        for theme in [Theme::Light, Theme::Dark] {
            let opts = Options::new(200.0, theme);
            for stop in ["։\u{301}", "։\u{341}"] {
                let html = body.replace('։', stop);
                let preflight = Fonts::preflight();
                render_markdown(&preflight, &html, &opts).unwrap();
                let packs = preflight.wanted();
                let only = with_packs(&packs);
                for fonts in [&only, &all] {
                    let out = render_markdown(fonts, &html, &opts).unwrap();
                    let actual = out.geometry.texts[0].lines[0].width;
                    assert!(
                        (actual - width).abs() <= 1.0 / 64.0,
                        "{html}: {actual} vs {width}"
                    );
                    let mut drawn = Vec::new();
                    for item in &out.list.items {
                        if let Item::Glyphs { face, glyphs, .. } = item {
                            let family = fonts.face(*face).unwrap().family();
                            drawn.extend(glyphs.iter().map(|g| (family, g.id == 0)));
                        }
                    }
                    assert_eq!(drawn, expected, "{html}");
                    assert_eq!(
                        out.report.warnings,
                        [Warning {
                            code: WarningCode::GlyphMissing,
                            element: "Armenian, 1 character".into(),
                        }],
                        "{html}"
                    );
                    let draw = |list: &DisplayList| {
                        sosie_core::rasterize(fonts, list, opts.dpr, &opts.limits).unwrap()
                    };
                    let control = |text: &str| {
                        let reference = body.replace('։', text);
                        draw(&render_markdown(fonts, &reference, &opts).unwrap().list)
                    };
                    let pixels = draw(&out.list);
                    assert!(pixels == control("\u{378}\u{301}"), "{html} {theme:?}");
                    assert!(pixels != control("\u{378}"), "{html} {theme:?}");
                }
                let mut wanted = vec![Pack::Armenian];
                if body.contains('ა') {
                    wanted.push(Pack::Georgian);
                }
                assert_eq!(packs, wanted, "{html}");
            }
        }
    }
}

#[test]
fn an_armenian_full_stop_requests_its_own_pack_beside_georgian() {
    for stop in ["։", "։\u{301}", "։\u{341}", "։\u{308}"] {
        for text in [format!("ა{stop}"), format!("{stop}ა")] {
            assert_eq!(
                Pack::needed_by(&text),
                [Pack::Armenian, Pack::Georgian],
                "{text:?}"
            );
        }
    }
}

#[test]
fn the_armenian_stop_respects_other_scripts_and_explicit_faces() {
    let fonts = with_packs(&[Pack::Armenian, Pack::Georgian]);
    let draw = |text: &str, stack: &str| faces(&fonts, text, style(stack, 400, false));
    let georgian = "NotoSansGeorgian-Regular.ttf";
    let armenian = "NotoSansArmenian-Regular.ttf";
    for stop in ["։\u{301}", "։\u{341}"] {
        assert_eq!(draw(&format!("Ⰰ{stop}"), SANS), ["NotoSans-Regular.ttf"]);
        for stack in [
            "Noto Sans Georgian, Noto Sans Armenian",
            "Noto Sans Armenian, Noto Sans Georgian",
            "sans-serif, Noto Sans Georgian",
        ] {
            assert_eq!(draw(&format!("ა{stop}"), stack), [georgian], "{stack}");
        }
    }
    assert_eq!(
        draw("։\u{308}", "Noto Sans Georgian, Noto Sans Armenian"),
        [georgian]
    );
    assert_eq!(
        draw("։\u{308}", "Noto Sans Armenian, Noto Sans Georgian"),
        [armenian]
    );
}

#[test]
fn khmer_with_an_acute_and_thai_fit_on_one_line_like_chromium() {
    let t = khmer_line("ក\u{301}ภาษาไทย");
    assert_eq!(t.lines.len(), 1);
    assert!((t.lines[0].ink_width - 66.59375).abs() <= 1.0 / 64.0);
}

#[test]
fn khmer_with_vs16_and_thai_fit_on_one_line_like_chromium() {
    let t = khmer_line("ក\u{fe0f}ภาษาไทย");
    assert_eq!(t.lines.len(), 1);
    assert!((t.lines[0].ink_width - 67.171875).abs() <= 1.0 / 64.0);
    assert!(t.lines[0].glyphs(0).all(|(_, _, glyph, _)| glyph.id != 0));
}

#[test]
fn an_unloaded_pack_leaves_its_characters_on_the_primary_face() {
    let fonts = Fonts::new();
    assert_eq!(
        faces(&fonts, "日本", style(SANS, 400, false)),
        ["NotoSans-Regular.ttf"]
    );
}

#[test]
fn a_cjk_bracket_before_a_zero_width_non_joiner_draws_in_the_cjk_face() {
    let fonts = all_fonts();
    for html in [
        "<p dir=\"auto\">中）\u{200c}文</p>",
        "<p dir=\"auto\"><code>中）\u{200c}文</code></p>",
    ] {
        let list = render_markdown(&fonts, html, &Options::new(454.0, Theme::Light))
            .unwrap_or_else(|e| panic!("{e}"))
            .list;
        let runs: Vec<(&str, Vec<u32>)> = list
            .items
            .iter()
            .filter_map(|i| match i {
                Item::Glyphs { face, glyphs, .. } => fonts
                    .face(*face)
                    .map(|f| (f.file(), glyphs.iter().map(|g| g.id).collect())),
                _ => None,
            })
            .collect();
        assert!(
            runs.iter()
                .all(|(file, ids)| *file == "NotoSansCJK-Regular.ttc" && !ids.contains(&0)),
            "{html}: {runs:?}"
        );
    }
}

#[test]
fn the_packs_a_text_needs_draw_it_like_all_fonts() {
    let all = all_fonts();
    for text in [
        "plain ASCII, Привет, Ελληνικά",
        "漢字 and かな and カナ",
        "한국어",
        "「引用」。",
        "مرحبا",
        "שלום",
        "ok 🚀",
        "❤️ and 1️⃣",
        "🇩🇪 flag",
        "mixed 漢字 مرحبا שלום 👍",
    ] {
        let packs = Pack::needed_by(text);
        for (family, label) in [(SANS, "sans"), (MONO, "mono")] {
            assert_eq!(
                faces(&with_packs(&packs), text, style(family, 400, false)),
                faces(&all, text, style(family, 400, false)),
                "{label} {text:?} with {packs:?}"
            );
        }
    }
    assert_eq!(Pack::needed_by("plain ASCII, Привет"), Vec::<Pack>::new());
    assert_eq!(
        Pack::needed_by("mixed 漢字 مرحبا שלום 👍"),
        [Pack::Emoji, Pack::Cjk, Pack::Arabic, Pack::Hebrew]
    );
}

#[test]
fn text_default_symbols_take_the_faces_chromium_draws_beside_an_emoji_only_character() {
    for fonts in [all_fonts(), with_packs(&[Pack::Emoji])] {
        for text in ["☺ ↩", "☺\u{fe0e} ↩"] {
            for (family, first) in [
                (SANS, "NotoColorEmoji.ttf"),
                (MONO, "LiberationMono-Regular.ttf"),
            ] {
                let drawn = faces(&fonts, text, style(family, 400, false));
                assert_eq!(drawn.first(), Some(&first), "{family} {text:?}: {drawn:?}");
                assert_eq!(
                    drawn.last(),
                    Some(&"NotoColorEmoji.ttf"),
                    "{family} {text:?}: {drawn:?}"
                );
            }
        }
    }
}

#[test]
fn full_width_punctuation_closes_up_like_in_chromium() {
    let fonts = with_packs(&[Pack::Cjk]);
    let plain = style(SANS, 400, false);
    let width = |text: &str| line_width(&fonts, text, plain.clone());
    let opens = "（「『【《〈〔［｛〖〘〚〝｟";
    let closes = "）」』】》〉〕］｝〗〙〛〞〟｠、。，．";
    let signs = "（）「」『』【】《》〈〉〔〕［］｛｝、。，．：；！？・·‧“”‘’…—～()[]!,.:;a1한";
    let narrow = "·‧“”‘’…—()[]!,.:;a1";
    let around = width("测测");
    let alone = |sign: char| width(&format!("测{sign}测")) - around;
    for first in opens.chars().chain(closes.chars()).chain(signs.chars()) {
        for second in opens.chars().chain(closes.chars()).chain(signs.chars()) {
            if narrow.contains(first) && narrow.contains(second) {
                continue;
            }
            let after_open = opens.contains(first) || closes.contains(first);
            let open = opens.contains(second) && (after_open || "：；・·‧“‘([".contains(first));
            let before_close = closes.contains(second) || "：；・·‧”’)]".contains(second);
            let close = closes.contains(first) && (before_close || opens.contains(second));
            let expected = alone(first) + alone(second) - if open || close { 7.0 } else { 0.0 };
            let drawn = width(&format!("测{first}{second}测")) - around;
            assert!(
                (drawn - expected).abs() < 0.1,
                "{first}{second}: {drawn}, {expected}"
            );
        }
    }
}
