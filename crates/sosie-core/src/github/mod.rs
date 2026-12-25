mod checkbox;
pub mod code;
pub mod comment;
mod grid;
pub(crate) mod html;
pub mod markdown;
pub mod marks;
pub mod markup;
pub mod media;
mod octicon;
pub mod reactions;
pub mod reference;
pub mod review;
#[rustfmt::skip]
mod rules;
mod skip_ink;
mod soft_wrap;
pub mod time;
pub mod warning;

pub use comment::{render_comment, Comment, CommentError, CommentGeometry, Page, Part, Role};
pub use markdown::{
    render_markdown, BlockBox, Checkbox, Dispatch, Geometry, LineBox, MarkdownError, Options,
    Origin, Outcome, Rendered, Report, Surface, TextLines, Warning,
};
pub use reactions::{Reaction, ReactionGeometry, Reactions};
pub use review::{
    render_review, render_thread, DiffRow, Event, Person, Review, ReviewGeometry, Side, Thread,
    ThreadGeometry,
};
pub use time::{Instant, TimeError};
pub use warning::{Impact, WarningCode};

use crate::fonts::Pack;

pub fn body_text(body_html: &str, max_depth: usize) -> String {
    html::parse(body_html, max_depth).map_or_else(
        |_| body_html.to_string(),
        |tree| tree.text_content(html::Tree::ROOT),
    )
}

pub fn style_packs(html: &str, max_depth: usize) -> &'static [Pack] {
    match html::parse(html, max_depth) {
        Ok(tree) if italic_mono(&tree, html::Tree::ROOT, false, false) => &Pack::MONO_ITALIC,
        _ => &[],
    }
}

fn italic_mono(tree: &html::Tree, id: html::NodeId, mono: bool, italic: bool) -> bool {
    tree.children(id).iter().any(|&k| match tree.node(k) {
        html::Node::Text(t) => mono && italic && !t.is_empty(),
        html::Node::Element { name, .. } => {
            let classes = tree.attr(k, "class").unwrap_or("");
            let syntax = classes.split_ascii_whitespace().any(italic_syntax);
            italic_mono(
                tree,
                k,
                mono || syntax || matches!(name.as_str(), "code" | "tt" | "pre" | "samp"),
                italic || syntax || matches!(name.as_str(), "em" | "i" | "dt" | "var"),
            )
        }
        _ => false,
    })
}

fn italic_syntax(class: &str) -> bool {
    [&rules::LIGHT, &rules::DARK]
        .iter()
        .any(|pal| pal.syntax.iter().any(|s| s.italic && s.class == class))
}
