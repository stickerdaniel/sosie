use super::{scheme, style};
use std::borrow::Cow;
use std::cell::{Cell, RefCell};
use std::collections::{HashMap, HashSet};
use std::rc::Rc;

const MAX_UNITS: usize = 1 << 19;
const UNIT_WORK: u64 = 64;
const PAIR_BYTES: usize = 8;
const MAX_DEPTH: usize = 64;
const CALL: &str = "var(";

#[derive(Clone)]
enum State<'a> {
    Raw(&'a str),
    Open(usize),
    Known(Option<Rc<str>>),
}

pub(super) struct Scope<'a> {
    own: RefCell<HashMap<&'a str, State<'a>>>,
    above: Option<Rc<Scope<'a>>>,
}

#[derive(Debug, PartialEq)]
pub(super) enum Lost {
    Invalid,
    Limit,
}

struct Call<'v> {
    before: &'v str,
    name: &'v str,
    fallback: Option<&'v str>,
    after: &'v str,
}

fn is_name(s: &str) -> bool {
    let part = |c: char| c.is_ascii_alphanumeric() || matches!(c, '-' | '_') || !c.is_ascii();
    s.len() > 2 && s.starts_with("--") && s.chars().all(part)
}

fn starts(s: &str) -> impl Iterator<Item = usize> + '_ {
    let inside = |b: u8| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_');
    let own = move |at: &usize| *at == 0 || !inside(s.as_bytes()[at - 1]);
    s.match_indices(CALL).map(|(at, _)| at).filter(own)
}

fn call(s: &str) -> Option<Call<'_>> {
    let start = starts(s).next()?;
    let body = start + CALL.len();
    let (mut depth, mut comma, mut end) = (0usize, None, s.len());
    for (i, b) in s.bytes().enumerate().skip(body) {
        match b {
            b'(' => depth += 1,
            b')' if depth == 0 => {
                end = i;
                break;
            }
            b')' => depth -= 1,
            b',' if depth == 0 && comma.is_none() => comma = Some(i),
            _ => {}
        }
    }
    Some(Call {
        before: &s[..start],
        name: s[body..comma.unwrap_or(end)].trim(),
        fallback: comma.map(|at| s[at + 1..end].trim()),
        after: s.get(end + 1..).unwrap_or_default(),
    })
}

pub(super) fn has(value: &str) -> bool {
    starts(value).next().is_some()
}

pub(super) fn varies(value: &str) -> bool {
    has(value) || scheme::varies(value)
}

pub(super) fn valid(value: &str) -> bool {
    starts(value).all(|at| {
        let rest = &value[at + CALL.len()..];
        let end = rest.find([',', ')']).unwrap_or(rest.len());
        is_name(rest[..end].trim())
    })
}

pub(super) fn declared<'a>(
    items: impl Iterator<Item = &'a str>,
) -> impl Iterator<Item = (&'a str, &'a str, bool)> {
    let pairs = items.filter_map(|d| d.split_once(':'));
    pairs.filter_map(|(name, value)| {
        let (name, (value, important)) = (name.trim(), style::importance(value));
        is_name(name).then_some((name, value, important))
    })
}

fn glue(out: &mut String, part: &str) {
    let gap = |c: char| c.is_ascii_whitespace() || matches!(c, ',' | '/');
    let before = out.chars().next_back().is_none_or(|c| c == '(' || gap(c));
    let after = part.chars().next().is_none_or(|c| c == ')' || gap(c));
    if !before && !after {
        out.push(' ');
    }
    *out += part;
}

pub(super) struct Vars {
    units: Cell<usize>,
    depth: Cell<usize>,
    cycle: Cell<usize>,
}

impl Vars {
    pub fn new() -> Vars {
        Vars {
            units: Cell::new(MAX_UNITS),
            depth: Cell::new(0),
            cycle: Cell::new(usize::MAX),
        }
    }

    pub fn work(&self) -> u64 {
        (MAX_UNITS - self.units.get()) as u64 * UNIT_WORK
    }

    fn take(&self, units: usize) -> Result<(), Lost> {
        let left = self.units.get().checked_sub(units);
        self.units.set(left.unwrap_or(0));
        left.map(|_| ()).ok_or(Lost::Limit)
    }

    pub fn scope<'a>(
        &self,
        above: Option<&Rc<Scope<'a>>>,
        declared: impl Iterator<Item = (&'a str, &'a str, bool)>,
    ) -> Option<Rc<Scope<'a>>> {
        let (mut own, mut kept) = (HashMap::new(), HashSet::new());
        for (name, value, important) in declared {
            if self.take(1 + name.len()).is_err() {
                break;
            }
            if important {
                kept.insert(name);
            }
            if important || !kept.contains(name) {
                own.insert(name, State::Raw(value));
            }
        }
        if own.is_empty() {
            return above.cloned();
        }
        Some(Rc::new(Scope {
            own: RefCell::new(own),
            above: above.cloned(),
        }))
    }

    pub fn fill<'v>(
        &self,
        value: &'v str,
        scope: Option<&Rc<Scope>>,
        dark: impl Fn() -> bool,
    ) -> Result<Cow<'v, str>, Lost> {
        if self.units.get() == 0 {
            return Err(Lost::Limit);
        }
        if !varies(value) {
            return Ok(Cow::Borrowed(value));
        }
        let text = match has(value) {
            true => Cow::Owned(self.text(value, scope)?),
            false => Cow::Borrowed(value),
        };
        if !scheme::varies(&text) {
            return Ok(text);
        }
        self.take(1 + text.len() / PAIR_BYTES)?;
        let own = scheme::chosen(&text, dark());
        own.map(Cow::Owned).ok_or(Lost::Invalid)
    }

    pub fn text(&self, value: &str, scope: Option<&Rc<Scope>>) -> Result<String, Lost> {
        let depth = self.depth.get();
        self.take(if depth < MAX_DEPTH {
            1 + value.len()
        } else {
            MAX_UNITS
        })?;
        self.depth.set(depth + 1);
        let out = self.parts(value, scope);
        self.depth.set(depth);
        out
    }

    fn parts(&self, value: &str, scope: Option<&Rc<Scope>>) -> Result<String, Lost> {
        let mut out = String::new();
        let mut rest = value;
        while let Some(call) = call(rest) {
            glue(&mut out, call.before);
            match (self.known(call.name, scope)?, call.fallback) {
                (Some(known), _) => {
                    self.take(known.len())?;
                    glue(&mut out, &known);
                }
                (None, Some(fallback)) => glue(&mut out, &self.text(fallback, scope)?),
                (None, None) => return Err(Lost::Invalid),
            }
            rest = call.after;
        }
        glue(&mut out, rest);
        Ok(out)
    }

    fn known(&self, name: &str, scope: Option<&Rc<Scope>>) -> Result<Option<Rc<str>>, Lost> {
        let mut at = scope;
        let (scope, state) = loop {
            let Some(scope) = at else {
                return Ok(None);
            };
            self.take(1 + name.len())?;
            if let Some(state) = scope.own.borrow().get(name) {
                break (scope, state.clone());
            }
            at = scope.above.as_ref();
        };
        let raw = match state {
            State::Raw(raw) => raw,
            State::Known(known) => return Ok(known),
            State::Open(depth) => {
                self.cycle.set(self.cycle.get().min(depth));
                return Ok(None);
            }
        };
        let set = |state| {
            if let Some(own) = scope.own.borrow_mut().get_mut(name) {
                *own = state;
            }
        };
        let depth = self.depth.get();
        set(State::Open(depth));
        let outer = self.cycle.replace(usize::MAX);
        let text = self.text(raw, Some(scope));
        let cycle = self.cycle.get();
        let open = if cycle < depth { cycle } else { usize::MAX };
        self.cycle.set(outer.min(open));
        let known = match text {
            Err(Lost::Limit) => return Err(Lost::Limit),
            Ok(text) if cycle > depth => match text.to_ascii_lowercase().as_str() {
                "initial" => None,
                "inherit" | "revert" | "revert-layer" | "unset" => {
                    self.known(name, scope.above.as_ref())?
                }
                _ => Some(text.into()),
            },
            _ => None,
        };
        set(State::Known(known.clone()));
        Ok(known)
    }
}

#[cfg(test)]
mod tests {
    use super::super::moment::MOMENT;
    use super::super::Svg;
    use crate::limits::Limits;
    use std::collections::BTreeSet;
    use std::rc::Rc;

    fn parsed(css: &str, attrs: &str) -> Svg {
        let svg = format!("<svg xmlns='http://www.w3.org/2000/svg'><style>{css}</style><g id='g'><rect id='e' {attrs}/></g></svg>");
        let mut work = u64::MAX;
        Svg::parse(
            svg.as_bytes(),
            &Limits::default(),
            &mut work,
            MOMENT,
            &Rc::default(),
        )
        .unwrap()
    }

    fn value(css: &str, attrs: &str, prop: &str) -> String {
        let svg = parsed(css, attrs);
        assert!(svg.missing.is_empty(), "{css}: {:?}", svg.missing);
        svg.value(svg.ids["e"], prop).unwrap_or("none").to_string()
    }

    #[test]
    fn a_custom_property_has_the_value_of_chromium() {
        for (above, own, want) in [
            ("--a:red", "fill:var(--a)", "red"),
            ("--a:red", "fill:var( --a )", "red"),
            ("--a:red", "fill:var(--a,blue)", "red"),
            ("", "fill:var(--b,blue)", "blue"),
            ("", "fill:var(--b,var(--c,lime))", "lime"),
            ("--a:1,2,3", "fill:rgb(var(--a))", "rgb(1,2,3)"),
            ("--a:var(--b);--b:red", "fill:var(--a)", "red"),
            ("--a:var(--b);--b:var(--a)", "fill:var(--a,blue)", "blue"),
            (
                "--a:var(--b,red);--b:var(--a)",
                "fill:var(--b,blue)",
                "blue",
            ),
            ("--b:lime;--a:var(--b,var(--a))", "fill:var(--a)", "lime"),
            ("--a:var(--c,red);--c:var(--c)", "fill:var(--a)", "red"),
            (
                "--a:var(--b);--b:var(--a);--c:var(--a,lime)",
                "fill:var(--c)",
                "lime",
            ),
            (
                "--c:;--a:var(--b);--b:var(--a,lime)var(--c)",
                "fill:var(--b,blue)",
                "blue",
            ),
            ("--a:red", "--a:initial;fill:var(--a,blue)", "blue"),
            ("--a:red", "--a:inherit;fill:var(--a,blue)", "red"),
            ("", "--c:var(--b,initial);fill:var(--c,blue)", "blue"),
            ("--A:red;--a:blue", "fill:var(--A)", "red"),
            ("--a:red;--b:var(--a)", "--a:blue;fill:var(--b)", "red"),
            ("--a:red", "fill:lime;fill:var(a)", "lime"),
            ("--a:red", "fill:lime;fill:var(--b)", "unset"),
            ("--a:#0", "fill:var(--a)f0", "unset"),
            ("--a:12", "fill:var(--a)", "unset"),
        ] {
            let css = format!("#g{{{above}}}#e{{{own}}}");
            assert_eq!(value(&css, "", "fill"), want, "{css}");
        }
    }

    #[test]
    fn an_attribute_and_a_keyframe_read_custom_properties() {
        for (css, attrs, prop, want) in [
            ("#g{--b:lime}", "fill='var(--b)'", "fill", "lime"),
            ("#g{--b:lime}#e{fill:red}", "fill='var(--b)'", "fill", "red"),
            ("", "opacity='var(--z,.4)'", "opacity", ".4"),
            ("#g{--b:lime}", "style='--b:blue' fill='var(--b)'", "fill", "blue"),
            ("#g{--w:5}#e{stroke-width:var(--w)}", "", "stroke-width", "5"),
            ("#g{--w:5}#e{stroke-width:var(--w)px}", "", "stroke-width", "unset"),
            ("#g{--w:12}", "style='width:var(--w)'", "width", "12"),
            ("#g{--w:12}#e{width:var(--w)}", "width='5'", "width", "unset"),
            (
                "#g{--f:#000;--t:rgb(100,200,40)}@keyframes k{from{fill:var(--f)}to{fill:var(--t)}}#e{animation:k 34s linear infinite}",
                "",
                "fill",
                "rgba(25,50,10,1)",
            ),
            (
                "#g{--r:34s linear infinite}@keyframes k{from{opacity:0}to{opacity:1}}#e{animation:var(--r) k}",
                "",
                "opacity",
                "0.25",
            ),
        ] {
            assert_eq!(value(css, attrs, prop), want, "{css} {attrs}");
        }
    }

    #[test]
    fn a_value_past_the_limit_leaves_a_warning() {
        let steps = |n: usize, step: &dyn Fn(usize) -> String| {
            let steps: String = (1..=n)
                .map(|i| format!("--a{i}:{};", step(i - 1)))
                .collect();
            format!("#g{{--a0:red;{steps}}}#e{{fill:var(--a{n})}}")
        };
        let doubled = |i| format!("var(--a{i}) var(--a{i})");
        let inside = format!(
            "#e{{fill:{}red{}}}",
            "var(--b,".repeat(5_000),
            ")".repeat(5_000)
        );
        for css in [
            steps(40, &doubled),
            steps(5_000, &|i| format!("var(--a{i})")),
            inside,
        ] {
            let svg = parsed(&css, "");
            assert_eq!(svg.missing, BTreeSet::from(["fill"]), "{}", &css[..60]);
        }
        assert_eq!(
            value(&steps(30, &|i| format!("var(--a{i})")), "", "fill"),
            "red"
        );
    }
}
