//! The person's notes: what they jot down beside their mail, kept on this computer alone. A note
//! is plain text, named by its first line.

use jiff::Timestamp;

/// One note, for as long as it is kept.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct NoteId(pub u64);

/// The most characters of a note's first line that name it.
const TITLE: usize = 80;

/// A note as it is kept.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Note {
    pub id: NoteId,
    pub text: String,
    /// When it last changed: the person's notes are listed by it, the newest first.
    pub changed: Timestamp,
}

impl Note {
    /// A note with nothing in it yet, begun `at`.
    pub fn new(id: NoteId, at: Timestamp) -> Self {
        Self { id, text: String::new(), changed: at }
    }

    /// Whether nothing is written in it: one that isn't worth keeping.
    pub fn is_blank(&self) -> bool {
        self.text.trim().is_empty()
    }

    /// Its first line with anything on it, without the marks that begin a heading or an item of a
    /// list: what it is called. None while it is blank.
    pub fn title(&self) -> Option<String> {
        let line = self.text.lines().map(bare).find(|line| !line.is_empty())?;
        Some(line.chars().take(TITLE).collect())
    }
}

/// What begins an item of a list, the longer before those they begin with.
const ITEMS: [&str; 5] = ["- [ ]", "- [x]", "-", "*", "•"];

/// `line` without the marks before its words.
fn bare(line: &str) -> &str {
    let line = line.trim();
    let item = |mark: &&str| line.strip_prefix(*mark).filter(|rest| !rest.starts_with(|c: char| !c.is_whitespace()));
    ITEMS.iter().find_map(item).unwrap_or_else(|| line.trim_start_matches('#')).trim()
}

/// What the disk is to do for the notes to be kept as they now are.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum NoteChange {
    /// Keep this note, in place of what was kept of it.
    Keep(Note),
    /// Forget this one.
    Forget(NoteId),
}

impl NoteChange {
    /// The note it is about.
    pub fn note(&self) -> NoteId {
        match self {
            Self::Keep(note) => note.id,
            Self::Forget(note) => *note,
        }
    }
}

#[cfg(test)]
mod tests;
