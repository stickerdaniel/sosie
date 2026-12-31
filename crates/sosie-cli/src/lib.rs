#![forbid(unsafe_code)]

mod input;
mod local;
pub mod output;
mod packs;
pub mod table;

use local::LocalImages;
use output::{OutputError, Targets};
use serde_json::json;
use sosie_core::chart::NAME_WIDTH;
use sosie_core::github::{Impact, Instant, Options, Origin, Report, WarningCode};
use sosie_core::{
    chart, encode, rasterize, Chart, ChartError, DisplayList, EncodeError, Fonts, Format,
    LimitError, Limits, Pack, RenderError, Theme, WrappedName, WEBP_MAX_SIDE,
};
use sosie_resolve::draw::{self, DrawError, Finding, Layout};
use sosie_resolve::model;
use sosie_resolve::{
    AnySpec, Clock, Fetch, FetchError, FileDraft, FileTarget, NoCache, Repo, RepoPath, Request,
    ResolveError, Resolved, Response, Spec, Target,
};
use std::cell::OnceCell;
use std::ffi::{OsStr, OsString};
use std::fmt;
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, PoisonError};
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

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Status {
    Done,
    Simplified,
}

impl Status {
    pub fn exit_code(self) -> u8 {
        match self {
            Status::Done => 0,
            Status::Simplified => 3,
        }
    }
}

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
    if command.positionals.is_empty() && !positionals.is_empty() {
        return Err(usage(Some(command), command.name, "takes no arguments"));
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

    fn all<'a>(&'a self, name: &'a str) -> impl Iterator<Item = &'a OsString> {
        let given = self.values.iter().filter(move |(n, _)| *n == name);
        given.map(|(_, value)| value)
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

    fn given(&self, name: &str) -> Result<Option<String>, Error> {
        self.value(name).map(|_| self.text(name)).transpose()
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

impl LazyNet {
    fn net(&self) -> &sosie_resolve_net::Net {
        self.0.get_or_init(sosie_resolve_net::Net::from_env)
    }
}

impl Fetch for LazyNet {
    fn fetch(&self, request: &Request) -> Result<Response, FetchError> {
        self.net().fetch(request)
    }

    fn fetch_all(&self, requests: &[Request]) -> Vec<Result<Response, FetchError>> {
        self.net().fetch_all(requests)
    }

    fn open_avatars(&self) {
        self.net().open_avatars()
    }
}

pub fn run(
    args: impl IntoIterator<Item = OsString>,
    stdout: &mut impl Write,
) -> Result<Status, Error> {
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

pub fn exit(result: Result<Status, Error>) -> std::process::ExitCode {
    match result {
        Ok(status) => std::process::ExitCode::from(status.exit_code()),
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
) -> Result<Status, Error> {
    let out = |stdout: &mut dyn Write, text: &str| {
        writeln!(stdout, "{text}").map_err(|e| failure("stdout", e))
    };
    let done = match parse(args)? {
        Invocation::GlobalHelp => out(stdout, &table::global_usage()),
        Invocation::Help(c) => out(stdout, &table::usage(c)),
        Invocation::Version => out(stdout, &format!("sosie {}", env!("CARGO_PKG_VERSION"))),
        Invocation::Run(p) => match p.command.name {
            "chart" => chart_command(&p, stdin, stdout),
            "render" => return render_command(&p, stdin, stdout),
            "explain" => explain_command(&p, stdin, stdout),
            "resolve" => resolve_command(&p, stdin, stdout, fetch, clock),
            "preview" => return preview_command(&p, stdin, stdout, fetch, clock),
            "update" => Err(input("update", "run the standalone sosie executable")),
            other => unreachable!("command {other} has no handler"),
        },
    };
    done.map(|()| Status::Done)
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

const CHART_DPR: f32 = 2.0;
const THEME_STACK_BYTES: usize = 8 << 20;

fn at_once<T: Send>(draw: impl Fn(Theme) -> T + Sync) -> [T; 2] {
    std::thread::scope(|s| {
        let dark = std::thread::Builder::new()
            .stack_size(THEME_STACK_BYTES)
            .spawn_scoped(s, || draw(Theme::Dark));
        let light = draw(Theme::Light);
        let dark = match dark {
            Ok(dark) => match dark.join() {
                Ok(dark) => dark,
                Err(panic) => std::panic::resume_unwind(panic),
            },
            Err(_) => draw(Theme::Dark),
        };
        [light, dark]
    })
}

type Encoded = Result<Vec<u8>, EncodeError>;

struct Pair {
    paths: [PathBuf; 2],
    format: Format,
    too_tall: Option<u32>,
}

fn device_height(list: &DisplayList, dpr: f32, limits: &Limits) -> Result<u32, LimitError> {
    let (_, height, _) = limits.output(list.width, list.height, dpr)?;
    Ok(height)
}

impl Pair {
    fn new(p: &Parsed, paths: [PathBuf; 2], format: Format, heights: [u32; 2]) -> Pair {
        let tallest = heights.into_iter().max();
        let too_tall = tallest.filter(|&height| {
            format == Format::Webp && p.value("--format").is_none() && height > WEBP_MAX_SIDE
        });
        Pair {
            paths,
            format: too_tall.map_or(format, |_| Format::Png),
            too_tall,
        }
    }

    fn targets(self) -> Result<Targets<2>, OutputError> {
        if self.too_tall.is_none() {
            return Targets::check(self.paths);
        }
        let paths = self
            .paths
            .each_ref()
            .map(|path| path.with_extension(self.format.extension()));
        Targets::instead_of(&self.paths, paths)
    }
}

fn write_images(
    pair: Pair,
    [light, dark]: [Encoded; 2],
    stdout: &mut impl Write,
) -> Result<(), Error> {
    let too_tall = pair.too_tall;
    let targets = pair.targets()?;
    let paths = targets.paths();
    let written = |image: Encoded, path: &Path| {
        image.map_err(|e| match e {
            e @ EncodeError::TooLarge { .. } => {
                failure(shown(path), format!("{e}; PNG has no such limit"))
            }
            e => failure(shown(path), e),
        })
    };
    let bytes = [written(light, &paths[0])?, written(dark, &paths[1])?];
    let stale = targets.write(
        bytes.each_ref().map(Vec::as_slice),
        |from: &Path, to: &Path| std::fs::rename(from, to),
    )?;
    let mut stderr = io::stderr().lock();
    for backup in stale {
        let _ = writeln!(stderr, "sosie: warning: stale-backup: {backup}");
    }
    if let Some(height) = too_tall {
        let _ = writeln!(stderr, "sosie: warning: too-tall-for-webp: the image is {height} px tall and WebP allows at most {WEBP_MAX_SIDE} px, so both images are PNG");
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
    let [light, dark] = at_once(|theme| {
        chart::render(&fonts, &chart, theme, width).map_err(|e| match e {
            ChartError::Width { .. } => input("--width", e),
            e => input(&name, e),
        })
    });
    let (light, dark) = (light?, dark?);
    let limits = Limits::default();
    let height = |list| device_height(list, CHART_DPR, &limits).map_err(|e| input(&name, e));
    let heights = [height(&light.list)?, height(&dark.list)?];
    let paths = output_paths(&p.positionals[1], format);
    let pair = Pair::new(p, paths, format, heights);
    let [light_image, dark_image] = at_once(|theme| -> Result<Encoded, Error> {
        let list = match theme {
            Theme::Light => &light.list,
            Theme::Dark => &dark.list,
        };
        let pixmap = rasterize(&fonts, list, CHART_DPR, &limits).map_err(|e| input(&name, e))?;
        Ok(encode(&pixmap, pair.format))
    });
    write_images(pair, [light_image?, dark_image?], stdout)?;
    let mut stderr = io::stderr().lock();
    for WrappedName { index, lines } in light.wrapped {
        let metric = &chart.metrics()[index].name;
        let _ = writeln!(stderr, "sosie: warning: name-wrapped: metrics[{index}] name wraps onto {lines} lines in the {NAME_WIDTH} px name column: {metric:?}; a shorter name keeps the row on one line");
    }
    Ok(())
}

struct Surface {
    resolved: Resolved,
    fonts: Fonts,
    name: String,
}

fn drawn(e: DrawError, name: &str) -> Error {
    match e {
        DrawError::Limit(l) => limit(&l, name),
        e => input(name, e),
    }
}

fn read_resolved(path: &OsStr, stdin: &mut dyn Read) -> Result<(Resolved, String), Error> {
    let (bytes, name) = read_input(path, stdin, Some(model::MAX_INPUT_BYTES))?;
    let resolved = Resolved::parse(&bytes).map_err(|e| input(&name, e))?;
    Ok((resolved, name))
}

fn surface(
    mut resolved: Resolved,
    name: String,
    opts: &[Options; 2],
) -> Result<(Surface, [Layout; 2]), Error> {
    let media = model::media(resolved.images()).unwrap_or_default();
    if !media.is_empty() {
        resolved.images_mut().clear();
    }
    let opts = &opts.each_ref().map(|opts| Options {
        media: media.clone(),
        ..opts.clone()
    });
    let lay_out =
        |fonts: &Fonts| match at_once(|theme| draw::layout(&resolved, fonts, pick(opts, theme))) {
            [Ok(light), Ok(dark)] => Ok([light, dark]),
            laid => Err(laid.map(Result::err)),
        };
    let [light_opts, _] = opts;
    let load = |packs| packs::fonts_for(packs).map_err(|e| failure("fonts", e));
    let mut fonts = load(Pack::SANS_ITALIC.to_vec())?;
    let mut layouts = lay_out(&fonts);
    let needed = match &layouts {
        Ok(_) => Ok(draw::packs_after(&resolved, &fonts)),
        Err(_) => draw::packs_for(&resolved, light_opts, None),
    }
    .map_err(|e| drawn(e, &name))?;
    if needed.iter().any(|&pack| !fonts.loaded(pack)) {
        drop(layouts);
        fonts = load(needed)?;
        layouts = lay_out(&fonts);
    }
    let layouts =
        layouts.map_err(|errors| refusal(errors, light_opts, &name).expect("one layout failed"))?;
    let surface = Surface {
        resolved,
        fonts,
        name,
    };
    Ok((surface, layouts))
}

fn pick<T>([light, dark]: &[T; 2], theme: Theme) -> &T {
    match theme {
        Theme::Light => light,
        Theme::Dark => dark,
    }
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
        surface: sosie_core::github::Surface::Issue,
        media: Default::default(),
        linked: false,
        now: None,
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

fn tenths_that_fit(e: &LimitError, opts: &Options) -> Option<u32> {
    let height = match e {
        LimitError::Height { px, .. } => *px as f32 / opts.dpr,
        LimitError::Pixels { pixels, .. } => *pixels as f32 / opts.dpr.powi(2) / opts.width,
        _ => return None,
    };
    let fits = |tenths: &u32| {
        let dpr = *tenths as f32 / 10.0;
        opts.limits.output(opts.width, height + 1.0, dpr).is_ok()
    };
    (10..(opts.dpr * 10.0).ceil() as u32).rev().find(fits)
}

fn refusal(errors: [Option<DrawError>; 2], opts: &Options, name: &str) -> Option<Error> {
    let size = |e: &DrawError| match e {
        DrawError::Limit(l) if l.code() == "output-too-large" => Some(*l),
        _ => None,
    };
    let sizes = errors.iter().flatten().filter_map(size);
    let hint = match sizes.map(|l| tenths_that_fit(&l, opts)).min().flatten() {
        Some(tenths) => format!("--dpr {} fits", tenths as f32 / 10.0),
        None => "no --dpr fits".to_string(),
    };
    let first = errors.into_iter().flatten().next()?;
    Some(match size(&first) {
        Some(l) => input(name, format!("{}: {l}; {hint}", l.code())),
        None => drawn(first, name),
    })
}

fn render_command(
    p: &Parsed,
    stdin: &mut dyn Read,
    stdout: &mut impl Write,
) -> Result<Status, Error> {
    let format = p.format()?;
    let opts = [options(p, Theme::Light)?, options(p, Theme::Dark)?];
    let (resolved, name) = read_resolved(&p.positionals[0], stdin)?;
    let paths = output_paths(&p.positionals[1], format);
    draw_pair(p, format, &opts, resolved, name, paths, stdout)
}

fn draw_pair(
    p: &Parsed,
    format: Format,
    opts: &[Options; 2],
    resolved: Resolved,
    name: String,
    paths: [PathBuf; 2],
    stdout: &mut impl Write,
) -> Result<Status, Error> {
    let (s, layouts) = surface(resolved, name, opts)?;
    let [light_opts, _] = opts;
    let height = |l: &Layout| device_height(&l.list, light_opts.dpr, &light_opts.limits);
    let heights = match layouts.each_ref().map(height) {
        [Ok(light), Ok(dark)] => [light, dark],
        heights => {
            let errors = heights.map(|h| h.err().map(DrawError::Limit));
            return Err(refusal(errors, light_opts, &s.name).expect("one image is too large"));
        }
    };
    let pair = Pair::new(p, paths, format, heights);
    let layouts = layouts.map(|layout| Mutex::new(Some(layout)));
    let [light, dark] = at_once(|theme| -> Result<(Encoded, Report), Error> {
        let mut layout = pick(&layouts, theme)
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        let Some(Layout { list, report }) = layout.take() else {
            unreachable!("each theme is drawn once");
        };
        let opts = pick(opts, theme);
        let pixmap = rasterize(&s.fonts, &list, opts.dpr, &opts.limits).map_err(|e| match e {
            RenderError::Limit(l) => limit(&l, &s.name),
            e => input(&s.name, e),
        })?;
        drop(list);
        Ok((encode(&pixmap, pair.format), report))
    });
    let (light, light_report) = light?;
    let (dark, dark_report) = dark?;
    write_images(pair, [light, dark], stdout)?;
    let found = paired_findings(&s.resolved, &light_report, &dark_report);
    let mut stderr = io::stderr().lock();
    for f in &found {
        let _ = writeln!(stderr, "sosie: warning: {}", shown_finding(f));
    }
    let lost = found.iter().any(|f| f.impact() == Impact::Loss);
    Ok(if lost && p.value("--allow-fallback").is_none() {
        Status::Simplified
    } else {
        Status::Done
    })
}

fn paired_findings(resolved: &Resolved, light: &Report, dark: &Report) -> Vec<Finding> {
    let mut found = draw::findings(resolved, [light, dark]);
    for f in &mut found {
        if f.code != WarningCode::GlyphMissing || f.origin != draw::Source::Render {
            continue;
        }
        let present = |report: &Report| {
            report
                .warnings
                .iter()
                .any(|w| w.code == f.code && w.element == f.element)
        };
        let theme = match (present(light), present(dark)) {
            (true, false) => "light",
            (false, true) => "dark",
            _ => continue,
        };
        f.element = format!("{theme}: {}", f.element);
    }
    found
}

fn shown_finding(f: &Finding) -> String {
    format!(
        "{}: {} ({}, {})",
        f.code,
        f.element,
        f.impact(),
        f.origin.as_str()
    )
}

fn explain_command(p: &Parsed, stdin: &mut dyn Read, stdout: &mut impl Write) -> Result<(), Error> {
    let (resolved, name) = read_resolved(&p.positionals[0], stdin)?;
    let light_opts = options(p, Theme::Light).or_else(|err| {
        draw::text(&resolved, &Limits::default()).map_err(|e| drawn(e, &name))?;
        Err(err)
    })?;
    let dpr = light_opts.dpr;
    let opts = [light_opts, options(p, Theme::Dark)?];
    let (s, [light, dark]) = surface(resolved, name, &opts)?;
    let describe = |layout: &Layout| {
        let (w, h) = (layout.list.width, layout.list.height);
        json!({
            "width": w,
            "height": h,
            "pixels": [(w * dpr).round(), (h * dpr).round()],
        })
    };
    let warnings: Vec<_> = paired_findings(&s.resolved, &light.report, &dark.report)
        .iter()
        .map(|f| {
            json!({
                "code": f.code.as_str(),
                "element": f.element,
                "impact": f.impact().as_str(),
                "origin": f.origin.as_str(),
            })
        })
        .collect();
    let report = json!({
        "kind": s.resolved.kind(),
        "themes": { "light": describe(&light), "dark": describe(&dark) },
        "warnings": warnings,
        "clippedLines": dark.report.clipped_lines,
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

enum Source {
    Spec(AnySpec),
    Link(Target),
    File(FileTarget),
    FileDraft(FileDraft, LocalImages),
}

fn read_source(p: &Parsed, stdin: &mut dyn Read) -> Result<(String, Source), Error> {
    let source = &p.positionals[0];
    let link = source.to_str().filter(|s| {
        let s = s.to_ascii_lowercase();
        s.starts_with("https://") || s.starts_with("http://")
    });
    let reference = p.given("--ref")?;
    let file = link.and_then(|link| FileTarget::parse(link, reference.as_deref()));
    if file.is_none() && reference.is_some() {
        return Err(usage(Some(p.command), "--ref", "needs a link to a file"));
    }
    match (link, file) {
        (Some(link), Some(file)) => Ok((
            link.to_string(),
            Source::File(file.map_err(|e| input(link, e))?),
        )),
        (Some(link), None) => Ok((
            link.to_string(),
            Source::Link(Target::parse(link).map_err(|e| input(link, e))?),
        )),
        (None, _) => {
            let (bytes, name) = read_input(source, stdin, Some(sosie_resolve::MAX_SPEC_BYTES))?;
            let spec = AnySpec::parse(&bytes).map_err(|e| input(&name, e))?;
            Ok((name, Source::Spec(spec)))
        }
    }
}

fn resolve_source(
    source: &Source,
    fetch: &dyn Fetch,
    clock: &dyn Clock,
) -> Result<Resolved, ResolveError> {
    match source {
        Source::Spec(spec) => sosie_resolve::resolve_any_with_media(spec, fetch, &NoCache, clock),
        Source::Link(target) => {
            sosie_resolve::resolve_url_with_media(target, fetch, &NoCache, clock)
        }
        Source::File(target) => sosie_resolve::resolve_file(target, fetch, &NoCache, clock),
        Source::FileDraft(draft, images) => {
            let on_disk = |path: &RepoPath| images.read(path);
            sosie_resolve::resolve_file_draft(draft, &on_disk, fetch, &NoCache, clock)
        }
    }
}

fn resolve_error(name: &str, e: ResolveError) -> Error {
    if e.is_input() {
        input(name, e)
    } else {
        failure(name, e)
    }
}

fn resolve_command(
    p: &Parsed,
    stdin: &mut dyn Read,
    stdout: &mut impl Write,
    fetch: &dyn Fetch,
    clock: &dyn Clock,
) -> Result<(), Error> {
    let (name, request) = read_source(p, stdin)?;
    let target = &p.positionals[1];
    let targets = if target == "-" {
        None
    } else {
        Some(Targets::check([PathBuf::from(target)])?)
    };
    let resolved = resolve_source(&request, fetch, clock).map_err(|e| resolve_error(&name, e))?;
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
        let _ = writeln!(
            stderr,
            "sosie: warning: {}: {} ({})",
            w.code,
            w.element,
            w.code.impact()
        );
    }
    Ok(())
}

const FILE_WIDTH: f32 = 838.0;
const ASSOCIATIONS: [&str; 5] = ["OWNER", "MEMBER", "COLLABORATOR", "CONTRIBUTOR", "NONE"];

fn preview_command(
    p: &Parsed,
    stdin: &mut dyn Read,
    stdout: &mut impl Write,
    fetch: &dyn Fetch,
    clock: &dyn Clock,
) -> Result<Status, Error> {
    let format = p.format()?;
    let mut opts = [options(p, Theme::Light)?, options(p, Theme::Dark)?];
    let [first, _] = &opts;
    first
        .limits
        .surface(first.width, first.font_scale)
        .and_then(|()| first.limits.dpr(first.dpr))
        .map_err(|e| limit(&e, p.command.name))?;
    let drafted = p.value("--repo").is_some();
    let in_file = p.value("--file").is_some();
    if !in_file && p.value("--local-image").is_some() {
        return Err(usage(Some(p.command), "--local-image", "needs --file"));
    }
    if in_file && !drafted {
        return Err(usage(Some(p.command), "--file", "needs --repo"));
    }
    if drafted && !in_file && p.value("--ref").is_some() {
        return Err(usage(
            Some(p.command),
            "--ref",
            "needs --file or a link to a file",
        ));
    }
    let (name, source) = if in_file {
        let (name, draft, images) = file_draft(p, stdin)?;
        (name, Source::FileDraft(draft, images))
    } else if drafted {
        let (name, spec) = draft_spec(p, stdin)?;
        (name, Source::Spec(AnySpec::Comment(spec)))
    } else {
        if let Some(flag) = comment_flag(p) {
            return Err(usage(Some(p.command), flag, "needs --repo"));
        }
        read_source(p, stdin)?
    };
    if p.value("--width").is_none() && matches!(source, Source::File(_) | Source::FileDraft(..)) {
        for opts in &mut opts {
            opts.width = FILE_WIDTH;
        }
    }
    let (paths, reserved) = match p.value("--out") {
        Some(prefix) => (absolute(output_paths(prefix, format))?, None),
        None => {
            let dir = reserve_dir()?;
            let prefix = dir.join("draft");
            (
                absolute(output_paths(prefix.as_os_str(), format))?,
                Some(dir),
            )
        }
    };
    let resolved = resolve_source(&source, fetch, clock);
    if let Source::FileDraft(_, images) = source {
        let mut stderr = io::stderr().lock();
        for note in images.notes() {
            let _ = writeln!(stderr, "{note}");
        }
    }
    let drawn = resolved
        .map_err(|e| match e {
            ResolveError::LoginRequired if drafted => input(
                &name,
                format!(
                    "{}: set GH_TOKEN or --login to name the comment's author",
                    e.code()
                ),
            ),
            e => resolve_error(&name, e),
        })
        .and_then(|resolved| draw_pair(p, format, &opts, resolved, name, paths, stdout));
    if let (Err(_), Some(dir)) = (&drawn, reserved) {
        let _ = std::fs::remove_dir(dir);
    }
    drawn
}

fn comment_flag(p: &Parsed) -> Option<&'static str> {
    ["--issue", "--login", "--author-association"]
        .into_iter()
        .find(|flag| p.value(flag).is_some())
}

fn draft_text(p: &Parsed, stdin: &mut dyn Read) -> Result<(String, String), Error> {
    let (bytes, name) = read_input(
        &p.positionals[0],
        stdin,
        Some(sosie_resolve::MAX_SPEC_BYTES),
    )?;
    let text = String::from_utf8(bytes)
        .map_err(|_| input(&name, "invalid-input: the Markdown body is not UTF-8"))?;
    Ok((text, name))
}

fn file_draft(p: &Parsed, stdin: &mut dyn Read) -> Result<(String, FileDraft, LocalImages), Error> {
    let wrong = |name: &str, reason: &str| Err(usage(Some(p.command), name, reason));
    if let Some(flag) = comment_flag(p) {
        return wrong(flag, "draws a comment, and --file draws a file");
    }
    let Some(path) = RepoPath::parse(&p.text("--file")?) else {
        return wrong(
            "--file",
            "needs a path in the repository without .., backslash and control character",
        );
    };
    let reference = p.given("--ref")?;
    if reference.as_deref() == Some("") {
        return wrong("--ref", "needs a branch, a tag or a commit");
    }
    let repo = p.text("--repo")?;
    let (text, name) = draft_text(p, stdin)?;
    let repo = Repo::parse(&repo).map_err(|e| input(&name, e))?;
    let draft = FileDraft {
        repo,
        path,
        reference,
        text,
    };
    let input_path = &p.positionals[0];
    let beside = (input_path != "-" && draft.reference.is_none()).then(|| Path::new(input_path));
    let named: Vec<&Path> = p.all("--local-image").map(Path::new).collect();
    let images = LocalImages::new(beside, &draft.repo, &named)
        .map_err(|(path, reason)| input(path, reason))?;
    Ok((name, draft, images))
}

fn draft_spec(p: &Parsed, stdin: &mut dyn Read) -> Result<(String, Spec), Error> {
    let repo = p.given("--repo")?;
    let login = p.given("--login")?;
    let association = p.given("--author-association")?;
    if association
        .as_deref()
        .is_some_and(|a| !ASSOCIATIONS.contains(&a))
    {
        return Err(usage(
            Some(p.command),
            "--author-association",
            "needs OWNER, MEMBER, COLLABORATOR, CONTRIBUTOR or NONE",
        ));
    }
    let issue = p
        .given("--issue")?
        .map(|n| n.parse::<u64>())
        .transpose()
        .map_err(|_| usage(Some(p.command), "--issue", "needs a whole number"))?;
    let (body, name) = draft_text(p, stdin)?;
    let object = |fields: Vec<(&str, Option<serde_json::Value>)>| {
        serde_json::Value::Object(
            fields
                .into_iter()
                .filter_map(|(key, value)| Some((key.to_string(), value?)))
                .collect(),
        )
    };
    let preview = (login.is_some() || association.is_some()).then(|| {
        object(vec![
            ("login", login.map(Into::into)),
            ("author_association", association.map(Into::into)),
        ])
    });
    let spec = object(vec![
        ("repo", repo.map(Into::into)),
        ("issue", issue.map(Into::into)),
        ("body", Some(body.into())),
        ("preview", preview),
    ]);
    let spec = Spec::parse(spec.to_string().as_bytes()).map_err(|e| input(&name, e))?;
    Ok((name, spec))
}

fn absolute(paths: [PathBuf; 2]) -> Result<[PathBuf; 2], Error> {
    let [light, dark] =
        paths.map(|path| std::path::absolute(&path).map_err(|e| failure(shown(&path), e)));
    Ok([light?, dark?])
}

fn reserve_dir() -> Result<PathBuf, Error> {
    let temp = std::env::temp_dir();
    let mut n = 1u64;
    loop {
        let dir = temp.join(format!("sosie-preview-{n}"));
        match private_dir(&dir) {
            Ok(()) => return Ok(dir),
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => n += 1,
            Err(e) => return Err(failure(shown(&dir), e)),
        }
    }
}

#[cfg(unix)]
fn private_dir(dir: &Path) -> io::Result<()> {
    use std::os::unix::fs::DirBuilderExt;
    std::fs::DirBuilder::new().mode(0o700).create(dir)
}

#[cfg(not(unix))]
fn private_dir(dir: &Path) -> io::Result<()> {
    std::fs::create_dir(dir)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Condvar;
    use std::time::Duration;

    #[test]
    fn each_theme_is_drawn_while_the_other_one_is() {
        let (drawing, joined) = (Mutex::new(0), Condvar::new());
        let met = at_once(|_| {
            let mut drawing = drawing.lock().unwrap();
            *drawing += 1;
            joined.notify_all();
            let (drawing, _) = joined
                .wait_timeout_while(drawing, Duration::from_secs(10), |n| *n < 2)
                .unwrap();
            *drawing == 2
        });
        assert_eq!(met, [true, true]);
    }
}
