//! Text in whatever charset a message labels it with — or none, or the wrong one.

use encoding_rs::{Encoding, UTF_8, WINDOWS_874};
use ore_core::charset::decode_unlabeled;

/// Labels for US-ASCII. Browsers read them as windows-1252, but in mail they mostly mean "nobody
/// said": 8-bit text labeled ASCII is read as unlabeled text, so raw Thai stays Thai.
const ASCII_LABELS: [&str; 4] = ["us-ascii", "ascii", "ansi_x3.4-1968", "iso646-us"];

/// Labels Java, Windows and older mailers give Thai that browsers know nothing of.
const THAI_LABELS: [&str; 6] = ["cp874", "ms874", "x-windows-874", "tis620", "x-iso-8859-11", "874"];

/// `bytes` as text in the `charset` they are labeled with. Labels are read as browsers read them
/// (WHATWG): every Thai label is windows-874, a superset of TIS-620, and Latin-1 is windows-1252,
/// whose curly quotes and euro sign mail labeled Latin-1 uses. Bytes with no label, an ASCII or
/// unknown one, a byte order mark, which says more than any label, or bytes not valid in their
/// label's charset read as [`decode_unlabeled`] reads them. Never fails.
pub fn decode(bytes: &[u8], charset: Option<&str>) -> String {
    legacy_of(bytes, charset)
        .and_then(|encoding| encoding.decode_without_bom_handling_and_without_replacement(bytes))
        .map_or_else(|| decode_unlabeled(bytes), |text| text.into_owned())
}

/// The start of a text cut short anywhere, in the `charset` it is labeled with, read as [`decode`]
/// reads it, less a last character the cut halved: that is left out rather than read as a wrong one
/// or as mojibake. No charset Ore reads spends more than four bytes on a character, so a cut leaves
/// three of one at most.
pub fn decode_start(bytes: &[u8], charset: Option<&str>) -> String {
    let encoding = legacy_of(bytes, charset);
    let reads_whole = |start: &[u8]| match encoding {
        Some(encoding) => encoding.decode_without_bom_handling_and_without_replacement(start).is_some(),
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
