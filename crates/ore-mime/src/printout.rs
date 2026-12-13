//! A conversation on paper, as Gmail's Print All sets it out: a page of HTML the person's browser
//! opens and prints. At its top who it is for, then the subject and how many messages, then each
//! message, oldest first, under who sent it, when, and to whom, saying what it says as it was
//! written: its HTML, else its text, else its preview while its body isn't here.
//!
//! The page is mail from anyone, opened where Ore doesn't guard it, so it guards itself
//! ([`POLICY`]): no script runs but the one that asks to print, which carries the page's own
//! nonce; nothing loads from the web but pictures, and those only where the person loads them for
//! every message printed; no form goes anywhere and no `<base>` moves the links. A message's own
//! pictures go inside the page as `data:` addresses. Linear in the mail however it is crafted.

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use ore_core::{Body, InlineImage};

use crate::enclosing::{enclosable, is_plain_id, lines};
use crate::linkify::escape_into;

/// A conversation to print.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Printout {
    /// Its subject.
    pub subject: String,
    /// Whose mail it is, as the top of the page says: the account's name and address.
    pub account: String,
    /// Its messages, oldest first.
    pub messages: Vec<Printed>,
}

/// One message of a printout, as its head says it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Printed {
    /// Who sent it: their name and address.
    pub from: String,
    /// When, as the person reads dates.
    pub date: String,
    /// Whom it went to, and who had a copy: names and addresses, apart by commas.
    pub to: String,
    pub cc: String,
    /// What it says in short, for when its body isn't here.
    pub preview: String,
    /// Whether the person loads its pictures from the web.
    pub remote_images: bool,
}

/// What the page lets load and run, `{nonce}` and `{images}` filled in.
const POLICY: &str = "default-src 'none'; img-src data: {images}; style-src 'unsafe-inline'; \
                      script-src 'nonce-{nonce}'; base-uri 'none'; form-action 'none'";

/// How the page looks: Gmail's printout, in the system's type.
const STYLE: &str = "body{margin:24px;color:#202124;font:13px/1.45 -apple-system,BlinkMacSystemFont,\"Segoe UI\",\
Roboto,Helvetica,Arial,sans-serif}.ore-top{display:flex;justify-content:space-between;align-items:baseline;\
border-bottom:2px solid #202124;padding-bottom:6px}.ore-top b{font-size:16px}.ore-subject{font-size:18px;\
font-weight:bold;margin:20px 0 2px}.ore-count{color:#5f6368;margin-bottom:12px}.ore-message{border-top:1px solid \
#dadce0;padding:12px 0 16px}.ore-head{display:flex;justify-content:space-between;gap:16px}.ore-from{font-weight:bold}\
.ore-date{color:#5f6368;white-space:nowrap}.ore-to{color:#5f6368}.ore-body{margin-top:12px;overflow-wrap:anywhere}\
.ore-body img{max-width:100%;height:auto}.ore-preview{color:#5f6368;font-style:italic}";

/// The page that prints `printout`, each message's body as `bodies` gives it, in the same order
/// (`None` where it isn't here); `nonce`, letters and digits, lets its one script run.
pub fn page(printout: &Printout, bodies: &[Option<Body>], nonce: &str) -> String {
    let remote = !printout.messages.is_empty() && printout.messages.iter().all(|message| message.remote_images);
    let policy = POLICY.replace("{nonce}", nonce).replace("{images}", if remote { "https: http:" } else { "" });
    let mut html = String::with_capacity(4096 + bodies.iter().flatten().map(size).sum::<usize>());
    html.push_str(
        "<!DOCTYPE html><html><head><meta charset=\"utf-8\"><meta http-equiv=\"Content-Security-Policy\" content=\"",
    );
    html.push_str(&policy);
    html.push_str("\"><meta name=\"referrer\" content=\"no-referrer\"><title>");
    escape_into(&printout.subject, &mut html);
    html.push_str("</title><style>");
    html.push_str(STYLE);
    html.push_str("</style><script nonce=\"");
    html.push_str(nonce);
    html.push_str("\">addEventListener(\"load\",function(){print()})</script></head><body><div class=\"ore-top\"><b>Ore</b><span>");
    escape_into(&printout.account, &mut html);
    html.push_str("</span></div><div class=\"ore-subject\">");
    escape_into(&printout.subject, &mut html);
    html.push_str("</div><div class=\"ore-count\">");
    let count = printout.messages.len();
    html.push_str(&if count == 1 { "1 message".to_owned() } else { format!("{count} messages") });
    html.push_str("</div>");
    for (index, message) in printout.messages.iter().enumerate() {
        head(message, &mut html);
        html.push_str("<div class=\"ore-body\">");
        match bodies.get(index).and_then(Option::as_ref) {
            Some(body) => said(body, &mut html),
            None => {
                html.push_str("<div class=\"ore-preview\">");
                escape_into(&message.preview, &mut html);
                html.push_str("</div>");
            }
        }
        html.push_str("</div></div>");
    }
    html.push_str("</body></html>");
    html
}

/// About how much of the page `body` takes.
fn size(body: &Body) -> usize {
    let words = body.html.as_ref().or(body.text.as_ref()).map_or(0, String::len);
    words + body.images.iter().map(|image| image.data.len() * 4 / 3 + 64).sum::<usize>()
}

/// A message's head: who sent it and when, then whom it went to, opening its block.
fn head(message: &Printed, html: &mut String) {
    html.push_str("<div class=\"ore-message\"><div class=\"ore-head\"><span class=\"ore-from\">");
    escape_into(&message.from, html);
    html.push_str("</span><span class=\"ore-date\">");
    escape_into(&message.date, html);
    html.push_str("</span></div>");
    for (label, people) in [("To", &message.to), ("Cc", &message.cc)] {
        if people.trim().is_empty() {
            continue;
        }
        html.push_str("<div class=\"ore-to\">");
        html.push_str(label);
        html.push_str(": ");
        escape_into(people, html);
        html.push_str("</div>");
    }
}

/// What `body` says: its HTML without scripts or `<meta>` tags, its pictures inside it, else its
/// text as lines.
fn said(body: &Body, html: &mut String) {
    match (&body.html, &body.text) {
        (Some(document), _) => html.push_str(&with_pictures(&without_meta(&enclosable(document)), &body.images)),
        (None, Some(text)) => html.push_str(&lines(text)),
        (None, None) => html.push_str(&lines(&body.plain)),
    }
}

/// `html` without its `<meta>` tags, which could send the page elsewhere (`refresh`).
fn without_meta(html: &str) -> String {
    let lower = html.to_ascii_lowercase();
    let mut out = String::with_capacity(html.len());
    let mut copied = 0;
    let mut at = 0;
    while let Some(found) = lower[at..].find("<meta") {
        let start = at + found;
        let after = lower.as_bytes().get(start + 5);
        at = start + 5;
        if !after.is_none_or(|b| b.is_ascii_whitespace() || matches!(b, b'>' | b'/')) {
            continue;
        }
        let end = lower[start..].find('>').map_or(html.len(), |gt| start + gt + 1);
        out.push_str(&html[copied..start]);
        copied = end;
        at = end;
    }
    out.push_str(&html[copied..]);
    out
}

/// `html`, whose `cid:` addresses are bare and lowercase ([`enclosable`]), with each of `images`
/// it shows as a `data:` address in its place.
fn with_pictures(html: &str, images: &[InlineImage]) -> String {
    if images.is_empty() {
        return html.to_owned();
    }
    let bytes = html.as_bytes();
    let mut out = String::with_capacity(html.len());
    let mut copied = 0;
    let mut index = 0;
    while let Some(offset) = memchr::memchr(b':', &bytes[index..]) {
        let colon = index + offset;
        index = colon + 1;
        if colon < 3 || !bytes[colon - 3..colon].eq_ignore_ascii_case(b"cid") {
            continue;
        }
        let length = bytes[index..]
            .iter()
            .position(|b| !b.is_ascii_graphic() || matches!(b, b'"' | b'\'' | b'<' | b'>' | b'(' | b')'))
            .unwrap_or(bytes.len() - index);
        let id = &html[index..index + length];
        let image = images.iter().find(|image| is_plain_id(id) && image.content_id == id);
        if let Some(image) = image.filter(|image| is_picture(&image.mime_type)) {
            out.push_str(&html[copied..colon - 3]);
            out.push_str("data:");
            out.push_str(&image.mime_type.to_ascii_lowercase());
            out.push_str(";base64,");
            STANDARD.encode_string(&image.data, &mut out);
            copied = index + length;
        }
        index += length;
    }
    out.push_str(&html[copied..]);
    out
}

/// Whether `mime_type` is a picture a page shows, and no more: a `data:` address of another
/// type (`text/html`, `image/svg+xml`) could run what it holds.
fn is_picture(mime_type: &str) -> bool {
    ["image/png", "image/jpeg", "image/gif", "image/webp", "image/bmp"]
        .iter()
        .any(|kind| kind.eq_ignore_ascii_case(mime_type))
}

#[cfg(test)]
mod tests;
