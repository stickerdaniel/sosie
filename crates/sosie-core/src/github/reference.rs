use super::html::{self, NodeId, Tree};
use super::media::hidden;
use super::octicon;

const LINK: &str = "<a class=\"issue-link js-issue-link\"";
const LINK_END: &str = "</a>";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum State {
    IssueOpen,
    IssueTodo,
    IssueInProgress,
    IssueInReview,
    IssueDraft,
    IssueCompleted,
    IssueSkipped,
    PullOpen,
    PullDraft,
    PullMerged,
    PullClosed,
    Discussion,
}

impl State {
    fn icon(self) -> (&'static str, &'static [&'static str]) {
        use octicon::*;
        match self {
            State::IssueOpen => (
                "octicon-issue-opened fgColor-open",
                &[ISSUE_DOT, ISSUE_RING],
            ),
            State::IssueTodo => (
                "octicon-issue-opened fgColor-open",
                &[ISSUE_TODO, ISSUE_RING],
            ),
            State::IssueInProgress => (
                "octicon-issue-opened fgColor-open",
                &[ISSUE_IN_PROGRESS, ISSUE_RING],
            ),
            State::IssueInReview => (
                "octicon-issue-opened fgColor-open",
                &[ISSUE_IN_REVIEW, ISSUE_RING],
            ),
            State::IssueDraft => ("octicon-issue-draft fgColor-muted", &[ISSUE_DRAFT]),
            State::IssueCompleted => (
                "octicon-issue-closed fgColor-done",
                &[ISSUE_CHECK, ISSUE_CLOSED_RING],
            ),
            State::IssueSkipped => ("octicon-skip fgColor-muted", &[SKIP]),
            State::PullOpen => (
                "octicon-git-pull-request open fgColor-open",
                &[PULL_REQUEST],
            ),
            State::PullDraft => (
                "octicon-git-pull-request-draft draft fgColor-muted",
                &[PULL_REQUEST_DRAFT],
            ),
            State::PullMerged => ("octicon-git-merge merged fgColor-done", &[MERGE]),
            State::PullClosed => (
                "octicon-git-pull-request-closed closed fgColor-closed",
                &[PULL_REQUEST_CLOSED],
            ),
            State::Discussion => (
                "octicon-comment-discussion fgColor-muted",
                &[COMMENT_DISCUSSION],
            ),
        }
    }

    fn svg(self) -> String {
        let (classes, paths) = self.icon();
        let paths: String = paths
            .iter()
            .map(|d| format!("<path d=\"{d}\"></path>"))
            .collect();
        format!(
            "<svg class=\"octicon {classes} mr-1\" viewBox=\"0 0 16 16\" version=\"1.1\" width=\"16\" height=\"16\" aria-hidden=\"true\">{paths}</svg>"
        )
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Title {
    pub state: State,
    pub html: String,
    pub shorthand: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Link {
    pub href: String,
    pub text: String,
    at: Option<Place>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Place {
    start: usize,
    text: usize,
    end: usize,
}

fn places(body_html: &str) -> Vec<Place> {
    let after = |from: usize, mark: &str| body_html[from..].find(mark).map(|i| from + i);
    body_html
        .match_indices(LINK)
        .filter_map(|(start, _)| {
            let text = after(start, ">")? + 1;
            let end = after(text, LINK_END)?;
            Some(Place { start, text, end })
        })
        .collect()
}

fn titled(tree: &Tree, link: NodeId) -> bool {
    let mut listed = false;
    let mut at = link;
    while let Some(parent) = tree.parent(at) {
        if tree.has_class(parent, "reference") {
            return false;
        }
        listed |= tree.name(parent) == Some("li");
        at = parent;
    }
    listed && !hidden(tree, link)
}

pub fn listed(body_html: &str, max_depth: usize) -> Vec<Link> {
    let Ok(tree) = html::parse(body_html, max_depth) else {
        return Vec::new();
    };
    let links: Vec<NodeId> = tree
        .elements()
        .filter(|&id| tree.name(id) == Some("a") && tree.has_class(id, "issue-link"))
        .collect();
    let places = places(body_html);
    let found = places.len() == links.len();
    links
        .into_iter()
        .enumerate()
        .filter(|&(_, id)| titled(&tree, id))
        .map(|(i, id)| Link {
            href: tree.attr(id, "href").unwrap_or_default().to_string(),
            text: tree.text_content(id),
            at: found.then(|| places[i]),
        })
        .collect()
}

pub fn expand(
    body_html: &str,
    max_depth: usize,
    mut title: impl FnMut(&Link) -> Option<Title>,
) -> (String, Vec<Link>) {
    let mut out = String::with_capacity(body_html.len());
    let mut plain = Vec::new();
    let mut done = 0;
    for link in listed(body_html, max_depth) {
        let (Some(at), Some(title)) = (link.at, title(&link)) else {
            plain.push(link);
            continue;
        };
        out.push_str(&body_html[done..at.start]);
        out.push_str("<span class=\"reference\">");
        out.push_str(&title.state.svg());
        out.push_str(&body_html[at.start..at.text]);
        out.push_str(&title.html);
        out.push_str("<span class=\"issue-shorthand\">&nbsp;");
        out.push_str(&title.shorthand);
        out.push_str("</span></a></span>");
        done = at.end + LINK_END.len();
    }
    out.push_str(&body_html[done..]);
    (out, plain)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn link(n: u32) -> String {
        format!("<a class=\"issue-link js-issue-link\" data-id=\"{n}\" href=\"https://github.com/o/r/issues/{n}\">#{n}</a>")
    }

    fn numbered(body: &str) -> (String, Vec<String>) {
        let (html, plain) = expand(body, 64, |link| {
            (link.text != "#9").then(|| Title {
                state: State::IssueDraft,
                html: "Use <code>a</code>".to_string(),
                shorthand: link.text.clone(),
            })
        });
        (html, plain.into_iter().map(|link| link.text).collect())
    }

    #[test]
    fn only_shown_references_in_list_items_take_a_title() {
        let titled = |n: u32| {
            let open = link(n);
            let open = open.strip_suffix(&format!("#{n}</a>")).unwrap();
            format!(
                "<span class=\"reference\">{}{open}Use <code>a</code><span class=\"issue-shorthand\">&nbsp;#{n}</span></a></span>",
                State::IssueDraft.svg()
            )
        };
        let body = |a: &str, b: &str, c: &str| {
            format!(
                "<p>{} &amp; <img alt=\"<a class=\"></p><ul><li>See {a}, <strong>{b}</strong> <a href=\"/x\">#4</a></li><li>{}</li></ul><details><summary>s</summary><ul><li>{}</li></ul></details><details open><summary>s</summary><ul><li>{c}</li></ul></details>",
                link(1),
                link(9),
                link(5),
            )
        };
        let plain = body(&link(2), &link(3), &link(6));
        let (html, left) = numbered(&plain);
        assert_eq!(html, body(&titled(2), &titled(3), &titled(6)));
        assert_eq!(left, ["#9"]);
        assert_eq!(numbered(&html), (html.clone(), left));
    }

    #[test]
    fn a_link_in_another_form_stays_plain_and_is_reported() {
        let other = link(2).replace("issue-link js-issue-link", "js-issue-link issue-link");
        let body = format!("<ul><li>{other}</li><li>{}</li></ul>", link(3));
        let left = ["#2".to_string(), "#3".to_string()];
        assert_eq!(numbered(&body), (body.clone(), left.to_vec()));
    }
}
