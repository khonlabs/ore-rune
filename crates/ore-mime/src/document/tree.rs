//! HTML built into a tree of elements as a browser builds it, by the parsing algorithm of the HTML
//! standard (html5ever, Servo's): an element a page leaves open ends where a browser ends it, a row
//! or table body it leaves out is made, what it writes in a table outside its cells goes before the
//! table, misnested emphasis is mended, and a link inside a table cell is its own link, not the end
//! of the one around the table. Mail is laid out with the structure every browser and mail program
//! gives it, not one guessed tag by tag.
//!
//! The tree is read once, in document order ([`Tree::read`]): the start of each element, with what
//! it holds ([`Content`]), its text and its end, its reader deciding which elements it reads inside.
//!
//! Each tag costs the parser a look through the elements it holds open, so a page that keeps more
//! open than any mail does is read only as far as [`MAX_OPEN`] of them: the work stays in step with
//! the page's length however it is crafted, as a browser bounds how deep a page nests.

use std::borrow::Cow;
use std::cell::{Cell, Ref, RefCell};
use std::collections::HashMap;

use html5ever::driver::Parser;
use html5ever::interface::{ElementFlags, NodeOrText, QuirksMode, Tracer, TreeSink};
use html5ever::tendril::{StrTendril, TendrilSink};
use html5ever::tree_builder::TreeBuilderOpts;
use html5ever::{Attribute, ParseOpts, QualName, local_name, ns};
use ore_core::document::Direction;

/// The most elements the parser may hold open, with the emphasis it carries across them, before it
/// stops reading, and so the bound of the work one tag costs it: Blink's bound on how deep a page
/// nests, ten times as deep as designed mail goes (about fifty), room for a thread quoting a
/// hundred replies inside one another.
const MAX_OPEN: usize = 512;

/// The most attributes an element keeps: many times what any mail writes on one. Each is looked for
/// among those before it, as of a repeated name the first wins.
const MAX_ATTRIBUTES: usize = 256;

/// How much of a page the parser reads between looks at what it holds open: it opens at most a
/// third as many elements meanwhile, an element taking three bytes or more.
const READ_AT_ONCE: usize = 1024;

/// What only an element's place in the tree says of it: its position among its parent's element
/// children, for CSS `:first-child`, `:nth-child(…)`, `:last-of-type`, `:empty` and the like, and
/// which way the words in it run.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct TagMeta {
    pub empty: bool,
    pub child_index: u32,
    pub child_count: u32,
    pub type_index: u32,
    pub type_count: u32,
    /// The way the first of its letters that has one runs, for `dir="auto"`.
    pub direction: Option<Direction>,
}

/// An element's start tag, as the parser made it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Tag {
    /// In lowercase.
    pub name: String,
    /// Names in lowercase, values with their character references decoded; the first of a
    /// repeated name wins.
    pub attributes: Vec<(String, String)>,
    pub meta: TagMeta,
}

impl Tag {
    pub fn attribute(&self, name: &str) -> Option<&str> {
        self.attributes.iter().find(|(key, _)| key == name).map(|(_, value)| value.as_str())
    }

    /// Adds those of `attributes` whose names it has none of.
    fn add_missing(&mut self, attributes: Vec<Attribute>) {
        for Attribute { name, value } in attributes {
            if self.attributes.len() >= MAX_ATTRIBUTES {
                return;
            }
            if self.attribute(&name.local).is_none() {
                self.attributes.push((name.local.to_string(), value.to_string()));
            }
        }
    }
}

/// The elements of the HTML standard's text-level semantics, and those it made obsolete: they
/// mark words and the breaks between them, and hold nothing else.
const WORDS: &[&str] = &[
    "a", "abbr", "b", "bdi", "bdo", "big", "br", "cite", "code", "data", "del", "dfn", "em", "font", "i", "ins", "kbd",
    "mark", "nobr", "q", "s", "samp", "small", "span", "strike", "strong", "sub", "sup", "time", "tt", "u", "var",
    "wbr",
];

/// What an element holds.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum Content {
    /// Words alone: text, and elements of [`WORDS`] that hold words alone. It reads as a line of
    /// text.
    Words,
    /// Blocks, tables, pictures or anything else besides.
    #[default]
    More,
}

/// What reads a [`Tree`], told of its elements and text in document order.
pub(crate) trait Reader<'t> {
    /// An element starts, holding `content`: whether its reader goes [`Into`](Enter::Into) it, to
    /// read what it holds and be told where it ends, or [`Past`](Enter::Past) it and everything in it.
    fn start(&mut self, tag: &'t Tag, content: Content) -> Enter;
    /// The innermost element read into ends.
    fn end(&mut self);
    fn text(&mut self, text: &str);
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Enter {
    Into,
    Past,
}

/// A page's elements and text, as the parser built them.
#[derive(Debug)]
pub(crate) struct Tree {
    nodes: Vec<Node>,
    /// Whether all of the page was read: not one that keeps more open than [`MAX_OPEN`].
    pub(crate) is_whole: bool,
}

impl Tree {
    /// How many elements and texts it holds.
    pub fn len(&self) -> usize {
        self.nodes.len()
    }

    /// `html` built as a browser builds a page written to today's standards, whatever doctype it
    /// starts with, as mail is shown within one. Scripts don't run here, but a page's `<noscript>` is
    /// read as a browser that runs them reads it: as text the page never shows.
    pub fn parse(html: &str) -> Self {
        let opts = ParseOpts {
            tree_builder: TreeBuilderOpts { scripting_enabled: true, drop_doctype: true, ..TreeBuilderOpts::default() },
            ..ParseOpts::default()
        };
        let mut parser = html5ever::parse_document(Builder::default(), opts);
        parser.process(StrTendril::from("<!DOCTYPE html>"));
        let mut rest = html;
        while !rest.is_empty() && held_open(&parser) <= MAX_OPEN {
            let mut cut = READ_AT_ONCE.min(rest.len());
            while !rest.is_char_boundary(cut) {
                cut += 1;
            }
            // A piece ends before a tag, so a page read only so far ends with no half of one.
            if cut < rest.len()
                && let Some(tag) = rest[..cut].rfind('<').filter(|at| *at > 0)
            {
                cut = tag;
            }
            let (piece, after) = rest.split_at(cut);
            parser.process(StrTendril::from(piece));
            rest = after;
        }
        Self { is_whole: rest.is_empty(), ..parser.finish() }
    }

    /// Tells `reader` of every element and text in the document in order, each element's start
    /// before what it holds and its end after, but for what is inside an element it goes past.
    /// Iterative, so a page nested however deep can't exhaust the stack.
    pub fn read<'t>(&'t self, reader: &mut impl Reader<'t>) {
        let mut inside: Vec<usize> = Vec::new();
        let mut next = self.nodes[DOCUMENT].first;
        loop {
            let Some(at) = next else {
                let Some(element) = inside.pop() else { break };
                reader.end();
                next = self.nodes[element].next;
                continue;
            };
            let node = &self.nodes[at];
            match &node.data {
                Data::Element(tag) => match (reader.start(tag, node.content), node.first) {
                    (Enter::Into, Some(first)) => {
                        inside.push(at);
                        next = Some(first);
                        continue;
                    }
                    (Enter::Into, None) => reader.end(),
                    (Enter::Past, _) => {}
                },
                Data::Text(text) => reader.text(text),
                Data::Other => {}
            }
            next = node.next;
        }
    }

    /// Every element named `name` in document order, wherever it is, each with the text it holds.
    pub fn elements<'t>(&'t self, name: &'t str) -> impl Iterator<Item = (&'t Tag, String)> + 't {
        std::iter::successors(Some(DOCUMENT), |at| self.following(*at)).filter_map(move |at| {
            match &self.nodes[at].data {
                Data::Element(tag) if tag.name == name => Some((tag, self.text_in(at))),
                _ => None,
            }
        })
    }

    /// The text of each of the page's style sheets (`<style>`) in document order, wherever it is, and
    /// the media query its element says it applies where: none for one that applies everywhere.
    pub fn sheets(&self) -> impl Iterator<Item = (Option<&str>, String)> {
        self.elements("style").map(|(tag, text)| {
            let media = tag.attribute("media").map(str::trim);
            (media.filter(|media| !media.is_empty()), text)
        })
    }

    /// The node after `at` in document order: its first child, else the next sibling of it or of
    /// the nearest element around it that has one.
    fn following(&self, at: usize) -> Option<usize> {
        if let Some(first) = self.nodes[at].first {
            return Some(first);
        }
        let mut at = at;
        loop {
            if let Some(next) = self.nodes[at].next {
                return Some(next);
            }
            at = self.nodes[at].parent?;
        }
    }

    /// Settles what each element holds and where it stands among its siblings, in linear time.
    /// Read backwards, document order comes to an element only after everything inside it.
    fn sort_content(&mut self) {
        let order: Vec<usize> = std::iter::successors(Some(DOCUMENT), |at| self.following(*at)).collect();
        let mut by_type: HashMap<String, u32> = HashMap::new();
        let mut element_children: Vec<(usize, u32, u32)> = Vec::new();
        for &at in &order {
            by_type.clear();
            element_children.clear();
            let mut total_elements = 0u32;
            let mut has_content = false;
            for child in self.children(at) {
                match &self.nodes[child].data {
                    Data::Element(tag) => {
                        has_content = true;
                        total_elements += 1;
                        let same = by_type.entry(tag.name.clone()).or_insert(0);
                        *same += 1;
                        element_children.push((child, total_elements, *same));
                    }
                    Data::Text(text) => has_content |= !text.is_empty(),
                    Data::Other => {}
                }
            }
            if let Data::Element(tag) = &mut self.nodes[at].data {
                tag.meta.empty = !has_content;
            }
            for &(child, child_index, type_index) in &element_children {
                if let Data::Element(tag) = &mut self.nodes[child].data {
                    let type_count = by_type.get(&tag.name).copied().unwrap_or(1);
                    tag.meta.child_index = child_index;
                    tag.meta.child_count = total_elements;
                    tag.meta.type_index = type_index;
                    tag.meta.type_count = type_count;
                }
            }
        }
        for at in order.into_iter().rev() {
            let direction = self.children(at).find_map(|child| match &self.nodes[child].data {
                Data::Element(tag) if tag.attribute("dir").is_none() => tag.meta.direction,
                Data::Element(_) | Data::Other => None,
                Data::Text(text) => first_direction(text),
            });
            let Data::Element(tag) = &mut self.nodes[at].data else { continue };
            tag.meta.direction = direction;
            let is_text_level = WORDS.contains(&tag.name.as_str());
            let words = is_text_level
                && self.children(at).all(|child| match self.nodes[child].data {
                    Data::Element(_) => self.nodes[child].content == Content::Words,
                    Data::Text(_) | Data::Other => true,
                });
            self.nodes[at].content = if words { Content::Words } else { Content::More };
        }
    }

    /// The nodes right inside node `at`, in order.
    fn children(&self, at: usize) -> impl Iterator<Item = usize> + '_ {
        std::iter::successors(self.nodes[at].first, |child| self.nodes[*child].next)
    }

    /// The text right inside node `at`: a style sheet's, say.
    fn text_in(&self, at: usize) -> String {
        self.children(at)
            .filter_map(|child| match &self.nodes[child].data {
                Data::Text(written) => Some(written.as_str()),
                _ => None,
            })
            .collect()
    }
}

/// The way the first letter of `text` that has one runs.
fn first_direction(text: &str) -> Option<Direction> {
    text.chars().find(|c| c.is_alphabetic()).map(direction_of)
}

/// The way letter `c` runs: Hebrew, Arabic and the scripts beside them run from the right.
fn direction_of(c: char) -> Direction {
    match c {
        '\u{590}'..='\u{8FF}' | '\u{FB1D}'..='\u{FDFF}' | '\u{FE70}'..='\u{FEFF}' => Direction::RightToLeft,
        '\u{10800}'..='\u{10FFF}' | '\u{1E800}'..='\u{1EFFF}' => Direction::RightToLeft,
        _ => Direction::LeftToRight,
    }
}

/// How many elements `parser` holds: those open, and those whose emphasis it carries on.
fn held_open(parser: &Parser<Builder>) -> usize {
    struct Count(Cell<usize>);
    impl Tracer for Count {
        type Handle = usize;
        fn trace_handle(&self, _: &usize) {
            self.0.set(self.0.get() + 1);
        }
    }
    let count = Count(Cell::new(0));
    parser.tokenizer.sink.trace_handles(&count);
    count.0.get()
}

/// Where the document node is: the first made.
const DOCUMENT: usize = 0;

#[derive(Debug)]
struct Node {
    data: Data,
    /// The element's name as the parser knows it; empty for any other node.
    name: QualName,
    parent: Option<usize>,
    first: Option<usize>,
    last: Option<usize>,
    previous: Option<usize>,
    next: Option<usize>,
    /// A `<template>`'s contents, which are not among its children: a page never shows them.
    contents: Option<usize>,
    /// What an element holds, settled once the tree is built.
    content: Content,
}

#[derive(Debug)]
enum Data {
    Element(Tag),
    Text(String),
    /// The document, a template's contents, a comment or a processing instruction.
    Other,
}

impl Node {
    fn new(data: Data, name: QualName) -> Self {
        Self {
            data,
            name,
            parent: None,
            first: None,
            last: None,
            previous: None,
            next: None,
            contents: None,
            content: Content::default(),
        }
    }
}

/// The parser's side of the tree: it adds and moves nodes through shared references.
#[derive(Debug)]
struct Builder {
    nodes: RefCell<Vec<Node>>,
}

impl Default for Builder {
    fn default() -> Self {
        Self { nodes: RefCell::new(vec![Node::new(Data::Other, unnamed())]) }
    }
}

fn unnamed() -> QualName {
    QualName::new(None, ns!(), local_name!(""))
}

impl Builder {
    fn add(&self, data: Data, name: QualName) -> usize {
        let mut nodes = self.nodes.borrow_mut();
        nodes.push(Node::new(data, name));
        nodes.len() - 1
    }

    /// `child`, a node, or text: text next to text joins it, as one text node.
    fn place(&self, child: NodeOrText<usize>, parent: usize, before: Option<usize>) {
        let child = match child {
            NodeOrText::AppendNode(node) => node,
            NodeOrText::AppendText(text) => {
                let beside = match before {
                    Some(sibling) => self.nodes.borrow()[sibling].previous,
                    None => self.nodes.borrow()[parent].last,
                };
                if let Some(beside) = beside
                    && let Data::Text(written) = &mut self.nodes.borrow_mut()[beside].data
                {
                    written.push_str(&text);
                    return;
                }
                self.add(Data::Text(text.to_string()), unnamed())
            }
        };
        self.detach(child);
        let mut nodes = self.nodes.borrow_mut();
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
    fn detach(&self, node: usize) {
        let mut nodes = self.nodes.borrow_mut();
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
}

impl TreeSink for Builder {
    type Handle = usize;
    type Output = Tree;
    type ElemName<'a> = Ref<'a, QualName>;

    fn finish(self) -> Tree {
        let mut tree = Tree { nodes: self.nodes.into_inner(), is_whole: true };
        tree.sort_content();
        tree
    }

    /// A page with mistakes is read as a browser reads it, without saying so.
    fn parse_error(&self, _: Cow<'static, str>) {}

    fn get_document(&self) -> usize {
        DOCUMENT
    }

    fn elem_name<'a>(&'a self, target: &'a usize) -> Ref<'a, QualName> {
        Ref::map(self.nodes.borrow(), |nodes| &nodes[*target].name)
    }

    fn create_element(&self, name: QualName, attrs: Vec<Attribute>, flags: ElementFlags) -> usize {
        let mut tag = Tag { name: name.local.to_string(), ..Tag::default() };
        tag.add_missing(attrs);
        let element = self.add(Data::Element(tag), name);
        if flags.template {
            let contents = self.add(Data::Other, unnamed());
            self.nodes.borrow_mut()[element].contents = Some(contents);
        }
        element
    }

    fn create_comment(&self, _: StrTendril) -> usize {
        self.add(Data::Other, unnamed())
    }

    fn create_pi(&self, _: StrTendril, _: StrTendril) -> usize {
        self.add(Data::Other, unnamed())
    }

    fn append(&self, parent: &usize, child: NodeOrText<usize>) {
        self.place(child, *parent, None);
    }

    fn append_based_on_parent_node(&self, element: &usize, prev_element: &usize, child: NodeOrText<usize>) {
        if self.nodes.borrow()[*element].parent.is_some() {
            self.append_before_sibling(element, child);
        } else {
            self.append(prev_element, child);
        }
    }

    fn append_doctype_to_document(&self, _: StrTendril, _: StrTendril, _: StrTendril) {}

    fn get_template_contents(&self, target: &usize) -> usize {
        // The parser asks only of a template, which was made with its contents.
        self.nodes.borrow()[*target].contents.unwrap_or(*target)
    }

    fn same_node(&self, x: &usize, y: &usize) -> bool {
        x == y
    }

    fn set_quirks_mode(&self, _: QuirksMode) {}

    fn append_before_sibling(&self, sibling: &usize, new_node: NodeOrText<usize>) {
        let Some(parent) = self.nodes.borrow()[*sibling].parent else { return };
        self.place(new_node, parent, Some(*sibling));
    }

    fn add_attrs_if_missing(&self, target: &usize, attrs: Vec<Attribute>) {
        if let Data::Element(tag) = &mut self.nodes.borrow_mut()[*target].data {
            tag.add_missing(attrs);
        }
    }

    fn remove_from_parent(&self, target: &usize) {
        self.detach(*target);
    }

    fn reparent_children(&self, node: &usize, new_parent: &usize) {
        loop {
            let first = self.nodes.borrow()[*node].first;
            let Some(child) = first else { break };
            self.place(NodeOrText::AppendNode(child), *new_parent, None);
        }
    }
}

#[cfg(test)]
mod tests;
