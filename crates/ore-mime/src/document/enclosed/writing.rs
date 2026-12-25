//! A page's elements written out again from what is known to do nothing but show ([`written`]). One
//! that would run, embed another page, take input or load on its own is left out with everything in
//! it (a script, a frame, a form's fields, a drawing, the page's head); one known to lay out text,
//! tables and pictures is kept with the attributes that style it; any other is left out but for what
//! it holds. What is left out is what Gmail leaves out of mail, and what Ore's own drawing of it
//! leaves out.

use super::super::tree::{Content, Enter, Reader, Tag, Tree};
use super::styles::{declarations, sheet};
use super::{Message, is_placed};

/// What node `at` of the page `tree` holds, written out to go inside `message`: each of the page's style
/// sheets that says something there, and the elements inside the node.
pub(super) fn written(tree: &Tree, at: usize, message: &mut Message) -> (Vec<String>, String) {
    let sheets = tree.sheets().map(|(media, text)| sheet(media, &text, message)).filter(|sheet| !sheet.is_empty());
    let sheets = sheets.collect();
    let mut writer = Writer { message, page: String::new(), closes: Vec::new(), after_pre: false };
    tree.read_in(at, &mut writer);
    (sheets, writer.page)
}

/// How an element is written.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Element {
    /// By this name, with the attributes that style it.
    Kept(&'static str),
    /// Left out but for what it holds.
    Opened,
    /// Left out with everything in it.
    LeftOut,
}

impl Element {
    /// How element `name`, in lowercase, is written.
    fn of(name: &str) -> Self {
        if LEFT_OUT.contains(&name) {
            return Self::LeftOut;
        }
        KEPT.iter().find(|kept| **kept == name).map_or(Self::Opened, |kept| Self::Kept(kept))
    }
}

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
const BACKDROPS: &[&str] = &["table", "td", "th"];

/// Writes out a page, element by element, as safe as it reads it.
struct Writer<'w, 'm> {
    message: &'w mut Message<'m>,
    page: String,
    /// The end tag each element read into is written with, from the outermost: none for one left
    /// out but for what it holds, or with no end.
    closes: Vec<Option<&'static str>>,
    /// The last thing written is a `<pre>`'s start tag: a line break that starts its text is
    /// written twice, as a browser drops the first.
    after_pre: bool,
}

impl Reader<'_> for Writer<'_, '_> {
    fn start(&mut self, tag: &Tag, _content: Content) -> Enter {
        let element = if is_placed(tag, self.message.files) { Element::LeftOut } else { Element::of(&tag.name) };
        let kept = match element {
            Element::Kept(name) => name,
            Element::Opened => {
                self.closes.push(None);
                return Enter::Into;
            }
            Element::LeftOut => return Enter::Past,
        };
        let source = match kept {
            "img" => match tag.attribute("src").and_then(|src| self.message.address(src)) {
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
            if let Some(value) = attribute(kept, key, value, self.message) {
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

/// What attribute `key` of kept element `name` is written as in `message`, from `value`, but for a
/// picture's `src`: `None` for one left out.
fn attribute(name: &str, key: &str, value: &str, message: &mut Message) -> Option<String> {
    match key {
        "style" => Some(declarations(value, message)).filter(|style| !style.is_empty()),
        "href" if matches!(name, "a" | "area") => super::link(value),
        "background" if BACKDROPS.contains(&name) => message.address(value),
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
