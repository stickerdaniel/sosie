use crate::earlier::{comment_editor, earlier_threads, review_reactions, Diff, Earlier, Later};
use crate::media::{redacted, with_media};
use crate::model::{
    Author, CommentSurface, Cost, Event, Html, MarkdownSurface, Note, Origin, Reactions,
    ReviewCommentSurface, ReviewSurface, Side,
};
use crate::path::percent_decoded;
use crate::review::{
    self, as_placed, Comment, Comments, PostedAuthor, Review, ReviewCommentSpec, Reviewer, Source,
    SubjectType,
};
use crate::titles::titled;
use crate::{
    avatar, check_repo, checked, cost, field, parse_json, string, until, valid_part, Accept,
    Answer, Cache, Clock, Fetch, LinkRefusal, ModelError, PageKind, Preview, ResolveError,
    Resolved, Response, Session, API,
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
const EARLIER_CORE_CALLS: u32 = 4;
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

    pub fn parse(repo: &str) -> Result<Repo, ModelError> {
        check_repo(repo)?;
        let (owner, name) = repo.split_once('/').unwrap_or_default();
        Ok(Repo {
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
    pub fn budget(self) -> u32 {
        match self {
            Item::Description => 2,
            Item::Comment(_) => 3,
            Item::ReviewComment(_) => 20,
            Item::Review(_) => 30,
        }
    }

    pub fn cap(self) -> u32 {
        match self {
            Item::Description => self.budget() + 1,
            Item::Comment(_) => self.budget() + 2,
            _ => self.budget(),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Target {
    pub repo: Repo,
    pub number: NonZeroU64,
    pub item: Item,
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

pub(crate) fn segments(link: &str) -> Option<Vec<String>> {
    let path = strip_scheme(link).split(['?', '#']).next()?;
    let mut parts = path.split('/');
    let host = parts.next()?;
    if !host.eq_ignore_ascii_case("github.com") && !host.eq_ignore_ascii_case("www.github.com") {
        return None;
    }
    let mut segments = parts.map(percent_decoded).collect::<Option<Vec<_>>>()?;
    if segments.last().is_some_and(String::is_empty) {
        segments.pop();
    }
    Some(segments)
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
        let (link, fragment) = link.split_once('#').unwrap_or((link, ""));
        let fragment = percent_decoded(fragment)?;
        let segments = segments(link)?;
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

pub(crate) fn renamed(linked: &Repo, repo: &Repo, warnings: &mut Vec<Note>) {
    if !repo.same(linked) {
        warnings.push(Note {
            code: WarningCode::RepositoryRenamed,
            element: repo.to_string(),
        });
    }
}

fn copilot<'a>(comments: impl IntoIterator<Item = &'a Value>, warnings: &mut Vec<Note>) {
    warnings.extend(
        comments
            .into_iter()
            .filter(|c| c["is_copilot_code_review"] == true)
            .filter_map(|c| c["path"].as_str())
            .map(|path| Note {
                code: WarningCode::CopilotSuggestionUnsupported,
                element: path.to_string(),
            }),
    );
}

fn html(value: &Value, url: &str) -> Result<String, ResolveError> {
    let html = match field(value, &["body_html"]) {
        Some(Value::Null) => String::new(),
        _ => string(value, &["body_html"], url)?,
    };
    Limits::default().html(&html).map_err(ResolveError::Limit)?;
    Ok(html)
}

pub(crate) fn posted(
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
    let session = Session::new(fetch, cache, clock, Some(target.item.cap()));
    let resolved = match target.item {
        Item::Description => description(target, &session, clock, start),
        Item::Comment(id) => comment(target, id, &session, clock, start),
        Item::ReviewComment(id) => review_comment(target, id, &session, clock, start),
        Item::Review(id) => review(target, id, &session, clock, start),
    }?;
    Ok(titled(resolved.linked(), &[], &session, clock, start))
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
    renamed(&target.repo, &repo, &mut warnings);
    Ok(Resolved::Markdown(MarkdownSurface {
        page: Some(page_kind(&issue).into()),
        now: Some(clock.now().to_string()),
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
    renamed(&target.repo, &repo, &mut warnings);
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
    let edited = edited(&comment);
    let editor = match (
        page,
        edited,
        field(&comment, &["node_id"]).and_then(Value::as_str),
    ) {
        (PageKind::Issue, true, Some(node)) => comment_editor(session, node)?,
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
        app: field(&comment, &["performed_via_github_app", "name"])
            .and_then(Value::as_str)
            .map(str::to_string),
        created_at: string(&comment, &["created_at"], &url)?,
        now: clock.now().to_string(),
        body: Html {
            html: html(&comment, &url)?,
            origin: Origin::Posted,
        },
        reactions: Reactions::from_rest(&comment),
        edited,
        editor,
        linked: false,
        resolve: Some(posted(session, clock, start, &repo, warnings)),
        media: Default::default(),
    }))
}

fn edited(comment: &Value) -> bool {
    let minimized = !matches!(field(comment, &["minimized"]), None | Some(Value::Null));
    let at = |k: &str| field(comment, &[k]).and_then(Value::as_str);
    !minimized && at("updated_at") != at("created_at")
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

pub(crate) fn named_today(
    session: &Session<'_>,
    repo: &Repo,
) -> Result<(Repo, String, Response), ResolveError> {
    let url = format!("{API}/repos/{repo}");
    let (answer, response) = read(session, url.clone(), Accept::Json)?;
    let name = string(&answer, &["full_name"], &url)?;
    let repo = name
        .split_once('/')
        .and_then(|(owner, name)| Repo::new(owner, name))
        .ok_or_else(|| ResolveError::Answer {
            url: url.clone(),
            reason: format!("full_name {name:?} names no repository"),
        })?;
    Ok((repo, url, response))
}

fn canonical(
    session: &Session<'_>,
    target: &Target,
    repo: &Repo,
    what: &str,
) -> Result<(), ResolveError> {
    let (linked, ..) = named_today(session, &target.repo)?;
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
struct Posted {
    commit_id: String,
    path: String,
    body: String,
    subject_type: Option<SubjectType>,
    line: Option<u32>,
    side: Option<Side>,
    start_line: Option<u32>,
    start_side: Option<Side>,
    user: Option<User>,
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
    renamed(&target.repo, &repo, &mut warnings);
    let spec = posted_spec(&comment, &repo, target.number, &url);
    let old = old_comment(&comment, &url);
    let spec = match (spec, &old) {
        (Err(e), Err(_)) => return Err(e),
        (spec, _) => spec.ok(),
    };
    let repo_name = repo.to_string();
    let pull = review::pull(session, &repo_name, target.number.get())?;
    let head = spec.filter(|s| on_head(&comment, &s.commit_id, &pull));
    let author: PostedAuthor = ReviewAuthor::deserialize(&comment)
        .map_err(|e| ResolveError::Answer {
            url: url.clone(),
            reason: e.to_string(),
        })?
        .into();
    let listed = listed(session, &repo, target, |_| false, |_| EARLIER_CORE_CALLS)?;
    copilot([&comment], &mut warnings);
    let replies = listed.replies_to(id.get());
    let (earlier, diff) = match &head {
        Some(spec) => (current(spec, id.get(), replies), Diff::Head(&as_placed)),
        None => (
            old.as_ref().map_err(Clone::clone)?.earlier(replies),
            Diff::Original,
        ),
    };
    let tail = u32::from(author.avatar_url.is_some());
    let mut threads = earlier_threads(
        session,
        &repo_name,
        target.number.get(),
        &pull,
        &[earlier],
        true,
        tail,
        &mut warnings,
        diff,
    )
    .map_err(|e| match e {
        ResolveError::Refused { code, .. } if PLACEMENT.contains(&code) => outdated(format!(
            "{url} no longer sits in the current diff of pull request {} ({code})",
            target.number
        )),
        other => other,
    })?;
    let w = review::who(
        session,
        Reviewer::Posted(author),
        &pull.author,
        None,
        clock,
        &mut warnings,
    )?;
    let mut thread = threads.remove(0);
    thread.reactions = Reactions::from_rest(&comment);
    Ok(Resolved::ReviewComment(ReviewCommentSurface {
        author: w.author,
        created_at: w.created_at,
        now: w.now,
        thread,
        linked: false,
        resolve: Some(posted(session, clock, start, &repo, warnings)),
        media: Default::default(),
    }))
}

fn current(spec: &ReviewCommentSpec, id: u64, replies: Vec<Later>) -> Earlier<'_> {
    Earlier {
        id,
        comment: Comment {
            target: review::Target {
                path: &spec.path,
                line: spec.line,
                side: spec.side,
                start_line: spec.start_line,
                start_side: spec.start_side,
            },
            body: &spec.body,
        },
        hunk: "",
        commit: &spec.commit_id,
        line: spec.line,
        start_line: spec.start_line,
        replies,
    }
}

fn on_head(comment: &Value, commit_id: &str, pull: &review::Pull) -> bool {
    let placed = !matches!(field(comment, &["position"]), None | Some(Value::Null));
    let written = field(comment, &["original_commit_id"]).and_then(Value::as_str);
    placed && commit_id == pull.head && written == Some(pull.head.as_str())
}

#[derive(Deserialize)]
struct Old {
    id: u64,
    path: String,
    body: String,
    subject_type: Option<SubjectType>,
    line: Option<u32>,
    side: Option<Side>,
    start_line: Option<u32>,
    start_side: Option<Side>,
    commit_id: String,
    original_commit_id: String,
    original_line: Option<u32>,
    original_start_line: Option<u32>,
    #[serde(default)]
    diff_hunk: String,
}

fn old_comment(comment: &Value, url: &str) -> Result<Old, ResolveError> {
    let malformed = |reason: String| ResolveError::Answer {
        url: url.to_string(),
        reason,
    };
    let old = Old::deserialize(comment).map_err(|e| malformed(e.to_string()))?;
    review::check_commit(&old.commit_id).map_err(|e| malformed(e.to_string()))?;
    review::check_commit(&old.original_commit_id).map_err(|e| malformed(e.to_string()))?;
    let lines = [
        old.line,
        old.start_line,
        old.original_line,
        old.original_start_line,
    ];
    if lines.contains(&Some(0)) {
        return Err(malformed("a line number must be 1 or more".to_string()));
    }
    if old.on_line() && old.original_line.is_none() {
        return Err(malformed("a line comment needs original_line".to_string()));
    }
    Ok(old)
}

impl Old {
    fn on_line(&self) -> bool {
        self.subject_type != Some(SubjectType::File)
    }

    fn earlier(&self, replies: Vec<Later>) -> Earlier<'_> {
        let on_line = self.on_line();
        Earlier {
            id: self.id,
            comment: Comment {
                target: review::Target {
                    path: &self.path,
                    line: self.original_line.filter(|_| on_line),
                    side: self.side.filter(|_| on_line),
                    start_line: self.original_start_line.filter(|_| on_line),
                    start_side: self.start_side.filter(|_| on_line),
                },
                body: &self.body,
            },
            hunk: &self.diff_hunk,
            commit: &self.original_commit_id,
            line: self.line,
            start_line: self.start_line.filter(|_| on_line),
            replies,
        }
    }
}

struct Listed {
    mine: Vec<(u64, Value)>,
    replies: Vec<(u64, u64, Value)>,
    url: String,
}

impl Listed {
    fn replies_to(&self, root: u64) -> Vec<Later> {
        self.replies
            .iter()
            .filter(|(_, parent, _)| *parent == root)
            .filter_map(|(id, _, c)| {
                Some(Later {
                    id: *id,
                    author: ReviewAuthor::deserialize(c).ok()?.into(),
                    body: c.get("body")?.as_str()?.to_string(),
                    reactions: Reactions::from_rest(c),
                })
            })
            .collect()
    }
}

fn listed(
    session: &Session<'_>,
    repo: &Repo,
    target: &Target,
    mine: impl Fn(&Value) -> bool,
    reserve: impl Fn(usize) -> u32,
) -> Result<Listed, ResolveError> {
    let mut out = Listed {
        mine: Vec::new(),
        replies: Vec::new(),
        url: String::new(),
    };
    for page in 1.. {
        let url = format!(
            "{API}/repos/{repo}/pulls/{}/comments?per_page={COMMENT_PAGE}&page={page}",
            target.number
        );
        session.leaves(&url, reserve(out.mine.len()))?;
        let (list, _) = read(session, url.clone(), Accept::Json)?;
        let list = list.as_array().ok_or_else(|| ResolveError::Answer {
            url: url.clone(),
            reason: "expected a JSON array".to_string(),
        })?;
        for comment in list {
            let cid = field(comment, &["id"]).and_then(Value::as_u64);
            let parent = field(comment, &["in_reply_to_id"]).and_then(Value::as_u64);
            if mine(comment) {
                let Some(cid) = cid else {
                    return Err(ResolveError::Answer {
                        url,
                        reason: "a comment of the review has no id".to_string(),
                    });
                };
                out.mine.push((cid, comment.clone()));
            } else if let (Some(cid), Some(parent)) = (cid, parent) {
                out.replies.push((cid, parent, comment.clone()));
            }
        }
        out.url = url;
        if list.len() < COMMENT_PAGE {
            break;
        }
    }
    out.mine.sort_by_key(|(cid, _)| *cid);
    out.replies.sort_by_key(|(cid, _, _)| *cid);
    Ok(out)
}

pub(crate) fn rate_limited(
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

#[derive(Clone, Deserialize)]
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
    #[serde(alias = "created_at")]
    submitted_at: String,
}

#[derive(Deserialize)]
struct PostedReview {
    commit_id: String,
    node_id: Option<String>,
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

fn body_reactions(
    surface: &mut ReviewSurface,
    node_id: Option<&str>,
    session: &Session<'_>,
    clock: &dyn Clock,
    start: u64,
) -> Result<(), ResolveError> {
    if surface.body.is_none() {
        return Ok(());
    }
    let found = match node_id {
        Some(id) => review_reactions(session, id)?,
        None => None,
    };
    let Some(resolve) = surface.resolve.as_mut() else {
        return Ok(());
    };
    let mut warnings = std::mem::take(&mut resolve.warnings);
    match found {
        Some((reactions, edited)) => {
            surface.reactions = reactions;
            surface.edited = edited;
        }
        None => warnings.push(Note {
            code: WarningCode::ReactionsUnknown,
            element: "review".to_string(),
        }),
    }
    *resolve = Cost {
        origin: resolve.origin,
        ..cost(session, clock, start, &resolve.context, warnings)
    };
    Ok(())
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
        node_id,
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
    renamed(&target.repo, &repo, &mut warnings);
    let body = body.unwrap_or_default();
    let reviewer = Reviewer::Posted(author.into());
    let tail = reviewer.calls() + u32::from(!body.trim().is_empty());
    let listed = listed(
        session,
        &repo,
        target,
        |c| field(c, &["pull_request_review_id"]).and_then(Value::as_u64) == Some(id.get()),
        |mine| 2 + mine as u32 + tail,
    )?;
    for (cid, comment) in &listed.mine {
        if let Some(Value::Number(parent)) = field(comment, &["in_reply_to_id"]) {
            return Err(ResolveError::Link {
                refusal: LinkRefusal::ReplyUnsupported,
                reason: format!(
                    "review {id} holds comment {cid}, which answers review comment {parent}; sosie draws no replies"
                ),
            });
        }
    }
    copilot(listed.mine.iter().map(|(_, c)| c), &mut warnings);
    let repo_name = repo.to_string();
    let pull_url = format!("{API}/repos/{repo_name}/pulls/{}", target.number);
    session.leaves(&pull_url, 1 + listed.mine.len() as u32 + tail)?;
    let pull = review::pull(session, &repo_name, target.number.get())?;
    let current = listed.mine.is_empty()
        || listed
            .mine
            .iter()
            .all(|(_, c)| on_head(c, &commit_id, &pull));
    let specs = if current {
        listed
            .mine
            .iter()
            .map(|(_, c)| posted_spec(c, &repo, target.number, &listed.url))
            .collect::<Result<Vec<_>, _>>()?
    } else {
        Vec::new()
    };
    let olds = if current {
        Vec::new()
    } else {
        listed
            .mine
            .iter()
            .map(|(_, c)| old_comment(c, &listed.url))
            .collect::<Result<Vec<_>, _>>()?
    };
    let comments = if listed.mine.is_empty() {
        Comments::Current(Vec::new())
    } else if current {
        Comments::Head(
            specs
                .iter()
                .zip(&listed.mine)
                .map(|(spec, (cid, _))| self::current(spec, *cid, listed.replies_to(*cid)))
                .collect(),
        )
    } else {
        Comments::Earlier(
            olds.iter()
                .map(|o| o.earlier(listed.replies_to(o.id)))
                .collect(),
        )
    };
    let misplaced = |cid: u64, e: ResolveError| match e {
        ResolveError::Refused { code, .. } if PLACEMENT.contains(&code) => outdated(format!(
            "comment {cid} of review {id} left the current diff of pull request {} ({code})",
            target.number
        )),
        other => other,
    };
    let mine: Vec<Reactions> = listed
        .mine
        .iter()
        .map(|(_, c)| Reactions::from_rest(c))
        .collect();
    review::review_surface(
        Review {
            repo: &repo_name,
            pr: target.number.get(),
            commit_id: &commit_id,
            event,
            body: &body,
            comments,
            reviewer,
        },
        pull,
        Source::Posted(warnings),
        &misplaced,
        session,
        clock,
        start,
    )
    .and_then(|mut surface| {
        for (thread, reactions) in surface.threads.iter_mut().zip(mine) {
            if !thread.collapsed {
                thread.reactions = reactions;
            }
        }
        body_reactions(&mut surface, node_id.as_deref(), session, clock, start)?;
        Ok(Resolved::Review(surface))
    })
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
