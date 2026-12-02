use sosie_core::github::code::{self, CodeRow, RowKind, Suggestion};
use sosie_core::github::review::{DiffRow, Event, Side, Thread};
use sosie_resolve::model;

pub(crate) struct Owned {
    rows: Vec<DiffRow>,
    suggestions: Vec<Suggestion>,
}

fn kind(k: model::RowKind) -> RowKind {
    match k {
        model::RowKind::Context => RowKind::Context,
        model::RowKind::Addition => RowKind::Addition,
        model::RowKind::Deletion => RowKind::Deletion,
        model::RowKind::Hunk => RowKind::Hunk,
    }
}

fn side(s: model::Side) -> Side {
    match s {
        model::Side::Left => Side::Left,
        model::Side::Right => Side::Right,
    }
}

pub(crate) fn event(e: model::Event) -> Event {
    match e {
        model::Event::Comment => Event::Comment,
        model::Event::Approve => Event::Approve,
        model::Event::RequestChanges => Event::RequestChanges,
    }
}

pub(crate) fn owned(t: &model::Thread) -> Owned {
    Owned {
        rows: t
            .rows
            .iter()
            .map(|r| DiffRow {
                kind: kind(r.kind),
                left: r.left,
                right: r.right,
                html: r.html.clone(),
                no_newline: r.no_newline,
            })
            .collect(),
        suggestions: t
            .suggestions
            .iter()
            .map(|rows| Suggestion {
                rows: rows
                    .iter()
                    .map(|r| CodeRow {
                        kind: kind(r.kind),
                        number: r.number,
                        other: None,
                        html: r.html.clone(),
                    })
                    .collect(),
            })
            .collect(),
    }
}

pub(crate) fn thread<'a>(t: &'a model::Thread, o: &'a Owned) -> Thread<'a> {
    Thread {
        path: &t.path,
        rows: &o.rows,
        range: t.range.map(|r| (side(r.start), side(r.end))),
        body_html: &t.body.html,
        suggestions: &o.suggestions,
    }
}

pub(crate) fn text(t: &model::Thread, max_depth: usize) -> String {
    let rows = t.rows.iter().map(|r| r.html.as_str());
    let suggested = t.suggestions.iter().flatten().map(|r| r.html.as_str());
    let mut out = t.path.clone();
    for html in rows.chain(suggested) {
        out.push(' ');
        out.push_str(&code::text_of(html, max_depth).unwrap_or_default());
    }
    out
}

pub(crate) fn origin<'a>(
    mut bodies: impl Iterator<Item = &'a model::Html>,
) -> Result<model::Origin, String> {
    let Some(first) = bodies.next() else {
        return Ok(model::Origin::MarkdownEndpoint);
    };
    if bodies.all(|b| b.origin == first.origin) {
        Ok(first.origin)
    } else {
        Err("invalid-input: every body of one review needs the same origin".to_string())
    }
}
