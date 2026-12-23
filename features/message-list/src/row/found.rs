//! Why a search found a row's message, as the row shows it: the words in bold wherever they stand
//! in it. The row's last line is where the body has them, once the excerpt is cut, in place of the
//! preview; or, for words the row shows nowhere else, the file they are the name of.

use ore_core::search::{Folded, Needle, excerpt};
use ore_core::{Attachment, Message};

use crate::excerpts::{Excerpts, Round};
use crate::search::Marks;

/// What a search found in a row's message.
pub(super) struct Found<'a> {
    pub(super) marks: &'a Marks,
    pub(super) line: Line<'a>,
}

/// What a result's last line shows.
pub(super) enum Line<'a> {
    /// What the message says: its preview, or the excerpt where it has the words.
    Says(&'a str),
    /// A file, by its name from a little before the first of the words in it.
    File { file: &'a Attachment, name: String },
}

impl<'a> Found<'a> {
    /// What the search marking `marks` found in `message`, whose row says `sender` wrote it.
    pub(super) fn new(message: &'a Message, sender: &str, marks: &'a Marks, excerpts: &'a Excerpts) -> Self {
        let says = match excerpts.get(&marks.body, message.id) {
            // Whether the body has the words is yet to come: a file named now could give way to it.
            Round::Coming => return Self { marks, line: Line::Says(&message.preview) },
            Round::Words(excerpt) => excerpt,
            Round::Nothing => &message.preview,
        };
        let shown = [(&marks.sender, sender), (&marks.subject, &message.subject), (&marks.body, says)]
            .map(|(words, line)| (words, Folded::new(line)));
        let unshown = |word: &&Needle| !shown.iter().any(|(words, line)| words.contains(word) && line.contains(word));
        let unshown: Vec<&Needle> = marks.files.iter().filter(unshown).collect();
        let named = |file: &&Attachment| {
            let name = Folded::new(&file.name);
            unshown.iter().any(|word| name.contains(word))
        };
        let named = message.files().find(named);
        let line = named.and_then(|file| excerpt(&marks.files, &file.name).map(|name| Line::File { file, name }));
        Self { marks, line: line.unwrap_or(Line::Says(says)) }
    }
}

#[cfg(test)]
mod tests;
