use crate::file::Place;
use crate::model::{BodyPage, Html, MarkdownSurface, Note, Origin};
use crate::url::{named_today, renamed, Repo};
use crate::{
    coloured, cost, get_request, post_request, Accept, Answer, Cache, Clock, Fetch, RepoPath,
    Request, ResolveError, Resolved, Session, API,
};
use pulldown_cmark::{CodeBlockKind, Event, Options, Parser, Tag, TagEnd};
use serde_json::json;
use sosie_core::github::{file_page, WarningCode};
use sosie_core::Limits;
use std::ops::Range;

pub const MAX_FILE_BYTES: usize = 399_999;
const ENRICHED: [&str; 4] = ["mermaid", "geojson", "topojson", "stl"];
const VIDEO: &str = "<a href=\"https://github.com/user-attachments/assets/";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FileDraft {
    pub repo: Repo,
    pub path: RepoPath,
    pub reference: Option<String>,
    pub text: String,
}

impl FileDraft {
    fn request(&self) -> Request {
        let body = json!({
            "text": self.text,
            "mode": "markdown",
            "context": self.repo.to_string(),
        });
        post_request(format!("{API}/markdown"), &body)
    }
}

fn too_large(reason: String) -> ResolveError {
    ResolveError::Refused {
        code: Answer::FileTooLarge.code(),
        reason,
    }
}

pub fn resolve_file_draft(
    draft: &FileDraft,
    on_disk: &dyn Fn(&RepoPath) -> Option<Vec<u8>>,
    fetch: &dyn Fetch,
    cache: &dyn Cache,
    clock: &dyn Clock,
) -> Result<Resolved, ResolveError> {
    let bytes = draft.text.len();
    if bytes > MAX_FILE_BYTES {
        return Err(too_large(format!(
            "the text of {bytes} bytes exceeds the {MAX_FILE_BYTES} bytes that GitHub's Markdown API reads"
        )));
    }
    let start = clock.millis();
    let session = Session::new(fetch, cache, clock, None);
    let markdown = draft.request();
    let repo = get_request(format!("{API}/repos/{}", draft.repo), Accept::Json);
    session.ahead([repo, markdown.clone()]);
    let (repo, url, response) = named_today(&session, &draft.repo)?;
    let mut warnings = lost_in_source(&draft.text);
    renamed(&draft.repo, &repo, &mut warnings);
    let answer = coloured(&session, &markdown, &mut warnings, 0).map_err(|e| match e {
        ResolveError::Answered {
            answer: Answer::FileTooLarge,
            ..
        } => too_large(format!(
            "GitHub's Markdown API refuses the text of {bytes} bytes: each line break and quote counts twice toward its limit of 401 KiB"
        )),
        e => e,
    })?;
    if has_video(&answer) {
        warnings.push(Note {
            code: WarningCode::MissingMedia,
            element: "video".to_string(),
        });
    }
    let raw_html = raw_html(&draft.text);
    let page = file_page::from_markdown(&answer, &draft.text, raw_html.iter().map(String::as_str));
    if page.lost_image_size {
        warnings.push(Note {
            code: WarningCode::UnsupportedElement,
            element: "image size".to_string(),
        });
    }
    let html = page.html;
    Limits::default().html(&html).map_err(ResolveError::Limit)?;
    let resolved = Resolved::Markdown(MarkdownSurface {
        page: Some(BodyPage::File),
        now: Some(clock.now().to_string()),
        body: Html {
            html,
            origin: Origin::MarkdownEndpoint,
        },
        resolve: Some(cost(&session, clock, start, &repo.to_string(), warnings)),
        media: Default::default(),
    });
    let place = Place {
        repo: &repo,
        reference: draft.reference.as_deref(),
        path: &draft.path,
    };
    place.with_images(resolved, (url, &response), on_disk, fetch, cache, clock)
}

fn has_video(answer: &str) -> bool {
    let link = &VIDEO["<a href=\"".len()..];
    answer.split(VIDEO).skip(1).any(|rest| {
        rest.split_once("\">").is_some_and(|(id, shown)| {
            shown
                .strip_prefix(link)
                .and_then(|shown| shown.strip_prefix(id))
                .is_some_and(|end| end.starts_with("</a>"))
        })
    })
}

fn raw_html(text: &str) -> Vec<String> {
    let mut found = Vec::new();
    let mut block = None;
    for event in Parser::new_ext(text, Options::ENABLE_TABLES) {
        match event {
            Event::Start(Tag::HtmlBlock) => block = Some(String::new()),
            Event::End(TagEnd::HtmlBlock) => found.extend(block.take()),
            Event::Html(html) => {
                if let Some(block) = &mut block {
                    block.push_str(&html);
                }
            }
            Event::InlineHtml(html) => found.push(html.to_string()),
            _ => {}
        }
    }
    found.retain(|html| html.to_ascii_lowercase().contains("<im"));
    found
}

fn lost_in_source(text: &str) -> Vec<Note> {
    let mut lost = Vec::new();
    if has_front_matter(text) {
        lost.push("front matter");
    }
    let options = Options::ENABLE_MATH | Options::ENABLE_TABLES;
    for (event, at) in Parser::new_ext(text, options).into_offset_iter() {
        match event {
            Event::Start(Tag::CodeBlock(CodeBlockKind::Fenced(info))) => {
                let language = info.split_whitespace().next().unwrap_or_default();
                lost.extend(
                    ENRICHED
                        .into_iter()
                        .chain(["math"])
                        .find(|kind| *kind == language),
                );
            }
            Event::Html(html) | Event::InlineHtml(html) => {
                lost.extend(
                    ENRICHED
                        .into_iter()
                        .filter(|kind| html.contains(&format!("<pre lang=\"{kind}\""))),
                );
            }
            Event::DisplayMath(_) => lost.push("math"),
            Event::InlineMath(tex) if !tex.contains('\n') && stands_alone(text, &at) => {
                lost.push("math");
            }
            _ => {}
        }
    }
    lost.sort_unstable();
    lost.dedup();
    lost.into_iter()
        .map(|element| Note {
            code: WarningCode::UnsupportedElement,
            element: element.to_string(),
        })
        .collect()
}

fn stands_alone(text: &str, at: &Range<usize>) -> bool {
    let before = text[..at.start].chars().next_back();
    let after = text[at.end..].chars().next();
    before.is_none_or(|c| c.is_whitespace() || "(*|$".contains(c))
        && after.is_none_or(|c| !c.is_alphanumeric())
}

fn has_front_matter(text: &str) -> bool {
    let mut lines = text.lines().map(str::trim_end);
    if lines.next() != Some("---") {
        return false;
    }
    let mut first = None;
    for line in lines {
        if line == "---" {
            return first.is_some_and(|line: &str| {
                !line.starts_with("- ") && (line.contains(": ") || line.ends_with(':'))
            });
        }
        if first.is_none() && !line.is_empty() && !line.starts_with('#') {
            first = Some(line);
        }
    }
    false
}
