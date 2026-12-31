use super::html::{self, Node, NodeId, Tree};
use super::markdown::{effective_class, syntax_look, Warning};
use super::octicon;
use super::rules::{self, Palette};
use super::warning::WarningCode;
use crate::limits::LimitError;
use crate::paint::css_color;
use std::cell::OnceCell;
use std::fmt;
use std::str::FromStr;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Expect {
    Drawn,
    Consumed,
    Fallback(WarningCode),
    Conditional(WarningCode),
}

#[derive(Clone, Copy)]
enum Value {
    Text,
    Url,
    Flag,
    Integer,
    LineNumber,
    Dir,
    Exact(&'static [&'static str]),
    Word(&'static [&'static str]),
    Style(&'static [(&'static str, &'static [&'static str])]),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Shape {
    AlertTitle,
    Wrapper,
    Clipboard,
    Blob,
    Permalink,
    Video,
    Fold,
    Table,
    Task,
    Empty,
    Label(&'static str),
}

#[derive(Clone, Copy)]
struct Entry {
    selector: &'static str,
    parents: &'static [&'static str],
    classes: &'static [&'static str],
    attrs: &'static [(&'static str, Value)],
    expect: Expect,
    block: bool,
    syntax: bool,
    shape: Option<Shape>,
}

impl Entry {
    const fn new(
        selector: &'static str,
        expect: Expect,
        parents: &'static [&'static str],
    ) -> Entry {
        Entry {
            selector,
            parents,
            classes: &[],
            attrs: &[],
            expect,
            block: false,
            syntax: false,
            shape: None,
        }
    }

    const fn classes(self, classes: &'static [&'static str]) -> Entry {
        Entry { classes, ..self }
    }

    const fn attrs(self, attrs: &'static [(&'static str, Value)]) -> Entry {
        Entry { attrs, ..self }
    }

    const fn block(self) -> Entry {
        Entry {
            block: true,
            ..self
        }
    }

    const fn shape(self, shape: Shape) -> Entry {
        Entry {
            shape: Some(shape),
            ..self
        }
    }

    fn tag(&self) -> &'static str {
        self.selector.split('.').next().unwrap_or(self.selector)
    }

    fn class(&self) -> Option<&'static str> {
        self.selector.split_once('.').map(|(_, c)| c)
    }
}

const ROOT: &str = "#root";
pub(crate) const DISPLAY_FORMULA: &str = "math-renderer.js-display-math";
const ROW: &str = "#row";

const FLOW: &[&str] = &[
    ROOT,
    "li",
    "blockquote",
    "div.markdown-alert",
    "div",
    "details",
    "dd",
    "dt",
];
const HEADING_PARENTS: &[&str] = &[
    ROOT,
    "li",
    "li.task-list-item",
    "blockquote",
    "div.markdown-alert",
    "div",
    "details",
    "dd",
    "dt",
    "th",
    "td",
    "summary",
    HEADING_BLOCK,
];
const HEADING: &[(&str, Value)] = &[BLOCK_DIR, TEXT_ALIGN, ("tabindex", Value::Exact(&["-1"]))];
const PROSE: &[&str] = &[
    ROOT,
    "li",
    "li.task-list-item",
    "blockquote",
    "div.markdown-alert",
    "div",
    "details",
    "dd",
    "dt",
    "th",
    "td",
];
const PANEL_PARENTS: &[&str] = &[
    ROOT,
    "li",
    "li.task-list-item",
    "blockquote",
    "div.markdown-alert",
    "div",
    "details",
    "dd",
    "dt",
    "th",
    "td",
    "h1",
    "h2",
    "h3",
    "h4",
    "h5",
    "h6",
];
const TABLE_PARENTS: &[&str] = &[
    ROOT,
    "ul",
    "ol",
    "li",
    "li.task-list-item",
    "blockquote",
    "div.markdown-alert",
    "div",
    "details",
    "dd",
    "dt",
];
const PARAGRAPH_PARENTS: &[&str] = &[
    ROOT,
    "ul",
    "ol",
    "li",
    "li.task-list-item",
    "blockquote",
    "div.markdown-alert",
    "div",
    "details",
    "dd",
    "dt",
    "th",
    "td",
    "h1",
    "h2",
    "h3",
    "h4",
    "h5",
    "h6",
    "summary",
];
const AROUND_BLOCK: &[&str] = &[
    "strong", "b", "em", "i", "var", "samp", "del", "s", "strike", "ins", "a", "span", "sub", "sup",
];
const FLOWS: &[&str] = &[
    "li",
    "blockquote",
    "div.markdown-alert",
    "div.markdown-heading",
    "div",
    "details",
    "dd",
    "dt",
    "th",
    "td",
];
const TASK_FLOW: &[&str] = &[
    ROOT,
    "li",
    "li.task-list-item",
    "blockquote",
    "div.markdown-alert",
    "div",
    "details",
    "dd",
    "dt",
];
const MAIL: &[&str] = &[ROOT, MAIL_REPLY];
const TASK_LISTS: &[&str] = &["ul.contains-task-list", "ol.contains-task-list"];
const INLINE: &[&str] = &[
    ROOT,
    "blockquote",
    "kbd",
    "p",
    "li",
    "li.task-list-item",
    "h1",
    "h2",
    "h3",
    "h4",
    "h5",
    "h6",
    "th",
    "td",
    "strong",
    "b",
    "em",
    "i",
    "del",
    "s",
    "strike",
    "ins",
    "samp",
    "var",
    "a",
    "summary",
    "sub",
    "sup",
    "a.issue-link",
    REFERENCE,
    "div",
    "details",
    "dd",
    "dt",
    "div.email-fragment",
    "div.email-quoted-reply",
    "div.email-signature-reply",
];
const INLINE_MATH: &[&str] = &[
    "p",
    "li",
    "li.task-list-item",
    "h1",
    "h2",
    "h3",
    "h4",
    "h5",
    "h6",
    "th",
    "td",
    "strong",
    "i",
    "del",
    "s",
    "strike",
    "ins",
    "sub",
    "sup",
    "kbd",
    "samp",
    "var",
    "span",
    "tt",
    "summary",
    "details",
];
const DISPLAY_MATH: &[&str] = &[
    ROOT,
    "p",
    "li",
    "li.task-list-item",
    "blockquote",
    "div.markdown-alert",
    "div",
    "details",
    "dd",
    "dt",
];
const BREAK: &[&str] = &[
    "kbd",
    ROOT,
    "blockquote",
    "p",
    "li",
    "li.task-list-item",
    "h1",
    "h2",
    "h3",
    "h4",
    "h5",
    "h6",
    "th",
    "td",
    "strong",
    "b",
    "em",
    "i",
    "del",
    "s",
    "strike",
    "ins",
    "samp",
    "var",
    "a",
    "summary",
    "sub",
    "sup",
    "div",
    "details",
    "dd",
    "dt",
];
const SPAN_PARENTS: &[&str] = &[
    "pre",
    "code",
    "span",
    "td.blob-code-inner",
    ROW,
    ROOT,
    "kbd",
    "p",
    "li",
    "li.task-list-item",
    "h1",
    "h2",
    "h3",
    "h4",
    "h5",
    "h6",
    "th",
    "td",
    "strong",
    "b",
    "em",
    "i",
    "del",
    "s",
    "strike",
    "ins",
    "samp",
    "var",
    "a",
    "summary",
    "sub",
    "sup",
    "a.issue-link",
    REFERENCE,
    "blockquote",
    "div",
    "details",
    "dd",
    "dt",
];
const TT_PARENTS: &[&str] = &[
    ROOT,
    "blockquote",
    "div",
    "p",
    "li",
    "li.task-list-item",
    "h1",
    "h2",
    "h3",
    "h4",
    "h5",
    "h6",
    "th",
    "td",
    "strong",
    "b",
    "em",
    "i",
    "del",
    "s",
    "strike",
    "ins",
    "samp",
    "var",
    "a",
    "a.commit-link",
    "summary",
    "sub",
    "sup",
];
const SCRIPT_PARENTS: &[&str] = &[
    ROOT,
    "blockquote",
    "p",
    "li",
    "li.task-list-item",
    "h1",
    "h2",
    "h3",
    "h4",
    "h5",
    "h6",
    "th",
    "td",
    "strong",
    "b",
    "em",
    "i",
    "del",
    "s",
    "strike",
    "ins",
    "samp",
    "var",
    "a",
    "a.data-footnote-backref",
    "summary",
    "sub",
    "sup",
    "div",
    "details",
    "dd",
    "dt",
];
const KEY_PARENTS: &[&str] = &[
    ROOT,
    "blockquote",
    "p",
    "li",
    "li.task-list-item",
    "h1",
    "h2",
    "h3",
    "h4",
    "h5",
    "h6",
    "th",
    "td",
    "strong",
    "b",
    "em",
    "i",
    "del",
    "s",
    "strike",
    "ins",
    "samp",
    "var",
    "a",
    "kbd",
    "summary",
    "sub",
    "sup",
    "div",
    "details",
    "dd",
    "dt",
];
const REFERENCE: &str = "span.reference";
const HEADING_BLOCK: &str = "div.markdown-heading";
const ANCHOR: &str = "a.anchor";
const BLOCK_DIR: (&str, Value) = ("dir", Value::Dir);
const ALIGN: &[&str] = &["left", "center", "right"];
const CELL: &[(&str, Value)] = &[
    ("align", Value::Exact(ALIGN)),
    ("valign", Value::Exact(&["top", "middle", "bottom"])),
    ("nowrap", Value::Flag),
    ("width", Value::Text),
    ("colspan", Value::Text),
    ("rowspan", Value::Text),
    ("style", Value::Style(&[("text-align", ALIGN)])),
];
const REL: (&str, Value) = (
    "rel",
    Value::Exact(&[
        "noopener noreferrer nofollow",
        "noopener noreferrer",
        "nofollow",
    ]),
);
const LINK: &[(&str, Value)] = &[
    ("href", Value::Url),
    ("name", Value::Text),
    REL,
    ("target", Value::Exact(&["_blank"])),
    ("id", Value::Text),
    ("aria-describedby", Value::Exact(&["footnote-label"])),
    ("data-footnote-ref", Value::Flag),
    (
        "data-hovercard-type",
        Value::Exact(&["issue", "pull_request", "discussion", "user", "advisory"]),
    ),
    ("data-hovercard-url", Value::Url),
];
const HIGHLIGHT: &[&str] = &["notranslate", "position-relative", "overflow-auto"];
const LANGUAGES: [&str; 6] = [
    "highlight-source-",
    "highlight-text-",
    "highlight-objdump-",
    "highlight-go-",
    "highlight-file-",
    "highlight-config-",
];
const COPY: (&str, Value) = ("data-snippet-clipboard-copy-content", Value::Text);
const OCTICON: &[(&str, Value)] = &[
    ("viewBox", Value::Exact(&["0 0 16 16"])),
    ("version", Value::Exact(&["1.1"])),
    ("width", Value::Exact(&["16"])),
    ("height", Value::Exact(&["16"])),
    ("aria-hidden", Value::Exact(&["true"])),
    ("data-component", Value::Exact(&["Octicon"])),
    ("data-view-component", Value::Exact(&["true"])),
];
const BLOB: &str = "div.js-suggested-changes-blob";
const PERMALINK: &str = "div.Box";
pub(crate) const DOT: &str = "span.circle";
pub(crate) const VIDEO: &str = "details.details-reset";
pub(crate) const MAIL_FOLD: &str = "span.email-hidden-toggle";
pub(crate) const MAIL_REPLY: &str = "div.email-hidden-reply";
const VIDEO_SUMMARY: &str = "summary.py-2";
pub(crate) const LABEL: &str = "a.IssueLabel";

use Expect::{Consumed, Drawn};
const UNSUPPORTED: Expect = Expect::Fallback(WarningCode::UnsupportedElement);
const MEDIA: Expect = Expect::Conditional(WarningCode::MissingMedia);
const MISSING: Expect = Expect::Fallback(WarningCode::MissingMedia);
const TIME: Expect = Expect::Conditional(WarningCode::UnsupportedElement);
const PX: &str = "<px>";
const PERCENT: &str = "<percent>";
const EM: &str = "<em>";
const RATIO: &str = "<ratio>";
const TEXT_ALIGN: (&str, Value) = ("align", Value::Word(&["left", "center", "right", "middle"]));
const COLOR: &str = "<color>";
const NUMBER: &str = "<number>";
const IMAGE: &[(&str, Value)] = &[
    ("alt", Value::Text),
    ("src", Value::Url),
    ("data-canonical-src", Value::Url),
    ("data-animated-image", Value::Flag),
    (
        "align",
        Value::Exact(&["top", "middle", "absmiddle", "center", "bottom", "baseline"]),
    ),
    ("valign", Value::Exact(&["top", "middle", "baseline"])),
    ("width", Value::Text),
    ("height", Value::Text),
    (
        "style",
        Value::Style(&[
            ("max-width", &["100%"]),
            ("width", &[PX, PERCENT, EM]),
            ("height", &["auto", PX, PERCENT, EM]),
            ("max-height", &[PX]),
            ("aspect-ratio", &[RATIO]),
            ("background-color", &["var(--bgcolor-muted)"]),
            ("border-radius", &["6px"]),
        ]),
    ),
];

const ANY: &[(&str, Value)] = &[("title", Value::Text)];

const REGISTRY: &[Entry] = &[
    Entry::new("p", Drawn, PARAGRAPH_PARENTS)
        .attrs(&[BLOCK_DIR, TEXT_ALIGN, ("valign", Value::Text)])
        .block(),
    Entry::new("div", Drawn, PROSE)
        .attrs(&[
            BLOCK_DIR,
            TEXT_ALIGN,
            ("type", Value::Exact(&["discussions-op-text"])),
        ])
        .block(),
    Entry::new("p.markdown-alert-title", Drawn, &["div.markdown-alert"])
        .attrs(&[BLOCK_DIR])
        .block()
        .shape(Shape::AlertTitle),
    Entry::new("h1", Drawn, HEADING_PARENTS)
        .classes(&["heading-element"])
        .attrs(HEADING)
        .block(),
    Entry::new("h2", Drawn, HEADING_PARENTS)
        .classes(&["heading-element"])
        .attrs(HEADING)
        .block(),
    Entry::new("h3", Drawn, HEADING_PARENTS)
        .classes(&["heading-element"])
        .attrs(HEADING)
        .block(),
    Entry::new("h4", Drawn, HEADING_PARENTS)
        .classes(&["heading-element"])
        .attrs(HEADING)
        .block(),
    Entry::new("h5", Drawn, HEADING_PARENTS)
        .classes(&["heading-element"])
        .attrs(HEADING)
        .block(),
    Entry::new("h6", Drawn, HEADING_PARENTS)
        .classes(&["heading-element"])
        .attrs(HEADING)
        .block(),
    Entry::new(HEADING_BLOCK, Drawn, HEADING_PARENTS)
        .attrs(&[BLOCK_DIR])
        .block(),
    Entry::new(ANCHOR, Consumed, &[HEADING_BLOCK]).attrs(&[
        ("id", Value::Text),
        ("aria-label", Value::Text),
        ("href", Value::Url),
    ]),
    Entry::new("span.octicon", Consumed, &[ANCHOR])
        .classes(&["octicon-link"])
        .attrs(&[("aria-hidden", Value::Exact(&["true"]))])
        .shape(Shape::Empty),
    Entry::new("ul", Drawn, PROSE).attrs(&[BLOCK_DIR]).block(),
    Entry::new("ul.contains-task-list", Drawn, PROSE)
        .attrs(&[BLOCK_DIR])
        .block(),
    Entry::new("ol.contains-task-list", Drawn, TASK_FLOW)
        .attrs(&[BLOCK_DIR, ("start", Value::Integer)])
        .block(),
    Entry::new(
        "ol",
        Drawn,
        &[
            ROOT,
            "li",
            TASK_ITEM,
            "blockquote",
            "div.markdown-alert",
            "div",
            "details",
            "dd",
            "dt",
            "section.footnotes",
            "th",
            "td",
        ],
    )
    .attrs(&[BLOCK_DIR, ("start", Value::Integer)])
    .block(),
    Entry::new(
        "li",
        Drawn,
        &["ul", "ol", "ul.contains-task-list", "ol.contains-task-list"],
    )
    .attrs(&[BLOCK_DIR, ("id", Value::Text)])
    .block(),
    Entry::new(TASK_ITEM, Drawn, TASK_LISTS)
        .attrs(&[BLOCK_DIR])
        .block()
        .shape(Shape::Task),
    Entry::new("div.email-fragment", Drawn, MAIL).block(),
    Entry::new("div.email-quoted-reply", Drawn, MAIL).block(),
    Entry::new("div.email-signature-reply", Drawn, MAIL).block(),
    Entry::new(MAIL_REPLY, Drawn, &[ROOT]).block(),
    Entry::new(MAIL_FOLD, Drawn, &[ROOT]).shape(Shape::Fold),
    Entry::new("blockquote", Drawn, TASK_FLOW)
        .attrs(&[BLOCK_DIR])
        .block(),
    Entry::new("hr", Drawn, TASK_FLOW).block(),
    Entry::new(
        "pre",
        Drawn,
        &[
            ROOT,
            "li",
            TASK_ITEM,
            "blockquote",
            "div.markdown-alert",
            "div",
            "details",
            "dd",
            "dt",
            "div.highlight",
            "div.snippet-clipboard-content",
            "th",
            "td",
        ],
    )
    .classes(&["notranslate"])
    .attrs(&[("lang", Value::Text)])
    .block(),
    Entry::new("div.highlight", Drawn, PROSE)
        .classes(HIGHLIGHT)
        .attrs(&[BLOCK_DIR, COPY])
        .block()
        .shape(Shape::Wrapper),
    Entry::new("div.snippet-clipboard-content", Drawn, PROSE)
        .classes(&["notranslate", "position-relative", "overflow-auto"])
        .attrs(&[COPY])
        .block()
        .shape(Shape::Wrapper),
    Entry::new(
        "div.zeroclipboard-container",
        Consumed,
        &["div.highlight", "div.snippet-clipboard-content"],
    )
    .classes(&["position-absolute", "right-0", "top-0"])
    .block()
    .shape(Shape::Clipboard),
    Entry::new("clipboard-copy", Consumed, &["div.zeroclipboard-container"])
        .classes(&[
            "ClipboardButton",
            "btn",
            "btn-invisible",
            "js-clipboard-copy",
            "m-2",
            "p-0",
            "d-flex",
            "flex-justify-center",
            "flex-items-center",
        ])
        .attrs(&[
            ("aria-label", Value::Text),
            ("data-copy-feedback", Value::Text),
            ("data-tooltip-direction", Value::Exact(&["w"])),
            ("value", Value::Text),
            ("tabindex", Value::Exact(&["0"])),
            ("role", Value::Exact(&["button"])),
        ]),
    Entry::new(
        "svg.octicon",
        Consumed,
        &[
            "p.markdown-alert-title",
            "clipboard-copy",
            REFERENCE,
            ANCHOR,
            VIDEO_SUMMARY,
        ],
    )
    .classes(&[
        "octicon-link",
        "mr-1",
        "mr-2",
        "octicon-issue-opened",
        "octicon-issue-closed",
        "octicon-issue-draft",
        "octicon-skip",
        "octicon-git-pull-request",
        "octicon-git-pull-request-draft",
        "octicon-git-pull-request-closed",
        "octicon-git-merge",
        "octicon-comment-discussion",
        "octicon-device-camera-video",
        "open",
        "draft",
        "merged",
        "closed",
        "fgColor-open",
        "fgColor-done",
        "fgColor-closed",
        "fgColor-muted",
        "octicon-info",
        "octicon-light-bulb",
        "octicon-report",
        "octicon-alert",
        "octicon-stop",
        "octicon-copy",
        "js-clipboard-copy-icon",
        "octicon-check",
        "js-clipboard-check-icon",
        "color-fg-success",
        "d-none",
    ])
    .attrs(OCTICON),
    Entry::new("path", Consumed, &["svg.octicon"])
        .attrs(&[("d", Value::Exact(&octicon::IN_BODIES))]),
    Entry::new("div.markdown-alert", Drawn, FLOW)
        .classes(&[
            "markdown-alert-note",
            "markdown-alert-tip",
            "markdown-alert-important",
            "markdown-alert-warning",
            "markdown-alert-caution",
        ])
        .attrs(&[BLOCK_DIR])
        .block(),
    Entry::new("markdown-accessiblity-table", Drawn, TABLE_PARENTS).block(),
    Entry::new("details", Drawn, PANEL_PARENTS)
        .attrs(&[BLOCK_DIR, ("open", Value::Text)])
        .block(),
    Entry::new(VIDEO, Drawn, PANEL_PARENTS)
        .classes(&["border", "rounded-2"])
        .attrs(&[("open", Value::Text)])
        .block()
        .shape(Shape::Video),
    Entry::new(VIDEO_SUMMARY, Consumed, &[VIDEO]).classes(&["tmp-px-3"]),
    Entry::new("span.m-1", Consumed, &[VIDEO_SUMMARY]),
    Entry::new("span.dropdown-caret", Consumed, &[VIDEO_SUMMARY]),
    Entry::new("video", MISSING, &[VIDEO])
        .classes(&["border-top", "d-block", "rounded-bottom-2", "width-fit"])
        .attrs(&[
            ("src", Value::Url),
            ("data-canonical-src", Value::Url),
            ("controls", Value::Exact(&["controls"])),
            ("muted", Value::Exact(&["muted"])),
            (
                "style",
                Value::Style(&[("max-height", &["640px"]), ("min-height", &["200px"])]),
            ),
        ]),
    Entry::new("summary", Drawn, &["details"])
        .attrs(&[BLOCK_DIR])
        .block(),
    Entry::new(
        "table",
        Drawn,
        &[
            ROOT,
            "li",
            "blockquote",
            "div.markdown-alert",
            "div",
            "details",
            "dd",
            "dt",
            "markdown-accessiblity-table",
        ],
    )
    .attrs(&[
        ("role", Value::Exact(&["table"])),
        ("align", Value::Word(&["center"])),
    ])
    .block()
    .shape(Shape::Table),
    Entry::new("thead", Drawn, &["table"]).block(),
    Entry::new(
        "tbody",
        Drawn,
        &["table", "table.d-table", "table.js-file-line-container"],
    )
    .block(),
    Entry::new("tr", Drawn, &["thead", "tbody"]).block(),
    Entry::new("th", Drawn, &["tr"]).attrs(CELL).block(),
    Entry::new("td", Drawn, &["tr"]).attrs(CELL).block(),
    Entry::new(PERMALINK, Drawn, TASK_FLOW)
        .classes(&["Box--condensed", "my-2"])
        .block()
        .shape(Shape::Permalink),
    Entry::new("div.Box-header", Consumed, &[PERMALINK])
        .classes(&["f6"])
        .block(),
    Entry::new("p.mb-0", Drawn, &["div.Box-header"])
        .classes(&["text-bold", "color-fg-muted"])
        .block(),
    Entry::new("a.commit-tease-sha", Drawn, &["p.mb-0"])
        .classes(&["Link--inTextBlock"])
        .attrs(&[("href", Value::Url), ("data-pjax", Value::Exact(&["true"]))]),
    Entry::new("div.Box-body", Consumed, &[PERMALINK])
        .classes(&["p-0", "blob-wrapper", "blob-wrapper-embedded", "data"])
        .attrs(&[("itemprop", Value::Exact(&["text"]))])
        .block(),
    Entry::new("table.js-file-line-container", Consumed, &["div.Box-body"])
        .classes(&["highlight", "tab-size", "mb-0"])
        .attrs(&[
            ("data-tab-size", Value::Integer),
            ("data-paste-markdown-skip", Value::Flag),
        ])
        .block(),
    Entry::new(BLOB, Drawn, FLOW)
        .classes(&[
            "my-2",
            "border",
            "rounded-2",
            "diff-view",
            "js-check-hidden-unicode",
        ])
        .attrs(&[("id", Value::Text)])
        .block()
        .shape(Shape::Blob),
    Entry::new("div.f6", Consumed, &[BLOB])
        .classes(&["p-2", "lh-condensed", "border-bottom", "d-flex"])
        .block(),
    Entry::new("div.flex-auto", Consumed, &["div.f6"])
        .classes(&["flex-items-center", "color-fg-muted"])
        .block()
        .shape(Shape::Label("Suggested change")),
    Entry::new("div.blob-wrapper", Consumed, &[BLOB])
        .classes(&["data", "file", "rounded-0"])
        .attrs(&[
            ("itemprop", Value::Exact(&["text"])),
            (
                "style",
                Value::Style(&[
                    ("margin", &["0"]),
                    ("border", &["none"]),
                    ("overflow-y", &["visible"]),
                    ("overflow-x", &["auto"]),
                ]),
            ),
        ])
        .block(),
    Entry::new("div.js-apply-changes", Consumed, &[BLOB]).block(),
    Entry::new("table.d-table", Consumed, &["div.blob-wrapper"])
        .classes(&["tab-size", "mb-0", "width-full"])
        .attrs(&[("data-paste-markdown-skip", Value::Flag)])
        .block(),
    Entry::new("tr.border-0", Consumed, &["tbody"]).block(),
    Entry::new("td.blob-num", Drawn, &["tr.border-0"])
        .classes(&[
            "blob-num-addition",
            "blob-num-deletion",
            "blob-num-hidden",
            "text-right",
            "border-0",
            "px-2",
            "py-1",
            "lh-default",
            "tmp-px-3",
            "py-0",
            "color-bg-default",
        ])
        .attrs(&[("data-line-number", Value::LineNumber), ("id", Value::Text)])
        .block()
        .shape(Shape::Empty),
    Entry::new("td.blob-code-inner", Drawn, &["tr.border-0"])
        .classes(&[
            "border-0",
            "px-2",
            "py-1",
            "blob-code-addition",
            "blob-code-deletion",
            "js-blob-code-addition",
            "js-blob-code-deletion",
            "blob-code-marker-addition",
            "blob-code-marker-deletion",
            "blob-code",
            "tmp-px-3",
            "py-0",
            "color-bg-default",
            "js-file-line",
        ])
        .attrs(&[("id", Value::Text)])
        .block(),
    Entry::new("strong", Drawn, INLINE),
    Entry::new("b", Drawn, INLINE),
    Entry::new("em", Drawn, INLINE),
    Entry::new("i", Drawn, INLINE),
    Entry::new("del", Drawn, INLINE),
    Entry::new("s", Drawn, INLINE),
    Entry::new("strike", Drawn, INLINE),
    Entry::new("ins", Drawn, INLINE),
    Entry::new("samp", Drawn, INLINE),
    Entry::new("var", Drawn, INLINE),
    Entry::new("tt", Drawn, TT_PARENTS),
    Entry::new("br", Drawn, BREAK),
    Entry::new(
        "code",
        Drawn,
        &[
            "kbd",
            ROOT,
            "blockquote",
            "p",
            "li",
            "li.task-list-item",
            "h1",
            "h2",
            "h3",
            "h4",
            "h5",
            "h6",
            "th",
            "td",
            "strong",
            "b",
            "em",
            "i",
            "del",
            "s",
            "strike",
            "ins",
            "samp",
            "var",
            "a",
            "a.issue-link",
            "pre",
            "summary",
            "sub",
            "sup",
            "div",
            "details",
            "dd",
            "dt",
        ],
    )
    .classes(&["notranslate"])
    .attrs(&[("dir", Value::Exact(&["ltr"]))]),
    Entry::new(
        "a",
        Drawn,
        &[
            "kbd",
            ROOT,
            MAIL_FOLD,
            "div.email-fragment",
            "div.email-quoted-reply",
            "div.email-signature-reply",
            "blockquote",
            "p",
            "li",
            "li.task-list-item",
            "h1",
            "h2",
            "h3",
            "h4",
            "h5",
            "h6",
            "th",
            "td",
            "strong",
            "b",
            "em",
            "i",
            "del",
            "s",
            "strike",
            "ins",
            "samp",
            "var",
            "sub",
            "sup",
            "p.mb-0",
            "summary",
            "div",
            "details",
            "dd",
            "dt",
        ],
    )
    .attrs(LINK),
    Entry::new("a.user-mention", Drawn, INLINE)
        .classes(&["notranslate"])
        .attrs(&[
            ("href", Value::Url),
            (
                "data-hovercard-type",
                Value::Exact(&["user", "organization", "copilot"]),
            ),
            ("data-hovercard-url", Value::Url),
            ("data-octo-click", Value::Exact(&["hovercard-link-click"])),
            ("data-octo-dimensions", Value::Exact(&["link_type:self"])),
        ]),
    Entry::new("a.team-mention", Drawn, INLINE)
        .classes(&["js-team-mention", "notranslate"])
        .attrs(&[
            ("href", Value::Url),
            ("data-error-text", Value::Text),
            ("data-hovercard-type", Value::Exact(&["team"])),
            ("data-hovercard-url", Value::Url),
            ("data-id", Value::Text),
            ("data-permission-text", Value::Text),
            ("data-url", Value::Url),
        ]),
    Entry::new(REFERENCE, Drawn, INLINE),
    Entry::new("span.issue-shorthand", Drawn, &["a.issue-link"]),
    Entry::new("a.issue-link", Drawn, INLINE)
        .classes(&["js-issue-link", "notranslate"])
        .attrs(&[
            REL,
            ("href", Value::Url),
            ("data-error-text", Value::Text),
            (
                "data-hovercard-type",
                Value::Exact(&["issue", "pull_request", "discussion"]),
            ),
            ("data-hovercard-url", Value::Url),
            ("data-id", Value::Text),
            ("data-permission-text", Value::Text),
            ("data-url", Value::Url),
        ]),
    Entry::new(LABEL, Drawn, INLINE)
        .classes(&["Label--inline", "hx_IssueLabel"])
        .attrs(&[
            ("href", Value::Url),
            ("id", Value::Text),
            ("data-name", Value::Text),
            ("data-view-component", Value::Exact(&["true"])),
            (
                "style",
                Value::Style(&[
                    ("--label-r", &[NUMBER]),
                    ("--label-g", &[NUMBER]),
                    ("--label-b", &[NUMBER]),
                    ("--label-h", &[NUMBER]),
                    ("--label-s", &[NUMBER]),
                    ("--label-l", &[NUMBER]),
                ]),
            ),
        ]),
    Entry::new("tool-tip", Consumed, INLINE)
        .classes(&["position-absolute", "sr-only"])
        .attrs(&[
            ("id", Value::Text),
            ("for", Value::Text),
            ("popover", Value::Exact(&["manual"])),
            ("data-direction", Value::Text),
            ("data-type", Value::Text),
            ("data-view-component", Value::Exact(&["true"])),
        ]),
    Entry::new("a.commit-link", Drawn, INLINE).attrs(&[
        ("href", Value::Url),
        ("data-hovercard-type", Value::Exact(&["commit"])),
        ("data-hovercard-url", Value::Url),
    ]),
    Entry::new("span.issue-keyword", Drawn, INLINE)
        .classes(&["tooltipped", "tooltipped-se"])
        .attrs(&[("aria-label", Value::Text)]),
    Entry::new("relative-time", TIME, INLINE).attrs(&[("datetime", Value::Text)]),
    Entry::new("g-emoji", Drawn, INLINE)
        .classes(&["g-emoji"])
        .attrs(&[("alias", Value::Text)]),
    Entry {
        syntax: true,
        ..Entry::new("span", Drawn, SPAN_PARENTS).classes(&["x", "x-first", "x-last"])
    },
    Entry::new(DOT, Drawn, &["code"])
        .classes(&["border", "color-border-subtle", "d-inline-block", "ml-1"])
        .attrs(&[(
            "style",
            Value::Style(&[
                ("background-color", &[COLOR]),
                ("height", &["8px"]),
                ("width", &["8px"]),
            ]),
        )])
        .shape(Shape::Empty),
    Entry::new("img", MEDIA, &["a", "sup", "picture"])
        .classes(&["js-gh-image-fallback"])
        .attrs(IMAGE),
    Entry::new("img.emoji", MEDIA, INLINE).attrs(&[
        ("alt", Value::Text),
        ("src", Value::Url),
        ("width", Value::Integer),
        ("height", Value::Integer),
        ("align", Value::Exact(&["absmiddle"])),
    ]),
    Entry::new(
        "themed-picture",
        MEDIA,
        &[
            ROOT,
            "p",
            "div",
            "h1",
            "h2",
            "h3",
            "blockquote",
            "td",
            "th",
            "a",
            "strong",
            "sup",
        ],
    )
    .attrs(&[("data-catalyst-inline", Value::Exact(&["true"]))]),
    Entry::new("picture", MEDIA, &["themed-picture"]),
    Entry::new("source", MEDIA, &["picture"]).attrs(&[
        (
            "media",
            Value::Exact(&[
                "(prefers-color-scheme: dark)",
                "(prefers-color-scheme: light)",
            ]),
        ),
        ("srcset", Value::Url),
        ("data-canonical-src", Value::Url),
    ]),
    Entry::new(TASK_CHECKBOX, Drawn, &[TASK_ITEM, "p"]).attrs(&[
        ("type", Value::Exact(&["checkbox"])),
        ("checked", Value::Flag),
        ("disabled", Value::Flag),
        ("id", Value::Text),
        ("aria-label", Value::Text),
    ]),
    Entry::new("kbd", Drawn, KEY_PARENTS).attrs(&[TEXT_ALIGN]),
    Entry::new("math-renderer.js-inline-math", UNSUPPORTED, INLINE_MATH).attrs(&[
        ("data-run-id", Value::Text),
        ("style", Value::Style(&[("display", &["inline-block"])])),
    ]),
    Entry::new(DISPLAY_FORMULA, UNSUPPORTED, DISPLAY_MATH).attrs(&[
        ("data-run-id", Value::Text),
        ("style", Value::Style(&[("display", &["block"])])),
    ]),
    Entry::new("section.footnotes", Drawn, &[ROOT])
        .attrs(&[("data-footnotes", Value::Flag)])
        .block(),
    Entry::new("h2.sr-only", Consumed, &["section.footnotes"])
        .attrs(&[BLOCK_DIR, ("id", Value::Text)])
        .block(),
    Entry::new("a.data-footnote-backref", Drawn, &["p", "li"]).attrs(&[
        ("href", Value::Url),
        ("aria-label", Value::Text),
        ("data-footnote-backref", Value::Flag),
    ]),
    Entry::new("sup", Drawn, SCRIPT_PARENTS),
    Entry::new("sub", Drawn, SCRIPT_PARENTS),
    Entry::new("dl", Drawn, FLOW).attrs(&[BLOCK_DIR]).block(),
    Entry::new("dt", Drawn, &["dl"]).attrs(&[BLOCK_DIR]).block(),
    Entry::new("dd", Drawn, &["dl"]).attrs(&[BLOCK_DIR]).block(),
];

const STYLED: &[&str] = &[
    "pl-c", "pl-c1", "pl-e", "pl-en", "pl-smi", "pl-ent", "pl-k", "pl-s", "pl-pds", "pl-sr",
    "pl-v", "pl-smw", "pl-bu", "pl-ii", "pl-c2", "pl-ml", "pl-mh", "pl-ms", "pl-mi", "pl-mb",
    "pl-md", "pl-mi1", "pl-mc", "pl-mi2", "pl-mdr", "pl-ba", "pl-sg", "pl-corl",
];
const UNSTYLED: &[&str] = &["pl-kos", "pl-s1", "pl-pse", "pl-cce"];
const MARKS: &[&str] = &["x", "x-first", "x-last"];
const SHAPE_DEPTH: usize = 256;
const SHAPE_NAME: usize = 128;
const SYNTAX: usize = 64;
const LEAVES: &[&str] = &["pre", "th", "td", "td.blob-num", "td.blob-code-inner"];

pub fn entries() -> impl Iterator<Item = (&'static str, Expect)> {
    REGISTRY.iter().map(|e| (e.selector, e.expect))
}

fn entry(selector: &str) -> Option<&'static Entry> {
    REGISTRY.iter().find(|e| e.selector == selector)
}

fn key(tag: &str, classes: &[String]) -> String {
    REGISTRY
        .iter()
        .filter(|e| e.tag() == tag)
        .find_map(|e| e.class().filter(|c| classes.iter().any(|k| k == c)))
        .map_or_else(|| tag.to_string(), |c| format!("{tag}.{c}"))
}

fn is_language(class: &str) -> bool {
    let name = LANGUAGES.iter().find_map(|p| class.strip_prefix(p));
    name.is_some_and(|n| {
        let known = |b: u8| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'+');
        !n.is_empty() && n.bytes().all(known)
    })
}

struct Names {
    classes: Vec<String>,
    syntax: Vec<String>,
    key: String,
    label: String,
}

impl Names {
    fn new(tree: &Tree, id: NodeId) -> Names {
        let tag = tree.name(id).unwrap_or_default();
        let list = tree.attr(id, "class").unwrap_or("");
        let (syntax, mut classes): (Vec<String>, Vec<String>) = list
            .split_ascii_whitespace()
            .map(str::to_string)
            .partition(|c| c.starts_with("pl-"));
        classes.sort();
        classes.dedup();
        Names {
            key: key(tag, &classes),
            label: std::iter::once(tag)
                .chain(classes.iter().map(String::as_str))
                .collect::<Vec<_>>()
                .join("."),
            classes,
            syntax,
        }
    }
}

pub(crate) struct Marks<'t> {
    tree: &'t Tree,
    rtl: Vec<bool>,
    holds_heading: Vec<bool>,
    names: Vec<OnceCell<Names>>,
}

impl<'t> Marks<'t> {
    pub fn new(tree: &'t Tree) -> Marks<'t> {
        Marks {
            tree,
            rtl: directions(tree),
            holds_heading: holding_headings(tree),
            names: (0..tree.node_count()).map(|_| OnceCell::new()).collect(),
        }
    }

    fn names(&self, id: NodeId) -> &Names {
        self.names[id].get_or_init(|| Names::new(self.tree, id))
    }

    pub fn key(&self, id: NodeId) -> &str {
        &self.names(id).key
    }
}

pub(crate) fn is_block(tag: &str) -> bool {
    REGISTRY.iter().any(|e| e.block && e.tag() == tag)
}

pub(crate) fn drawn_tag(tag: &str) -> bool {
    REGISTRY.iter().any(|e| e.expect == Drawn && e.tag() == tag)
}

fn every_declaration(style: &str) -> impl Iterator<Item = (String, String)> + '_ {
    style
        .split(';')
        .filter(|d| !d.trim().is_empty())
        .map(|decl| {
            let (prop, value) = decl.split_once(':').unwrap_or(("", ""));
            (
                prop.trim().to_ascii_lowercase(),
                value.trim().to_ascii_lowercase(),
            )
        })
}

pub(crate) fn declarations(style: &str) -> Vec<(String, String)> {
    let mut out: Vec<(String, String)> = Vec::new();
    for (prop, value) in every_declaration(style) {
        out.retain(|(p, _)| *p != prop);
        out.push((prop, value));
    }
    out
}

pub(crate) fn css_length(v: &str) -> Option<Length> {
    let number = |unit| {
        let value = v.strip_suffix(unit)?.parse::<f32>().ok()?;
        (value.is_finite() && value >= 0.0).then_some(value)
    };
    let px = number("px").map(Length::Px);
    px.or_else(|| number("%").map(Length::Percent))
        .or_else(|| number("em").map(Length::Em))
}

pub(crate) fn player_width(v: &str) -> Option<Length> {
    match v.bytes().all(|b| b.is_ascii_digit()) {
        true => length(v),
        false => css_length(v),
    }
}

fn is_number(v: &str) -> bool {
    v.parse::<f32>().is_ok_and(f32::is_finite)
}

fn is_px(v: &str) -> bool {
    matches!(css_length(v), Some(Length::Px(_)))
}

fn is_percent(v: &str) -> bool {
    matches!(css_length(v), Some(Length::Percent(_)))
}

fn is_em(v: &str) -> bool {
    matches!(css_length(v), Some(Length::Em(_)))
}

pub(crate) fn ratio(v: &str) -> Option<(f64, f64)> {
    let (w, h) = v.split_once('/')?;
    let (w, h) = (w.trim().parse::<f64>().ok()?, h.trim().parse::<f64>().ok()?);
    (w.is_finite() && h.is_finite() && w > 0.0 && h > 0.0).then_some((w, h))
}

fn unreviewed(name: &str) -> String {
    format!("unreviewed:{name}")
}

fn project(value: Option<Value>, name: &str, raw: &str) -> String {
    match value {
        None => unreviewed(name),
        Some(Value::Text) => if raw.is_empty() { "empty" } else { "present" }.to_string(),
        Some(Value::Url) => if raw.is_empty() {
            "empty"
        } else if raw.contains("://") || raw.starts_with("mailto:") {
            "absolute"
        } else {
            "relative"
        }
        .to_string(),
        Some(Value::Flag) => {
            if raw.is_empty() {
                "flag".to_string()
            } else {
                unreviewed(name)
            }
        }
        Some(Value::Integer) => {
            if raw.trim().parse::<i64>().is_ok() {
                "integer".to_string()
            } else {
                unreviewed(name)
            }
        }
        Some(Value::LineNumber) => match raw {
            "\u{b7}" => "hidden".to_string(),
            _ if raw.parse::<u32>().is_ok() => "integer".to_string(),
            _ => unreviewed(name),
        },
        Some(Value::Dir) => match raw {
            "auto" | "ltr" | "rtl" => raw.to_string(),
            _ => unreviewed(name),
        },
        Some(Value::Exact(values)) => {
            if values.contains(&raw) {
                raw.to_string()
            } else {
                unreviewed(name)
            }
        }
        Some(Value::Word(values)) => {
            let word = raw.to_ascii_lowercase();
            if values.contains(&word.as_str()) {
                word
            } else {
                unreviewed(name)
            }
        }
        Some(Value::Style(allowed)) => {
            let reviewed = |p: &str, v: &str| {
                allowed.iter().any(|(q, values)| {
                    *q == p
                        && (values.contains(&v)
                            || (values.contains(&PX) && is_px(v))
                            || (values.contains(&PERCENT) && is_percent(v))
                            || (values.contains(&EM) && is_em(v))
                            || (values.contains(&RATIO) && ratio(v).is_some())
                            || (values.contains(&COLOR) && css_color(v).is_some())
                            || (values.contains(&NUMBER) && is_number(v)))
                })
            };
            if let Some((p, _)) = every_declaration(raw).find(|(p, v)| !reviewed(p, v)) {
                return unreviewed(if p.is_empty() { name } else { p.as_str() });
            }
            let decls = declarations(raw);
            if decls.is_empty() {
                return unreviewed(name);
            }
            decls
                .iter()
                .map(|(p, v)| {
                    if is_px(v) {
                        format!("{p}:{PX}")
                    } else if is_percent(v) && v != "100%" {
                        format!("{p}:{PERCENT}")
                    } else if is_em(v) {
                        format!("{p}:{EM}")
                    } else if ratio(v).is_some() {
                        format!("{p}:{RATIO}")
                    } else if css_color(v).is_some() {
                        format!("{p}:{COLOR}")
                    } else if is_number(v) {
                        format!("{p}:{NUMBER}")
                    } else {
                        format!("{p}:{v}")
                    }
                })
                .collect::<Vec<_>>()
                .join(" ")
        }
    }
}

pub(crate) fn count(raw: &str) -> Option<usize> {
    let raw = raw.trim_start_matches(|c: char| c.is_ascii_whitespace());
    let raw = raw.strip_prefix('+').unwrap_or(raw);
    let digits = raw.bytes().take_while(u8::is_ascii_digit).count();
    (digits > 0).then(|| raw[..digits].parse().unwrap_or(usize::MAX))
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Length {
    Px(f32),
    Percent(f32),
    Em(f32),
}

pub(crate) fn length(raw: &str) -> Option<Length> {
    let raw = raw.trim_start_matches(|c: char| c.is_ascii_whitespace());
    let digits = |s: &str| s.bytes().take_while(u8::is_ascii_digit).count();
    let whole = digits(raw);
    if whole == 0 {
        return None;
    }
    let fraction = raw[whole..].strip_prefix('.').map_or(0, |f| 1 + digits(f));
    let (number, unit) = raw.split_at(whole + fraction);
    let value = number.parse().ok().filter(|v: &f32| v.is_finite())?;
    Some(if unit.starts_with('%') {
        Length::Percent(value)
    } else {
        Length::Px(value)
    })
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Root {
    Markdown,
    Row,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Signature {
    pub tag: String,
    pub classes: Vec<String>,
    pub stack: Vec<String>,
    pub attrs: Vec<(String, String)>,
    pub parent: String,
    pub role: String,
    pub rtl: bool,
    pub shape: Option<String>,
}

fn is_plain_span(tree: &Tree, id: NodeId) -> bool {
    tree.name(id) == Some("span")
        && tree
            .attr(id, "class")
            .is_none_or(|c| c.split_ascii_whitespace().next().is_none())
}

pub(crate) fn is_around_block(tree: &Tree, id: NodeId) -> bool {
    tree.name(id).is_some_and(|tag| AROUND_BLOCK.contains(&tag))
}

pub(crate) fn flow_parent(marks: &Marks, id: NodeId) -> Option<Option<NodeId>> {
    let tree = marks.tree;
    let anywhere = entry(marks.key(id)).is_some_and(|e| e.parents.contains(&ROOT));
    let around = |&p: &NodeId| !is_around_block(tree, p);
    let outer = ancestors(tree, id).find(around);
    let flows = outer.is_none_or(|p| FLOWS.contains(&marks.key(p)));
    (anywhere && flows).then_some(outer)
}

fn holding_headings(tree: &Tree) -> Vec<bool> {
    let heading =
        |&k: &NodeId| matches!(tree.name(k), Some("h1" | "h2" | "h3" | "h4" | "h5" | "h6"));
    let mut holds = vec![false; tree.node_count()];
    for id in tree.elements().filter(heading) {
        let around = ancestors(tree, id).take_while(|&p| is_around_block(tree, p));
        for p in around {
            if std::mem::replace(&mut holds[p], true) {
                break;
            }
        }
    }
    holds
}

fn parent(marks: &Marks, id: NodeId) -> Option<NodeId> {
    let tree = marks.tree;
    let direct = tree.parent(id).filter(|&p| tree.name(p).is_some())?;
    let tag = tree.name(id).unwrap_or_default();
    if is_block(tag) && is_around_block(tree, direct) {
        return flow_parent(marks, id).unwrap_or(Some(direct));
    }
    let around_heading = marks.key(direct) == HEADING_BLOCK && marks.holds_heading[id];
    let in_span = is_plain_span(tree, direct) && tag != "input" && !is_block(tag);
    if around_heading || in_span {
        parent(marks, direct)
    } else {
        Some(direct)
    }
}

fn parent_label(marks: &Marks, id: NodeId, root: Root) -> String {
    let label = match (parent(marks, id), root) {
        (Some(p), _) => &marks.names(p).label,
        (None, Root::Markdown) => ROOT,
        (None, Root::Row) => ROW,
    };
    label.to_string()
}

fn ancestors(tree: &Tree, id: NodeId) -> impl Iterator<Item = NodeId> + '_ {
    std::iter::successors(tree.parent(id), |&p| tree.parent(p)).filter(|&p| tree.name(p).is_some())
}

fn container(marks: &Marks, id: NodeId, root: Root) -> (String, Vec<NodeId>) {
    let tree = marks.tree;
    let mut chain = Vec::new();
    let in_pre = ancestors(tree, id).any(|b| tree.name(b) == Some("pre"));
    for a in ancestors(tree, id) {
        match marks.key(a) {
            "pre" => return ("pre".to_string(), chain),
            "td.blob-code-inner" => return ("blob".to_string(), chain),
            "code" if !in_pre => return ("code".to_string(), chain),
            _ => chain.push(a),
        }
    }
    let role = if root == Root::Row { "row" } else { "" };
    (role.to_string(), chain)
}

fn role(marks: &Marks, id: NodeId, root: Root) -> (String, Vec<NodeId>) {
    let tree = marks.tree;
    match tree.name(id) {
        Some("th" | "td") => {
            let section = tree
                .parent(id)
                .and_then(|r| tree.parent(r))
                .and_then(|s| tree.name(s))
                .unwrap_or_default();
            (section.to_string(), Vec::new())
        }
        Some("input") => {
            let (role, chain) = container(marks, id, root);
            let holder = tree
                .parent(id)
                .filter(|&p| tree.name(p) == Some("p"))
                .map(|p| tree.parent(p).filter(|&g| tree.name(g).is_some()));
            match holder {
                Some(g) => (
                    g.map(|g| marks.key(g).to_string()).unwrap_or_default(),
                    chain,
                ),
                None => (role, chain),
            }
        }
        _ => container(marks, id, root),
    }
}

fn stack(marks: &Marks, chain: &[NodeId], own: &[String]) -> Vec<String> {
    if own.is_empty() {
        return Vec::new();
    }
    let around = chain.iter().rev().flat_map(|&a| &marks.names(a).syntax);
    let mut out: Vec<String> = around.chain(own).take(SYNTAX + 1).cloned().collect();
    if out.len() > SYNTAX {
        return vec!["?".to_string()];
    }
    out.dedup();
    out
}

#[derive(Clone, Copy, PartialEq)]
enum Direction {
    Ltr,
    Rtl,
    Auto,
}

fn direction(tree: &Tree, id: NodeId) -> Option<Direction> {
    let keyword = |word: &str| {
        tree.attr(id, "dir")
            .is_some_and(|v| v.eq_ignore_ascii_case(word))
    };
    if keyword("rtl") {
        Some(Direction::Rtl)
    } else if keyword("ltr") {
        Some(Direction::Ltr)
    } else if keyword("auto") || tree.name(id) == Some("bdi") {
        Some(Direction::Auto)
    } else {
        None
    }
}

fn first_strong(tree: &Tree, id: NodeId) -> Option<bool> {
    use unicode_bidi::BidiClass;
    for &k in tree.children(id) {
        match tree.node(k) {
            Node::Text(t) => {
                let strong = t.chars().find_map(|c| match unicode_bidi::bidi_class(c) {
                    BidiClass::L => Some(false),
                    BidiClass::R | BidiClass::AL => Some(true),
                    _ => None,
                });
                if strong.is_some() {
                    return strong;
                }
            }
            Node::Element { .. } => {
                let isolated = direction(tree, k).is_some()
                    || matches!(
                        tree.name(k),
                        Some("script" | "style" | "textarea" | "template")
                    );
                if let Some(strong) = (!isolated).then(|| first_strong(tree, k)).flatten() {
                    return Some(strong);
                }
            }
            _ => {}
        }
    }
    None
}

fn directions(tree: &Tree) -> Vec<bool> {
    let mut rtl = vec![false; tree.node_count()];
    for id in tree.elements() {
        let inherited = tree.parent(id).is_some_and(|p| rtl[p]);
        rtl[id] = match direction(tree, id) {
            Some(Direction::Rtl) => true,
            Some(Direction::Ltr) => false,
            Some(Direction::Auto) => first_strong(tree, id).unwrap_or(false),
            None => inherited,
        };
    }
    rtl
}

fn shape_name(key: &str) -> String {
    if key.len() > SHAPE_NAME {
        return "?".to_string();
    }
    let mut out = String::with_capacity(key.len());
    for c in key.chars() {
        match c {
            '%' => out.push_str("%25"),
            '(' => out.push_str("%28"),
            ')' => out.push_str("%29"),
            ' ' => out.push_str("%20"),
            '=' => out.push_str("%3D"),
            _ => out.push(c),
        }
    }
    out
}

fn shape_print(shape: Shape, marks: &Marks, id: NodeId) -> String {
    let tree = marks.tree;
    match shape {
        Shape::Label(label) => {
            let plain = tree
                .children(id)
                .iter()
                .all(|&k| matches!(tree.node(k), Node::Text(_)));
            let text = tree.text_content(id);
            if plain && text.trim_matches(|c: char| c.is_ascii_whitespace()) == label {
                "=".to_string()
            } else {
                fingerprint(marks, id)
            }
        }
        _ => fingerprint(marks, id),
    }
}

fn fingerprint(marks: &Marks, id: NodeId) -> String {
    let tree = marks.tree;
    let mut parts = Vec::new();
    for &k in tree.children(id) {
        match tree.node(k) {
            Node::Text(t) if !t.trim().is_empty() => parts.push("T".to_string()),
            Node::Element { .. } => {
                let key = marks.key(k);
                if LEAVES.contains(&key) {
                    parts.push(key.to_string());
                } else {
                    parts.push(format!("{}({})", shape_name(key), fingerprint(marks, k)));
                }
            }
            _ => {}
        }
    }
    parts.join(" ")
}

fn signature(marks: &Marks, id: NodeId, root: Root) -> Signature {
    let tree = marks.tree;
    let own = marks.names(id);
    let found = entry(&own.key);
    let (role, chain) = role(marks, id, root);
    let mut attrs: Vec<(String, String)> = match tree.node(id) {
        Node::Element { attrs, .. } => attrs
            .iter()
            .filter(|(name, _)| name != "class")
            .map(|(name, raw)| {
                let value = found
                    .and_then(|e| e.attrs.iter().chain(ANY).find(|(n, _)| n == name))
                    .map(|&(_, v)| v);
                (name.clone(), project(value, name, raw))
            })
            .collect(),
        _ => Vec::new(),
    };
    attrs.sort();
    effective_align(&mut attrs);
    Signature {
        tag: tree.name(id).unwrap_or_default().to_string(),
        classes: own.classes.clone(),
        stack: stack(marks, &chain, &own.syntax),
        shape: found
            .and_then(|e| e.shape)
            .map(|shape| shape_print(shape, marks, id)),
        parent: parent_label(marks, id, root),
        rtl: marks.rtl[id],
        attrs,
        role,
    }
}

fn effective_align(attrs: &mut [(String, String)]) {
    let styled = attrs
        .iter()
        .find(|(n, _)| n == "style")
        .and_then(|(_, v)| v.split(' ').find_map(|d| d.strip_prefix("text-align:")))
        .map(str::to_string);
    let align = attrs
        .iter_mut()
        .find(|(n, v)| n == "align" && !v.starts_with("unreviewed:"));
    if let (Some(value), Some(align)) = (styled, align) {
        align.1 = value;
    }
}

fn parse_shape(text: &str) -> Option<Vec<Item>> {
    fn items(s: &mut &str, depth: usize) -> Option<Vec<Item>> {
        if depth > SHAPE_DEPTH {
            return None;
        }
        let mut out = Vec::new();
        loop {
            *s = s.trim_start_matches(' ');
            if s.is_empty() || s.starts_with(')') {
                return Some(out);
            }
            let end = s.find([' ', '(', ')']).unwrap_or(s.len());
            let (word, rest) = s.split_at(end);
            *s = rest;
            if word == "T" {
                out.push(Item::Text);
                continue;
            }
            let kids = if let Some(rest) = s.strip_prefix('(') {
                *s = rest;
                let kids = items(s, depth + 1)?;
                *s = s.strip_prefix(')')?;
                Some(kids)
            } else {
                None
            };
            out.push(Item::Element(word.to_string(), kids));
        }
    }
    let mut s = text;
    let out = items(&mut s, 0)?;
    s.is_empty().then_some(out)
}

#[derive(Debug, PartialEq)]
enum Item {
    Text,
    Element(String, Option<Vec<Item>>),
}

fn el<'a>(item: &'a Item, key: &str) -> Option<&'a [Item]> {
    match item {
        Item::Element(k, Some(kids)) if k == key => Some(kids),
        _ => None,
    }
}

fn leaf(item: &Item, key: &str) -> bool {
    matches!(item, Item::Element(k, None) if k == key)
}

fn clipboard(items: &[Item]) -> bool {
    let [copy] = items else { return false };
    el(copy, "clipboard-copy").is_some_and(|icons| {
        !icons.is_empty()
            && icons.iter().all(|icon| {
                el(icon, "svg.octicon").is_some_and(|paths| {
                    !paths.is_empty() && paths.iter().all(|p| el(p, "path") == Some(&[]))
                })
            })
    })
}

fn table(items: &[Item]) -> bool {
    let mut sections = items.iter().peekable();
    let mut rows = Vec::new();
    if let Some(head) = sections.peek().and_then(|s| el(s, "thead")) {
        rows.extend(head);
        sections.next();
    }
    for section in sections {
        let Some(body) = el(section, "tbody") else {
            return false;
        };
        rows.extend(body);
    }
    rows.iter().all(|row| {
        el(row, "tr").is_some_and(|cells| cells.iter().all(|c| leaf(c, "th") || leaf(c, "td")))
    })
}

const TASK_ITEM: &str = "li.task-list-item";
const TASK_CHECKBOX: &str = "input.task-list-item-checkbox";

fn task(items: &[Item]) -> bool {
    let checkbox = |item: &Item| el(item, TASK_CHECKBOX) == Some(&[]);
    let plain = |kids: &[Item]| {
        !kids
            .iter()
            .any(|k| matches!(k, Item::Element(key, _) if key == TASK_CHECKBOX))
    };
    let list = |item: &Item| TASK_LISTS.iter().any(|&k| el(item, k).is_some());
    let (head, rest) = match items {
        [first, rest @ ..] if checkbox(first) => (!rest.is_empty(), rest),
        [first, rest @ ..] => (
            el(first, "p").is_some_and(|p| match p {
                [c, tail @ ..] if checkbox(c) && plain(tail) => {
                    !tail.is_empty() || rest.first().is_some_and(|r| el(r, PERMALINK).is_some())
                }
                _ => false,
            }),
            rest,
        ),
        [] => (false, items),
    };
    head && rest.iter().all(|item| match item {
        Item::Text => true,
        Item::Element(key, Some(kids)) if key == "p" => plain(kids),
        Item::Element(key, _) => key != TASK_CHECKBOX && (list(item) || key != "p"),
    })
}

fn blob(items: &[Item]) -> bool {
    let [head, wrapper, apply] = items else {
        return false;
    };
    let header = el(head, "div.f6")
        .and_then(|h| match h {
            [inner] => el(inner, "div.flex-auto"),
            _ => None,
        })
        .is_some_and(|t| t == [Item::Text]);
    let rows = el(wrapper, "div.blob-wrapper")
        .and_then(|w| match w {
            [t] => el(t, "table.d-table"),
            _ => None,
        })
        .and_then(|t| match t {
            [b] => el(b, "tbody"),
            _ => None,
        });
    header
        && el(apply, "div.js-apply-changes") == Some(&[])
        && rows.is_some_and(|rows| {
            !rows.is_empty()
                && rows.iter().all(|r| {
                    el(r, "tr.border-0").is_some_and(|cells| {
                        matches!(cells, [n, c] if leaf(n, "td.blob-num") && leaf(c, "td.blob-code-inner"))
                    })
                })
        })
}

fn video(items: &[Item]) -> bool {
    let title = match items {
        [title] => title,
        [title, video] if el(video, "video") == Some(&[]) => title,
        _ => return false,
    };
    let icon = |item: &Item| {
        let paths = el(item, "svg.octicon");
        paths.is_some_and(|p| matches!(p, [path] if el(path, "path") == Some(&[])))
    };
    el(title, VIDEO_SUMMARY).is_some_and(|parts| {
        matches!(parts, [svg, name, caret] if icon(svg)
            && el(name, "span.m-1") == Some(&[Item::Text])
            && el(caret, "span.dropdown-caret") == Some(&[]))
    })
}

fn permalink(items: &[Item]) -> bool {
    let [head, body] = items else {
        return false;
    };
    let lines = el(head, "div.Box-header").is_some_and(|lines| match lines {
        [file, range] => {
            el(file, "p.mb-0").is_some_and(|f| matches!(f, [a] if el(a, "a") == Some(&[Item::Text])))
                && el(range, "p.mb-0").is_some_and(|r| {
                    matches!(r, [Item::Text, sha] if el(sha, "a.commit-tease-sha") == Some(&[Item::Text]))
                })
        }
        _ => false,
    });
    let rows = el(body, "div.Box-body")
        .and_then(|b| match b {
            [t] => el(t, "table.js-file-line-container"),
            _ => None,
        })
        .and_then(|t| match t {
            [b] => el(b, "tbody"),
            _ => None,
        });
    lines
        && rows.is_some_and(|rows| {
            !rows.is_empty()
                && rows.iter().all(|r| {
                    el(r, "tr.border-0").is_some_and(|cells| {
                        matches!(cells, [n, c] if leaf(n, "td.blob-num") && leaf(c, "td.blob-code-inner"))
                    })
                })
        })
}

fn shape_ok(shape: Shape, text: &str) -> bool {
    if matches!(shape, Shape::Label(_)) {
        return text == "=";
    }
    let Some(items) = parse_shape(text) else {
        return false;
    };
    match shape {
        Shape::AlertTitle => {
            matches!(&items[..], [icon, Item::Text] if el(icon, "svg.octicon").is_some_and(|p| matches!(p, [path] if el(path, "path") == Some(&[]))))
        }
        Shape::Wrapper => match &items[..] {
            [pre] => leaf(pre, "pre"),
            [pre, copy] => {
                leaf(pre, "pre") && el(copy, "div.zeroclipboard-container").is_some_and(clipboard)
            }
            _ => false,
        },
        Shape::Clipboard => clipboard(&items),
        Shape::Blob => blob(&items),
        Shape::Permalink => permalink(&items),
        Shape::Video => video(&items),
        Shape::Fold => matches!(&items[..], [link] if el(link, "a") == Some(&[Item::Text])),
        Shape::Table => table(&items),
        Shape::Task => task(&items),
        Shape::Empty => items.is_empty(),
        Shape::Label(_) => false,
    }
}

#[derive(Clone, Copy, PartialEq)]
struct Look {
    weight: u16,
    italic: bool,
    fill: bool,
}

const BASE: Look = Look {
    weight: 400,
    italic: false,
    fill: false,
};

fn agrees(pal: &Palette, stack: &[&str]) -> bool {
    let drawn = syntax_look(pal, stack).map_or(BASE, |l| Look {
        weight: l.weight.unwrap_or(400),
        italic: l.italic,
        fill: l.background.is_some(),
    });
    (1..=stack.len())
        .filter_map(|end| {
            let (class, bold) = effective_class(&stack[..end]);
            let s = pal.syntax.iter().find(|s| s.class == class)?;
            Some(Look {
                weight: if bold { 700 } else { s.weight },
                italic: s.italic,
                fill: s.background.is_some(),
            })
        })
        .all(|look| look == drawn)
}

fn syntax_clean(stack: &[String]) -> bool {
    let stack: Vec<&str> = stack.iter().map(String::as_str).collect();
    stack
        .iter()
        .all(|t| STYLED.contains(t) || UNSTYLED.contains(t))
        && [&rules::LIGHT, &rules::DARK]
            .into_iter()
            .all(|pal| agrees(pal, &stack))
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Decision {
    pub key: String,
    pub expect: Option<Expect>,
    pub losses: Vec<Warning>,
}

fn parent_key(label: &str) -> String {
    if label.starts_with('#') {
        return label.to_string();
    }
    let mut parts = label.split('.');
    let tag = parts.next().unwrap_or_default();
    let classes: Vec<String> = parts.map(str::to_string).collect();
    key(tag, &classes)
}

pub fn decide(sig: &Signature) -> Decision {
    decide_in(&parent_key(&sig.parent), sig)
}

pub(crate) fn decision(marks: &Marks, id: NodeId, root: Root) -> Decision {
    let sig = signature(marks, id, root);
    let around = parent(marks, id).map_or(sig.parent.as_str(), |p| marks.key(p));
    decide_in(around, &sig)
}

fn decide_in(parent: &str, sig: &Signature) -> Decision {
    let key = key(&sig.tag, &sig.classes);
    let found = entry(&key).filter(|e| e.selector != "div" || sig.classes.is_empty());
    let mut problem: Option<String> = None;
    let mut flag = |detail: String| {
        problem.get_or_insert(detail);
    };
    match found {
        None => flag(
            sig.classes
                .first()
                .map_or_else(|| sig.tag.clone(), |c| format!("{}.{c}", sig.tag)),
        ),
        Some(e) => {
            if !e.parents.contains(&parent) {
                flag(format!("{key} in {parent}"));
            }
            if key == TASK_CHECKBOX && parent == "p" && sig.role != TASK_ITEM {
                flag(format!("{key} in p outside {TASK_ITEM}"));
            }
            let code = matches!(sig.role.as_str(), "pre" | "row" | "blob");
            let row = matches!(sig.role.as_str(), "row" | "blob");
            for c in &sig.classes {
                let c = c.as_str();
                let listed = e.classes.contains(&c) && (row || !MARKS.contains(&c));
                let language = key == "div.highlight" && is_language(c);
                if e.class() != Some(c) && !listed && !language {
                    flag(format!("{key}.{c}"));
                }
            }
            if !sig.stack.is_empty() && !(e.syntax && code && syntax_clean(&sig.stack)) {
                flag(format!("{}.{}", sig.tag, sig.stack.join(".")));
            }
            for (name, value) in &sig.attrs {
                if value.split(' ').any(|v| v.starts_with("unreviewed:")) {
                    flag(format!("{key}[{name}]"));
                }
            }
            if let Some(shape) = e.shape {
                if !sig.shape.as_deref().is_some_and(|s| shape_ok(shape, s)) {
                    flag(format!("{key}(shape)"));
                }
            }
        }
    }
    let mut losses = Vec::new();
    if let Some(element) = problem {
        losses.push(Warning {
            code: WarningCode::UnknownElement,
            element,
        });
    }
    if sig.rtl && is_block(&sig.tag) {
        losses.push(Warning {
            code: WarningCode::RtlUnsupported,
            element: key.clone(),
        });
    }
    Decision {
        expect: found.map(|e| e.expect),
        key,
        losses,
    }
}

pub fn signatures(html: &str, root: Root, max_depth: usize) -> Result<Vec<Signature>, LimitError> {
    let tree = html::parse(html, max_depth)?;
    let marks = Marks::new(&tree);
    Ok(tree
        .elements()
        .map(|id| signature(&marks, id, root))
        .collect())
}

pub fn check(html: &str, root: Root, max_depth: usize) -> Result<Vec<Warning>, LimitError> {
    let tree = html::parse(html, max_depth)?;
    let marks = Marks::new(&tree);
    let mut found = std::collections::BTreeSet::new();
    for id in tree.elements() {
        found.extend(decision(&marks, id, root).losses);
    }
    Ok(found.into_iter().collect())
}

pub fn outside_code(html: &str, max_depth: usize) -> Result<Vec<Warning>, LimitError> {
    let tree = html::parse(html, max_depth)?;
    let marks = Marks::new(&tree);
    let mut out = Vec::new();
    let mut stack = vec![Tree::ROOT];
    while let Some(id) = stack.pop() {
        let parent = if id == Tree::ROOT {
            ROOT
        } else {
            marks.key(id)
        };
        for &k in tree.children(id) {
            let element = match tree.node(k) {
                Node::Text(t) if !t.trim().is_empty() => format!("text in {parent}"),
                Node::Element { .. } => match marks.key(k) {
                    "pre" => continue,
                    "div.highlight" if id == Tree::ROOT => {
                        stack.push(k);
                        continue;
                    }
                    key => format!("{key} in {parent}"),
                },
                _ => continue,
            };
            out.push(Warning {
                code: WarningCode::UnknownElement,
                element,
            });
        }
    }
    Ok(out)
}

fn escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '%' => out.push_str("%25"),
            ' ' => out.push_str("%20"),
            '\t' => out.push_str("%09"),
            '\n' => out.push_str("%0A"),
            ',' => out.push_str("%2C"),
            '=' => out.push_str("%3D"),
            _ => out.push(c),
        }
    }
    out
}

fn unescape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(i) = rest.find('%') {
        out.push_str(&rest[..i]);
        let code = rest
            .get(i + 1..i + 3)
            .and_then(|h| u8::from_str_radix(h, 16).ok());
        match code {
            Some(b) => {
                out.push(b as char);
                rest = &rest[i + 3..];
            }
            None => {
                out.push('%');
                rest = &rest[i + 1..];
            }
        }
    }
    out.push_str(rest);
    out
}

fn list(items: &[String]) -> String {
    items
        .iter()
        .map(|i| escape(i))
        .collect::<Vec<_>>()
        .join(",")
}

fn unlist(text: &str) -> Vec<String> {
    if text.is_empty() {
        return Vec::new();
    }
    text.split(',').map(unescape).collect()
}

impl fmt::Display for Signature {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let attrs: Vec<String> = self
            .attrs
            .iter()
            .map(|(n, v)| format!("{}={}", escape(n), escape(v)))
            .collect();
        write!(
            f,
            "{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}",
            escape(&self.tag),
            list(&self.classes),
            list(&self.stack),
            attrs.join(","),
            escape(&self.parent),
            escape(&self.role),
            u8::from(self.rtl),
            self.shape
                .as_deref()
                .map_or_else(|| "-".to_string(), |s| format!("={}", escape(s))),
        )
    }
}

#[derive(Debug, PartialEq, Eq)]
pub struct SignatureError(pub String);

impl fmt::Display for SignatureError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "invalid signature: {}", self.0)
    }
}

impl std::error::Error for SignatureError {}

impl FromStr for Signature {
    type Err = SignatureError;

    fn from_str(text: &str) -> Result<Signature, SignatureError> {
        let fields: Vec<&str> = text.split('\t').collect();
        let [tag, classes, stack, attrs, parent, role, rtl, shape] = fields[..] else {
            return Err(SignatureError(format!(
                "{} fields, expected 8",
                fields.len()
            )));
        };
        let attrs = attrs
            .split(',')
            .filter(|a| !a.is_empty())
            .map(|a| {
                a.split_once('=')
                    .map(|(n, v)| (unescape(n), unescape(v)))
                    .ok_or_else(|| SignatureError(format!("attribute {a:?}")))
            })
            .collect::<Result<_, _>>()?;
        Ok(Signature {
            tag: unescape(tag),
            classes: unlist(classes),
            stack: unlist(stack),
            attrs,
            parent: unescape(parent),
            role: unescape(role),
            rtl: match rtl {
                "0" => false,
                "1" => true,
                _ => return Err(SignatureError(format!("rtl {rtl:?}"))),
            },
            shape: match shape {
                "-" => None,
                s => Some(unescape(
                    s.strip_prefix('=')
                        .ok_or_else(|| SignatureError(format!("shape {s:?}")))?,
                )),
            },
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeSet;

    fn source(path: &str) -> String {
        let file = format!("{}/../../{path}", env!("CARGO_MANIFEST_DIR"));
        std::fs::read_to_string(&file).unwrap_or_else(|e| panic!("{file}: {e}"))
    }

    fn quoted_after<'a>(text: &'a str, marker: &str) -> Vec<&'a str> {
        text.match_indices(marker)
            .filter_map(|(i, _)| {
                let rest = &text[i + marker.len()..];
                let start = rest.find('"')? + 1;
                let end = rest[start..].find('"')?;
                rest[..start - 1]
                    .chars()
                    .all(|c| c.is_alphanumeric() || "_, .".contains(c))
                    .then(|| &rest[start..start + end])
            })
            .collect()
    }

    #[test]
    fn styled_tokens_equal_the_generator_and_both_palettes() {
        let styled: BTreeSet<&str> = STYLED.iter().copied().collect();
        let generator = source("tools/oracle/gen-rules.mjs");
        let array = &generator[generator.find("const SYNTAX = [").expect("SYNTAX array")..];
        let array = &array[..array.find("];").expect("end of SYNTAX")];
        let generated: BTreeSet<&str> = quoted_after(array, "[").into_iter().collect();
        assert_eq!(generated, styled);
        for pal in [&rules::LIGHT, &rules::DARK] {
            let palette: BTreeSet<&str> = pal.syntax.iter().map(|s| s.class).collect();
            assert_eq!(palette, styled);
        }
        assert!(UNSTYLED.iter().all(|t| !styled.contains(t)));
    }

    #[test]
    fn every_selector_is_registered_once() {
        let mut seen = BTreeSet::new();
        for e in REGISTRY {
            assert!(
                seen.insert(e.selector),
                "{} is registered twice",
                e.selector
            );
        }
    }

    #[test]
    fn dispatch_names_come_from_the_registry() {
        let classes: BTreeSet<&str> = REGISTRY
            .iter()
            .flat_map(|e| e.class().into_iter().chain(e.classes.iter().copied()))
            .collect();
        let attrs: BTreeSet<&str> = REGISTRY
            .iter()
            .flat_map(|e| e.attrs.iter().map(|(n, _)| *n))
            .chain(["class"])
            .collect();
        for file in [
            "crates/sosie-core/src/github/markdown.rs",
            "crates/sosie-core/src/github/code.rs",
        ] {
            let text = source(file);
            let used: Vec<&str> = quoted_after(&text, "has_class(");
            assert!(!used.is_empty(), "{file} checks no class");
            for class in used {
                assert!(
                    classes.contains(class),
                    "{file} checks class {class:?}, the registry lacks it"
                );
            }
            for attr in quoted_after(&text, ".attr(") {
                assert!(
                    attrs.contains(attr),
                    "{file} reads attribute {attr:?}, the registry lacks it"
                );
            }
            for c in quoted_after(&text, "c == ") {
                assert!(
                    classes.contains(c),
                    "{file} compares class {c:?}, the registry lacks it"
                );
            }
        }
    }
}
