// Adapted from xeet (github.com/rauchg/xeet) at 095ba15, Apache-2.0; changes are listed in NOTICE.

use crate::fonts::Fonts;
use icu_properties::props::LineBreak;
use icu_properties::CodePointMapData;
use icu_segmenter::{
    GraphemeClusterSegmenter, GraphemeClusterSegmenterBorrowed, LineSegmenter,
    LineSegmenterBorrowed,
};
use std::sync::OnceLock;

mod dictionary;

pub(crate) use dictionary::{Dictionary, Language};

fn line_segmenter() -> &'static LineSegmenterBorrowed<'static> {
    static S: OnceLock<LineSegmenterBorrowed<'static>> = OnceLock::new();
    S.get_or_init(|| {
        let mut options = icu_segmenter::options::LineBreakOptions::default();
        options.strictness = Some(icu_segmenter::options::LineBreakStrictness::Normal);
        LineSegmenter::new_for_non_complex_scripts(options)
    })
}

fn grapheme_segmenter() -> &'static GraphemeClusterSegmenterBorrowed<'static> {
    static S: OnceLock<GraphemeClusterSegmenterBorrowed<'static>> = OnceLock::new();
    S.get_or_init(GraphemeClusterSegmenter::new)
}

fn ascii_break(bytes: &[u8], i: usize) -> bool {
    match (bytes[i - 1], bytes[i]) {
        (b'-', d) if d.is_ascii_digit() => i >= 2 && bytes[i - 2].is_ascii_alphanumeric(),
        (a, b) => crate::blink_ascii::may_break(a, b),
    }
}

fn chromium_class(ch: char) -> LineBreak {
    match ch {
        '+' => LineBreak::Alphabetic,
        '\u{058a}' | '\u{05be}' | '\u{1400}' | '\u{2010}' | '\u{2e17}' | '\u{2e40}'
        | '\u{2e5d}' | '\u{10ead}' => LineBreak::BreakAfter,
        _ => CodePointMapData::<LineBreak>::new().get(ch),
    }
}

pub fn dash(ch: char) -> bool {
    matches!(
        chromium_class(ch),
        LineBreak::Hyphen | LineBreak::BreakAfter
    )
}

pub fn line_breaks(text: &str, fonts: &Fonts) -> Vec<usize> {
    let mut out = Vec::new();
    if table_breaks(text, &mut out) {
        return out;
    }
    out.clear();
    general_breaks(text, fonts, &mut out);
    out
}

pub fn break_all_breaks(text: &str, fonts: &Fonts) -> Vec<usize> {
    let mut out = line_breaks(text, fonts);
    let mut last = None;
    for (i, ch) in text.char_indices() {
        if matches!(ch, ' ' | '\t' | '\n') {
            continue;
        }
        let class = chromium_class(ch);
        if last.is_some_and(|last| break_all_after(last, class)) {
            out.push(i);
        }
        if class != LineBreak::CombiningMark {
            last = Some(class);
        }
    }
    out.sort_unstable();
    out.dedup();
    out
}

fn break_all_after(last: LineBreak, next: LineBreak) -> bool {
    use LineBreak as L;
    let letter = matches!(
        next,
        L::Alphabetic | L::Ambiguous | L::BreakAfter | L::HebrewLetter
    );
    let number = matches!(next, L::Hyphen | L::Numeric | L::PrefixNumeric);
    match last {
        L::Alphabetic
        | L::Ambiguous
        | L::BreakAfter
        | L::BreakSymbols
        | L::ComplexContext
        | L::HebrewLetter
        | L::Numeric => letter || number || matches!(next, L::ComplexContext | L::OpenPunctuation),
        L::CloseParenthesis => letter || number || next == L::ComplexContext,
        L::ClosePunctuation => letter || number,
        L::Exclamation | L::PostfixNumeric => letter || number || next == L::PostfixNumeric,
        L::InfixNumeric => letter || matches!(next, L::Hyphen | L::Numeric),
        L::Hyphen => next == L::Numeric,
        L::PrefixNumeric => next == L::PostfixNumeric,
        _ => false,
    }
}

fn table_breaks(text: &str, out: &mut Vec<usize>) -> bool {
    use crate::blink_ascii::{FIRST, LAST};
    let bytes = text.as_bytes();
    let in_table = |b: u8| (FIRST..=LAST).contains(&b);
    let mut i = 1;
    while i < bytes.len() {
        let (a, b) = (bytes[i - 1], bytes[i]);
        if a == b' ' || a == b'\t' {
            if b != b' ' && b != b'\t' && text.is_char_boundary(i) {
                out.push(i);
            }
        } else if in_table(a) && in_table(b) {
            if ascii_break(bytes, i) {
                out.push(i);
            }
        } else if in_table(a) && (b == b' ' || b == b'\t') {
        } else {
            return false;
        }
        i += 1;
    }
    true
}

fn general_breaks(text: &str, fonts: &Fonts, out: &mut Vec<usize>) {
    use crate::blink_ascii::{FIRST, LAST};
    let len = text.len();
    let bytes = text.as_bytes();
    let in_table = |b: u8| (FIRST..=LAST).contains(&b);
    let mut icu = segmenter_breaks(text, fonts).into_iter().peekable();
    let mut i = 1;
    while i < len {
        let (a, b) = (bytes[i - 1], bytes[i]);
        if a == b' ' || a == b'\t' {
            if b != b' ' && b != b'\t' && text.is_char_boundary(i) {
                out.push(i);
            }
        } else if a < FIRST || b < FIRST {
        } else if in_table(a) && in_table(b) {
            if ascii_break(bytes, i) {
                out.push(i);
            }
        } else if joins_word_initial_hyphen(text, i, out) {
        } else if let Some(breaks) = breaks_before_sign(text, i) {
            if breaks {
                out.push(i);
            }
        } else {
            while icu.peek().is_some_and(|&p| p < i) {
                icu.next();
            }
            if icu.peek() == Some(&i) {
                out.push(i);
            }
        }
        i += 1;
    }
}

pub fn dictionary_restart(
    text: &str,
    fonts: &Fonts,
    converged: impl Fn(usize) -> bool,
) -> Option<(usize, Vec<usize>)> {
    dictionary::restart(text, fonts, converged)
}

fn rule_breaks(text: &str, mut emit: impl FnMut(usize)) {
    let segmenter = line_segmenter();
    let classes = CodePointMapData::<LineBreak>::new();
    let mut previous = None;
    let cuts = text.char_indices().filter_map(|(i, c)| {
        if c != '\u{19da}' && classes.get(c) != LineBreak::ComplexContext {
            previous = None;
            return None;
        }
        let script = match c {
            '\u{ea3}' => None,
            _ => Language::of(c),
        };
        previous.replace(script).map(|left| (i, left != script))
    });
    let mut start = 0;
    for (end, script_break) in cuts.chain([(text.len(), false)]) {
        let slice = &text[start..end];
        if slice.chars().nth(1).is_some() {
            for offset in segmenter.segment_str(slice) {
                if offset > 0 && offset < slice.len() {
                    emit(start + offset);
                }
            }
        }
        if script_break {
            emit(end);
        }
        start = end;
    }
}

fn segmenter_breaks(text: &str, fonts: &Fonts) -> Vec<usize> {
    let runs = dictionary::runs(text, fonts);
    let mut runs = runs.into_iter().peekable();
    let mut out = Vec::new();
    rule_breaks(text, |i| {
        let mut joined = false;
        while let Some((run, breaks)) = runs.next_if(|(run, _)| run.end <= i) {
            joined = run.end == i;
            out.extend(breaks);
        }
        if runs
            .peek()
            .is_some_and(|(run, _)| run.start < i || (joined && run.start == i))
        {
            return;
        }
        out.push(i);
    });
    out.extend(runs.flat_map(|(_, breaks)| breaks));
    out
}

fn breaks_before_sign(text: &str, i: usize) -> Option<bool> {
    use LineBreak as L;
    const MIDDLE_DOT: char = '\u{b7}';
    let classes = CodePointMapData::<LineBreak>::new();
    let (head, tail) = text.split_at_checked(i)?;
    let sign = tail.chars().next()?;
    if !matches!(classes.get(sign), L::PrefixNumeric | L::PostfixNumeric) {
        return None;
    }
    let latin1 = |c: char| c <= '\u{ff}';
    let pair = latin1(sign) && head.chars().next_back().is_some_and(latin1);
    let mut before = head
        .chars()
        .rev()
        .filter(|&c| classes.get(c) != L::CombiningMark)
        .peekable();
    let closing = |&c: &char| matches!(classes.get(c), L::ClosePunctuation | L::CloseParenthesis);
    let separator =
        |&c: &char| c != MIDDLE_DOT && matches!(classes.get(c), L::BreakSymbols | L::InfixNumeric);
    if before.next_if(closing).is_none() && !before.peek().is_some_and(separator) {
        return None;
    }
    let number = before
        .find(|c| !separator(c))
        .is_some_and(|c| classes.get(c) == L::Numeric);
    Some(pair || !number)
}

fn joins_word_initial_hyphen(text: &str, i: usize, out: &[usize]) -> bool {
    use LineBreak as L;
    let classes = CodePointMapData::<LineBreak>::new();
    let Some((head, tail)) = text.split_at_checked(i) else {
        return false;
    };
    let Some(next) = tail.chars().next() else {
        return false;
    };
    if !matches!(
        classes.get(next),
        L::Alphabetic | L::Ambiguous | L::ComplexContext | L::Unknown
    ) {
        return false;
    }
    let start = head
        .char_indices()
        .rev()
        .find(|&(_, c)| classes.get(c) != L::CombiningMark);
    matches!(start, Some((s, '-' | '\u{2010}')) if s == 0 || out.last() == Some(&s))
}

pub fn grapheme_boundaries(text: &str) -> Vec<usize> {
    if text.is_ascii() {
        let bytes = text.as_bytes();
        let mut out = Vec::with_capacity(bytes.len() + 1);
        for i in 0..=bytes.len() {
            if i > 0 && i < bytes.len() && bytes[i - 1] == b'\r' && bytes[i] == b'\n' {
                continue;
            }
            out.push(i);
        }
        return out;
    }
    grapheme_segmenter().segment_str(text).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn missing_dictionaries_keep_icu_script_boundaries() {
        let fonts = Fonts::new();
        for text in ["កក", "ກກ", "กกก"] {
            assert!(line_breaks(text, &fonts).is_empty(), "{text}");
        }
        for text in ["กក", "กခ", "ກ\u{ea3}", "ก\u{19da}"] {
            assert_eq!(line_breaks(text, &fonts), [3], "{text}");
        }
    }

    #[test]
    fn table_pass_agrees_with_the_general_pass() {
        let cases = [
            "",
            "a",
            "we shipped the thing today, and it is fast.",
            "https://vercel.com/blog/the-thing",
            "a  b\tc",
            "hyphen-1234 and 12-34",
            "tab\tstop\there",
            "trailing spaces   ",
            "a\u{0}b",
            "caf\u{e9} au lait",
            "\u{1F600} emoji",
        ];
        for text in cases {
            let mut table = Vec::new();
            let decided = table_breaks(text, &mut table);
            let general = {
                let mut out = Vec::new();
                general_breaks(text, &Fonts::new(), &mut out);
                out
            };
            if decided {
                assert_eq!(table, general, "disagreement on {text:?}");
            }
            assert_eq!(
                line_breaks(text, &Fonts::new()),
                general,
                "line_breaks disagrees on {text:?}"
            );
        }
    }

    #[test]
    fn ascii_text_stays_on_the_table() {
        let cases = [
            "the quick brown fox jumps over the lazy dog",
            "we shipped the thing today, and it is fast.",
            "a b c d e f g h i j k l m n o p q r s t u v w x y z",
            "one  two   three    four",
            "   leading spaces",
            "trailing spaces   ",
            "\tindented with a tab",
            "col\ta\tb\tc",
            "https://vercel.com/blog/the-thing?x=1&y=2",
            "https://example.com/a-really-long-path/that/keeps/going",
            "hyphen-1234 12-34 -- --- A-1 ABC-9",
            "x: y; z, w. v? u! t",
            "!?:;,.*+%&()[]{}<>|~^_=#$@`'\"",
            "a\rb",
            "a\u{0}b",
        ];
        for text in cases {
            let mut table = Vec::new();
            let decided = table_breaks(text, &mut table);
            let general = {
                let mut out = Vec::new();
                general_breaks(text, &Fonts::new(), &mut out);
                out
            };
            let ascii = text.is_ascii();
            let control = text.bytes().any(|b| b < 0x20 && b != b'\t');
            assert_eq!(
                decided,
                ascii && !control,
                "unexpected decision on {text:?}"
            );
            if decided {
                assert_eq!(table, general, "disagreement on {text:?}");
            }
            assert_eq!(
                line_breaks(text, &Fonts::new()),
                general,
                "line_breaks disagrees on {text:?}"
            );
        }
    }

    #[test]
    fn break_all_breaks_where_chromium_does_after_a_hebrew_letter() {
        for text in ["\u{5d0}|\u{5d0}", "\u{5d0}|\u{e01}", "\u{5d0}|\u{a7}"] {
            assert!(
                break_all_breaks(text, &Fonts::new()).contains(&3),
                "no break-all break in {text:?}"
            );
        }
    }
}
