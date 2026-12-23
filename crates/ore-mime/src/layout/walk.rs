//! The walk over a message's MIME tree that tells what each part is: words or an image shown, an
//! image the page may show by `cid:`, or a file.

use super::{Leaf, Outline, Piece};
use crate::content_id;

/// One way to read a message.
#[derive(Clone, Copy)]
pub(super) struct Reading {
    pub side: Side,
    pub named: Named,
}

/// Which version of its text a message is read for.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Side {
    /// The richest one.
    Page,
    /// The plainest one, without images.
    PlainText,
}

/// What a text part with a file name is.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Named {
    File,
    /// Text of the message, and a file.
    Text,
}

/// What a part, and all in it, shows and lists.
#[derive(Default)]
pub(super) struct Found {
    /// What it shows, in order.
    pub pieces: Vec<Piece>,
    pub files: Vec<String>,
    /// Images the page may show by `cid:`.
    pub resources: Vec<String>,
    /// Versions of the text the reader doesn't show.
    unread: Vec<String>,
}

/// Where a part stands.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Place {
    /// Among what the message shows in order.
    Body,
    /// Among the versions of an alternative.
    Version,
    /// Beside the root of a `related`, or in something that stands there.
    Resource,
}

impl Place {
    /// Where the parts of a multipart that stands here do: here, or beside a page still if that is
    /// where it is.
    fn or_resource(self, place: Self) -> Self {
        if self == Self::Resource { self } else { place }
    }
}

impl Found {
    /// Shows text or HTML: a version an alternative can choose.
    pub fn shows_text(&self) -> bool {
        self.pieces.iter().any(|piece| !matches!(piece, Piece::Image(_)))
    }

    fn shows_plain_text(&self) -> bool {
        self.pieces.iter().any(|piece| matches!(piece, Piece::Text(_)))
    }

    /// What is left of a version not shown: its files, and the images among its words.
    fn unshown(mut self) -> Self {
        for piece in std::mem::take(&mut self.pieces) {
            if let Piece::Image(id) = piece {
                self.files.push(id);
            }
        }
        self
    }
}

impl FromIterator<Found> for Found {
    /// All of them, one after another.
    fn from_iter<I: IntoIterator<Item = Self>>(all: I) -> Self {
        let mut joined = Self::default();
        for found in all {
            joined.pieces.extend(found.pieces);
            joined.files.extend(found.files);
            joined.resources.extend(found.resources);
            joined.unread.extend(found.unread);
        }
        joined
    }
}

impl Reading {
    /// What the message `outline` describes shows and lists.
    pub fn of(self, outline: &Outline) -> Found {
        self.node(outline, Place::Body)
    }

    fn node(self, node: &Outline, place: Place) -> Found {
        match node {
            Outline::Leaf(leaf) => self.leaf(leaf, place),
            Outline::Multipart { subtype, start, parts } => match (subtype.as_str(), parts.as_slice()) {
                ("alternative", versions) => self.alternative(versions, place),
                ("related", parts) => self.related(start.as_deref(), parts, place),
                ("appledouble", [resource_fork, file @ ..]) if !file.is_empty() && is_resource_fork(resource_fork) => {
                    self.in_order(file, place)
                }
                (_, parts) => self.in_order(parts, place),
            },
        }
    }

    fn in_order(self, parts: &[Outline], place: Place) -> Found {
        parts.iter().map(|part| self.node(part, place.or_resource(Place::Body))).collect()
    }

    fn alternative(self, versions: &[Outline], place: Place) -> Found {
        let versions: Vec<Found> =
            versions.iter().map(|version| self.node(version, place.or_resource(Place::Version))).collect();
        let last = |shows: fn(&Found) -> bool| versions.iter().rposition(shows);
        let chosen = match self.side {
            Side::Page => last(Found::shows_text),
            Side::PlainText => last(Found::shows_plain_text).or_else(|| last(Found::shows_text)),
        };
        let Some(chosen) = chosen else {
            // Nothing in it is a version the reader shows: it is what any multipart is.
            let mut found: Found = versions.into_iter().collect();
            found.files.append(&mut found.unread);
            return found;
        };
        let kept = |(index, version): (usize, Found)| if index == chosen { version } else { version.unshown() };
        versions.into_iter().enumerate().map(kept).collect()
    }

    fn related(self, start: Option<&str>, parts: &[Outline], place: Place) -> Found {
        let root = start
            .and_then(|start| parts.iter().position(|part| is_named(part, start)))
            .or_else(|| parts.iter().position(can_be_page))
            .unwrap_or(0);
        let place_of = |index| if index == root { place } else { Place::Resource };
        parts.iter().enumerate().map(|(index, part)| self.node(part, place_of(index))).collect()
    }

    fn leaf(self, leaf: &Leaf, place: Place) -> Found {
        let mut found = Found::default();
        let id = leaf.part_id.clone();
        let has_name = leaf.filename.is_some();
        let is_shown = !has_name || self.named == Named::Text;
        match leaf.mime_type.as_str() {
            _ if leaf.is_attached() => found.files.push(id),
            _ if place != Place::Body && leaf.can_show_by_cid() => found.resources.push(id),
            _ if place == Place::Resource => found.files.push(id),
            mime_type @ ("text/html" | "text/plain") if is_shown => {
                if has_name && place == Place::Body {
                    found.files.push(id.clone());
                }
                found.pieces.push(if mime_type == "text/html" { Piece::Html(id) } else { Piece::Text(id) });
            }
            mime_type if mime_type.starts_with("image/") => {
                if self.side == Side::Page {
                    found.pieces.push(Piece::Image(id));
                }
            }
            "text/calendar" => found.files.push(id),
            mime_type if place == Place::Version && !has_name && mime_type.starts_with("text/") => {
                found.unread.push(id);
            }
            _ => found.files.push(id),
        }
        found
    }
}

/// Whether `part` is the one a `related` calls its root by its Content-ID, `start`.
fn is_named(part: &Outline, start: &str) -> bool {
    let Outline::Leaf(Leaf { content_id: Some(id), .. }) = part else { return false };
    content_id::normalized(id) == content_id::normalized(start)
}

/// Whether `part` of a `related` can be the page the others are there for.
fn can_be_page(part: &Outline) -> bool {
    match part {
        Outline::Leaf(leaf) => matches!(leaf.mime_type.as_str(), "text/html" | "text/plain") && !leaf.is_attached(),
        Outline::Multipart { .. } => true,
    }
}

/// Whether `part` is the half of a file only a Mac reads: its icon, its window, its other fork.
fn is_resource_fork(part: &Outline) -> bool {
    matches!(part, Outline::Leaf(leaf) if leaf.mime_type == "application/applefile")
}
