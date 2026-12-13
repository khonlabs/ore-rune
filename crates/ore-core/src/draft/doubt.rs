//! What to ask before a message goes, as Gmail asks: whether to send one that says nothing, and
//! whether to send one whose text speaks of a file attached when none is.

use unicode_segmentation::UnicodeSegmentation;

use super::Draft;

/// Why a message that could go might not be what the person meant to send.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Doubt {
    /// No subject and no text of the person's own.
    Empty,
    /// Its text speaks of a file attached, with `said` the words that do, yet no file is.
    NoFiles { said: String },
}

/// Words that say a file comes with the message, in English, ahead of the next letter.
const ENGLISH: [&str; 5] = ["attached", "attaching", "attachment", "attachments", "enclosed"];

/// "Attach" in Thai, written into words without spaces: แนบมา, ไฟล์แนบ, แนบไฟล์.
const THAI: &str = "แนบ";

/// What follows แนบ where it means close or smooth, not attached: แนบแน่น, แนบเนียน, แนบชิด.
const THAI_NOT: [&str; 3] = ["แน่น", "เนียน", "ชิด"];

impl Draft {
    /// What to ask before it goes, if anything: nothing to say, or files spoken of but not
    /// attached. Lines the person quoted (`>`) don't count: they speak of another message's files.
    pub fn doubt(&self) -> Option<Doubt> {
        let own = &self.text[..self.own_text_end()];
        if self.subject.trim().is_empty() && own.trim().is_empty() && self.enclosure.is_none() {
            return Some(Doubt::Empty);
        }
        if !self.files.is_empty() {
            return None;
        }
        own.lines()
            .filter(|line| !line.trim_start().starts_with('>'))
            .find_map(speaks_of_a_file)
            .map(|said| Doubt::NoFiles { said })
    }
}

/// The words in `line` that speak of a file attached, as written.
fn speaks_of_a_file(line: &str) -> Option<String> {
    let english = line.split_word_bounds().find(|word| ENGLISH.iter().any(|said| word.eq_ignore_ascii_case(said)));
    if let Some(word) = english {
        return Some(word.to_owned());
    }
    line.match_indices(THAI).find_map(|(at, _)| {
        let after = &line[at + THAI.len()..];
        (!THAI_NOT.iter().any(|not| after.starts_with(not))).then(|| THAI.to_owned())
    })
}

#[cfg(test)]
mod tests;
