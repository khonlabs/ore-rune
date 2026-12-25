//! A message as a server lists it before its body is read, from what the server says of it: its
//! header block, its MIME tree without bytes ([`Outline`], as IMAP's BODYSTRUCTURE gives it) and
//! the start of the part its preview is read from. It lists the same as
//! [`ParsedMessage::listed`](crate::message::ParsedMessage::listed) once the message is read
//! whole: the same people, subject and files, under the same part ids.

use jiff::Timestamp;
use ore_core::{Category, DraftId, Flags, Header, RemoteRef};

use crate::charset;
use crate::headers::Headers;
use crate::layout::{Layout, Outline};
use crate::message::{HeaderSummary, stored_attachment};
use crate::text;
use crate::transfer::TransferEncoding;

/// The message with header block `header` and MIME tree `outline`, listed under `reference` as
/// having come at `received`, `preview` being the start of what it says. Where the server files
/// it, its flags and any conversation id of the server's own are the server's to say: none here.
pub fn listed(header: &[u8], outline: &Outline, preview: String, reference: RemoteRef, received: Timestamp) -> Header {
    let summary = HeaderSummary::new(&Headers::parse(header));
    header_of(summary, preview, attachments(outline), reference, received)
}

/// The files and pictures a message with MIME tree `outline` is listed with.
pub fn attachments(outline: &Outline) -> Vec<ore_core::Attachment> {
    Layout::new(outline).attachments().iter().map(stored_attachment).collect()
}

/// A preview read from `start`, the first bytes of a message's text part as sent: encoded as
/// `encoding` says, in `charset`, HTML when `html` says so. What the cut left half (a character, an
/// escape, a tag) is left out.
pub fn preview(start: &[u8], encoding: TransferEncoding, charset: Option<&str>, html: bool) -> String {
    let start = match encoding {
        TransferEncoding::QuotedPrintable => without_cut_escape(start),
        TransferEncoding::Identity | TransferEncoding::Base64 => start,
    };
    let decoded = charset::decode_start(&encoding.decode(start), charset);
    let plain = if html { text::plain_text(without_cut_markup(&decoded)) } else { decoded };
    text::snippet(&plain, text::PREVIEW_LEN)
}

/// The header a list shows, from what the message's header block says and what its body gives;
/// its category Ore's guess from how it was sent, for a server that sorts mail to put right.
pub(crate) fn header_of(
    summary: HeaderSummary,
    preview: String,
    attachments: Vec<ore_core::Attachment>,
    reference: RemoteRef,
    received: Timestamp,
) -> Header {
    // It is shown as from the first of those who wrote it, and answered to all of them (RFC 5322 §3.6.2).
    let reply_to = match (&summary.reply_to[..], &summary.from[..]) {
        ([], [_, _, ..]) => summary.from.clone(),
        _ => summary.reply_to,
    };
    let from = summary.from.into_iter().next().unwrap_or_default();
    let category = Category::guess(&from, &summary.subject, summary.traits);
    Header {
        reference,
        mailboxes: Vec::new(),
        from,
        to: summary.to,
        cc: summary.cc,
        bcc: summary.bcc,
        reply_to,
        subject: summary.subject,
        preview,
        received,
        flags: Flags::empty(),
        message_id: summary.message_id,
        original_message_id: summary.original_message_id,
        in_reply_to: summary.in_reply_to,
        references: summary.references,
        thread_hint: None,
        size: None,
        list_id: summary.list_id,
        attachments: attachments.into(),
        draft_id: summary.draft_id.map(DraftId::new),
        version: None,
        revised: false,
        category,
    }
}

/// Quoted-printable cut short of a whole escape: `=` or `=X` at the very end is dropped.
fn without_cut_escape(bytes: &[u8]) -> &[u8] {
    match bytes {
        [rest @ .., b'='] | [rest @ .., b'=', _] => rest,
        _ => bytes,
    }
}

/// HTML cut short, without what the cut left open: half a tag, or a `<head>`, `<style>` or
/// `<script>` whose content a page never shows. From where the first of those opens, it is
/// dropped, so none of it reads as text.
fn without_cut_markup(html: &str) -> &str {
    let html = match html.rfind('<') {
        Some(open) if !html[open..].contains('>') => &html[..open],
        _ => html,
    };
    let lowercase = html.to_ascii_lowercase();
    let open = HIDDEN.iter().filter_map(|name| unclosed(&lowercase, name)).min();
    open.map_or(html, |open| &html[..open])
}

/// The elements whose content a page never shows.
const HIDDEN: [&str; 3] = ["head", "style", "script"];

/// Where in `html` (lowercase) the last `<name …>` opens, when no `</name` follows it.
fn unclosed(html: &str, name: &str) -> Option<usize> {
    let open = html.rmatch_indices(&format!("<{name}")).map(|(index, _)| index).find(|&index| {
        let after = html.as_bytes().get(index + 1 + name.len());
        after.is_none_or(|byte| byte.is_ascii_whitespace() || matches!(byte, b'>' | b'/'))
    })?;
    (!html[open..].contains(&format!("</{name}"))).then_some(open)
}

#[cfg(test)]
mod tests;
