//! What Outlook and Exchange send as `winmail.dat` with a message written as rich text: its files,
//! and its words once more. The format is TNEF ([MS-OXTNEF]), which hardly anything else opens.
//!
//! A stream is a signature, a key, then attributes one after another: the message's, then those of
//! each attachment, which its rendering data begins. An attribute may hold MAPI properties, which
//! say what the older attributes can't: a file's whole name, in any script.
//!
//! It is read in one pass, each file's bytes borrowed from it; one cut short or garbled gives what
//! came before that. [`Contents::leaves_out`] says when it holds what isn't read here: an OLE object
//! pasted among the words, a file it only links to, or a message attached to it, of which only the
//! files are read. Rich text isn't read either ([`Words::Rich`]): whoever sends it sends its words
//! as plain text beside the stream too ([MS-OXCMAIL] 2.1.3.3.2).
//!
//! [MS-OXTNEF]: https://learn.microsoft.com/openspecs/exchange_server_protocols/ms-oxtnef/
//! [MS-OXCMAIL]: https://learn.microsoft.com/openspecs/exchange_server_protocols/ms-oxcmail/

use crate::charset;

const SIGNATURE: u32 = 0x223E_9F78;
/// Most files read out of one stream: as many as the parts of a message.
const MAX_FILES: usize = crate::part::MAX_PARTS;
/// Deepest messages attached to messages are read for their files.
const MAX_DEPTH: usize = 8;

/// The attributes read ([MS-OXTNEF] 2.1.3.2), as `tnef.h` numbers them.
mod attribute {
    pub const BODY: u32 = 0x0002_800C;
    pub const MESSAGE_PROPERTIES: u32 = 0x0006_9003;
    pub const OEM_CODE_PAGE: u32 = 0x0006_9007;
    /// Begins an attachment.
    pub const RENDERING: u32 = 0x0006_9002;
    pub const TITLE: u32 = 0x0001_8010;
    pub const DATA: u32 = 0x0006_800F;
    pub const PROPERTIES: u32 = 0x0006_9005;
}

/// The MAPI properties read ([MS-OXPROPS]).
mod property {
    pub const BODY: u16 = 0x1000;
    pub const RICH_TEXT: u16 = 0x1009;
    pub const HTML: u16 = 0x1013;
    pub const INTERNET_CODE_PAGE: u16 = 0x3FDE;
    pub const ATTACHED: u16 = 0x3701;
    /// Shortened to eight letters and an extension of three.
    pub const FILE_NAME: u16 = 0x3704;
    pub const LONG_FILE_NAME: u16 = 0x3707;
    pub const MIME_TYPE: u16 = 0x370E;
    pub const CONTENT_ID: u16 = 0x3712;
}

/// What a stream holds.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Contents<'a> {
    pub files: Vec<File<'a>>,
    pub words: Option<Words>,
    /// Whether it holds something that is none of these, so that showing them alone would lose it.
    pub leaves_out: bool,
}

/// A file attached to the message.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct File<'a> {
    /// The name its sender gave it, as sent.
    pub name: Option<String>,
    pub mime_type: Option<String>,
    /// What the message's HTML shows it by.
    pub content_id: Option<String>,
    pub data: &'a [u8],
}

/// What the message says, in the richest form read here.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Words {
    Html(String),
    Plain(String),
    /// Rich text alone, which isn't read here.
    Rich,
}

/// What `stream` holds; `None` when it is no TNEF stream.
pub fn read(stream: &[u8]) -> Option<Contents<'_>> {
    read_at(stream, 0)
}

fn read_at(stream: &[u8], depth: usize) -> Option<Contents<'_>> {
    let mut rest = Cursor(stream);
    if rest.u32()? != SIGNATURE {
        return None;
    }
    // The key, which numbers the attachments from.
    rest.u16()?;
    let mut message = Message::default();
    let mut attachments: Vec<Attachment> = Vec::new();
    let mut is_cut = false;
    // Which level an attribute is of, its identifier says too. Anything else is padding at the end.
    while let Some(1 | 2) = rest.u8() {
        let Some((id, data)) = rest.attribute() else {
            is_cut = true;
            break;
        };
        match id {
            attribute::RENDERING if attachments.len() == MAX_FILES => {
                is_cut = true;
                break;
            }
            attribute::RENDERING => attachments.push(Attachment::begun_by(data)),
            _ => match attachments.last_mut() {
                Some(attachment) => attachment.take(id, data),
                None => message.take(id, data),
            },
        }
    }
    let mut contents = Contents { files: Vec::new(), words: message.words(), leaves_out: is_cut };
    for attachment in attachments {
        attachment.put_in(&mut contents, message.code_page, depth);
    }
    Some(contents)
}

/// What a stream says of the message itself.
#[derive(Default)]
struct Message<'a> {
    /// What its 8-bit text is in.
    code_page: Option<u32>,
    /// What its HTML is in, where that is 8-bit.
    html_code_page: Option<u32>,
    text: Option<Text<'a>>,
    html: Option<Text<'a>>,
    has_rich_text: bool,
}

impl<'a> Message<'a> {
    fn take(&mut self, id: u32, data: &'a [u8]) {
        match id {
            attribute::OEM_CODE_PAGE => self.code_page = Cursor(data).u32(),
            attribute::BODY => self.text = self.text.or(Some(Text::Narrow(data))),
            attribute::MESSAGE_PROPERTIES => {
                for (id, value) in Properties::of(data) {
                    match (id, value) {
                        (property::BODY, Value::Text(text)) => self.text = Some(text),
                        (property::RICH_TEXT, Value::Bytes(rich)) => self.has_rich_text = !rich.is_empty(),
                        (property::HTML, Value::Text(html)) => self.html = Some(html),
                        (property::HTML, Value::Bytes(html)) => self.html = Some(Text::Narrow(html)),
                        (property::INTERNET_CODE_PAGE, Value::Number(code_page)) => {
                            self.html_code_page = Some(code_page);
                        }
                        _ => {}
                    }
                }
            }
            _ => {}
        }
    }

    fn words(&self) -> Option<Words> {
        let read = |text: Option<Text>, code_page| {
            text.map(|text| text.read(code_page)).filter(|text| !text.trim().is_empty())
        };
        read(self.html, self.html_code_page.or(self.code_page))
            .map(Words::Html)
            .or_else(|| read(self.text, self.code_page).map(Words::Plain))
            .or(self.has_rich_text.then_some(Words::Rich))
    }
}

/// What a stream says of one attachment.
#[derive(Default)]
struct Attachment<'a> {
    held: Held<'a>,
    title: Option<Text<'a>>,
    file_name: Option<Text<'a>>,
    long_file_name: Option<Text<'a>>,
    mime_type: Option<Text<'a>>,
    content_id: Option<Text<'a>>,
}

/// What an attachment is.
#[derive(Clone, Copy, Default)]
enum Held<'a> {
    /// Not in the message: a link to where it is kept.
    #[default]
    Nothing,
    File(&'a [u8]),
    /// A message, as a stream of its own.
    Message(&'a [u8]),
    /// An OLE object, which only the program that made it reads.
    Object,
}

impl<'a> Attachment<'a> {
    /// The attachment whose rendering data `data` is.
    fn begun_by(data: &[u8]) -> Self {
        const OLE: u16 = 2;
        let is_object = Cursor(data).u16() == Some(OLE);
        Self { held: if is_object { Held::Object } else { Held::Nothing }, ..Self::default() }
    }

    fn take(&mut self, id: u32, data: &'a [u8]) {
        match id {
            attribute::TITLE => self.title = Some(Text::Narrow(data)),
            attribute::DATA => self.hold(Held::File(data)),
            attribute::PROPERTIES => {
                for (id, value) in Properties::of(data) {
                    match (id, value) {
                        (property::ATTACHED, Value::Bytes(data)) => self.hold(Held::File(data)),
                        // What stands beside an object in its attachment is only how it looks.
                        (property::ATTACHED, Value::Object(object)) => self.held = held_as(object),
                        (property::FILE_NAME, Value::Text(name)) => self.file_name = Some(name),
                        (property::LONG_FILE_NAME, Value::Text(name)) => self.long_file_name = Some(name),
                        (property::MIME_TYPE, Value::Text(mime_type)) => self.mime_type = Some(mime_type),
                        (property::CONTENT_ID, Value::Text(content_id)) => self.content_id = Some(content_id),
                        _ => {}
                    }
                }
            }
            _ => {}
        }
    }

    /// Takes `held` for what it is, unless something said so before.
    fn hold(&mut self, held: Held<'a>) {
        if matches!(self.held, Held::Nothing) {
            self.held = held;
        }
    }

    /// Puts what it is in `contents`, its 8-bit text being in `code_page`.
    fn put_in(self, contents: &mut Contents<'a>, code_page: Option<u32>, depth: usize) {
        let read = |text: Option<Text>| text.map(|text| text.read(code_page)).filter(|text| !text.trim().is_empty());
        let room = MAX_FILES - contents.files.len();
        match self.held {
            Held::File(data) if room > 0 => contents.files.push(File {
                name: read(self.long_file_name).or_else(|| read(self.title)).or_else(|| read(self.file_name)),
                mime_type: read(self.mime_type),
                content_id: read(self.content_id),
                data,
            }),
            Held::Message(stream) => {
                let message = (depth < MAX_DEPTH).then(|| read_at(stream, depth + 1)).flatten();
                contents.files.extend(message.into_iter().flat_map(|message| message.files).take(room));
                contents.leaves_out = true;
            }
            Held::File(_) | Held::Nothing | Held::Object => contents.leaves_out = true,
        }
    }
}

/// What `object`, the interface that reads it and its bytes, is.
fn held_as(object: &[u8]) -> Held<'_> {
    /// IID_IMessage, {00020307-0000-0000-C000-000000000046}.
    const MESSAGE: [u8; 16] = [7, 3, 2, 0, 0, 0, 0, 0, 0xC0, 0, 0, 0, 0, 0, 0, 0x46];
    object.strip_prefix(&MESSAGE).map_or(Held::Object, Held::Message)
}

/// A text as a stream holds it, any zeros at its end with it.
#[derive(Clone, Copy)]
enum Text<'a> {
    /// In UTF-16.
    Wide(&'a [u8]),
    /// In the code page the stream names.
    Narrow(&'a [u8]),
}

impl Text<'_> {
    fn read(self, code_page: Option<u32>) -> String {
        match self {
            Self::Wide(bytes) => {
                let units = bytes.as_chunks::<2>().0.iter().map(|&unit| u16::from_le_bytes(unit));
                let units: Vec<u16> = units.take_while(|&unit| unit != 0).collect();
                String::from_utf16_lossy(&units)
            }
            Self::Narrow(bytes) => {
                let end = memchr::memchr(0, bytes).unwrap_or(bytes.len());
                charset::decode(&bytes[..end], code_page.and_then(label).as_deref())
            }
        }
    }
}

/// The charset Windows numbers `code_page`, by a name mail gives it.
fn label(code_page: u32) -> Option<String> {
    Some(match code_page {
        932 => "shift_jis".to_owned(),
        936 | 54936 => "gb18030".to_owned(),
        949 | 51949 => "euc-kr".to_owned(),
        950 => "big5".to_owned(),
        20866 => "koi8-r".to_owned(),
        50220..=50222 => "iso-2022-jp".to_owned(),
        51932 => "euc-jp".to_owned(),
        65001 => "utf-8".to_owned(),
        874 | 1250..=1258 => format!("windows-{code_page}"),
        28591..=28606 => format!("iso-8859-{}", code_page - 28590),
        _ => return None,
    })
}

/// A property's value: the first one, of a property with several.
enum Value<'a> {
    Number(u32),
    Text(Text<'a>),
    Bytes(&'a [u8]),
    /// The interface that reads it, then its bytes.
    Object(&'a [u8]),
    /// One of a type nothing read here has.
    Other,
}

/// The properties a list holds, each with its id, as far as they can be read ([MS-OXTNEF] 2.1.3.4).
struct Properties<'a> {
    rest: Cursor<'a>,
    left: u32,
}

impl<'a> Properties<'a> {
    fn of(list: &'a [u8]) -> Self {
        let mut rest = Cursor(list);
        let left = rest.u32().unwrap_or_default();
        Self { rest, left }
    }

    fn property(&mut self) -> Option<(u16, Value<'a>)> {
        const NAMED: u16 = 0x8000;
        const SEVERAL: u16 = 0x1000;
        let kind = self.rest.u16()?;
        let id = self.rest.u16()?;
        if id >= NAMED {
            // The set its name is from, then the name: a number, or a text.
            self.rest.take(16)?;
            match self.rest.u32()? {
                0 => self.rest.u32().map(|_| ())?,
                _ => self.rest.sized().map(|_| ())?,
            }
        }
        let width = match kind & !SEVERAL {
            // A number of two bytes takes four, padded.
            0x0002 | 0x0003 | 0x0004 | 0x000A | 0x000B => 4,
            0x0005 | 0x0006 | 0x0007 | 0x0014 | 0x0040 => 8,
            0x0048 => 16,
            0x000D => return Some((id, Value::Object(self.values()?))),
            0x001E => return Some((id, Value::Text(Text::Narrow(self.values()?)))),
            0x001F => return Some((id, Value::Text(Text::Wide(self.values()?)))),
            0x0102 => return Some((id, Value::Bytes(self.values()?))),
            _ => return None,
        };
        let count = if kind & SEVERAL == 0 { 1 } else { self.rest.u32()? };
        let value = self.rest.take(usize::try_from(count).ok()?.checked_mul(width)?)?;
        Some((id, if kind == 0x0003 { Value::Number(Cursor(value).u32()?) } else { Value::Other }))
    }

    /// The first of the values of any length that follow their count.
    fn values(&mut self) -> Option<&'a [u8]> {
        let count = self.rest.u32()?;
        let first = if count == 0 { &[] } else { self.rest.sized()? };
        for _ in 1..count {
            self.rest.sized()?;
        }
        Some(first)
    }
}

impl<'a> Iterator for Properties<'a> {
    type Item = (u16, Value<'a>);

    fn next(&mut self) -> Option<Self::Item> {
        self.left = self.left.checked_sub(1)?;
        let property = self.property();
        if property.is_none() {
            self.left = 0;
        }
        property
    }
}

/// What of a stream is still to be read.
#[derive(Clone, Copy)]
struct Cursor<'a>(&'a [u8]);

impl<'a> Cursor<'a> {
    fn take(&mut self, count: usize) -> Option<&'a [u8]> {
        let (taken, rest) = self.0.split_at_checked(count)?;
        self.0 = rest;
        Some(taken)
    }

    fn u8(&mut self) -> Option<u8> {
        self.take(1).map(|byte| byte[0])
    }

    fn u16(&mut self) -> Option<u16> {
        self.take(2)?.try_into().ok().map(u16::from_le_bytes)
    }

    fn u32(&mut self) -> Option<u32> {
        self.take(4)?.try_into().ok().map(u32::from_le_bytes)
    }

    /// Bytes after how many they are.
    fn counted(&mut self) -> Option<&'a [u8]> {
        let count = usize::try_from(self.u32()?).ok()?;
        self.take(count)
    }

    /// [`counted`](Self::counted), padded to a multiple of four.
    fn sized(&mut self) -> Option<&'a [u8]> {
        let bytes = self.counted()?;
        let padding = bytes.len().next_multiple_of(4) - bytes.len();
        self.0 = self.0.get(padding..).unwrap_or_default();
        Some(bytes)
    }

    /// An attribute past its level: its identifier and its data. Its checksum isn't checked: some
    /// writers get it wrong, and what a relay garbled reads as nothing.
    fn attribute(&mut self) -> Option<(u32, &'a [u8])> {
        let id = self.u32()?;
        let data = self.counted()?;
        self.0 = self.0.get(2..).unwrap_or_default();
        Some((id, data))
    }
}

#[cfg(test)]
pub(crate) mod testing;
#[cfg(test)]
mod tests;
