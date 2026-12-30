use std::cmp::Ordering;
use std::fmt;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Impact {
    Loss,
    Info,
}

impl Impact {
    pub fn as_str(self) -> &'static str {
        match self {
            Impact::Loss => "loss",
            Impact::Info => "info",
        }
    }
}

impl fmt::Display for Impact {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

macro_rules! codes {
    ($($variant:ident = $text:literal => $impact:ident,)+) => {
        #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
        pub enum WarningCode {
            $($variant,)+
        }

        impl WarningCode {
            pub const ALL: &'static [WarningCode] = &[$(WarningCode::$variant,)+];

            pub fn as_str(self) -> &'static str {
                match self {
                    $(WarningCode::$variant => $text,)+
                }
            }

            pub fn impact(self) -> Impact {
                match self {
                    $(WarningCode::$variant => Impact::$impact,)+
                }
            }

            pub fn parse(text: &str) -> Option<WarningCode> {
                match text {
                    $($text => Some(WarningCode::$variant),)+
                    _ => None,
                }
            }
        }
    };
}

codes! {
    UnsupportedElement = "unsupported-element" => Loss,
    UnknownElement = "unknown-element" => Loss,
    RtlUnsupported = "rtl-unsupported" => Loss,
    GlyphMissing = "glyph-missing" => Loss,
    MissingMedia = "missing-media" => Loss,
    InvalidSvg = "invalid-svg" => Loss,
    SuggestionUnresolved = "suggestion-unresolved" => Loss,
    SuggestionWordMarksApproximate = "suggestion-word-marks-approximate" => Loss,
    SuggestionHighlightApproximate = "suggestion-highlight-approximate" => Loss,
    HighlightUnavailable = "highlight-unavailable" => Loss,
    AvatarMissing = "avatar-missing" => Loss,
    AvatarColumnUnsupported = "avatar-column-unsupported" => Loss,
    AuthorAssociationUnknown = "author-association-unknown" => Loss,
    HeaderSpecialUnsupported = "header-special-unsupported" => Loss,
    CopilotSuggestionUnsupported = "copilot-suggestion-unsupported" => Loss,
    ThreadStateUnknown = "thread-state-unknown" => Loss,
    OutdatedHunkPartial = "outdated-hunk-partial" => Loss,
    ReactionsUnknown = "reactions-unknown" => Loss,
    ReferenceTitleUnknown = "reference-title-unknown" => Loss,
    OverflowClipped = "overflow-clipped" => Info,
    ReviewSummaryDerived = "review-summary-derived" => Info,
    ReviewSizeUnverified = "review-size-unverified" => Info,
    WriteUnverified = "write-unverified" => Info,
    ReviewCommentOwnReview = "review-comment-own-review" => Info,
    RepositoryRenamed = "repository-renamed" => Info,
}

impl PartialOrd for WarningCode {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl Ord for WarningCode {
    fn cmp(&self, other: &Self) -> Ordering {
        self.as_str().cmp(other.as_str())
    }
}

impl fmt::Display for WarningCode {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}
