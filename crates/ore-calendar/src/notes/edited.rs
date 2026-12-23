//! Notes as an editor changes them: the person edits their words, and what was styled or linked in
//! the notes and left alone stays so when they are written back, whoever wrote it.

use std::ops::Range;

use ore_core::document::{LinkSpan, Style, Styled, web_addresses};

use super::markup::decode;
use super::{Read, lay_out};

/// An event's notes being edited.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Notes {
    /// As [`read`](super::read) lays them out.
    words: String,
    styles: Vec<Styled>,
    /// The notes' own links; an address written out is no more than its words.
    links: Vec<LinkSpan>,
}

/// The elements that give words `style`, outermost first.
fn elements(style: &Style) -> impl DoubleEndedIterator<Item = &'static str> {
    let given = [
        (style.is_bold(), "b"),
        (style.italic, "i"),
        (style.underline, "u"),
        (style.strike, "s"),
        (style.code, "code"),
    ];
    given.into_iter().filter_map(|(gives, name)| gives.then_some(name))
}

impl Notes {
    /// `notes`, as their calendar keeps them.
    pub fn of(notes: &str) -> Self {
        let Read { words, styles, links } = lay_out(notes);
        Self { words, styles, links }
    }

    pub fn words(&self) -> &str {
        &self.words
    }

    /// Changes the words to `words`, a change of one stretch of them as typing and pasting make:
    /// the styles and links of the rest stay, and what is written inside one takes it on. A link
    /// whose words now write an address out goes where they say.
    pub fn set_words(&mut self, words: String) {
        let change = Change::between(&self.words, &words);
        self.words = words;
        self.styles.retain_mut(|styled| match change.carry(&styled.range) {
            Carried::Whole(range) | Carried::Edited(range) => {
                styled.range = range;
                true
            }
            Carried::Gone => false,
        });
        self.links.retain_mut(|link| match change.carry(&link.range) {
            Carried::Whole(range) => {
                link.range = range;
                true
            }
            Carried::Edited(range) => {
                link.range = range;
                web_addresses(&self.words[link.range.clone()]).next().is_none()
            }
            Carried::Gone => false,
        });
    }

    /// The notes as calendars keep them: as typed where that reads as typed, else in the little
    /// HTML Google Calendar writes.
    pub fn write(&self) -> String {
        if self.styles.is_empty() && self.links.is_empty() {
            return if reads_as_typed(&self.words) { self.words.clone() } else { escaped(&self.words) };
        }
        let mut html = String::with_capacity(self.words.len() * 2);
        let mut written = 0;
        for LinkSpan { range, href } in &self.links {
            self.write_styled(written..range.start, &mut html);
            html.push_str("<a href=\"");
            html.push_str(&escaped(href.as_str()).replace('"', "&quot;"));
            html.push_str("\">");
            self.write_styled(range.clone(), &mut html);
            html.push_str("</a>");
            written = range.end;
        }
        self.write_styled(written..self.words.len(), &mut html);
        html
    }

    /// Writes the words in `range` with their styles.
    fn write_styled(&self, range: Range<usize>, html: &mut String) {
        let mut written = range.start;
        let first = self.styles.partition_point(|styled| styled.range.end <= range.start);
        for Styled { range: styled, style } in &self.styles[first..] {
            if styled.start >= range.end {
                break;
            }
            let (start, end) = (styled.start.max(range.start), styled.end.min(range.end));
            self.write_words(written..start, html);
            for name in elements(style) {
                html.push_str(&format!("<{name}>"));
            }
            self.write_words(start..end, html);
            for name in elements(style).rev() {
                html.push_str(&format!("</{name}>"));
            }
            written = end;
        }
        self.write_words(written..range.end, html);
    }

    /// Writes the words in `range`, their line breaks and spaces as HTML keeps them: it runs spaces
    /// together, and drops those that start a line.
    fn write_words(&self, range: Range<usize>, html: &mut String) {
        let mut before = self.words[..range.start].chars().next_back();
        for c in self.words[range].chars() {
            match c {
                '\n' => html.push_str("<br>"),
                ' ' if matches!(before, None | Some('\n' | ' ')) => html.push_str("&nbsp;"),
                '\u{a0}' => html.push_str("&nbsp;"),
                _ => push_escaped(html, c),
            }
            before = Some(c);
        }
    }
}

/// One stretch of words changed: `old` in what they were is `new` in what they are.
#[derive(Debug)]
struct Change {
    old: Range<usize>,
    new: Range<usize>,
}

impl Change {
    /// The one stretch by which `old` and `new` differ.
    fn between(old: &str, new: &str) -> Self {
        let same = |pairs: &mut dyn Iterator<Item = (char, char)>| -> usize {
            pairs.take_while(|(old, new)| old == new).map(|(c, _)| c.len_utf8()).sum()
        };
        let start = same(&mut old.chars().zip(new.chars()));
        let after = same(&mut old[start..].chars().rev().zip(new[start..].chars().rev()));
        Self { old: start..old.len() - after, new: start..new.len() - after }
    }

    /// Where `range` of the old words is in the new: what is written inside it is part of it, and
    /// what is written right before or after it isn't.
    fn carry(&self, range: &Range<usize>) -> Carried {
        let Range { start, end } = *range;
        let after = |at: usize| at - self.old.end + self.new.end;
        if end <= self.old.start {
            return Carried::Whole(start..end);
        }
        if start >= self.old.end {
            return Carried::Whole(after(start)..after(end));
        }
        let (keeps_start, keeps_end) = (start < self.old.start, end > self.old.end);
        match (keeps_start, keeps_end) {
            (true, true) => Carried::Edited(start..after(end)),
            (true, false) if end == self.old.end => Carried::Edited(start..self.new.end),
            (false, true) if start == self.old.start => Carried::Edited(start..after(end)),
            (true, false) => Carried::Edited(start..self.new.start),
            (false, true) => Carried::Edited(self.new.end..after(end)),
            (false, false) => Carried::Gone,
        }
    }
}

/// What a change leaves of a range of words.
enum Carried {
    /// All of them, here now.
    Whole(Range<usize>),
    /// Some of them, with what was written among them.
    Edited(Range<usize>),
    Gone,
}

/// Whether plain `words` read as they are where notes are HTML: nothing in them starts a tag or
/// stands for another character.
fn reads_as_typed(words: &str) -> bool {
    let starts_a_tag = |after: &str| after.starts_with(|c: char| c.is_ascii_alphabetic() || "/!?".contains(c));
    !words.split('<').skip(1).any(starts_a_tag) && decode(words) == words
}

/// `text` with the characters HTML gives a meaning written as references.
fn escaped(text: &str) -> String {
    let mut escaped = String::with_capacity(text.len());
    text.chars().for_each(|c| push_escaped(&mut escaped, c));
    escaped
}

fn push_escaped(html: &mut String, c: char) {
    match c {
        '&' => html.push_str("&amp;"),
        '<' => html.push_str("&lt;"),
        '>' => html.push_str("&gt;"),
        c => html.push(c),
    }
}

#[cfg(test)]
mod tests;
