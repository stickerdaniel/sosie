use crate::earlier::graphql;
use crate::model::{Note, Resolved};
use crate::{post_request, valid_part, Clock, Request, Session, API};
use pulldown_cmark::{Event, LinkType, Parser, Tag, TagEnd};
use serde_json::{json, Value};
use sosie_core::github::reference::{expand, listed, Link, State, Title};
use sosie_core::github::WarningCode;
use sosie_core::Limits;
use std::ops::Range;

const TITLES: usize = 100;
const HOME: &str = "repository{visibility nameWithOwner}";
const ISSUE: &str = "__typename titleHTML state stateReason";
const STATUS: &str = "status{name category{key}}";
const PULL: &str = "__typename titleHTML state isDraft";

const GITHUB: [&str; 2] = ["//github.com/", "//www.github.com/"];

type Shown = Option<(State, String)>;

#[derive(Clone, Copy)]
pub(crate) struct Target<'a> {
    owner: &'a str,
    name: &'a str,
    discussion: bool,
    number: i32,
}

impl PartialEq for Target<'_> {
    fn eq(&self, other: &Self) -> bool {
        (self.discussion, self.number) == (other.discussion, other.number)
            && self.owner.eq_ignore_ascii_case(other.owner)
            && self.name.eq_ignore_ascii_case(other.name)
    }
}

impl<'a> Target<'a> {
    fn new(owner: &'a str, name: &'a str, discussion: bool, number: &str) -> Option<Target<'a>> {
        (valid_part(owner) && valid_part(name)).then_some(Target {
            owner,
            name,
            discussion,
            number: number.parse().ok().filter(|n| *n > 0)?,
        })
    }

    fn written(word: &'a str, context: &'a str) -> Option<Target<'a>> {
        let word = word.trim_end_matches('.');
        if let Some(path) = GITHUB.iter().find_map(|host| word.strip_prefix(host)) {
            return match path.split(['/', '#']).collect::<Vec<_>>()[..] {
                [owner, name, "issues" | "pull", number, ..] => {
                    Target::new(owner, name, false, number)
                }
                [owner, name, "discussions", number, ..] => Target::new(owner, name, true, number),
                _ => None,
            };
        }
        let short = word
            .split_once('-')
            .filter(|(mark, _)| mark.eq_ignore_ascii_case("GH"))
            .map(|(_, number)| ("", number));
        let (repo, number) = word.split_once('#').or(short)?;
        let repo = if repo.is_empty() { context } else { repo };
        let (owner, name) = repo.split_once('/')?;
        Target::new(owner, name, false, number)
    }

    fn parse(link: &'a Link, context: &'a str) -> Option<Target<'a>> {
        let path = link.href.strip_prefix("https://github.com/")?;
        let path = path.split(['#', '?']).next()?;
        let (owner, name, kind, number) = match path.split('/').collect::<Vec<_>>()[..] {
            ["orgs", _, kind, number] => {
                let named = link.text.split('#').next().filter(|repo| !repo.is_empty());
                let (owner, name) = named.unwrap_or(context).split_once('/')?;
                (owner, name, kind, number)
            }
            [owner, name, kind, number] => (owner, name, kind, number),
            _ => return None,
        };
        let discussion = match kind {
            "issues" | "pull" => false,
            "discussions" => true,
            _ => return None,
        };
        Target::new(owner, name, discussion, number)
    }

    fn query(&self, status: &str) -> String {
        let Target {
            owner,
            name,
            number,
            ..
        } = self;
        let item = if self.discussion {
            format!("discussion(number:{number}){{title {HOME}}}")
        } else {
            format!("issueOrPullRequest(number:{number}){{...on Issue{{{ISSUE} {status} {HOME}}}...on PullRequest{{{PULL} {HOME}}}}}")
        };
        format!("repository(owner:\"{owner}\",name:\"{name}\"){{item:{item}}}")
    }

    fn in_repo(&self, context: &str) -> bool {
        context.eq_ignore_ascii_case(&format!("{}/{}", self.owner, self.name))
    }

    fn shorthand(&self, context: &str, text: &str) -> String {
        let suffix = text.find(" (").map_or("", |i| &text[i..]);
        let owner = context.split('/').next().unwrap_or_default();
        let repo = if self.in_repo(context) {
            String::new()
        } else if self.owner.eq_ignore_ascii_case(owner) {
            self.name.to_string()
        } else {
            format!("{}/{}", self.owner, self.name)
        };
        format!("{repo}#{}{}", self.number, escape(suffix))
    }
}

fn escape(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

fn state(item: &Value) -> Option<State> {
    let text = |path: &str| item.pointer(path).and_then(Value::as_str);
    Some(match (text("/__typename")?, text("/state")?) {
        ("Issue", "CLOSED") => match text("/stateReason") {
            Some("NOT_PLANNED" | "DUPLICATE") => State::IssueSkipped,
            _ => State::IssueCompleted,
        },
        ("Issue", _) => {
            let status = text("/status/name").map(str::to_ascii_lowercase);
            match (status.as_deref(), text("/status/category/key")) {
                (Some("draft"), _) => State::IssueDraft,
                (Some("in review"), _) => State::IssueInReview,
                (_, Some("planned")) => State::IssueTodo,
                (_, Some("started")) => State::IssueInProgress,
                _ => State::IssueOpen,
            }
        }
        (_, "MERGED") => State::PullMerged,
        (_, "CLOSED") => State::PullClosed,
        _ if item["isDraft"].as_bool() == Some(true) => State::PullDraft,
        _ => State::PullOpen,
    })
}

fn title(item: &Value) -> Option<(State, String)> {
    match item["title"].as_str() {
        Some(title) => Some((State::Discussion, escape(title))),
        None => Some((state(item)?, item["titleHTML"].as_str()?.to_string())),
    }
}

fn refuses_status(answer: &Value) -> bool {
    let errors = answer["errors"].as_array().into_iter().flatten();
    answer.get("data").is_none()
        && errors
            .filter_map(|e| e["path"].as_array())
            .any(|path| path.iter().any(|step| step == "status"))
}

fn distinct<'a>(found: impl Iterator<Item = Target<'a>>) -> Vec<Target<'a>> {
    let mut targets = Vec::new();
    for target in found {
        if targets.len() < TITLES && !targets.contains(&target) {
            targets.push(target);
        }
    }
    targets
}

pub(crate) fn named<'a>(markdown: &'a str, context: &'a str) -> Vec<Target<'a>> {
    let (mut items, mut code, mut labeled) = (0, false, false);
    let mut runs: Vec<Range<usize>> = Vec::new();
    for (event, range) in Parser::new(markdown).into_offset_iter() {
        match event {
            Event::Start(Tag::Item) => items += 1,
            Event::End(TagEnd::Item) => items -= 1,
            Event::Start(Tag::CodeBlock(_)) => code = true,
            Event::End(TagEnd::CodeBlock) => code = false,
            Event::Start(Tag::Link { link_type, .. }) => labeled = link_type != LinkType::Autolink,
            Event::End(TagEnd::Link) => labeled = false,
            Event::Text(_) if items > 0 && !code && !labeled => match runs.last_mut() {
                Some(run) if run.end == range.start => run.end = range.end,
                _ => runs.push(range),
            },
            _ => {}
        }
    }
    let apart = |c: char| !c.is_ascii_alphanumeric() && !"-_./#&".contains(c);
    let words = runs.into_iter().flat_map(|run| markdown[run].split(apart));
    distinct(words.filter_map(|word| Target::written(word, context)))
}

fn query(targets: &[Target<'_>], status: &str) -> Value {
    let fields: String = targets
        .iter()
        .enumerate()
        .map(|(i, t)| format!("r{i}:{} ", t.query(status)))
        .collect();
    json!({ "query": format!("{{{fields}}}") })
}

pub(crate) fn request(targets: &[Target<'_>]) -> Option<Request> {
    (!targets.is_empty()).then(|| post_request(format!("{API}/graphql"), &query(targets, STATUS)))
}

fn ask(session: &Session<'_>, targets: &[Target<'_>], context: &str) -> Vec<Shown> {
    let none = || vec![None; targets.len()];
    if targets.is_empty() || !session.fits(1) {
        return none();
    }
    let send = |status: &str| graphql(session, &query(targets, status));
    let answer = match send(STATUS) {
        Ok(Some(answer)) if refuses_status(&answer) => {
            session.grant(1);
            send("")
        }
        answer => answer,
    };
    let Ok(Some(answer)) = answer else {
        return none();
    };
    (0..targets.len())
        .map(|i| {
            let item = answer.pointer(&format!("/data/r{i}/item"))?;
            let home = item.get("repository")?;
            let own = home["nameWithOwner"]
                .as_str()?
                .eq_ignore_ascii_case(context);
            (own || home["visibility"] == "PUBLIC")
                .then(|| title(item))
                .flatten()
        })
        .collect()
}

pub(crate) fn titled(
    mut resolved: Resolved,
    named: &[Target<'_>],
    session: &Session<'_>,
    clock: &dyn Clock,
    start: u64,
) -> Resolved {
    let limits = Limits::default();
    let context = resolved.cost().map(|c| c.context.clone());
    let context = context.as_deref().unwrap_or_default();
    let mut bodies = resolved.titled_bodies_mut();
    let links: Vec<Link> = bodies
        .iter()
        .flat_map(|b| listed(&b.html, limits.max_nesting))
        .collect();
    if links.is_empty() && named.is_empty() {
        return resolved;
    }
    let calls = session.calls.get();
    let first = ask(session, named, context);
    let targets = distinct(links.iter().filter_map(|link| Target::parse(link, context)));
    let missed: Vec<Target<'_>> = targets
        .into_iter()
        .filter(|target| !named.contains(target))
        .collect();
    let late = ask(session, &missed, context);
    let known: Vec<(&Target<'_>, Shown)> = named
        .iter()
        .chain(&missed)
        .zip(first.into_iter().chain(late))
        .collect();
    let mut plain = Vec::new();
    for body in &mut bodies {
        let (html, untitled) = expand(&body.html, limits.max_nesting, |link| {
            let target = Target::parse(link, context)?;
            let (_, shown) = known.iter().find(|(t, _)| **t == target)?;
            let (state, html) = shown.clone()?;
            Some(Title {
                state,
                html,
                shorthand: target.shorthand(context, &link.text),
            })
        });
        body.html = html;
        plain.extend(untitled);
    }
    if let Some(cost) = resolved.cost_mut() {
        cost.calls += session.calls.get() - calls;
        cost.ms = clock.millis().saturating_sub(start);
        cost.warnings.extend(plain.into_iter().map(|link| Note {
            code: WarningCode::ReferenceTitleUnknown,
            element: link.text,
        }));
        cost.warnings.sort();
        cost.warnings.dedup();
    }
    resolved
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Fetch, FetchError, Instant, NoCache, Policy, Rate, Request, Response};
    use std::cell::RefCell;

    struct Titles(RefCell<Vec<String>>, Value);

    impl Fetch for Titles {
        fn fetch(&self, request: &Request) -> Result<Response, FetchError> {
            let body: Value = serde_json::from_slice(request.body.as_deref().unwrap()).unwrap();
            let query = body["query"].as_str().unwrap();
            let asked = query.matches("item:").count();
            self.0.borrow_mut().push(query.to_string());
            let item = json!({ "item": {
                "__typename": "Issue",
                "titleHTML": "T",
                "state": "OPEN",
                "repository": self.1,
            } });
            let data: serde_json::Map<String, Value> = (0..asked)
                .map(|i| (format!("r{i}"), item.clone()))
                .collect();
            Ok(Response {
                status: 200,
                body: json!({ "data": data }).to_string().into_bytes(),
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

    fn list(numbers: std::ops::RangeInclusive<usize>) -> String {
        let items: String = numbers
            .map(|n| format!("<li><a class=\"issue-link js-issue-link\" href=\"https://github.com/o/r/issues/{n}\">#{n}</a></li>"))
            .collect();
        format!("<ul>{items}</ul>")
    }

    fn resolved(value: Value) -> (Resolved, Vec<usize>) {
        held_in("o/r", "PUBLIC", value)
    }

    fn held_in(name: &str, visibility: &str, value: Value) -> (Resolved, Vec<usize>) {
        let home = json!({ "nameWithOwner": name, "visibility": visibility });
        let fetch = Titles(RefCell::default(), home);
        let session = Session::new(&fetch, &NoCache, Policy::Spec);
        let parsed = Resolved::parse(value.to_string().as_bytes()).unwrap();
        let out = titled(parsed, &[], &session, &Epoch, 0);
        let sent = fetch.0.into_inner();
        (
            out,
            sent.iter().map(|q| q.matches("item:").count()).collect(),
        )
    }

    fn cost() -> Value {
        json!({ "calls": 2, "ms": 0, "context": "o/r", "origin": "posted" })
    }

    #[test]
    fn a_draft_names_the_references_in_its_list_items() {
        for (markdown, found) in [
            ("See #1\n\n> #2", vec![]),
            ("- See #1, (#2) and #1.", vec!["o/r#1", "o/r#2"]),
            ("1. **#3**: _#4_\n   - [x] GH-5", vec!["o/r#3", "o/r#4", "o/r#5"]),
            ("- a/b_c.d#6 and O/R#7 and #7", vec!["a/b_c.d#6", "O/R#7"]),
            (
                "- https://github.com/a/b/pull/8#issuecomment-1\n- <https://github.com/a/b/issues/9>",
                vec!["a/b#8", "a/b#9"],
            ),
            (
                "- https://github.com/a/b/discussions/10?sort=new",
                vec!["discussion a/b#10"],
            ),
            (
                "- `#11` [#12](https://a.b) a#13 #x #-14 don&#39;t https://a.b/c/d/issues/15",
                vec![],
            ),
            ("- a\n\n  ```\n  #16\n  ```\n\n<!--\n- #17\n-->", vec![]),
        ] {
            let targets: Vec<String> = named(markdown, "o/r")
                .iter()
                .map(|t| {
                    let kind = if t.discussion { "discussion " } else { "" };
                    format!("{kind}{}/{}#{}", t.owner, t.name, t.number)
                })
                .collect();
            assert_eq!(targets, found, "{markdown}");
        }
    }

    struct Draft(RefCell<Vec<Vec<String>>>, String);

    impl Fetch for Draft {
        fn fetch(&self, request: &Request) -> Result<Response, FetchError> {
            self.fetch_all(std::slice::from_ref(request)).remove(0)
        }

        fn fetch_all(&self, requests: &[Request]) -> Vec<Result<Response, FetchError>> {
            let titles = Titles(
                RefCell::default(),
                json!({ "nameWithOwner": "o/r", "visibility": "PUBLIC" }),
            );
            let mut sent = Vec::new();
            let answers = requests
                .iter()
                .map(|request| {
                    let path = request.url.strip_prefix(API).unwrap();
                    if path == "/graphql" {
                        let answer = titles.fetch(request);
                        let query = titles.0.borrow_mut().remove(0);
                        let numbers = query.split("(number:").skip(1);
                        sent.extend(numbers.map(|n| n.split(')').next().unwrap().to_string()));
                        return answer;
                    }
                    sent.push(path.to_string());
                    Ok(Response {
                        status: 200,
                        body: self.1.clone().into_bytes(),
                        rate: Rate::default(),
                    })
                })
                .collect();
            self.0.borrow_mut().push(sent);
            answers
        }
    }

    #[test]
    fn a_draft_asks_for_titles_in_its_first_batch_and_again_only_for_a_missed_one() {
        let discussion = list(2..=2).replace("issues", "discussions");
        let both = format!("{}{discussion}", list(1..=1));
        for (body, html, batches, calls) in [
            ("a", String::new(), vec![vec!["/markdown"]], 2),
            ("- #1", list(1..=1), vec![vec!["/markdown", "1"]], 3),
            (
                "- #1\n- #2",
                both,
                vec![vec!["/markdown", "1", "2"], vec!["2"]],
                4,
            ),
            ("- #1", String::new(), vec![vec!["/markdown", "1"]], 3),
        ] {
            let fetch = Draft(RefCell::default(), html.clone());
            let spec = json!({ "repo": "o/r", "body": body });
            let spec = crate::Spec::parse(spec.to_string().as_bytes()).unwrap();
            let out = crate::resolve(&spec, &fetch, &NoCache, &Epoch).unwrap();
            let mut sent = fetch.0.into_inner();
            assert_eq!(sent[0].remove(0), "/repos/o/r");
            assert_eq!(sent, batches, "{body}");
            assert_eq!(out.cost().unwrap().calls, calls, "{body}");
            let titled = out.bodies()[0].matches("issue-shorthand").count();
            assert_eq!(titled, html.matches("<li>").count(), "{body}");
            assert!(out.cost().unwrap().warnings.is_empty(), "{body}");
        }
    }

    #[test]
    fn one_request_names_a_hundred_targets_and_the_rest_warn() {
        for (last, asked) in [(100, 100), (103, 100)] {
            let twice = list(1..=last) + &list(1..=1);
            let (out, requests) = resolved(json!({
                "kind": "markdown",
                "body": { "html": twice, "origin": "posted" },
                "resolve": cost(),
            }));
            assert_eq!(requests, [asked]);
            let cost = out.cost().unwrap();
            assert_eq!(cost.calls, 3);
            let plain: Vec<&str> = cost.warnings.iter().map(|w| w.element.as_str()).collect();
            let past: Vec<String> = (101..=last).map(|n| format!("#{n}")).collect();
            assert_eq!(plain, past);
        }
    }

    #[test]
    fn a_title_held_in_another_repository_needs_a_public_one() {
        for (name, visibility, shown) in [
            ("O/r", "PRIVATE", true),
            ("o/moved", "PUBLIC", true),
            ("o/moved", "INTERNAL", false),
            ("o/moved", "PRIVATE", false),
        ] {
            let (out, _) = held_in(
                name,
                visibility,
                json!({
                    "kind": "markdown",
                    "body": { "html": list(1..=1), "origin": "posted" },
                    "resolve": cost(),
                }),
            );
            let at = format!("{visibility} {name}");
            let title = ">T<span class=\"issue-shorthand\">";
            assert_eq!(out.bodies()[0].contains(title), shown, "{at}");
            assert_eq!(out.cost().unwrap().warnings.is_empty(), shown, "{at}");
        }
    }

    #[test]
    fn a_discussion_of_an_organization_takes_its_repository_from_the_text() {
        for (text, repo) in [("a/b#7", ("a", "b")), ("#7", ("o", "r"))] {
            let fetch = Titles(RefCell::default(), Value::Null);
            let session = Session::new(&fetch, &NoCache, Policy::Spec);
            let link = format!("<a class=\"issue-link js-issue-link\" href=\"https://github.com/orgs/a/discussions/7\">{text}</a>");
            let body = json!({
                "kind": "markdown",
                "body": { "html": format!("<ul><li>{link}</li></ul>"), "origin": "posted" },
                "resolve": cost(),
            });
            let parsed = Resolved::parse(body.to_string().as_bytes()).unwrap();
            titled(parsed, &[], &session, &Epoch, 0);
            let (owner, name) = repo;
            let asked =
                format!("repository(owner:\"{owner}\",name:\"{name}\"){{item:discussion(number:7)");
            let sent = fetch.0.into_inner();
            assert!(sent[0].contains(&asked), "{text}: {}", sent[0]);
        }
    }

    struct Refusing(Titles, &'static str);

    impl Fetch for Refusing {
        fn fetch(&self, request: &Request) -> Result<Response, FetchError> {
            let answer = self.0.fetch(request)?;
            let query = String::from_utf8(request.body.clone().unwrap()).unwrap();
            if !query.contains(self.1) {
                return Ok(answer);
            }
            let error = json!({
                "path": ["query", "r0", "item", "... on Issue", self.1],
                "extensions": { "code": "undefinedField", "typeName": "Issue", "fieldName": self.1 },
                "message": format!("Field '{}' doesn't exist on type 'Issue'", self.1),
            });
            Ok(Response {
                body: json!({ "errors": [error] }).to_string().into_bytes(),
                ..answer
            })
        }
    }

    #[test]
    fn a_query_refused_for_the_status_goes_out_once_more_without_it() {
        for (field, sent, titled_links) in [("status", 2, 1), ("stateReason", 1, 0)] {
            let home = json!({ "nameWithOwner": "o/r", "visibility": "PUBLIC" });
            let fetch = Refusing(Titles(RefCell::default(), home), field);
            let policy = Policy::Link {
                cap: 1,
                clock: &Epoch,
            };
            let session = Session::new(&fetch, &NoCache, policy);
            let body = json!({
                "kind": "markdown",
                "body": { "html": list(1..=1), "origin": "posted" },
                "resolve": cost(),
            });
            let parsed = Resolved::parse(body.to_string().as_bytes()).unwrap();
            let out = titled(parsed, &[], &session, &Epoch, 0);
            assert_eq!(fetch.0 .0.borrow().len(), sent, "{field}");
            let drawn = out.bodies()[0].matches("octicon-issue-opened").count();
            assert_eq!(drawn, titled_links, "{field}");
            let cost = out.cost().unwrap();
            assert_eq!(cost.calls as usize, 2 + sent, "{field}");
            assert_eq!(cost.warnings.len(), 1 - titled_links, "{field}");
        }
    }

    #[test]
    fn a_review_keeps_its_summary_plain_and_titles_its_comments() {
        let author = json!({ "login": "octo" });
        let at = "2026-12-02T00:00:00Z";
        let html = |n| json!({ "html": list(n..=n), "origin": "posted" });
        let (out, requests) = resolved(json!({
            "kind": "review",
            "event": "COMMENT",
            "author": author,
            "reviewerIsAuthor": false,
            "createdAt": at,
            "now": at,
            "body": html(1),
            "threads": [{
                "path": "a.rs",
                "body": html(2),
                "replies": [{ "author": author, "createdAt": at, "body": html(3) }],
            }],
            "resolve": cost(),
        }));
        assert_eq!(requests, [2]);
        let titled: Vec<bool> = out
            .bodies()
            .iter()
            .map(|b| b.contains("issue-shorthand"))
            .collect();
        assert_eq!(titled, [false, true, true]);
        assert!(out.cost().unwrap().warnings.is_empty());
    }

    #[test]
    fn an_issue_takes_the_icon_of_its_status_and_reason() {
        let issue = |state, reason, name, key| {
            json!({
                "__typename": "Issue",
                "state": state,
                "stateReason": reason,
                "status": { "name": name, "category": { "key": key } },
            })
        };
        for (item, want) in [
            (issue("OPEN", None, "Backlog", "backlog"), State::IssueOpen),
            (issue("OPEN", None, "Draft", "backlog"), State::IssueDraft),
            (issue("OPEN", None, "Todo", "planned"), State::IssueTodo),
            (
                issue("OPEN", Some("REOPENED"), "In progress", "started"),
                State::IssueInProgress,
            ),
            (
                issue("OPEN", None, "In review", "started"),
                State::IssueInReview,
            ),
            (
                issue("CLOSED", Some("COMPLETED"), "Done", "completed"),
                State::IssueCompleted,
            ),
            (
                issue("CLOSED", Some("NOT_PLANNED"), "Not planned", "not_planned"),
                State::IssueSkipped,
            ),
            (
                issue("CLOSED", Some("DUPLICATE"), "Duplicate", "duplicate"),
                State::IssueSkipped,
            ),
        ] {
            assert_eq!(state(&item), Some(want), "{item}");
        }
    }
}
