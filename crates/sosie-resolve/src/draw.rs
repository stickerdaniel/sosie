use crate::model::{self, Author, BodyPage, CommentSurface, PageKind, Resolved};
use crate::ModelError;
use sosie_core::github::code::{self, CodeRow, RowKind, Suggestion};
use sosie_core::github::review::{DiffRow, Event, Reply, Side, Thread, ThreadLabel};
use sosie_core::github::{
    render_comment, render_markdown, render_review, render_thread, Comment, CommentError, Impact,
    Instant, MarkdownError, Options, Origin, Page, Person, Report, Review, Surface, TimeError,
    WarningCode,
};
use sosie_core::github::{style_packs, Reaction};
use sosie_core::{DisplayList, Fonts, ImageError, LayoutError, LimitError, Limits, Pack, Theme};
use std::fmt;

#[derive(Clone, Debug, PartialEq)]
pub enum DrawError {
    Limit(LimitError),
    Layout(LayoutError),
    AvatarEncoding(ModelError),
    MediaEncoding(ModelError),
    AvatarImage(ImageError),
    Time {
        field: &'static str,
        error: TimeError,
    },
    MixedOrigins,
}

impl fmt::Display for DrawError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            DrawError::Limit(e) => write!(f, "{}: {e}", e.code()),
            DrawError::Layout(e) => write!(f, "{}", MarkdownError::Layout(*e)),
            DrawError::AvatarEncoding(e) | DrawError::MediaEncoding(e) => write!(f, "{e}"),
            DrawError::AvatarImage(e) => write!(f, "{e}"),
            DrawError::Time { field, error } => write!(f, "invalid-input: {field}: {error}"),
            DrawError::MixedOrigins => write!(
                f,
                "invalid-input: every body of one review needs the same origin"
            ),
        }
    }
}

impl std::error::Error for DrawError {}

impl From<MarkdownError> for DrawError {
    fn from(e: MarkdownError) -> Self {
        match e {
            MarkdownError::Limit(e) => DrawError::Limit(e),
            MarkdownError::Layout(e) => DrawError::Layout(e),
        }
    }
}

impl From<CommentError> for DrawError {
    fn from(e: CommentError) -> Self {
        match e {
            CommentError::Markdown(e) => e.into(),
            CommentError::Avatar(e) => DrawError::AvatarImage(e),
            CommentError::Limit(e) => DrawError::Limit(e),
        }
    }
}

pub struct Layout {
    pub list: DisplayList,
    pub report: Report,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Source {
    Resolve,
    Render,
}

impl Source {
    pub fn as_str(self) -> &'static str {
        match self {
            Source::Resolve => "resolve",
            Source::Render => "render",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Finding {
    pub code: WarningCode,
    pub element: String,
    pub origin: Source,
}

impl Finding {
    pub fn impact(&self) -> Impact {
        self.code.impact()
    }
}

pub fn findings<'r>(
    resolved: &Resolved,
    reports: impl IntoIterator<Item = &'r Report>,
) -> Vec<Finding> {
    let notes = resolved.cost().map_or(&[][..], |c| c.warnings.as_slice());
    let mut out: Vec<Finding> = notes
        .iter()
        .map(|n| Finding {
            code: n.code,
            element: n.element.clone(),
            origin: Source::Resolve,
        })
        .chain(reports.into_iter().flat_map(|r| {
            r.warnings.iter().map(|w| Finding {
                code: w.code,
                element: w.element.clone(),
                origin: Source::Render,
            })
        }))
        .collect();
    out.sort();
    out.dedup();
    out
}

pub fn text(resolved: &Resolved, limits: &Limits) -> Result<String, DrawError> {
    let body = |html: &model::Html| -> Result<String, DrawError> {
        limits.html(&html.html).map_err(DrawError::Limit)?;
        Ok(sosie_core::github::body_text(
            &html.html,
            limits.max_nesting,
        ))
    };
    let text = match resolved {
        Resolved::Markdown(m) => return body(&m.body),
        Resolved::Comment(c) => [&c.author.login, &c.author.badges.join(" ")]
            .into_iter()
            .chain(&c.app)
            .chain([&body(&c.body)?])
            .map(String::as_str)
            .collect::<Vec<_>>()
            .join(" "),
        Resolved::Review(r) => {
            let mut text = format!(
                "{} {} View reviewed changes",
                r.author.login,
                r.author.badges.join(" ")
            );
            if let Some(b) = &r.body {
                text.push(' ');
                text.push_str(&body(b)?);
            }
            for t in &r.threads {
                text.push(' ');
                text.push_str(&thread_text(t, limits.max_nesting, &body)?);
            }
            text
        }
        Resolved::ReviewComment(c) => format!(
            "{} {} {}",
            c.author.login,
            c.author.badges.join(" "),
            thread_text(&c.thread, limits.max_nesting, &body)?
        ),
    };
    avatar(author(resolved))?;
    for t in threads(resolved) {
        for r in &t.replies {
            avatar(Some(&r.author))?;
        }
    }
    Ok(text)
}

fn threads(resolved: &Resolved) -> Vec<&model::Thread> {
    match resolved {
        Resolved::Review(r) => r.threads.iter().collect(),
        Resolved::ReviewComment(c) => vec![&c.thread],
        Resolved::Markdown(_) | Resolved::Comment(_) => Vec::new(),
    }
}

fn thread_text(
    t: &model::Thread,
    max_depth: usize,
    body: &dyn Fn(&model::Html) -> Result<String, DrawError>,
) -> Result<String, DrawError> {
    let mut out = code_text(t, max_depth);
    if let Some(label) = t.label {
        out.push(' ');
        out.push_str(core_label(label).text());
    }
    out.push(' ');
    out.push_str(&body(&t.body)?);
    for r in &t.replies {
        out.push(' ');
        out.push_str(&r.author.login);
        out.push(' ');
        out.push_str(&r.author.badges.join(" "));
        out.push(' ');
        out.push_str(&body(&r.body)?);
    }
    Ok(out)
}

pub fn packs(resolved: &Resolved, limits: &Limits) -> Result<Vec<Pack>, DrawError> {
    let view = |width, dpr, font_scale| Options {
        limits: *limits,
        dpr,
        font_scale,
        ..Options::new(width, Theme::Light)
    };
    let small = view(limits.min_width, limits.min_dpr, limits.min_font_scale);
    let large = view(limits.max_width, limits.max_dpr, limits.max_font_scale);
    packs_for(resolved, &large, Some(&small))
}

pub fn packs_for(
    resolved: &Resolved,
    opts: &Options,
    redraw: Option<&Options>,
) -> Result<Vec<Pack>, DrawError> {
    let limits = &opts.limits;
    text(resolved, limits)?;
    let preflight = Fonts::preflight();
    for view in std::iter::once(opts).chain(redraw) {
        let mut view = Options {
            limits: *limits,
            theme: Theme::Light,
            ..view.clone()
        };
        layout(resolved, &preflight, &view)?;
        if resolved.images().is_empty() && opts.media.is_empty() {
            break;
        }
        view.theme = Theme::Dark;
        layout(resolved, &preflight, &view)?;
    }
    Ok(packs_after(resolved, limits, &preflight))
}

pub fn packs_after(resolved: &Resolved, limits: &Limits, fonts: &Fonts) -> Vec<Pack> {
    let mut packs = fonts.wanted();
    let rows = threads(resolved).into_iter().flat_map(|t| {
        let rows = t.rows.iter().map(|r| r.html.as_str());
        rows.chain(t.suggestions.iter().flatten().map(|r| r.html.as_str()))
    });
    let emoji = match resolved {
        Resolved::Comment(c) if c.page == PageKind::Issue => Reaction::ALL
            .into_iter()
            .filter(|&r| c.reactions.0.count(r) > 0)
            .map(Reaction::emoji)
            .collect(),
        _ => String::new(),
    };
    let found = resolved
        .bodies()
        .into_iter()
        .chain(rows)
        .flat_map(|html| style_packs(html, limits.max_nesting).iter().copied())
        .chain(Pack::needed_by(&emoji));
    for pack in found {
        if !packs.contains(&pack) {
            packs.push(pack);
        }
    }
    packs
}

pub fn layout(resolved: &Resolved, fonts: &Fonts, opts: &Options) -> Result<Layout, DrawError> {
    let avatar = avatar(author(resolved))?;
    let opts = &Options {
        media: match resolved.images().is_empty() {
            true => opts.media.clone(),
            false => model::media(resolved.images()).map_err(DrawError::MediaEncoding)?,
        },
        ..opts.clone()
    };
    let avatar = avatar.as_deref();
    let with_origin = |origin: model::Origin| Options {
        origin: match origin {
            model::Origin::Posted => Origin::Posted,
            model::Origin::MarkdownEndpoint => Origin::MarkdownEndpoint,
        },
        ..opts.clone()
    };
    let dialect = |body: &model::Html| with_origin(body.origin);
    let (list, report) = match resolved {
        Resolved::Markdown(m) => {
            let opts = Options {
                surface: match m.page {
                    Some(BodyPage::File) => Surface::File,
                    Some(BodyPage::Pull) => Surface::PullRequestDescription,
                    Some(BodyPage::Issue) | None => Surface::Issue,
                },
                now: m.now.as_deref().map(|n| instant(n, "now")).transpose()?,
                ..dialect(&m.body)
            };
            let out = render_markdown(fonts, &m.body.html, &opts)?;
            (out.list, out.report)
        }
        Resolved::Comment(c) => {
            let CommentSurface {
                page,
                author,
                created_at,
                now,
                body,
                ..
            } = c;
            let comment = Comment {
                page: match page {
                    PageKind::Issue => Page::Issue,
                    PageKind::Pull => Page::Pull,
                },
                login: &author.login,
                avatar,
                created_at: instant(created_at, "createdAt")?,
                now: instant(now, "now")?,
                badges: &author.badges,
                app: c.app.as_deref(),
                body_html: &body.html,
                reactions: c.reactions.0,
                edited: c.edited,
                editor: c.editor.as_deref(),
            };
            let opts = Options {
                linked: c.linked,
                ..dialect(body)
            };
            let out = render_comment(fonts, &comment, &opts)?;
            (out.list, out.report)
        }
        Resolved::Review(r) => {
            let origin = shared_origin(
                r.body
                    .iter()
                    .chain(r.threads.iter().flat_map(model::Thread::bodies)),
            )?;
            let owned: Vec<_> = r.threads.iter().map(owned).collect::<Result<_, _>>()?;
            let replies: Vec<_> = r
                .threads
                .iter()
                .zip(&owned)
                .map(|(t, o)| replies(t, o))
                .collect::<Result<_, _>>()?;
            let threads: Vec<_> = r
                .threads
                .iter()
                .zip(&owned)
                .zip(&replies)
                .map(|((t, o), replies)| thread(t, o, replies))
                .collect();
            let review = Review {
                event: event(r.event),
                reviewer_is_author: r.reviewer_is_author,
                author: Person {
                    login: &r.author.login,
                    avatar,
                    badges: &r.author.badges,
                },
                created_at: instant(&r.created_at, "createdAt")?,
                now: instant(&r.now, "now")?,
                body_html: r.body.as_ref().map(|b| b.html.as_str()),
                threads: &threads,
                reactions: r.reactions.0,
                edited: r.edited,
            };
            let opts = Options {
                linked: r.linked,
                ..with_origin(origin)
            };
            let out = render_review(fonts, &review, &opts)?;
            (out.list, out.report)
        }
        Resolved::ReviewComment(c) => {
            let owned = owned(&c.thread)?;
            let replies = replies(&c.thread, &owned)?;
            let thread = thread(&c.thread, &owned, &replies);
            shared_origin(c.thread.bodies())?;
            let author = Person {
                login: &c.author.login,
                avatar,
                badges: &c.author.badges,
            };
            let out = render_thread(
                fonts,
                &author,
                instant(&c.created_at, "createdAt")?,
                instant(&c.now, "now")?,
                &thread,
                &Options {
                    linked: c.linked,
                    ..dialect(&c.thread.body)
                },
            )?;
            (out.list, out.report)
        }
    };
    Ok(Layout { list, report })
}

fn author(resolved: &Resolved) -> Option<&Author> {
    match resolved {
        Resolved::Markdown(_) => None,
        Resolved::Comment(c) => Some(&c.author),
        Resolved::Review(r) => Some(&r.author),
        Resolved::ReviewComment(c) => Some(&c.author),
    }
}

fn avatar(author: Option<&Author>) -> Result<Option<Vec<u8>>, DrawError> {
    Ok(author
        .map(Author::avatar_bytes)
        .transpose()
        .map_err(DrawError::AvatarEncoding)?
        .flatten())
}

fn instant(value: &str, field: &'static str) -> Result<Instant, DrawError> {
    Instant::parse(value).map_err(|error| DrawError::Time { field, error })
}

fn code_text(t: &model::Thread, max_depth: usize) -> String {
    let rows = t.rows.iter().map(|r| r.html.as_str());
    let suggested = t.suggestions.iter().flatten().map(|r| r.html.as_str());
    let mut out = t.path.clone();
    for html in rows.chain(suggested) {
        out.push(' ');
        out.push_str(&code::text_of(html, max_depth).unwrap_or_default());
    }
    out
}

fn shared_origin<'a>(
    mut bodies: impl Iterator<Item = &'a model::Html>,
) -> Result<model::Origin, DrawError> {
    let Some(first) = bodies.next() else {
        return Ok(model::Origin::MarkdownEndpoint);
    };
    if bodies.all(|b| b.origin == first.origin) {
        Ok(first.origin)
    } else {
        Err(DrawError::MixedOrigins)
    }
}

struct Owned {
    rows: Vec<DiffRow>,
    suggestions: Vec<Suggestion>,
    avatars: Vec<Option<Vec<u8>>>,
}

fn kind(k: model::RowKind) -> RowKind {
    match k {
        model::RowKind::Context => RowKind::Context,
        model::RowKind::Addition => RowKind::Addition,
        model::RowKind::Deletion => RowKind::Deletion,
        model::RowKind::Hunk => RowKind::Hunk,
    }
}

fn side(s: model::Side) -> Side {
    match s {
        model::Side::Left => Side::Left,
        model::Side::Right => Side::Right,
    }
}

fn event(e: model::Event) -> Event {
    match e {
        model::Event::Comment => Event::Comment,
        model::Event::Approve => Event::Approve,
        model::Event::RequestChanges => Event::RequestChanges,
    }
}

fn core_label(label: model::ThreadLabel) -> ThreadLabel {
    match label {
        model::ThreadLabel::Outdated => ThreadLabel::Outdated,
        model::ThreadLabel::Resolved => ThreadLabel::Resolved,
    }
}

fn replies<'a>(t: &'a model::Thread, o: &'a Owned) -> Result<Vec<Reply<'a>>, DrawError> {
    t.replies
        .iter()
        .zip(&o.avatars)
        .map(|(r, avatar)| {
            Ok(Reply {
                author: Person {
                    login: &r.author.login,
                    avatar: avatar.as_deref(),
                    badges: &r.author.badges,
                },
                created_at: instant(&r.created_at, "createdAt")?,
                body_html: &r.body.html,
                reactions: r.reactions.0,
                edited: r.edited,
            })
        })
        .collect()
}

fn owned(t: &model::Thread) -> Result<Owned, DrawError> {
    Ok(Owned {
        avatars: t
            .replies
            .iter()
            .map(|r| avatar(Some(&r.author)))
            .collect::<Result<_, _>>()?,
        rows: t
            .rows
            .iter()
            .map(|r| DiffRow {
                kind: kind(r.kind),
                left: r.left,
                right: r.right,
                html: r.html.clone(),
            })
            .collect(),
        suggestions: t
            .suggestions
            .iter()
            .map(|rows| Suggestion {
                rows: rows
                    .iter()
                    .map(|r| CodeRow {
                        kind: kind(r.kind),
                        number: r.number,
                        other: None,
                        html: r.html.clone(),
                    })
                    .collect(),
            })
            .collect(),
    })
}

fn thread<'a>(t: &'a model::Thread, o: &'a Owned, replies: &'a [Reply<'a>]) -> Thread<'a> {
    Thread {
        path: &t.path,
        label: t.label.map(core_label),
        collapsed: t.collapsed,
        rows: &o.rows,
        range: t.range.map(|r| (side(r.start), side(r.end))),
        body_html: &t.body.html,
        suggestions: &o.suggestions,
        replies,
        reactions: t.reactions.0,
        edited: t.edited,
    }
}
