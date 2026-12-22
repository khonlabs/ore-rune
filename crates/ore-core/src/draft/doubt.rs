//! What to ask before a message goes: whether to send one larger than the account's service takes,
//! one that says nothing, and, as Gmail asks, one whose text speaks of a file attached when none is.

use std::borrow::Cow;

use unicode_segmentation::UnicodeSegmentation;

use super::Draft;
use crate::Account;
use crate::formatting::Line;
use crate::weight::MessageLimit;

/// Why a message that could go might not be what the person meant to send.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Doubt {
    /// It is larger than the account's service takes in one message, as far as Ore knows, and would
    /// come back. A doubt and not a refusal, as an administrator may let their accounts send more.
    TooLarge(MessageLimit),
    /// No subject and no text of the person's own.
    Empty,
    /// Its text speaks of a file attached, with `said` the words that do, yet no file is.
    NoFiles { said: String },
}

/// Words that say a file comes with the message, in English, ahead of the next letter: "attachement"
/// is how many write it.
const ENGLISH: [&str; 10] = [
    "attach",
    "attaches",
    "attached",
    "attaching",
    "attachment",
    "attachments",
    "attachement",
    "attachements",
    "enclosed",
    "PFA",
];

/// Words ahead of those that say no file does: "no attachment".
const ENGLISH_NOT: [&str; 3] = ["no", "not", "without"];

/// "Attach" in Thai, written into words without spaces: แนบมา, ไฟล์แนบ, แนบไฟล์.
const THAI: &str = "แนบ";

/// What follows แนบ where it means close or smooth, not attached: แนบแน่น, แนบเนียน, แนบชิด, แนบสนิท.
const THAI_NOT: [&str; 4] = ["แน่น", "เนียน", "ชิด", "สนิท"];

/// What stands ahead of แนบ, or of the file it is said of, where none is attached: ไม่มีไฟล์แนบ, ไม่ได้แนบ.
const THAI_NONE: [&str; 2] = ["ไม่มี", "ไม่ได้"];
const THAI_FILE: [&str; 2] = ["ไฟล์", "เอกสาร"];

/// The heading a formal letter in Thai lists what comes with it under.
const THAI_ENCLOSED: &str = "สิ่งที่ส่งมาด้วย";

impl Draft {
    /// What to ask before it goes from `account`, if anything: more than its service takes, nothing
    /// to say, or files spoken of but not attached. A picture set among the words is a file as well.
    /// Lines the person quoted don't count: they speak of another message's files.
    pub fn doubt(&self, account: &Account) -> Option<Doubt> {
        if let Some(limit) = self.past_limit(account) {
            return Some(Doubt::TooLarge(limit));
        }
        let own = &self.text[..self.own_text_end()];
        if self.subject.trim().is_empty() && own.trim().is_empty() && self.enclosure.is_none() {
            return Some(Doubt::Empty);
        }
        if !self.files.is_empty() || self.pictures_set() > 0 {
            return None;
        }
        own.split('\n')
            .enumerate()
            .filter(|(index, line)| self.formatting.line(*index) != Line::Quote && !line.trim_start().starts_with('>'))
            .find_map(|(_, line)| speaks_of_a_file(line))
            .map(|said| Doubt::NoFiles { said })
    }
}

/// The words in `line` that speak of a file attached, as written.
fn speaks_of_a_file(line: &str) -> Option<String> {
    in_english(line).or_else(|| in_thai(line)).map(str::to_owned)
}

fn in_english(line: &str) -> Option<&str> {
    let one_of = |words: &[&str], word: &str| words.iter().any(|said| word.eq_ignore_ascii_case(said));
    let mut before = "";
    line.unicode_words().find(|word| {
        let none = one_of(&ENGLISH_NOT, std::mem::replace(&mut before, word));
        !none && one_of(&ENGLISH, word)
    })
}

fn in_thai(line: &str) -> Option<&'static str> {
    // เ typed twice looks the same as แ.
    let line = if line.contains("เเ") { Cow::Owned(line.replace("เเ", "แ")) } else { Cow::Borrowed(line) };
    if line.contains(THAI_ENCLOSED) {
        return Some(THAI_ENCLOSED);
    }
    let attached = line.match_indices(THAI).any(|(at, _)| {
        let (before, after) = (line[..at].trim_end(), &line[at + THAI.len()..]);
        let before = THAI_FILE.iter().find_map(|file| before.strip_suffix(file)).unwrap_or(before).trim_end();
        !THAI_NOT.iter().any(|not| after.starts_with(not)) && !THAI_NONE.iter().any(|none| before.ends_with(none))
    });
    attached.then_some(THAI)
}

#[cfg(test)]
mod tests;
