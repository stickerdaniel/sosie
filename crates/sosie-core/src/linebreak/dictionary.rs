use crate::fonts::Fonts;
use icu_properties::props::{GeneralCategory, GeneralCategoryGroup, LineBreak, Script};
use icu_properties::CodePointMapData;
use std::borrow::Cow;
use std::ops::Range;

const LOOKAHEAD: usize = 3;
const MAX_CANDIDATES: usize = 20;
const PAIYANNOI: char = '\u{e2f}';
const MAIYAMOK: char = '\u{e46}';

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Language {
    Thai,
    Lao,
    Khmer,
    Burmese,
}

impl Language {
    pub(crate) fn of(c: char) -> Option<Language> {
        if CodePointMapData::<LineBreak>::new().get(c) != LineBreak::ComplexContext {
            return None;
        }
        match CodePointMapData::<Script>::new().get(c) {
            Script::Thai => Some(Language::Thai),
            Script::Lao => Some(Language::Lao),
            Script::Khmer => Some(Language::Khmer),
            Script::Myanmar => Some(Language::Burmese),
            _ => None,
        }
    }

    fn min_run(self) -> usize {
        match self {
            Language::Thai => 5,
            Language::Lao | Language::Khmer | Language::Burmese => 4,
        }
    }

    fn root_combine_threshold(self) -> usize {
        match self {
            Language::Khmer => 10,
            _ => 3,
        }
    }

    fn prefix_combine_threshold(self) -> usize {
        match self {
            Language::Khmer => 5,
            _ => 3,
        }
    }

    fn ends_word(self, c: char) -> bool {
        match self {
            Language::Thai => c != '\u{e31}' && !('\u{e40}'..='\u{e44}').contains(&c),
            Language::Lao => !('\u{ec0}'..='\u{ec4}').contains(&c),
            Language::Khmer => c != '\u{17d2}',
            Language::Burmese => true,
        }
    }

    fn begins_word(self, c: char) -> bool {
        match self {
            Language::Thai => matches!(c, '\u{e01}'..='\u{e2e}' | '\u{e40}'..='\u{e44}'),
            Language::Lao => {
                matches!(c, '\u{e81}'..='\u{eae}' | '\u{edc}'..='\u{edd}' | '\u{ec0}'..='\u{ec4}')
            }
            Language::Khmer => ('\u{1780}'..='\u{17b3}').contains(&c),
            Language::Burmese => ('\u{1000}'..='\u{102a}').contains(&c),
        }
    }
}

fn is_mark(c: char) -> bool {
    c == ' '
        || GeneralCategoryGroup::Mark.contains(CodePointMapData::<GeneralCategory>::new().get(c))
}

pub(crate) struct Dictionary {
    trie: Cow<'static, [u8]>,
    offset: u32,
}

impl Dictionary {
    pub(crate) fn parse(file: Cow<'static, [u8]>) -> Option<Dictionary> {
        let u32_at = |at: usize| -> Option<u32> {
            Some(u32::from_le_bytes(file.get(at..at + 4)?.try_into().ok()?))
        };
        let header = usize::from(u16::from_le_bytes(file.get(0..2)?.try_into().ok()?));
        let trie_start = header + usize::try_from(u32_at(header)?).ok()?;
        let total = header + usize::try_from(u32_at(header + 12)?).ok()?;
        let trie_type = u32_at(header + 16)?;
        let transform = u32_at(header + 20)?;
        if trie_type & 7 != 0 || transform & 0x7f00_0000 != 0x0100_0000 {
            return None;
        }
        file.get(trie_start..total)?;
        let trie = match file {
            Cow::Borrowed(bytes) => Cow::Borrowed(&bytes[trie_start..total]),
            Cow::Owned(mut bytes) => {
                bytes.truncate(total);
                bytes.drain(..trie_start);
                Cow::Owned(bytes)
            }
        };
        Some(Dictionary {
            trie,
            offset: transform & 0x1f_ffff,
        })
    }

    fn byte(&self, c: char) -> u8 {
        match c {
            '\u{200d}' => 0xff,
            '\u{200c}' => 0xfe,
            _ => (c as u32)
                .checked_sub(self.offset)
                .filter(|&delta| delta <= 0xfd)
                .map_or(0xff, |delta| delta as u8),
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Step {
    NoMatch,
    NoValue,
    Value { last: bool },
}

const MIN_LINEAR_MATCH: u8 = 0x10;
const MIN_VALUE_LEAD: u8 = 0x20;
const MAX_BRANCH_LINEAR_SUB_NODE_LENGTH: usize = 5;

struct Cursor<'a> {
    bytes: &'a [u8],
    pos: Option<usize>,
    remaining: isize,
}

impl<'a> Cursor<'a> {
    fn new(bytes: &'a [u8]) -> Cursor<'a> {
        Cursor {
            bytes,
            pos: Some(0),
            remaining: -1,
        }
    }

    fn at(&self, pos: usize) -> Option<u8> {
        self.bytes.get(pos).copied()
    }

    fn node_result(&self, pos: usize) -> Step {
        match self.at(pos) {
            Some(node) if self.remaining < 0 && node >= MIN_VALUE_LEAD => Step::Value {
                last: node & 1 != 0,
            },
            _ => Step::NoValue,
        }
    }

    fn step(&mut self, byte: u8) -> Step {
        let step = self.try_step(byte);
        if step.is_none() {
            self.pos = None;
        }
        step.unwrap_or(Step::NoMatch)
    }

    fn try_step(&mut self, byte: u8) -> Option<Step> {
        let mut pos = self.pos?;
        if self.remaining >= 0 {
            if self.at(pos)? != byte {
                return None;
            }
            pos += 1;
            self.remaining -= 1;
            self.pos = Some(pos);
            return Some(self.node_result(pos));
        }
        loop {
            let node = self.at(pos)?;
            pos += 1;
            if node < MIN_LINEAR_MATCH {
                return self.branch(pos, usize::from(node), byte);
            }
            if node < MIN_VALUE_LEAD {
                if self.at(pos)? != byte {
                    return None;
                }
                pos += 1;
                self.remaining = isize::from(node - MIN_LINEAR_MATCH) - 1;
                self.pos = Some(pos);
                return Some(self.node_result(pos));
            }
            if node & 1 != 0 {
                return None;
            }
            pos = skip_value(pos, node);
        }
    }

    fn branch(&mut self, mut pos: usize, mut length: usize, byte: u8) -> Option<Step> {
        if length == 0 {
            length = usize::from(self.at(pos)?);
            pos += 1;
        }
        length += 1;
        while length > MAX_BRANCH_LINEAR_SUB_NODE_LENGTH {
            let split = self.at(pos)?;
            pos += 1;
            if byte < split {
                length >>= 1;
                pos = self.jump_by_delta(pos)?;
            } else {
                length -= length >> 1;
                pos = skip_delta(pos, self.at(pos)?);
            }
        }
        loop {
            let unit = self.at(pos)?;
            pos += 1;
            if unit == byte {
                let node = self.at(pos)?;
                let step = if node & 1 != 0 {
                    Step::Value { last: true }
                } else {
                    pos += 1;
                    let (delta, after) = self.read_value(pos, node >> 1)?;
                    pos = after + delta;
                    match self.at(pos)? {
                        node if node >= MIN_VALUE_LEAD => Step::Value {
                            last: node & 1 != 0,
                        },
                        _ => Step::NoValue,
                    }
                };
                self.pos = Some(pos);
                return Some(step);
            }
            length -= 1;
            pos = skip_value(pos + 1, self.at(pos)?);
            if length <= 1 {
                break;
            }
        }
        if self.at(pos)? != byte {
            return None;
        }
        pos += 1;
        self.pos = Some(pos);
        Some(self.node_result(pos))
    }

    fn read_value(&self, pos: usize, lead: u8) -> Option<(usize, usize)> {
        let b = |i: usize| self.at(pos + i).map(usize::from);
        let lead = usize::from(lead);
        Some(match lead {
            0..=0x50 => (lead.checked_sub(0x10)?, pos),
            0x51..=0x6b => (((lead - 0x51) << 8) | b(0)?, pos + 1),
            0x6c..=0x7d => (((lead - 0x6c) << 16) | (b(0)? << 8) | b(1)?, pos + 2),
            0x7e => ((b(0)? << 16) | (b(1)? << 8) | b(2)?, pos + 3),
            _ => (
                (b(0)? << 24) | (b(1)? << 16) | (b(2)? << 8) | b(3)?,
                pos + 4,
            ),
        })
    }

    fn jump_by_delta(&self, pos: usize) -> Option<usize> {
        let b = |i: usize| self.at(pos + i).map(usize::from);
        let lead = b(0)?;
        let (delta, after) = match lead {
            0..=0xbf => (lead, pos + 1),
            0xc0..=0xef => (((lead - 0xc0) << 8) | b(1)?, pos + 2),
            0xf0..=0xfd => (((lead - 0xf0) << 16) | (b(1)? << 8) | b(2)?, pos + 3),
            0xfe => ((b(1)? << 16) | (b(2)? << 8) | b(3)?, pos + 4),
            _ => (
                (b(1)? << 24) | (b(2)? << 16) | (b(3)? << 8) | b(4)?,
                pos + 5,
            ),
        };
        Some(after + delta)
    }
}

fn skip_value(pos: usize, lead: u8) -> usize {
    match lead {
        0..=0xa1 => pos,
        0xa2..=0xd7 => pos + 1,
        0xd8..=0xfb => pos + 2,
        _ => pos + 3 + usize::from((lead >> 1) & 1),
    }
}

fn skip_delta(pos: usize, lead: u8) -> usize {
    match lead {
        0..=0xbf => pos + 1,
        0xc0..=0xef => pos + 2,
        0xf0..=0xfd => pos + 3,
        _ => pos + 4 + usize::from(lead & 1),
    }
}

#[derive(Default)]
struct Word {
    count: usize,
    prefix: usize,
    offset: Option<usize>,
    mark: usize,
    current: usize,
    lengths: [usize; MAX_CANDIDATES],
}

impl Word {
    fn candidates(&mut self, pos: &mut usize, run: &[char], dictionary: &Dictionary) -> usize {
        let start = *pos;
        if self.offset != Some(start) {
            self.offset = Some(start);
            self.count = 0;
            let mut cursor = Cursor::new(&dictionary.trie);
            let mut matched = 0;
            for &c in &run[start..] {
                let step = cursor.step(dictionary.byte(c));
                matched += 1;
                if matches!(step, Step::Value { .. }) && self.count < MAX_CANDIDATES {
                    self.lengths[self.count] = matched;
                    self.count += 1;
                }
                if matches!(step, Step::NoMatch | Step::Value { last: true }) {
                    break;
                }
            }
            self.prefix = matched;
        }
        if self.count > 0 {
            *pos = start + self.lengths[self.count - 1];
        }
        self.current = self.count.saturating_sub(1);
        self.mark = self.current;
        self.count
    }

    fn accept_marked(&self, pos: &mut usize) -> usize {
        let length = self.lengths[self.mark];
        *pos = self.offset.unwrap_or(0) + length;
        length
    }

    fn back_up(&mut self, pos: &mut usize) -> bool {
        if self.current == 0 {
            return false;
        }
        self.current -= 1;
        *pos = self.offset.unwrap_or(0) + self.lengths[self.current];
        true
    }

    fn mark_current(&mut self) {
        self.mark = self.current;
    }
}

fn divide(
    language: Language,
    dictionary: &Dictionary,
    run: &[char],
    stop: impl Fn(usize) -> bool,
) -> Vec<usize> {
    let end = run.len();
    let mut breaks = Vec::new();
    if end < language.min_run() {
        return breaks;
    }
    let mut words: [Word; LOOKAHEAD] = Default::default();
    let mut found = 0usize;
    let mut pos = 0;
    while pos < end {
        let current = pos;
        let mut length = 0;
        let mut word_length = 0;
        let w = found % LOOKAHEAD;
        let candidates = words[w].candidates(&mut pos, run, dictionary);
        if candidates == 1 {
            length = words[w].accept_marked(&mut pos);
            word_length = length;
            found += 1;
        } else if candidates > 1 {
            'best: {
                if pos >= end {
                    break 'best;
                }
                loop {
                    if words[(found + 1) % LOOKAHEAD].candidates(&mut pos, run, dictionary) > 0 {
                        words[w].mark_current();
                        if pos >= end {
                            break 'best;
                        }
                        loop {
                            if words[(found + 2) % LOOKAHEAD].candidates(&mut pos, run, dictionary)
                                > 0
                            {
                                words[w].mark_current();
                                break 'best;
                            }
                            if !words[(found + 1) % LOOKAHEAD].back_up(&mut pos) {
                                break;
                            }
                        }
                    }
                    if !words[w].back_up(&mut pos) {
                        break;
                    }
                }
            }
            length = words[w].accept_marked(&mut pos);
            word_length = length;
            found += 1;
        }
        if pos < end && word_length < language.root_combine_threshold() {
            let w = found % LOOKAHEAD;
            if words[w].candidates(&mut pos, run, dictionary) == 0
                && (length == 0 || words[w].prefix < language.prefix_combine_threshold())
            {
                let mut remaining = end - (current + length);
                let mut chars = 0;
                loop {
                    let previous = run[pos];
                    pos += 1;
                    chars += 1;
                    remaining -= 1;
                    if remaining == 0 {
                        break;
                    }
                    if language.ends_word(previous) && language.begins_word(run[pos]) {
                        let next =
                            words[(found + 1) % LOOKAHEAD].candidates(&mut pos, run, dictionary);
                        pos = current + length + chars;
                        if next > 0 {
                            break;
                        }
                    }
                }
                if length == 0 {
                    found += 1;
                }
                length += chars;
            } else {
                pos = current + length;
            }
        }
        while pos < end && is_mark(run[pos]) {
            pos += 1;
            length += 1;
        }
        if language == Language::Thai && pos < end && length > 0 {
            let w = found % LOOKAHEAD;
            if words[w].candidates(&mut pos, run, dictionary) == 0
                && matches!(run[pos], PAIYANNOI | MAIYAMOK)
            {
                let mut next = run.get(pos).copied();
                if next == Some(PAIYANNOI) && !matches!(run[pos - 1], PAIYANNOI | MAIYAMOK) {
                    pos += 1;
                    length += 1;
                    next = run.get(pos).copied();
                }
                if next == Some(MAIYAMOK) && run[pos - 1] != MAIYAMOK {
                    pos += 1;
                    length += 1;
                }
            } else {
                pos = current + length;
            }
        }
        if length > 0 {
            breaks.push(current + length);
            if pos < end && stop(current + length) {
                return breaks;
            }
        }
    }
    if breaks.last().is_some_and(|&b| b >= end) {
        breaks.pop();
    }
    breaks
}

struct Run {
    language: Language,
    chars: Vec<char>,
    offsets: Vec<usize>,
    end: usize,
}

impl Run {
    fn at(text: &str, start: usize) -> Option<Run> {
        let mut chars = text.get(start..)?.char_indices();
        let (_, first) = chars.next()?;
        let language = Language::of(first)?;
        let mut run = Run {
            language,
            chars: vec![first],
            offsets: vec![start],
            end: start + first.len_utf8(),
        };
        for (i, c) in chars {
            if Language::of(c) != Some(language) {
                break;
            }
            run.chars.push(c);
            run.offsets.push(start + i);
            run.end = start + i + c.len_utf8();
        }
        Some(run)
    }

    fn breaks(&self, dictionary: &Dictionary, stop: impl Fn(usize) -> bool) -> Vec<usize> {
        divide(self.language, dictionary, &self.chars, |b| {
            stop(self.offsets[b])
        })
        .into_iter()
        .map(|b| self.offsets[b])
        .collect()
    }
}

pub(super) fn runs(text: &str, fonts: &Fonts) -> Vec<(Range<usize>, Vec<usize>)> {
    let mut out = Vec::new();
    let mut i = 0;
    while let Some(c) = text.get(i..).and_then(|rest| rest.chars().next()) {
        match Run::at(text, i) {
            Some(run) => {
                i = run.end;
                if let Some(dictionary) = fonts.dictionary(run.language) {
                    out.push((run.offsets[0]..run.end, run.breaks(dictionary, |_| false)));
                }
            }
            None => i += c.len_utf8(),
        }
    }
    out
}

pub(super) fn restart(
    text: &str,
    fonts: &Fonts,
    converged: impl Fn(usize) -> bool,
) -> Option<(usize, Vec<usize>)> {
    let run = Run::at(text, 0)?;
    let breaks = run.breaks(fonts.dictionary(run.language)?, &converged);
    let until = breaks.last().copied().filter(|&b| converged(b));
    Some((until.unwrap_or(run.end), breaks))
}
