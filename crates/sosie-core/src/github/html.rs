use crate::limits::LimitError;
use html5ever::interface::tree_builder::{ElementFlags, NodeOrText, QuirksMode, TreeSink};
use html5ever::interface::ElemName;
use html5ever::tendril::{StrTendril, TendrilSink};
use html5ever::{local_name, ns, parse_fragment, Attribute, ParseOpts, QualName};
use html5ever::{LocalName, Namespace};
use std::borrow::Cow;
use std::cell::{Cell, RefCell};
use std::cmp::Reverse;

pub type NodeId = usize;

#[derive(Clone, Debug, PartialEq)]
pub enum Node {
    Root,
    Element {
        name: String,
        attrs: Vec<(String, String)>,
    },
    Text(String),
    Other,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Tree {
    nodes: Vec<Node>,
    children: Vec<Vec<NodeId>>,
    parents: Vec<Option<NodeId>>,
}

impl Tree {
    pub const ROOT: NodeId = 0;

    pub(crate) fn of(read: Vec<(Option<NodeId>, Node)>) -> Tree {
        let (parents, nodes): (Vec<_>, Vec<_>) = read.into_iter().unzip();
        let mut children = vec![Vec::new(); nodes.len()];
        for (id, parent) in parents.iter().enumerate() {
            if let Some(parent) = parent {
                children[*parent].push(id);
            }
        }
        Tree {
            nodes,
            children,
            parents,
        }
    }

    pub fn node(&self, id: NodeId) -> &Node {
        &self.nodes[id]
    }

    pub fn children(&self, id: NodeId) -> &[NodeId] {
        &self.children[id]
    }

    pub fn summary(&self, details: NodeId) -> Option<NodeId> {
        self.children(details)
            .iter()
            .copied()
            .find(|&k| self.name(k) == Some("summary"))
    }

    pub fn parent(&self, id: NodeId) -> Option<NodeId> {
        self.parents[id]
    }

    pub fn name(&self, id: NodeId) -> Option<&str> {
        match &self.nodes[id] {
            Node::Element { name, .. } => Some(name),
            _ => None,
        }
    }

    pub fn attr(&self, id: NodeId, key: &str) -> Option<&str> {
        match &self.nodes[id] {
            Node::Element { attrs, .. } => attrs
                .iter()
                .find(|(k, _)| k == key)
                .map(|(_, v)| v.as_str()),
            _ => None,
        }
    }

    pub fn set_attr(&mut self, id: NodeId, key: &str, value: String) {
        if let Node::Element { attrs, .. } = &mut self.nodes[id] {
            match attrs.iter_mut().find(|(k, _)| k == key) {
                Some((_, v)) => *v = value,
                None => attrs.push((key.to_string(), value)),
            }
        }
    }

    fn leave_out_long_names(&mut self) {
        for node in &mut self.nodes {
            let Node::Element { name, attrs } = node else {
                continue;
            };
            if name.len() > LONGEST_NAME {
                *name = "?".to_string();
            }
            for (key, value) in attrs {
                if key == "class" && value.len() > LONGEST_CLASS_LIST {
                    *value = "?".to_string();
                }
            }
        }
    }

    pub fn has_class(&self, id: NodeId, class: &str) -> bool {
        self.attr(id, "class")
            .is_some_and(|c| c.split_ascii_whitespace().any(|c| c == class))
    }

    pub fn text_content(&self, id: NodeId) -> String {
        let mut out = String::new();
        self.collect_text(id, &mut out);
        out
    }

    fn collect_text(&self, id: NodeId, out: &mut String) {
        match &self.nodes[id] {
            Node::Text(t) => out.push_str(t),
            Node::Element { name, .. } if name == "img" => {
                out.push_str(self.attr(id, "alt").unwrap_or_default());
            }
            _ => {
                for &c in &self.children[id] {
                    self.collect_text(c, out);
                }
            }
        }
    }

    pub fn node_count(&self) -> usize {
        self.nodes.len()
    }

    pub fn elements(&self) -> impl Iterator<Item = NodeId> + '_ {
        let mut stack = vec![Self::ROOT];
        std::iter::from_fn(move || {
            while let Some(id) = stack.pop() {
                stack.extend(self.children[id].iter().rev());
                if matches!(self.nodes[id], Node::Element { .. }) {
                    return Some(id);
                }
            }
            None
        })
    }

    pub fn depth(&self) -> usize {
        let mut deepest = 0;
        let mut stack = vec![(Self::ROOT, 0)];
        while let Some((id, d)) = stack.pop() {
            deepest = deepest.max(d);
            stack.extend(self.children[id].iter().map(|&c| {
                let element = matches!(self.nodes[c], Node::Element { .. });
                (c, d + usize::from(element))
            }));
        }
        deepest
    }
}

#[derive(Debug)]
struct Name(QualName);

impl ElemName for Name {
    fn ns(&self) -> &Namespace {
        &self.0.ns
    }

    fn local_name(&self) -> &LocalName {
        &self.0.local
    }
}

#[derive(Clone, Copy, Default)]
struct Links {
    parent: Option<NodeId>,
    first: Option<NodeId>,
    last: Option<NodeId>,
    prev: Option<NodeId>,
    next: Option<NodeId>,
}

struct Sink {
    nodes: RefCell<Vec<Node>>,
    links: RefCell<Vec<Links>>,
    names: RefCell<Vec<Option<QualName>>>,
    cap: usize,
    deepest: Cell<usize>,
    room: Cell<Option<usize>>,
}

impl Sink {
    fn new(cap: usize, room: usize) -> Sink {
        Sink {
            nodes: RefCell::new(vec![Node::Root]),
            links: RefCell::new(vec![Links::default()]),
            names: RefCell::new(vec![None]),
            cap,
            deepest: Cell::new(0),
            room: Cell::new(Some(room)),
        }
    }

    fn add(&self, node: Node, name: Option<QualName>) -> NodeId {
        let mut nodes = self.nodes.borrow_mut();
        nodes.push(node);
        self.links.borrow_mut().push(Links::default());
        self.names.borrow_mut().push(name);
        nodes.len() - 1
    }

    fn full(&self) -> bool {
        self.room.get().is_none() || self.nodes.borrow().len() > MAX_NODES
    }

    fn detach(&self, id: NodeId) {
        let mut l = self.links.borrow_mut();
        let Links {
            parent, prev, next, ..
        } = l[id];
        let Some(p) = parent else {
            return;
        };
        match prev {
            Some(a) => l[a].next = next,
            None => l[p].first = next,
        }
        match next {
            Some(b) => l[b].prev = prev,
            None => l[p].last = prev,
        }
        l[id].parent = None;
        l[id].prev = None;
        l[id].next = None;
    }

    fn insert(&self, parent: NodeId, before: Option<NodeId>, child: NodeOrText<NodeId>) {
        let id = match child {
            NodeOrText::AppendText(text) => {
                let prev = {
                    let l = self.links.borrow();
                    before.map_or(l[parent].last, |b| l[b].prev)
                };
                if let Some(prev) = prev {
                    if let Node::Text(t) = &mut self.nodes.borrow_mut()[prev] {
                        t.push_str(&text);
                        return;
                    }
                }
                self.add(Node::Text(text.to_string()), None)
            }
            NodeOrText::AppendNode(id) => id,
        };
        self.detach(id);
        {
            let mut l = self.links.borrow_mut();
            let prev = before.map_or(l[parent].last, |b| l[b].prev);
            l[id].parent = Some(parent);
            l[id].prev = prev;
            l[id].next = before;
            match prev {
                Some(a) => l[a].next = Some(id),
                None => l[parent].first = Some(id),
            }
            match before {
                Some(b) => l[b].prev = Some(id),
                None => l[parent].last = Some(id),
            }
        }
        if matches!(self.nodes.borrow()[id], Node::Element { .. }) {
            self.deepest.set(self.deepest.get().max(self.depth(id)));
        }
    }

    fn depth(&self, id: NodeId) -> usize {
        let nodes = self.nodes.borrow();
        let links = self.links.borrow();
        let mut depth = 0;
        let mut at = Some(id);
        while let Some(n) = at {
            if matches!(nodes[n], Node::Element { .. }) {
                depth += 1;
                if depth > self.cap.saturating_add(1) {
                    break;
                }
            }
            at = links[n].parent;
        }
        depth.saturating_sub(1)
    }

    fn children_of(&self, id: NodeId) -> Vec<NodeId> {
        let links = self.links.borrow();
        let mut out = Vec::new();
        let mut at = links[id].first;
        while let Some(c) = at {
            out.push(c);
            at = links[c].next;
        }
        out
    }
}

impl TreeSink for Sink {
    type Handle = NodeId;
    type Output = Tree;
    type ElemName<'a> = Name;

    fn finish(self) -> Tree {
        let mut children: Vec<Vec<NodeId>> = (0..self.nodes.borrow().len())
            .map(|id| self.children_of(id))
            .collect();
        let nodes = self.nodes.into_inner();
        if let Some(html) = children[Tree::ROOT].first().copied() {
            children[Tree::ROOT] = std::mem::take(&mut children[html]);
        }
        let mut parents = vec![None; nodes.len()];
        for (p, kids) in children.iter().enumerate() {
            for &k in kids {
                parents[k] = Some(p);
            }
        }
        Tree {
            nodes,
            children,
            parents,
        }
    }

    fn parse_error(&self, _: Cow<'static, str>) {}

    fn get_document(&self) -> NodeId {
        Tree::ROOT
    }

    fn elem_name(&self, target: &NodeId) -> Name {
        Name(
            self.names.borrow()[*target]
                .clone()
                .unwrap_or_else(|| QualName::new(None, ns!(html), local_name!("div"))),
        )
    }

    fn create_element(&self, name: QualName, attrs: Vec<Attribute>, _: ElementFlags) -> NodeId {
        let bytes = |a: &Attribute| 1 + a.name.local.len() + a.value.len();
        let tag = 2 + name.local.len() + attrs.iter().map(bytes).sum::<usize>();
        let room = self.room.get().and_then(|left| left.checked_sub(tag));
        self.room.set(room);
        let kept = attrs.into_iter().filter(|_| room.is_some());
        let attrs = kept
            .map(|a| (a.name.local.to_string(), a.value.to_string()))
            .collect();
        self.add(
            Node::Element {
                name: name.local.to_string(),
                attrs,
            },
            Some(name),
        )
    }

    fn create_comment(&self, _: StrTendril) -> NodeId {
        self.add(Node::Other, None)
    }

    fn create_pi(&self, _: StrTendril, _: StrTendril) -> NodeId {
        self.add(Node::Other, None)
    }

    fn append(&self, parent: &NodeId, child: NodeOrText<NodeId>) {
        self.insert(*parent, None, child);
    }

    fn append_before_sibling(&self, sibling: &NodeId, child: NodeOrText<NodeId>) {
        let Some(parent) = self.links.borrow()[*sibling].parent else {
            return;
        };
        self.insert(parent, Some(*sibling), child);
    }

    fn append_based_on_parent_node(
        &self,
        element: &NodeId,
        prev_element: &NodeId,
        child: NodeOrText<NodeId>,
    ) {
        if self.links.borrow()[*element].parent.is_some() {
            self.append_before_sibling(element, child)
        } else {
            self.append(prev_element, child)
        }
    }

    fn append_doctype_to_document(&self, _: StrTendril, _: StrTendril, _: StrTendril) {}

    fn get_template_contents(&self, target: &NodeId) -> NodeId {
        *target
    }

    fn same_node(&self, x: &NodeId, y: &NodeId) -> bool {
        x == y
    }

    fn set_quirks_mode(&self, _: QuirksMode) {}

    fn add_attrs_if_missing(&self, _: &NodeId, _: Vec<Attribute>) {}

    fn remove_from_parent(&self, target: &NodeId) {
        self.detach(*target);
    }

    fn reparent_children(&self, node: &NodeId, new_parent: &NodeId) {
        for c in self.children_of(*node) {
            self.append(new_parent, NodeOrText::AppendNode(c));
        }
    }
}

const CHUNK: usize = 512;
const MAX_COMPARISONS: u64 = 1 << 25;
const MAX_ADDED: usize = 1 << 14;
pub(crate) const MAX_NODES: usize = 1 << 18;
const LONGEST_NAME: usize = 128;
const LONGEST_CLASS_LIST: usize = 512;

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum InTag {
    Name,
    Space,
    Key,
    AfterKey,
    Equals,
    Value,
    DoubleQuoted,
    SingleQuoted,
}

impl InTag {
    fn after(self, b: u8) -> Option<InTag> {
        use InTag::*;
        Some(match (self, b) {
            (DoubleQuoted, b'"') | (SingleQuoted, b'\'') => Space,
            (DoubleQuoted | SingleQuoted, _) => self,
            (_, b'>') => return None,
            (Equals, b'"') => DoubleQuoted,
            (Equals, b'\'') => SingleQuoted,
            (Key | AfterKey, b'=') => Equals,
            (Name | Space | Key | AfterKey, b'/') => Space,
            (_, b'\t' | b'\n' | b'\x0c' | b'\r' | b' ') => match self {
                Key | AfterKey => AfterKey,
                Equals => Equals,
                _ => Space,
            },
            (Space | AfterKey, _) => Key,
            (Equals, _) => Value,
            _ => self,
        })
    }
}

fn comparisons(html: &str) -> u64 {
    let mut open: Vec<(InTag, Reverse<u64>)> = Vec::new();
    let mut sum = 0;
    let mut before = [0; 2];
    for b in html.bytes() {
        let mut most = 0;
        open.retain_mut(|(at, Reverse(attributes))| {
            let Some(to) = at.after(b) else {
                return false;
            };
            if to == InTag::Key && *at != InTag::Key {
                most = most.max(*attributes);
                *attributes += 1;
            }
            *at = to;
            true
        });
        sum += most;
        if b.is_ascii_alphabetic() && (before[1] == b'<' || before == *b"</") {
            open.push((InTag::Name, Reverse(0)));
        }
        if open.len() > 1 {
            open.sort_unstable();
            open.dedup_by_key(|(at, _)| *at);
        }
        before = [before[1], b];
    }
    sum
}

pub fn parse(html: &str, max_depth: usize) -> Result<Tree, LimitError> {
    if comparisons(html) > MAX_COMPARISONS {
        return Err(LimitError::Attributes {
            max: MAX_COMPARISONS,
        });
    }
    let mut tree = build(html, max_depth)?;
    tree.leave_out_long_names();
    Ok(tree)
}

fn build(html: &str, max_depth: usize) -> Result<Tree, LimitError> {
    let too_deep = |depth| LimitError::Nesting {
        depth,
        max: max_depth,
    };
    let context = QualName::new(None, ns!(html), local_name!("div"));
    let sink = Sink::new(max_depth, html.len() + MAX_ADDED);
    let mut opts = ParseOpts::default();
    opts.tokenizer.discard_bom = false;
    let mut parser = parse_fragment(sink, opts, context, Vec::new(), false);
    let mut rest = html.strip_prefix('\u{feff}').unwrap_or(html);
    while !rest.is_empty() {
        let mut at = rest.len().min(CHUNK);
        while !rest.is_char_boundary(at) {
            at += 1;
        }
        let (head, tail) = rest.split_at(at);
        parser.process(StrTendril::from_slice(head));
        let sink = &parser.tokenizer.sink.sink;
        let deepest = sink.deepest.get();
        if deepest > max_depth {
            return Err(too_deep(deepest));
        }
        if sink.full() {
            return Err(LimitError::Elements);
        }
        rest = tail;
    }
    let tree = parser.finish();
    match tree.depth() {
        depth if depth > max_depth => Err(too_deep(depth)),
        _ => Ok(tree),
    }
}
