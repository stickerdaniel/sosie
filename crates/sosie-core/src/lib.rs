#![forbid(unsafe_code)]

mod blink_ascii;
pub mod chart;
pub mod color;
pub mod display;
pub mod fonts;
pub mod github;
pub mod limits;
mod linebreak;
pub mod paint;
mod punctuation;
mod script;
mod shape;
pub mod text;

pub use chart::{
    Chart, ChartError, Metric, MetricError, Palette, Rendered, Theme, Tone, WrappedName,
};
pub use color::Rgba;
pub use display::{Corner, DisplayList, GlyphPos, Item, Notdef, Radii, Rect, Shape};
pub use fonts::{FaceId, Family, FamilyList, FontError, Fonts, Pack};
pub use limits::{LimitError, Limits, MAX_ATOM_PX};
pub use paint::{
    decode_image, decode_media, encode, encode_png, rasterize, rasterize_png, Bitmap, EncodeError,
    Format, ImageError, Pixmap, RenderError, WEBP_MAX_SIDE,
};
pub use text::{
    layout, Advances, Direction, Inline, InlineBackground, InlineBox, LayoutError, Line, Offset,
    OverflowWrap, Paragraph, PlacedBox, Segment, TextLayout, TextStyle, WhiteSpace, WordBreak,
    MAX_FONT_SIZE, MIN_FONT_SIZE,
};
