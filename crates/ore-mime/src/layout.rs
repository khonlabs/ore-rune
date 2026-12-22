//! What a message shows and what it lists as files, decided once from its MIME tree for every
//! provider, so a message reads the same whichever account it came through:
//! - `multipart/alternative` shows one version: the last one the reader can show, as the sender
//!   ranks them, and for the plain text the last plain one. The others are neither shown nor files
//!   (an AMP or Apple Watch version), except an invitation (`text/calendar`), which the invitation
//!   card reads as a file.
//! - `multipart/related` shows its root (`start`, else its first part); its images are what the
//!   root shows by `cid:`.
//! - Any other multipart shows all its parts in order: Apple Mail and iOS Mail send the text before
//!   a file or a photo and the text after it as parts of their own.
//! - A part sent as an attachment, a text part with a file name, and any type the reader doesn't
//!   show are files.
//!
//! No part is left with no way to see it: an image the page shows in place is also listed as a
//! file, so it can be saved, and a `related` image the HTML doesn't show after all is listed. Only
//! an image the HTML shows by `cid:` isn't.

use std::collections::{HashMap, HashSet};

use crate::content_id;
use crate::linkify;
use crate::part::is_inline_image;
use crate::text;

/// One leaf of a message's MIME tree, as the parsed source, IMAP's BODYSTRUCTURE and Gmail's
/// payload each describe it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Leaf {
    /// The part's id in its message ("1", "1.2"), as a store records it.
    pub part_id: String,
    /// The type without parameters, in lowercase.
    pub mime_type: String,
    /// `attachment` or `inline`, in lowercase, when the part has a Content-Disposition.
    pub disposition: Option<String>,
    /// The name the sender gave the part, as sent.
    pub filename: Option<String>,
    /// The Content-ID without its brackets.
    pub content_id: Option<String>,
    /// The decoded size in bytes, as the source reports it.
    pub size: usize,
}

impl Leaf {
    pub fn new(
        part_id: &str,
        mime_type: &str,
        disposition: Option<&str>,
        filename: Option<&str>,
        content_id: Option<&str>,
        size: usize,
    ) -> Self {
        let present = |value: Option<&str>| value.filter(|v| !v.is_empty()).map(str::to_owned);
        Self {
            part_id: part_id.to_owned(),
            mime_type: mime_type.to_ascii_lowercase(),
            disposition: disposition.map(str::to_ascii_lowercase),
            filename: present(filename),
            content_id: present(content_id),
            size,
        }
    }

    /// The Content-ID the page shows this image by: its own, else one made from its part id.
    pub fn shown_content_id(&self) -> String {
        self.content_id.clone().unwrap_or_else(|| format!("part-{}@ore", self.part_id))
    }
}

/// A message's MIME tree without its bodies.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Outline {
    /// `subtype` in lowercase (`mixed`, `alternative`, `related`); `start`, the Content-ID of a
    /// `related` part's root.
    Multipart {
        subtype: String,
        start: Option<String>,
        parts: Vec<Outline>,
    },
    Leaf(Leaf),
}

/// One piece of what a message shows, by part id.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Piece {
    Html(String),
    Text(String),
    Image(String),
}

/// What a message shows and lists, decided from its [`Outline`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Layout {
    /// The page, in order: each alternative resolved toward HTML.
    page: Vec<Piece>,
    /// The plain text, in order: each alternative resolved toward plain text. No images.
    plain_text: Vec<Piece>,
    /// Parts listed as files.
    files: HashSet<String>,
    /// Images of `multipart/related`, which its root shows by `cid:`.
    resources: HashSet<String>,
    /// Every leaf in document order.
    leaves: Vec<Leaf>,
}

/// A part kept as an attachment: a file, or an image the page shows.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Attachment {
    pub leaf: Leaf,
    /// What the page shows it by: its own Content-ID, or one made for an image shown in place.
    pub content_id: Option<String>,
    /// Shown by the HTML by `cid:`, and not listed as a file.
    pub inline: bool,
}

/// The style, its one attribute beside its address, of a picture the page has in place of a part
/// ([`Piece::Image`]) rather than from its sender's HTML.
pub(crate) const PLACED: &str = "max-width: 100%";

/// A message's body as shown and stored.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Body {
    /// The page; `None` when the message shows only plain text.
    pub html: Option<String>,
    /// The plain text; `None` when the message has none, only HTML.
    pub text: Option<String>,
    /// The parts kept as attachments, in document order.
    pub attachments: Vec<Attachment>,
}

impl Layout {
    pub fn new(outline: &Outline) -> Self {
        let mut leaves = Vec::new();
        collect_leaves(outline, &mut leaves);
        let page = walk(outline, Side::Page, false);
        let plain_text = walk(outline, Side::PlainText, false);
        Self {
            files: page.files.into_iter().chain(plain_text.files).collect(),
            resources: page.resources.into_iter().collect(),
            page: page.pieces,
            plain_text: plain_text.pieces,
            leaves,
        }
    }

    pub fn leaves(&self) -> &[Leaf] {
        &self.leaves
    }

    /// The parts whose text the body is made of, in document order.
    pub fn text_parts(&self) -> impl Iterator<Item = &Leaf> {
        let ids: HashSet<&str> = self
            .page
            .iter()
            .chain(&self.plain_text)
            .filter_map(|piece| match piece {
                Piece::Html(id) | Piece::Text(id) => Some(id.as_str()),
                Piece::Image(_) => None,
            })
            .collect();
        self.leaves.iter().filter(move |leaf| ids.contains(leaf.part_id.as_str()))
    }

    /// The part a list's preview is read from: the first the plain text is made of, so a message
    /// sent as plain text and HTML previews its plain text.
    pub fn preview_part(&self) -> Option<&Leaf> {
        let id = self.plain_text.iter().find_map(|piece| match piece {
            Piece::Text(id) | Piece::Html(id) => Some(id),
            Piece::Image(_) => None,
        })?;
        self.leaves.iter().find(|leaf| &leaf.part_id == id)
    }

    /// The images the page may show, in place or by `cid:`, in document order: what a body fetch
    /// may bring along.
    pub fn images(&self) -> impl Iterator<Item = &Leaf> {
        self.leaves.iter().filter(|leaf| {
            self.is_image_in_place(&leaf.part_id)
                || self.resources.contains(&leaf.part_id)
                || (self.files.contains(&leaf.part_id) && leaf.content_id.is_some() && is_inline_image(&leaf.mime_type))
        })
    }

    /// The parts kept as attachments before the HTML is read, as sync stores a message's structure:
    /// files and images shown in place are listed; what `related` shows by `cid:` isn't.
    pub fn attachments(&self) -> Vec<Attachment> {
        self.leaves
            .iter()
            .filter_map(|leaf| {
                let id = &leaf.part_id;
                let (content_id, inline) = if self.resources.contains(id) {
                    (leaf.content_id.clone(), true)
                } else if self.is_image_in_place(id) {
                    (Some(leaf.shown_content_id()), false)
                } else if self.files.contains(id) {
                    (leaf.content_id.clone(), false)
                } else {
                    return None;
                };
                Some(Attachment { leaf: leaf.clone(), content_id, inline })
            })
            .collect()
    }

    /// The body made of the decoded text of [`text_parts`](Self::text_parts), by part id: the page
    /// as one HTML document when it shows HTML or an image in place, and the plain text when any of
    /// it is plain text. Text pieces of the page become HTML with their web addresses linked.
    pub fn body(&self, texts: &HashMap<String, String>) -> Body {
        let text_of = |id: &str| texts.get(id).map_or("", String::as_str);
        let referenced: HashSet<String> = self
            .page
            .iter()
            .filter_map(|piece| match piece {
                Piece::Html(id) => Some(content_id::referenced(text_of(id))),
                _ => None,
            })
            .flatten()
            .collect();
        let shown_by_cid = |leaf: &Leaf| {
            is_inline_image(&leaf.mime_type)
                && leaf.content_id.as_deref().is_some_and(|id| referenced.contains(&content_id::normalized(id)))
        };
        let leaves: HashMap<&str, &Leaf> = self.leaves.iter().map(|leaf| (leaf.part_id.as_str(), leaf)).collect();

        let mut html = String::new();
        let mut shows_page = false;
        let mut placed = HashSet::new();
        for piece in &self.page {
            match piece {
                Piece::Html(id) => {
                    html.push_str(text_of(id));
                    shows_page = true;
                }
                Piece::Text(id) => {
                    html.push_str("<div style=\"white-space: pre-wrap\">");
                    html.push_str(&linkify::to_html(text_of(id)));
                    html.push_str("</div>");
                }
                Piece::Image(id) => {
                    // One the HTML shows already isn't shown twice.
                    let Some(leaf) = leaves.get(id.as_str()).filter(|leaf| !shown_by_cid(leaf)) else { continue };
                    html.push_str(&format!(
                        "<img src=\"cid:{}\" style=\"{PLACED}\">",
                        cid_url(&leaf.shown_content_id())
                    ));
                    placed.insert(id.as_str());
                    shows_page = true;
                }
            }
        }

        let text = self.plain_text.iter().any(|piece| matches!(piece, Piece::Text(_))).then(|| {
            let mut joined = String::new();
            for piece in &self.plain_text {
                let part = match piece {
                    Piece::Text(id) => text_of(id).to_owned(),
                    Piece::Html(id) => text::plain_text(text_of(id)),
                    Piece::Image(_) => continue,
                };
                if part.is_empty() {
                    continue;
                }
                // Each part starts a line of its own.
                if !joined.is_empty() && !joined.ends_with(['\n', '\r']) {
                    joined.push('\n');
                }
                joined.push_str(&part);
            }
            joined
        });

        let attachments = self
            .leaves
            .iter()
            .filter(|leaf| {
                let id = &leaf.part_id;
                self.files.contains(id) || self.resources.contains(id) || self.is_image_in_place(id)
            })
            .map(|leaf| {
                let (content_id, inline) = if shown_by_cid(leaf) {
                    (leaf.content_id.clone(), true)
                } else if placed.contains(leaf.part_id.as_str()) {
                    (Some(leaf.shown_content_id()), false)
                } else {
                    (leaf.content_id.clone(), false)
                };
                Attachment { leaf: leaf.clone(), content_id, inline }
            })
            .collect();
        Body { html: shows_page.then_some(html), text, attachments }
    }

    fn is_image_in_place(&self, part_id: &str) -> bool {
        self.page.iter().any(|piece| matches!(piece, Piece::Image(id) if id == part_id))
    }
}

/// A Content-ID as a `cid:` URL (RFC 2392): what a URL path can't hold, and quotes, brackets and
/// parentheses, percent-encoded.
fn cid_url(id: &str) -> String {
    let mut url = String::with_capacity(id.len());
    for byte in id.bytes() {
        if byte.is_ascii_alphanumeric() || b"-._~!$&*+,;=:@/".contains(&byte) {
            url.push(char::from(byte));
        } else {
            url.push_str(&format!("%{byte:02X}"));
        }
    }
    url
}

// MARK: - Walking the tree

#[derive(Clone, Copy, PartialEq, Eq)]
enum Side {
    Page,
    PlainText,
}

/// What one side of a subtree shows and lists.
#[derive(Default)]
struct Walk {
    pieces: Vec<Piece>,
    files: Vec<String>,
    resources: Vec<String>,
}

impl Walk {
    /// Shows text or HTML: a version an alternative can choose.
    fn shows_text(&self) -> bool {
        self.pieces.iter().any(|piece| !matches!(piece, Piece::Image(_)))
    }

    fn shows_plain_text(&self) -> bool {
        self.pieces.iter().any(|piece| matches!(piece, Piece::Text(_)))
    }

    fn append(&mut self, other: Self) {
        self.pieces.extend(other.pieces);
        self.files.extend(other.files);
        self.resources.extend(other.resources);
    }
}

fn collect_leaves(node: &Outline, leaves: &mut Vec<Leaf>) {
    match node {
        Outline::Leaf(leaf) => leaves.push(leaf.clone()),
        Outline::Multipart { parts, .. } => parts.iter().for_each(|part| collect_leaves(part, leaves)),
    }
}

fn walk(node: &Outline, side: Side, as_resources: bool) -> Walk {
    let (subtype, start, parts) = match node {
        Outline::Leaf(leaf) => return walk_leaf(leaf, side, as_resources),
        Outline::Multipart { subtype, start, parts } => (subtype.as_str(), start.as_deref(), parts),
    };
    match subtype {
        "alternative" => {
            let versions: Vec<Walk> = parts.iter().map(|part| walk(part, side, as_resources)).collect();
            let chosen = match side {
                Side::Page => versions.iter().rposition(Walk::shows_text),
                Side::PlainText => versions
                    .iter()
                    .rposition(Walk::shows_plain_text)
                    .or_else(|| versions.iter().rposition(Walk::shows_text)),
            };
            let mut invitations = Vec::new();
            for (_, part) in parts.iter().enumerate().filter(|(index, _)| Some(*index) != chosen) {
                collect_invitations(part, &mut invitations);
            }
            let mut walk = chosen.and_then(|index| versions.into_iter().nth(index)).unwrap_or_default();
            walk.files.extend(invitations);
            walk
        }
        "related" => {
            let root = start
                .and_then(|start| {
                    let start = content_id::normalized(start);
                    parts.iter().position(|part| match part {
                        Outline::Leaf(leaf) => {
                            leaf.content_id.as_deref().is_some_and(|id| content_id::normalized(id) == start)
                        }
                        Outline::Multipart { .. } => false,
                    })
                })
                .unwrap_or(0);
            let mut walk = Walk::default();
            for (index, part) in parts.iter().enumerate() {
                walk.append(self::walk(part, side, as_resources || index != root));
            }
            walk
        }
        _ => {
            let mut walk = Walk::default();
            for part in parts {
                walk.append(self::walk(part, side, as_resources));
            }
            walk
        }
    }
}

fn walk_leaf(leaf: &Leaf, side: Side, as_resource: bool) -> Walk {
    let mut walk = Walk::default();
    let id = leaf.part_id.clone();
    let is_body_text = !as_resource && leaf.filename.is_none();
    if leaf.disposition.as_deref() == Some("attachment") {
        walk.files.push(id);
    } else if as_resource && is_inline_image(&leaf.mime_type) {
        walk.resources.push(id);
    } else if is_body_text && leaf.mime_type == "text/html" {
        walk.pieces.push(Piece::Html(id));
    } else if is_body_text && leaf.mime_type == "text/plain" {
        walk.pieces.push(Piece::Text(id));
    } else if leaf.mime_type.starts_with("image/") {
        // The page shows it in place; the plain text has no images.
        if side == Side::Page {
            walk.pieces.push(Piece::Image(id));
        }
    } else {
        walk.files.push(id);
    }
    walk
}

/// Invitations among an alternative's versions not shown: the invitation card reads them as files.
fn collect_invitations(node: &Outline, invitations: &mut Vec<String>) {
    match node {
        Outline::Leaf(leaf) if leaf.mime_type == "text/calendar" => invitations.push(leaf.part_id.clone()),
        Outline::Leaf(_) => {}
        Outline::Multipart { parts, .. } => parts.iter().for_each(|part| collect_invitations(part, invitations)),
    }
}

#[cfg(test)]
mod tests;
