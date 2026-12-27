use super::html::{self, Node, NodeId, Tree};
use crate::limits::LimitError;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RowKind {
    Context,
    Addition,
    Deletion,
    Hunk,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CodeRow {
    pub kind: RowKind,
    pub number: Option<u32>,
    pub other: Option<u32>,
    pub html: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Suggestion {
    pub rows: Vec<CodeRow>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Run {
    pub text: String,
    pub syntax: Vec<String>,
    pub mark: bool,
}

pub fn runs(html: &str, max_depth: usize) -> Result<Vec<Run>, LimitError> {
    let tree = html::parse(html, max_depth)?;
    let mut out = Vec::new();
    walk(&tree, Tree::ROOT, &mut Vec::new(), false, &mut out);
    Ok(out)
}

pub(crate) fn node_runs(tree: &Tree, id: NodeId) -> Vec<Run> {
    let mut out = Vec::new();
    walk(tree, id, &mut Vec::new(), false, &mut out);
    out
}

fn walk(tree: &Tree, id: NodeId, syntax: &mut Vec<String>, mark: bool, out: &mut Vec<Run>) {
    let mut after_text = false;
    for &k in tree.children(id) {
        match tree.node(k) {
            Node::Text(t) => {
                if let Some(last) = out.last_mut().filter(|_| after_text) {
                    last.text.push_str(t);
                } else {
                    out.push(Run {
                        text: t.clone(),
                        syntax: syntax.clone(),
                        mark,
                    });
                }
                after_text = true;
            }
            Node::Element { .. } => {
                let class = tree.attr(k, "class").unwrap_or("");
                let pl: Vec<&str> = class
                    .split_ascii_whitespace()
                    .filter(|c| c.starts_with("pl-"))
                    .collect();
                let x = class.split_ascii_whitespace().any(|c| c == "x");
                let before = syntax.len();
                syntax.extend(pl.iter().map(|c| c.to_string()));
                walk(tree, k, syntax, mark || x, out);
                syntax.truncate(before);
                after_text = false;
            }
            _ => {}
        }
    }
}

pub fn text_of(html: &str, max_depth: usize) -> Result<String, LimitError> {
    Ok(runs(html, max_depth)?.into_iter().map(|r| r.text).collect())
}

fn escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            _ => out.push(c),
        }
    }
    out
}

pub fn to_html(runs: &[Run]) -> String {
    let mut out = String::new();
    for r in runs {
        if r.text.is_empty() {
            continue;
        }
        let mut classes: Vec<&str> = r.syntax.iter().map(String::as_str).collect();
        if r.mark {
            classes.push("x");
        }
        if classes.is_empty() {
            out.push_str(&escape(&r.text));
        } else {
            out.push_str("<span class=\"");
            out.push_str(&classes.join(" "));
            out.push_str("\">");
            out.push_str(&escape(&r.text));
            out.push_str("</span>");
        }
    }
    out
}

pub fn mark(runs: &[Run], ranges: &[(usize, usize)]) -> Vec<Run> {
    let inside = |p: usize| ranges.iter().any(|&(a, b)| p >= a && p < b);
    let mut out: Vec<Run> = Vec::new();
    let mut pos = 0;
    for r in runs {
        for (i, ch) in r.text.char_indices() {
            let marked = r.mark || inside(pos + i);
            match out.last_mut() {
                Some(last) if i > 0 && last.mark == marked => last.text.push(ch),
                _ => out.push(Run {
                    text: ch.to_string(),
                    syntax: r.syntax.clone(),
                    mark: marked,
                }),
            }
        }
        pos += r.text.len();
    }
    out
}

fn lines_of(tree: &Tree, pre: NodeId) -> Vec<Vec<Run>> {
    let mut lines = vec![Vec::new()];
    for run in node_runs(tree, pre) {
        let mut parts = run.text.split('\n').peekable();
        while let Some(part) = parts.next() {
            if let Some(line) = lines.last_mut().filter(|_| !part.is_empty()) {
                line.push(Run {
                    text: part.to_string(),
                    syntax: run.syntax.clone(),
                    mark: run.mark,
                });
            }
            if parts.peek().is_some() {
                lines.push(Vec::new());
            }
        }
    }
    if lines.last().is_some_and(Vec::is_empty) && lines.len() > 1 {
        lines.pop();
    }
    lines
}

pub fn highlighted_blocks(html: &str, max_depth: usize) -> Result<Vec<Vec<Vec<Run>>>, LimitError> {
    let tree = html::parse(html, max_depth)?;
    let mut blocks = Vec::new();
    let mut stack = vec![Tree::ROOT];
    while let Some(id) = stack.pop() {
        if tree.name(id) == Some("pre") {
            blocks.push(lines_of(&tree, id));
            continue;
        }
        stack.extend(tree.children(id).iter().rev());
    }
    Ok(blocks)
}

pub(crate) fn parse_blob(tree: &Tree, blob: NodeId) -> Suggestion {
    let mut rows = Vec::new();
    let mut stack = vec![blob];
    let mut trs = Vec::new();
    while let Some(id) = stack.pop() {
        if tree.name(id) == Some("tr") {
            trs.push(id);
            continue;
        }
        stack.extend(tree.children(id).iter().rev());
    }
    for tr in trs {
        let cells: Vec<NodeId> = tree
            .children(tr)
            .iter()
            .copied()
            .filter(|&c| tree.name(c) == Some("td"))
            .collect();
        let [num, code] = cells[..] else { continue };
        let kind = if tree.has_class(code, "blob-code-deletion") {
            RowKind::Deletion
        } else {
            RowKind::Addition
        };
        let number = if tree.has_class(num, "blob-num-hidden") {
            None
        } else {
            tree.attr(num, "data-line-number")
                .and_then(|n| n.parse().ok())
        };
        rows.push(CodeRow {
            kind,
            number,
            other: None,
            html: to_html(&node_runs(tree, code)),
        });
    }
    Suggestion { rows }
}

pub fn posted_suggestions(
    body_html: &str,
    max_depth: usize,
) -> Result<Vec<Suggestion>, LimitError> {
    let tree = html::parse(body_html, max_depth)?;
    let mut out = Vec::new();
    let mut stack = vec![Tree::ROOT];
    while let Some(id) = stack.pop() {
        if tree.has_class(id, "js-suggested-changes-blob") {
            out.push(parse_blob(&tree, id));
            continue;
        }
        stack.extend(tree.children(id).iter().rev());
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn marks_split_runs_at_their_edges() {
        let r = runs("a <span class=\"pl-k\">let</span> b", 32).unwrap();
        let m = mark(&r, &[(3, 6)]);
        assert_eq!(
            to_html(&m),
            "a <span class=\"pl-k\">l</span><span class=\"pl-k x\">et</span><span class=\"x\"> </span>b"
        );
        assert_eq!(text_of(&to_html(&m), 32).unwrap(), "a let b");
    }

    #[test]
    fn each_span_stays_a_run_of_its_own() {
        let html = "f<span class=\"pl-kos\">(</span><span class=\"pl-kos\">)</span>";
        let r = runs(html, 32).unwrap();
        assert_eq!(to_html(&r), html);
        assert_eq!(
            to_html(&mark(&r, &[(1, 3)])),
            "f<span class=\"pl-kos x\">(</span><span class=\"pl-kos x\">)</span>"
        );
    }

    #[test]
    fn highlighted_blocks_split_lines_inside_spans() {
        let blocks = highlighted_blocks(
            "<div class=\"highlight\"><pre><span class=\"pl-c\">/* a\nb */</span>\nc\n</pre></div><pre>d</pre>",
            32,
        )
        .unwrap();
        assert_eq!(blocks.len(), 2);
        let lines = &blocks[0];
        let text: Vec<String> = lines
            .iter()
            .map(|l| l.iter().map(|r| r.text.as_str()).collect())
            .collect();
        assert_eq!(text, ["/* a", "b */", "c"]);
        assert_eq!(lines[1][0].syntax, ["pl-c"]);
    }
}
