//! A conversation on paper, as Gmail's Print All sets it out: a page of HTML the person's browser
//! opens and prints. At its top who it is for, then the subject and how many messages, then each
//! message, oldest first, under who sent it, when, and to whom, saying what it says as it was
//! written: its HTML, else its text, or its preview and why there is no more where its body
//! couldn't be had; then the files it carries, by name, for a record of what was sent.
//!
//! The page is mail from anyone, opened where Ore doesn't guard it, so it guards itself
//! ([`POLICY`]): no script runs but the one that asks to print, which carries the page's own
//! nonce; nothing loads from the web but pictures, and those only where the person loads them for
//! every message printed; no form goes anywhere and no `<base>` moves the links. A message's own
//! pictures go inside the page as `data:` addresses. Linear in the mail however it is crafted.

use std::collections::HashSet;

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use ore_core::Body;

use crate::document::enclosed;
use crate::enclosing::lines;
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
    /// Why its body isn't here, a sentence, when it couldn't be had.
    pub missing: Option<String>,
    /// The files it carries, each as the page lists it: "Plan.pdf, 81 KB".
    pub files: Vec<String>,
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
.ore-body img{max-width:100%;height:auto}.ore-preview{color:#5f6368;font-style:italic}\
.ore-missing{margin-bottom:6px}.ore-files{margin-top:12px;padding-top:8px;border-top:1px solid #dadce0;\
overflow-wrap:anywhere}.ore-files b{display:block}";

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
            Some(body) => said(body, index, &mut html),
            None => {
                if let Some(why) = &message.missing {
                    line("ore-missing", why, &mut html);
                }
                line("ore-preview", &message.preview, &mut html);
            }
        }
        html.push_str("</div>");
        files(&message.files, &mut html);
        html.push_str("</div>");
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

/// `text` as a line of its own, of class `class`.
fn line(class: &str, text: &str, html: &mut String) {
    html.push_str("<div class=\"");
    html.push_str(class);
    html.push_str("\">");
    escape_into(text, html);
    html.push_str("</div>");
}

/// The files a message carries, under what it says, a line each; nothing where it carries none.
fn files(files: &[String], html: &mut String) {
    if files.is_empty() {
        return;
    }
    html.push_str("<div class=\"ore-files\"><b>");
    html.push_str(&if files.len() == 1 { "1 file".to_owned() } else { format!("{} files", files.len()) });
    html.push_str("</b>");
    for file in files {
        line("ore-file", file, html);
    }
    html.push_str("</div>");
}

/// What `body`, the `place`th message's, says: its HTML with its styles kept to it and its pictures
/// inside it, else its text as lines.
fn said(body: &Body, place: usize, html: &mut String) {
    let picture = |id: &str| {
        let image = body.images.iter().find(|image| image.content_id == id)?;
        is_picture(&image.mime_type)
            .then(|| format!("data:{};base64,{}", image.mime_type.to_ascii_lowercase(), STANDARD.encode(&image.data)))
    };
    let page =
        body.html.as_deref().and_then(|page| enclosed(page, &format!("ore-page-{place}"), &HashSet::new(), picture));
    match page {
        Some(page) => {
            for sheet in &page.sheets {
                html.push_str("<style>");
                html.push_str(sheet);
                html.push_str("</style>");
            }
            html.push_str(&page.page);
        }
        None => html.push_str(&lines(body.text.as_deref().unwrap_or(&body.plain))),
    }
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
