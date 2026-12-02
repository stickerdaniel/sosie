#![forbid(unsafe_code)]

pub mod model;

use model::{object, strict, Author, CommentSurface, Cost, Html, MarkdownSurface, Note, Origin};
pub use model::{ModelError, PageKind, Resolved};
use serde::Deserialize;
use serde_json::Value;
use sosie_core::github::comment::badges;
use sosie_core::github::Instant;
use sosie_core::{LimitError, Limits};
use std::cell::Cell;
use std::fmt;

pub const API: &str = "https://api.github.com";
pub const MAX_SPEC_BYTES: usize = 1 << 20;
const AVATAR_SIZE: u32 = 48;
const SPAN_FREE: [&str; 2] = ["suggestion", "txt"];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Method {
    Get,
    Post,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Request {
    pub method: Method,
    pub url: String,
    pub body: Option<Vec<u8>>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Response {
    pub status: u16,
    pub body: Vec<u8>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FetchError {
    pub code: &'static str,
    pub reason: String,
}

impl fmt::Display for FetchError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}: {}", self.code, self.reason)
    }
}

pub trait Fetch {
    fn fetch(&self, request: &Request) -> Result<Response, FetchError>;
}

pub trait Cache {
    fn get(&self, key: &str) -> Option<Vec<u8>>;
    fn put(&self, key: &str, value: &[u8]);
}

pub struct NoCache;

impl Cache for NoCache {
    fn get(&self, _: &str) -> Option<Vec<u8>> {
        None
    }

    fn put(&self, _: &str, _: &[u8]) {}
}

pub trait Clock {
    fn now(&self) -> Instant;
    fn millis(&self) -> u64;
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Preview {
    pub login: Option<String>,
    pub author_association: Option<String>,
    pub created_at: Option<String>,
    pub now: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Spec {
    pub repo: String,
    pub issue: Option<u64>,
    pub body: String,
    #[serde(default)]
    pub preview: Preview,
}

impl Spec {
    pub fn parse(bytes: &[u8]) -> Result<Spec, ModelError> {
        let spec: Spec = strict(object(bytes, MAX_SPEC_BYTES)?)?;
        let valid = |part: &str| {
            !part.is_empty()
                && part
                    .chars()
                    .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'))
                && part != "."
                && part != ".."
        };
        match spec.repo.split_once('/') {
            Some((owner, name)) if valid(owner) && valid(name) => {}
            _ => {
                return Err(ModelError::Invalid(format!(
                    "repo {:?} is not of the form owner/name",
                    spec.repo
                )))
            }
        }
        if spec.issue == Some(0) {
            return Err(ModelError::Invalid("issue must be 1 or more".to_string()));
        }
        for (field, value) in [
            ("preview.created_at", &spec.preview.created_at),
            ("preview.now", &spec.preview.now),
        ] {
            if let Some(v) = value {
                Instant::parse(v).map_err(|e| ModelError::Invalid(format!("{field}: {e}")))?;
            }
        }
        if let Some(login) = &spec.preview.login {
            let account = login.strip_suffix("[bot]").unwrap_or(login);
            if !valid(account) {
                return Err(ModelError::Invalid(format!(
                    "preview.login {login:?} is not a GitHub login"
                )));
            }
        }
        Ok(spec)
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum ResolveError {
    Spec(ModelError),
    LoginRequired,
    Status { status: u16, url: String },
    Fetch(FetchError),
    Answer { url: String, reason: String },
    Limit(LimitError),
    TooLarge { bytes: usize, max: usize },
}

impl ResolveError {
    pub fn code(&self) -> &'static str {
        match self {
            ResolveError::Spec(e) => e.code(),
            ResolveError::LoginRequired => "login-required",
            ResolveError::Status { .. } => "github-status",
            ResolveError::Fetch(e) => e.code,
            ResolveError::Answer { .. } => "github-answer",
            ResolveError::Limit(e) => e.code(),
            ResolveError::TooLarge { .. } => "resolved-too-large",
        }
    }

    pub fn is_input(&self) -> bool {
        matches!(
            self,
            ResolveError::Spec(_)
                | ResolveError::LoginRequired
                | ResolveError::Limit(_)
                | ResolveError::TooLarge { .. }
        )
    }
}

impl fmt::Display for ResolveError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let code = self.code();
        match self {
            ResolveError::Spec(e) => e.fmt(f),
            ResolveError::LoginRequired => write!(
                f,
                "{code}: set GH_TOKEN or preview.login to name the comment's author"
            ),
            ResolveError::Status { status, url } => {
                write!(f, "{code}: GitHub answered HTTP {status} for {url}")
            }
            ResolveError::Fetch(e) => e.fmt(f),
            ResolveError::Answer { url, reason } => write!(f, "{code}: {url}: {reason}"),
            ResolveError::Limit(e) => write!(f, "{code}: {e}"),
            ResolveError::TooLarge { bytes, max } => write!(
                f,
                "{code}: the resolved JSON of {bytes} bytes exceeds the {max} bytes that render and explain read"
            ),
        }
    }
}

impl std::error::Error for ResolveError {}

struct Session<'a> {
    fetch: &'a dyn Fetch,
    cache: &'a dyn Cache,
    calls: Cell<u32>,
}

impl Session<'_> {
    fn send(&self, request: Request) -> Result<Vec<u8>, ResolveError> {
        self.calls.set(self.calls.get() + 1);
        let response = self.fetch.fetch(&request).map_err(ResolveError::Fetch)?;
        if !(200..300).contains(&response.status) {
            return Err(ResolveError::Status {
                status: response.status,
                url: request.url,
            });
        }
        Ok(response.body)
    }

    fn get(&self, url: String) -> Result<Vec<u8>, ResolveError> {
        self.send(Request {
            method: Method::Get,
            url,
            body: None,
        })
    }

    fn json(&self, url: String) -> Result<Value, ResolveError> {
        let body = self.get(url.clone())?;
        serde_json::from_slice(&body).map_err(|e| ResolveError::Answer {
            url,
            reason: e.to_string(),
        })
    }

    fn cached(
        &self,
        key: &str,
        load: impl FnOnce() -> Result<Vec<u8>, ResolveError>,
    ) -> Result<Vec<u8>, ResolveError> {
        if let Some(hit) = self.cache.get(key) {
            return Ok(hit);
        }
        let value = load()?;
        self.cache.put(key, &value);
        Ok(value)
    }

    fn markdown(&self, repo: &str, text: &str) -> Result<String, ResolveError> {
        let url = format!("{API}/markdown");
        let body = serde_json::json!({ "text": text, "mode": "gfm", "context": repo });
        let bytes = self.send(Request {
            method: Method::Post,
            url: url.clone(),
            body: Some(body.to_string().into_bytes()),
        })?;
        let html = String::from_utf8(bytes).map_err(|e| ResolveError::Answer {
            url,
            reason: e.to_string(),
        })?;
        Limits::default().html(&html).map_err(ResolveError::Limit)?;
        Ok(html)
    }
}

fn container_content(line: &str) -> &str {
    let mut rest = line;
    loop {
        let t = rest.trim_start_matches(' ');
        if let Some(r) = t.strip_prefix('>') {
            rest = r;
            continue;
        }
        let digits = t.len() - t.trim_start_matches(|c: char| c.is_ascii_digit()).len();
        let marker = ["- ", "* ", "+ "]
            .iter()
            .find_map(|m| t.strip_prefix(m))
            .or_else(|| {
                (1..=9)
                    .contains(&digits)
                    .then(|| {
                        t[digits..]
                            .strip_prefix(". ")
                            .or(t[digits..].strip_prefix(") "))
                    })
                    .flatten()
            });
        match marker {
            Some(r) => rest = r,
            None => return t,
        }
    }
}

pub fn fenced_info_strings(markdown: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut open: Option<(char, usize)> = None;
    for line in markdown.lines() {
        let rest = container_content(line);
        let fence = rest.chars().next().filter(|c| matches!(c, '`' | '~'));
        let run = fence.map_or(0, |c| rest.chars().take_while(|&x| x == c).count());
        match (open, fence) {
            (Some((c, n)), Some(f)) if f == c && run >= n && rest[run..].trim().is_empty() => {
                open = None;
            }
            (None, Some(f)) if run >= 3 => {
                let info = rest[run..].trim();
                if f == '`' && info.contains('`') {
                    continue;
                }
                open = Some((f, run));
                if let Some(word) = info.split_whitespace().next() {
                    out.push(word.to_ascii_lowercase());
                }
            }
            _ => {}
        }
    }
    out
}

fn wants_highlight(markdown: &str) -> bool {
    fenced_info_strings(markdown)
        .iter()
        .any(|info| !SPAN_FREE.contains(&info.as_str()))
}

fn highlighted(html: &str) -> bool {
    html.contains("<span class=\"pl-")
}

fn body_html(
    session: &Session<'_>,
    repo: &str,
    text: &str,
    warnings: &mut Vec<Note>,
) -> Result<String, ResolveError> {
    let first = session.markdown(repo, text)?;
    if !wants_highlight(text) || highlighted(&first) {
        return Ok(first);
    }
    let second = session.markdown(repo, text)?;
    if !highlighted(&second) {
        warnings.push(Note {
            code: "highlight-unavailable".to_string(),
            element: "pre".to_string(),
        });
    }
    Ok(second)
}

fn field<'v>(v: &'v Value, path: &[&str]) -> Option<&'v Value> {
    path.iter().try_fold(v, |v, k| v.get(k))
}

fn string(v: &Value, path: &[&str], url: &str) -> Result<String, ResolveError> {
    field(v, path)
        .and_then(Value::as_str)
        .map(str::to_string)
        .ok_or_else(|| ResolveError::Answer {
            url: url.to_string(),
            reason: format!("no string at {}", path.join(".")),
        })
}

pub fn resolve(
    spec: &Spec,
    fetch: &dyn Fetch,
    cache: &dyn Cache,
    clock: &dyn Clock,
) -> Result<Resolved, ResolveError> {
    let resolved = surface(spec, fetch, cache, clock)?;
    let bytes = resolved.to_json().len();
    if bytes > model::MAX_INPUT_BYTES {
        return Err(ResolveError::TooLarge {
            bytes,
            max: model::MAX_INPUT_BYTES,
        });
    }
    Ok(resolved)
}

fn surface(
    spec: &Spec,
    fetch: &dyn Fetch,
    cache: &dyn Cache,
    clock: &dyn Clock,
) -> Result<Resolved, ResolveError> {
    let start = clock.millis();
    let session = Session {
        fetch,
        cache,
        calls: Cell::new(0),
    };
    let mut warnings = Vec::new();
    let Some(number) = spec.issue else {
        session.get(format!("{API}/repos/{}", spec.repo))?;
        let html = body_html(&session, &spec.repo, &spec.body, &mut warnings)?;
        return Ok(Resolved::Markdown(MarkdownSurface {
            body: Html {
                html,
                origin: Origin::MarkdownEndpoint,
            },
            resolve: Some(cost(&session, clock, start, &spec.repo, warnings)),
        }));
    };
    let issue_url = format!("{API}/repos/{}/issues/{number}", spec.repo);
    let issue = session.json(issue_url.clone())?;
    let page = if issue.get("pull_request").is_some_and(|p| !p.is_null()) {
        PageKind::Pull
    } else {
        PageKind::Issue
    };
    let issue_author = string(&issue, &["user", "login"], &issue_url)?;
    let (user, url) = match &spec.preview.login {
        Some(login) => {
            let segment = login.replace('[', "%5B").replace(']', "%5D");
            let url = format!("{API}/users/{segment}");
            (session.json(url.clone())?, url)
        }
        None => {
            let url = format!("{API}/user");
            match session.json(url.clone()) {
                Err(ResolveError::Status { status: 401, .. }) => {
                    return Err(ResolveError::LoginRequired)
                }
                other => (other?, url),
            }
        }
    };
    let login = string(&user, &["login"], &url)?;
    let avatar_url = string(&user, &["avatar_url"], &url)?;
    let bot = field(&user, &["type"]).and_then(Value::as_str) == Some("Bot");
    let is_author = login.eq_ignore_ascii_case(&issue_author);
    let association = spec.preview.author_association.clone();
    if association.is_none() {
        warnings.push(Note {
            code: "author-association-unknown".to_string(),
            element: "badge".to_string(),
        });
    }
    let avatar = match page {
        PageKind::Issue => {
            let sep = if avatar_url.contains('?') { '&' } else { '?' };
            let url = format!("{avatar_url}{sep}size={AVATAR_SIZE}");
            let bytes = session.cached(&format!("avatar:{url}"), || session.get(url.clone()))?;
            Limits::default()
                .image_bytes(bytes.len())
                .map_err(ResolveError::Limit)?;
            Some(Author::encode_avatar(&bytes))
        }
        PageKind::Pull => None,
    };
    let html = body_html(&session, &spec.repo, &spec.body, &mut warnings)?;
    let now = match &spec.preview.now {
        Some(t) => t.clone(),
        None => clock.now().to_string(),
    };
    let created_at = spec
        .preview
        .created_at
        .clone()
        .unwrap_or_else(|| now.clone());
    Ok(Resolved::Comment(CommentSurface {
        page,
        author: Author {
            login,
            avatar,
            badges: badges(association.as_deref().unwrap_or("NONE"), bot, is_author),
        },
        created_at,
        now,
        body: Html {
            html,
            origin: Origin::MarkdownEndpoint,
        },
        resolve: Some(cost(&session, clock, start, &spec.repo, warnings)),
    }))
}

fn cost(
    session: &Session<'_>,
    clock: &dyn Clock,
    start: u64,
    repo: &str,
    mut warnings: Vec<Note>,
) -> Cost {
    warnings.sort();
    warnings.dedup();
    Cost {
        calls: session.calls.get(),
        ms: clock.millis().saturating_sub(start),
        context: repo.to_string(),
        origin: Origin::MarkdownEndpoint,
        warnings,
    }
}
