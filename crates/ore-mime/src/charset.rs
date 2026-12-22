//! Text in whatever charset a message labels it with — or none, or the wrong one.

use encoding_rs::{Encoding, UTF_8, WINDOWS_874, WINDOWS_1252};

/// Labels for US-ASCII. Browsers read them as windows-1252, but in mail they mostly mean "nobody
/// said": 8-bit text labeled ASCII is read as unlabeled text, so raw Thai stays Thai.
const ASCII_LABELS: [&str; 4] = ["us-ascii", "ascii", "ansi_x3.4-1968", "iso646-us"];

/// Labels Java, Windows and older mailers give Thai that browsers know nothing of.
const THAI_LABELS: [&str; 6] = ["cp874", "ms874", "x-windows-874", "tis620", "x-iso-8859-11", "874"];

/// `bytes` as text in the `charset` they are labeled with. Labels are read as browsers read them
/// (WHATWG): every Thai label is windows-874, a superset of TIS-620, and Latin-1 is windows-1252,
/// whose curly quotes and euro sign mail labeled Latin-1 uses. Bytes with no label, an ASCII or
/// unknown one, or bytes not valid in their label's charset read as [`decode_unlabeled`] reads them.
/// Never fails.
pub fn decode(bytes: &[u8], charset: Option<&str>) -> String {
    charset
        .and_then(labeled)
        // UTF-8 that isn't valid is read as unlabeled text, which tries UTF-8 first.
        .filter(|encoding| *encoding != UTF_8)
        .and_then(|encoding| encoding.decode_without_bom_handling_and_without_replacement(bytes))
        .map_or_else(|| decode_unlabeled(bytes), |text| text.into_owned())
}

/// The start of a text cut short anywhere, in the `charset` it is labeled with, read as [`decode`]
/// reads it, less a last character the cut halved: that is left out rather than read as a wrong one
/// or as mojibake. No charset Ore reads spends more than four bytes on a character, so a cut leaves
/// three of one at most.
pub fn decode_start(bytes: &[u8], charset: Option<&str>) -> String {
    let encoding = charset.and_then(labeled).filter(|encoding| *encoding != UTF_8);
    let reads_whole = |start: &[u8]| match encoding {
        Some(encoding) => encoding.decode_without_bom_handling_and_without_replacement(start).is_some(),
        None => std::str::from_utf8(start).is_ok(),
    };
    let start = (0..=bytes.len().min(3)).map(|cut| &bytes[..bytes.len() - cut]).find(|start| reads_whole(start));
    decode(start.unwrap_or(bytes), charset)
}

/// Text whose charset is unknown or wrong. UTF-8 when it is, or when it nearly is: a stray bad byte
/// or a last character cut short becomes U+FFFD and the rest stays readable, instead of the whole
/// text turning to mojibake. Otherwise legacy 8-bit text: Thai (windows-874) when its 8-bit bytes
/// spell Thai, as raw subjects and bodies in older Thai mail do, else windows-1252, as browsers read
/// unlabeled text.
pub fn decode_unlabeled(bytes: &[u8]) -> String {
    if let Ok(text) = std::str::from_utf8(bytes) {
        return text.to_owned();
    }
    if reads_as_utf8(bytes) {
        return String::from_utf8_lossy(bytes).into_owned();
    }
    let legacy = if looks_thai(bytes) { WINDOWS_874 } else { WINDOWS_1252 };
    legacy.decode_without_bom_handling(bytes).0.into_owned()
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

/// Whether bytes that aren't valid UTF-8 are UTF-8 all the same, with a few bad bytes: U+FFFD
/// stands for one non-ASCII character in eight at most (a stray byte), or for the last one alone
/// (cut short). Legacy 8-bit text almost never forms valid sequences, but a bare majority isn't
/// enough: short TIS-620 Thai pairs into valid two-byte ones ("ลากิจ" reads as "�ҡԨ").
pub(crate) fn reads_as_utf8(bytes: &[u8]) -> bool {
    let mut decoded = 0;
    let mut replaced = 0;
    for chunk in bytes.utf8_chunks() {
        decoded += chunk.valid().chars().filter(|c| !c.is_ascii()).count();
        replaced += usize::from(!chunk.invalid().is_empty());
    }
    replaced * 7 <= decoded || (replaced == 1 && decoded > 0 && ends_in_cut_character(bytes))
}

/// Whether the bytes end partway through a UTF-8 character: a lead byte followed by fewer
/// continuation bytes than it announces.
fn ends_in_cut_character(bytes: &[u8]) -> bool {
    let mut continuations = 0;
    for &byte in bytes.iter().rev().take(4) {
        match byte {
            0x80..=0xBF => continuations += 1,
            0xC2..=0xDF => return continuations < 1,
            0xE0..=0xEF => return continuations < 2,
            0xF0..=0xF4 => return continuations < 3,
            _ => return false,
        }
    }
    false
}

/// Whether 8-bit text spells Thai in TIS-620. Every byte that tells it from Western text
/// ([`is_letter`]) has to be one TIS-620 assigns, and almost all of them have to sit where Thai
/// writing puts them:
/// - above and below vowels and tone marks follow a consonant or another mark ("กี้");
/// - a leading vowel comes before a consonant ("เธอ");
/// - every run of them holds a consonant, and a run of consonants alone doesn't touch a Latin letter.
///
/// Accented letters of Western text fall in the same range and break these: "ção" puts a mark (ç)
/// after "a" and a leading vowel (ã) before "o", "Gemäß" has no consonant, and "INFORMAÇÃO" sets
/// "ÇÃ", which read as two consonants, between Latin letters.
pub(crate) fn looks_thai(bytes: &[u8]) -> bool {
    let mut letters = 0;
    let mut misplaced = 0;
    let mut start = 0;
    while start < bytes.len() {
        if !is_letter(bytes[start]) {
            start += 1;
            continue;
        }
        let end = bytes[start..].iter().position(|&byte| !is_letter(byte)).map_or(bytes.len(), |length| start + length);
        let Some(run) = bytes[start..end].iter().map(|&byte| ThaiByte::of(byte)).collect::<Option<Vec<_>>>() else {
            return false;
        };
        letters += run.len();
        let touches_latin = (start > 0 && bytes[start - 1].is_ascii_alphabetic())
            || bytes.get(end).is_some_and(u8::is_ascii_alphabetic);
        let has_consonant = run.contains(&ThaiByte::Consonant);
        let has_vowel_or_mark = run.iter().any(|class| !matches!(class, ThaiByte::Consonant | ThaiByte::Sign));
        if !has_consonant || (touches_latin && !has_vowel_or_mark) {
            misplaced += run.len();
        } else {
            misplaced += (0..run.len()).filter(|&index| !ThaiByte::is_placed(&run, index)).count();
        }
        start = end;
    }
    letters > 0 && misplaced * 8 <= letters
}

/// Whether `byte` tells windows-874 from windows-1252. ASCII doesn't, nor the euro sign, "…", the
/// curly quotes, bullet, dashes and no-break space, which both have at the same bytes.
fn is_letter(byte: u8) -> bool {
    !matches!(byte, 0x00..=0x7F | 0x80 | 0x85 | 0x91..=0x97 | 0xA0)
}

/// What a TIS-620 byte above ASCII is in Thai writing.
#[derive(Clone, Copy, PartialEq, Eq)]
enum ThaiByte {
    /// ก to ฮ, with ฤ and ฦ.
    Consonant,
    /// Above and below vowels, tone and other marks: written on the letter before them.
    Mark,
    /// ะ, า, ำ and ๅ: written after the letter they follow.
    FollowingVowel,
    /// เ, แ, โ, ใ and ไ: written before the consonant they are said after.
    LeadingVowel,
    /// ฯ, ฿, ๆ, digits and other signs, which sit anywhere.
    Sign,
}

impl ThaiByte {
    /// The class of `byte`, or `None` when TIS-620 assigns it nothing.
    fn of(byte: u8) -> Option<Self> {
        Some(match byte {
            0xA1..=0xCE => Self::Consonant,
            0xD1 | 0xD4..=0xDA | 0xE7..=0xEE => Self::Mark,
            0xD0 | 0xD2 | 0xD3 | 0xE5 => Self::FollowingVowel,
            0xE0..=0xE4 => Self::LeadingVowel,
            0xCF | 0xDF | 0xE6 | 0xEF..=0xFB => Self::Sign,
            _ => return None,
        })
    }

    /// Whether the byte at `index` sits where Thai writing puts it, within its run.
    fn is_placed(run: &[Self], index: usize) -> bool {
        match run[index] {
            Self::Mark | Self::FollowingVowel => index > 0 && matches!(run[index - 1], Self::Consonant | Self::Mark),
            Self::LeadingVowel => run.get(index + 1) == Some(&Self::Consonant),
            Self::Consonant | Self::Sign => true,
        }
    }
}

#[cfg(test)]
mod tests;
