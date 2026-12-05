//! RFC 2047 encoded-words, `=?charset?B|Q?text?=`: non-ASCII text in header fields.

use std::borrow::Cow;

use unicode_segmentation::UnicodeSegmentation as _;

use crate::charset;
use crate::transfer::{self, QpMode};

/// Longest header value sent as it is. Leaves room for the field name (and, for addresses, the
/// `<addr-spec>`) inside the 998-octet line limit of RFC 5322 §2.1.1; anything longer goes out as
/// encoded-words, which fold.
pub const MAX_UNENCODED_LEN: usize = 900;

/// UTF-8 payload per encoded-word: 39 bytes are 52 base64 characters, 64 with `=?UTF-8?B?` and
/// `?=`. Under the 75 characters a word may take, and with a field name such as "Subject: " in
/// front, under the 76 RFC 2047 §2 allows a line that holds one.
const MAX_WORD_BYTES: usize = 39;

/// `value` with every encoded-word decoded. Whitespace between two adjacent encoded-words is not
/// part of the text, and adjacent words in the same charset are joined as bytes first, so a
/// character split across two words still decodes.
///
/// Linear in the length of `value`, however many unclosed `=?` it holds: each scan for the end of
/// an encoded text is reused by the probes that start inside it.
pub fn decode(value: &str) -> Cow<'_, str> {
    if !value.contains("=?") {
        return Cow::Borrowed(value);
    }
    let bytes = value.as_bytes();
    let mut out = String::with_capacity(value.len());
    let mut pending = Pending::default();
    let mut scan = None;
    // Where the text not yet copied to `out` starts.
    let mut copied = 0;
    let mut index = 0;
    while index < bytes.len() {
        let Some(word) = Word::at(bytes, index, &mut scan) else {
            index += 1;
            continue;
        };
        // Text between two encoded-words that is only whitespace goes; anything else is kept.
        let between = &value[copied..index];
        if pending.charset.is_none() || !between.bytes().all(|b| b.is_ascii_whitespace()) {
            pending.flush(&mut out);
            out.push_str(between);
        }
        pending.push(word.charset, &word.bytes, &mut out);
        index = word.end;
        copied = index;
    }
    pending.flush(&mut out);
    out.push_str(&value[copied..]);
    Cow::Owned(out)
}

/// `value` as encoded-words when it can't go out as it is: when it isn't printable ASCII, is too
/// long to send on one line, or holds text a reader would take for an encoded-word and decode.
pub fn encode_if_needed(value: &str) -> Cow<'_, str> {
    let printable = value.bytes().all(|b| (0x20..0x7F).contains(&b));
    if printable && value.len() <= MAX_UNENCODED_LEN && !looks_encoded(value) {
        Cow::Borrowed(value)
    } else {
        Cow::Owned(encode(value))
    }
}

/// `value` as folded UTF-8 base64 encoded-words, split between characters. A character too large
/// for one word (a letter with hundreds of combining marks) is split between scalars instead, which
/// RFC 2047 §5 allows because no UTF-8 sequence is cut.
pub fn encode(value: &str) -> String {
    let mut words: Vec<String> = Vec::new();
    let mut chunk = String::new();
    let mut add = |piece: &str| {
        if chunk.len() + piece.len() > MAX_WORD_BYTES && !chunk.is_empty() {
            words.push(word(&chunk));
            chunk.clear();
        }
        chunk.push_str(piece);
    };
    for character in value.graphemes(true) {
        if character.len() <= MAX_WORD_BYTES {
            add(character);
        } else {
            let mut buffer = [0; 4];
            character.chars().for_each(|c| add(c.encode_utf8(&mut buffer)));
        }
    }
    if !chunk.is_empty() {
        words.push(word(&chunk));
    }
    words.join("\r\n ")
}

fn word(text: &str) -> String {
    format!("=?UTF-8?B?{}?=", transfer::encode_base64(text.as_bytes()))
}

/// "=?" with a "?=" after it, as an encoded-word starts and ends.
pub(crate) fn looks_encoded(value: &str) -> bool {
    value.find("=?").is_some_and(|start| value[start + 2..].contains("?="))
}

/// Decoded bytes of adjacent words in one charset, not yet turned into text.
#[derive(Default)]
struct Pending<'v> {
    charset: Option<&'v str>,
    bytes: Vec<u8>,
}

impl<'v> Pending<'v> {
    fn push(&mut self, charset: &'v str, bytes: &[u8], out: &mut String) {
        if self.charset.is_some_and(|pending| !pending.eq_ignore_ascii_case(charset)) {
            self.flush(out);
        }
        self.charset = Some(charset);
        self.bytes.extend_from_slice(bytes);
    }

    fn flush(&mut self, out: &mut String) {
        if let Some(charset) = self.charset.take() {
            out.push_str(&charset::decode(&self.bytes, Some(charset)));
            self.bytes.clear();
        }
    }
}

/// One encoded-word, decoded to bytes.
struct Word<'v> {
    /// Without an RFC 2231 `*language` suffix.
    charset: &'v str,
    bytes: Vec<u8>,
    /// The index just past its `?=`.
    end: usize,
}

/// Where the first `?=` or whitespace at or after `start` is: an encoded text runs to its `?=`, and
/// never holds whitespace.
#[derive(Clone, Copy)]
struct TextScan {
    start: usize,
    end: usize,
    /// `end` is the `?` of a `?=`. Otherwise it is whitespace or the end of the input, and no
    /// encoded text starting between `start` and `end` closes.
    closes: bool,
}

impl<'v> Word<'v> {
    /// The encoded-word starting at `start`, if one does.
    fn at(bytes: &'v [u8], start: usize, scan: &mut Option<TextScan>) -> Option<Self> {
        let rest = bytes.get(start..)?;
        let after_prefix = rest.strip_prefix(b"=?")?;
        // charset[*language] runs to the next "?": at the latest the one of the next "=?", so the
        // charset scans of successive probes never overlap.
        let charset_len = after_prefix.iter().position(|&b| b == b'?' || b.is_ascii_whitespace())?;
        let charset_start = start + 2;
        let charset_end = charset_start + charset_len;
        let (encoding, rest) = match after_prefix.get(charset_len..)? {
            [b'?', encoding, b'?', ..] => (encoding.to_ascii_uppercase(), charset_end + 3),
            _ => return None,
        };
        if encoding != b'B' && encoding != b'Q' {
            return None;
        }
        // Reuse the last scan while this text starts inside it: nothing between its start and its
        // end ends a text, so its end is this text's end too.
        let text_start = rest;
        let current = match *scan {
            Some(previous) if previous.start <= text_start && text_start <= previous.end => previous,
            _ => *scan.insert(TextScan::from(bytes, text_start)),
        };
        if !current.closes {
            return None;
        }
        let text = &bytes[text_start..current.end];
        let decoded = if encoding == b'B' {
            transfer::decode_base64(text)
        } else {
            transfer::decode_quoted_printable(text, QpMode::Header)
        };
        // The value is a `str` and every byte the scan stopped at is ASCII, so these are char boundaries.
        let label = std::str::from_utf8(&bytes[charset_start..charset_end]).ok()?;
        let charset = label.split_once('*').map_or(label, |(charset, _language)| charset);
        Some(Self { charset, bytes: decoded, end: current.end + 2 })
    }
}

impl TextScan {
    fn from(bytes: &[u8], start: usize) -> Self {
        let mut index = start;
        while index < bytes.len() {
            match bytes[index] {
                b' ' | b'\t' | b'\r' | b'\n' => return Self { start, end: index, closes: false },
                b'?' if bytes.get(index + 1) == Some(&b'=') => return Self { start, end: index, closes: true },
                _ => index += 1,
            }
        }
        Self { start, end: bytes.len(), closes: false }
    }
}

#[cfg(test)]
mod tests;
