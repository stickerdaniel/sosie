use std::collections::HashMap;

pub type Ranges = Vec<(usize, usize)>;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Class {
    Word,
    Space,
    Operator,
    Punct,
}

const OPERATORS: &str = "-+*/=<>!&|%^~";

fn class(c: char, operators: bool) -> Class {
    if c.is_alphanumeric() || c == '_' {
        Class::Word
    } else if c.is_whitespace() {
        Class::Space
    } else if operators && OPERATORS.contains(c) {
        Class::Operator
    } else {
        Class::Punct
    }
}

fn tokens(s: &str, operators: bool) -> Vec<(usize, &str)> {
    let mut out = Vec::new();
    let mut start = 0;
    let mut prev: Option<Class> = None;
    for (i, c) in s.char_indices() {
        let k = class(c, operators);
        if let Some(p) = prev {
            if p != k || k == Class::Punct {
                out.push((start, &s[start..i]));
                start = i;
            }
        }
        prev = Some(k);
    }
    if start < s.len() {
        out.push((start, &s[start..]));
    }
    out
}

fn is_space(t: &str) -> bool {
    t.chars().all(char::is_whitespace)
}

struct Diff<'a> {
    a: Vec<&'a str>,
    b: Vec<&'a str>,
    matched: Vec<(usize, usize)>,
}

impl Diff<'_> {
    fn solve(&mut self, a0: usize, a1: usize, b0: usize, b1: usize) {
        if a0 >= a1 || b0 >= b1 {
            return;
        }
        if a1 - a0 == b1 - b0 && self.a[a0..a1] == self.b[b0..b1] {
            self.matched.extend((0..a1 - a0).map(|i| (a0 + i, b0 + i)));
            return;
        }
        let mut count: HashMap<&str, (usize, usize, usize)> = HashMap::new();
        for i in a0..a1 {
            let e = count.entry(self.a[i]).or_insert((0, 0, 0));
            e.0 += 1;
        }
        for j in b0..b1 {
            if let Some(e) = count.get_mut(self.b[j]) {
                e.1 += 1;
                e.2 = j;
            }
        }
        let mut anchors: Vec<(usize, usize)> = (a0..a1)
            .filter(|&i| !is_space(self.a[i]))
            .filter_map(|i| {
                let &(na, nb, j) = count.get(self.a[i])?;
                (na == 1 && nb == 1).then_some((i, j))
            })
            .collect();
        if anchors.is_empty() {
            return;
        }
        anchors.sort_by_key(|&(_, j)| j);
        let chosen = longest_increasing(&anchors);
        let (mut pa, mut pb) = (a0, b0);
        for (i, j) in chosen {
            if i < pa || j < pb {
                continue;
            }
            self.solve(pa, i, pb, j);
            self.matched.push((i, j));
            let (mut ea, mut eb) = (i, j);
            while ea + 1 < a1 && eb + 1 < b1 && self.a[ea + 1] == self.b[eb + 1] {
                ea += 1;
                eb += 1;
                self.matched.push((ea, eb));
            }
            pa = ea + 1;
            pb = eb + 1;
        }
        self.solve(pa, a1, pb, b1);
    }
}

fn longest_increasing(by_b: &[(usize, usize)]) -> Vec<(usize, usize)> {
    let mut tails: Vec<usize> = Vec::new();
    let mut prev = vec![usize::MAX; by_b.len()];
    for (k, &(i, _)) in by_b.iter().enumerate() {
        let at = tails.partition_point(|&t| by_b[t].0 < i);
        if at > 0 {
            prev[k] = tails[at - 1];
        }
        if at == tails.len() {
            tails.push(k);
        } else {
            tails[at] = k;
        }
    }
    let mut out = Vec::new();
    let mut k = tails.last().copied().unwrap_or(usize::MAX);
    while k != usize::MAX {
        out.push(by_b[k]);
        k = prev[k];
    }
    out.reverse();
    out
}

fn ranges(tokens: &[(usize, &str)], unmatched: &[bool]) -> Ranges {
    let mut out: Ranges = Vec::new();
    for (&(start, t), &u) in tokens.iter().zip(unmatched) {
        if !u {
            continue;
        }
        match out.last_mut() {
            Some(last) if last.1 == start => last.1 = start + t.len(),
            _ => out.push((start, start + t.len())),
        }
    }
    out
}

fn middle<'a>(s: &'a str, fine: &[(usize, &str)], from: usize, to: usize) -> Vec<(usize, &'a str)> {
    let start = fine.get(from).map_or(s.len(), |t| t.0);
    let end = fine.get(to).map_or(s.len(), |t| t.0);
    tokens(&s[start..end], true)
        .into_iter()
        .map(|(i, t)| (start + i, t))
        .collect()
}

pub fn word_marks(deleted: &str, added: &str) -> (Ranges, Ranges) {
    let fa = tokens(deleted, false);
    let fb = tokens(added, false);
    let mut prefix = 0;
    while prefix < fa.len().min(fb.len()) && fa[prefix].1 == fb[prefix].1 {
        prefix += 1;
    }
    let mut suffix = 0;
    while suffix < (fa.len() - prefix).min(fb.len() - prefix)
        && fa[fa.len() - 1 - suffix].1 == fb[fb.len() - 1 - suffix].1
    {
        suffix += 1;
    }
    let ta = middle(deleted, &fa, prefix, fa.len() - suffix);
    let tb = middle(added, &fb, prefix, fb.len() - suffix);
    let mut d = Diff {
        a: ta.iter().map(|t| t.1).collect(),
        b: tb.iter().map(|t| t.1).collect(),
        matched: Vec::new(),
    };
    d.solve(0, d.a.len(), 0, d.b.len());
    let mut ua = vec![true; ta.len()];
    let mut ub = vec![true; tb.len()];
    for &(i, j) in &d.matched {
        ua[i] = false;
        ub[j] = false;
    }
    (ranges(&ta, &ua), ranges(&tb, &ub))
}

pub const APPROXIMATE_SHARE: f64 = 0.4;

pub fn marks_approximate(deleted: &str, marks: &Ranges) -> bool {
    let total = deleted.chars().count();
    let marked: usize = marks
        .iter()
        .map(|&(a, b)| deleted[a..b].chars().count())
        .sum();
    marked < total && marked as f64 > APPROXIMATE_SHARE * total as f64
}

pub fn suggestion_pairs(deletions: usize, additions: usize) -> usize {
    if deletions <= additions {
        deletions
    } else {
        0
    }
}

pub fn diff_pairs(deletions: usize, additions: usize) -> usize {
    if deletions == additions {
        deletions
    } else {
        0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_pair_with_most_of_its_deleted_row_marked_is_approximate() {
        let approximate = |d: &str, a: &str| marks_approximate(d, &word_marks(d, a).0);
        assert!(approximate(
            "  return `${options.baseUrl} with ${options.retries} retries and ${options.timeoutMs} ms`;",
            "  const retries = options.retries === 1 ? \"1 retry\" : `${options.retries} retries`;",
        ));
        assert!(!approximate(
            "    let weight: u32 = parts.next()?.trim().parse().ok()?;",
            "    let weight = parts.next()?.trim().parse::<u32>().ok()?;",
        ));
        assert!(!approximate("abc", "xyz"));
    }

    fn show(s: &str, r: &Ranges) -> String {
        let mut out = String::new();
        let mut last = 0;
        for &(a, b) in r {
            out.push_str(&s[last..a]);
            out.push('[');
            out.push_str(&s[a..b]);
            out.push(']');
            last = b;
        }
        out.push_str(&s[last..]);
        out
    }

    #[test]
    fn observed_marks_are_reproduced() {
        for (del, add, want_del, want_add) in [
            (
                "    let weight: u32 = parts.next()?.trim().parse().ok()?;",
                "    let weight = parts.next()?.trim().parse::<u32>().ok()?;",
                "    let weight[: u32 ]= parts.next()?.trim().parse().ok()?;",
                "    let weight[ ]= parts.next()?.trim().parse[::<u32>]().ok()?;",
            ),
            (
                "Keep the notes short and dated.",
                "Keep the notes short, dated and signed.",
                "Keep the notes short[ ]and [dated].",
                "Keep the notes short[, dated ]and [signed].",
            ),
            (
                "The report lists every row and the total.",
                "The report lists every row, then the total.",
                "The report lists every row[ and] the total.",
                "The report lists every row[, then] the total.",
            ),
            (
                "  timeoutMs: 10_000,",
                "  timeoutMs: 15_000,",
                "  timeoutMs: [10_000],",
                "  timeoutMs: [15_000],",
            ),
            (
                "    items.iter().max_by_key(|item| item.weight)",
                "    items.iter().max_by_key(|item| (item.weight, item.name.len()))",
                "    items.iter().max_by_key(|item| item.weight)",
                "    items.iter().max_by_key(|item| [(]item.weight[, item.name.len())])",
            ),
            (
                "",
                "use std::collections::BTreeMap;",
                "",
                "[use std::collections::BTreeMap;]",
            ),
            (
                "        total += item.weight;",
                "        total = total.saturating_add(item.weight);",
                "        total [+= ]item.weight;",
                "        total [= total.saturating_add(]item.weight[)];",
            ),
            (
                "pub fn index_by_name(items: &[Item]) -> HashMap<String, u32> {",
                "pub fn index_by_name(items: &[Item]) -> HashMap<&str, u32> {",
                "pub fn index_by_name(items: &[Item]) -> HashMap<[String], u32> {",
                "pub fn index_by_name(items: &[Item]) -> HashMap<[&str], u32> {",
            ),
            (
                "        result += row[\"amount\"]",
                "        result += int(row[\"amount\"])",
                "        result += row[\"amount\"]",
                "        result += [int(]row[\"amount\"][)]",
            ),
            ("same", "same", "same", "same"),
        ] {
            let (a, b) = word_marks(del, add);
            assert_eq!(show(del, &a), want_del, "{del}");
            assert_eq!(show(add, &b), want_add, "{add}");
        }
    }

    #[test]
    fn rows_pair_by_count() {
        assert_eq!(suggestion_pairs(1, 3), 1);
        assert_eq!(suggestion_pairs(2, 1), 0);
        assert_eq!(diff_pairs(1, 2), 0);
        assert_eq!(diff_pairs(2, 2), 2);
    }
}
