//! HTML character references (`&amp;`, `&#x21;`), decoded in one pass.

use std::borrow::Cow;

use html5ever::data::NAMED_ENTITIES;

/// The longest name of a character, in bytes: `CounterClockwiseContourIntegral`.
const LONGEST_NAME: usize = 31;

/// `text` with its character references decoded: numeric ones (`&#33;`, `&#x21;`) and the names HTML
/// gives characters (`&eacute;`, `&commat;`). A reference is decoded only when written in full, with
/// its `;`; a number that is no character's is dropped. Every `&` is looked at once.
pub fn decode(text: &str) -> Cow<'_, str> {
    match decode_bytes(text.as_bytes()) {
        Cow::Borrowed(_) => Cow::Borrowed(text),
        // Only whole UTF-8 sequences are written: what is copied is cut at ASCII bytes.
        Cow::Owned(bytes) => Cow::Owned(
            String::from_utf8(bytes).unwrap_or_else(|error| String::from_utf8_lossy(error.as_bytes()).into_owned()),
        ),
    }
}

/// [`decode`] over UTF-8 bytes; borrowed when there is nothing to decode.
pub(crate) fn decode_bytes(bytes: &[u8]) -> Cow<'_, [u8]> {
    let mut out: Option<Vec<u8>> = None;
    let mut copied = 0;
    let mut from = 0;
    while let Some(offset) = memchr::memchr(b'&', &bytes[from..]) {
        let ampersand = from + offset;
        from = ampersand + 1;
        let Some((named, end)) = reference_at(bytes, ampersand) else { continue };
        let out = out.get_or_insert_with(|| Vec::with_capacity(bytes.len()));
        out.extend_from_slice(&bytes[copied..ampersand]);
        for character in named.into_iter().flatten() {
            out.extend_from_slice(character.encode_utf8(&mut [0; 4]).as_bytes());
        }
        copied = end;
        from = end;
    }
    match out {
        Some(mut out) => {
            out.extend_from_slice(&bytes[copied..]);
            Cow::Owned(out)
        }
        None => Cow::Borrowed(bytes),
    }
}

/// The characters the reference starting with the `&` at `start` stands for, at most two and none
/// for a number that is no character's, and the index just past its `;`. `None` when no whole
/// reference starts there.
fn reference_at(bytes: &[u8], start: usize) -> Option<([Option<char>; 2], usize)> {
    let mut index = start + 1;
    if bytes.get(index) == Some(&b'#') {
        index += 1;
        let hex = bytes.get(index).is_some_and(|b| b.eq_ignore_ascii_case(&b'x'));
        if hex {
            index += 1;
        }
        let radix = if hex { 16 } else { 10 };
        let digits_start = index;
        let mut value: u32 = 0;
        while let Some(digit) = bytes.get(index).and_then(|&b| char::from(b).to_digit(radix)) {
            // Past U+10FFFF is no character: stop growing, so the value can't overflow.
            if value <= 0x10_FFFF {
                value = value * radix + digit;
            }
            index += 1;
        }
        if index == digits_start || bytes.get(index) != Some(&b';') {
            return None;
        }
        return Some(([character(value), None], index + 1));
    }
    let name_start = index;
    while index - name_start < LONGEST_NAME && bytes.get(index).is_some_and(u8::is_ascii_alphanumeric) {
        index += 1;
    }
    if index == name_start || bytes.get(index) != Some(&b';') {
        return None;
    }
    let end = index + 1;
    // ASCII letters and digits only, so always UTF-8.
    let name = std::str::from_utf8(&bytes[name_start..end]).ok()?;
    // Names are case-sensitive (`&Eacute;` is É, `&eacute;` é); ones written in capitals besides
    // (`&NBSP;`) read as their lowercase.
    let named = NAMED_ENTITIES.get(name).or_else(|| NAMED_ENTITIES.get(&*name.to_ascii_lowercase()));
    let &(first, second) = named?;
    Some(([first, second].map(character), end))
}

/// The character `code` is: `None` for zero and what is none.
fn character(code: u32) -> Option<char> {
    char::from_u32(code).filter(|&c| c != '\0')
}
