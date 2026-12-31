use icu_properties::props::GeneralCategory;
use icu_properties::CodePointMapData;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Forms {
    Japanese,
    Simplified,
    Traditional,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Sign {
    Open,
    OpenQuote,
    Close,
    Dot,
    Middle,
    NarrowOpen,
    NarrowClose,
    Other,
}

impl Sign {
    pub(crate) fn of(cluster: &str, forms: Forms) -> Sign {
        let mut chars = cluster.chars();
        let (Some(c), None) = (chars.next(), chars.next()) else {
            return Sign::Other;
        };
        match c {
            '〈' | '《' | '「' | '『' | '【' | '〔' | '〖' | '〘' | '〚' | '〝' | '（' | '［'
            | '｛' | '｟' => Sign::Open,
            '〉' | '》' | '」' | '』' | '】' | '〕' | '〗' | '〙' | '〛' | '〞' | '〟' | '）'
            | '］' | '｝' | '｠' => Sign::Close,
            '、' | '。' | '，' | '．' if forms != Forms::Traditional => Sign::Dot,
            '：' | '；' if forms == Forms::Simplified => Sign::Dot,
            '‘' | '“' if forms != Forms::Japanese => Sign::OpenQuote,
            '’' | '”' if forms != Forms::Japanese => Sign::Dot,
            '、' | '。' | '，' | '．' | '·' | '‧' | '・' | '：' | '；' => Sign::Middle,
            '‘' | '“' => Sign::NarrowOpen,
            '’' | '”' => Sign::NarrowClose,
            _ => match CodePointMapData::<GeneralCategory>::new().get(c) {
                GeneralCategory::OpenPunctuation => Sign::NarrowOpen,
                GeneralCategory::ClosePunctuation => Sign::NarrowClose,
                _ => Sign::Other,
            },
        }
    }

    pub(crate) fn mirrors(self) -> bool {
        matches!(self, Sign::Open | Sign::Close)
    }

    pub(crate) fn closes_up_to(self, before: Sign) -> bool {
        let sides = !matches!(before, Sign::NarrowClose | Sign::Other);
        matches!(self, Sign::Open | Sign::OpenQuote) && sides
    }

    pub(crate) fn closes_up_before(self, after: Sign) -> bool {
        use Sign::*;
        matches!(self, Close | Dot) && matches!(after, Close | Dot | Middle | NarrowClose)
    }
}
