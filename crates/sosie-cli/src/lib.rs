#![forbid(unsafe_code)]

mod input;
pub mod output;
mod packs;
mod reviews;
pub mod table;

use output::{OutputError, Targets};
use serde_json::json;
use sosie_core::chart::NAME_WIDTH;
use sosie_core::github::{
    render_comment, render_markdown, render_review, render_thread, Comment, Instant, Options,
    Origin, Page, Person, Review,
};
use sosie_core::{
    chart, encode, rasterize, Chart, ChartError, DisplayList, Fonts, Format, LimitError, Limits,
    Pixmap, RenderError, Theme, WrappedName,
};
use sosie_resolve::model::{self, CommentSurface, MarkdownSurface, PageKind};
use sosie_resolve::{AnySpec, Clock, Fetch, FetchError, NoCache, Request, Resolved, Response};
use std::cell::OnceCell;
use std::ffi::{OsStr, OsString};
use std::fmt;
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use table::Command;

#[derive(Debug)]
pub enum Error {
    Usage {
        command: Option<&'static Command>,
        subject: String,
        reason: String,
    },
    Input {
        subject: String,
        reason: String,
    },
    Failure {
        subject: String,
        reason: String,
    },
}

impl Error {
    pub fn exit_code(&self) -> u8 {
        match self {
            Error::Usage { .. } | Error::Input { .. } => 2,
            Error::Failure { .. } => 1,
        }
    }
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Error::Usage {
                command,
                subject,
                reason,
            } => {
                let usage = command.map_or_else(table::global_usage, table::usage);
                write!(f, "sosie: {subject}: {reason}\n\n{usage}")
            }
            Error::Input { subject, reason } | Error::Failure { subject, reason } => {
                write!(f, "sosie: {subject}: {reason}")
            }
        }
    }
}

impl std::error::Error for Error {}

fn input(subject: impl Into<String>, reason: impl fmt::Display) -> Error {
    Error::Input {
        subject: subject.into(),
        reason: reason.to_string(),
    }
}

fn failure(subject: impl Into<String>, reason: impl fmt::Display) -> Error {
    Error::Failure {
        subject: subject.into(),
        reason: reason.to_string(),
    }
}

fn shown(path: &Path) -> String {
    path.display().to_string()
}

impl From<OutputError> for Error {
    fn from(e: OutputError) -> Self {
        match e {
            OutputError::NotRegular(path) => {
                failure(shown(&path), "exists and is not a regular file")
            }
            OutputError::Io { path, source } => failure(shown(&path), source),
            OutputError::Rollback {
                path,
                source,
                failed,
            } => {
                let mut reason = format!("{source}; rollback failed");
                for (p, e) in failed {
                    reason.push_str(&format!(", {}: {e}", p.display()));
                }
                failure(shown(&path), reason)
            }
        }
    }
}

struct Parsed {
    command: &'static Command,
    positionals: Vec<OsString>,
    values: Vec<(&'static str, OsString)>,
}

enum Invocation {
    GlobalHelp,
    Version,
    Help(&'static Command),
    Run(Parsed),
}

fn usage(command: Option<&'static Command>, subject: impl Into<String>, reason: &str) -> Error {
    Error::Usage {
        command,
        subject: subject.into(),
        reason: reason.to_string(),
    }
}

fn parse(args: impl IntoIterator<Item = OsString>) -> Result<Invocation, Error> {
    let mut args = args.into_iter();
    let names = table::COMMANDS
        .iter()
        .map(|c| c.name)
        .collect::<Vec<_>>()
        .join(", ");
    let first = match args.next() {
        None => return Err(usage(None, "command", &format!("missing, one of {names}"))),
        Some(a) => a,
    };
    let command = match first.to_str() {
        Some("--help" | "-h") => return Ok(Invocation::GlobalHelp),
        Some("help") => {
            return Ok(match args.next().as_deref().and_then(OsStr::to_str) {
                Some(name) => match table::find(name) {
                    Some(c) => Invocation::Help(c),
                    None => return Err(usage(None, name, "unknown command")),
                },
                None => Invocation::GlobalHelp,
            })
        }
        Some("--version" | "-V") => return Ok(Invocation::Version),
        Some(name) => table::find(name).ok_or_else(|| usage(None, name, "unknown command"))?,
        None => return Err(usage(None, first.to_string_lossy(), "unknown command")),
    };
    let mut positionals = Vec::new();
    let mut values = Vec::new();
    while let Some(arg) = args.next() {
        let text = arg.to_str();
        match text {
            Some("--help" | "-h") => return Ok(Invocation::Help(command)),
            Some(flag) if flag.starts_with("--") => {
                let (name, inline) = match flag.split_once('=') {
                    Some((n, v)) => (n, Some(OsString::from(v))),
                    None => (flag, None),
                };
                let Some(opt) = command.options.iter().find(|o| o.name == name) else {
                    return Err(usage(Some(command), name, "unknown option"));
                };
                if opt.value.is_empty() {
                    if inline.is_some() {
                        return Err(usage(Some(command), opt.name, "takes no value"));
                    }
                    values.push((opt.name, OsString::new()));
                    continue;
                }
                let value = match inline.or_else(|| args.next()) {
                    Some(v) => v,
                    None => {
                        return Err(usage(
                            Some(command),
                            opt.name,
                            &format!("needs a value {}", opt.value),
                        ))
                    }
                };
                values.push((opt.name, value));
            }
            _ => positionals.push(arg),
        }
    }
    if positionals.len() != command.positionals.len() {
        return Err(usage(
            Some(command),
            command.name,
            &format!("needs {}", command.positionals.join(" and ")),
        ));
    }
    Ok(Invocation::Run(Parsed {
        command,
        positionals,
        values,
    }))
}

impl Parsed {
    fn value(&self, name: &str) -> Option<&OsString> {
        self.values
            .iter()
            .rev()
            .find(|(n, _)| *n == name)
            .map(|(_, v)| v)
    }

    fn default(&self, name: &str) -> &'static str {
        self.command
            .options
            .iter()
            .find(|o| o.name == name)
            .map_or("", |o| o.default)
    }

    fn text(&self, name: &str) -> Result<String, Error> {
        match self.value(name) {
            None => Ok(self.default(name).to_string()),
            Some(v) => v
                .to_str()
                .map(str::to_string)
                .ok_or_else(|| usage(Some(self.command), name, "is not UTF-8")),
        }
    }

    fn number(&self, name: &str) -> Result<f32, Error> {
        self.text(name)?
            .parse::<f32>()
            .ok()
            .filter(|v| v.is_finite())
            .ok_or_else(|| usage(Some(self.command), name, "needs a number"))
    }

    fn format(&self) -> Result<Format, Error> {
        let fast = self.value("--fast").is_some();
        match (self.text("--format")?.as_str(), fast) {
            ("webp", false) => Ok(Format::Webp),
            ("png", false) => Ok(Format::Png),
            ("png", true) => Ok(Format::PngFast),
            ("webp", true) => Err(usage(Some(self.command), "--fast", "needs --format png")),
            _ => Err(usage(Some(self.command), "--format", "needs webp or png")),
        }
    }
}

struct LazyNet(OnceCell<sosie_resolve_net::Net>);

impl Fetch for LazyNet {
    fn fetch(&self, request: &Request) -> Result<Response, FetchError> {
        self.0
            .get_or_init(sosie_resolve_net::Net::from_env)
            .fetch(request)
    }
}

pub fn run(args: impl IntoIterator<Item = OsString>, stdout: &mut impl Write) -> Result<(), Error> {
    let clock = SystemClock {
        start: std::time::Instant::now(),
    };
    run_with(
        args,
        &mut io::stdin().lock(),
        stdout,
        &LazyNet(OnceCell::new()),
        &clock,
    )
}

pub fn exit(result: Result<(), Error>) -> std::process::ExitCode {
    match result {
        Ok(()) => std::process::ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("{e}");
            std::process::ExitCode::from(e.exit_code())
        }
    }
}

pub fn run_with(
    args: impl IntoIterator<Item = OsString>,
    stdin: &mut dyn Read,
    stdout: &mut impl Write,
    fetch: &dyn Fetch,
    clock: &dyn Clock,
) -> Result<(), Error> {
    let out = |stdout: &mut dyn Write, text: &str| {
        writeln!(stdout, "{text}").map_err(|e| failure("stdout", e))
    };
    match parse(args)? {
        Invocation::GlobalHelp => out(stdout, &table::global_usage()),
        Invocation::Help(c) => out(stdout, &table::usage(c)),
        Invocation::Version => out(stdout, &format!("sosie {}", env!("CARGO_PKG_VERSION"))),
        Invocation::Run(p) => match p.command.name {
            "chart" => chart_command(&p, stdin, stdout),
            "render" => render_command(&p, stdin, stdout),
            "explain" => explain_command(&p, stdin, stdout),
            "resolve" => resolve_command(&p, stdin, stdout, fetch, clock),
            other => unreachable!("command {other} has no handler"),
        },
    }
}

fn read_input(
    path: &OsStr,
    stdin: &mut dyn Read,
    max: Option<usize>,
) -> Result<(Vec<u8>, String), Error> {
    let (reader, name): (Box<dyn Read + '_>, String) = if path == "-" {
        (Box::new(stdin), "stdin".to_string())
    } else {
        let name = shown(Path::new(path));
        let file = std::fs::File::open(path).map_err(|e| failure(&name, e))?;
        (Box::new(file), name)
    };
    let limit = max.map_or(u64::MAX, |m| m as u64 + 1);
    let mut bytes = Vec::new();
    reader
        .take(limit)
        .read_to_end(&mut bytes)
        .map_err(|e| failure(&name, e))?;
    if let Some(max) = max.filter(|&m| bytes.len() > m) {
        return Err(input(
            &name,
            format!("input-too-large: more than {max} bytes"),
        ));
    }
    Ok((bytes, name))
}

fn output_paths(prefix: &OsStr, format: Format) -> [PathBuf; 2] {
    ["light", "dark"].map(|theme| {
        let mut path = prefix.to_os_string();
        path.push(format!("-{theme}.{}", format.extension()));
        PathBuf::from(path)
    })
}

fn write_images(
    prefix: &OsStr,
    format: Format,
    pixmaps: [Pixmap; 2],
    stdout: &mut impl Write,
) -> Result<(), Error> {
    let targets = Targets::check(output_paths(prefix, format))?;
    let paths = targets.paths();
    let [light, dark] = std::array::from_fn(|i| {
        encode(&pixmaps[i], format).map_err(|e| match e {
            e @ sosie_core::EncodeError::TooLarge { .. } => {
                failure(shown(&paths[i]), format!("{e}; PNG has no such limit"))
            }
            e => failure(shown(&paths[i]), e),
        })
    });
    let bytes = [light?, dark?];
    let stale = targets.write(
        bytes.each_ref().map(Vec::as_slice),
        |from: &Path, to: &Path| std::fs::rename(from, to),
    )?;
    let mut stderr = io::stderr().lock();
    for backup in stale {
        let _ = writeln!(stderr, "sosie: warning: stale-backup: {backup}");
    }
    for path in paths {
        writeln!(stdout, "{}", path.display()).map_err(|e| failure("stdout", e))?;
    }
    Ok(())
}

fn chart_command(p: &Parsed, stdin: &mut dyn Read, stdout: &mut impl Write) -> Result<(), Error> {
    let width: u32 = p
        .text("--width")?
        .parse()
        .map_err(|_| usage(Some(p.command), "--width", "needs a whole number of CSS px"))?;
    let format = p.format()?;
    let (json, name) = read_input(&p.positionals[0], stdin, None)?;
    let parsed = input::parse(&json).map_err(|why| input(&name, why))?;
    let chart = Chart::new(parsed.title, parsed.metrics).map_err(|e| input(&name, e))?;
    let fonts = Fonts::new();
    let draw = |theme: Theme| -> Result<(Pixmap, Vec<WrappedName>), Error> {
        let rendered = chart::render(&fonts, &chart, theme, width).map_err(|e| match e {
            ChartError::Width { .. } => input("--width", e),
            e => input(&name, e),
        })?;
        let pixmap = rasterize(&fonts, &rendered.list, 2.0, &Default::default())
            .map_err(|e| input(&name, e))?;
        Ok((pixmap, rendered.wrapped))
    };
    let (light, wrapped) = draw(Theme::Light)?;
    let (dark, _) = draw(Theme::Dark)?;
    write_images(&p.positionals[1], format, [light, dark], stdout)?;
    let mut stderr = io::stderr().lock();
    for WrappedName { index, lines } in wrapped {
        let metric = &chart.metrics()[index].name;
        let _ = writeln!(stderr, "sosie: warning: name-wrapped: metrics[{index}] name wraps onto {lines} lines in the {NAME_WIDTH} px name column: {metric:?}; a shorter name keeps the row on one line");
    }
    Ok(())
}

struct Surface {
    resolved: Resolved,
    fonts: Fonts,
    avatar: Option<Vec<u8>>,
    name: String,
}

fn body_text(html: &str, name: &str) -> Result<String, Error> {
    let limits = Limits::default();
    limits.html(html).map_err(|e| limit(&e, name))?;
    Ok(sosie_core::github::body_text(html, limits.max_nesting))
}

fn surface(path: &OsStr, stdin: &mut dyn Read) -> Result<Surface, Error> {
    let (bytes, name) = read_input(path, stdin, Some(model::MAX_INPUT_BYTES))?;
    let resolved = Resolved::parse(&bytes).map_err(|e| input(&name, e))?;
    let (text, avatar) = match &resolved {
        Resolved::Markdown(MarkdownSurface { body, .. }) => (body_text(&body.html, &name)?, None),
        Resolved::Comment(c) => (
            format!(
                "{} {} {}",
                c.author.login,
                c.author.badges.join(" "),
                body_text(&c.body.html, &name)?
            ),
            c.author.avatar_bytes().map_err(|e| input(&name, e))?,
        ),
        Resolved::Review(r) => {
            let mut text = format!(
                "{} {} View reviewed changes",
                r.author.login,
                r.author.badges.join(" ")
            );
            if let Some(body) = &r.body {
                text.push(' ');
                text.push_str(&body_text(&body.html, &name)?);
            }
            for t in &r.threads {
                text.push(' ');
                text.push_str(&reviews::text(t, Limits::default().max_nesting));
                text.push(' ');
                text.push_str(&body_text(&t.body.html, &name)?);
            }
            (text, r.author.avatar_bytes().map_err(|e| input(&name, e))?)
        }
        Resolved::ReviewComment(c) => (
            format!(
                "{} {} {} {}",
                c.author.login,
                c.author.badges.join(" "),
                reviews::text(&c.thread, Limits::default().max_nesting),
                body_text(&c.thread.body.html, &name)?
            ),
            c.author.avatar_bytes().map_err(|e| input(&name, e))?,
        ),
    };
    let fonts = packs::fonts_for(&text).map_err(|e| failure("fonts", e))?;
    Ok(Surface {
        resolved,
        fonts,
        avatar,
        name,
    })
}

struct Layout {
    list: DisplayList,
    warnings: Vec<sosie_core::github::Warning>,
    clipped: usize,
}

fn options(p: &Parsed, theme: Theme) -> Result<Options, Error> {
    Ok(Options {
        width: p.number("--width")?,
        dpr: p.number("--dpr")?,
        font_scale: p.number("--font-scale")?,
        page_y: 0.0,
        theme,
        limits: Limits::default(),
        origin: Origin::Posted,
    })
}

fn limit(e: &LimitError, name: &str) -> Error {
    let subject = match e {
        LimitError::SurfaceWidth { .. } => "--width",
        LimitError::Dpr { .. } => "--dpr",
        LimitError::FontScale { .. } => "--font-scale",
        _ => name,
    };
    input(subject, format!("{}: {e}", e.code()))
}

fn instant(value: &str, field: &str, name: &str) -> Result<Instant, Error> {
    Instant::parse(value).map_err(|e| input(name, format!("invalid-input: {field}: {e}")))
}

fn lay_out(s: &Surface, opts: &Options) -> Result<Layout, Error> {
    use sosie_core::github::{CommentError, MarkdownError};
    let markdown_error = |e: MarkdownError| match &e {
        MarkdownError::Limit(l) => limit(l, &s.name),
        MarkdownError::Layout(_) => input(&s.name, e),
    };
    let comment_error = |e: CommentError| match e {
        CommentError::Markdown(m) => markdown_error(m),
        CommentError::Limit(l) => limit(&l, &s.name),
        e @ CommentError::Avatar(_) => input(&s.name, e),
    };
    let with_origin = |origin: model::Origin| Options {
        origin: match origin {
            model::Origin::Posted => Origin::Posted,
            model::Origin::MarkdownEndpoint => Origin::MarkdownEndpoint,
        },
        ..opts.clone()
    };
    let dialect = |body: &model::Html| with_origin(body.origin);
    match &s.resolved {
        Resolved::Markdown(m) => {
            let out = render_markdown(&s.fonts, &m.body.html, &dialect(&m.body))
                .map_err(markdown_error)?;
            Ok(Layout {
                list: out.list,
                warnings: out.report.warnings,
                clipped: out.report.clipped_lines,
            })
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
                avatar: s.avatar.as_deref(),
                created_at: instant(created_at, "createdAt", &s.name)?,
                now: instant(now, "now", &s.name)?,
                badges: &author.badges,
                body_html: &body.html,
            };
            let out = render_comment(&s.fonts, &comment, &dialect(body)).map_err(comment_error)?;
            Ok(Layout {
                list: out.list,
                warnings: out.report.warnings,
                clipped: out.report.clipped_lines,
            })
        }
        Resolved::Review(r) => {
            let origin = reviews::origin(r.body.iter().chain(r.threads.iter().map(|t| &t.body)))
                .map_err(|e| input(&s.name, e))?;
            let owned: Vec<_> = r.threads.iter().map(reviews::owned).collect();
            let threads: Vec<_> = r
                .threads
                .iter()
                .zip(&owned)
                .map(|(t, o)| reviews::thread(t, o))
                .collect();
            let review = Review {
                event: reviews::event(r.event),
                reviewer_is_author: r.reviewer_is_author,
                author: Person {
                    login: &r.author.login,
                    avatar: s.avatar.as_deref(),
                    badges: &r.author.badges,
                },
                created_at: instant(&r.created_at, "createdAt", &s.name)?,
                now: instant(&r.now, "now", &s.name)?,
                body_html: r.body.as_ref().map(|b| b.html.as_str()),
                threads: &threads,
            };
            let out =
                render_review(&s.fonts, &review, &with_origin(origin)).map_err(comment_error)?;
            Ok(Layout {
                list: out.list,
                warnings: out.report.warnings,
                clipped: out.report.clipped_lines,
            })
        }
        Resolved::ReviewComment(c) => {
            let owned = reviews::owned(&c.thread);
            let thread = reviews::thread(&c.thread, &owned);
            let author = Person {
                login: &c.author.login,
                avatar: s.avatar.as_deref(),
                badges: &c.author.badges,
            };
            let out = render_thread(
                &s.fonts,
                &author,
                instant(&c.created_at, "createdAt", &s.name)?,
                instant(&c.now, "now", &s.name)?,
                &thread,
                &dialect(&c.thread.body),
            )
            .map_err(comment_error)?;
            Ok(Layout {
                list: out.list,
                warnings: out.report.warnings,
                clipped: out.report.clipped_lines,
            })
        }
    }
}

fn render_command(p: &Parsed, stdin: &mut dyn Read, stdout: &mut impl Write) -> Result<(), Error> {
    let format = p.format()?;
    let light_opts = options(p, Theme::Light)?;
    let dark_opts = options(p, Theme::Dark)?;
    let s = surface(&p.positionals[0], stdin)?;
    let draw = |opts: &Options| -> Result<(Pixmap, Layout), Error> {
        let layout = lay_out(&s, opts)?;
        let pixmap =
            rasterize(&s.fonts, &layout.list, opts.dpr, &opts.limits).map_err(|e| match e {
                RenderError::Limit(l) => limit(&l, &s.name),
                e => input(&s.name, e),
            })?;
        Ok((pixmap, layout))
    };
    let (light, layout) = draw(&light_opts)?;
    let (dark, _) = draw(&dark_opts)?;
    write_images(&p.positionals[1], format, [light, dark], stdout)?;
    let mut stderr = io::stderr().lock();
    for w in &layout.warnings {
        let _ = writeln!(stderr, "sosie: warning: {}: {}", w.code, w.element);
    }
    Ok(())
}

fn explain_command(p: &Parsed, stdin: &mut dyn Read, stdout: &mut impl Write) -> Result<(), Error> {
    let s = surface(&p.positionals[0], stdin)?;
    let mut themes = serde_json::Map::new();
    let mut warnings = Vec::new();
    let mut clipped = 0;
    for (theme, label) in [(Theme::Light, "light"), (Theme::Dark, "dark")] {
        let opts = options(p, theme)?;
        let layout = lay_out(&s, &opts)?;
        let (w, h) = (layout.list.width, layout.list.height);
        themes.insert(
            label.to_string(),
            json!({
                "width": w,
                "height": h,
                "pixels": [(w * opts.dpr).round(), (h * opts.dpr).round()],
            }),
        );
        warnings = layout.warnings;
        clipped = layout.clipped;
    }
    let kind = s.resolved.kind();
    let report = json!({
        "kind": kind,
        "themes": themes,
        "warnings": warnings.iter().map(|w| json!({ "code": w.code, "element": w.element })).collect::<Vec<_>>(),
        "clippedLines": clipped,
        "resolve": s.resolved.cost(),
    });
    let text = serde_json::to_string_pretty(&report).map_err(|e| failure("stdout", e))?;
    writeln!(stdout, "{text}").map_err(|e| failure("stdout", e))
}

struct SystemClock {
    start: std::time::Instant,
}

impl Clock for SystemClock {
    fn now(&self) -> Instant {
        let ms = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_millis() as i64);
        Instant::from_unix_ms(ms - ms.rem_euclid(1000))
    }

    fn millis(&self) -> u64 {
        self.start.elapsed().as_millis() as u64
    }
}

fn resolve_command(
    p: &Parsed,
    stdin: &mut dyn Read,
    stdout: &mut impl Write,
    fetch: &dyn Fetch,
    clock: &dyn Clock,
) -> Result<(), Error> {
    let (bytes, name) = read_input(
        &p.positionals[0],
        stdin,
        Some(sosie_resolve::MAX_SPEC_BYTES),
    )?;
    let spec = AnySpec::parse(&bytes).map_err(|e| input(&name, e))?;
    let target = &p.positionals[1];
    let targets = if target == "-" {
        None
    } else {
        Some(Targets::check([PathBuf::from(target)])?)
    };
    let resolved = sosie_resolve::resolve_any(&spec, fetch, &NoCache, clock).map_err(|e| {
        if e.is_input() {
            input(&name, e)
        } else {
            failure(&name, e)
        }
    })?;
    let json = resolved.to_json();
    match targets {
        None => stdout
            .write_all(json.as_bytes())
            .map_err(|e| failure("stdout", e))?,
        Some(targets) => {
            let stale = targets.write([json.as_bytes()], |from: &Path, to: &Path| {
                std::fs::rename(from, to)
            })?;
            let mut stderr = io::stderr().lock();
            for backup in stale {
                let _ = writeln!(stderr, "sosie: warning: stale-backup: {backup}");
            }
            writeln!(stdout, "{}", targets.paths()[0].display())
                .map_err(|e| failure("stdout", e))?;
        }
    }
    let mut stderr = io::stderr().lock();
    for w in resolved.cost().map_or(&[][..], |c| c.warnings.as_slice()) {
        let _ = writeln!(stderr, "sosie: warning: {}: {}", w.code, w.element);
    }
    Ok(())
}
