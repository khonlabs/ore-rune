//! The conversation a page goes on from, found where the program that wrote the page set it: in Gmail's `gmail_quote`, as Ore and many others write it too; in the `blockquote
//! type="cite"` Apple Mail and Thunderbird quote in, under the line that introduces it; or under the
//! header Outlook writes over it.
//!
//! It is found by how each marks it, never by its words, which are in any language. And only one that
//! ends the page is: what its writer wrote between or under what they quote, a signature aside, stays
//! in its place among it, as their own text.
//!
//! A draft's is taken out of it, to go on with ([`find`]); a message's is trimmed where it is, for
//! whoever reads the message to open ([`trim`]).

use std::collections::HashSet;

use ore_core::Enclosed;

use super::enclosed::enclosed_part;
use super::safe::TRIMMED;
use super::tree::{DOCUMENT, Tag, Tree};
use crate::text::plain_text;

/// The conversation a draft goes on from.
pub(super) struct History {
    pub kind: Enclosed,
    /// What introduces it, a line apiece.
    pub head: String,
    /// The node that holds the message enclosed.
    pub original: usize,
    /// The node that holds all of it: without that, what the page says is the person's.
    pub whole: usize,
}

/// Finds the conversation a draft goes on from in `tree`, its page, and takes out what introduces it.
/// `None`, taking nothing, when the page sets none apart.
pub(super) fn find(tree: &mut Tree) -> Option<History> {
    gmail(tree).or_else(|| cited(tree)).or_else(|| outlook(tree))
}

/// Sets the conversation the page `tree` ends with in a [`TRIMMED`] element, with the signature under it:
/// none where the page says nothing over it, as a message passed on without a word does.
pub(super) fn trim(tree: &mut Tree) {
    let quote = ending(tree, |tag| is_gmail(tag) || is_cite(tag));
    let start = quote.or_else(|| outlook_header(tree)).filter(|&start| shown_before(tree, start).is_some());
    if let Some(start) = start {
        tree.gather_from(start, TRIMMED);
    }
}

/// In Gmail's `<div class="gmail_quote">`: what introduces it in its `gmail_attr`, then a reply's
/// quote in a `<blockquote>`, or what a forward carries as it was.
fn gmail(tree: &mut Tree) -> Option<History> {
    let quote = ending(tree, is_gmail)?;
    let introduces = tree.children(quote).find(|&node| tree.shows(node))?;
    let head = tree.tag(introduces).filter(|tag| has_class(tag, "gmail_attr")).map(|_| words(tree, introduces))?;
    let shown: Vec<usize> = tree.children(quote).filter(|&node| node != introduces && tree.shows(node)).collect();
    let (kind, original) = match shown[..] {
        // A forward's block names whom it was from, when and to whom, a line apiece.
        _ if head.contains('\n') => (Enclosed::Forward, quote),
        [quoted] if tree.tag(quoted).is_some_and(|tag| tag.name == "blockquote") => (Enclosed::Quote, quoted),
        // Something else among it: what the person answered in it.
        _ => return None,
    };
    if kind == Enclosed::Forward {
        // The blank lines between the two are Gmail's own.
        while let Some(line) = tree.next(introduces).filter(|&node| is_blank_line(tree, node)) {
            tree.remove(line);
        }
    }
    tree.remove(introduces);
    Some(History { kind, head, original, whole: quote })
}

/// In a `<blockquote type="cite">`, introduced by the line before it, as Thunderbird and Mail on a phone
/// write it, or by its own first line, as Mail on a Mac does.
fn cited(tree: &mut Tree) -> Option<History> {
    let quote = ending(tree, is_cite)?;
    let introduction = shown_before(tree, quote)
        .filter(|&node| {
            std::iter::once(node)
                .chain(tree.inside(node))
                .filter_map(|node| tree.tag(node))
                .any(|tag| is_cite(tag) || has_class(tag, "moz-cite-prefix"))
        })
        .or_else(|| {
            tree.inside(quote)
                .find(|&node| tree.tag(node).is_some_and(|tag| has_class(tag, "Apple-interchange-newline")))
                .and_then(|line| tree.previous(line))
        })?;
    let head = Some(words(tree, introduction)).filter(|head| !head.is_empty() && !head.contains('\n'))?;
    tree.remove(introduction);
    Some(History { kind: Enclosed::Quote, head, original: quote, whole: quote })
}

/// Under Outlook's header (`divRplyFwdMsg`): everything after it, as Outlook sets off neither what it
/// answers nor what it forwards but by the line over the header.
fn outlook(tree: &mut Tree) -> Option<History> {
    let header = outlook_header(tree)?;
    let head = words(tree, header);
    let original = tree.gather_after(header);
    while let Some(before) = tree.previous(header).filter(|&node| !tree.shows(node)) {
        tree.remove(before);
    }
    tree.remove(header);
    Some(History { kind: Enclosed::Forward, head, original, whole: original })
}

/// The header Outlook writes over the conversation, where what is under it ends the page.
fn outlook_header(tree: &Tree) -> Option<usize> {
    let is_header = |tag: &Tag| tag.attribute("id") == Some("divRplyFwdMsg");
    let header = tree.inside(DOCUMENT).find(|&node| tree.tag(node).is_some_and(is_header))?;
    (!shows_after(tree, tree.parent(header)?)).then_some(header)
}

/// Whether `tag` is what Gmail sets a conversation in.
fn is_gmail(tag: &Tag) -> bool {
    tag.name == "div" && has_class(tag, "gmail_quote")
}

/// Whether `tag` is what Apple Mail and Thunderbird quote in.
fn is_cite(tag: &Tag) -> bool {
    let cites = || tag.attribute("type").is_some_and(|kind| kind.eq_ignore_ascii_case("cite"));
    tag.name == "blockquote" && cites()
}

/// The first element `is` takes that ends the page: the outermost of those inside one another.
fn ending(tree: &Tree, is: impl Fn(&Tag) -> bool) -> Option<usize> {
    let mut taken = tree.inside(DOCUMENT).filter(|&node| tree.tag(node).is_some_and(&is));
    taken.find(|&node| tree.shows(node) && !shows_after(tree, node))
}

/// Whether the page shows anything after node `at` but a signature, which Gmail sets under what it
/// quotes.
fn shows_after(tree: &Tree, at: usize) -> bool {
    let is_signature =
        |tag: &Tag| ["gmail_signature", "gmail_signature_prefix", "moz-signature"].iter().any(|c| has_class(tag, c));
    let after = |at: usize| std::iter::successors(tree.next(at), |&node| tree.next(node));
    std::iter::successors(Some(at), |&node| tree.parent(node))
        .flat_map(after)
        .any(|node| tree.shows_outside(node, is_signature))
}

/// What the page shows right before node `at`, where nothing else shows in the element it is in: the
/// nearest node beside it, or beside the elements around it.
fn shown_before(tree: &Tree, at: usize) -> Option<usize> {
    std::iter::successors(Some(at), |&node| tree.parent(node)).find_map(|node| {
        std::iter::successors(tree.previous(node), |&node| tree.previous(node)).find(|&node| tree.shows(node))
    })
}

/// Whether node `at` is a line break, or the space around one.
fn is_blank_line(tree: &Tree, at: usize) -> bool {
    tree.tag(at).is_none_or(|tag| tag.name == "br") && !tree.shows(at)
}

fn has_class(tag: &Tag, class: &str) -> bool {
    tag.attribute("class").is_some_and(|classes| classes.split_whitespace().any(|name| name == class))
}

/// What node `at` says, as plain text, its lines without spaces around them.
fn words(tree: &Tree, at: usize) -> String {
    let page = enclosed_part(tree, at, "", &HashSet::new(), |_| None).page;
    let text = plain_text(&page);
    text.trim().lines().map(str::trim).collect::<Vec<_>>().join("\n")
}
