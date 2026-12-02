pub mod code;
pub mod comment;
mod html;
pub mod markdown;
pub mod marks;
mod octicon;
pub mod review;
#[rustfmt::skip]
mod rules;
pub mod time;

pub use comment::{render_comment, Comment, CommentError, CommentGeometry, Page, Part, Role};
pub use markdown::{
    render_markdown, BlockBox, Geometry, LineBox, MarkdownError, Options, Origin, Rendered, Report,
    TextLines, Warning,
};
pub use review::{
    render_review, render_thread, DiffRow, Event, Person, Review, ReviewGeometry, Side, Thread,
    ThreadGeometry,
};
pub use time::{Instant, TimeError};

pub fn body_text(body_html: &str, max_depth: usize) -> String {
    html::parse(body_html, max_depth).map_or_else(
        |_| body_html.to_string(),
        |tree| tree.text_content(html::Tree::ROOT),
    )
}
