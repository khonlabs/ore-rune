//! A message's page as its sender laid it out, made safe to lay out in a web view ([`original`]).
//!
//! The page comes from whoever sent the message, so it is rewritten rather than trusted: built
//! into the tree a browser builds of it ([`Tree`]) and written out again from what is known to
//! do nothing but show. An element that would run, embed another page, take input, play or load
//! on its own is left out with everything in it (a script, a frame, a form's fields, a drawing, a
//! video, the page's head); one known to lay out text, tables and pictures is kept with the
//! attributes that style it; any other is left out but for what it holds. A link is kept only to a
//! web, mail or phone address ([`Href`]), and a picture only from where the reader loads pictures
//! ([`ImageSource`]): each is named by its place among the page's sources, at the address the
//! caller gives that place, so the page reaches nothing but what the caller serves it. Its styles
//! are kept as safe as its elements ([`styles`]).
//!
//! What is left out of the page is what Gmail leaves out of mail, and what Ore's own drawing of it
//! leaves out: a page laid out here reads as both.
//!
//! A page set inside a message ([`enclosed`](super::enclosed)) is written out by the same
//! [`Writer`], for a [`Target`] of its own.

mod scoping;
mod styles;

use std::collections::{HashMap, HashSet};

use ore_core::document::{ColorScheme, Href, ImageSource, SourceId};

use super::MAX_IMAGES;
use super::html::image_source;
use super::tree::{Content, Enter, Reader, Tag, Tree};

pub(super) use styles::{For, declarations, sheet};

/// A message's page made safe to lay out in a web view, to be set as one in the caller's own
/// `<html>`: [`Original::styles`] in a `<style>` in its head, then [`Original::body`].
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Original {
    /// The page's style sheets, safe to set in a `<style>` element.
    pub styles: String,
    /// The page's `<body>` element and what it holds.
    pub body: String,
    /// Where its pictures come from, each once, its sources: the place of one is the [`SourceId`]
    /// its address was given for.
    pub sources: Vec<ImageSource>,
}

/// The page `html` as its sender laid it out, made safe, read in `scheme`: the colour scheme Ore
/// reads it in ([`Document::in_window`](ore_core::Document::in_window)), its styles for which apply
/// whatever the web view's own. Its pictures are named on from `sources`, those of the page's
/// [`Document`](ore_core::Document), so a picture has the same id in both; each is at the address
/// `address` gives its id.
pub fn original(
    html: &str,
    scheme: ColorScheme,
    sources: &[ImageSource],
    address: impl Fn(SourceId) -> String,
) -> Original {
    let tree = Tree::parse(html);
    let mut view = View::new(scheme, sources.to_vec(), address);
    let (sheets, mut body) = written(&tree, &mut view);
    if body.is_empty() {
        body.push_str("<body></body>");
    }
    Original { styles: sheets.concat(), body, sources: view.sources }
}

/// The page `tree` written out for `target`: each of its style sheets that says something there, and
/// its elements.
pub(super) fn written<T: Target>(tree: &Tree, target: &mut T) -> (Vec<String>, String) {
    let sheets = tree.sheets().map(|(media, text)| sheet(media, &text, target)).filter(|sheet| !sheet.is_empty());
    let sheets = sheets.collect();
    let mut writer = Writer { target, page: String::new(), closes: Vec::new(), after_pre: false };
    tree.read(&mut writer);
    (sheets, writer.page)
}

/// What a page is written out for, which decides what of it shows there beyond what lays out text,
/// tables and pictures, and what its pictures and links lead to.
pub(super) trait Target {
    /// What the page's styles are written for.
    fn styled_for(&self) -> For<'_>;

    /// How the element `tag` starts is written.
    fn element(&self, tag: &Tag) -> Element;

    /// Whether attribute `key`, in lowercase, is kept on element `name` beside [`ATTRIBUTES`].
    fn keeps(&self, name: &str, key: &str) -> bool;

    /// What a link to `written`, as the page wrote it, is written as: `None` for one left out.
    fn link(&self, written: &str) -> Option<String>;

    /// The addresses the pictures at `written`, as the page wrote them, are written with, all or
    /// none: none when one of them is left out.
    fn addresses(&mut self, written: &[&str]) -> Option<Vec<String>>;

    /// The address the picture at `written`, as the page wrote it, is written with: `None` for one
    /// left out.
    fn address(&mut self, written: &str) -> Option<String> {
        self.addresses(&[written])?.pop()
    }
}

/// How an element is written.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Element {
    /// By this name, with the attributes that style it.
    Kept(&'static str),
    /// Left out but for what it holds.
    Opened,
    /// Left out with everything in it.
    LeftOut,
}

impl Element {
    /// How any page's element `name`, in lowercase, is written, whatever for.
    pub(super) fn of(name: &str) -> Self {
        if LEFT_OUT.contains(&name) {
            return Self::LeftOut;
        }
        KEPT.iter().find(|kept| **kept == name).map_or(Self::Opened, |kept| Self::Kept(kept))
    }
}

/// Elements left out with everything in them: what would run, embed or load another page, take
/// input, play, draw by script or speak for the page's head.
const LEFT_OUT: &[&str] = &[
    "head",
    "title",
    "style",
    "script",
    "noscript",
    "template",
    "iframe",
    "frame",
    "frameset",
    "noframes",
    "object",
    "embed",
    "applet",
    "param",
    "svg",
    "math",
    "video",
    "audio",
    "source",
    "track",
    "canvas",
    "map",
    "area",
    "input",
    "select",
    "textarea",
    "datalist",
    "keygen",
    "option",
    "optgroup",
    "output",
    "base",
    "meta",
    "link",
    "xmp",
    "noembed",
    "plaintext",
    "dialog",
    "portal",
    "slot",
];

/// Elements kept: they lay out text, tables and pictures, and do nothing else.
const KEPT: &[&str] = &[
    "a",
    "abbr",
    "address",
    "article",
    "aside",
    "b",
    "bdi",
    "bdo",
    "big",
    "blockquote",
    "br",
    "caption",
    "center",
    "cite",
    "code",
    "col",
    "colgroup",
    "dd",
    "del",
    "dfn",
    "div",
    "dl",
    "dt",
    "em",
    "figcaption",
    "figure",
    "font",
    "footer",
    "h1",
    "h2",
    "h3",
    "h4",
    "h5",
    "h6",
    "header",
    "hr",
    "i",
    "img",
    "ins",
    "kbd",
    "li",
    "main",
    "mark",
    "nav",
    "nobr",
    "ol",
    "p",
    "pre",
    "q",
    "s",
    "samp",
    "section",
    "small",
    "span",
    "strike",
    "strong",
    "sub",
    "sup",
    "table",
    "tbody",
    "td",
    "tfoot",
    "th",
    "thead",
    "time",
    "tr",
    "tt",
    "u",
    "ul",
    "var",
    "wbr",
];

/// Kept elements with no content and no end tag.
const VOID: &[&str] = &["area", "br", "col", "hr", "img", "wbr"];

/// Attributes kept on any kept element: they name it for the page's styles, say what it is, or
/// style it as HTML did before style sheets.
const ATTRIBUTES: &[&str] = &[
    "class",
    "id",
    "title",
    "lang",
    "dir",
    "role",
    "align",
    "valign",
    "width",
    "height",
    "bgcolor",
    "border",
    "cellpadding",
    "cellspacing",
    "colspan",
    "rowspan",
    "nowrap",
    "color",
    "face",
    "size",
    "alt",
    "start",
    "type",
    "reversed",
    "value",
    "span",
    "headers",
    "scope",
    "abbr",
    "hspace",
    "vspace",
    "frame",
    "rules",
    "clear",
    "datetime",
    "text",
    "link",
    "vlink",
    "alink",
    "compact",
    "summary",
];

/// The elements a picture's address may be given behind (`background`).
const BACKDROPS: &[&str] = &["body", "table", "td", "th"];

/// A web view of Ore's own, reading the page in `scheme`. Its pictures come from `sources`, each
/// once, by its place, at the address the caller gives the place.
struct View<F> {
    scheme: ColorScheme,
    sources: Vec<ImageSource>,
    ids: HashMap<ImageSource, SourceId>,
    address: F,
}

impl<F: Fn(SourceId) -> String> View<F> {
    fn new(scheme: ColorScheme, sources: Vec<ImageSource>, address: F) -> Self {
        let ids = sources.iter().cloned().zip((0..).map(SourceId)).collect();
        Self { scheme, sources, ids, address }
    }
}

impl<F: Fn(SourceId) -> String> Target for View<F> {
    fn styled_for(&self) -> For<'_> {
        For::View(self.scheme)
    }

    fn element(&self, tag: &Tag) -> Element {
        match tag.name.as_str() {
            "body" => Element::Kept("body"),
            name => Element::of(name),
        }
    }

    fn keeps(&self, _: &str, _: &str) -> bool {
        false
    }

    fn link(&self, written: &str) -> Option<String> {
        Href::parse(written).map(|href| href.as_str().to_owned())
    }

    /// None when one is a picture the reader doesn't load, or they would take the page past the
    /// most it loads. Only those given addresses are named.
    fn addresses(&mut self, written: &[&str]) -> Option<Vec<String>> {
        let sources = written.iter().map(|written| image_source(written)).collect::<Option<Vec<_>>>()?;
        let new: HashSet<&ImageSource> = sources.iter().filter(|source| !self.ids.contains_key(*source)).collect();
        if self.sources.len() + new.len() > MAX_IMAGES {
            return None;
        }
        let addresses = sources.into_iter().map(|source| {
            let next = SourceId(self.sources.len() as u32);
            let id = *self.ids.entry(source.clone()).or_insert(next);
            if id == next {
                self.sources.push(source);
            }
            (self.address)(id)
        });
        Some(addresses.collect())
    }
}

/// Writes out a page, element by element, as safe as it reads it.
struct Writer<'t, T> {
    target: &'t mut T,
    page: String,
    /// The end tag each element read into is written with, from the outermost: none for one left
    /// out but for what it holds, or with no end.
    closes: Vec<Option<&'static str>>,
    /// The last thing written is a `<pre>`'s start tag: a line break that starts its text is
    /// written twice, as a browser drops the first.
    after_pre: bool,
}

impl<T: Target> Reader for Writer<'_, T> {
    fn start(&mut self, tag: &Tag, _content: Content) -> Enter {
        let kept = match self.target.element(tag) {
            Element::Kept(name) => name,
            Element::Opened => {
                self.closes.push(None);
                return Enter::Into;
            }
            Element::LeftOut => return Enter::Past,
        };
        let source = match kept {
            "img" => match tag.attribute("src").and_then(|src| self.target.address(src)) {
                Some(address) => Some(address),
                // A picture that isn't there shows nothing.
                None => return Enter::Past,
            },
            _ => None,
        };
        self.page.push('<');
        self.page.push_str(kept);
        if let Some(source) = source {
            push_attribute(&mut self.page, "src", &source);
        }
        for (key, value) in &tag.attributes {
            if let Some(value) = attribute(kept, key, value, self.target) {
                push_attribute(&mut self.page, key, &value);
            }
        }
        self.page.push('>');
        self.after_pre = kept == "pre";
        self.closes.push((!VOID.contains(&kept)).then_some(kept));
        Enter::Into
    }

    fn end(&mut self) {
        if let Some(Some(name)) = self.closes.pop() {
            self.page.push_str("</");
            self.page.push_str(name);
            self.page.push('>');
        }
        self.after_pre = false;
    }

    fn text(&mut self, text: &str) {
        if std::mem::take(&mut self.after_pre) && text.starts_with('\n') {
            self.page.push('\n');
        }
        push_escaped(&mut self.page, text, false);
    }
}

/// What attribute `key` of kept element `name` is written as for `target`, from `value`, but for a
/// picture's `src`: `None` for one left out.
pub(super) fn attribute<T: Target>(name: &str, key: &str, value: &str, target: &mut T) -> Option<String> {
    match key {
        "style" => Some(declarations(value, target)).filter(|style| !style.is_empty()),
        "href" if matches!(name, "a" | "area") => target.link(value),
        "background" if BACKDROPS.contains(&name) => target.address(value),
        "src" => None,
        key if ATTRIBUTES.contains(&key) || is_aria(key) || target.keeps(name, key) => Some(value.to_owned()),
        _ => None,
    }
}

/// Whether `key` is an ARIA attribute, which says what an element is to a screen reader.
fn is_aria(key: &str) -> bool {
    key.strip_prefix("aria-")
        .is_some_and(|rest| !rest.is_empty() && rest.bytes().all(|b| b.is_ascii_lowercase() || b == b'-'))
}

/// Writes ` key="value"`, the value escaped for a quoted attribute.
pub(super) fn push_attribute(out: &mut String, key: &str, value: &str) {
    out.push(' ');
    out.push_str(key);
    out.push_str("=\"");
    push_escaped(out, value, true);
    out.push('"');
}

/// Writes `text` escaped for HTML: its markup characters as references, and its quotes too in an
/// `attribute`.
fn push_escaped(out: &mut String, text: &str, attribute: bool) {
    for c in text.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' if attribute => out.push_str("&quot;"),
            c => out.push(c),
        }
    }
}

#[cfg(test)]
mod tests;
