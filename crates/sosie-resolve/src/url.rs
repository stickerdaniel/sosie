use crate::media::{redacted, with_media};
use crate::model::{
    Author, CommentSurface, Cost, Event, Html, MarkdownSurface, Note, Origin, Side,
};
use crate::review::{
    self, Comment, PostedAuthor, Review, ReviewCommentSpec, Reviewer, Source, SubjectType,
};
use crate::{
    avatar, checked, cost, field, parse_json, string, until, valid_part, Accept, Answer, Cache,
    Clock, Fetch, LinkRefusal, PageKind, Policy, Preview, ResolveError, Resolved, Response,
    Session, API,
};
use serde::Deserialize;
use serde_json::Value;
use sosie_core::github::comment::badges;
use sosie_core::github::WarningCode;
use sosie_core::Limits;
use std::fmt;
use std::num::NonZeroU64;

const COMMENT: &str = "issuecomment-";
const DISCUSSION: &str = "discussion_r";
const FILES: &str = "r";
const REVIEW: &str = "pullrequestreview-";
const REVIEW_COMMENT_CORE_CALLS: u64 = 4;
const REVIEW_CORE_CALLS: u64 = 3;
const COMMENT_PAGE: usize = 100;
const PLACEMENT: [&str; 5] = [
    "path-outside-pull",
    "file-without-patch",
    "line-outside-diff",
    "range-across-hunks",
    "range-reversed",
];
const GHOST: &str = "ghost";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Repo {
    owner: String,
    name: String,
}

impl Repo {
    pub fn new(owner: &str, name: &str) -> Option<Repo> {
        (valid_part(owner) && valid_part(name)).then(|| Repo {
            owner: owner.to_string(),
            name: name.to_string(),
        })
    }

    fn same(&self, other: &Repo) -> bool {
        self.owner.eq_ignore_ascii_case(&other.owner) && self.name.eq_ignore_ascii_case(&other.name)
    }
}

impl fmt::Display for Repo {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}/{}", self.owner, self.name)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Item {
    Description,
    Comment(NonZeroU64),
    ReviewComment(NonZeroU64),
    Review(NonZeroU64),
}

impl Item {
    pub fn cap(self) -> u32 {
        match self {
            Item::Description => 2,
            Item::Comment(_) => 3,
            Item::ReviewComment(_) => 10,
            Item::Review(_) => 30,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Target {
    pub repo: Repo,
    pub number: NonZeroU64,
    pub item: Item,
}

fn decode(part: &str) -> Option<String> {
    let bytes = part.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' {
            let hex = std::str::from_utf8(bytes.get(i + 1..i + 3)?).ok()?;
            out.push(u8::from_str_radix(hex, 16).ok()?);
            i += 3;
        } else {
            out.push(bytes[i]);
            i += 1;
        }
    }
    String::from_utf8(out).ok()
}

fn id(digits: &str) -> Option<NonZeroU64> {
    if digits.is_empty() || !digits.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    digits.parse().ok()
}

fn strip_scheme(link: &str) -> &str {
    ["https://", "http://"]
        .iter()
        .find_map(|scheme| {
            link.get(..scheme.len())
                .filter(|head| head.eq_ignore_ascii_case(scheme))
                .map(|_| &link[scheme.len()..])
        })
        .unwrap_or(link)
}

impl Target {
    pub fn parse(link: &str) -> Result<Target, ResolveError> {
        Target::grammar(link.trim()).ok_or_else(|| ResolveError::Link {
            refusal: LinkRefusal::UrlUnsupported,
            reason: format!(
                "{link:?} is no link to a GitHub issue, pull request or comment on one"
            ),
        })
    }

    fn grammar(link: &str) -> Option<Target> {
        let rest = strip_scheme(link);
        let (rest, fragment) = match rest.split_once('#') {
            Some((rest, fragment)) => (rest, decode(fragment)?),
            None => (rest, String::new()),
        };
        let rest = rest.split_once('?').map_or(rest, |(path, _)| path);
        let mut parts = rest.split('/');
        let host = parts.next()?;
        if !host.eq_ignore_ascii_case("github.com") && !host.eq_ignore_ascii_case("www.github.com")
        {
            return None;
        }
        let mut segments = parts.map(decode).collect::<Option<Vec<_>>>()?;
        if segments.last().is_some_and(String::is_empty) {
            segments.pop();
        }
        let segments: Vec<&str> = segments.iter().map(String::as_str).collect();
        let (owner, name, page, number, files) = match segments.as_slice() {
            [owner, name, page, number] => (owner, name, *page, number, false),
            [owner, name, "pull", number, "files"] => (owner, name, "pull", number, true),
            _ => return None,
        };
        let tagged = |prefix: &str| fragment.strip_prefix(prefix).map(id);
        let item = match (page, files) {
            ("issues" | "pull", false) if fragment.is_empty() => Item::Description,
            ("issues" | "pull", false) if fragment.starts_with(COMMENT) => {
                Item::Comment(tagged(COMMENT)??)
            }
            ("pull", false) if fragment.starts_with(DISCUSSION) => {
                Item::ReviewComment(tagged(DISCUSSION)??)
            }
            ("pull", false) if fragment.starts_with(REVIEW) => Item::Review(tagged(REVIEW)??),
            ("pull", true) if fragment.starts_with(FILES) => Item::ReviewComment(tagged(FILES)??),
            _ => return None,
        };
        Some(Target {
            repo: Repo::new(owner, name)?,
            number: id(number)?,
            item,
        })
    }
}

fn read(
    session: &Session<'_>,
    url: String,
    accept: Accept,
) -> Result<(Value, Response), ResolveError> {
    let response = session.fetch(url.clone(), accept)?;
    Ok((parse_json(&response.body, url)?, response))
}

fn member(
    value: &Value,
    key: &str,
    collection: &str,
    target: &Target,
    url: &str,
) -> Result<Repo, ResolveError> {
    let location = string(value, &[key], url)?;
    let parsed = location
        .strip_prefix(&format!("{API}/repos/"))
        .and_then(
            |rest| match rest.split('/').collect::<Vec<_>>().as_slice() {
                [owner, name, c, number] if *c == collection => {
                    Some((Repo::new(owner, name)?, id(number)?))
                }
                _ => None,
            },
        );
    let Some((repo, number)) = parsed else {
        return Err(ResolveError::Answer {
            url: url.to_string(),
            reason: format!("{key} {location:?} names no {collection} item"),
        });
    };
    if number != target.number {
        return Err(ResolveError::Link {
            refusal: LinkRefusal::LinkMismatch,
            reason: format!(
                "{url} belongs to {repo}#{number}, not to {}#{} as the link says",
                target.repo, target.number
            ),
        });
    }
    Ok(repo)
}

fn renamed(target: &Target, repo: &Repo, warnings: &mut Vec<Note>) {
    if !repo.same(&target.repo) {
        warnings.push(Note {
            code: WarningCode::RepositoryRenamed,
            element: repo.to_string(),
        });
    }
}

fn html(value: &Value, url: &str) -> Result<String, ResolveError> {
    let html = match field(value, &["body_html"]) {
        Some(Value::Null) => String::new(),
        _ => string(value, &["body_html"], url)?,
    };
    Limits::default().html(&html).map_err(ResolveError::Limit)?;
    Ok(html)
}

fn posted(
    session: &Session<'_>,
    clock: &dyn Clock,
    start: u64,
    repo: &Repo,
    warnings: Vec<Note>,
) -> Cost {
    Cost {
        origin: Origin::Posted,
        ..cost(session, clock, start, &repo.to_string(), warnings)
    }
}

pub fn resolve_url(
    target: &Target,
    fetch: &dyn Fetch,
    cache: &dyn Cache,
    clock: &dyn Clock,
) -> Result<Resolved, ResolveError> {
    checked(redacted(link(target, fetch, cache, clock)?))
}

pub fn resolve_url_with_media(
    target: &Target,
    fetch: &dyn Fetch,
    cache: &dyn Cache,
    clock: &dyn Clock,
) -> Result<Resolved, ResolveError> {
    checked(with_media(link(target, fetch, cache, clock)?, fetch, cache))
}

fn link(
    target: &Target,
    fetch: &dyn Fetch,
    cache: &dyn Cache,
    clock: &dyn Clock,
) -> Result<Resolved, ResolveError> {
    let start = clock.millis();
    let session = Session::new(
        fetch,
        cache,
        Policy::Link {
            cap: target.item.cap(),
            clock,
        },
    );
    match target.item {
        Item::Description => description(target, &session, clock, start),
        Item::Comment(id) => comment(target, id, &session, clock, start),
        Item::ReviewComment(id) => review_comment(target, id, &session, clock, start),
        Item::Review(id) => review(target, id, &session, clock, start),
    }
}

fn description(
    target: &Target,
    session: &Session<'_>,
    clock: &dyn Clock,
    start: u64,
) -> Result<Resolved, ResolveError> {
    let url = format!("{API}/repos/{}/issues/{}", target.repo, target.number);
    let (issue, _) = read(session, url.clone(), Accept::Html)?;
    let repo = member(&issue, "url", "issues", target, &url)?;
    let mut warnings = Vec::new();
    renamed(target, &repo, &mut warnings);
    Ok(Resolved::Markdown(MarkdownSurface {
        page: Some(page_kind(&issue)),
        body: Html {
            html: html(&issue, &url)?,
            origin: Origin::Posted,
        },
        resolve: Some(posted(session, clock, start, &repo, warnings)),
        media: Default::default(),
    }))
}

fn comment(
    target: &Target,
    id: NonZeroU64,
    session: &Session<'_>,
    clock: &dyn Clock,
    start: u64,
) -> Result<Resolved, ResolveError> {
    let url = format!("{API}/repos/{}/issues/comments/{id}", target.repo);
    let (comment, response) = read(session, url.clone(), Accept::Html)?;
    if let Some(remaining @ 0) = response.rate.remaining {
        return Err(ResolveError::Answered {
            answer: Answer::RateLimited {
                remaining,
                wait_seconds: until(response.rate.reset, clock.now()),
            },
            url,
        });
    }
    let repo = member(&comment, "issue_url", "issues", target, &url)?;
    let issue_url = format!("{API}/repos/{}/issues/{}", target.repo, target.number);
    let (issue, _) = read(session, issue_url.clone(), Accept::Html)?;
    let linked = member(&issue, "url", "issues", target, &issue_url)?;
    if !linked.same(&repo) {
        return Err(ResolveError::Link {
            refusal: LinkRefusal::LinkMismatch,
            reason: format!(
                "{url} belongs to {repo}#{}, and the link's issue is {linked}#{}",
                target.number, target.number
            ),
        });
    }
    let mut warnings = Vec::new();
    renamed(target, &repo, &mut warnings);
    let page = page_kind(&issue);
    let issue_author = field(&issue, &["user", "login"]).and_then(Value::as_str);
    let (login, avatar_url, bot) = match field(&comment, &["user"]) {
        None | Some(Value::Null) => ("ghost".to_string(), None, false),
        Some(user) => (
            string(user, &["login"], &url)?,
            Some(string(user, &["avatar_url"], &url)?),
            field(user, &["type"]).and_then(Value::as_str) == Some("Bot"),
        ),
    };
    let association = field(&comment, &["author_association"])
        .and_then(Value::as_str)
        .unwrap_or("NONE");
    let avatar = match (page, avatar_url) {
        (PageKind::Issue, Some(a)) => Some(avatar(session, &a)?),
        _ => None,
    };
    Ok(Resolved::Comment(CommentSurface {
        page,
        author: Author {
            badges: badges(
                association,
                bot,
                issue_author.is_some_and(|a| a.eq_ignore_ascii_case(&login)),
            ),
            login,
            avatar,
        },
        created_at: string(&comment, &["created_at"], &url)?,
        now: clock.now().to_string(),
        body: Html {
            html: html(&comment, &url)?,
            origin: Origin::Posted,
        },
        resolve: Some(posted(session, clock, start, &repo, warnings)),
        media: Default::default(),
    }))
}

fn page_kind(issue: &Value) -> PageKind {
    match field(issue, &["pull_request"]) {
        None | Some(Value::Null) => PageKind::Issue,
        Some(_) => PageKind::Pull,
    }
}

fn link_mismatch(reason: String) -> ResolveError {
    ResolveError::Link {
        refusal: LinkRefusal::LinkMismatch,
        reason,
    }
}

fn outdated(reason: String) -> ResolveError {
    ResolveError::Link {
        refusal: LinkRefusal::ReviewOutdated,
        reason,
    }
}

fn canonical(
    session: &Session<'_>,
    target: &Target,
    repo: &Repo,
    what: &str,
) -> Result<(), ResolveError> {
    let url = format!("{API}/repos/{}", target.repo);
    let (answer, _) = read(session, url.clone(), Accept::Json)?;
    let name = string(&answer, &["full_name"], &url)?;
    let linked = name
        .split_once('/')
        .and_then(|(owner, name)| Repo::new(owner, name))
        .ok_or_else(|| ResolveError::Answer {
            url: url.clone(),
            reason: format!("full_name {name:?} names no repository"),
        })?;
    if linked.same(repo) {
        Ok(())
    } else {
        Err(link_mismatch(format!(
            "the {what} belongs to {repo}#{}, and {} is {linked}",
            target.number, target.repo
        )))
    }
}

#[derive(Deserialize)]
struct Login {
    login: String,
}

#[derive(Deserialize)]
struct Posted {
    commit_id: String,
    path: String,
    body: String,
    subject_type: Option<SubjectType>,
    line: Option<u32>,
    side: Option<Side>,
    start_line: Option<u32>,
    start_side: Option<Side>,
    user: Option<Login>,
    author_association: Option<String>,
    created_at: String,
}

impl Posted {
    fn spec(self, repo: &Repo, pr: NonZeroU64) -> ReviewCommentSpec {
        let subject_type = self.subject_type.unwrap_or(SubjectType::Line);
        let on_line = subject_type == SubjectType::Line;
        ReviewCommentSpec {
            repo: repo.to_string(),
            pr: pr.get(),
            commit_id: self.commit_id,
            path: self.path,
            body: self.body,
            line: self.line.filter(|_| on_line),
            side: self.side.filter(|_| on_line),
            start_line: self.start_line.filter(|_| on_line),
            start_side: self.start_side.filter(|_| on_line),
            subject_type: Some(subject_type),
            preview: Preview {
                login: Some(self.user.map_or_else(|| GHOST.to_string(), |u| u.login)),
                author_association: self.author_association,
                created_at: Some(self.created_at),
                now: None,
            },
        }
    }
}

fn posted_spec(
    comment: &Value,
    repo: &Repo,
    pr: NonZeroU64,
    url: &str,
) -> Result<ReviewCommentSpec, ResolveError> {
    let malformed = |reason: String| ResolveError::Answer {
        url: url.to_string(),
        reason,
    };
    let posted = Posted::deserialize(comment).map_err(|e| malformed(e.to_string()))?;
    let spec = posted.spec(repo, pr);
    review::check_review_comment(&spec).map_err(|e| malformed(e.to_string()))?;
    Ok(spec)
}

fn review_comment(
    target: &Target,
    id: NonZeroU64,
    session: &Session<'_>,
    clock: &dyn Clock,
    start: u64,
) -> Result<Resolved, ResolveError> {
    let url = format!("{API}/repos/{}/pulls/comments/{id}", target.repo);
    let (comment, response) = read(session, url.clone(), Accept::Json)?;
    let repo = member(&comment, "pull_request_url", "pulls", target, &url)?;
    if let Some(Value::Number(parent)) = field(&comment, &["in_reply_to_id"]) {
        return Err(ResolveError::Link {
            refusal: LinkRefusal::ReplyUnsupported,
            reason: format!("{url} answers review comment {parent}; sosie draws no replies"),
        });
    }
    if matches!(field(&comment, &["position"]), None | Some(Value::Null)) {
        return Err(outdated(format!(
            "{url} has no position in the current diff of pull request {}",
            target.number
        )));
    }
    let renamed_link = !repo.same(&target.repo);
    rate_limited(
        &response,
        REVIEW_COMMENT_CORE_CALLS + u64::from(renamed_link),
        url.clone(),
        clock,
    )?;
    if renamed_link {
        canonical(session, target, &repo, "review comment")?;
    }
    let mut warnings = Vec::new();
    renamed(target, &repo, &mut warnings);
    let spec = posted_spec(&comment, &repo, target.number, &url)?;
    review::resolve_review_comment(&spec, session, clock, start, Source::Posted(warnings))
        .map(Resolved::ReviewComment)
        .map_err(|e| match e {
            ResolveError::Refused {
                code: "stale-commit",
                ..
            } => outdated(format!(
                "{url} sits on commit {}, and pull request {} has moved past it",
                &spec.commit_id[..7],
                target.number
            )),
            ResolveError::Refused { code, .. } if PLACEMENT.contains(&code) => outdated(format!(
                "{url} no longer sits in the current diff of pull request {} ({code})",
                target.number
            )),
            other => other,
        })
}

fn rate_limited(
    response: &Response,
    core: u64,
    url: String,
    clock: &dyn Clock,
) -> Result<(), ResolveError> {
    match response.rate.remaining.filter(|&r| r < core) {
        Some(remaining) => Err(ResolveError::Answered {
            answer: Answer::RateLimited {
                remaining,
                wait_seconds: until(response.rate.reset, clock.now()),
            },
            url,
        }),
        None => Ok(()),
    }
}

#[derive(Deserialize)]
struct User {
    login: String,
    avatar_url: String,
    #[serde(rename = "type")]
    kind: Option<String>,
}

#[derive(Deserialize)]
struct ReviewAuthor {
    user: Option<User>,
    author_association: Option<String>,
    submitted_at: String,
}

#[derive(Deserialize)]
struct PostedReview {
    commit_id: String,
    body: Option<String>,
    #[serde(flatten)]
    author: ReviewAuthor,
}

impl From<ReviewAuthor> for PostedAuthor {
    fn from(a: ReviewAuthor) -> PostedAuthor {
        let (login, avatar_url, bot) = match a.user {
            Some(u) => (
                u.login,
                Some(u.avatar_url),
                u.kind.as_deref() == Some("Bot"),
            ),
            None => (GHOST.to_string(), None, false),
        };
        PostedAuthor {
            login,
            avatar_url,
            bot,
            association: a.author_association,
            submitted_at: a.submitted_at,
        }
    }
}

fn event(state: &str, url: &str) -> Result<Event, ResolveError> {
    match state {
        "COMMENTED" => Ok(Event::Comment),
        "APPROVED" => Ok(Event::Approve),
        "CHANGES_REQUESTED" => Ok(Event::RequestChanges),
        "DISMISSED" | "PENDING" => Err(ResolveError::Link {
            refusal: LinkRefusal::UrlUnsupported,
            reason: format!(
                "{url} is a {state} review; sosie draws submitted reviews that still stand"
            ),
        }),
        other => Err(ResolveError::Answer {
            url: url.to_string(),
            reason: format!("state {other:?} is no review state"),
        }),
    }
}

fn review_comments(
    session: &Session<'_>,
    repo: &Repo,
    target: &Target,
    id: NonZeroU64,
    commit_id: &str,
    tail: u32,
) -> Result<Vec<(u64, ReviewCommentSpec)>, ResolveError> {
    let mut out = Vec::new();
    for page in 1.. {
        let url = format!(
            "{API}/repos/{repo}/pulls/{}/comments?per_page={COMMENT_PAGE}&page={page}",
            target.number
        );
        session.leaves(&url, 2 + out.len() as u32 + tail)?;
        let (list, _) = read(session, url.clone(), Accept::Json)?;
        let list = list.as_array().ok_or_else(|| ResolveError::Answer {
            url: url.clone(),
            reason: "expected a JSON array".to_string(),
        })?;
        let mine = list.iter().filter(|c| {
            field(c, &["pull_request_review_id"]).and_then(Value::as_u64) == Some(id.get())
        });
        for comment in mine {
            let Some(cid) = field(comment, &["id"]).and_then(Value::as_u64) else {
                return Err(ResolveError::Answer {
                    url,
                    reason: format!("a comment of review {id} has no id"),
                });
            };
            if let Some(Value::Number(parent)) = field(comment, &["in_reply_to_id"]) {
                return Err(ResolveError::Link {
                    refusal: LinkRefusal::ReplyUnsupported,
                    reason: format!(
                        "review {id} holds comment {cid}, which answers review comment {parent}; sosie draws no replies"
                    ),
                });
            }
            if matches!(field(comment, &["position"]), None | Some(Value::Null)) {
                return Err(outdated(format!(
                    "comment {cid} of review {id} has no position in the current diff of pull request {}",
                    target.number
                )));
            }
            let spec = posted_spec(comment, repo, target.number, &url)?;
            if spec.commit_id != commit_id {
                return Err(outdated(format!(
                    "comment {cid} of review {id} sits on commit {}, and the review on {}",
                    &spec.commit_id[..7],
                    &commit_id[..7]
                )));
            }
            out.push((cid, spec));
        }
        if list.len() < COMMENT_PAGE {
            break;
        }
    }
    out.sort_by_key(|(cid, _)| *cid);
    Ok(out)
}

fn review(
    target: &Target,
    id: NonZeroU64,
    session: &Session<'_>,
    clock: &dyn Clock,
    start: u64,
) -> Result<Resolved, ResolveError> {
    let url = format!(
        "{API}/repos/{}/pulls/{}/reviews/{id}",
        target.repo, target.number
    );
    let (answer, response) = read(session, url.clone(), Accept::Json)?;
    let repo = member(&answer, "pull_request_url", "pulls", target, &url)?;
    let malformed = |reason: String| ResolveError::Answer {
        url: url.clone(),
        reason,
    };
    let event = event(&string(&answer, &["state"], &url)?, &url)?;
    let PostedReview {
        commit_id,
        body,
        author,
    } = PostedReview::deserialize(&answer).map_err(|e| malformed(e.to_string()))?;
    review::check_commit(&commit_id).map_err(|e| malformed(e.to_string()))?;
    let renamed_link = !repo.same(&target.repo);
    rate_limited(
        &response,
        REVIEW_CORE_CALLS + u64::from(renamed_link),
        url.clone(),
        clock,
    )?;
    if renamed_link {
        canonical(session, target, &repo, "review")?;
    }
    let mut warnings = Vec::new();
    renamed(target, &repo, &mut warnings);
    let body = body.unwrap_or_default();
    let reviewer = Reviewer::Posted(author.into());
    let tail = reviewer.calls() + u32::from(!body.trim().is_empty());
    let comments = review_comments(session, &repo, target, id, &commit_id, tail)?;
    let repo_name = repo.to_string();
    let pull_url = format!("{API}/repos/{repo_name}/pulls/{}", target.number);
    session.leaves(&pull_url, 1 + comments.len() as u32 + tail)?;
    let ids: Vec<u64> = comments.iter().map(|(cid, _)| *cid).collect();
    let misplaced = |i: usize, e: ResolveError| match e {
        ResolveError::Refused { code, .. } if PLACEMENT.contains(&code) => outdated(format!(
            "comment {} of review {id} left the current diff of pull request {} ({code})",
            ids[i], target.number
        )),
        other => other,
    };
    review::review_surface(
        Review {
            repo: &repo_name,
            pr: target.number.get(),
            commit_id: &commit_id,
            event,
            body: &body,
            comments: comments
                .iter()
                .map(|(_, c)| Comment {
                    target: review::Target {
                        path: &c.path,
                        line: c.line,
                        side: c.side,
                        start_line: c.start_line,
                        start_side: c.start_side,
                    },
                    body: &c.body,
                })
                .collect(),
            reviewer,
        },
        Source::Posted(warnings),
        &misplaced,
        session,
        clock,
        start,
    )
    .map(Resolved::Review)
    .map_err(|e| match e {
        ResolveError::Refused {
            code: "stale-commit",
            ..
        } => outdated(format!(
            "review {id} sits on commit {}, and pull request {} has moved past it",
            &commit_id[..7],
            target.number
        )),
        other => other,
    })
}
