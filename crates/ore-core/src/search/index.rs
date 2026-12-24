//! What an index kept elsewhere, on disk, holds of each text so that it finds what
//! [`BodyTexts`](super::BodyTexts) finds: the text's words, folded, for a word or the start of
//! one, and its Thai, for Thai anywhere.
//!
//! A needle the index can answer for exactly is looked up and that is all ([`Lookup::Word`],
//! [`Lookup::Thai`]). Any other, a phrase or Thai mixed with other letters, is looked up to narrow
//! the texts that can hold it, and each of those is then checked by folding it
//! ([`Needle::is_in`]), so the index never decides more than it can.

use super::text::{Folded, Needle, Reach, is_thai, words};

/// A text as an index holds it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct IndexText {
    /// Its words, folded, one space between: an index that splits text at spaces alone holds
    /// exactly the words search sees.
    pub words: String,
    /// Its runs of Thai, folded, one space between; empty when it has none. An index of every
    /// three characters finds Thai anywhere in them, inside a word too.
    pub thai: String,
}

impl IndexText {
    pub fn of(text: &str) -> Self {
        let folded = Folded::new(text);
        Self { words: spaced(words(folded.as_str())), thai: spaced(thai_runs(folded.as_str())) }
    }
}

/// `runs` with one space between.
fn spaced<'a>(runs: impl Iterator<Item = &'a str>) -> String {
    let mut spaced = String::new();
    for run in runs {
        if !spaced.is_empty() {
            spaced.push(' ');
        }
        spaced.push_str(run);
    }
    spaced
}

/// How an index of [`IndexText`]s finds the texts holding a needle.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Lookup<'a> {
    /// Exactly the texts with a word that starts with `word`, or, when `whole`, that is `word`.
    Word { word: &'a str, whole: bool },
    /// Exactly the texts whose Thai holds this, anywhere.
    Thai(&'a str),
    /// Only texts whose words hold these one after another, the last whole or the start of one,
    /// can hold the needle; [`Needle::is_in`] says which do. Every text, when there are none.
    Words(Vec<&'a str>),
    /// Only texts whose Thai holds each of these can hold the needle; [`Needle::is_in`] says
    /// which do. Every text, when there are none.
    ThaiRuns(Vec<&'a str>),
}

impl Needle {
    /// How an index finds the texts holding the needle.
    pub fn lookup(&self) -> Lookup<'_> {
        let text = self.text();
        if self.reach() == Reach::Inside {
            let thai: Vec<_> = thai_runs(text).collect();
            return match thai.as_slice() {
                [run] if *run == text => Lookup::Thai(run),
                _ => Lookup::ThaiRuns(thai),
            };
        }
        let words: Vec<_> = words(text).collect();
        match words.as_slice() {
            [word] if *word == text => Lookup::Word { word, whole: self.reach() == Reach::Whole },
            _ => Lookup::Words(words),
        }
    }

    /// Whether `text` holds the needle where its reach allows, as [`BodyTexts`](super::BodyTexts)
    /// would say: what decides for a text an index only narrowed down to.
    pub fn is_in(&self, text: &str) -> bool {
        Folded::new(text).contains(self)
    }
}

/// The runs of Thai in `text`, in order.
fn thai_runs(text: &str) -> impl Iterator<Item = &str> {
    text.split(|c| !is_thai(c)).filter(|run| !run.is_empty())
}

#[cfg(test)]
mod tests;
