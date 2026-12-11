use base64::engine::general_purpose::STANDARD;
use base64::Engine;
use serde::Deserialize;
use sosie_core::github::{self, render_comment, Comment, Instant, Options, Origin, Page};
use sosie_core::{encode, rasterize, Fonts, Format, Limits, Pack, Theme};
use std::error::Error;
use std::path::Path;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Resolved {
    page: String,
    author: Author,
    #[serde(default)]
    app: Option<String>,
    created_at: String,
    now: String,
    body: Body,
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

const WIDTH: f32 = 800.0;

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
        _ => return Err("usage: comment <resolved.json> <out-prefix> [--format png]".into()),
    };
    let r: Resolved = serde_json::from_slice(&std::fs::read(input)?)?;
    let limits = Limits::default();
    let text = format!(
        "{} {} {} {}",
        r.author.login,
        r.author.badges.join(" "),
        github::body_text(&r.body.html, limits.max_nesting),
        r.app.as_deref().unwrap_or_default()
    );
    let mut packs = Pack::needed_by(&text);
    packs.extend(github::style_packs(&r.body.html, limits.max_nesting));
    let fonts = fonts_for(packs)?;
    let avatar = r.author.avatar.map(|a| STANDARD.decode(a)).transpose()?;
    let comment = Comment {
        reactions: Default::default(),
        page: if r.page == "pull" {
            Page::Pull
        } else {
            Page::Issue
        },
        login: &r.author.login,
        avatar: avatar.as_deref(),
        created_at: Instant::parse(&r.created_at)?,
        now: Instant::parse(&r.now)?,
        badges: &r.author.badges,
        app: r.app.as_deref(),
        body_html: &r.body.html,
        edited: false,
        editor: None,
    };
    let origin = if r.body.origin == "markdown-endpoint" {
        Origin::MarkdownEndpoint
    } else {
        Origin::Posted
    };
    for (theme, name) in [(Theme::Light, "light"), (Theme::Dark, "dark")] {
        let options = Options {
            origin,
            ..Options::new(WIDTH, theme)
        };
        let out = render_comment(&fonts, &comment, &options)?;
        let pixmap = rasterize(&fonts, &out.list, options.dpr, &options.limits)?;
        let path = format!("{prefix}-{name}.{}", format.extension());
        std::fs::write(&path, encode(&pixmap, format)?)?;
        println!("{path}");
    }
    Ok(())
}
