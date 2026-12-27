//! A page's elements written out again from what is known to do nothing but show ([`written`]). The
//! page comes from whoever sent the message, so it is rewritten rather than trusted: built into the
//! tree a browser builds of it ([`Tree`]), its styles as safe as its elements ([`styles`]).
//!
//! An element that would run, embed another page, take input or load on its own is left out with
//! everything in it (a script, a frame, a form's fields, a drawing, the page's head); one known to lay
//! out text, tables and pictures is kept with the attributes that style it; any other is left out but
//! for what it holds. What is left out is what Gmail leaves out of mail, and what Ore's own drawing of
//! it leaves out.
//!
//! What the page is written for ([`Target`]) decides the rest: where its links and pictures lead, and
//! what of its styles does there what it is written to. That is another message ([`enclosed`](super::enclosed)), or
//! a web view of Ore's own ([`original`](super::original)).

mod styles;

use super::tree::{Content, Enter, Reader, Tag, Tree};

pub(super) use styles::declarations;
use styles::sheet;

/// What a page is written out for.
pub(super) trait Target {
    /// How the element `tag` starts is written.
    fn element(&self, tag: &Tag) -> Element {
        Element::of(&tag.name)
    }

    /// What a link to `written`, as the page wrote it, is written as: `None` for one left out.
    fn link(&self, written: &str) -> Option<String>;

    /// The address the picture at `written`, as the page wrote it, is written with: `None` for one
    /// left out.
    fn address(&mut self, written: &str) -> Option<String>;

    /// What `selectors`, a rule's list of them, are written as: empty for a rule left out.
    fn selectors(&self, selectors: &str) -> String;

    /// Where the rules of an `@media` of `query` apply.
    fn media(&self, query: &str) -> Applies;

    /// Whether `property`, given `lower`, a value in lowercase, is left out there though it only styles.
    fn leaves_out(&self, property: &str, lower: &str) -> bool;
}

/// Where the rules of an `@media` apply.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum Applies {
    Everywhere,
    Nowhere,
    /// Where this query holds.
    Where(String),
}

/// What node `at` of the page `tree` holds, written out for `target`: each of the page's style sheets
/// that says something there, and the elements inside the node.
pub(super) fn written<T: Target>(tree: &Tree, at: usize, target: &mut T) -> (Vec<String>, String) {
    let sheets = tree.sheets().map(|(media, text)| sheet(media, &text, target)).filter(|sheet| !sheet.is_empty());
    let sheets = sheets.collect();
    let mut writer = Writer { target, page: String::new(), closes: Vec::new(), after_pre: false };
    tree.read_in(at, &mut writer);
    (sheets, writer.page)
}

/// How an element is written.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Element {
    /// By this name, with the attributes that style it.
    Kept(&'static str),
    /// Left out but for what it holds.
    Opened,
    /// What a page trims ([`TRIMMED`]), in a box whoever reads it opens.
    Trimmed,
    /// Left out with everything in it.
    LeftOut,
}

impl Element {
    /// How any page's element `name`, in lowercase, is written, whatever for.
    pub(super) fn of(name: &str) -> Self {
        if LEFT_OUT.contains(&name) {
            return Self::LeftOut;
        }
        if name == TRIMMED {
            return Self::Trimmed;
        }
        KEPT.iter().find(|kept| **kept == name).map_or(Self::Opened, |kept| Self::Kept(kept))
    }
}

/// The name of the element Ore sets what a page trims in: one no page writes, as the parser has every
/// name in lowercase.
pub(super) const TRIMMED: &str = "ORE-TRIMMED";

/// What starts the box of what a page trims, closed until its three dots are pressed: whatever shows
/// the page styles it by its class.
const TRIMMED_START: &str = r#"<details class="ore-trimmed"><summary aria-label="Trimmed content">•••</summary>"#;

/// Elements left out with everything in them: what would run, embed or load another page, take
/// input, draw by script or speak for the page's head. What an `<object>`, a `<video>` or an
/// `<audio>` holds shows where it can't play or load, so those are left out but for that.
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
    "embed",
    "applet",
    "param",
    "svg",
    "math",
    "source",
    "track",
    "canvas",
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
    "area",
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
    "map",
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
/// style it as HTML did before style sheets. Links within the page, and those on a picture's
/// parts, keep theirs too ([`names_or_maps`]).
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

/// Writes out a page, element by element, as safe as it reads it.
struct Writer<'w, T> {
    target: &'w mut T,
    page: String,
    /// The end tag each element read into is written with, from the outermost: none for one left
    /// out but for what it holds, or with no end.
    closes: Vec<Option<&'static str>>,
    /// The last thing written is a `<pre>`'s start tag: a line break that starts its text is
    /// written twice, as a browser drops the first.
    after_pre: bool,
}

impl<T: Target> Reader<'_> for Writer<'_, T> {
    fn start(&mut self, tag: &Tag, _content: Content) -> Enter {
        let kept = match self.target.element(tag) {
            Element::Kept(name) => name,
            Element::Opened => {
                self.closes.push(None);
                return Enter::Into;
            }
            Element::Trimmed => {
                self.page.push_str(TRIMMED_START);
                self.closes.push(Some("details"));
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
        push_attributes(&mut self.page, kept, tag, self.target);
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

/// Writes the attributes of `tag` that kept element `name` keeps for `target`, but for a picture's
/// `src`.
pub(super) fn push_attributes<T: Target>(out: &mut String, name: &str, tag: &Tag, target: &mut T) {
    for (key, value) in &tag.attributes {
        if let Some(value) = attribute(name, key, value, target) {
            push_attribute(out, key, &value);
        }
    }
}

/// What attribute `key` of kept element `name` is written as for `target`, from `value`, but for a
/// picture's `src`: `None` for one left out.
fn attribute<T: Target>(name: &str, key: &str, value: &str, target: &mut T) -> Option<String> {
    match key {
        "style" => Some(declarations(value, target)).filter(|style| !style.is_empty()),
        "href" if matches!(name, "a" | "area") => target.link(value),
        "background" if BACKDROPS.contains(&name) => target.address(value),
        "src" => None,
        key if ATTRIBUTES.contains(&key) || is_aria(key) || names_or_maps(name, key) => Some(value.to_owned()),
        _ => None,
    }
}

/// Whether `key` is what element `name` says of links within the page, or of those on a picture's
/// parts.
fn names_or_maps(name: &str, key: &str) -> bool {
    matches!(
        (name, key),
        ("a" | "map", "name") | ("img", "usemap") | ("area", "shape" | "coords") | ("a" | "area", "target")
    )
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

/// Whether address `written` is of `scheme`, as a browser reads it: past any space and control
/// characters in it.
pub(super) fn is_scheme(written: &str, scheme: &str) -> bool {
    let mut said = written.chars().filter(|c| !c.is_whitespace() && !c.is_control());
    scheme.chars().all(|c| said.next().is_some_and(|s| s.eq_ignore_ascii_case(&c))) && said.next() == Some(':')
}
