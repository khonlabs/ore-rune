//! How an attached file is named: twice, as mail apps today write it (Thunderbird word for word),
//! since what reads it differs.
//!
//! `Content-Disposition`'s `filename` is the name's own place, and where it is beyond plain ASCII
//! it goes as RFC 2231 has it, which every app of today reads. `Content-Type`'s `name` is where
//! Outlook and older apps look when they can't read that, and there it goes in encoded words, which
//! no standard has in a parameter and every one of them reads. A name goes in one piece for as long
//! as a line may be: Outlook shows one cut into RFC 2231's sections as “Untitled attachment”.

use icu_normalizer::ComposingNormalizerBorrowed;
use ore_core::single_line;

use crate::encoded_word::{self, MAX_UNENCODED_LEN};

/// `name` as a file is sent under it: on one line, its letters composed (NFC: macOS takes them
/// apart, and Windows shows them so), and never empty. A slash or a backslash, which one system has in
/// names and another between folders, becomes `-`: what is before it would be cut off there.
pub(super) fn cleaned(name: &str) -> String {
    let single = single_line(name).replace(['/', '\\'], "-");
    let composed = ComposingNormalizerBorrowed::new_nfc().normalize(&single);
    match composed.trim() {
        "" => "attachment".to_owned(),
        name => name.to_owned(),
    }
}

/// `name`, [`cleaned`], as `Content-Type`'s `name` parameter.
pub(super) fn name(name: &str) -> String {
    if is_plain(name) { format!("name=\"{name}\"") } else { format!("name=\"{}\"", encoded_word::encode(name)) }
}

/// `name`, [`cleaned`], as `Content-Disposition`'s `filename` parameter.
pub(super) fn filename(name: &str) -> String {
    if is_plain(name) {
        return format!("filename=\"{name}\"");
    }
    let mut sections = vec![String::new()];
    for letter in name.chars() {
        let escaped = escaped(letter);
        match sections.last_mut() {
            // A letter is never cut in two: some apps decode each section on its own.
            Some(section) if section.len() + escaped.len() <= MAX_UNENCODED_LEN => section.push_str(&escaped),
            _ => sections.push(escaped),
        }
    }
    if let [whole] = sections.as_slice() {
        return format!("filename*=UTF-8''{whole}");
    }
    let sections = sections.iter().enumerate().map(|(index, section)| match index {
        0 => format!("filename*0*=UTF-8''{section}"),
        _ => format!("filename*{index}*={section}"),
    });
    sections.collect::<Vec<_>>().join(";\r\n ")
}

/// Whether `name` reads the same between quotes everywhere: a quote or a backslash there is escaped
/// by some apps and read as it stands by others, and what looks like an encoded word is decoded.
fn is_plain(name: &str) -> bool {
    name.len() <= MAX_UNENCODED_LEN
        && name.bytes().all(|byte| (b' '..=b'~').contains(&byte) && byte != b'"' && byte != b'\\')
        && !encoded_word::looks_encoded(name)
}

/// `letter` as RFC 2231 writes it: its UTF-8 bytes as `%XX`, unless it can stand as it is.
fn escaped(letter: char) -> String {
    if letter.is_ascii_alphanumeric() || matches!(letter, '-' | '.' | '_' | '~') {
        return letter.to_string();
    }
    letter.encode_utf8(&mut [0; 4]).bytes().map(|byte| format!("%{byte:02X}")).collect()
}

#[cfg(test)]
mod tests;
