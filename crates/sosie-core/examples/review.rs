use base64::engine::general_purpose::STANDARD;
use base64::Engine;
use serde::Deserialize;
use sosie_core::github::code::{text_of, CodeRow, RowKind, Suggestion};
use sosie_core::github::review::{render_review, DiffRow, Event, Person, Review, Side, Thread};
use sosie_core::github::{self, Instant, Options, Origin};
use sosie_core::{encode, rasterize, Fonts, Format, Limits, Pack, Theme};
use std::error::Error;
use std::path::Path;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Resolved {
    event: String,
    author: Author,
    reviewer_is_author: bool,
    created_at: String,
    now: String,
    body: Option<Body>,
    threads: Vec<ThreadIn>,
}

#[derive(Deserialize)]
struct Author {
    login: String,
    avatar: Option<String>,
    #[serde(default)]
    badges: Vec<String>,
}

#[derive(Deserialize)]
struct Body {
    html: String,
    origin: String,
}

#[derive(Deserialize)]
struct Range {
    start: String,
    end: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Row {
    kind: String,
    left: Option<u32>,
    right: Option<u32>,
    number: Option<u32>,
    html: String,
}

#[derive(Deserialize)]
struct ThreadIn {
    path: String,
    #[serde(default)]
    rows: Vec<Row>,
    range: Option<Range>,
    body: Body,
    #[serde(default)]
    suggestions: Vec<Vec<Row>>,
}

const WIDTH: f32 = 800.0;

fn kind(k: &str) -> RowKind {
    match k {
        "addition" => RowKind::Addition,
        "deletion" => RowKind::Deletion,
        "hunk" => RowKind::Hunk,
        _ => RowKind::Context,
    }
}

fn side(s: &str) -> Side {
    if s == "LEFT" {
        Side::Left
    } else {
        Side::Right
    }
}

fn fonts_for(packs: Vec<Pack>) -> Result<Fonts, Box<dyn Error>> {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../assets/fonts");
    let mut fonts = Fonts::new();
    for pack in packs {
        let file = match pack {
            Pack::Emoji => "NotoColorEmoji.ttf",
            Pack::Cjk => "NotoSansCJK-Regular.ttc",
            Pack::Arabic => "NotoSansArabic-Regular.ttf",
            Pack::Hebrew => "NotoSansHebrew-Regular.ttf",
            Pack::MonoItalic => "LiberationMono-Italic.ttf",
            Pack::MonoBoldItalic => "LiberationMono-BoldItalic.ttf",
            Pack::Core => continue,
        };
        fonts.register(std::fs::read(dir.join(file))?)?;
    }
    Ok(fonts)
}

fn main() -> Result<(), Box<dyn Error>> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let (input, prefix, format) = match args.as_slice() {
        [input, prefix] => (input, prefix, Format::Webp),
        [input, prefix, flag, png] if flag == "--format" && png == "png" => {
            (input, prefix, Format::Png)
        }
        _ => return Err("usage: review <resolved.json> <out-prefix> [--format png]".into()),
    };
    let r: Resolved = serde_json::from_slice(&std::fs::read(input)?)?;
    let limits = Limits::default();
    let depth = limits.max_nesting;
    let mut text = format!("{} {}", r.author.login, r.author.badges.join(" "));
    for t in &r.threads {
        text.push(' ');
        text.push_str(&t.path);
        text.push(' ');
        text.push_str(&github::body_text(&t.body.html, depth));
        for row in t.rows.iter().chain(t.suggestions.iter().flatten()) {
            text.push(' ');
            text.push_str(&text_of(&row.html, depth).unwrap_or_default());
        }
    }
    if let Some(b) = &r.body {
        text.push(' ');
        text.push_str(&github::body_text(&b.html, depth));
    }
    let mut packs = Pack::needed_by(&text);
    let bodies = r.body.iter().chain(r.threads.iter().map(|t| &t.body));
    let rows = r
        .threads
        .iter()
        .flat_map(|t| t.rows.iter().chain(t.suggestions.iter().flatten()));
    let styled = bodies
        .map(|b| &b.html)
        .chain(rows.map(|row| &row.html))
        .flat_map(|html| github::style_packs(html, depth));
    for pack in styled {
        if !packs.contains(pack) {
            packs.push(*pack);
        }
    }
    let fonts = fonts_for(packs)?;
    let avatar = r
        .author
        .avatar
        .as_ref()
        .map(|a| STANDARD.decode(a))
        .transpose()?;
    let rows: Vec<Vec<DiffRow>> = r
        .threads
        .iter()
        .map(|t| {
            t.rows
                .iter()
                .map(|w| DiffRow {
                    kind: kind(&w.kind),
                    left: w.left,
                    right: w.right,
                    html: w.html.clone(),
                })
                .collect()
        })
        .collect();
    let suggestions: Vec<Vec<Suggestion>> = r
        .threads
        .iter()
        .map(|t| {
            t.suggestions
                .iter()
                .map(|s| Suggestion {
                    rows: s
                        .iter()
                        .map(|w| CodeRow {
                            kind: kind(&w.kind),
                            number: w.number,
                            other: None,
                            html: w.html.clone(),
                        })
                        .collect(),
                })
                .collect()
        })
        .collect();
    let threads: Vec<Thread<'_>> = r
        .threads
        .iter()
        .enumerate()
        .map(|(i, t)| Thread {
            reactions: Default::default(),
            path: &t.path,
            rows: &rows[i],
            range: t.range.as_ref().map(|g| (side(&g.start), side(&g.end))),
            label: None,
            collapsed: false,
            body_html: &t.body.html,
            suggestions: &suggestions[i],
            replies: &[],
            edited: false,
        })
        .collect();
    let review = Review {
        reactions: Default::default(),
        event: match r.event.as_str() {
            "APPROVE" => Event::Approve,
            "REQUEST_CHANGES" => Event::RequestChanges,
            _ => Event::Comment,
        },
        reviewer_is_author: r.reviewer_is_author,
        author: Person {
            login: &r.author.login,
            avatar: avatar.as_deref(),
            badges: &r.author.badges,
        },
        created_at: Instant::parse(&r.created_at)?,
        now: Instant::parse(&r.now)?,
        body_html: r.body.as_ref().map(|b| b.html.as_str()),
        threads: &threads,
        edited: false,
    };
    let endpoint = r
        .threads
        .first()
        .map(|t| &t.body)
        .or(r.body.as_ref())
        .is_some_and(|b| b.origin == "markdown-endpoint");
    let origin = if endpoint {
        Origin::MarkdownEndpoint
    } else {
        Origin::Posted
    };
    for (theme, name) in [(Theme::Light, "light"), (Theme::Dark, "dark")] {
        let options = Options {
            origin,
            ..Options::new(WIDTH, theme)
        };
        let out = render_review(&fonts, &review, &options)?;
        let pixmap = rasterize(&fonts, &out.list, options.dpr, &options.limits)?;
        let path = format!("{prefix}-{name}.{}", format.extension());
        std::fs::write(&path, encode(&pixmap, format)?)?;
        println!("{path}");
    }
    Ok(())
}
