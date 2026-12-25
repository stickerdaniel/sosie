use crate::earlier::{earlier_threads, Diff, Earlier};
use crate::model::{
    object, strict, Author, DiffRow, Event, Html, ModelError, Note, Origin, Range,
    ReviewCommentSurface, ReviewSurface, RowKind, Side, SuggestionRow, Thread,
};
use crate::{
    avatar_request, body_html, check_preview, check_repo, cost, get_request, markdown_request,
    person, person_request, string, Accept, Person, Preview, Request, ResolveError, Session, API,
    MAX_SPEC_BYTES,
};
use base64::engine::general_purpose::STANDARD;
use base64::Engine;
use serde::Deserialize;
use serde_json::{Map, Value};
use sosie_core::github::code::{self, Run};
use sosie_core::github::comment::badges;
use sosie_core::github::marks::{
    diff_pairs, marks_approximate, suggestion_pairs, word_marks, Ranges,
};
use sosie_core::github::markup::{self, Root};
use sosie_core::github::WarningCode;
use sosie_core::Limits;
use std::collections::{BTreeMap, HashMap};

pub const MAX_BLOCKS: usize = 50;
pub const MAX_CALL_BYTES: usize = 256 << 10;
pub const MAX_ANSWER_BYTES: usize = 8 << 20;
const BLOCK_END: &str = "</pre>";
const SENTINEL: &str = "fn sentinel() -> u8 {\n    0\n}";
const FILE_PAGE: usize = 100;
const FILE_PAGES: usize = 30;

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LineComment {
    pub path: String,
    pub body: String,
    pub line: u32,
    #[serde(default)]
    pub side: Option<Side>,
    #[serde(default)]
    pub start_line: Option<u32>,
    #[serde(default)]
    pub start_side: Option<Side>,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ReviewSpec {
    pub repo: String,
    pub pr: u64,
    pub commit_id: String,
    pub event: Event,
    #[serde(default)]
    pub body: String,
    #[serde(default)]
    pub comments: Vec<LineComment>,
    #[serde(default)]
    pub preview: Preview,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SubjectType {
    Line,
    File,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ReviewCommentSpec {
    pub repo: String,
    pub pr: u64,
    pub commit_id: String,
    pub path: String,
    pub body: String,
    #[serde(default)]
    pub line: Option<u32>,
    #[serde(default)]
    pub side: Option<Side>,
    #[serde(default)]
    pub start_line: Option<u32>,
    #[serde(default)]
    pub start_side: Option<Side>,
    #[serde(default)]
    pub subject_type: Option<SubjectType>,
    #[serde(default)]
    pub preview: Preview,
}

fn refused(code: &'static str, reason: impl Into<String>) -> ResolveError {
    ResolveError::Refused {
        code,
        reason: reason.into(),
    }
}

fn invalid(why: impl Into<String>) -> ResolveError {
    ResolveError::Spec(ModelError::Invalid(why.into()))
}

pub(crate) fn check_commit(commit: &str) -> Result<(), ResolveError> {
    let hex = commit.len() == 40
        && commit
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b));
    if hex {
        Ok(())
    } else {
        Err(invalid(format!(
            "commit_id {commit:?} is not a 40-character lowercase hex SHA"
        )))
    }
}

fn check_common(repo: &str, pr: u64, commit: &str, preview: &Preview) -> Result<(), ResolveError> {
    check_repo(repo).map_err(ResolveError::Spec)?;
    if pr == 0 {
        return Err(invalid("pr must be 1 or more"));
    }
    check_commit(commit)?;
    check_preview(preview).map_err(ResolveError::Spec)
}

fn check_line(field: &str, line: Option<u32>) -> Result<(), ResolveError> {
    if line == Some(0) {
        return Err(invalid(format!("{field} must be 1 or more")));
    }
    Ok(())
}

pub(crate) fn parse_review(map: Map<String, Value>) -> Result<ReviewSpec, ResolveError> {
    match map.get("event") {
        None | Some(Value::Null) => {
            return Err(refused(
                "pending-review-unsupported",
                "a review without event stays pending on GitHub; set event to COMMENT, APPROVE or REQUEST_CHANGES",
            ))
        }
        Some(Value::String(e)) if e.is_empty() => {
            return Err(refused(
                "pending-review-unsupported",
                "an empty event creates a pending review on GitHub; set event to COMMENT, APPROVE or REQUEST_CHANGES",
            ))
        }
        _ => {}
    }
    let spec: ReviewSpec = strict(map).map_err(ResolveError::Spec)?;
    check_common(&spec.repo, spec.pr, &spec.commit_id, &spec.preview)?;
    for (i, c) in spec.comments.iter().enumerate() {
        check_line(&format!("comments[{i}].line"), Some(c.line))?;
        check_line(&format!("comments[{i}].start_line"), c.start_line)?;
    }
    Ok(spec)
}

pub(crate) fn parse_review_comment(
    map: Map<String, Value>,
) -> Result<ReviewCommentSpec, ResolveError> {
    if map.contains_key("in_reply_to") {
        return Err(refused(
            "reply-unsupported",
            "sosie draws a new thread; a reply through in_reply_to joins a thread sosie cannot see",
        ));
    }
    let spec: ReviewCommentSpec = strict(map).map_err(ResolveError::Spec)?;
    check_review_comment(&spec)?;
    Ok(spec)
}

pub(crate) fn check_review_comment(spec: &ReviewCommentSpec) -> Result<(), ResolveError> {
    check_common(&spec.repo, spec.pr, &spec.commit_id, &spec.preview)?;
    check_line("line", spec.line)?;
    check_line("start_line", spec.start_line)?;
    match (spec.subject_type, spec.line) {
        (Some(SubjectType::File), Some(_)) => {
            return Err(invalid("a comment with subject_type file takes no line"))
        }
        (Some(SubjectType::File), None) if spec.start_line.is_some() => {
            return Err(invalid(
                "a comment with subject_type file takes no start_line",
            ))
        }
        (Some(SubjectType::Line) | None, None) => {
            return Err(invalid(
                "a line comment needs line; use subject_type file for a file comment",
            ))
        }
        _ => {}
    }
    Ok(())
}

pub(crate) enum Shape {
    Comment,
    Review(Map<String, Value>),
    ReviewComment(Map<String, Value>),
}

pub(crate) fn shape(bytes: &[u8]) -> Result<Shape, ResolveError> {
    let map = object(bytes, MAX_SPEC_BYTES).map_err(ResolveError::Spec)?;
    if !map.contains_key("pr") {
        return Ok(Shape::Comment);
    }
    let single = ["path", "subject_type", "in_reply_to", "line"]
        .iter()
        .any(|k| map.contains_key(*k));
    Ok(if single {
        Shape::ReviewComment(map)
    } else {
        Shape::Review(map)
    })
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct PatchRow {
    pub kind: RowKind,
    pub left: Option<u32>,
    pub right: Option<u32>,
    pub text: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Hunk {
    pub header: String,
    pub rows: Vec<PatchRow>,
}

fn hunk_start(line: &str) -> Option<(u32, u32)> {
    let rest = line.strip_prefix("@@ -")?;
    let (old, rest) = rest.split_once(" +")?;
    let (new, _) = rest.split_once(" @@")?;
    let first = |s: &str| s.split(',').next()?.parse().ok();
    Some((first(old)?, first(new)?))
}

pub(crate) fn parse_patch(patch: &str) -> Vec<Hunk> {
    let mut hunks: Vec<Hunk> = Vec::new();
    let (mut old, mut new) = (0u32, 0u32);
    for raw in patch.split('\n') {
        if let Some((o, n)) = hunk_start(raw) {
            old = o;
            new = n;
            hunks.push(Hunk {
                header: raw.trim_end_matches('\r').to_string(),
                rows: Vec::new(),
            });
            continue;
        }
        let Some(hunk) = hunks.last_mut() else {
            continue;
        };
        if raw.starts_with('\\') {
            continue;
        }
        let text = raw
            .get(1..)
            .unwrap_or("")
            .trim_end_matches('\r')
            .to_string();
        let row = match raw.as_bytes().first() {
            Some(b'+') => {
                new += 1;
                PatchRow {
                    kind: RowKind::Addition,
                    left: None,
                    right: Some(new - 1),
                    text,
                }
            }
            Some(b'-') => {
                old += 1;
                PatchRow {
                    kind: RowKind::Deletion,
                    left: Some(old - 1),
                    right: None,
                    text,
                }
            }
            Some(b' ') => {
                old += 1;
                new += 1;
                PatchRow {
                    kind: RowKind::Context,
                    left: Some(old - 1),
                    right: Some(new - 1),
                    text,
                }
            }
            _ => continue,
        };
        hunk.rows.push(row);
    }
    hunks
}

fn on_side(row: &PatchRow, side: Side, line: u32) -> bool {
    match side {
        Side::Right => row.kind != RowKind::Deletion && row.right == Some(line),
        Side::Left => row.kind != RowKind::Addition && row.left == Some(line),
    }
}

pub(crate) fn locate(hunks: &[Hunk], side: Side, line: u32) -> Option<(usize, usize)> {
    hunks.iter().enumerate().find_map(|(h, hunk)| {
        hunk.rows
            .iter()
            .position(|r| on_side(r, side, line))
            .map(|i| (h, i))
    })
}

fn side_name(side: Side) -> &'static str {
    match side {
        Side::Left => "LEFT",
        Side::Right => "RIGHT",
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct File {
    pub patch: Option<String>,
    pub previous: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Placement {
    File,
    Line {
        hunk: usize,
        start: usize,
        end: usize,
        start_line: u32,
        range: Option<(Side, Side)>,
    },
}

pub(crate) struct Target<'a> {
    pub path: &'a str,
    pub line: Option<u32>,
    pub side: Option<Side>,
    pub start_line: Option<u32>,
    pub start_side: Option<Side>,
}

pub(crate) fn place(
    pr: u64,
    files: &BTreeMap<String, File>,
    t: &Target<'_>,
) -> Result<(Placement, Vec<Hunk>), ResolveError> {
    let file = files.get(t.path).ok_or_else(|| {
        refused(
            "path-outside-pull",
            format!(
                "{} is no changed file of pull request {pr}; give a path from its Files changed",
                t.path
            ),
        )
    })?;
    let Some(line) = t.line else {
        let hunks = file.patch.as_deref().map(parse_patch).unwrap_or_default();
        return Ok((Placement::File, hunks));
    };
    let patch = file.patch.as_deref().ok_or_else(|| {
        refused(
            "file-without-patch",
            format!(
                "{} has no patch (binary or too large), so a line comment cannot sit on it; make it a file comment with \"subject_type\": \"file\"",
                t.path
            ),
        )
    })?;
    let hunks = parse_patch(patch);
    let side = t.side.unwrap_or(Side::Right);
    let outside = |side: Side, line: u32| {
        refused(
            "line-outside-diff",
            format!(
                "{}:{line} ({}) is not in the diff, and GitHub refuses a comment there; take a line from a hunk: {}",
                t.path,
                side_name(side),
                hunks
                    .iter()
                    .map(|h| h.header.as_str())
                    .collect::<Vec<_>>()
                    .join(", ")
            ),
        )
    };
    let (h, end) = locate(&hunks, side, line).ok_or_else(|| outside(side, line))?;
    let start_side = t.start_side.unwrap_or(side);
    let start_line = t.start_line.unwrap_or(line);
    if start_line == line && start_side == side {
        return Ok((
            Placement::Line {
                hunk: h,
                start: end,
                end,
                start_line: line,
                range: None,
            },
            hunks,
        ));
    }
    let (sh, start) =
        locate(&hunks, start_side, start_line).ok_or_else(|| outside(start_side, start_line))?;
    if sh != h {
        return Err(refused(
            "range-across-hunks",
            format!(
                "{}: start_line {start_line} and line {line} sit in two hunks; GitHub takes a range inside one hunk",
                t.path
            ),
        ));
    }
    if start > end {
        return Err(refused(
            "range-reversed",
            format!(
                "{}: start_line {start_line} ({}) comes after line {line} ({}) in the diff",
                t.path,
                side_name(start_side),
                side_name(side)
            ),
        ));
    }
    Ok((
        Placement::Line {
            hunk: h,
            start,
            end,
            start_line,
            range: Some((start_side, side)),
        },
        hunks,
    ))
}

pub(crate) fn drawn_rows(hunk: &Hunk, placement: &Placement) -> Vec<(Option<usize>, PatchRow)> {
    let Placement::Line {
        start, end, range, ..
    } = *placement
    else {
        return Vec::new();
    };
    let from = if range.is_some() {
        start
    } else {
        end.saturating_sub(3)
    };
    let mut out = Vec::with_capacity(end - from + 2);
    if range.is_none() && end < 3 {
        out.push((
            None,
            PatchRow {
                kind: RowKind::Hunk,
                left: None,
                right: None,
                text: hunk.header.clone(),
            },
        ));
    }
    out.extend((from..=end).map(|i| (Some(i), hunk.rows[i].clone())));
    out
}

pub(crate) fn diff_marks(hunk: &Hunk) -> HashMap<usize, Ranges> {
    let mut out = HashMap::new();
    let rows = &hunk.rows;
    let mut i = 0;
    while i < rows.len() {
        if rows[i].kind != RowKind::Deletion {
            i += 1;
            continue;
        }
        let d0 = i;
        while i < rows.len() && rows[i].kind == RowKind::Deletion {
            i += 1;
        }
        let a0 = i;
        while i < rows.len() && rows[i].kind == RowKind::Addition {
            i += 1;
        }
        let (d, a) = (a0 - d0, i - a0);
        for k in 0..diff_pairs(d, a) {
            let (dm, am) = word_marks(&rows[d0 + k].text, &rows[a0 + k].text);
            out.insert(d0 + k, dm);
            out.insert(a0 + k, am);
        }
    }
    out
}

pub(crate) fn suggestion_texts(markdown: &str) -> Vec<Vec<String>> {
    use pulldown_cmark::{CodeBlockKind, Event as Md, Parser, Tag, TagEnd};
    let mut out = Vec::new();
    let mut current: Option<String> = None;
    for event in Parser::new(markdown) {
        match event {
            Md::Start(Tag::CodeBlock(CodeBlockKind::Fenced(info)))
                if info.split_whitespace().next() == Some("suggestion") =>
            {
                current = Some(String::new());
            }
            Md::Text(t) => {
                if let Some(c) = current.as_mut() {
                    c.push_str(&t);
                }
            }
            Md::End(TagEnd::CodeBlock) => {
                if let Some(c) = current.take() {
                    let c = c.strip_suffix('\n').unwrap_or(&c);
                    out.push(if c.is_empty() {
                        Vec::new()
                    } else {
                        c.split('\n').map(str::to_string).collect()
                    });
                }
            }
            _ => {}
        }
    }
    out
}

fn info_string(path: &str) -> String {
    let name = path.rsplit('/').next().unwrap_or(path);
    match name.rsplit_once('.') {
        Some((stem, ext)) if !stem.is_empty() && !ext.is_empty() => ext.to_string(),
        _ => name.to_string(),
    }
}

pub(crate) fn fence(lines: &[String], info: &str) -> String {
    let longest = lines
        .iter()
        .flat_map(|l| l.split(|c| c != '`'))
        .map(str::len)
        .max()
        .unwrap_or(0);
    let ticks = "`".repeat((longest + 1).max(3));
    let info = info.replace(['`', '\n', '\r'], "");
    format!("{ticks}{info}\n{}\n{ticks}", lines.join("\n"))
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Block {
    pub path: String,
    pub lines: Vec<String>,
}

fn blank(line: &str) -> bool {
    line.trim().is_empty()
}

impl Block {
    fn inner(&self) -> (usize, usize) {
        let lead = self.lines.iter().take_while(|l| blank(l)).count();
        let trail = self.lines[lead..]
            .iter()
            .rev()
            .take_while(|l| blank(l))
            .count();
        (lead, self.lines.len() - trail)
    }

    fn markdown(&self) -> String {
        let (a, b) = self.inner();
        fence(&self.lines[a..b], &info_string(&self.path))
    }
}

fn plain(text: &str) -> Vec<Run> {
    vec![Run {
        text: text.to_string(),
        syntax: Vec::new(),
        mark: false,
    }]
}

fn spanned(lines: &[Vec<Run>]) -> bool {
    lines.iter().flatten().any(|r| !r.syntax.is_empty())
}

fn line_text(runs: &[Run]) -> String {
    runs.iter().map(|r| r.text.as_str()).collect()
}

fn answer_parts<'h>(
    html: &'h str,
    paths: &[&str],
    limits: &Limits,
) -> Result<Vec<&'h str>, ResolveError> {
    if html.matches(BLOCK_END).count() != paths.len() + 1 {
        limits.html(html).map_err(ResolveError::Limit)?;
        return Ok(vec![html]);
    }
    let parts: Vec<&str> = html.split_inclusive(BLOCK_END).collect();
    for (i, part) in parts.iter().enumerate() {
        limits.html(part).map_err(|e| match paths.get(i) {
            Some(path) => refused(e.code(), format!("{path}: {e}")),
            None => ResolveError::Limit(e),
        })?;
    }
    Ok(parts)
}

pub(crate) struct Highlighter<'s, 'a> {
    pub session: &'s Session<'a>,
    pub repo: &'s str,
    pub warnings: &'s mut Vec<Note>,
    pub floor: u32,
}

impl Highlighter<'_, '_> {
    fn warn(&mut self, element: &str) {
        self.warnings.push(Note {
            code: WarningCode::HighlightUnavailable,
            element: element.to_string(),
        });
    }

    fn call(
        &mut self,
        text: &str,
        paths: &[&str],
    ) -> Result<Option<Vec<Vec<Vec<Run>>>>, ResolveError> {
        let limits = Limits::default();
        let max = limits.max_nesting;
        for _ in 0..2 {
            if !self.session.fits(1 + self.floor) {
                return Ok(None);
            }
            let whole = Limits {
                max_html_bytes: MAX_ANSWER_BYTES,
                ..limits
            };
            let html = self.session.markdown(self.repo, text, whole)?;
            let parts = answer_parts(&html, paths, &limits)?;
            let answer: Vec<_> = parts
                .iter()
                .map(|part| code::highlighted_blocks(part, max))
                .collect::<Result<Vec<_>, _>>()
                .map(|blocks| blocks.into_iter().flatten().collect())
                .unwrap_or_default();
            if answer.last().is_some_and(|s| spanned(s)) {
                for part in parts {
                    let checked = markup::check(part, Root::Markdown, max).unwrap_or_default();
                    let outside = markup::outside_code(part, max).unwrap_or_default();
                    for w in checked.into_iter().chain(outside) {
                        self.warnings.push(Note {
                            code: w.code,
                            element: w.element,
                        });
                    }
                }
                return Ok(Some(answer));
            }
        }
        Ok(None)
    }

    pub(crate) fn run(
        &mut self,
        blocks: &[Block],
        then: Vec<Request>,
    ) -> Result<Vec<Option<Vec<Vec<Run>>>>, ResolveError> {
        let mut out: Vec<Option<Vec<Vec<Run>>>> = vec![None; blocks.len()];
        let sentinel = fence(&[SENTINEL.to_string()], "rust").len() + 2;
        let mut batch: Vec<usize> = Vec::new();
        let mut bytes = sentinel;
        let mut batches = Vec::new();
        for (i, b) in blocks.iter().enumerate() {
            let (lead, end) = b.inner();
            if lead >= end {
                out[i] = Some(b.lines.iter().map(|l| plain(l)).collect());
                continue;
            }
            let size = b.markdown().len() + 2;
            if size + sentinel > MAX_CALL_BYTES {
                self.warn("pre");
                continue;
            }
            if batch.len() + 1 >= MAX_BLOCKS || bytes + size > MAX_CALL_BYTES {
                batches.push(std::mem::take(&mut batch));
                bytes = sentinel;
            }
            batch.push(i);
            bytes += size;
        }
        if !batch.is_empty() {
            batches.push(batch);
        }
        let texts: Vec<String> = batches
            .iter()
            .map(|batch| {
                let mut text: Vec<String> = batch.iter().map(|&i| blocks[i].markdown()).collect();
                text.push(fence(&[SENTINEL.to_string()], "rust"));
                text.join("\n\n")
            })
            .collect();
        let first = texts.iter().map(|text| markdown_request(self.repo, text));
        self.session.ahead(first.chain(then));
        for (batch, text) in batches.iter().zip(&texts) {
            let paths: Vec<&str> = batch.iter().map(|&i| blocks[i].path.as_str()).collect();
            let Some(answer) = self.call(text, &paths)? else {
                self.warn("pre");
                continue;
            };
            if answer.len() != batch.len() + 1 {
                self.warn("pre");
                continue;
            }
            for (&i, got) in batch.iter().zip(answer) {
                let b = &blocks[i];
                let (lead, end) = b.inner();
                let want = &b.lines[lead..end];
                let same = got.len() == want.len()
                    && got.iter().zip(want).all(|(g, w)| line_text(g) == *w);
                if !same {
                    self.warn("pre");
                    continue;
                }
                let mut lines: Vec<Vec<Run>> = b.lines[..lead].iter().map(|l| plain(l)).collect();
                lines.extend(got);
                lines.extend(b.lines[end..].iter().map(|l| plain(l)));
                out[i] = Some(lines);
            }
        }
        Ok(out)
    }
}

fn encode_path(path: &str) -> String {
    let mut out = String::with_capacity(path.len());
    for b in path.bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~' | b'/') {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

fn content_request(repo: &str, path: &str, sha: &str) -> (String, Request) {
    let url = format!(
        "{API}/repos/{repo}/contents/{}?ref={sha}",
        encode_path(path)
    );
    (
        format!("content:{repo}:{sha}:{path}"),
        get_request(url, Accept::Json),
    )
}

pub(crate) fn content(
    session: &Session<'_>,
    repo: &str,
    path: &str,
    sha: &str,
) -> Result<Option<Vec<String>>, ResolveError> {
    let (key, request) = content_request(repo, path, sha);
    let url = request.url.clone();
    let bytes = session.cached(&key, || session.send(request).map(|r| r.body))?;
    let answer: Value = serde_json::from_slice(&bytes).map_err(|e| ResolveError::Answer {
        url: url.clone(),
        reason: e.to_string(),
    })?;
    if answer.get("encoding").and_then(Value::as_str) != Some("base64") {
        return Ok(None);
    }
    let packed: String = answer
        .get("content")
        .and_then(Value::as_str)
        .unwrap_or("")
        .chars()
        .filter(|c| !c.is_ascii_whitespace())
        .collect();
    let Ok(raw) = STANDARD.decode(packed) else {
        return Ok(None);
    };
    if raw.len() > MAX_CALL_BYTES {
        return Ok(None);
    }
    let Ok(text) = String::from_utf8(raw) else {
        return Ok(None);
    };
    let text = text.strip_suffix('\n').unwrap_or(&text);
    Ok(Some(
        text.split('\n')
            .map(|l| l.trim_end_matches('\r').to_string())
            .collect(),
    ))
}

pub(crate) struct Pull {
    pub author: String,
    pub head: String,
    pub base: String,
}

pub(crate) fn pull(session: &Session<'_>, repo: &str, pr: u64) -> Result<Pull, ResolveError> {
    let url = format!("{API}/repos/{repo}/pulls/{pr}");
    let v = session.json(url.clone())?;
    Ok(Pull {
        author: string(&v, &["user", "login"], &url)?,
        head: string(&v, &["head", "sha"], &url)?,
        base: string(&v, &["base", "sha"], &url)?,
    })
}

pub(crate) fn files(
    session: &Session<'_>,
    repo: &str,
    pr: u64,
    later: u32,
) -> Result<BTreeMap<String, File>, ResolveError> {
    let mut out = BTreeMap::new();
    for page in 1..=FILE_PAGES {
        let url = format!("{API}/repos/{repo}/pulls/{pr}/files?per_page={FILE_PAGE}&page={page}");
        session.leaves(&url, later)?;
        let v = session.json(url.clone())?;
        let list = v.as_array().ok_or_else(|| ResolveError::Answer {
            url: url.clone(),
            reason: "expected a JSON array".to_string(),
        })?;
        for f in list {
            let name = string(f, &["filename"], &url)?;
            let text = |k: &str| f.get(k).and_then(Value::as_str).map(str::to_string);
            out.insert(
                name,
                File {
                    patch: text("patch"),
                    previous: text("previous_filename"),
                },
            );
        }
        if list.len() < FILE_PAGE {
            break;
        }
    }
    Ok(out)
}

fn merge_base(session: &Session<'_>, repo: &str, pull: &Pull) -> Result<String, ResolveError> {
    let url = format!("{API}/repos/{repo}/compare/{}...{}", pull.base, pull.head);
    let v = session.json(url.clone())?;
    string(&v, &["merge_base_commit", "sha"], &url)
}

pub(crate) struct Comment<'a> {
    pub target: Target<'a>,
    pub body: &'a str,
}

pub(crate) struct Placed<'a> {
    pub comment: &'a Comment<'a>,
    pub placement: Placement,
    pub hunks: Vec<Hunk>,
    pub files: &'a BTreeMap<String, File>,
    pub first: Option<u32>,
}

pub(crate) enum Base<'p> {
    Merge(&'p Pull),
    Known(Option<String>),
}

fn whole_comment(runs: &[Run]) -> bool {
    let mut text = runs.iter().filter(|r| !r.text.trim().is_empty()).peekable();
    text.peek().is_some() && text.all(|r| r.syntax.iter().any(|c| c == "pl-c"))
}

fn fill_html(runs: Option<&Vec<Run>>, text: &str, marks: Option<&Ranges>) -> String {
    let runs = runs.cloned().unwrap_or_else(|| plain(text));
    match marks {
        Some(m) if !m.is_empty() => code::to_html(&code::mark(&runs, m)),
        _ => code::to_html(&runs),
    }
}

pub(crate) type Misplaced<'f> = &'f dyn Fn(u64, ResolveError) -> ResolveError;

pub(crate) fn as_placed(_: u64, e: ResolveError) -> ResolveError {
    e
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn threads(
    session: &Session<'_>,
    repo: &str,
    pr: u64,
    pull: &Pull,
    commit_id: &str,
    comments: &[&Comment<'_>],
    tail: u32,
    then: Option<Request>,
    misplaced: &dyn Fn(usize, ResolveError) -> ResolveError,
    warnings: &mut Vec<Note>,
) -> Result<Vec<Thread>, ResolveError> {
    if pull.head != commit_id {
        return Err(refused(
            "stale-commit",
            format!(
                "pull request {pr} is at {}, the spec's commit_id is {}; check each comment against the new head and set commit_id to {}",
                &pull.head[..pull.head.len().min(7)],
                &commit_id[..7],
                pull.head
            ),
        ));
    }
    let later = comments.len() as u32 + tail;
    let files = files(session, repo, pr, later)?;
    let placed = comments
        .iter()
        .enumerate()
        .map(|(i, c)| {
            let (placement, hunks) = place(pr, &files, &c.target).map_err(|e| misplaced(i, e))?;
            Ok(Placed {
                comment: c,
                first: start_of(&placement),
                placement,
                hunks,
                files: &files,
            })
        })
        .collect::<Result<Vec<_>, ResolveError>>()?;
    draw(
        session,
        repo,
        &placed,
        commit_id,
        Base::Merge(pull),
        tail,
        then,
        warnings,
    )
}

pub(crate) fn start_of(placement: &Placement) -> Option<u32> {
    match placement {
        Placement::Line { start_line, .. } => Some(*start_line),
        Placement::File => None,
    }
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn draw(
    session: &Session<'_>,
    repo: &str,
    placed: &[Placed<'_>],
    commit_id: &str,
    base: Base<'_>,
    tail: u32,
    then: Option<Request>,
    warnings: &mut Vec<Note>,
) -> Result<Vec<Thread>, ResolveError> {
    let later = placed.len() as u32 + tail;
    let mut sides: BTreeMap<(String, Side), Vec<u32>> = BTreeMap::new();
    for p in placed {
        let Placement::Line { hunk, .. } = p.placement else {
            continue;
        };
        for (_, row) in drawn_rows(&p.hunks[hunk], &p.placement) {
            let path = p.comment.target.path.to_string();
            match row.kind {
                RowKind::Deletion => sides
                    .entry((path, Side::Left))
                    .or_default()
                    .extend(row.left),
                RowKind::Addition | RowKind::Context => sides
                    .entry((path, Side::Right))
                    .or_default()
                    .extend(row.right),
                RowKind::Hunk => {}
            }
        }
    }
    let left = sides.keys().any(|(_, s)| *s == Side::Left);
    let lazy = matches!(base, Base::Merge(_));
    let highlight = session.fits(u32::from(left && lazy) + sides.len() as u32 + 1 + later);
    let base = match base {
        Base::Merge(pull) if highlight && left => Some(merge_base(session, repo, pull)?),
        Base::Merge(_) => None,
        Base::Known(sha) => sha,
    };
    let source = |path: &str, side: Side| match side {
        Side::Right => (path.to_string(), Some(commit_id)),
        Side::Left => {
            let previous = placed
                .iter()
                .find(|p| p.comment.target.path == path)
                .and_then(|p| p.files.get(path)?.previous.clone());
            (
                previous.unwrap_or_else(|| path.to_string()),
                base.as_deref(),
            )
        }
    };
    if highlight {
        session.ahead(sides.keys().filter_map(|(path, side)| {
            let (name, sha) = source(path, *side);
            let (key, request) = content_request(repo, &name, sha?);
            session.uncached(&key, request)
        }));
    }
    let mut blocks = Vec::new();
    let mut side_block: HashMap<(String, Side), usize> = HashMap::new();
    for ((path, side), numbers) in &sides {
        if !highlight {
            warnings.push(Note {
                code: WarningCode::HighlightUnavailable,
                element: format!("{path} {}", side_name(*side)),
            });
            continue;
        }
        let (name, sha) = source(path, *side);
        let lines = match sha {
            Some(sha) => content(session, repo, &name, sha)?,
            None => None,
        };
        let fits = lines
            .as_ref()
            .is_some_and(|lines| numbers.iter().all(|&n| lines.get(n as usize - 1).is_some()));
        let Some(lines) = lines.filter(|_| fits) else {
            warnings.push(Note {
                code: WarningCode::HighlightUnavailable,
                element: format!("{path} {}", side_name(*side)),
            });
            continue;
        };
        side_block.insert((path.clone(), *side), blocks.len());
        blocks.push(Block { path: name, lines });
    }

    struct SuggestionBlocks {
        deletions: Vec<Option<usize>>,
        additions: Vec<Option<usize>>,
        deleted: Vec<String>,
        added: Vec<String>,
    }
    let mut suggested: Vec<Vec<SuggestionBlocks>> = Vec::new();
    for p in placed {
        let deleted: Vec<String> = match p.placement {
            Placement::File => vec![String::new()],
            Placement::Line {
                hunk, start, end, ..
            } => p.hunks[hunk].rows[start..=end]
                .iter()
                .map(|r| r.text.clone())
                .collect(),
        };
        let mut line_block = |line: &String| {
            blocks.push(Block {
                path: p.comment.target.path.to_string(),
                lines: vec![line.clone()],
            });
            Some(blocks.len() - 1)
        };
        let mut list = Vec::new();
        for added in suggestion_texts(p.comment.body) {
            let deletions = if p.placement == Placement::File {
                vec![None; deleted.len()]
            } else {
                deleted.iter().map(&mut line_block).collect()
            };
            let additions = added.iter().map(&mut line_block).collect();
            list.push(SuggestionBlocks {
                deletions,
                additions,
                deleted: deleted.clone(),
                added,
            });
        }
        suggested.push(list);
    }

    let highlighted = if highlight {
        let bodies = placed
            .iter()
            .map(|p| markdown_request(repo, p.comment.body));
        Highlighter {
            session,
            repo,
            warnings,
            floor: later,
        }
        .run(&blocks, bodies.chain(then).collect())?
    } else {
        if !blocks.is_empty() {
            warnings.push(Note {
                code: WarningCode::HighlightUnavailable,
                element: "pre".to_string(),
            });
        }
        vec![None; blocks.len()]
    };

    let guard: HashMap<(String, Side), bool> = side_block
        .iter()
        .map(|(key, &b)| {
            let lines = &blocks[b].lines;
            let ok = placed
                .iter()
                .filter(|p| p.comment.target.path == key.0)
                .all(|p| match p.placement {
                    Placement::Line { hunk, .. } => drawn_rows(&p.hunks[hunk], &p.placement)
                        .iter()
                        .all(|(_, r)| {
                            let n = match (key.1, r.kind) {
                                (Side::Left, RowKind::Deletion) => r.left,
                                (Side::Right, RowKind::Addition | RowKind::Context) => r.right,
                                _ => None,
                            };
                            n.is_none_or(|n| lines.get(n as usize - 1) == Some(&r.text))
                        }),
                    Placement::File => true,
                });
            (key.clone(), ok)
        })
        .collect();
    for (key, ok) in &guard {
        if !ok {
            warnings.push(Note {
                code: WarningCode::HighlightUnavailable,
                element: format!("{} {}", key.0, side_name(key.1)),
            });
        }
    }
    let side_lines = |path: &str, side: Side, n: Option<u32>| -> Option<&Vec<Run>> {
        let key = (path.to_string(), side);
        if !guard.get(&key).copied().unwrap_or(false) {
            return None;
        }
        let lines = highlighted[*side_block.get(&key)?].as_ref()?;
        lines.get(n? as usize - 1)
    };

    let mut out = Vec::with_capacity(placed.len());
    let mut rest = placed.len() as u32;
    for (p, list) in placed.iter().zip(suggested) {
        rest -= 1;
        let path = p.comment.target.path;
        let (rows, range) = match p.placement {
            Placement::File => (Vec::new(), None),
            Placement::Line { hunk, range, .. } => {
                let h = &p.hunks[hunk];
                let marks = diff_marks(h);
                let rows = drawn_rows(h, &p.placement)
                    .into_iter()
                    .map(|(index, r)| {
                        let runs = match r.kind {
                            RowKind::Deletion => side_lines(path, Side::Left, r.left),
                            RowKind::Addition | RowKind::Context => {
                                side_lines(path, Side::Right, r.right)
                            }
                            RowKind::Hunk => None,
                        };
                        DiffRow {
                            kind: r.kind,
                            left: r.left,
                            right: r.right,
                            html: fill_html(runs, &r.text, index.and_then(|i| marks.get(&i))),
                        }
                    })
                    .collect();
                (rows, range.map(|(start, end)| Range { start, end }))
            }
        };
        let first = p.first;
        let mut approximate_marks = false;
        let mut approximate_highlight = false;
        let suggestions: Vec<Vec<SuggestionRow>> = list
            .into_iter()
            .map(|s| {
                let pairs = suggestion_pairs(s.deleted.len(), s.added.len());
                let mut del_marks = vec![Vec::new(); s.deleted.len()];
                let mut add_marks = vec![Vec::new(); s.added.len()];
                for k in 0..pairs {
                    let (d, a) = word_marks(&s.deleted[k], &s.added[k]);
                    approximate_marks |= marks_approximate(&s.deleted[k], &d);
                    del_marks[k] = d;
                    add_marks[k] = a;
                }
                let block = |i: &Option<usize>| {
                    i.and_then(|i| highlighted[i].as_ref())
                        .and_then(|lines| lines.first())
                };
                approximate_highlight |= s.added.is_empty()
                    && s.deletions
                        .iter()
                        .any(|i| block(i).is_some_and(|runs| whole_comment(runs)));
                let number = |k: usize| first.map(|f| f + k as u32);
                let mut rows: Vec<SuggestionRow> = s
                    .deleted
                    .iter()
                    .enumerate()
                    .map(|(k, text)| SuggestionRow {
                        kind: RowKind::Deletion,
                        number: number(k),
                        html: fill_html(block(&s.deletions[k]), text, Some(&del_marks[k])),
                    })
                    .collect();
                rows.extend(s.added.iter().enumerate().map(|(k, text)| SuggestionRow {
                    kind: RowKind::Addition,
                    number: number(k),
                    html: fill_html(block(&s.additions[k]), text, Some(&add_marks[k])),
                }));
                rows
            })
            .collect();
        for (approximate, code) in [
            (
                approximate_marks,
                WarningCode::SuggestionWordMarksApproximate,
            ),
            (
                approximate_highlight,
                WarningCode::SuggestionHighlightApproximate,
            ),
        ] {
            if approximate {
                warnings.push(Note {
                    code,
                    element: path.to_string(),
                });
            }
        }
        let html = body_html(session, repo, p.comment.body, warnings, rest + tail)?;
        out.push(Thread {
            path: path.to_string(),
            label: None,
            collapsed: false,
            rows,
            range,
            body: Html {
                html,
                origin: Origin::MarkdownEndpoint,
            },
            suggestions,
            replies: Vec::new(),
            reactions: Default::default(),
            edited: false,
        });
    }
    Ok(out)
}

pub(crate) struct Who {
    pub author: Author,
    pub reviewer_is_author: bool,
    pub created_at: String,
    pub now: String,
}

pub(crate) const COPILOT: &str = "Copilot";
const WHO_CALLS: u32 = 2;

pub(crate) struct PostedAuthor {
    pub login: String,
    pub avatar_url: Option<String>,
    pub bot: bool,
    pub association: Option<String>,
    pub submitted_at: String,
}

pub(crate) enum Reviewer<'a> {
    Preview(&'a Preview),
    Posted(PostedAuthor),
}

impl Reviewer<'_> {
    fn request(&self) -> Option<Request> {
        match self {
            Reviewer::Preview(preview) => Some(person_request(preview)),
            Reviewer::Posted(_) => None,
        }
    }

    pub(crate) fn calls(&self) -> u32 {
        match self {
            Reviewer::Preview(_) => WHO_CALLS,
            Reviewer::Posted(a) => u32::from(a.avatar_url.is_some()),
        }
    }
}

pub(crate) fn who(
    session: &Session<'_>,
    reviewer: Reviewer<'_>,
    pull_author: &str,
    then: Option<Request>,
    clock: &dyn crate::Clock,
    warnings: &mut Vec<Note>,
) -> Result<Who, ResolveError> {
    let (login, avatar_url, bot, association, created_at, now) = match reviewer {
        Reviewer::Preview(preview) => {
            let Person {
                login,
                avatar_url,
                bot,
            } = person(session, preview)?;
            (
                login,
                Some(avatar_url),
                bot,
                preview.author_association.clone(),
                preview.created_at.clone(),
                preview.now.clone(),
            )
        }
        Reviewer::Posted(a) => (
            a.login,
            a.avatar_url,
            a.bot,
            a.association,
            Some(a.submitted_at),
            None,
        ),
    };
    let is_author = login.eq_ignore_ascii_case(pull_author);
    if association.is_none() {
        warnings.push(Note {
            code: WarningCode::AuthorAssociationUnknown,
            element: "badge".to_string(),
        });
    }
    let copilot = bot && login == COPILOT;
    if copilot {
        warnings.push(Note {
            code: WarningCode::HeaderSpecialUnsupported,
            element: "header".to_string(),
        });
    }
    let avatar = avatar_url.as_deref().and_then(|url| {
        let (key, request) = avatar_request(url);
        session.uncached(&key, request)
    });
    session.ahead(avatar.into_iter().chain(then));
    let avatar = avatar_url
        .map(|url| crate::avatar(session, &url))
        .transpose()?;
    let now = now.unwrap_or_else(|| clock.now().to_string());
    Ok(Who {
        author: Author {
            badges: if copilot {
                Vec::new()
            } else {
                badges(association.as_deref().unwrap_or("NONE"), bot, is_author)
            },
            login,
            avatar,
        },
        reviewer_is_author: is_author,
        created_at: created_at.unwrap_or_else(|| now.clone()),
        now,
    })
}

fn write_note(warnings: &mut Vec<Note>) {
    warnings.push(Note {
        code: WarningCode::WriteUnverified,
        element: "review".to_string(),
    });
}

pub(crate) enum Comments<'a> {
    Current(Vec<Comment<'a>>),
    Head(Vec<Earlier<'a>>),
    Earlier(Vec<Earlier<'a>>),
}

impl Comments<'_> {
    fn is_empty(&self) -> bool {
        match self {
            Comments::Current(c) => c.is_empty(),
            Comments::Head(e) | Comments::Earlier(e) => e.is_empty(),
        }
    }
}

pub(crate) struct Review<'a> {
    pub repo: &'a str,
    pub pr: u64,
    pub commit_id: &'a str,
    pub event: Event,
    pub body: &'a str,
    pub comments: Comments<'a>,
    pub reviewer: Reviewer<'a>,
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn review_surface(
    review: Review<'_>,
    pull: Pull,
    source: Source,
    misplaced: Misplaced<'_>,
    session: &Session<'_>,
    clock: &dyn crate::Clock,
    start: u64,
) -> Result<ReviewSurface, ResolveError> {
    let (mut warnings, drafted) = source.warnings();
    let body = !review.body.trim().is_empty();
    let summary_only = !drafted && review.comments.is_empty() && body;
    let tail = review.reviewer.calls() + u32::from(body);
    let threads = match &review.comments {
        _ if summary_only && pull.head != review.commit_id => Vec::new(),
        Comments::Current(comments) => threads(
            session,
            review.repo,
            review.pr,
            &pull,
            review.commit_id,
            &comments.iter().collect::<Vec<_>>(),
            tail,
            review.reviewer.request(),
            &|_, e| e,
            &mut warnings,
        )?,
        Comments::Head(earlier) | Comments::Earlier(earlier) => earlier_threads(
            session,
            review.repo,
            review.pr,
            &pull,
            earlier,
            false,
            tail,
            &mut warnings,
            match review.comments {
                Comments::Head(_) => Diff::Head(misplaced),
                _ => Diff::Original,
            },
        )?,
    };
    let summary = body.then(|| markdown_request(review.repo, review.body));
    let w = who(
        session,
        review.reviewer,
        &pull.author,
        summary,
        clock,
        &mut warnings,
    )?;
    let body = if body {
        Some(Html {
            html: body_html(session, review.repo, review.body, &mut warnings, 0)?,
            origin: Origin::MarkdownEndpoint,
        })
    } else {
        None
    };
    if drafted {
        write_note(&mut warnings);
    }
    Ok(ReviewSurface {
        event: review.event,
        author: w.author,
        reviewer_is_author: w.reviewer_is_author,
        created_at: w.created_at,
        now: w.now,
        body,
        reactions: Default::default(),
        edited: false,
        threads,
        linked: false,
        resolve: Some(cost(session, clock, start, review.repo, warnings)),
        media: Default::default(),
    })
}

pub(crate) fn resolve_review(
    spec: &ReviewSpec,
    session: &Session<'_>,
    clock: &dyn crate::Clock,
    start: u64,
) -> Result<ReviewSurface, ResolveError> {
    let comments = spec
        .comments
        .iter()
        .map(|c| Comment {
            target: Target {
                path: &c.path,
                line: Some(c.line),
                side: c.side,
                start_line: c.start_line,
                start_side: c.start_side,
            },
            body: &c.body,
        })
        .collect();
    let pull = pull(session, &spec.repo, spec.pr)?;
    review_surface(
        Review {
            repo: &spec.repo,
            pr: spec.pr,
            commit_id: &spec.commit_id,
            event: spec.event,
            body: &spec.body,
            comments: Comments::Current(comments),
            reviewer: Reviewer::Preview(&spec.preview),
        },
        pull,
        Source::Spec,
        &as_placed,
        session,
        clock,
        start,
    )
}

pub(crate) enum Source {
    Spec,
    Posted(Vec<Note>),
}

impl Source {
    fn warnings(self) -> (Vec<Note>, bool) {
        match self {
            Source::Spec => (Vec::new(), true),
            Source::Posted(notes) => (notes, false),
        }
    }
}

pub(crate) fn resolve_review_comment(
    spec: &ReviewCommentSpec,
    session: &Session<'_>,
    clock: &dyn crate::Clock,
    start: u64,
) -> Result<ReviewCommentSurface, ResolveError> {
    let pull = pull(session, &spec.repo, spec.pr)?;
    let mut warnings = Vec::new();
    let comment = Comment {
        target: Target {
            path: &spec.path,
            line: spec.line,
            side: spec.side,
            start_line: spec.start_line,
            start_side: spec.start_side,
        },
        body: &spec.body,
    };
    let mut threads = threads(
        session,
        &spec.repo,
        spec.pr,
        &pull,
        &spec.commit_id,
        &[&comment],
        WHO_CALLS,
        Some(person_request(&spec.preview)),
        &|_, e| e,
        &mut warnings,
    )?;
    let w = who(
        session,
        Reviewer::Preview(&spec.preview),
        &pull.author,
        None,
        clock,
        &mut warnings,
    )?;
    warnings.push(Note {
        code: WarningCode::ReviewCommentOwnReview,
        element: "review".to_string(),
    });
    write_note(&mut warnings);
    Ok(ReviewCommentSurface {
        author: w.author,
        created_at: w.created_at,
        now: w.now,
        thread: threads.remove(0),
        linked: false,
        resolve: Some(cost(session, clock, start, &spec.repo, warnings)),
        media: Default::default(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const PATCH: &str = "@@ -1,5 +1,6 @@\n fn a() {\n-    let x = 1;\n+    let x = 2;\n+    let y = 3;\n     x\n }\n@@ -20,3 +21,3 @@ fn b() {\n     one\n-    two\n+    zwei\n";

    fn files() -> BTreeMap<String, File> {
        BTreeMap::from([(
            "src/a.rs".to_string(),
            File {
                patch: Some(PATCH.to_string()),
                previous: None,
            },
        )])
    }

    fn target(line: u32, side: Side, start: Option<(u32, Side)>) -> Target<'static> {
        Target {
            path: "src/a.rs",
            line: Some(line),
            side: Some(side),
            start_line: start.map(|s| s.0),
            start_side: start.map(|s| s.1),
        }
    }

    fn code(t: Target<'_>) -> &'static str {
        match place(1, &files(), &t) {
            Err(ResolveError::Refused { code, .. }) => code,
            other => panic!("{:?}", other.map(|p| p.0)),
        }
    }

    #[test]
    fn patch_rows_carry_both_numbers() {
        let hunks = parse_patch(PATCH);
        assert_eq!(hunks.len(), 2);
        let r = &hunks[0].rows;
        assert_eq!(
            (r[1].kind, r[1].left, r[1].right),
            (RowKind::Deletion, Some(2), None)
        );
        assert_eq!(
            (r[3].kind, r[3].left, r[3].right),
            (RowKind::Addition, None, Some(3))
        );
        assert_eq!((r[4].left, r[4].right), (Some(3), Some(4)));
        assert_eq!(locate(&hunks, Side::Right, 22), Some((1, 2)));
        assert_eq!(locate(&hunks, Side::Left, 21), Some((1, 1)));
        assert_eq!(locate(&hunks, Side::Left, 6), None);
    }

    #[test]
    fn negative_classes_fail_with_their_codes() {
        let none: Target<'_> = Target {
            path: "src/b.rs",
            ..target(1, Side::Right, None)
        };
        assert_eq!(code(none), "path-outside-pull");
        assert_eq!(code(target(9, Side::Right, None)), "line-outside-diff");
        assert_eq!(
            code(target(5, Side::Right, Some((9, Side::Right)))),
            "line-outside-diff"
        );
        assert_eq!(
            code(target(2, Side::Right, Some((4, Side::Right)))),
            "range-reversed"
        );
        assert_eq!(
            code(target(22, Side::Right, Some((1, Side::Right)))),
            "range-across-hunks"
        );
        let mut binary = files();
        if let Some(f) = binary.get_mut("src/a.rs") {
            f.patch = None;
        }
        assert!(matches!(
            place(1, &binary, &target(1, Side::Right, None)),
            Err(ResolveError::Refused {
                code: "file-without-patch",
                ..
            })
        ));
    }

    #[test]
    fn one_line_rows_take_four_or_the_header() {
        let hunks = parse_patch(PATCH);
        let (p, _) = place(1, &files(), &target(4, Side::Right, None)).unwrap();
        let rows = drawn_rows(&hunks[0], &p);
        let texts: Vec<&str> = rows.iter().map(|(_, r)| r.text.as_str()).collect();
        assert_eq!(
            texts,
            [
                "    let x = 1;",
                "    let x = 2;",
                "    let y = 3;",
                "    x"
            ]
        );
        let (p, _) = place(1, &files(), &target(2, Side::Right, None)).unwrap();
        let rows = drawn_rows(&hunks[0], &p);
        assert_eq!(rows[0].1.kind, RowKind::Hunk);
        assert_eq!(rows.len(), 4);
    }

    #[test]
    fn a_range_shows_other_side_rows_between_its_ends() {
        let hunks = parse_patch(PATCH);
        let (p, _) = place(1, &files(), &target(3, Side::Right, Some((1, Side::Right)))).unwrap();
        let rows = drawn_rows(&hunks[0], &p);
        let kinds: Vec<RowKind> = rows.iter().map(|(_, r)| r.kind).collect();
        assert_eq!(
            kinds,
            [
                RowKind::Context,
                RowKind::Deletion,
                RowKind::Addition,
                RowKind::Addition
            ]
        );
    }

    #[test]
    fn fences_outgrow_the_longest_backtick_run() {
        let lines = vec!["a ```` b".to_string(), "`".to_string()];
        assert!(fence(&lines, "md").starts_with("`````md\n"));
        assert!(fence(&["x".to_string()], "rs").starts_with("```rs\n"));
        assert_eq!(info_string("build/Makefile"), "Makefile");
        assert_eq!(info_string("src/.env"), ".env");
        assert_eq!(info_string("a/b.test.ts"), "ts");
    }

    #[test]
    fn suggestion_text_keeps_empty_and_crlf_blocks() {
        let body = "x\r\n\r\n```suggestion\r\na\r\nb\r\n```\r\n\r\n```suggestion\n```\n";
        assert_eq!(
            suggestion_texts(body),
            vec![vec!["a".to_string(), "b".to_string()], Vec::new()]
        );
    }

    #[test]
    fn equal_change_blocks_pair_their_rows() {
        let hunks = parse_patch(PATCH);
        let marks = diff_marks(&hunks[1]);
        assert_eq!(marks.get(&1), Some(&vec![(4, 7)]));
        assert_eq!(marks.get(&2), Some(&vec![(4, 8)]));
        assert!(diff_marks(&hunks[0]).is_empty());
    }
}
