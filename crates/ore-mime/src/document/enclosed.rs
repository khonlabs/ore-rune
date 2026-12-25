//! A message's page as it goes inside another message ([`enclosed`]): one that answers it, passes it
//! on or prints it.
//!
//! The page comes from whoever sent the message, so it is rewritten rather than trusted: built into
//! the tree a browser builds of it ([`Tree`]) and written out again from what is known to do nothing
//! but show ([`writing`]), its styles as safe as its elements ([`styles`]). And it is kept to itself:
//! elements of its own stand for its `<html>` and `<body>` where its styles or theirs ask for them,
//! its style sheets reach only into those, and nothing it leaves open or closes twice changes what is
//! around it.
//!
//! What it shows from the web, and where its links lead, is left as its sender wrote it: Ore passes
//! the message on, and whoever shows it next decides what it loads.

mod scoping;
mod styles;
mod writing;

use std::collections::HashSet;

use super::css;
use super::tree::{DOCUMENT, Tag, Tree};
use crate::content_id;
use crate::layout::PLACED;
use styles::declarations;
use writing::{push_attribute, written};

/// A page as it goes inside another message.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Enclosed {
    /// Its style sheets, each safe to set in a `<style>` element, reaching only into `page`.
    pub sheets: Vec<String>,
    pub page: String,
}

/// The page `html` as it goes inside another message, in an element of class `scope` when it has
/// styles to keep to itself: without those of `files`, Content-IDs of the message's files, that
/// Ore placed in the page ([`PLACED`]), as they are no part of what its sender wrote. `picture`
/// gives the address of any other picture of a Content-ID: `None` for one left out. The
/// Content-IDs are normalized. `None` for a page too deep to be read whole ([`Tree::is_whole`]).
pub(crate) fn enclosed(
    html: &str,
    scope: &str,
    files: &HashSet<String>,
    picture: impl FnMut(&str) -> Option<String>,
) -> Option<Enclosed> {
    let tree = Tree::parse(html);
    tree.is_whole.then(|| enclosed_part(&tree, DOCUMENT, scope, files, picture))
}

/// What node `at` of a page, `tree`, holds, as [`enclosed`] has a whole one go: under the page's
/// styles, set as its `<html>` and `<body>` set it.
pub(super) fn enclosed_part(
    tree: &Tree,
    at: usize,
    scope: &str,
    files: &HashSet<String>,
    mut picture: impl FnMut(&str) -> Option<String>,
) -> Enclosed {
    let mut message = Message { scope, files, picture: &mut picture };
    let (sheets, page) = written(tree, at, &mut message);
    let styled = !sheets.is_empty();
    let mut standing_for = |name: &str| {
        let tag = tree.elements(name).next().map(|(tag, _)| tag);
        tag.map(|tag| attributes(tag, &mut message)).unwrap_or_default()
    };
    let body = standing_for("body");
    let mut root = standing_for("html");
    if styled {
        root.retain(|(key, _)| key != "class");
        root.insert(0, ("class".to_owned(), scope.to_owned()));
    }
    let page = if styled || !body.is_empty() { inside(&body, &page) } else { page };
    let page = if root.is_empty() { page } else { inside(&root, &page) };
    Enclosed { sheets, page }
}

/// `page` in a `<div>` with `attributes`.
fn inside(attributes: &[(String, String)], page: &str) -> String {
    let mut out = String::with_capacity(page.len() + 128);
    out.push_str("<div");
    for (key, value) in attributes {
        push_attribute(&mut out, key, value);
    }
    out.push('>');
    out.push_str(page);
    out.push_str("</div>");
    out
}

/// What `tag`, a page's `<html>` or `<body>`, says of the page, as a `<div>` says it: its colours
/// and backdrop, which HTML had attributes for, as styles under its own.
fn attributes(tag: &Tag, message: &mut Message) -> Vec<(String, String)> {
    let mut styles = Vec::new();
    let mut kept = Vec::new();
    for (key, value) in &tag.attributes {
        let color = |property: &str| {
            css::legacy_color(value).map(|color| format!("{property}: rgb({}, {}, {})", color.r, color.g, color.b))
        };
        match key.as_str() {
            "bgcolor" => styles.extend(color("background-color")),
            "text" => styles.extend(color("color")),
            "background" => {
                let backdrop = format!("background-image: url(\"{}\")", value.trim());
                styles.push(declarations(&backdrop, message));
            }
            "class" | "id" | "lang" | "dir" => kept.push((key.clone(), value.clone())),
            _ => {}
        }
    }
    styles.extend(tag.attribute("style").map(|style| declarations(style, message)));
    styles.retain(|style| !style.is_empty());
    if !styles.is_empty() {
        kept.push(("style".to_owned(), styles.join("; ")));
    }
    kept
}

/// The message a page goes inside.
struct Message<'m> {
    /// The class of the element that stands for the page's `<html>`; the `<div>` in it stands for its
    /// `<body>`.
    scope: &'m str,
    /// Content-IDs of its files: a picture Ore placed in the page for one is left out.
    files: &'m HashSet<String>,
    /// The address of any other picture of a Content-ID: `None` for one left out.
    picture: &'m mut dyn FnMut(&str) -> Option<String>,
}

impl Message<'_> {
    /// The address the picture at `written`, as the page wrote it, is written with: `None` for one
    /// left out.
    fn address(&mut self, written: &str) -> Option<String> {
        let written = written.trim();
        if is_scheme(written, "cid") {
            return (self.picture)(&content_id::named_by(written)?);
        }
        (!written.is_empty() && !runs(written)).then(|| written.to_owned())
    }
}

/// Whether `tag` is a picture Ore placed in a page for one of `files`, the Content-IDs of its message's
/// files, normalized.
pub(super) fn is_placed(tag: &Tag, files: &HashSet<String>) -> bool {
    let shown = || tag.attribute("src").and_then(content_id::named_by);
    tag.name == "img"
        && tag.attributes.len() == 2
        && tag.attribute("style") == Some(PLACED)
        && shown().is_some_and(|id| files.contains(&id))
}

/// What a link to `written`, as the page wrote it, is written as: `None` for one left out.
fn link(written: &str) -> Option<String> {
    (!runs(written) && !is_scheme(written, "data")).then(|| written.trim().to_owned())
}

/// Whether address `written` runs what it holds.
fn runs(written: &str) -> bool {
    ["javascript", "vbscript", "livescript", "mocha"].iter().any(|scheme| is_scheme(written, scheme))
}

/// Whether address `written` is of `scheme`, as a browser reads it: past any space and control
/// characters in it.
fn is_scheme(written: &str, scheme: &str) -> bool {
    let mut said = written.chars().filter(|c| !c.is_whitespace() && !c.is_control());
    scheme.chars().all(|c| said.next().is_some_and(|s| s.eq_ignore_ascii_case(&c))) && said.next() == Some(':')
}

#[cfg(test)]
mod tests;
