//! Text nobody says the charset of: a header, a body or a file from anyone at all. One guess for all
//! of them.

use encoding_rs::{Encoding, WINDOWS_874, WINDOWS_1252};

/// `bytes` as text. What their byte order mark says, without it. Otherwise UTF-8 when it is, or
/// when it nearly is: a stray bad byte or a last character cut short becomes U+FFFD and the rest
/// stays readable, instead of the whole text turning to mojibake. Otherwise legacy 8-bit text: Thai
/// (windows-874) when its 8-bit bytes spell Thai, as raw subjects and bodies in older Thai mail and
/// what Excel saves as CSV on a Thai Windows do, else windows-1252, as browsers read unlabeled text.
pub fn decode_unlabeled(bytes: &[u8]) -> String {
    if let Some((encoding, mark)) = Encoding::for_bom(bytes) {
        return encoding.decode_without_bom_handling(&bytes[mark..]).0.into_owned();
    }
    if let Ok(text) = std::str::from_utf8(bytes) {
        return text.to_owned();
    }
    if reads_as_utf8(bytes) {
        return String::from_utf8_lossy(bytes).into_owned();
    }
    decode_legacy(bytes, Thai::in_text(bytes).is_likely())
}

/// `bytes` said to be Latin-1 (or windows-1252), as mailers say of whatever they were given: as
/// UTF-8 when it is, and as Thai when it can't be anything else, as mail from older Thai mailers is.
pub fn decode_latin(bytes: &[u8]) -> String {
    match std::str::from_utf8(bytes) {
        Ok(text) => text.to_owned(),
        Err(_) => decode_legacy(bytes, Thai::in_text(bytes).is_certain()),
    }
}

fn decode_legacy(bytes: &[u8], thai: bool) -> String {
    let encoding = if thai { WINDOWS_874 } else { WINDOWS_1252 };
    encoding.decode_without_bom_handling(bytes).0.into_owned()
}

/// Whether bytes that aren't valid UTF-8 are UTF-8 all the same, with a few bad bytes: U+FFFD
/// stands for one non-ASCII character in eight at most (a stray byte), or for the last one alone
/// (cut short). Legacy 8-bit text almost never forms valid sequences, but a bare majority isn't
/// enough: short TIS-620 Thai pairs into valid two-byte ones ("ลากิจ" reads as "�ҡԨ").
fn reads_as_utf8(bytes: &[u8]) -> bool {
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

/// How 8-bit text spells Thai in TIS-620. Every byte that tells it from Western text
/// ([`is_letter`]) has to be one TIS-620 assigns, and almost all of them have to sit where Thai
/// writing puts them:
/// - above and below vowels and tone marks follow a consonant or another mark ("กี้");
/// - a leading vowel comes before a consonant ("เธอ");
/// - every run of them holds a consonant, and a run of consonants alone doesn't touch a Latin letter.
///
/// Accented letters of Western text fall in the same range and break these: "ção" puts a mark (ç)
/// after "a" and a leading vowel (ã) before "o", "Gemäß" has no consonant, and "INFORMAÇÃO" sets
/// "ÇÃ", which read as two consonants, between Latin letters. Its signs ("©", "25°", "«") don't, but
/// stand alone.
#[derive(Default)]
struct Thai {
    letters: usize,
    misplaced: usize,
    /// The most letters in a row.
    longest: usize,
    /// How many of them are vowels and marks.
    vowels: usize,
}

impl Thai {
    /// What `bytes` spell: nothing, when TIS-620 doesn't assign one of them.
    fn in_text(bytes: &[u8]) -> Self {
        let mut thai = Self::default();
        let mut start = 0;
        while start < bytes.len() {
            if !is_letter(bytes[start]) {
                start += 1;
                continue;
            }
            let end =
                bytes[start..].iter().position(|&byte| !is_letter(byte)).map_or(bytes.len(), |length| start + length);
            let Some(run) = bytes[start..end].iter().map(|&byte| ThaiByte::of(byte)).collect::<Option<Vec<_>>>() else {
                return Self::default();
            };
            let touches_latin = (start > 0 && bytes[start - 1].is_ascii_alphabetic())
                || bytes.get(end).is_some_and(u8::is_ascii_alphabetic);
            let has_consonant = run.contains(&ThaiByte::Consonant);
            let vowels = run.iter().filter(|class| !matches!(class, ThaiByte::Consonant | ThaiByte::Sign)).count();
            thai.misplaced += if !has_consonant || (touches_latin && vowels == 0) {
                run.len()
            } else {
                (0..run.len()).filter(|&index| !ThaiByte::is_placed(&run, index)).count()
            };
            thai.letters += run.len();
            thai.longest = thai.longest.max(run.len());
            thai.vowels += vowels;
            start = end;
        }
        thai
    }

    /// Whether text nobody says the charset of is Thai.
    fn is_likely(&self) -> bool {
        self.longest > 1 && self.misplaced * 8 <= self.letters
    }

    /// Whether text said to be Western is Thai all the same: it has vowels where Thai puts them.
    fn is_certain(&self) -> bool {
        self.is_likely() && self.vowels > 1
    }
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
