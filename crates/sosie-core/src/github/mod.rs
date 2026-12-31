mod checkbox;
pub mod code;
pub mod comment;
pub mod file_page;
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

pub fn body_text(body_html: &str, max_depth: usize) -> String {
    html::parse(body_html, max_depth).map_or_else(
        |_| body_html.to_string(),
        |tree| tree.text_content(html::Tree::ROOT),
    )
}
