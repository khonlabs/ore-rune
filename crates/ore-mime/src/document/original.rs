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

mod styles;

use std::collections::{HashMap, HashSet};

use ore_core::document::{ColorScheme, Href, ImageSource, SourceId};

use super::MAX_IMAGES;
use super::html::image_source;
use super::tree::{Content, Enter, Reader, Tag, Tree};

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
    let mut pictures = Pictures::new(sources.to_vec(), address);
    let mut sheets = String::new();
    for (_, text) in tree.elements("style") {
        sheets.push_str(&styles::sheet(&text, scheme, &mut pictures));
    }
    let mut writer = Writer { pictures, body: String::new(), closes: Vec::new(), after_pre: false };
    tree.read(&mut writer);
    if writer.body.is_empty() {
        writer.body.push_str("<body></body>");
    }
    Original { styles: sheets, body: writer.body, sources: writer.pictures.sources }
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
const VOID: &[&str] = &["br", "col", "hr", "img", "wbr"];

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

/// Where a page's pictures come from: each source once, by its place, at the address the caller
/// gives the place.
struct Pictures<F> {
    sources: Vec<ImageSource>,
    ids: HashMap<ImageSource, SourceId>,
    address: F,
}

impl<F: Fn(SourceId) -> String> Pictures<F> {
    fn new(sources: Vec<ImageSource>, address: F) -> Self {
        let ids = sources.iter().cloned().zip((0..).map(SourceId)).collect();
        Self { sources, ids, address }
    }

    /// The address of the picture at `written`, as the page wrote it: `None` for one the reader
    /// doesn't load, or past the most one page does.
    fn address(&mut self, written: &str) -> Option<String> {
        self.addresses(&[written])?.pop()
    }

    /// The addresses of the pictures at `written`, as the page wrote them, all or none: none when
    /// one is a picture the reader doesn't load, or they would take the page past the most it
    /// loads. Only those given addresses are named.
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

/// Writes out the page's body, element by element, as safe as it reads it.
struct Writer<F> {
    pictures: Pictures<F>,
    body: String,
    /// The end tag each element read into is written with, from the outermost: none for one left
    /// out but for what it holds, or with no end.
    closes: Vec<Option<&'static str>>,
    /// The last thing written is a `<pre>`'s start tag: a line break that starts its text is
    /// written twice, as a browser drops the first.
    after_pre: bool,
}

impl<F: Fn(SourceId) -> String> Reader for Writer<F> {
    fn start(&mut self, tag: &Tag, _content: Content) -> Enter {
        let name = tag.name.as_str();
        if LEFT_OUT.contains(&name) {
            return Enter::Past;
        }
        let kept = match name {
            "body" => Some("body"),
            name => KEPT.iter().copied().find(|kept| *kept == name),
        };
        let Some(kept) = kept else {
            self.closes.push(None);
            return Enter::Into;
        };
        let source = match kept {
            "img" => match tag.attribute("src").and_then(|src| self.pictures.address(src)) {
                Some(address) => Some(address),
                // A picture the reader can't load shows nothing.
                None => return Enter::Past,
            },
            _ => None,
        };
        self.body.push('<');
        self.body.push_str(kept);
        if let Some(source) = source {
            push_attribute(&mut self.body, "src", &source);
        }
        self.attributes(kept, tag);
        self.body.push('>');
        self.after_pre = kept == "pre";
        self.closes.push((!VOID.contains(&kept)).then_some(kept));
        Enter::Into
    }

    fn end(&mut self) {
        if let Some(Some(name)) = self.closes.pop() {
            self.body.push_str("</");
            self.body.push_str(name);
            self.body.push('>');
        }
        self.after_pre = false;
    }

    fn text(&mut self, text: &str) {
        if std::mem::take(&mut self.after_pre) && text.starts_with('\n') {
            self.body.push('\n');
        }
        push_escaped(&mut self.body, text, false);
    }
}

impl<F: Fn(SourceId) -> String> Writer<F> {
    /// The attributes of kept element `name`, from `tag`, that are safe to write.
    fn attributes(&mut self, name: &str, tag: &Tag) {
        for (key, value) in &tag.attributes {
            let key = key.as_str();
            let kept = match key {
                "style" => Some(styles::declarations(value, &mut self.pictures)).filter(|style| !style.is_empty()),
                "href" if name == "a" => Href::parse(value).map(|href| href.as_str().to_owned()),
                "background" if BACKDROPS.contains(&name) => self.pictures.address(value),
                "src" => None,
                key if ATTRIBUTES.contains(&key) || is_aria(key) => Some(value.clone()),
                _ => None,
            };
            if let Some(kept) = kept {
                push_attribute(&mut self.body, key, &kept);
            }
        }
    }
}

/// Whether `key` is an ARIA attribute, which says what an element is to a screen reader.
fn is_aria(key: &str) -> bool {
    key.strip_prefix("aria-")
        .is_some_and(|rest| !rest.is_empty() && rest.bytes().all(|b| b.is_ascii_lowercase() || b == b'-'))
}

/// Writes ` key="value"`, the value escaped for a quoted attribute.
fn push_attribute(out: &mut String, key: &str, value: &str) {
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
