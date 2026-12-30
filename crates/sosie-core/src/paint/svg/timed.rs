use super::moment::Clock;
use super::path::{self, number_end};
use super::style;
use crate::github::html::{NodeId, Tree};
use std::cmp::Reverse;
use std::collections::{BinaryHeap, HashMap};

const UNITS: usize = 256;
const STEP: usize = 16;
const ELEMENTS: [&str; 4] = ["animate", "animateMotion", "animateTransform", "set"];
const USUAL: [(&str, &str); 3] = [
    ("accumulate", "none"),
    ("additive", "replace"),
    ("calcMode", "linear"),
];
const UNREAD: [&str; 4] = ["end", "max", "min", "repeatDur"];
const FOREVER: i64 = i64::MAX;
const LONGEST: f64 = 1e15;

#[derive(Default)]
pub(super) struct Target {
    pub opacity: Option<String>,
    pub lost: bool,
    pub faded: bool,
}

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
enum Kind {
    Opacity,
    Path,
    Translate,
}

struct Run {
    begin: i64,
    value: String,
}

struct Play {
    each: i64,
    whole: i64,
    freeze: bool,
    begin: Option<i64>,
}

struct Next {
    play: usize,
    at_end: bool,
    wait: i64,
}

enum Begin<'a> {
    Never,
    At(i64),
    After {
        id: &'a str,
        at_end: bool,
        wait: i64,
    },
}

pub(super) fn is_timed(tag: &str) -> bool {
    ELEMENTS.contains(&tag)
}

pub(super) fn apply(
    tree: &mut Tree,
    root: NodeId,
    ids: &HashMap<String, NodeId>,
    timed: &[NodeId],
    clock: &mut Clock,
) -> HashMap<NodeId, Target> {
    let mut targets: HashMap<NodeId, Target> = HashMap::new();
    let mut runs: HashMap<(NodeId, Kind), Run> = HashMap::new();
    let plays = plays(tree, ids, timed, clock);
    for (&id, play) in timed.iter().zip(plays) {
        let Some(target) = tree.parent(id) else {
            continue;
        };
        let own = targets.entry(target).or_default();
        let kind = kind(tree, id).filter(|kind| *kind != Kind::Translate || target != root);
        let run = kind
            .zip(play)
            .map(|(kind, play)| (kind, run(tree, id, kind, &play, clock)));
        let Some((kind, Some(run))) = run else {
            own.lost = true;
            own.faded |= tree.attr(id, "attributeName") == Some("opacity");
            continue;
        };
        let Some(run) = run else {
            continue;
        };
        let key = (target, kind);
        if runs.get(&key).is_none_or(|last| last.begin <= run.begin) {
            runs.insert(key, run);
        }
    }
    for ((target, kind), Run { value, .. }) in runs {
        match kind {
            Kind::Opacity => targets.entry(target).or_default().opacity = Some(value),
            Kind::Path => tree.set_attr(target, "d", value),
            Kind::Translate => tree.set_attr(target, "transform", value),
        }
    }
    targets
}

fn kind(tree: &Tree, id: NodeId) -> Option<Kind> {
    let usual = |(name, usual)| tree.attr(id, name).is_none_or(|v| v == usual);
    let read = USUAL.into_iter().all(usual) && tree.attr(id, "href").is_none();
    let name = tree.attr(id, "attributeName").filter(|_| read)?;
    match (tree.name(id)?, name, tree.attr(id, "type")) {
        ("animate", "opacity", _) => Some(Kind::Opacity),
        ("animate", "d", _) => Some(Kind::Path),
        ("animateTransform", "transform", None | Some("translate"))
            if tree.attr(id, "attributeType") != Some("CSS") =>
        {
            Some(Kind::Translate)
        }
        _ => None,
    }
}

fn plays(
    tree: &Tree,
    ids: &HashMap<String, NodeId>,
    timed: &[NodeId],
    clock: &mut Clock,
) -> Vec<Option<Play>> {
    let places: HashMap<NodeId, usize> = timed.iter().enumerate().map(|(i, id)| (*id, i)).collect();
    let mut nexts: Vec<Vec<Next>> = timed.iter().map(|_| Vec::new()).collect();
    let mut queue = BinaryHeap::new();
    let mut plays = Vec::new();
    for (i, &id) in timed.iter().enumerate() {
        let read = play(tree, id, clock);
        let (play, begins) = read.map_or((None, Vec::new()), |(play, begins)| (Some(play), begins));
        plays.push(play);
        for begin in begins {
            match begin {
                Begin::At(at) => queue.push(Reverse((at, i))),
                Begin::After { id, at_end, wait } => {
                    if let Some(&first) = ids.get(id).and_then(|id| places.get(id)) {
                        nexts[first].push(Next {
                            play: i,
                            at_end,
                            wait,
                        });
                    }
                }
                Begin::Never => {}
            }
        }
    }
    let mut lost = Vec::new();
    for (i, play) in plays.iter().enumerate() {
        let whole = play.as_ref().map_or(0, |play| play.whole);
        let from = |next: &Next| if next.at_end { whole } else { 0 };
        let early = nexts[i]
            .iter()
            .filter(|next| from(next) + next.wait.min(0) < 0);
        lost.extend(early.map(|next| next.play));
        lost.extend(play.is_none().then_some(i));
    }
    let now = micros(clock.now());
    while let Some(Reverse((at, i))) = queue.pop().filter(|Reverse((at, _))| *at <= now) {
        let Some(play) = &mut plays[i] else {
            continue;
        };
        let end = at.saturating_add(play.whole);
        if play.begin == Some(at) || end <= 0 {
            continue;
        }
        if clock.take(STEP * (1 + nexts[i].len())).is_err() {
            return timed.iter().map(|_| None).collect();
        }
        let before = play.begin.replace(at);
        let cut = before.is_some_and(|before| before.saturating_add(play.whole) > at);
        for next in &nexts[i] {
            let from = match next.at_end {
                true => [(end < FOREVER).then_some(end), cut.then_some(at)],
                false => [Some(at), None],
            };
            for from in from.into_iter().flatten() {
                let begin = from + next.wait;
                if begin < at.max(0) {
                    lost.push(next.play);
                }
                queue.push(Reverse((begin, next.play)));
            }
        }
    }
    while let Some(i) = lost.pop() {
        plays[i] = None;
        lost.extend(nexts[i].drain(..).map(|next| next.play));
    }
    plays
}

fn play<'a>(tree: &'a Tree, id: NodeId, clock: &mut Clock) -> Option<(Play, Vec<Begin<'a>>)> {
    let get = |name: &str| tree.attr(id, name);
    let begin = get("begin").unwrap_or("0");
    clock.take(UNITS + begin.len()).ok()?;
    let read = UNREAD.iter().all(|name| get(name).is_none());
    if !read || get("restart").is_some_and(|v| v != "always") {
        return None;
    }
    let begins = begin.split(';').map(str::trim).filter(|v| !v.is_empty());
    let begins = begins.map(start).collect::<Option<Vec<_>>>()?;
    let early = |begin: &Begin| matches!(begin, Begin::At(at) if *at < 0);
    if begins.len() > 1 && begins.iter().any(early) {
        return None;
    }
    let each = seconds(get("dur")?).filter(|each| *each > 0)?;
    let whole = match get("repeatCount").map(str::trim) {
        None => each,
        Some("indefinite") => FOREVER,
        Some(count) => {
            let count = style::number(count).filter(|count| *count > 0.0)?;
            (each as f64 * f64::from(count)) as i64
        }
    };
    let play = Play {
        each,
        whole,
        freeze: get("fill") == Some("freeze"),
        begin: None,
    };
    Some((play, begins))
}

fn start(s: &str) -> Option<Begin<'_>> {
    if let Some(at) = seconds(s) {
        return Some(Begin::At(at));
    }
    let (name, wait) = match s.find('+').or_else(|| s.find('-')) {
        Some(sign) => {
            let back = s[sign..].starts_with('-');
            let wait = seconds(&s[sign + 1..]).map(|wait| if back { -wait } else { wait });
            (s[..sign].trim(), wait)
        }
        None => (s, Some(0)),
    };
    let Some(wait) = wait else {
        return Some(Begin::Never);
    };
    let (id, edge) = name.split_once('.').filter(|(id, _)| !id.is_empty())?;
    match edge {
        "begin" | "end" => Some(Begin::After {
            id,
            at_end: edge == "end",
            wait,
        }),
        _ => None,
    }
}

fn run(tree: &Tree, id: NodeId, kind: Kind, play: &Play, clock: &mut Clock) -> Option<Option<Run>> {
    let (values, times) = (tree.attr(id, "values")?, tree.attr(id, "keyTimes"));
    clock.take(values.len() + times.map_or(0, str::len)).ok()?;
    let Some(begin) = play.begin else {
        return Some(None);
    };
    let past = micros(clock.now()) - begin;
    let turn = match past < play.whole {
        true => past % play.each,
        false if play.freeze => match play.whole % play.each {
            0 => play.each,
            rest => rest,
        },
        false => return Some(None),
    };
    let value = value(kind, values, times, turn as f64 / play.each as f64)?;
    Some(Some(Run { begin, value }))
}

fn micros(seconds: f64) -> i64 {
    (seconds * 1e6).clamp(-LONGEST, LONGEST) as i64
}

fn seconds(s: &str) -> Option<i64> {
    let s = s.trim();
    let (value, unit) = s.split_at(number_end(s.as_bytes()));
    let value = value.parse::<f64>().ok().filter(|v| v.is_finite())?;
    let value = match unit {
        "" | "s" => value,
        "ms" => value / 1000.0,
        "min" => value * 60.0,
        "h" => value * 3600.0,
        _ => return None,
    };
    Some(micros(value))
}

fn list(s: &str) -> Vec<&str> {
    let s = s.trim();
    let s = s.strip_suffix(';').unwrap_or(s);
    s.split(';').map(str::trim).collect()
}

fn value(kind: Kind, values: &str, times: Option<&str>, x: f64) -> Option<String> {
    let values = list(values);
    let last = values.len() - 1;
    let times: Vec<f64> = match times {
        Some(times) => {
            let read = |v: &str| style::number(v).map(f64::from);
            list(times).into_iter().map(read).collect::<Option<_>>()?
        }
        None => (0..=last).map(|i| i as f64 / last.max(1) as f64).collect(),
    };
    let ends = times.first() == Some(&0.0) && (last == 0 || times.last() == Some(&1.0));
    let empty = values.iter().any(|v| v.is_empty());
    if empty || times.len() != values.len() || !ends || !times.is_sorted() {
        return None;
    }
    let i = times.iter().rposition(|at| *at <= x)?;
    let to = (i + 1).min(last);
    let t = if to > i {
        (x - times[i]) / (times[to] - times[i])
    } else {
        0.0
    };
    mix(kind, values[i], values[to], t)
}

fn mix(kind: Kind, from: &str, to: &str, t: f64) -> Option<String> {
    let blend = |a: f32, b: f32| (f64::from(a) + (f64::from(b) - f64::from(a)) * t) as f32;
    match kind {
        Kind::Opacity => {
            let value = blend(style::number(from)?, style::number(to)?);
            Some(value.clamp(0.0, 1.0).to_string())
        }
        Kind::Path => path::mix(from, to, blend),
        Kind::Translate => {
            let point = |s: &str| match *style::numbers(s)? {
                [x] => Some((x, 0.0)),
                [x, y] => Some((x, y)),
                _ => None,
            };
            let ((ax, ay), (bx, by)) = (point(from)?, point(to)?);
            Some(format!("translate({} {})", blend(ax, bx), blend(ay, by)))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::moment::{MAX_UNITS, MOMENT};
    use super::super::Svg;
    use crate::limits::Limits;
    use std::collections::BTreeSet;
    use std::rc::Rc;

    const FADE: &str = "attributeName='opacity' values='0;1' dur='34s' repeatCount='indefinite'";

    fn parsed(css: &str, attrs: &str, body: &str) -> Svg {
        let svg = format!("<svg xmlns='http://www.w3.org/2000/svg'><style>{css}</style><path id='e' {attrs}>{body}</path></svg>");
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

    fn drawn(css: &str, attrs: &str, body: &str, prop: &str) -> String {
        let svg = parsed(css, attrs, body);
        assert!(svg.missing.is_empty(), "{body}: {:?}", svg.missing);
        svg.value(svg.ids["e"], prop).unwrap_or("1").to_string()
    }

    fn animate(attrs: &str) -> String {
        format!("<animate repeatCount='indefinite' {attrs}/>")
    }

    #[test]
    fn an_animate_element_has_the_value_of_chromium_at_the_moment() {
        for (attrs, want) in [
            ("dur='34s' values='0;1'", "0.25"),
            ("dur='34' values=' 0 ; 1 ; '", "0.25"),
            ("dur='17000ms' values='0;.5;0'", "0.5"),
            ("dur='.5min' values='0;.6'", "0.17"),
            ("dur='.01h' values='0;.72'", "0.17"),
            ("dur='34s' values='.3'", "0.3"),
            ("dur='34s' values='0;.2;.6;1' keyTimes='0;.25;.25;1'", "0.6"),
            ("dur='17s' values='0;.4;1' keyTimes='0;.8;1'", "0.25"),
            ("dur='34s' values='0;1' begin='-8.5s'", "0.5"),
            ("dur='17s' values='0;1' begin='0s;4.25s;9s'", "0.25"),
            ("dur='17s' values='0;1' begin='4.25s;2s'", "0.25"),
            ("dur='17s' values='0;3'", "1"),
            ("dur='17s' values='0;1' begin='9s'", ".9"),
            ("dur='34s' values='0;1' calcMode='linear'", "0.25"),
            (
                "dur='34s' values='0;1' calcmod='spline' keySplines='1 0 1 0'",
                "0.25",
            ),
        ] {
            let body = animate(&format!("attributeName='opacity' {attrs}"));
            assert_eq!(drawn("", "opacity='.9'", &body, "opacity"), want, "{attrs}");
        }
    }

    #[test]
    fn paths_and_translations_move_as_in_chromium() {
        let path = |values: &str| {
            let body = animate(&format!("attributeName='d' dur='34s' values='{values}'"));
            drawn("", "d='M9 9'", &body, "d")
        };
        assert_eq!(path("M0 0L10 10;M20,4L30-50"), "M 5 1L 15 -5");
        assert_eq!(
            path("M0 0C1 2 3 4 5 6z;M4 4C5 6 7 8 9 10z"),
            "M 1 1C 2 3 4 5 6 7z"
        );
        assert_eq!(
            path("M0 0A1 1 0 01 2 2;M0 0A1 1 0 01 2 2"),
            "M0 0A1 1 0 01 2 2"
        );
        for (attrs, want) in [
            ("type='translate' values='0 0;40,8'", "translate(10 2)"),
            ("values='4;-4'", "translate(2 0)"),
        ] {
            let attrs = format!("attributeName='transform' dur='34s' {attrs}");
            let body = animate(&attrs).replace("animate ", "animateTransform ");
            let moved = drawn("", "transform='scale(3)'", &body, "transform");
            assert_eq!(moved, want, "{attrs}");
        }
    }

    #[test]
    fn the_last_animation_wins_as_in_chromium() {
        let timed = |values: &str, attrs: &str| {
            animate(&format!(
                "attributeName='opacity' values='{values}' dur='17s' {attrs}"
            ))
        };
        let fade = |attrs: &str| timed("0;1", attrs);
        let both = |a: &str, b: &str| fade(a) + &fade(b);
        let keyframes = "@keyframes k{from,to{opacity:.7}}#e{animation:k 9s infinite}";
        for (css, attrs, body, want) in [
            ("", "", both("begin='4.25s'", ""), "0.25"),
            ("", "", both("", "begin='4.25s'"), "0.25"),
            ("", "", both("begin='4.25s'", "begin='9s'"), "0.25"),
            ("", "", fade("") + &timed(".1", ""), "0.1"),
            ("path{opacity:.3}", "", fade(""), "0.5"),
            ("", "style='opacity:.3'", fade(""), "0.5"),
            (keyframes, "", fade(""), "0.7"),
        ] {
            assert_eq!(drawn(css, attrs, &body, "opacity"), want, "{css} {body}");
        }
        let body = "<animateTransform attributeName='transform' values='1;2' dur='9s' repeatCount='indefinite'/>";
        let css = "path{transform:scale(2)}";
        assert_eq!(drawn(css, "", body, "transform"), "scale(2)");
    }

    fn chain(first: &str, second: &str) -> Svg {
        let animate = |id: &str, attrs: &str| {
            let own = |name: &str, usual: &str| match attrs.contains(&format!("{name}=")) {
                true => String::new(),
                false => format!("{name}='{usual}'"),
            };
            let (id, values) = (own("id", id), own("values", "0;1"));
            format!("<animate attributeName='opacity' {id} {values} {attrs}/>")
        };
        let (first, second) = (animate("a", first), animate("b", second));
        let svg = format!("<svg xmlns='http://www.w3.org/2000/svg'><g>{first}</g><path id='e' opacity='.9'>{second}</path></svg>");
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

    #[test]
    fn an_animation_starts_after_another_one_as_in_chromium() {
        for (first, second, want) in [
            ("dur='2s'", "begin='a.end' dur='13s'", 0.5),
            ("begin='1s' dur='9s'", "begin='a.begin+1s' dur='13s'", 0.5),
            ("begin='1s' dur='2s'", "begin='a.end - 1s' dur='13s'", 0.5),
            (
                "begin='0s;6s' dur='20s'",
                "begin='a.end' dur='17s'",
                0.147_059,
            ),
            ("dur='2s'", "begin='a.end' dur='2s'", 0.9),
            ("dur='2s'", "begin='a.end' dur='2s' fill='freeze'", 1.0),
            (
                "dur='2s'",
                "begin='a.end' dur='2s' fill='freeze' repeatCount='1.5'",
                0.499999,
            ),
            ("dur='2s'", "begin='a.end' dur='2s' repeatCount='4'", 0.25),
            ("begin='0s;b.end' dur='5s'", "begin='a.end' dur='5s'", 0.7),
            ("dur='2s'", "begin='0s;b.end' dur='2s'", 0.25),
            (
                "begin='0s;1s' dur='4s'",
                "begin='a.end' dur='15s'",
                0.233333,
            ),
            (
                "dur='2s' repeatCount='indefinite'",
                "begin='a.end' dur='15s'",
                0.9,
            ),
            (
                "dur='2s' repeatCount='indefinite'",
                "begin='a.end+1s' dur='15s'",
                0.9,
            ),
            ("dur='2s'", "begin='c.end' dur='15s'", 0.9),
            ("dur='2s'", "begin='e.end' dur='15s'", 0.9),
            ("begin='b.end' dur='2s'", "begin='a.end' dur='15s'", 0.9),
            ("begin='-3s' dur='2s'", "begin='a.end' dur='15s'", 0.9),
            ("begin='-3s' dur='4s'", "begin='a.end' dur='15s'", 0.5),
            ("id='a-b' dur='2s'", "begin='a-b.end' dur='13s'", 0.9),
            ("id='a-b' dur='2s'", "begin='a-b.end+0s' dur='13s'", 0.5),
            ("dur='2s'", "begin='' dur='13s'", 0.9),
            ("dur='2s'", "begin=';2s;' dur='13s'", 0.5),
            (
                "dur='1.7s' repeatCount='5'",
                "begin='a.end' dur='13s' values='.5;1'",
                0.5,
            ),
            ("dur='8.5s'", "dur='8.5s'", 0.9),
            (
                "begin='0s;b.begin' dur='4s'",
                "begin='a.begin' dur='17s'",
                0.5,
            ),
            ("dur='9e99h'", "begin='a.begin--9e99h' dur='9s'", 0.9),
        ] {
            let svg = chain(first, second);
            let own = svg.value(svg.ids["e"], "opacity").unwrap();
            let own: f32 = own.parse().unwrap();
            assert!((own - want).abs() < 0.001, "{first} {second}: {own} {want}");
            assert!(svg.missing.is_empty(), "{first} {second}");
        }
    }

    #[test]
    fn a_start_that_sosie_cannot_know_leaves_a_warning() {
        for (first, second) in [
            ("dur='2s' end='1s'", "begin='a.end' dur='9s'"),
            ("dur='2s' min='3s'", "begin='a.end' dur='9s'"),
            ("dur='2s' restart='never'", "begin='a.end' dur='9s'"),
            ("dur='2s'", "begin='a.begin-1s' dur='9s'"),
            ("dur='2s'", "begin='a.end-3s' dur='9s'"),
            ("dur='2s'", "begin='a.click' dur='9s'"),
            ("dur='2s'", "begin='-1s;a.end' dur='9s'"),
            ("dur='2s' begin='click'", "begin='a.end' dur='9s'"),
            ("dur='.1ms' begin='0s;a.end'", "begin='a.end' dur='9s'"),
            ("begin='9s' dur='2s'", "begin='a.begin-1s' dur='9s'"),
            ("begin='0s;3s' dur='5s'", "begin='a.end-1s' dur='9s'"),
            ("dur='2s' end='1s'", "begin='0s;a.end' dur='9s'"),
        ] {
            let svg = chain(first, second);
            let own = svg.value(svg.ids["e"], "opacity");
            assert_eq!(own, Some(".9"), "{first} {second}");
            assert_eq!(
                svg.missing,
                BTreeSet::from(["animation"]),
                "{first} {second}"
            );
        }
    }

    #[test]
    fn an_animate_element_that_sosie_cannot_draw_leaves_a_warning() {
        let lost = BTreeSet::from(["animation"]);
        let timed = |attrs: &str| format!("<animate {attrs}/>");
        let long = format!("{FADE} begin='{}0s'", "0s;".repeat(MAX_UNITS / 3));
        for body in [
            timed("attributeName='opacity' from='0' to='1' dur='9s' repeatCount='indefinite'"),
            timed("attributeName='opacity' values='0;1' dur='9s' repeatCount='0'"),
            timed("attributeName='opacity' values='0;1' repeatCount='indefinite'"),
            timed("attributeName='r' values='0;1' dur='9s' repeatCount='indefinite'"),
            timed(&format!("{FADE} begin='click'")),
            timed(&format!("{FADE} begin='-3s;2s'")),
            timed(&format!("{FADE} calcMode='spline'")),
            timed(&format!("{FADE} additive='sum'")),
            timed(&format!("{FADE} end='3s'")),
            timed(&format!("{FADE} keyTimes='0;.5'")),
            timed(&format!("{FADE} keyTimes='0;.5;1'")),
            timed("attributeName='opacity' values='0;1;0;1' keyTimes='0;.6;.3;1' dur='9s' repeatCount='indefinite'"),
            timed(&long),
            timed("attributeName='d' values='M0 0L1 1;M0 0T9 9' dur='9s' repeatCount='indefinite'"),
            timed("attributeName='d' values='' dur='9s' repeatCount='indefinite'"),
            "<set attributeName='opacity' to='0'/>".to_string(),
            "<animateMotion path='M0 0H9' dur='9s' repeatCount='indefinite'/>".to_string(),
            "<animateTransform attributeName='transform' type='rotate' values='0;9' dur='9s' repeatCount='indefinite'/>".to_string(),
            "<animateTransform attributeName='transform' attributeType='CSS' values='1;9' dur='9s' repeatCount='indefinite'/>".to_string(),
        ] {
            let svg = parsed("", "opacity='.9' d='M9 9'", &body);
            let name = &body[..body.len().min(120)];
            assert_eq!(svg.missing, lost, "{name}");
            for (prop, own) in [("opacity", Some(".9")), ("d", Some("M9 9")), ("transform", None)] {
                assert_eq!(svg.value(svg.ids["e"], prop), own, "{name}");
            }
        }
    }

    #[test]
    fn an_animation_of_the_transform_of_the_image_itself_leaves_a_warning() {
        let svg = "<svg xmlns='http://www.w3.org/2000/svg'><animateTransform attributeName='transform' values='0;40' dur='34s' repeatCount='indefinite'/></svg>";
        let mut work = u64::MAX;
        let svg = Svg::parse(
            svg.as_bytes(),
            &Limits::default(),
            &mut work,
            MOMENT,
            &Rc::default(),
        )
        .unwrap();
        assert_eq!(svg.missing, BTreeSet::from(["animation"]));
    }

    #[test]
    fn a_transparent_element_warns_only_when_its_opacity_is_unread() {
        let lost = |name: &str| {
            let body = format!("<animate attributeName='{name}' from='0' to='1' dur='9s'/>");
            !parsed("", "opacity='0'", &body).missing.is_empty()
        };
        assert!(!lost("d"));
        assert!(lost("opacity"));
    }
}
