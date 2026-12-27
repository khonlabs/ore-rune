//! A draft written elsewhere, read back into what the composer writes a message from
//! ([`taken_up`]): the person's words with their formatting and pictures ([`typed`]), and apart from
//! them the conversation it goes on from, as it was written ([`history`]).
//!
//! What Ore files of a draft reads back as it was, so a draft goes from one device to another whole.

mod typed;

use std::collections::HashSet;

use ore_core::{Body, Enclosure, InlineImage, TakenUp};

use super::enclosed::{enclosed_part, is_placed};
use super::history::{self, History};
use super::html;
use super::tree::{DOCUMENT, Tree};
use crate::enclosing::{self, picture_address, sent, shown};
use crate::{content_id, text};
use typed::typed;

/// What `body`, a draft's, says, as the composer goes on with it, without the pictures Ore placed in it
/// for `files`, the normalized Content-IDs of its files. Its HTML says it, the plain text beside that
/// being the same with less; the text does for a draft with no HTML, or with a page too deep to be read
/// whole.
pub fn taken_up(body: &Body, files: &HashSet<String>) -> TakenUp {
    let plain = |is_reduced| TakenUp {
        text: lines(&text::quotable_text(body.text.as_deref(), body.html.as_deref())),
        is_reduced,
        ..TakenUp::default()
    };
    let Some(page) = body.html.as_deref().filter(|html| !html.trim().is_empty()) else { return plain(false) };
    let mut tree = Tree::parse(page);
    if !tree.is_whole {
        return plain(true);
    }
    let placed: Vec<usize> =
        tree.inside(DOCUMENT).filter(|&node| tree.tag(node).is_some_and(|tag| is_placed(tag, files))).collect();
    for node in placed {
        tree.remove(node);
    }
    let enclosure = history::find(&mut tree).map(|history| {
        let whole = history.whole;
        let enclosure = enclosure(&tree, page, history, body);
        tree.remove(whole);
        enclosure
    });
    let images: Vec<InlineImage> = body.images.iter().map(sent).collect();
    let typed = typed(&html::of_tree(&tree), |id| images.iter().any(|image| image.content_id == id));
    if typed.text.is_empty() && enclosure.is_none() && !plain(false).text.is_empty() {
        return plain(true);
    }
    TakenUp {
        pictures: images.into_iter().filter(|image| typed.pictures.contains(&image.content_id)).collect(),
        text: typed.text,
        formatting: typed.formatting,
        enclosure,
        is_reduced: typed.is_reduced,
    }
}

/// What `history` found in `tree`, the page `page` of the draft with `body`, as a draft encloses it.
fn enclosure(tree: &Tree, page: &str, history: History, body: &Body) -> Enclosure {
    let History { kind, head, original, whole: _ } = history;
    let files = HashSet::new();
    let html = enclosing::joined(enclosed_part(tree, original, &enclosing::scope(page), &files, picture_address));
    let said = html.as_deref().map(|html| lines(&text::quoted_text(html))).unwrap_or_default();
    let images = html.as_deref().map(|html| shown(html, &body.images)).unwrap_or_default();
    Enclosure { kind, head, said, html, images }
}

/// `text` with its lines broken by LF alone, and none but spaces at its end.
fn lines(text: &str) -> String {
    text.replace("\r\n", "\n").replace('\r', "\n").trim_end().to_owned()
}

/// The Content-ID `id`, normalized, as Ore sends its picture.
fn plain_id(id: &str) -> String {
    content_id::plain(id).into_owned()
}

#[cfg(test)]
mod tests;
