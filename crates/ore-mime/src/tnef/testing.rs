//! TNEF streams written a byte at a time, as [MS-OXTNEF] lays them out.

use super::{SIGNATURE, attribute, property};

/// Text a property holds in the stream's code page, and in UTF-16.
pub const NARROW: u16 = 0x001E;
pub const WIDE: u16 = 0x001F;
pub const BINARY: u16 = 0x0102;
pub const OBJECT: u16 = 0x000D;
pub const NUMBER: u16 = 0x0003;

/// A stream being written.
#[derive(Clone)]
pub struct Stream(pub Vec<u8>);

impl Stream {
    pub fn new() -> Self {
        let mut bytes = SIGNATURE.to_le_bytes().to_vec();
        bytes.extend_from_slice(&[1, 0]);
        Self(bytes)
    }

    /// Adds the attribute `id`, with the checksum it should have.
    pub fn attribute(mut self, id: u32, data: &[u8]) -> Self {
        let is_of_attachment =
            matches!(id, attribute::RENDERING | attribute::TITLE | attribute::DATA | attribute::PROPERTIES);
        self.0.push(if is_of_attachment { 2 } else { 1 });
        self.0.extend_from_slice(&id.to_le_bytes());
        self.0.extend_from_slice(&length(data));
        self.0.extend_from_slice(data);
        let checksum = data.iter().fold(0_u16, |sum, &byte| sum.wrapping_add(u16::from(byte)));
        self.0.extend_from_slice(&checksum.to_le_bytes());
        self
    }

    /// Begins an attachment: a file, not an OLE object.
    pub fn attachment(self) -> Self {
        self.attribute(attribute::RENDERING, &rendering(1))
    }

    /// Adds properties of the attachment begun last.
    pub fn properties(self, list: &[(u16, u16, Vec<u8>)]) -> Self {
        self.attribute(attribute::PROPERTIES, &properties(list))
    }

    /// Adds properties of the message, which come before any attachment.
    pub fn message_properties(self, list: &[(u16, u16, Vec<u8>)]) -> Self {
        self.attribute(attribute::MESSAGE_PROPERTIES, &properties(list))
    }

    /// Adds the message's words as HTML.
    pub fn html(self, html: &str) -> Self {
        self.message_properties(&[(BINARY, property::HTML, one(html.as_bytes()))])
    }

    /// Adds the message's words as rich text.
    pub fn rich_text(self) -> Self {
        self.message_properties(&[(BINARY, property::RICH_TEXT, one(b"LZFu"))])
    }

    /// Adds an OLE object.
    pub fn object(self) -> Self {
        self.attribute(attribute::RENDERING, &rendering(2))
    }

    /// Adds a file of the type `mime_type` which the message's HTML shows by `content_id`.
    pub fn shown_file(self, mime_type: &str, content_id: &str, data: &[u8]) -> Self {
        self.attachment().properties(&[
            (BINARY, property::ATTACHED, one(data)),
            (WIDE, property::MIME_TYPE, one(&wide(mime_type))),
            (WIDE, property::CONTENT_ID, one(&wide(content_id))),
        ])
    }

    /// Adds a whole file, named as Outlook before 2003 named it.
    pub fn file(self, title: &[u8], data: &[u8]) -> Self {
        self.attachment().attribute(attribute::TITLE, title).attribute(attribute::DATA, data)
    }
}

/// How an attachment of `kind` is drawn: 1 is a file, 2 an OLE object.
fn rendering(kind: u16) -> Vec<u8> {
    [&kind.to_le_bytes()[..], &[0; 12]].concat()
}

/// A list of properties, each its type, its id and its value.
fn properties(list: &[(u16, u16, Vec<u8>)]) -> Vec<u8> {
    let mut bytes = u32::try_from(list.len()).unwrap().to_le_bytes().to_vec();
    for (kind, id, value) in list {
        bytes.extend_from_slice(&kind.to_le_bytes());
        bytes.extend_from_slice(&id.to_le_bytes());
        bytes.extend_from_slice(value);
    }
    bytes
}

/// A single value of any length.
pub fn one(value: &[u8]) -> Vec<u8> {
    [&1_u32.to_le_bytes()[..], &sized(value)].concat()
}

/// `text` in UTF-16, ended by a zero.
pub fn wide(text: &str) -> Vec<u8> {
    text.encode_utf16().chain([0]).flat_map(u16::to_le_bytes).collect()
}

/// `value` after its length, padded to a multiple of four.
pub fn sized(value: &[u8]) -> Vec<u8> {
    let mut bytes = [&length(value)[..], value].concat();
    bytes.resize(bytes.len().next_multiple_of(4), 0);
    bytes
}

fn length(data: &[u8]) -> [u8; 4] {
    u32::try_from(data.len()).unwrap().to_le_bytes()
}
