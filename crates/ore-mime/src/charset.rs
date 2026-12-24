//! Text in whatever charset a message labels it with — or none, or the wrong one.

use std::borrow::Cow;

use encoding_rs::{Encoding, ISO_2022_JP, UTF_8, WINDOWS_874, WINDOWS_1252};
use ore_core::charset::{decode_latin, decode_unlabeled};

/// Labels for US-ASCII. Browsers read them as windows-1252, but in mail they mostly mean "nobody
/// said": 8-bit text labeled ASCII is read as unlabeled text, so raw Thai stays Thai.
const ASCII_LABELS: [&str; 4] = ["us-ascii", "ascii", "ansi_x3.4-1968", "iso646-us"];

/// Labels Java, Windows and older mailers give Thai that browsers know nothing of.
const THAI_LABELS: [&str; 6] = ["cp874", "ms874", "x-windows-874", "tis620", "x-iso-8859-11", "874"];

/// `bytes` as text in the `charset` they are labeled with. Labels are read as browsers read them
/// (WHATWG): every Thai label is windows-874, a superset of TIS-620, and Latin-1 is windows-1252,
/// whose curly quotes and euro sign mail labeled Latin-1 uses, unless the text is plainly something
/// else ([`decode_latin`]). A few letters the label's charset doesn't have become U+FFFD. Bytes with
/// no label, an ASCII or unknown one, a byte order mark, which says more than any label, or bytes
/// that aren't text in their label's charset read as [`decode_unlabeled`] reads them. Never fails.
pub fn decode(bytes: &[u8], charset: Option<&str>) -> String {
    let Some(encoding) = legacy_of(bytes, charset) else { return decode_unlabeled(bytes) };
    if encoding == WINDOWS_1252 {
        return decode_latin(bytes);
    }
    let written = without_idle_switches(encoding, bytes);
    let (text, bad) = encoding.decode_without_bom_handling(&written);
    let is_its_own = || {
        if bytes.is_ascii() {
            // Written in the bytes of ASCII, as which none of it reads.
            return encoding == ISO_2022_JP;
        }
        // Nothing is UTF-8 by chance.
        std::str::from_utf8(bytes).is_err() && is_mostly_read(&text)
    };
    if !bad || is_its_own() { text.into_owned() } else { decode_unlabeled(bytes) }
}

/// Whether U+FFFD stands for one letter in eight at most of those beyond ASCII, as in what
/// [`decode_unlabeled`] takes for UTF-8.
fn is_mostly_read(text: &str) -> bool {
    let beyond_ascii = text.chars().filter(|c| !c.is_ascii()).count();
    text.matches('\u{FFFD}').count() * 8 <= beyond_ascii
}

/// `bytes` in ISO-2022-JP without the switches to a set nothing is written in, as encoded words
/// joined have between them, each ending in ASCII and starting anew: a browser's decoder takes one for
/// an error. Any other charset's as they are.
fn without_idle_switches<'b>(encoding: &'static Encoding, bytes: &'b [u8]) -> Cow<'b, [u8]> {
    const ESCAPE: u8 = 0x1B;
    if encoding != ISO_2022_JP {
        return Cow::Borrowed(bytes);
    }
    let mut written = Vec::with_capacity(bytes.len());
    let mut rest = bytes;
    while let Some((&byte, after)) = rest.split_first() {
        // A switch is three bytes long.
        if byte == ESCAPE && rest.get(3) == Some(&ESCAPE) {
            rest = &rest[3..];
        } else {
            written.push(byte);
            rest = after;
        }
    }
    Cow::Owned(written)
}

/// The start of a text cut short anywhere, in the `charset` it is labeled with, read as [`decode`]
/// reads it, less a last character the cut halved: that is left out rather than read as a wrong one
/// or as mojibake. No charset Ore reads spends more than four bytes on a character, so a cut leaves
/// three of one at most.
pub fn decode_start(bytes: &[u8], charset: Option<&str>) -> String {
    // Text said to be Latin-1 may be UTF-8, and any byte of it is a letter of its own when it isn't.
    let encoding = legacy_of(bytes, charset).filter(|encoding| *encoding != WINDOWS_1252);
    let reads_whole = |start: &[u8]| match encoding {
        Some(encoding) => !encoding.decode_without_bom_handling(&without_idle_switches(encoding, start)).1,
        None => std::str::from_utf8(start).is_ok(),
    };
    let start = (0..=bytes.len().min(3)).map(|cut| &bytes[..bytes.len() - cut]).find(|start| reads_whole(start));
    decode(start.unwrap_or(bytes), charset)
}

/// The charset to read `bytes` in when it is the one they are labeled with, or `None` for what
/// [`decode_unlabeled`] makes of them: UTF-8 too, which it tries first.
fn legacy_of(bytes: &[u8], charset: Option<&str>) -> Option<&'static Encoding> {
    charset.and_then(labeled).filter(|encoding| *encoding != UTF_8 && Encoding::for_bom(bytes).is_none())
}

/// The encoding a label names, or `None` for ASCII and unknown labels.
fn labeled(label: &str) -> Option<&'static Encoding> {
    let label = label.trim_matches(|c| matches!(c, '"' | '\'' | ' ' | '\t'));
    if ASCII_LABELS.iter().any(|ascii| ascii.eq_ignore_ascii_case(label)) {
        return None;
    }
    if THAI_LABELS.iter().any(|thai| thai.eq_ignore_ascii_case(label)) {
        return Some(WINDOWS_874);
    }
    Encoding::for_label(label.as_bytes())
}

#[cfg(test)]
mod tests;
