//! Going from node to node of a [`Tree`], and taking a part of a page out of it.

use super::{DOCUMENT, Data, Node, Tag, Tree, unnamed};

/// Elements whose text a page never shows.
const UNSHOWN: &[&str] = &["style", "script", "title", "noscript", "template", "textarea"];

impl Tree {
    /// The element node `at` is, if it is one.
    pub fn tag(&self, at: usize) -> Option<&Tag> {
        match &self.nodes[at].data {
            Data::Element(tag) => Some(tag),
            Data::Text(_) | Data::Other => None,
        }
    }

    pub fn parent(&self, at: usize) -> Option<usize> {
        self.nodes[at].parent
    }

    /// The node beside `at`, after it.
    pub fn next(&self, at: usize) -> Option<usize> {
        self.nodes[at].next
    }

    /// The node beside `at`, before it.
    pub fn previous(&self, at: usize) -> Option<usize> {
        self.nodes[at].previous
    }

    /// The nodes right inside node `at`, in order.
    pub fn children(&self, at: usize) -> impl Iterator<Item = usize> + '_ {
        std::iter::successors(self.nodes[at].first, |child| self.nodes[*child].next)
    }

    /// Every node inside node `at`, in document order.
    pub fn inside(&self, at: usize) -> impl Iterator<Item = usize> + '_ {
        std::iter::successors(self.nodes[at].first, move |inner| self.following(*inner, at))
    }

    /// The node after `at` in document order, of those inside `within`: its first child, else the next
    /// sibling of it or of the nearest element around it that has one.
    fn following(&self, at: usize, within: usize) -> Option<usize> {
        if let Some(first) = self.nodes[at].first {
            return Some(first);
        }
        let mut at = at;
        while at != within {
            if let Some(next) = self.nodes[at].next {
                return Some(next);
            }
            at = self.nodes[at].parent?;
        }
        None
    }

    /// Whether node `at` shows anything: a picture, or words.
    pub fn shows(&self, at: usize) -> bool {
        self.shows_outside(at, |_| false)
    }

    /// Whether node `at` shows anything outside the elements `but` takes.
    pub fn shows_outside(&self, at: usize, but: impl Fn(&Tag) -> bool) -> bool {
        let shown = |node: usize| match &self.nodes[node].data {
            Data::Element(tag) => tag.name == "img",
            Data::Text(text) => {
                let around = self.parent(node).and_then(|parent| self.tag(parent));
                !is_blank(text) && around.is_none_or(|tag| !UNSHOWN.contains(&tag.name.as_str()))
            }
            Data::Other => false,
        };
        let is_in = |node: usize| {
            let mut around = std::iter::successors(Some(node), |&node| self.parent(node).filter(|_| node != at));
            around.any(|node| self.tag(node).is_some_and(&but))
        };
        std::iter::once(at).chain(self.inside(at)).any(|node| shown(node) && !is_in(node))
    }

    /// Takes node `at`, with everything in it, out of the page.
    pub fn remove(&mut self, at: usize) {
        detach(&mut self.nodes, at);
    }

    /// Sets every node beside `at` after it in an element of their own there, and gives that.
    pub fn gather_after(&mut self, at: usize) -> usize {
        self.gather(self.parent(at).unwrap_or(DOCUMENT), Some(at), "div")
    }

    /// Sets node `at` and every node beside it after it in an element `name` of their own there.
    pub fn gather_from(&mut self, at: usize, name: &str) {
        self.gather(self.parent(at).unwrap_or(DOCUMENT), self.previous(at), name);
    }

    /// Sets the children of `parent` after `last`, or all of them, in an element `name` of their own at
    /// its end, and gives that.
    fn gather(&mut self, parent: usize, last: Option<usize>, name: &str) -> usize {
        let holder = self.nodes.len();
        let tag = Tag { name: name.to_owned(), ..Tag::default() };
        self.nodes.push(Node::new(Data::Element(tag), unnamed()));
        while let Some(next) = last.map_or(self.nodes[parent].first, |last| self.nodes[last].next) {
            detach(&mut self.nodes, next);
            attach(&mut self.nodes, next, holder, None);
        }
        attach(&mut self.nodes, holder, parent, None);
        holder
    }
}

/// Whether `text` shows nothing: spaces, and characters no wider than nothing.
fn is_blank(text: &str) -> bool {
    text.chars().all(|c| c.is_whitespace() || matches!(c, '\u{200B}'..='\u{200D}' | '\u{2060}' | '\u{FEFF}'))
}

/// Puts `child`, which stands nowhere, inside `parent`: before its child `before`, or at the end.
pub(super) fn attach(nodes: &mut [Node], child: usize, parent: usize, before: Option<usize>) {
    let previous = match before {
        Some(sibling) => nodes[sibling].previous,
        None => nodes[parent].last,
    };
    nodes[child].parent = Some(parent);
    nodes[child].previous = previous;
    nodes[child].next = before;
    match previous {
        Some(previous) => nodes[previous].next = Some(child),
        None => nodes[parent].first = Some(child),
    }
    match before {
        Some(sibling) => nodes[sibling].previous = Some(child),
        None => nodes[parent].last = Some(child),
    }
}

/// Takes `node` out of its parent's children, if it has a parent.
pub(super) fn detach(nodes: &mut [Node], node: usize) {
    let Some(parent) = nodes[node].parent.take() else { return };
    let (previous, next) = (nodes[node].previous.take(), nodes[node].next.take());
    match previous {
        Some(previous) => nodes[previous].next = next,
        None => nodes[parent].first = next,
    }
    match next {
        Some(next) => nodes[next].previous = previous,
        None => nodes[parent].last = previous,
    }
}
