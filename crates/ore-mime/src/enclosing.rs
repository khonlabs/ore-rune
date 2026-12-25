//! An answer's HTML, as Gmail writes one: the person's text, then the message it encloses as it was
//! written, under the block that introduces it ([`ore_core::Enclosure`]). A forward sets the
//! original out below its forwarded block; a reply quotes it beside a line, under its attribution.

use std::collections::HashSet;

use ore_core::{Enclosed, Enclosure, InlineImage};

use crate::linkify::{escape_into, line_to_html};
use crate::{content_id, document};

/// How a reply's quote is set apart, as Gmail sets it: a grey line down its left.
pub(crate) const QUOTE_STYLE: &str = "margin:0px 0px 0px 0.8ex;border-left:1px solid rgb(204,204,204);padding-left:1ex";

/// The HTML of a message saying `own`, the person's text as HTML ([`lines`] of what they typed, or
/// what they formatted), above `enclosure`. An original of plain text alone goes as its [`lines`];
/// one with styles has them in the message's `<head>`, the one place Gmail reads them.
pub fn html(own: &str, enclosure: &Enclosure) -> String {
    let said;
    let (styles, original) = match &enclosure.html {
        Some(html) => parted(html),
        None => {
            said = lines(&enclosure.said);
            ("", said.as_str())
        }
    };
    let mut html = String::with_capacity(own.len() + enclosure.head.len() * 2 + styles.len() + original.len() + 512);
    if !styles.is_empty() {
        html.push_str("<html><head>");
        html.push_str(styles);
        html.push_str("</head><body>");
    }
    html.push_str("<div dir=\"auto\">");
    html.push_str(own);
    html.push_str("</div><br><div class=\"gmail_quote\"><div dir=\"ltr\" class=\"gmail_attr\">");
    for (index, line) in enclosure.head.lines().enumerate() {
        if index > 0 {
            html.push_str("<br>");
        }
        escape_into(line, &mut html);
    }
    html.push_str("<br></div>");
    match enclosure.kind {
        Enclosed::Forward => {
            html.push_str("<br><br>");
            html.push_str(original);
        }
        Enclosed::Quote => {
            html.push_str("<blockquote class=\"gmail_quote\" style=\"");
            html.push_str(QUOTE_STYLE);
            html.push_str("\">");
            html.push_str(original);
            html.push_str("</blockquote>");
        }
    }
    html.push_str("</div>");
    if !styles.is_empty() {
        html.push_str("</body></html>");
    }
    html
}

/// `text`'s lines as HTML, a `<br>` between each two, each escaped with its spaces kept and its web
/// addresses links; blank lines at its end left out.
pub fn lines(text: &str) -> String {
    let mut html = String::with_capacity(text.len() * 2);
    for (index, line) in text.trim_end().split('\n').enumerate() {
        if index > 0 {
            html.push_str("<br>");
        }
        html.push_str(&line_to_html(line));
    }
    html
}

/// `document`, a message's HTML, as it goes inside another message: its style sheets, each in a
/// `<style>` of its own as its sender set them (Gmail drops one past some 8 KB whole, so as one they
/// would all go), then its page, kept to itself ([`document::enclosed`]), its pictures named as Ore
/// sends them ([`content_id::plain`]). Without the pictures Ore placed in it for `files`, the
/// normalized Content-IDs of the message's files, which go as files or not at all. `None` when only
/// the plain text goes: for a page too deep to be read whole, and one that holds nothing.
pub fn enclosable(document: &str, files: &HashSet<String>) -> Option<String> {
    joined(document::enclosed(document, &scope(document), files, picture_address)?)
}

/// Where the HTML Ore sends shows the picture of Content-ID `id`, normalized.
pub(crate) fn picture_address(id: &str) -> Option<String> {
    Some(format!("cid:{}", content_id::plain(id)))
}

/// `enclosed` as one: its style sheets, then its page. `None` for one that holds nothing.
pub(crate) fn joined(enclosed: document::Enclosed) -> Option<String> {
    if enclosed.page.trim().is_empty() {
        return None;
    }
    let mut html: String = enclosed.sheets.iter().map(|sheet| format!("<style>\n{sheet}</style>")).collect();
    html.push_str(&enclosed.page);
    Some(html)
}

/// Those of `images`, a message's, that `html`, made of its own ([`enclosable`]), shows, each named as
/// Ore sends it.
pub fn shown(html: &str, images: &[InlineImage]) -> Vec<InlineImage> {
    let shown = content_id::referenced(html);
    let named = images.iter().map(sent);
    named.filter(|image| shown.contains(&image.content_id)).collect()
}

/// `image`, a message's, named as Ore sends it ([`content_id::plain`]).
pub(crate) fn sent(image: &InlineImage) -> InlineImage {
    InlineImage { content_id: content_id::plain(&image.content_id).into_owned(), ..image.clone() }
}

/// The class of the element a page is set in, but for its number.
const SCOPE: &str = "ore-enclosed-";

/// The class of the element `document` is set in: one no message enclosed in it has, however many
/// are inside one another, so that the styles of each stay its own.
pub(crate) fn scope(document: &str) -> String {
    let numbers = document.match_indices(SCOPE).filter_map(|(at, _)| {
        let after = &document[at + SCOPE.len()..];
        let end = after.find(|c: char| !c.is_ascii_digit()).unwrap_or(after.len());
        after[..end].parse::<u32>().ok()
    });
    format!("{SCOPE}{}", numbers.max().map_or(1, |deepest| deepest.saturating_add(1)))
}

/// The `<style>` elements `html` starts with, as [`enclosable`] sets them, and what follows them.
fn parted(html: &str) -> (&str, &str) {
    // ASCII lowercase keeps every byte where it was: offsets found in it hold in `html`.
    let lower = html.to_ascii_lowercase();
    let mut at = 0;
    while lower[at..].starts_with("<style") {
        let Some(end) = lower[at..].find("</style").and_then(|close| Some(close + lower[at + close..].find('>')? + 1))
        else {
            break;
        };
        at += end;
    }
    html.split_at(at)
}

#[cfg(test)]
mod tests;
