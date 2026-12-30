#![forbid(unsafe_code)]

pub mod draw;
mod earlier;
mod file;
mod file_draft;
pub mod media;
pub mod model;
mod path;
pub mod review;
mod titles;
pub mod url;

pub use file::{resolve_file, FileTarget};
pub use file_draft::{resolve_file_draft, FileDraft, MAX_FILE_BYTES};
pub use media::{redacted, with_media, MEDIA_HOSTS};
use model::{object, strict, Author, CommentSurface, Cost, Html, MarkdownSurface, Note, Origin};
pub use model::{BodyPage, ModelError, PageKind, Resolved};
pub use path::RepoPath;
pub use review::{LineComment, ReviewCommentSpec, ReviewSpec, SubjectType};
use serde::Deserialize;
use serde_json::Value;
use sosie_core::github::comment::badges;
use sosie_core::github::Instant;
use sosie_core::github::WarningCode;
use sosie_core::{LimitError, Limits};
use std::cell::{Cell, RefCell};
use std::fmt;
use titles::titled;
pub use url::{resolve_url, resolve_url_with_media, Item, Repo, Target};

pub const API: &str = "https://api.github.com";
pub const AVATARS: &str = "https://avatars.githubusercontent.com/";
pub const LINK_HOSTS: [&str; 2] = ["https://api.github.com/", AVATARS];
pub const MAX_SPEC_BYTES: usize = 1 << 20;
const AVATAR_SIZE: u32 = 48;
const NEVER_COLOURED: [&str; 12] = [
    "log",
    "math",
    "mermaid",
    "none",
    "output",
    "plain",
    "plaintext",
    "release-note",
    "release-notes",
    "suggestion",
    "terminal",
    "text",
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Method {
    Get,
    Post,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Accept {
    Json,
    Html,
    Raw,
    Any,
}

impl Accept {
    pub fn media_type(self) -> &'static str {
        match self {
            Accept::Json => "application/vnd.github+json",
            Accept::Html => "application/vnd.github.html+json",
            Accept::Raw => "application/vnd.github.raw+json",
            Accept::Any => "*/*",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Request {
    pub method: Method,
    pub url: String,
    pub body: Option<Vec<u8>>,
    pub accept: Accept,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Rate {
    pub remaining: Option<u64>,
    pub reset: Option<u64>,
    pub retry_after: Option<u64>,
}

impl Rate {
    pub fn header(value: &str) -> Option<u64> {
        let value = value.trim();
        value
            .bytes()
            .all(|b| b.is_ascii_digit())
            .then(|| value.parse().ok())
            .flatten()
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Response {
    pub status: u16,
    pub body: Vec<u8>,
    pub rate: Rate,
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

    fn fetch_all(&self, requests: &[Request]) -> Vec<Result<Response, FetchError>> {
        requests.iter().map(|r| self.fetch(r)).collect()
    }

    fn open_avatars(&self) {}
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

pub(crate) fn valid_part(part: &str) -> bool {
    !part.is_empty()
        && part
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'))
        && part != "."
        && part != ".."
}

pub(crate) fn check_repo(repo: &str) -> Result<(), ModelError> {
    match repo.split_once('/') {
        Some((owner, name)) if valid_part(owner) && valid_part(name) => Ok(()),
        _ => Err(ModelError::Invalid(format!(
            "repo {repo:?} is not of the form owner/name"
        ))),
    }
}

pub(crate) fn check_preview(preview: &Preview) -> Result<(), ModelError> {
    for (field, value) in [
        ("preview.created_at", &preview.created_at),
        ("preview.now", &preview.now),
    ] {
        if let Some(v) = value {
            Instant::parse(v).map_err(|e| ModelError::Invalid(format!("{field}: {e}")))?;
        }
    }
    if let Some(login) = &preview.login {
        let account = login.strip_suffix("[bot]").unwrap_or(login);
        if !valid_part(account) {
            return Err(ModelError::Invalid(format!(
                "preview.login {login:?} is not a GitHub login"
            )));
        }
    }
    Ok(())
}

impl Spec {
    pub fn parse(bytes: &[u8]) -> Result<Spec, ModelError> {
        Spec::from_map(object(bytes, MAX_SPEC_BYTES)?)
    }

    fn from_map(map: serde_json::Map<String, Value>) -> Result<Spec, ModelError> {
        let spec: Spec = strict(map)?;
        check_repo(&spec.repo)?;
        if spec.issue == Some(0) {
            return Err(ModelError::Invalid("issue must be 1 or more".to_string()));
        }
        check_preview(&spec.preview)?;
        Ok(spec)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AnySpec {
    Comment(Spec),
    Review(ReviewSpec),
    ReviewComment(ReviewCommentSpec),
}

impl AnySpec {
    pub fn parse(bytes: &[u8]) -> Result<AnySpec, ResolveError> {
        match review::shape(bytes)? {
            review::Shape::Comment => Spec::parse(bytes)
                .map(AnySpec::Comment)
                .map_err(ResolveError::Spec),
            review::Shape::ReviewComment(map) => {
                review::parse_review_comment(map).map(AnySpec::ReviewComment)
            }
            review::Shape::Review(map) => review::parse_review(map).map(AnySpec::Review),
        }
    }

    pub fn repo(&self) -> &str {
        match self {
            AnySpec::Comment(s) => &s.repo,
            AnySpec::Review(s) => &s.repo,
            AnySpec::ReviewComment(s) => &s.repo,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Answer {
    RateLimited { remaining: u64, wait_seconds: u64 },
    RateLimitedSecondary { wait_seconds: u64 },
    Forbidden,
    FileTooLarge,
    NotFoundOrPrivate,
}

impl Answer {
    pub fn code(self) -> &'static str {
        match self {
            Answer::RateLimited { .. } => "rate-limited",
            Answer::RateLimitedSecondary { .. } => "rate-limited-secondary",
            Answer::Forbidden => "forbidden",
            Answer::FileTooLarge => "file-too-large",
            Answer::NotFoundOrPrivate => "not-found-or-private",
        }
    }

    pub fn wait_seconds(self) -> Option<u64> {
        match self {
            Answer::RateLimited { wait_seconds, .. }
            | Answer::RateLimitedSecondary { wait_seconds } => Some(wait_seconds),
            Answer::Forbidden | Answer::FileTooLarge | Answer::NotFoundOrPrivate => None,
        }
    }

    fn classify(response: &Response, now: Instant) -> Option<Answer> {
        let rate = response.rate;
        if matches!(response.status, 403 | 429) {
            if let Some(wait_seconds) = rate.retry_after {
                return Some(Answer::RateLimitedSecondary { wait_seconds });
            }
            if secondary(&response.body) {
                let wait_seconds = match (rate.remaining, rate.reset) {
                    (Some(0), Some(_)) => until(rate.reset, now),
                    _ => SECONDARY_WAIT,
                };
                return Some(Answer::RateLimitedSecondary { wait_seconds });
            }
            if rate.remaining == Some(0) {
                return Some(Answer::RateLimited {
                    remaining: 0,
                    wait_seconds: until(rate.reset, now),
                });
            }
        }
        match response.status {
            429 => Some(Answer::RateLimitedSecondary {
                wait_seconds: SECONDARY_WAIT,
            }),
            403 if too_large(&response.body) => Some(Answer::FileTooLarge),
            403 => Some(Answer::Forbidden),
            404 => Some(Answer::NotFoundOrPrivate),
            _ => None,
        }
    }
}

const SECONDARY_WAIT: u64 = 60;
const PRIMARY_WAIT: u64 = 3600;

pub(crate) fn until(reset: Option<u64>, now: Instant) -> u64 {
    let now = u64::try_from(now.unix_ms() / 1000).unwrap_or(0);
    reset.map_or(PRIMARY_WAIT, |reset| reset.saturating_sub(now))
}

fn secondary(body: &[u8]) -> bool {
    serde_json::from_slice::<Value>(body)
        .ok()
        .and_then(|v| v.get("message")?.as_str().map(str::to_ascii_lowercase))
        .is_some_and(|m| m.contains("secondary rate limit"))
}

fn too_large(body: &[u8]) -> bool {
    serde_json::from_slice::<Value>(body).is_ok_and(|v| v["errors"][0]["code"] == "too_large")
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LinkRefusal {
    UrlUnsupported,
    ReplyUnsupported,
    LinkMismatch,
    RequestBudgetExceeded,
    ReviewOutdated,
}

impl LinkRefusal {
    pub fn code(self) -> &'static str {
        match self {
            LinkRefusal::UrlUnsupported => "url-unsupported",
            LinkRefusal::ReplyUnsupported => "reply-unsupported",
            LinkRefusal::LinkMismatch => "link-mismatch",
            LinkRefusal::RequestBudgetExceeded => "request-budget-exceeded",
            LinkRefusal::ReviewOutdated => "review-outdated",
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum ResolveError {
    Spec(ModelError),
    LoginRequired,
    Status {
        status: u16,
        url: String,
    },
    Answered {
        answer: Answer,
        url: String,
    },
    NoFile(FileTarget),
    Link {
        refusal: LinkRefusal,
        reason: String,
    },
    Fetch(FetchError),
    Answer {
        url: String,
        reason: String,
    },
    Limit(LimitError),
    TooLarge {
        bytes: usize,
        max: usize,
    },
    Refused {
        code: &'static str,
        reason: String,
    },
}

impl ResolveError {
    pub fn code(&self) -> &'static str {
        match self {
            ResolveError::Spec(e) => e.code(),
            ResolveError::LoginRequired => "login-required",
            ResolveError::Status { .. } => "github-status",
            ResolveError::Answered { answer, .. } => answer.code(),
            ResolveError::NoFile(_) => Answer::NotFoundOrPrivate.code(),
            ResolveError::Link { refusal, .. } => refusal.code(),
            ResolveError::Fetch(e) => e.code,
            ResolveError::Answer { .. } => "github-answer",
            ResolveError::Limit(e) => e.code(),
            ResolveError::TooLarge { .. } => "resolved-too-large",
            ResolveError::Refused { code, .. } => code,
        }
    }

    pub fn is_input(&self) -> bool {
        matches!(
            self,
            ResolveError::Spec(_)
                | ResolveError::LoginRequired
                | ResolveError::Limit(_)
                | ResolveError::TooLarge { .. }
                | ResolveError::Refused { .. }
                | ResolveError::Link { .. }
                | ResolveError::Answered {
                    answer: Answer::FileTooLarge,
                    ..
                }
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
            ResolveError::Answered { answer, url } => match answer {
                Answer::RateLimited {
                    remaining,
                    wait_seconds,
                } => write!(
                    f,
                    "{code}: GitHub allows {remaining} more API calls from this address before its limit resets in {wait_seconds} s, too few for {url}; GH_TOKEN raises the limit"
                ),
                Answer::RateLimitedSecondary { wait_seconds } => write!(
                    f,
                    "{code}: GitHub's secondary rate limit refused {url}; retry in {wait_seconds} s"
                ),
                Answer::Forbidden => write!(f, "{code}: GitHub answered HTTP 403 for {url}"),
                Answer::FileTooLarge => write!(
                    f,
                    "{code}: {url} is larger than 1 MB, and GitHub's API gives no HTML for such a file"
                ),
                Answer::NotFoundOrPrivate => write!(
                    f,
                    "{code}: GitHub answered HTTP 404 for {url}: private, deleted or missing"
                ),
            },
            ResolveError::NoFile(FileTarget {
                repo,
                reference,
                path,
                guessed,
            }) => {
                write!(f, "{code}: {repo} has no {path} at the ref {reference}")?;
                match guessed {
                    true => write!(f, "; --ref names a branch or tag with a slash"),
                    false => Ok(()),
                }
            }
            ResolveError::Link { reason, .. } => write!(f, "{code}: {reason}"),
            ResolveError::Fetch(e) => e.fmt(f),
            ResolveError::Answer { url, reason } => write!(f, "{code}: {url}: {reason}"),
            ResolveError::Limit(e) => write!(f, "{code}: {e}"),
            ResolveError::Refused { reason, .. } => write!(f, "{code}: {reason}"),
            ResolveError::TooLarge { bytes, max } => write!(
                f,
                "{code}: the resolved JSON of {bytes} bytes exceeds the {max} bytes that render and explain read"
            ),
        }
    }
}

impl std::error::Error for ResolveError {}

type Answered = (Request, Result<Response, FetchError>);

pub(crate) struct Session<'a> {
    fetch: &'a dyn Fetch,
    ahead: RefCell<Vec<Answered>>,
    cache: &'a dyn Cache,
    calls: Cell<u32>,
    extra: Cell<u32>,
    clock: &'a dyn Clock,
    cap: Option<u32>,
}

impl<'a> Session<'a> {
    pub(crate) fn new(
        fetch: &'a dyn Fetch,
        cache: &'a dyn Cache,
        clock: &'a dyn Clock,
        cap: Option<u32>,
    ) -> Self {
        Session {
            fetch,
            ahead: RefCell::default(),
            cache,
            calls: Cell::new(0),
            extra: Cell::new(0),
            clock,
            cap,
        }
    }

    fn cap(&self) -> Option<u32> {
        self.cap.map(|cap| cap + self.extra.get())
    }

    pub(crate) fn grant(&self, calls: u32) {
        self.extra.set(self.extra.get() + calls);
    }

    pub(crate) fn ahead(&self, round: impl IntoIterator<Item = Request>) {
        if self.cap().is_none() {
            let round: Vec<Request> = round.into_iter().collect();
            let answers = self.fetch.fetch_all(&round);
            self.ahead
                .borrow_mut()
                .extend(round.into_iter().zip(answers));
        }
    }

    fn answer(&self, request: &Request) -> Result<Response, FetchError> {
        let mut ahead = self.ahead.borrow_mut();
        match ahead.iter().position(|(sent, _)| sent == request) {
            Some(i) => ahead.remove(i).1,
            None => self.fetch.fetch(request),
        }
    }

    pub(crate) fn uncached(&self, key: &str, request: Request) -> Option<Request> {
        self.cache.get(key).is_none().then_some(request)
    }

    pub(crate) fn send(&self, request: Request) -> Result<Response, ResolveError> {
        let calls = self.calls.get() + 1;
        if let Some(cap) = self.cap() {
            if !LINK_HOSTS.iter().any(|host| request.url.starts_with(host)) {
                return Err(ResolveError::Fetch(FetchError {
                    code: "fetch-refused",
                    reason: format!(
                        "{} is on neither {} nor {}",
                        request.url, LINK_HOSTS[0], LINK_HOSTS[1]
                    ),
                }));
            }
            if calls > cap {
                return Err(ResolveError::Link {
                    refusal: LinkRefusal::RequestBudgetExceeded,
                    reason: format!(
                        "{} would be request {calls}, past the {cap} requests this link may make",
                        request.url
                    ),
                });
            }
        }
        self.calls.set(calls);
        let response = self.answer(&request).map_err(|e| {
            if e.code == "fetch-refused" {
                self.calls.set(calls - 1);
            }
            ResolveError::Fetch(e)
        })?;
        if (200..300).contains(&response.status) {
            return Ok(response);
        }
        Err(match Answer::classify(&response, self.clock.now()) {
            Some(answer) => ResolveError::Answered {
                answer,
                url: request.url,
            },
            None => ResolveError::Status {
                status: response.status,
                url: request.url,
            },
        })
    }

    pub(crate) fn fits(&self, calls: u32) -> bool {
        self.cap().is_none_or(|cap| self.calls.get() + calls <= cap)
    }

    pub(crate) fn leaves(&self, url: &str, later: u32) -> Result<(), ResolveError> {
        match self.cap() {
            Some(cap) if !self.fits(1 + later) => Err(ResolveError::Link {
                refusal: LinkRefusal::RequestBudgetExceeded,
                reason: format!(
                    "{url} would be request {}, and the link needs {later} more of the {cap} requests it may make",
                    self.calls.get() + 1
                ),
            }),
            _ => Ok(()),
        }
    }

    pub(crate) fn fetch(&self, url: String, accept: Accept) -> Result<Response, ResolveError> {
        self.send(get_request(url, accept))
    }

    pub(crate) fn get(&self, url: String) -> Result<Vec<u8>, ResolveError> {
        self.fetch(url, Accept::Json).map(|r| r.body)
    }

    pub(crate) fn json(&self, url: String) -> Result<Value, ResolveError> {
        let body = self.get(url.clone())?;
        parse_json(&body, url)
    }

    pub(crate) fn cached(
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

    pub(crate) fn post(&self, url: String, body: &Value) -> Result<Response, ResolveError> {
        self.send(post_request(url, body))
    }

    pub(crate) fn markdown(
        &self,
        repo: &str,
        text: &str,
        limits: Limits,
    ) -> Result<String, ResolveError> {
        self.rendered(markdown_request(repo, text), limits)
    }

    fn rendered(&self, request: Request, limits: Limits) -> Result<String, ResolveError> {
        let url = request.url.clone();
        let bytes = self.send(request)?.body;
        let html = String::from_utf8(bytes).map_err(|e| ResolveError::Answer {
            url,
            reason: e.to_string(),
        })?;
        limits.html(&html).map_err(ResolveError::Limit)?;
        Ok(html)
    }
}

pub(crate) fn get_request(url: String, accept: Accept) -> Request {
    Request {
        method: Method::Get,
        url,
        body: None,
        accept,
    }
}

pub(crate) fn post_request(url: String, body: &Value) -> Request {
    Request {
        method: Method::Post,
        url,
        body: Some(body.to_string().into_bytes()),
        accept: Accept::Json,
    }
}

pub(crate) fn markdown_request(repo: &str, text: &str) -> Request {
    let body = serde_json::json!({ "text": text, "mode": "gfm", "context": repo });
    post_request(format!("{API}/markdown"), &body)
}

fn lost_highlight(html: &str) -> bool {
    html.split("<pre lang=\"").skip(1).any(|rest| {
        let lang = rest.split('"').next().unwrap_or_default();
        !NEVER_COLOURED.iter().any(|n| lang.eq_ignore_ascii_case(n))
    })
}

pub(crate) fn body_html(
    session: &Session<'_>,
    repo: &str,
    text: &str,
    warnings: &mut Vec<Note>,
    floor: u32,
) -> Result<String, ResolveError> {
    coloured(session, &markdown_request(repo, text), warnings, floor)
}

pub(crate) fn coloured(
    session: &Session<'_>,
    request: &Request,
    warnings: &mut Vec<Note>,
    floor: u32,
) -> Result<String, ResolveError> {
    let first = session.rendered(request.clone(), Limits::default())?;
    if !lost_highlight(&first) {
        return Ok(first);
    }
    if !session.fits(1 + floor) {
        warnings.push(Note {
            code: WarningCode::HighlightUnavailable,
            element: "pre".to_string(),
        });
        return Ok(first);
    }
    let second = session.rendered(request.clone(), Limits::default())?;
    if lost_highlight(&second) {
        warnings.push(Note {
            code: WarningCode::HighlightUnavailable,
            element: "pre".to_string(),
        });
    }
    Ok(second)
}

pub(crate) fn parse_json(body: &[u8], url: String) -> Result<Value, ResolveError> {
    serde_json::from_slice(body).map_err(|e| ResolveError::Answer {
        url,
        reason: e.to_string(),
    })
}

pub(crate) fn field<'v>(v: &'v Value, path: &[&str]) -> Option<&'v Value> {
    path.iter().try_fold(v, |v, k| v.get(k))
}

pub(crate) fn string(v: &Value, path: &[&str], url: &str) -> Result<String, ResolveError> {
    field(v, path)
        .and_then(Value::as_str)
        .map(str::to_string)
        .ok_or_else(|| ResolveError::Answer {
            url: url.to_string(),
            reason: format!("no string at {}", path.join(".")),
        })
}

pub(crate) struct Person {
    pub login: String,
    pub avatar_url: String,
    pub bot: bool,
}

fn person_url(preview: &Preview) -> String {
    match &preview.login {
        Some(login) => {
            let segment = login.replace('[', "%5B").replace(']', "%5D");
            format!("{API}/users/{segment}")
        }
        None => format!("{API}/user"),
    }
}

pub(crate) fn person_request(preview: &Preview) -> Request {
    get_request(person_url(preview), Accept::Json)
}

pub(crate) fn person(session: &Session<'_>, preview: &Preview) -> Result<Person, ResolveError> {
    let url = person_url(preview);
    let user = match session.json(url.clone()) {
        Err(ResolveError::Status { status: 401, .. }) if preview.login.is_none() => {
            return Err(ResolveError::LoginRequired)
        }
        other => other?,
    };
    Ok(Person {
        login: string(&user, &["login"], &url)?,
        avatar_url: string(&user, &["avatar_url"], &url)?,
        bot: field(&user, &["type"]).and_then(Value::as_str) == Some("Bot"),
    })
}

pub(crate) fn avatar_request(avatar_url: &str) -> (String, Request) {
    let sep = if avatar_url.contains('?') { '&' } else { '?' };
    let url = format!("{avatar_url}{sep}size={AVATAR_SIZE}");
    (format!("avatar:{url}"), get_request(url, Accept::Any))
}

pub(crate) fn avatar(session: &Session<'_>, avatar_url: &str) -> Result<String, ResolveError> {
    let (key, request) = avatar_request(avatar_url);
    let bytes = session.cached(&key, || session.send(request).map(|r| r.body))?;
    Limits::default()
        .image_bytes(bytes.len())
        .map_err(ResolveError::Limit)?;
    Ok(Author::encode_avatar(&bytes))
}

pub(crate) fn checked(resolved: Resolved) -> Result<Resolved, ResolveError> {
    let bytes = resolved.to_json().len();
    if bytes > model::MAX_INPUT_BYTES {
        return Err(ResolveError::TooLarge {
            bytes,
            max: model::MAX_INPUT_BYTES,
        });
    }
    Ok(resolved)
}

pub fn resolve_any(
    spec: &AnySpec,
    fetch: &dyn Fetch,
    cache: &dyn Cache,
    clock: &dyn Clock,
) -> Result<Resolved, ResolveError> {
    checked(redacted(any(spec, fetch, cache, clock)?))
}

pub fn resolve_any_with_media(
    spec: &AnySpec,
    fetch: &dyn Fetch,
    cache: &dyn Cache,
    clock: &dyn Clock,
) -> Result<Resolved, ResolveError> {
    checked(with_media(any(spec, fetch, cache, clock)?, fetch, cache))
}

fn any(
    spec: &AnySpec,
    fetch: &dyn Fetch,
    cache: &dyn Cache,
    clock: &dyn Clock,
) -> Result<Resolved, ResolveError> {
    let start = clock.millis();
    let session = Session::new(fetch, cache, clock, None);
    let named = match spec {
        AnySpec::Comment(s) => titles::named(&s.body, &s.repo),
        AnySpec::Review(_) | AnySpec::ReviewComment(_) => Vec::new(),
    };
    let resolved = match spec {
        AnySpec::Comment(s) => surface(s, &session, titles::request(&named), clock, start)?,
        AnySpec::Review(s) => Resolved::Review(review::resolve_review(s, &session, clock, start)?),
        AnySpec::ReviewComment(s) => {
            Resolved::ReviewComment(review::resolve_review_comment(s, &session, clock, start)?)
        }
    };
    Ok(titled(resolved, &named, &session, clock, start))
}

pub fn resolve(
    spec: &Spec,
    fetch: &dyn Fetch,
    cache: &dyn Cache,
    clock: &dyn Clock,
) -> Result<Resolved, ResolveError> {
    resolve_any(&AnySpec::Comment(spec.clone()), fetch, cache, clock)
}

fn surface(
    spec: &Spec,
    session: &Session<'_>,
    titles: Option<Request>,
    clock: &dyn Clock,
    start: u64,
) -> Result<Resolved, ResolveError> {
    let repo_url = format!("{API}/repos/{}", spec.repo);
    let markdown = markdown_request(&spec.repo, &spec.body);
    let mut warnings = Vec::new();
    let now = match &spec.preview.now {
        Some(t) => t.clone(),
        None => clock.now().to_string(),
    };
    let Some(number) = spec.issue else {
        let repo = get_request(repo_url.clone(), Accept::Json);
        session.ahead([repo, markdown].into_iter().chain(titles));
        session.get(repo_url)?;
        let html = body_html(session, &spec.repo, &spec.body, &mut warnings, 0)?;
        return Ok(Resolved::Markdown(MarkdownSurface {
            page: None,
            now: Some(now),
            body: Html {
                html,
                origin: Origin::MarkdownEndpoint,
            },
            resolve: Some(cost(session, clock, start, &spec.repo, warnings)),
            media: Default::default(),
        }));
    };
    let issue_url = format!("{repo_url}/issues/{number}");
    session.fetch.open_avatars();
    let issue = get_request(issue_url.clone(), Accept::Json);
    let user = person_request(&spec.preview);
    session.ahead([issue, user, markdown].into_iter().chain(titles));
    let issue = session.json(issue_url.clone())?;
    let page = if issue.get("pull_request").is_some_and(|p| !p.is_null()) {
        PageKind::Pull
    } else {
        PageKind::Issue
    };
    let issue_author = string(&issue, &["user", "login"], &issue_url)?;
    let Person {
        login,
        avatar_url,
        bot,
    } = person(session, &spec.preview)?;
    let is_author = login.eq_ignore_ascii_case(&issue_author);
    let association = spec.preview.author_association.clone();
    if association.is_none() {
        warnings.push(Note {
            code: WarningCode::AuthorAssociationUnknown,
            element: "badge".to_string(),
        });
    }
    let avatar = match page {
        PageKind::Issue => Some(avatar(session, &avatar_url)?),
        PageKind::Pull => None,
    };
    let html = body_html(session, &spec.repo, &spec.body, &mut warnings, 0)?;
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
        app: None,
        created_at,
        now,
        body: Html {
            html,
            origin: Origin::MarkdownEndpoint,
        },
        reactions: Default::default(),
        edited: false,
        editor: None,
        linked: false,
        resolve: Some(cost(session, clock, start, &spec.repo, warnings)),
        media: Default::default(),
    }))
}

pub(crate) fn cost(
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

#[cfg(test)]
mod tests {
    use super::*;

    struct Counted(Cell<u32>);

    impl Fetch for Counted {
        fn fetch(&self, _: &Request) -> Result<Response, FetchError> {
            self.0.set(self.0.get() + 1);
            Ok(Response {
                status: 200,
                body: b"{}".to_vec(),
                rate: Rate::default(),
            })
        }
    }

    struct Epoch;

    impl Clock for Epoch {
        fn now(&self) -> Instant {
            Instant::from_unix_ms(0)
        }

        fn millis(&self) -> u64 {
            0
        }
    }

    #[test]
    fn a_link_session_refuses_the_request_past_its_cap_before_sending_it() {
        let fetch = Counted(Cell::new(0));
        let session = Session::new(&fetch, &NoCache, &Epoch, Some(2));
        for _ in 0..2 {
            session.get(format!("{API}/user")).unwrap();
        }
        let err = session.get(format!("{API}/user")).unwrap_err();
        assert_eq!(err.code(), "request-budget-exceeded", "{err}");
        assert!(err.is_input());
        assert_eq!(fetch.0.get(), 2);

        let spec = Session::new(&fetch, &NoCache, &Epoch, None);
        for _ in 0..40 {
            spec.get(format!("{API}/user")).unwrap();
        }
        assert_eq!(fetch.0.get(), 42);
    }
}
