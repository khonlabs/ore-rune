//! Matching words the way search does: any case, Latin accents ignored, runs of whitespace as one
//! space, from where a word starts (`plan` in "plans", not in "explanation"). Thai has no spaces to
//! find a word's start or end by, so a Thai word matches wherever it occurs (ประชุม in การประชุม).

use std::ops::Range;

use icu_normalizer::DecomposingNormalizerBorrowed;

/// `text` as search compares it: lower case, without the Latin combining accents (U+0300–U+036F)
/// that decomposition leaves, and with each run of whitespace one space. Thai's own vowel and tone
/// marks stay: they change the word.
pub fn fold(text: &str) -> String {
    Folded::new(text).text
}

/// Where each of `words` occurs in `text`, as byte ranges of `text`, in order of position.
/// Overlapping matches are merged, so marking them never marks a character twice.
pub fn word_ranges(words: &[String], text: &str) -> Vec<Range<usize>> {
    let folded = Folded::new(text);
    let mut ranges: Vec<Range<usize>> = words
        .iter()
        .filter_map(|w| Needle::new(w, Reach::Prefix))
        .flat_map(|needle| folded.find(&needle).map(|r| folded.original(r)).collect::<Vec<_>>())
        .collect();
    ranges.sort_by_key(|r| r.start);
    let mut merged: Vec<Range<usize>> = Vec::with_capacity(ranges.len());
    for range in ranges {
        match merged.last_mut() {
            Some(last) if range.start <= last.end => last.end = last.end.max(range.end),
            _ => merged.push(range),
        }
    }
    merged
}

/// How much of the text around a match must be a word's edge.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Reach {
    /// From where a word starts: `plan` in "plans", as while it is being typed.
    Prefix,
    /// A whole word: `plan` in "a plan", not in "plans".
    Whole,
    /// Anywhere, inside a word too.
    Inside,
}

/// A word or phrase to look for, folded once however many texts it is looked for in.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Needle {
    text: String,
    reach: Reach,
}

impl Needle {
    /// The word or phrase, folded as [`fold`] folds a text.
    pub fn text(&self) -> &str {
        &self.text
    }

    pub fn reach(&self) -> Reach {
        self.reach
    }

    /// `None` for text that folds to nothing, which would match everywhere. Thai always reaches
    /// inside words: it has no spaces to find their edges by.
    pub(crate) fn new(word: &str, reach: Reach) -> Option<Self> {
        let text = fold(word).trim().to_owned();
        if text.is_empty() {
            return None;
        }
        let reach = if text.chars().any(is_thai) { Reach::Inside } else { reach };
        Some(Self { text, reach })
    }
}

/// The words of `text` as search splits a term into them: runs of letters, digits and Thai, so
/// `ploy@example.com` is `ploy`, `example` and `com`.
pub(crate) fn words(text: &str) -> impl Iterator<Item = &str> {
    text.split(|c: char| !is_word_char(c)).filter(|w| !w.is_empty())
}

/// Text folded for search, with each folded byte traced back to the character it came from.
#[derive(Clone, Debug, Default)]
pub(crate) struct Folded {
    text: String,
    /// For each byte of `text`, the byte range of the original character it came from.
    origin: Vec<Range<usize>>,
}

impl Folded {
    pub(crate) fn new(text: &str) -> Self {
        let nfd = DecomposingNormalizerBorrowed::new_nfd();
        let mut out = Folded { text: String::with_capacity(text.len()), origin: Vec::with_capacity(text.len()) };
        let mut after_space = false;
        for (at, c) in text.char_indices() {
            let source = at..at + c.len_utf8();
            if c.is_whitespace() {
                if !after_space {
                    out.push(' ', &source);
                }
                after_space = true;
                continue;
            }
            after_space = false;
            if c.is_ascii() {
                out.push(c.to_ascii_lowercase(), &source);
                continue;
            }
            for d in nfd.normalize_iter(std::iter::once(c)).filter(|d| !is_latin_accent(*d)) {
                for lower in d.to_lowercase() {
                    out.push(lower, &source);
                }
            }
        }
        out
    }

    pub(crate) fn contains(&self, needle: &Needle) -> bool {
        self.find(needle).next().is_some()
    }

    /// Where `needle` occurs, as byte ranges of the folded text.
    fn find<'a>(&'a self, needle: &'a Needle) -> impl Iterator<Item = Range<usize>> + 'a {
        let mut from = 0;
        std::iter::from_fn(move || {
            while let Some(at) = self.text.get(from..)?.find(&needle.text) {
                let start = from + at;
                from = start + self.text[start..].chars().next().map_or(1, char::len_utf8);
                let end = start + needle.text.len();
                let fits = match needle.reach {
                    Reach::Prefix => self.starts_word(start),
                    Reach::Whole => self.starts_word(start) && self.ends_word(end),
                    Reach::Inside => true,
                };
                if fits {
                    return Some(start..end);
                }
            }
            None
        })
    }

    fn push(&mut self, c: char, source: &Range<usize>) {
        self.text.push(c);
        self.origin.extend(std::iter::repeat_n(source.clone(), c.len_utf8()));
    }

    /// The original byte range a folded byte range came from.
    fn original(&self, folded: Range<usize>) -> Range<usize> {
        let start = self.origin.get(folded.start).map_or(0, |r| r.start);
        let end = folded.end.checked_sub(1).and_then(|last| self.origin.get(last)).map_or(start, |r| r.end);
        start..end
    }

    fn starts_word(&self, at: usize) -> bool {
        self.text[..at].chars().next_back().is_none_or(|before| !is_word_char(before))
    }

    fn ends_word(&self, at: usize) -> bool {
        self.text[at..].chars().next().is_none_or(|after| !is_word_char(after))
    }
}

/// Letters, digits, and all of Thai: its tone marks are neither, yet stand inside a word.
fn is_word_char(c: char) -> bool {
    c.is_alphanumeric() || is_thai(c)
}

fn is_thai(c: char) -> bool {
    ('\u{0E00}'..='\u{0E7F}').contains(&c)
}

fn is_latin_accent(c: char) -> bool {
    ('\u{0300}'..='\u{036F}').contains(&c)
}
