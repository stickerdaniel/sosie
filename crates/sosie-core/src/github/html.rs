use html5ever::interface::tree_builder::{ElementFlags, NodeOrText, QuirksMode, TreeSink};
use html5ever::interface::ElemName;
use html5ever::tendril::{StrTendril, TendrilSink};
use html5ever::{local_name, ns, parse_fragment, Attribute, QualName};
use html5ever::{LocalName, Namespace};
use std::borrow::Cow;
use std::cell::{Cell, RefCell};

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

    pub fn node(&self, id: NodeId) -> &Node {
        &self.nodes[id]
    }

    pub fn children(&self, id: NodeId) -> &[NodeId] {
        &self.children[id]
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
            _ => {
                for &c in &self.children[id] {
                    self.collect_text(c, out);
                }
            }
        }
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

struct Sink {
    nodes: RefCell<Vec<Node>>,
    children: RefCell<Vec<Vec<NodeId>>>,
    parent: RefCell<Vec<Option<NodeId>>>,
    names: RefCell<Vec<Option<QualName>>>,
    cap: usize,
    deepest: Cell<usize>,
}

impl Sink {
    fn new(cap: usize) -> Sink {
        Sink {
            nodes: RefCell::new(vec![Node::Root]),
            children: RefCell::new(vec![Vec::new()]),
            parent: RefCell::new(vec![None]),
            names: RefCell::new(vec![None]),
            cap,
            deepest: Cell::new(0),
        }
    }

    fn add(&self, node: Node, name: Option<QualName>) -> NodeId {
        let mut nodes = self.nodes.borrow_mut();
        nodes.push(node);
        self.children.borrow_mut().push(Vec::new());
        self.parent.borrow_mut().push(None);
        self.names.borrow_mut().push(name);
        nodes.len() - 1
    }

    fn detach(&self, id: NodeId) {
        if let Some(p) = self.parent.borrow_mut()[id].take() {
            self.children.borrow_mut()[p].retain(|&c| c != id);
        }
    }

    fn insert(&self, parent: NodeId, index: usize, child: NodeOrText<NodeId>) {
        let id = match child {
            NodeOrText::AppendText(text) => {
                let prev = index
                    .checked_sub(1)
                    .map(|i| self.children.borrow()[parent][i]);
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
        let index = index.min(self.children.borrow()[parent].len());
        self.children.borrow_mut()[parent].insert(index, id);
        self.parent.borrow_mut()[id] = Some(parent);
        if matches!(self.nodes.borrow()[id], Node::Element { .. }) {
            self.deepest.set(self.deepest.get().max(self.depth(id)));
        }
    }

    fn depth(&self, id: NodeId) -> usize {
        let nodes = self.nodes.borrow();
        let parents = self.parent.borrow();
        let mut depth = 0;
        let mut at = Some(id);
        while let Some(n) = at {
            if matches!(nodes[n], Node::Element { .. }) {
                depth += 1;
                if depth > self.cap + 1 {
                    break;
                }
            }
            at = parents[n];
        }
        depth.saturating_sub(1)
    }
}

impl TreeSink for Sink {
    type Handle = NodeId;
    type Output = Tree;
    type ElemName<'a> = Name;

    fn finish(self) -> Tree {
        let nodes = self.nodes.into_inner();
        let mut children = self.children.into_inner();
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
        let attrs = attrs
            .into_iter()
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
        let end = self.children.borrow()[*parent].len();
        self.insert(*parent, end, child);
    }

    fn append_before_sibling(&self, sibling: &NodeId, child: NodeOrText<NodeId>) {
        let Some(parent) = self.parent.borrow()[*sibling] else {
            return;
        };
        let index = self.children.borrow()[parent]
            .iter()
            .position(|&c| c == *sibling)
            .unwrap_or(0);
        self.insert(parent, index, child);
    }

    fn append_based_on_parent_node(
        &self,
        element: &NodeId,
        prev_element: &NodeId,
        child: NodeOrText<NodeId>,
    ) {
        if self.parent.borrow()[*element].is_some() {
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

    fn add_attrs_if_missing(&self, target: &NodeId, attrs: Vec<Attribute>) {
        if let Node::Element { attrs: have, .. } = &mut self.nodes.borrow_mut()[*target] {
            for a in attrs {
                let key = a.name.local.to_string();
                if !have.iter().any(|(k, _)| *k == key) {
                    have.push((key, a.value.to_string()));
                }
            }
        }
    }

    fn remove_from_parent(&self, target: &NodeId) {
        self.detach(*target);
    }

    fn reparent_children(&self, node: &NodeId, new_parent: &NodeId) {
        let moved = std::mem::take(&mut self.children.borrow_mut()[*node]);
        for c in moved {
            self.parent.borrow_mut()[c] = None;
            self.append(new_parent, NodeOrText::AppendNode(c));
        }
    }
}

const CHUNK: usize = 512;

pub fn parse(html: &str, max_depth: usize) -> Result<Tree, usize> {
    let context = QualName::new(None, ns!(html), local_name!("div"));
    let sink = Sink::new(max_depth);
    let mut parser = parse_fragment(sink, Default::default(), context, Vec::new(), false);
    let mut rest = html;
    while !rest.is_empty() {
        let mut at = rest.len().min(CHUNK);
        while !rest.is_char_boundary(at) {
            at += 1;
        }
        let (head, tail) = rest.split_at(at);
        parser.process(StrTendril::from_slice(head));
        let deepest = parser.tokenizer.sink.sink.deepest.get();
        if deepest > max_depth {
            return Err(deepest);
        }
        rest = tail;
    }
    let tree = parser.finish();
    match tree.depth() {
        depth if depth > max_depth => Err(depth),
        _ => Ok(tree),
    }
}
