pub mod comment;
mod html;
pub mod markdown;
#[rustfmt::skip]
mod rules;
pub mod time;

pub use comment::{render_comment, Comment, CommentError, CommentGeometry, Page, Part, Role};
pub use markdown::{
    render_markdown, BlockBox, Geometry, LineBox, MarkdownError, Options, Origin, Rendered, Report,
    TextLines, Warning,
};
pub use time::{Instant, TimeError};
