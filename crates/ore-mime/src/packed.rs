//! Parts of a message packed in a format of their own, opened where they stand: the files Outlook
//! puts in `winmail.dat` ([`tnef`]) and the message inside an opaque signature ([`cms`]). Opened,
//! one is a multipart of what it held, so what it held reads as any other part does.
//!
//! No server looks inside them, so only a message read whole has these parts. Their ids say so:
//! `2-1` is the first thing inside part `2`, which no server's numbering has. A container is opened
//! once, whatever else it holds, so the work stays linear in the message.

use std::borrow::Cow;

use ore_core::file_risk;

use crate::headers::{Field, Headers, Params};
use crate::layout::Layout;
use crate::part::{MAX_PARTS, Part, parse_inside};
use crate::{cms, tnef};

/// What a part is packed in.
#[derive(Clone, Copy)]
enum Format {
    Tnef,
    Signature,
}

impl Format {
    /// The format `part` says it is in, by its type or, where that says nothing, its name.
    fn of(part: &Part<'_>) -> Option<Self> {
        match part.mime_type() {
            "application/ms-tnef" | "application/vnd.ms-tnef" => Some(Self::Tnef),
            "application/pkcs7-mime" | "application/x-pkcs7-mime" => Some(Self::Signature),
            "application/octet-stream" => match part.sent_filename()?.to_ascii_lowercase().as_str() {
                "winmail.dat" => Some(Self::Tnef),
                "smime.p7m" => Some(Self::Signature),
                _ => None,
            },
            _ => None,
        }
    }
}

/// Opens the parts of `root`, a whole message, that are packed. One that can't be read stays as it
/// is: a file.
pub(crate) fn unpack(root: &mut Part<'_>) {
    if !root.leaves().into_iter().any(|leaf| Format::of(leaf).is_some()) {
        return;
    }
    let mut unpacking = Unpacking {
        has_words: Layout::new(&root.outline()).text_parts().next().is_some(),
        room: MAX_PARTS.saturating_sub(root.count()),
    };
    unpacking.open(root);
}

struct Unpacking {
    /// Whether the message says anything outside what is packed.
    has_words: bool,
    /// How many more parts may be kept.
    room: usize,
}

impl Unpacking {
    fn open(&mut self, part: &mut Part<'_>) {
        part.children.iter_mut().for_each(|child| self.open(child));
        let inside = match Format::of(part) {
            Some(Format::Tnef) => self.open_tnef(part),
            Some(Format::Signature) => self.open_signature(part),
            None => return,
        };
        let Some(inside) = inside else { return };
        let packed = part.clone();
        part.content_type = Params::parse("multipart/mixed");
        part.disposition = None;
        part.body = Cow::default();
        part.children = inside.parts;
        if inside.keeps_packed {
            part.children.push(packed);
        }
    }

    /// The files in `part`, and its words when the message has no others.
    fn open_tnef(&mut self, part: &Part<'_>) -> Option<Inside> {
        let data = part.decoded();
        let tnef::Contents { files, words, leaves_out } = tnef::read(&data)?;
        let words = words.filter(|_| !self.has_words);
        let keeps_packed = leaves_out || words == Some(tnef::Words::Rich) || files.len() > self.room;
        let said = |mime_type, text: String| made(format!("{}-0", part.part_id()), mime_type, text.into_bytes());
        let words = match words {
            Some(tnef::Words::Html(html)) => Some(said("text/html; charset=utf-8", html)),
            Some(tnef::Words::Plain(text)) => Some(said("text/plain; charset=utf-8", text)),
            Some(tnef::Words::Rich) | None => None,
        };
        let files = files.into_iter().take(self.room).zip(1..);
        let files = files.map(|(file, nth)| file_of(format!("{}-{nth}", part.part_id()), file));
        let parts: Vec<Part<'static>> = words.into_iter().chain(files).collect();
        self.room = self.room.saturating_sub(parts.len());
        Some(Inside { parts, keeps_packed })
    }

    /// The message signed in `part`, which is listed still: like a signature that stands beside its
    /// message, it is all that says the message is signed.
    fn open_signature(&mut self, part: &Part<'_>) -> Option<Inside> {
        let message = cms::signed_message(&part.decoded())?;
        let message = parse_inside(&message, format!("{}-1", part.part_id()), &mut self.room);
        Some(Inside { parts: vec![message], keeps_packed: true })
    }
}

/// What a packed part held.
struct Inside {
    parts: Vec<Part<'static>>,
    /// Whether the packed part is still a file of its own beside them.
    keeps_packed: bool,
}

fn made(id: String, content_type: &str, body: Vec<u8>) -> Part<'static> {
    Part {
        id,
        headers: Headers::default(),
        content_type: Params::parse(content_type),
        disposition: None,
        body: Cow::Owned(body),
        children: Vec::new(),
    }
}

fn file_of(id: String, file: tnef::File<'_>) -> Part<'static> {
    let name = file.name.unwrap_or_default();
    let mime_type = file.mime_type.filter(|mime_type| !mime_type.to_ascii_lowercase().starts_with("multipart/"));
    let content_id = file.content_id.map(|id| Field { name: "Content-ID".to_owned(), value: id });
    Part {
        headers: content_id.into_iter().collect(),
        disposition: Some(Params::from_attributes("attachment".to_owned(), [("filename".to_owned(), name.clone())])),
        ..made(id, mime_type.as_deref().unwrap_or(file_risk::mime_type(&name)), file.data.to_vec())
    }
}

#[cfg(test)]
mod tests;
