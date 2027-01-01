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
pub fn word_ranges(words: &[Needle], text: &str) -> Vec<Range<usize>> {
    if words.is_empty() {
        return Vec::new();
    }
    let traced = Traced::new(text);
    let mut ranges: Vec<Range<usize>> =
        words.iter().flat_map(|needle| traced.folded.find(needle).map(|r| traced.original(r))).collect();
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

    /// Whether every text that holds this holds `other` too: this goes on from it, or is all of it.
    pub(super) fn implies(&self, other: &Self) -> bool {
        match other.reach {
            Reach::Inside => self.text.contains(&other.text),
            Reach::Prefix => self.reach != Reach::Inside && self.text.starts_with(&other.text),
            Reach::Whole => self == other,
        }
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

/// Text folded for search, once, to look for any number of words in.
#[derive(Clone, Debug, Default)]
pub struct Folded {
    text: String,
}

impl Folded {
    pub fn new(text: &str) -> Self {
        Self::of(std::iter::once(text))
    }

    /// `parts` as one text. Room for all of it is made at once: threads that search together wait for one
    /// another each time a text of theirs outgrows its room.
    pub(super) fn of<'a>(parts: impl Iterator<Item = &'a str> + Clone) -> Self {
        let mut text = String::with_capacity(parts.clone().map(str::len).sum());
        for part in parts {
            fold_each(part, text.ends_with(' '), |c, _| text.push(c));
        }
        Self { text }
    }

    /// The folded text.
    pub(super) fn as_str(&self) -> &str {
        &self.text
    }

    /// Whether `needle` is in the text, as far into its words as it reaches.
    pub fn contains(&self, needle: &Needle) -> bool {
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
                    Reach::Prefix => self.is_word_edge(start),
                    Reach::Whole => self.is_word_edge(start) && self.is_word_edge(end),
                    Reach::Inside => true,
                };
                if fits {
                    return Some(start..end);
                }
            }
            None
        })
    }

    /// Whether no word runs on through `at`. A sign is in no word, so one is at an edge wherever it
    /// stands: `!!!` is whole in "Sale!!!".
    fn is_word_edge(&self, at: usize) -> bool {
        let (before, after) = self.text.split_at(at);
        !(before.ends_with(is_word_char) && after.starts_with(is_word_char))
    }
}

/// Text folded for search, with each folded byte traced back to the character it came from: for
/// marking a match in the text as written.
struct Traced {
    folded: Folded,
    /// For each byte of the folded text, the byte range of the original character it came from.
    origin: Vec<Range<usize>>,
}

impl Traced {
    fn new(text: &str) -> Self {
        let mut folded = String::with_capacity(text.len());
        let mut origin = Vec::with_capacity(text.len());
        fold_each(text, false, |c, source| {
            folded.push(c);
            origin.extend(std::iter::repeat_n(source, c.len_utf8()));
        });
        Self { folded: Folded { text: folded }, origin }
    }

    /// The original byte range a folded byte range came from.
    fn original(&self, folded: Range<usize>) -> Range<usize> {
        let start = self.origin.get(folded.start).map_or(0, |r| r.start);
        let end = folded.end.checked_sub(1).and_then(|last| self.origin.get(last)).map_or(start, |r| r.end);
        start..end
    }
}

/// Folds `text` a character at a time, as [`fold`] says, handing `push` each folded character
/// with the byte range of the character it came from. `after_space` says whether a space comes before it.
fn fold_each(text: &str, mut after_space: bool, mut push: impl FnMut(char, Range<usize>)) {
    let nfd = DecomposingNormalizerBorrowed::new_nfd();
    // Where the text the normalizer last found decomposed already ends: every character before
    // it is its own decomposition, so only its case can change. Most text, Thai and English
    // alike, is decomposed already, and is spared decomposing a character at a time.
    let mut decomposed_until = 0;
    for (at, c) in text.char_indices() {
        let source = at..at + c.len_utf8();
        if c.is_whitespace() {
            if !after_space {
                push(' ', source);
            }
            after_space = true;
            continue;
        }
        after_space = false;
        if c.is_ascii() {
            push(c.to_ascii_lowercase(), source);
            continue;
        }
        // Thai has neither case nor decompositions: it stands as written.
        if is_thai(c) {
            push(c, source);
            continue;
        }
        if at >= decomposed_until {
            decomposed_until = at + nfd.split_normalized(&text[at..]).0.len();
        }
        let mut lower = |d: char| {
            if !is_latin_accent(d) {
                d.to_lowercase().for_each(|l| push(l, source.clone()));
            }
        };
        if at < decomposed_until {
            lower(c);
        } else {
            nfd.normalize_iter(std::iter::once(c)).for_each(&mut lower);
        }
    }
}

/// Letters, digits, and all of Thai: its tone marks are neither, yet stand inside a word.
pub(crate) fn is_word_char(c: char) -> bool {
    is_thai(c) || c.is_alphanumeric()
}

pub(crate) fn is_thai(c: char) -> bool {
    ('\u{0E00}'..='\u{0E7F}').contains(&c)
}

fn is_latin_accent(c: char) -> bool {
    ('\u{0300}'..='\u{036F}').contains(&c)
}
