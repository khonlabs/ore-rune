//! A message body as the reader shows it: blocks of styled text with links, lists, quotes,
//! tables and pictures, in the boxes the sender designed their page with.
//!
//! Mail is written by anyone who can send it, so a document can only say what is safe to show:
//! a link is a web, mail or phone address ([`Href`]), a picture is a part of the message, bytes
//! written into it, or a picture on the web that loads only once the person allows it
//! ([`ImageSource`]). The page's design is values ([`look`]): how its boxes look, how large they are
//! and where they stand, and how its text is set, drawn inside the body's own area. Nothing in a
//! document runs, loads by itself or restyles the app, and what the page leaves unset is Ore's to
//! decide: the reader's type, size and ink.

mod blocks;
mod fresh;
mod layout;
mod link;
pub mod look;
mod markdown;
mod phone;
mod reading;
mod table;
mod text;
mod web;

use std::sync::Arc;

pub use blocks::{
    Atom, Axis, Block, Columns, Flex, Frame, Gap, Grid, Heading, Image, Item, List, ListKind, Marker, PictureFit,
    Track, TrackSize,
};
pub use fresh::{Fresh, fresh};
pub use layout::{Approximation, Approximations, Layout, LayoutChoice};
pub use link::{Destination, Href, LinkCheck, LinkRisk};
pub use look::{
    Alignment, Anchor, Blend, BlendShape, Border, Case, Clear, Color, ColorScheme, Cross, Direction, Extent, FamilyId,
    Float, Justify, Layer, LayerSize, Length, Line, LineHeight, LineInk, Look, Margin, Opacity, Overflow, Paint,
    Position, Px, READING, Shadow, Share, Side, Sides, Sizing, Space, Split, Stop, Style, Tracks, VerticalAlign,
    Weight,
};
pub use markdown::{markdown, plain};
pub use phone::phone_numbers;
pub use reading::{Canvas, Document, Window, Windows};
pub use table::{Cell, MAX_SPAN, Placed, Table};
pub use text::{LinkSpan, Stretch, Styled, Text, TextAtom, TextBox};
pub use web::web_addresses;

/// A picture's place in its document's [`sources`](Document::sources).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct SourceId(pub u32);

impl SourceId {
    /// Its place in the list of sources.
    pub fn index(self) -> usize {
        // Lossless: Ore builds for 32- and 64-bit targets only.
        self.0 as usize
    }
}

/// Whether a message's pictures on the web load before the person asks for them. Loading one
/// tells the sender when and where the message was read, so the person allows it one message at a
/// time unless they choose otherwise: a conversation mixes senders, and allowing one says nothing
/// about the others.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum RemoteContent {
    /// Only once the person asks, a message at a time.
    #[default]
    Ask,
    /// In every message but those in Junk, where a picture loaded tells whoever sent it that the
    /// address is live and read.
    Load,
}

impl RemoteContent {
    /// Whether a message's pictures on the web load before the person asks, `in_junk` or not.
    pub fn loads_unasked(self, in_junk: bool) -> bool {
        match self {
            Self::Ask => false,
            Self::Load => !in_junk,
        }
    }
}

/// Where a picture's bytes are.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum ImageSource {
    /// A part of the message, by its Content-ID: bare and in lowercase.
    Attached(String),
    /// Bytes written into the page itself (a `data:` URL).
    Embedded { mime_type: String, data: Arc<[u8]> },
    /// A picture on the web, always at an `https:` address.
    Remote(Href),
}

#[cfg(test)]
mod tests;
