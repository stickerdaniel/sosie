mod html;
pub mod markdown;
#[rustfmt::skip]
mod rules;

pub use markdown::{
    render_markdown, BlockBox, Geometry, LineBox, MarkdownError, Options, Rendered, Report,
    TextLines, Warning,
};
