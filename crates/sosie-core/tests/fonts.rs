mod common;

use common::{all_fonts, hex, read, MONO, SANS};
use serde::Deserialize;
use sha2::{Digest, Sha256};
use sosie_core::github::markdown::Options;
use sosie_core::github::render_markdown;
use sosie_core::{
    layout, Advances, Direction, DisplayList, FamilyList, FontError, Fonts, Inline, Item,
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
    }
}

fn faces(fonts: &Fonts, text: &str, style: TextStyle) -> Vec<&'static str> {
    let para = Paragraph {
        width: 400.0,
        strut: style.clone(),
        overflow_wrap: OverflowWrap::Anywhere,
        word_break: WordBreak::Normal,
        direction: Direction::Auto,
        dpr: 1.0,
        advances: Advances::Exact,
    };
    let t = layout(
        fonts,
        &para,
        &[Inline::Text {
            text: text.to_string(),
            style,
        }],
    )
    .unwrap_or_else(|e| panic!("{e}"));
    let mut list = DisplayList::new(400.0, 100.0, hex("#ffffff"));
    t.paint(&mut list, 0.0, 0.0);
    let mut out: Vec<&'static str> = list
        .items
        .iter()
        .filter_map(|i| match i {
            Item::Glyphs { face, .. } => fonts.face(*face).map(|f| f.file()),
            _ => None,
        })
        .collect();
    out.dedup();
    out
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
    assert_eq!(lock.fonts.len(), 20);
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
    let fonts = Fonts::new();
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
        let mut packs = preflight.wanted();
        packs.extend(sosie_core::github::style_packs(
            html,
            opts.limits.max_nesting,
        ));
        let fonts = with_packs(&packs);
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
    for text in ["0\u{fe0f}\u{34f}\u{20e3}", "0\u{fe0f}\u{301}\u{20e3}"] {
        let fonts = with_packs(&Pack::needed_by(text));
        assert_eq!(
            faces(&fonts, text, style(SANS, 400, false)),
            ["NotoColorEmoji.ttf", "NotoSans-Regular.ttf"],
            "{text:?}"
        );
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

fn with_packs(packs: &[Pack]) -> Fonts {
    let mut fonts = Fonts::new();
    for pack in packs {
        let asset = pack
            .asset()
            .unwrap_or_else(|| panic!("{pack:?} is not lazy"));
        fonts
            .register(read(asset))
            .unwrap_or_else(|e| panic!("{pack:?}: {e}"));
    }
    fonts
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
