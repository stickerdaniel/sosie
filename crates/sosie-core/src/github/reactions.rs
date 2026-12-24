use super::comment::{CommentError, Painter, Text};
use super::rules;
use crate::chart::Theme;
use crate::color::Rgba;
use crate::display::{Item, Radii, Rect, Shape};
use crate::limits::Limits;
use crate::paint::{decode_media, mip, Bitmap};
use std::sync::{Arc, OnceLock};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Reaction {
    ThumbsUp,
    ThumbsDown,
    Laugh,
    Hooray,
    Confused,
    Heart,
    Rocket,
    Eyes,
}

impl Reaction {
    pub const ALL: [Reaction; 8] = [
        Reaction::ThumbsUp,
        Reaction::ThumbsDown,
        Reaction::Laugh,
        Reaction::Hooray,
        Reaction::Confused,
        Reaction::Heart,
        Reaction::Rocket,
        Reaction::Eyes,
    ];

    pub fn key(self) -> &'static str {
        match self {
            Reaction::ThumbsUp => "+1",
            Reaction::ThumbsDown => "-1",
            Reaction::Laugh => "laugh",
            Reaction::Hooray => "hooray",
            Reaction::Confused => "confused",
            Reaction::Heart => "heart",
            Reaction::Rocket => "rocket",
            Reaction::Eyes => "eyes",
        }
    }

    pub fn emoji(self) -> &'static str {
        match self {
            Reaction::ThumbsUp => "\u{1f44d}",
            Reaction::ThumbsDown => "\u{1f44e}",
            Reaction::Laugh => "\u{1f604}",
            Reaction::Hooray => "\u{1f389}",
            Reaction::Confused => "\u{1f615}",
            Reaction::Heart => "\u{2764}\u{fe0f}",
            Reaction::Rocket => "\u{1f680}",
            Reaction::Eyes => "\u{1f440}",
        }
    }

    fn webp(self) -> &'static [u8] {
        match self {
            Reaction::ThumbsUp => include_bytes!("../../../../assets/github/reactions/1f44d.webp"),
            Reaction::ThumbsDown => {
                include_bytes!("../../../../assets/github/reactions/1f44e.webp")
            }
            Reaction::Laugh => include_bytes!("../../../../assets/github/reactions/1f604.webp"),
            Reaction::Hooray => include_bytes!("../../../../assets/github/reactions/1f389.webp"),
            Reaction::Confused => include_bytes!("../../../../assets/github/reactions/1f615.webp"),
            Reaction::Heart => include_bytes!("../../../../assets/github/reactions/2764.webp"),
            Reaction::Rocket => include_bytes!("../../../../assets/github/reactions/1f680.webp"),
            Reaction::Eyes => include_bytes!("../../../../assets/github/reactions/1f440.webp"),
        }
    }

    fn bitmap(self) -> Bitmap {
        static DECODED: OnceLock<Vec<Bitmap>> = OnceLock::new();
        let all = DECODED.get_or_init(|| {
            Reaction::ALL
                .iter()
                .map(|r| {
                    decode_media(r.webp(), &Limits::default()).expect("a reaction image decodes")
                })
                .collect()
        });
        all[self as usize].clone()
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Reactions(pub [u32; 8]);

impl Reactions {
    pub const NONE: Reactions = Reactions([0; 8]);

    pub fn count(&self, r: Reaction) -> u32 {
        self.0[r as usize]
    }

    pub fn with(mut self, r: Reaction, count: u32) -> Reactions {
        self.0[r as usize] = count;
        self
    }

    pub fn is_empty(&self) -> bool {
        self.0.iter().all(|&c| c == 0)
    }

    fn present(&self) -> impl Iterator<Item = (Reaction, u32)> + '_ {
        Reaction::ALL
            .into_iter()
            .map(|r| (r, self.count(r)))
            .filter(|&(_, c)| c > 0)
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Pill {
    pub reaction: Reaction,
    pub rect: Rect,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ReactionGeometry {
    pub row: Rect,
    pub pills: Vec<Pill>,
    pub all: Option<Rect>,
}

impl ReactionGeometry {
    pub(crate) fn moved(self, dx: f32, dy: f32) -> ReactionGeometry {
        ReactionGeometry {
            row: self.row.moved(dx, dy),
            pills: self
                .pills
                .into_iter()
                .map(|p| Pill {
                    rect: p.rect.moved(dx, dy),
                    ..p
                })
                .collect(),
            all: self.all.map(|r| r.moved(dx, dy)),
        }
    }
}

pub(crate) const ROW_HEIGHT: f32 = 26.0;
pub(crate) const ROW_BOTTOM: f32 = 16.0;
pub(crate) const ROW_GAP: f32 = 8.0;
pub(crate) const BAR_GAP: f32 = 12.0;
const PILL_GAP: f32 = 4.0;
const PILL_FIXED: f32 = 36.0;
const EMOJI: f32 = 12.0;
const EMOJI_X: f32 = 7.0;
const EMOJI_Y: f32 = 6.0;
const COUNT_X: f32 = 27.0;
const COLLAPSE_HEIGHT: f32 = 40.0;
const COLLAPSE_SHARE: f64 = 0.7;
const ALL_TEXT: &str = "All reactions";
const ALL_HEIGHT: f32 = 21.0;
const BAR_HEIGHT: f32 = 28.0;
const BAR_PADDING: f32 = 9.0;
const BAR_GAP_X: f32 = 4.0;

fn image(p: &mut Painter<'_>, r: Reaction, rect: Rect) {
    let side = (EMOJI * p.dpr).round() as u32;
    let rect = p.rect(rect);
    p.items.push(Item::Image {
        rect,
        clip: Shape {
            rect,
            radii: Radii::default(),
        },
        bitmap: Arc::new(mip(r.bitmap(), side, side)),
    });
}

pub(crate) fn rails_row(
    p: &mut Painter<'_>,
    theme: Theme,
    reactions: &Reactions,
    x: f32,
    y: f32,
    width: f32,
) -> Result<Option<ReactionGeometry>, CommentError> {
    if reactions.is_empty() {
        return Ok(None);
    }
    let (border, muted, accent) = match theme {
        Theme::Light => (
            super::comment::LIGHT.border,
            super::comment::LIGHT.muted,
            rules::LIGHT.accent,
        ),
        Theme::Dark => (
            super::comment::DARK.border,
            super::comment::DARK.muted,
            rules::DARK.accent,
        ),
    };
    let count_style = p.style(12.0, ROW_HEIGHT, 400, muted);
    let pills: Vec<(Reaction, Text, f32)> = reactions
        .present()
        .map(|(r, c)| {
            p.text(&c.to_string(), count_style.clone(), count_style.clone())
                .map(|t| {
                    let w = PILL_FIXED + t.width;
                    (r, t, w)
                })
        })
        .collect::<Result<_, _>>()?;
    let (shown, all) = collapse(p, &pills, width, accent)?;
    let any = shown.iter().any(|&s| s);
    let height = if any { ROW_HEIGHT } else { ALL_HEIGHT };
    let mut at = x;
    let mut out = Vec::new();
    for ((r, t, w), show) in pills.iter().zip(&shown) {
        if !show {
            continue;
        }
        let rect = Rect {
            x: at,
            y,
            w: *w,
            h: ROW_HEIGHT,
        };
        p.border(rect, Radii::all(ROW_HEIGHT / 2.0), border);
        image(
            p,
            *r,
            Rect {
                x: at + EMOJI_X,
                y: y + EMOJI_Y,
                w: EMOJI,
                h: EMOJI,
            },
        );
        p.paint_text(t, at + COUNT_X, y + 1.0, None);
        out.push(Pill { reaction: *r, rect });
        at += w + PILL_GAP;
    }
    let all = all.map(|t| {
        let top = y + (height - ALL_HEIGHT) / 2.0;
        p.paint_text(&t, at, top, None);
        Rect {
            x: at,
            y: top,
            w: t.width,
            h: ALL_HEIGHT,
        }
    });
    let right = all.map_or(at, |a| a.x + a.w);
    Ok(Some(ReactionGeometry {
        row: Rect {
            x,
            y,
            w: (right - x).min(width),
            h: height,
        },
        pills: out,
        all,
    }))
}

type Shown = (Vec<bool>, Option<Text>);

fn collapse(
    p: &Painter<'_>,
    pills: &[(Reaction, Text, f32)],
    width: f32,
    accent: Rgba,
) -> Result<Shown, CommentError> {
    let mut lines = 1;
    let mut at = 0.0;
    for (.., w) in pills {
        if at > 0.0 && at + w + PILL_GAP > width {
            lines += 1;
            at = 0.0;
        }
        at += w + PILL_GAP;
    }
    let height = lines as f32 * ROW_HEIGHT;
    if height <= COLLAPSE_HEIGHT {
        return Ok((vec![true; pills.len()], None));
    }
    let budget = COLLAPSE_SHARE * f64::from(width.round());
    let client: f64 = pills
        .iter()
        .map(|(.., w)| f64::from((w - 2.0).round()))
        .sum();
    if budget >= client {
        return Ok((vec![true; pills.len()], None));
    }
    let style = p.style(14.0, ALL_HEIGHT, 500, accent);
    let link = p.text(ALL_TEXT, style.clone(), style)?;
    let mut left = budget - f64::from(link.width.round());
    let shown = pills
        .iter()
        .map(|(.., w)| {
            let size = f64::from(w.round());
            let show = size <= left;
            left -= size;
            show
        })
        .collect();
    Ok((shown, Some(link)))
}

pub(crate) fn primer_bar(
    p: &mut Painter<'_>,
    theme: Theme,
    reactions: &Reactions,
    x: f32,
    y: f32,
    width: f32,
) -> Result<Option<ReactionGeometry>, CommentError> {
    if reactions.is_empty() {
        return Ok(None);
    }
    let (fill, border, muted) = match theme {
        Theme::Light => (
            Rgba::hex(0xeff2f5),
            super::comment::LIGHT.border,
            super::comment::LIGHT.muted,
        ),
        Theme::Dark => (
            Rgba::hex(0x212830),
            super::comment::DARK.border,
            super::comment::DARK.muted,
        ),
    };
    let emoji_style = p.style(12.0, 18.0, 500, muted);
    let count_style = p.style(12.0, 19.5, 500, muted);
    let mut out = Vec::new();
    let mut at = x;
    let mut top = y;
    for (r, c) in reactions.present() {
        let emoji = p.text(r.emoji(), emoji_style.clone(), emoji_style.clone())?;
        let count = p.text(&c.to_string(), count_style.clone(), count_style.clone())?;
        let w = 2.0 * BAR_PADDING + emoji.width + BAR_GAP_X + count.width;
        if at > x && at + w > x + width {
            at = x;
            top += BAR_HEIGHT + BAR_GAP_X;
        }
        let rect = Rect {
            x: at,
            y: top,
            w,
            h: BAR_HEIGHT,
        };
        let shape = Shape {
            rect: p.rect(rect),
            radii: Radii::all(BAR_HEIGHT / 2.0),
        };
        p.items.push(Item::Fill {
            shape: shape.under_border(1.0, border),
            color: fill,
        });
        p.border(rect, Radii::all(BAR_HEIGHT / 2.0), border);
        p.paint_text(&emoji, at + BAR_PADDING, top + 5.0, None);
        p.paint_text(
            &count,
            at + BAR_PADDING + emoji.width + BAR_GAP_X,
            top + 4.25,
            None,
        );
        out.push(Pill { reaction: r, rect });
        at += w + BAR_GAP_X;
    }
    Ok(Some(ReactionGeometry {
        row: Rect {
            x,
            y,
            w: width,
            h: top + BAR_HEIGHT - y,
        },
        pills: out,
        all: None,
    }))
}
