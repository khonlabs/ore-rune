//! The part of a long text a search result shows: from a little before the first word the search
//! marks, so a row of one line shows why its message was found.

use unicode_segmentation::UnicodeSegmentation as _;

use super::{Needle, word_ranges};

/// The most of what comes before the first match an excerpt keeps, in characters: enough to read
/// the match in, little enough that it stays in sight in a narrow row.
const LEAD: usize = 24;

/// The most an excerpt holds, in characters: more than a row ever shows.
const LENGTH: usize = 200;

/// `text` from a little before the first of `words`, found as [`word_ranges`] finds them, with
/// its runs of whitespace as one space and `…` where it starts inside the text. It starts where
/// a word does when one starts close enough, and never inside a character a reader sees as one.
/// `None` when none of `words` is in `text`.
pub fn excerpt(words: &[Needle], text: &str) -> Option<String> {
    let first = word_ranges(words, text).into_iter().next()?;
    let start = lead_start(&text[..first.start]);
    let mut excerpt = String::new();
    let mut space = false;
    for grapheme in text[start..].graphemes(true).take(LENGTH) {
        if grapheme.chars().all(char::is_whitespace) {
            space = true;
            continue;
        }
        if space && !excerpt.is_empty() {
            excerpt.push(' ');
        }
        space = false;
        excerpt.push_str(grapheme);
    }
    Some(if start > 0 { format!("…{excerpt}") } else { excerpt })
}

/// Where an excerpt of the text that `before` leads into starts: the start of the text when it
/// is short, else [`LEAD`] characters back, moved on to the first word that starts after a
/// space there, if any does.
fn lead_start(before: &str) -> usize {
    let Some((window, _)) = before.grapheme_indices(true).rev().nth(LEAD - 1) else { return 0 };
    if window == 0 {
        return 0;
    }
    let kept = &before[window..];
    kept.grapheme_indices(true)
        .find(|(_, grapheme)| grapheme.chars().all(char::is_whitespace))
        .map_or(window, |(at, space)| window + at + space.len())
}

#[cfg(test)]
mod tests;
