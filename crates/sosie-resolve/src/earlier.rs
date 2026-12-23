use crate::model::{Author, Html, Note, Origin, Reactions, Reply, RowKind, Thread, ThreadLabel};
use crate::review::{
    draw, parse_patch, place, start_of, threads, Base, Comment, File, Hunk, Misplaced, Placed,
    PostedAuthor, Pull, COPILOT,
};
use crate::{body_html, parse_json, string, Answer, ResolveError, Session, API};
use serde_json::{json, Value};
use sosie_core::github::comment::badges;
use sosie_core::github::{Reaction, WarningCode};
use std::collections::{BTreeMap, HashMap};

const THREADS: &str = "query($owner:String!,$name:String!,$number:Int!,$after:String){repository(owner:$owner,name:$name){pullRequest(number:$number){reviewThreads(first:100,after:$after){pageInfo{hasNextPage endCursor}nodes{isResolved isCollapsed comments(first:100){nodes{databaseId lastEditedAt}}}}}}}";
const REACTIONS: &str = "query($id:ID!){node(id:$id){...on PullRequestReview{lastEditedAt reactionGroups{content reactors{totalCount}}}}}";

const EDITOR: &str = "query($id:ID!){node(id:$id){...on IssueComment{editor{login}}}}";

pub(crate) fn graphql(session: &Session<'_>, query: &Value) -> Result<Option<Value>, ResolveError> {
    let url = format!("{API}/graphql");
    let answer = match session.post(url.clone(), query) {
        Ok(answer) => answer,
        Err(ResolveError::Answered { .. } | ResolveError::Status { .. }) => return Ok(None),
        Err(ResolveError::Fetch(e)) if ["fetch-refused", "fetch-failed"].contains(&e.code) => {
            return Ok(None)
        }
        Err(e) => return Err(e),
    };
    Ok(parse_json(&answer.body, url).ok())
}

fn edited(node: &Value) -> bool {
    !matches!(node.get("lastEditedAt"), None | Some(Value::Null))
}

pub(crate) fn comment_editor(
    session: &Session<'_>,
    node_id: &str,
) -> Result<Option<String>, ResolveError> {
    if !session.fits(1) {
        return Ok(None);
    }
    let query = json!({ "query": EDITOR, "variables": { "id": node_id } });
    let answer = match graphql(session, &query) {
        Err(ResolveError::Fetch(e)) if e.code == "fetch-timeout" => return Ok(None),
        answer => answer?,
    };
    Ok(answer.and_then(|v| {
        v.pointer("/data/node/editor/login")
            .and_then(Value::as_str)
            .map(str::to_string)
    }))
}

pub(crate) fn review_reactions(
    session: &Session<'_>,
    node_id: &str,
) -> Result<Option<(Reactions, bool)>, ResolveError> {
    if !session.fits(1) {
        return Ok(None);
    }
    let query = json!({ "query": REACTIONS, "variables": { "id": node_id } });
    let Some(v) = graphql(session, &query)? else {
        return Ok(None);
    };
    let Some(node) = v.pointer("/data/node") else {
        return Ok(None);
    };
    let Some(groups) = node["reactionGroups"].as_array() else {
        return Ok(None);
    };
    let mut out = sosie_core::github::Reactions::NONE;
    for g in groups {
        let content = g["content"].as_str();
        let count = g.pointer("/reactors/totalCount").and_then(Value::as_u64);
        let (Some(content), Some(count)) = (content, count) else {
            return Ok(None);
        };
        let Some(r) = Reaction::ALL
            .into_iter()
            .find(|r| content_name(*r) == content)
        else {
            continue;
        };
        out = out.with(r, u32::try_from(count).unwrap_or(u32::MAX));
    }
    Ok(Some((Reactions(out), edited(node))))
}

fn content_name(r: Reaction) -> &'static str {
    match r {
        Reaction::ThumbsUp => "THUMBS_UP",
        Reaction::ThumbsDown => "THUMBS_DOWN",
        Reaction::Laugh => "LAUGH",
        Reaction::Hooray => "HOORAY",
        Reaction::Confused => "CONFUSED",
        Reaction::Heart => "HEART",
        Reaction::Rocket => "ROCKET",
        Reaction::Eyes => "EYES",
    }
}

fn commits<'a>(list: &[&Earlier<'a>], lines_only: bool) -> Vec<&'a str> {
    let mut out: Vec<&'a str> = Vec::new();
    for e in list {
        let wanted = !lines_only || e.comment.target.line.is_some();
        if wanted && !out.contains(&e.commit) {
            out.push(e.commit);
        }
    }
    out
}

pub(crate) struct Later {
    pub id: u64,
    pub author: PostedAuthor,
    pub body: String,
    pub reactions: Reactions,
}

pub(crate) struct Earlier<'a> {
    pub id: u64,
    pub comment: Comment<'a>,
    pub hunk: &'a str,
    pub commit: &'a str,
    pub line: Option<u32>,
    pub start_line: Option<u32>,
    pub replies: Vec<Later>,
}

#[derive(Clone)]
struct State {
    resolved: bool,
    collapsed: bool,
    edited: Vec<u64>,
}

fn states(
    session: &Session<'_>,
    repo: &str,
    pr: u64,
    ids: &[u64],
    floor: u32,
) -> Result<Option<HashMap<u64, State>>, ResolveError> {
    let Some((owner, name)) = repo.split_once('/') else {
        return Ok(None);
    };
    let mut out = HashMap::new();
    let mut after = Value::Null;
    loop {
        if !session.fits(1 + floor) {
            return Ok(None);
        }
        let query = json!({
            "query": THREADS,
            "variables": { "owner": owner, "name": name, "number": pr, "after": after },
        });
        let Some(v) = graphql(session, &query)? else {
            return Ok(None);
        };
        let Some(threads) = v.pointer("/data/repository/pullRequest/reviewThreads") else {
            return Ok(None);
        };
        for node in threads["nodes"].as_array().into_iter().flatten() {
            let Some(id) = node
                .pointer("/comments/nodes/0/databaseId")
                .and_then(Value::as_u64)
            else {
                continue;
            };
            if ids.contains(&id) {
                out.insert(
                    id,
                    State {
                        resolved: node["isResolved"].as_bool() == Some(true),
                        collapsed: node["isCollapsed"].as_bool() == Some(true),
                        edited: node
                            .pointer("/comments/nodes")
                            .and_then(Value::as_array)
                            .into_iter()
                            .flatten()
                            .filter(|c| edited(c))
                            .filter_map(|c| c["databaseId"].as_u64())
                            .collect(),
                    },
                );
            }
        }
        let next = threads
            .pointer("/pageInfo/hasNextPage")
            .and_then(Value::as_bool);
        if ids.iter().all(|id| out.contains_key(id)) || next != Some(true) {
            return Ok(Some(out));
        }
        after = threads
            .pointer("/pageInfo/endCursor")
            .cloned()
            .unwrap_or(Value::Null);
    }
}

struct Compared {
    base: Option<String>,
    files: BTreeMap<String, File>,
}

fn compare(
    session: &Session<'_>,
    repo: &str,
    pull: &Pull,
    commit: &str,
    later: u32,
) -> Result<Compared, ResolveError> {
    let url = format!("{API}/repos/{repo}/compare/{}...{commit}", pull.base);
    session.leaves(&url, later)?;
    let v = match session.json(url.clone()) {
        Ok(v) => v,
        Err(ResolveError::Answered {
            answer: Answer::NotFoundOrPrivate,
            ..
        }) => {
            return Ok(Compared {
                base: None,
                files: BTreeMap::new(),
            })
        }
        Err(e) => return Err(e),
    };
    let base = Some(string(&v, &["merge_base_commit", "sha"], &url)?);
    let mut files = BTreeMap::new();
    for f in v["files"].as_array().into_iter().flatten() {
        let text = |k: &str| f.get(k).and_then(Value::as_str).map(str::to_string);
        if let Some(name) = text("filename") {
            files.insert(
                name,
                File {
                    patch: text("patch"),
                    previous: text("previous_filename"),
                },
            );
        }
    }
    Ok(Compared { base, files })
}

fn prefix_of(short: &Hunk, long: &Hunk) -> bool {
    short.header == long.header
        && short.rows.len() <= long.rows.len()
        && short.rows.iter().zip(&long.rows).all(|(a, b)| a == b)
}

fn counts(header: &str) -> Option<(u32, u32)> {
    let rest = header.strip_prefix("@@ -")?;
    let (old, rest) = rest.split_once(" +")?;
    let (new, _) = rest.split_once(" @@")?;
    let len = |s: &str| s.split_once(',').map_or(Some(1), |(_, n)| n.parse().ok());
    Some((len(old)?, len(new)?))
}

fn cut_in_a_block(hunk: &Hunk) -> bool {
    let Some(last) = hunk.rows.last() else {
        return false;
    };
    let Some((old, new)) = counts(&hunk.header) else {
        return false;
    };
    let left = hunk.rows.iter().filter(|r| r.left.is_some()).count() as u32;
    let right = hunk.rows.iter().filter(|r| r.right.is_some()).count() as u32;
    matches!(last.kind, RowKind::Addition | RowKind::Deletion) && (left < old || right < new)
}

fn patch_of(e: &Earlier<'_>, compared: Option<&Compared>, warnings: &mut Vec<Note>) -> File {
    let path = e.comment.target.path;
    let known = compared.and_then(|c| c.files.get(path));
    let previous = known.and_then(|f| f.previous.clone());
    let short = parse_patch(e.hunk);
    let whole = known.and_then(|f| f.patch.as_deref()).filter(|patch| {
        short
            .first()
            .is_some_and(|s| parse_patch(patch).iter().any(|h| prefix_of(s, h)))
    });
    let patch = match whole {
        Some(patch) => patch.to_string(),
        None => {
            if short.first().is_some_and(cut_in_a_block) {
                warnings.push(Note {
                    code: WarningCode::OutdatedHunkPartial,
                    element: path.to_string(),
                });
            }
            e.hunk.to_string()
        }
    };
    File {
        patch: Some(patch),
        previous,
    }
}

fn label(state: Option<State>, outdated: bool) -> Option<ThreadLabel> {
    match state {
        Some(State { resolved: true, .. }) => Some(ThreadLabel::Resolved),
        _ if outdated => Some(ThreadLabel::Outdated),
        _ => None,
    }
}

fn reply_author(
    session: &Session<'_>,
    a: &PostedAuthor,
    pull_author: &str,
    avatars: &mut HashMap<String, String>,
    warnings: &mut Vec<Note>,
) -> Result<Author, ResolveError> {
    if a.association.is_none() {
        warnings.push(Note {
            code: WarningCode::AuthorAssociationUnknown,
            element: "badge".to_string(),
        });
    }
    let copilot = a.bot && a.login == COPILOT;
    if copilot {
        warnings.push(Note {
            code: WarningCode::HeaderSpecialUnsupported,
            element: "header".to_string(),
        });
    }
    let avatar = match &a.avatar_url {
        Some(url) => match avatars.get(url) {
            Some(bytes) => Some(bytes.clone()),
            None => {
                let bytes = crate::avatar(session, url)?;
                avatars.insert(url.clone(), bytes.clone());
                Some(bytes)
            }
        },
        None => None,
    };
    Ok(Author {
        login: a.login.clone(),
        avatar,
        badges: if copilot {
            Vec::new()
        } else {
            badges(
                a.association.as_deref().unwrap_or("NONE"),
                a.bot,
                a.login.eq_ignore_ascii_case(pull_author),
            )
        },
    })
}

fn reply_calls(earlier: &[&Earlier<'_>]) -> u32 {
    let mut urls: Vec<&str> = Vec::new();
    let mut calls = 0;
    for e in earlier {
        calls += 1 + e.replies.len() as u32;
        for r in &e.replies {
            if let Some(url) = r.author.avatar_url.as_deref() {
                if !urls.contains(&url) {
                    urls.push(url);
                    calls += 1;
                }
            }
        }
    }
    calls
}

pub(crate) enum Diff<'f> {
    Original,
    Head(Misplaced<'f>),
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn earlier_threads(
    session: &Session<'_>,
    repo: &str,
    pr: u64,
    pull: &Pull,
    earlier: &[Earlier<'_>],
    opened: bool,
    tail: u32,
    warnings: &mut Vec<Note>,
    diff: Diff<'_>,
) -> Result<Vec<Thread>, ResolveError> {
    let ids: Vec<u64> = earlier.iter().map(|e| e.id).collect();
    let all: Vec<&Earlier<'_>> = earlier.iter().collect();
    let first = match diff {
        Diff::Head(_) => 1,
        Diff::Original => commits(&all, true).len() as u32,
    };
    let states = states(session, repo, pr, &ids, first + reply_calls(&all) + tail)?;
    let state = |id: u64| states.as_ref().and_then(|s| s.get(&id).cloned());
    for e in earlier {
        if state(e.id).is_none() {
            warnings.push(Note {
                code: WarningCode::ThreadStateUnknown,
                element: e.comment.target.path.to_string(),
            });
        }
    }
    let open: Vec<&Earlier<'_>> = earlier
        .iter()
        .filter(|e| opened || !state(e.id).is_some_and(|s| s.collapsed))
        .collect();
    let later = reply_calls(&open) + tail;
    let mut drawn: HashMap<u64, Thread> = HashMap::new();
    match diff {
        Diff::Head(misplaced) if !open.is_empty() => {
            let comments: Vec<&Comment<'_>> = open.iter().map(|e| &e.comment).collect();
            let threads = threads(
                session,
                repo,
                pr,
                pull,
                &pull.head,
                &comments,
                later - open.len() as u32,
                None,
                &|i, err| misplaced(open[i].id, err),
                warnings,
            )?;
            drawn.extend(open.iter().map(|e| e.id).zip(threads));
        }
        Diff::Head(_) => {}
        Diff::Original => {
            let needed = commits(&open, true);
            let mut compared: HashMap<&str, Compared> = HashMap::new();
            for (k, commit) in needed.iter().enumerate() {
                let rest = (needed.len() - k - 1) as u32 + later;
                compared.insert(commit, compare(session, repo, pull, commit, rest)?);
            }
            let maps: Vec<BTreeMap<String, File>> = open
                .iter()
                .map(|e| {
                    let file = patch_of(e, compared.get(e.commit), warnings);
                    BTreeMap::from([(e.comment.target.path.to_string(), file)])
                })
                .collect();
            let groups = commits(&open, false);
            let mut rest_groups: Vec<&Earlier<'_>> = open.clone();
            for commit in groups {
                let members: Vec<usize> = (0..open.len())
                    .filter(|&i| open[i].commit == commit)
                    .collect();
                rest_groups.retain(|e| e.commit != commit);
                let placed =
                    members
                        .iter()
                        .map(|&i| {
                            let e = open[i];
                            let (placement, hunks) = place(pr, &maps[i], &e.comment.target)
                                .map_err(|err| ResolveError::Answer {
                                    url: format!("{API}/repos/{repo}/pulls/comments/{}", e.id),
                                    reason: format!(
                                    "the comment's diff_hunk does not hold its original line: {err}"
                                ),
                                })?;
                            let first = match start_of(&placement) {
                                Some(_) => e.start_line.or(e.line),
                                None => None,
                            };
                            Ok(Placed {
                                comment: &e.comment,
                                placement,
                                hunks,
                                files: &maps[i],
                                first,
                            })
                        })
                        .collect::<Result<Vec<_>, ResolveError>>()?;
                let replies = members.iter().map(|&i| open[i]).collect::<Vec<_>>();
                let after =
                    reply_calls(&replies) - members.len() as u32 + reply_calls(&rest_groups) + tail;
                let base = compared.get(commit).and_then(|c| c.base.clone());
                let threads = draw(
                    session,
                    repo,
                    &placed,
                    commit,
                    Base::Known(base),
                    after,
                    None,
                    warnings,
                )?;
                for (&i, thread) in members.iter().zip(threads) {
                    drawn.insert(open[i].id, thread);
                }
            }
        }
    }
    let stale = matches!(diff, Diff::Original);
    let mut avatars: HashMap<String, String> = HashMap::new();
    let mut left: u32 = reply_calls(&open) - open.len() as u32;
    let mut out = Vec::with_capacity(earlier.len());
    for e in earlier {
        let state = state(e.id);
        let edits = state.as_ref().map(|s| s.edited.clone()).unwrap_or_default();
        let label = label(state, stale && e.line.is_none());
        let Some(mut thread) = drawn.remove(&e.id) else {
            out.push(Thread {
                path: e.comment.target.path.to_string(),
                label,
                collapsed: true,
                rows: Vec::new(),
                range: None,
                body: Html {
                    html: String::new(),
                    origin: Origin::MarkdownEndpoint,
                },
                suggestions: Vec::new(),
                replies: Vec::new(),
                reactions: Reactions::default(),
                edited: false,
            });
            continue;
        };
        thread.label = label;
        thread.edited = edits.contains(&e.id);
        for r in &e.replies {
            left = left.saturating_sub(1);
            let html = body_html(session, repo, &r.body, warnings, left + tail)?;
            let author = reply_author(session, &r.author, &pull.author, &mut avatars, warnings)?;
            thread.replies.push(Reply {
                author,
                created_at: r.author.submitted_at.clone(),
                body: Html {
                    html,
                    origin: Origin::MarkdownEndpoint,
                },
                reactions: r.reactions,
                edited: edits.contains(&r.id),
            });
        }
        out.push(thread);
    }
    Ok(out)
}
