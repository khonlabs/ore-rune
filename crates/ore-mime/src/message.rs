//! A whole received message: the header fields every list row needs, the body it shows, and the
//! parts it lists as files; and the message as a server lists it, read from its source.

use std::collections::HashMap;
use std::sync::Arc;

use jiff::Timestamp;
use ore_core::{Address, Header, InlineImage, RemoteRef, Traits, file_risk, filename, single_line};

use crate::address;
use crate::content_id;
use crate::date;
use crate::headers::{Headers, Params};
use crate::layout::{Attachment, Body, Layout, Leaf};
use crate::listing;
use crate::packed;
use crate::part::{self, Part, is_inline_image};
use crate::text;

/// A message parsed whole, its body laid out once.
#[derive(Clone, Debug)]
pub struct ParsedMessage<'a> {
    root: Part<'a>,
    layout: Layout,
    body: Body,
}

impl<'a> ParsedMessage<'a> {
    /// `source`, a whole RFC 5322 message, parsed and laid out. Its text parts are decoded here, and
    /// what holds parts of its own in another format is opened; files are only counted.
    pub fn parse(source: &'a [u8]) -> Self {
        let mut root = part::parse(source);
        packed::unpack(&mut root);
        let layout = Layout::new(&root.outline());
        let leaves = leaves_by_id(&root);
        let texts: HashMap<String, String> = layout
            .text_parts()
            .filter_map(|leaf| Some((leaf.part_id.clone(), leaves.get(leaf.part_id.as_str())?.text()?)))
            .collect();
        let body = layout.body(&texts);
        Self { root, layout, body }
    }

    pub fn root(&self) -> &Part<'a> {
        &self.root
    }

    pub fn headers(&self) -> &Headers {
        &self.root.headers
    }

    pub fn layout(&self) -> &Layout {
        &self.layout
    }

    pub fn summary(&self) -> HeaderSummary {
        HeaderSummary::new(self.headers())
    }

    /// What the message shows: its page, its plain text and the parts kept as attachments.
    pub fn body(&self) -> &Body {
        &self.body
    }

    /// The files the message lists, in document order.
    pub fn attachments(&self) -> Vec<&Part<'a>> {
        let leaves = leaves_by_id(&self.root);
        self.body
            .attachments
            .iter()
            .filter(|attachment| !attachment.inline)
            .filter_map(|attachment| leaves.get(attachment.leaf.part_id.as_str()).copied())
            .collect()
    }

    /// The images the page can show by `cid:`, in document order, each with the Content-ID it shows
    /// them by. Other parts with a Content-ID (HTML, XML…) are left out, so no reference can open one
    /// as a page of its own.
    fn image_parts(&self) -> impl Iterator<Item = (&str, &Part<'a>)> {
        let leaves = leaves_by_id(&self.root);
        self.body.attachments.iter().filter(|attachment| is_inline_image(&attachment.leaf.mime_type)).filter_map(
            move |attachment| {
                let content_id = attachment.content_id.as_deref()?;
                Some((content_id, *leaves.get(attachment.leaf.part_id.as_str())?))
            },
        )
    }

    /// The message as a server lists it under `reference`, having come at `received`: who it is
    /// from and to, what it is about, the start of what it says and the files it lists, each as
    /// [`content`](Self::content) gives them once it is downloaded. Where the server files it, its
    /// flags and any conversation id of the server's own are the server's to say: none here.
    pub fn listed(&self, reference: RemoteRef, received: Timestamp) -> Header {
        let preview = text::snippet(&self.plain(), text::PREVIEW_LEN);
        let attachments = self.body.attachments.iter().map(stored_attachment).collect();
        listing::header_of(self.summary(), preview, attachments, reference, received)
    }

    /// How to leave the list the message came from, as its header says.
    fn unsubscribe(&self) -> Option<ore_core::Unsubscribe> {
        let headers = self.headers();
        ore_core::Unsubscribe::read(headers.get("List-Unsubscribe")?, headers.get("List-Unsubscribe-Post"))
    }

    /// What the body says in plain words, as search reads it.
    fn plain(&self) -> String {
        text::searchable_text(self.body.text.as_deref(), self.body.html.as_deref()).into_owned()
    }

    /// The message as the store keeps it: its body with the pictures its page shows, its preview
    /// and its attachments.
    pub fn content(&self) -> Content {
        let Body { html, text, attachments } = &self.body;
        let plain = self.plain();
        let shown = html.as_deref().map(content_id::referenced).unwrap_or_default();
        let images = self
            .image_parts()
            .map(|(id, part)| (content_id::normalized(id), part))
            .filter(|(id, _)| shown.contains(id))
            .map(|(content_id, part)| InlineImage {
                content_id,
                mime_type: part.mime_type().to_owned(),
                data: part.decoded().into(),
            })
            .collect();
        let files = self
            .attachments()
            .into_iter()
            .map(|part| File { part: part.part_id().to_owned(), data: part.decoded().into() });
        Content {
            preview: text::snippet(&plain, text::PREVIEW_LEN),
            body: ore_core::Body {
                text: text.clone(),
                html: html.clone(),
                plain,
                images,
                unsubscribe: self.unsubscribe(),
            },
            attachments: attachments.iter().map(stored_attachment).collect(),
            files: files.collect(),
        }
    }
}

/// A message's content as the store keeps it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Content {
    pub body: ore_core::Body,
    /// The start of the body on one line, as list rows show it.
    pub preview: String,
    pub attachments: Vec<ore_core::Attachment>,
    /// The bytes of each file the message lists, in its order: what
    /// [`MailStore::set_file`](ore_core::MailStore::set_file) takes.
    pub files: Vec<File>,
}

/// The bytes of one of a message's files.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct File {
    /// The file's part in its message, as its [`Attachment`](ore_core::Attachment) names it.
    pub part: String,
    pub data: Arc<[u8]>,
}

/// An attachment as the store keeps it, under a name safe to show and to save, and what its
/// sender called it when that differs.
pub fn stored_attachment(attachment: &Attachment) -> ore_core::Attachment {
    let leaf = &attachment.leaf;
    let name = file_name(leaf);
    ore_core::Attachment {
        part: leaf.part_id.clone(),
        sent_as: leaf.filename.as_deref().and_then(|raw| filename::sent_as(raw, &name)),
        name,
        mime_type: leaf.mime_type.clone(),
        size: u64::try_from(leaf.size).unwrap_or(u64::MAX),
        content_id: attachment.content_id.clone(),
        inline: attachment.inline,
    }
}

/// The name a part is kept under: its sender's, cleaned, or one that says what the part is where
/// nothing is left of that; with an extension, which opens it in the right app once saved.
fn file_name(leaf: &Leaf) -> String {
    let name = leaf.filename.as_deref().and_then(filename::sanitized);
    let name = name.as_deref().unwrap_or(match leaf.mime_type.as_str() {
        "text/calendar" => "invite",
        "message/rfc822" => "message",
        "message/delivery-status" => "delivery-status",
        "message/disposition-notification" => "receipt",
        "text/rfc822-headers" => "headers",
        mime_type if mime_type.starts_with("image/") => "image",
        _ => "attachment",
    });
    file_risk::with_extension(name, &leaf.mime_type)
}

/// What `headers` say of how their message was sent (RFC 2369's list fields, RFC 3834's
/// `Auto-Submitted`, and the `Precedence` bulk mailers have long set).
fn traits(headers: &Headers) -> Traits {
    // `List-Post: NO` says the list takes no posts: an announcement list, not a discussion.
    let first_word = |name: &str| {
        headers.get(name).map(|value| value.split([';', '(']).next().unwrap_or("").trim().to_ascii_lowercase())
    };
    let discussion = first_word("List-Post").is_some_and(|post| !post.is_empty() && post != "no");
    let precedence = first_word("Precedence");
    let bulk = headers.get("List-Unsubscribe").is_some()
        || headers.get("List-Id").is_some()
        || precedence.is_some_and(|precedence| matches!(precedence.as_str(), "bulk" | "list" | "junk"));
    let automated = first_word("Auto-Submitted").is_some_and(|submitted| !submitted.is_empty() && submitted != "no");
    Traits { discussion, bulk, automated }
}

/// Leaves by part id; the first of any repeated id.
fn leaves_by_id<'p, 'a>(root: &'p Part<'a>) -> HashMap<&'p str, &'p Part<'a>> {
    let mut leaves = HashMap::new();
    for leaf in root.leaves() {
        leaves.entry(leaf.part_id()).or_insert(leaf);
    }
    leaves
}

/// The header fields every list row needs, decoded.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct HeaderSummary {
    /// On one line: a decoded encoded-word may hold a line break.
    pub subject: String,
    pub from: Vec<Address>,
    pub to: Vec<Address>,
    pub cc: Vec<Address>,
    /// Named by a sent message's or a draft's own copy only; mail as received never names it.
    pub bcc: Vec<Address>,
    pub reply_to: Vec<Address>,
    pub date: Option<Timestamp>,
    pub message_id: Option<String>,
    /// `X-Google-Original-Message-ID`: the Message-ID it was handed to Gmail with, where Gmail sent
    /// it under one of its own.
    pub original_message_id: Option<String>,
    pub in_reply_to: Option<String>,
    /// Oldest first; a header listing thousands keeps only the root and the newest.
    pub references: Vec<String>,
    /// `X-Ore-Draft-ID`: the draft a saved copy belongs to, across its saves.
    pub draft_id: Option<String>,
    /// The mailing list it came through, as `List-Id` names it: its name and its id.
    pub list_id: Option<String>,
    /// How it was sent: through a list, to many at once, by a program.
    pub traits: Traits,
    /// `multipart/mixed`, which usually means files.
    pub likely_has_attachments: bool,
}

impl HeaderSummary {
    pub fn new(headers: &Headers) -> Self {
        // One field each is all RFC 5322 allows (§3.6), but some mailers write one for each recipient: the
        // message is to all they name (§4.5.3).
        let everyone = |name: &str| headers.all(name).flat_map(address::parse_list).collect();
        let ids = |name: &str| headers.all(name).flat_map(address::message_ids).collect::<Vec<_>>();
        Self {
            subject: headers.decoded("Subject").map(|subject| single_line(&subject)).unwrap_or_default(),
            // The first is the one a server checks, and the one others show.
            from: headers.get("From").map(address::parse_list).unwrap_or_default(),
            to: everyone("To"),
            cc: everyone("Cc"),
            bcc: everyone("Bcc"),
            reply_to: everyone("Reply-To"),
            date: headers.get("Date").and_then(date::parse),
            message_id: ids("Message-ID").into_iter().next(),
            original_message_id: ids("X-Google-Original-Message-ID").into_iter().next(),
            in_reply_to: ids("In-Reply-To").into_iter().next(),
            references: address::trim_references(ids("References")),
            draft_id: headers.get("X-Ore-Draft-ID").map(str::trim).filter(|id| !id.is_empty()).map(str::to_owned),
            list_id: headers.decoded("List-Id").map(|id| single_line(&id)).filter(|id| !id.trim().is_empty()),
            traits: traits(headers),
            likely_has_attachments: headers
                .get("Content-Type")
                .is_some_and(|value| Params::parse(value).value == "multipart/mixed"),
        }
    }

    /// The summary of a whole message, the same as [`ParsedMessage::summary`], read from its
    /// header block alone: the body, files included, is neither copied nor split into parts.
    pub fn of_message(source: &[u8]) -> Self {
        let (header_end, _) = part::header_boundary(source);
        Self::new(&Headers::parse(&source[..header_end]))
    }
}

#[cfg(test)]
mod tests;
