//! A message's page as it goes inside another message ([`enclosed`]): written out from the tree a
//! browser builds of it, as safe as Ore shows it ([`original`](super::original)), and kept to
//! itself. Its elements stand for its `<html>` and `<body>` where its styles or theirs ask for
//! them, its style sheets reach only into those, and nothing it leaves open or closes twice
//! changes what is around it.
//!
//! What it shows from the web, and where its links lead, is left as its sender wrote it: Ore passes
//! the message on, and whoever shows it next decides what it loads.

use std::collections::HashSet;

use super::css;
use super::original::{Element, For, Target, attribute, push_attribute, written};
use super::tree::{Tag, Tree};
use crate::content_id;
use crate::layout::PLACED;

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
    if !tree.is_whole {
        return None;
    }
    let mut message = Message { scope, files, picture };
    let (sheets, page) = written(&tree, &mut message);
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
    Some(Enclosed { sheets, page })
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
fn attributes<T: Target>(tag: &Tag, target: &mut T) -> Vec<(String, String)> {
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
                styles.extend(Some(declarations_of(&backdrop, target)).filter(|style| !style.is_empty()));
            }
            "class" | "id" | "lang" | "dir" => kept.push((key.clone(), value.clone())),
            _ => {}
        }
    }
    let own = tag.attribute("style").and_then(|style| attribute("div", "style", style, target));
    styles.extend(own);
    if !styles.is_empty() {
        kept.push(("style".to_owned(), styles.join("; ")));
    }
    kept
}

fn declarations_of<T: Target>(style: &str, target: &mut T) -> String {
    attribute("div", "style", style, target).unwrap_or_default()
}

/// Another message, where an element of class `scope` stands for the page, the pictures Ore placed
/// in it for `files` are left out, and any other of a Content-ID is at the address `picture` gives.
struct Message<'a, F> {
    scope: &'a str,
    files: &'a HashSet<String>,
    picture: F,
}

impl<F: FnMut(&str) -> Option<String>> Target for Message<'_, F> {
    fn styled_for(&self) -> For<'_> {
        For::Message { scope: self.scope }
    }

    fn element(&self, tag: &Tag) -> Element {
        match tag.name.as_str() {
            "img" if self.is_file(tag) => Element::LeftOut,
            // What each holds shows where it can't play or load.
            "object" | "video" | "audio" => Element::Opened,
            "map" => Element::Kept("map"),
            "area" => Element::Kept("area"),
            name => Element::of(name),
        }
    }

    /// Links within the page, and those on a picture's parts.
    fn keeps(&self, name: &str, key: &str) -> bool {
        matches!(
            (name, key),
            ("a" | "map", "name") | ("img", "usemap") | ("area", "shape" | "coords") | ("a" | "area", "target")
        )
    }

    fn link(&self, written: &str) -> Option<String> {
        (!runs(written) && !is_scheme(written, "data")).then(|| written.trim().to_owned())
    }

    fn addresses(&mut self, written: &[&str]) -> Option<Vec<String>> {
        written.iter().map(|written| self.at(written.trim())).collect()
    }
}

impl<F: FnMut(&str) -> Option<String>> Message<'_, F> {
    /// Whether picture `tag` is one Ore placed in the page for a file of the message.
    fn is_file(&self, tag: &Tag) -> bool {
        let shown = || tag.attribute("src").and_then(content_id::named_by);
        tag.attributes.len() == 2
            && tag.attribute("style") == Some(PLACED)
            && shown().is_some_and(|id| self.files.contains(&id))
    }

    /// The address of the picture at `written`.
    fn at(&mut self, written: &str) -> Option<String> {
        if is_scheme(written, "cid") {
            return (self.picture)(&content_id::named_by(written)?);
        }
        (!written.is_empty() && !runs(written)).then(|| written.to_owned())
    }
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
