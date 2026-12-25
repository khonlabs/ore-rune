//! To, Cc and Bcc as Gmail shows them: each person a chip with their name (or their address, when
//! there is no name), the entries still being typed as words among them. A chip is a Rune pill whose
//! id is the entry as it goes (`Ploy Srisuk <ploy@example.com>`), so the caret steps over it and
//! Backspace takes it whole, and copying it copies the address. The draft keeps the field as text
//! ([`field`]); an entry becomes a chip where it stands once finished: at a comma or semicolon, past
//! a `>`, typed in full with a space or Return after, chosen among the people suggested, or when the caret or
//! the keyboard moves on from it. What names no address stays words, for the person to put right.

use std::ops::Range;

use ore_core::{Address, Typed, finished_entries, pasted_entries, typed_entries, typing_entry};
use rune::{Block, MarkRange, TextEdit};

/// What sets one entry apart from the next, as people type it.
const SEPARATORS: [char; 2] = [',', ';'];

/// An address field's editor for `field` as the draft keeps it, every entry that names an address
/// a chip, with the caret after them.
pub(crate) fn edit(field: &str) -> TextEdit {
    let mut text = String::new();
    let mut marks = Vec::new();
    for (_, entry) in typed_entries(field) {
        match entry {
            Typed::Address(address) => {
                let label = label(&address);
                marks.push(MarkRange::new(text.len()..text.len() + label.len(), rune::Mark::Pill(address.to_string())));
                text.push_str(&label);
                text.push(' ');
            }
            Typed::Unreadable(words) => {
                text.push_str(&words);
                text.push_str(", ");
            }
        }
    }
    let end = text.len();
    let mut edit = TextEdit::from_parts(text, marks, vec![Block::Paragraph]).allow_marks([]);
    edit.set_caret(end);
    edit
}

/// The field as the draft keeps it: the chips' entries, and the words typed among them, apart by
/// commas.
pub(crate) fn field(edit: &TextEdit) -> String {
    let mut entries = Vec::new();
    let mut at = 0;
    for (chip, id) in edit.pills() {
        entries.push(words(&edit.text[at..chip.start]));
        entries.push(id);
        at = chip.end;
    }
    entries.push(words(&edit.text[at..]));
    entries.retain(|entry| !entry.is_empty());
    entries.join(", ")
}

/// An address field naming `entries`, then those of `added`, as the draft keeps it.
pub(crate) fn joined(entries: &[Typed], added: &[Typed]) -> String {
    let written = entries.iter().chain(added).map(|entry| match entry {
        Typed::Address(address) => address.to_string(),
        Typed::Unreadable(words) => words.clone(),
    });
    written.collect::<Vec<_>>().join(", ")
}

/// The words `typed`, without the space and the separators around them.
fn words(typed: &str) -> &str {
    typed.trim_matches(ends_word)
}

/// Whether `c` ends the word before it, as space and what sets entries apart do.
fn ends_word(c: char) -> bool {
    c.is_whitespace() || SEPARATORS.contains(&c)
}

/// What is being typed in `edit`: the words before the caret, back to the chip before them.
pub(crate) fn typing(edit: &TextEdit) -> &str {
    edit.text[words_at(edit, edit.focus).start..edit.focus].trim_start()
}

/// Where the words `at` stands among are: from the chip before it to the one after.
fn words_at(edit: &TextEdit, at: usize) -> Range<usize> {
    let start = edit.pills().map(|(chip, _)| chip.end).filter(|&end| end <= at).max().unwrap_or(0);
    let end = edit.pills().map(|(chip, _)| chip.start).find(|&start| start >= at).unwrap_or(edit.text.len());
    start..end
}

/// Turns each entry finished in `edit` into a chip where it stands: all but the one the caret is
/// still on, or every one when `left`, the person having moved on from the field. One step for them
/// to undo, and the caret stays where it was among the words. True when that changed it.
pub(crate) fn chip(edit: &mut TextEdit, left: bool) -> bool {
    let finished = finished(edit, left);
    if finished.is_empty() {
        return false;
    }
    edit.undo_group(|edit| {
        let (mut anchor, mut focus) = (edit.anchor, edit.focus);
        // The last first, so those before it still stand where they were found.
        for (entry, address) in finished.into_iter().rev() {
            let after = put(edit, entry.clone(), &address);
            for at in [&mut anchor, &mut focus] {
                *at = match *at {
                    at if at >= entry.end => at - entry.end + after,
                    at if at > entry.start => after,
                    at => at,
                };
            }
        }
        edit.set_selection(anchor, focus);
    });
    true
}

/// The entries finished in `edit` that name an address, in order, each with where it stands, the
/// space and the separator after it with it.
fn finished(edit: &TextEdit, left: bool) -> Vec<(Range<usize>, Address)> {
    let chips = edit.pills().map(|(chip, _)| chip.end);
    let mut found = Vec::new();
    for start in std::iter::once(0).chain(chips) {
        let typed = &edit.text[words_at(edit, start)];
        let on_it = !left && (start..=start + typed.len()).contains(&edit.focus);
        let typed = if on_it { finished_entries(&typed[..edit.focus - start]).0 } else { typed };
        let entries = typed_entries(typed);
        let ends = entries.iter().skip(1).map(|(next, _)| next.start).chain([typed.len()]).collect::<Vec<_>>();
        found.extend(
            entries
                .into_iter()
                .zip(ends)
                .filter_map(|((entry, typed), end)| Some((start + entry.start..start + end, typed.address()?))),
        );
    }
    found
}

/// Puts `person`, chosen among those suggested, in place of what is being typed in `edit`, as one
/// step to undo, with the caret after them.
pub(crate) fn choose(edit: &mut TextEdit, person: &Address) {
    let around = words_at(edit, edit.focus);
    let before = &edit.text[around.start..edit.focus];
    let typed = typing_entry(before).map_or(0, str::len);
    let entry = before.trim_end().len().saturating_sub(typed);
    // A name with a comma in it is typed as two entries: "Doe, Ja" is all of "Doe, Jane" there is.
    let name = person.name.to_lowercase();
    let starts = std::iter::once(0).chain(before.match_indices(SEPARATORS).map(|(at, _)| at + 1));
    let named = starts.filter(|&at| at < entry).find(|&at| {
        let typed = before[at..].trim();
        !typed.is_empty() && name.starts_with(&typed.to_lowercase())
    });
    let after = &edit.text[edit.focus..around.end];
    let rest = &after[after.find(ends_word).unwrap_or(after.len())..];
    let end = around.end - rest.trim_start_matches(ends_word).len();
    let entry = around.start + named.unwrap_or(entry)..end;
    edit.undo_group(|edit| put(edit, entry, person));
}

/// Ends the entry the caret is on in `edit`, as a comma after it would, for the next to be typed: what
/// Return does. False where nothing is typed there, or some of it is selected.
pub(crate) fn end_entry(edit: &mut TextEdit) -> bool {
    let (start, end) = edit.range();
    let typed = typing(edit).trim_end();
    if start != end || typed.is_empty() || typed.ends_with(SEPARATORS) {
        return false;
    }
    let after = &edit.text[edit.focus..words_at(edit, edit.focus).end];
    let rest = after.find(ends_word).unwrap_or(after.len());
    edit.set_caret(edit.focus + rest);
    edit.insert(", ");
    true
}

/// Puts the entries `text` holds, a line each, in place of what is selected in `edit`, apart from
/// what is typed on either side of them, each address a chip: one step to undo, with the caret
/// after them.
pub(crate) fn paste(edit: &mut TextEdit, text: &str) {
    edit.undo_group(|edit| {
        paste_words(edit, text);
        chip(edit, false);
    });
}

/// [`paste`]s the entries `text` holds as words, for a field whose entries are chips only later.
pub(crate) fn paste_words(edit: &mut TextEdit, text: &str) {
    let (start, _) = edit.range();
    let before = edit.text[words_at(edit, start).start..start].trim_end();
    let apart = if before.is_empty() || before.ends_with(SEPARATORS) { "" } else { ", " };
    edit.paste(&format!("{apart}{}, ", pasted_entries(text)));
}

/// Puts a chip for `address` in place of `entry` in `edit`, and a space after it: where the caret is
/// then.
fn put(edit: &mut TextEdit, entry: Range<usize>, address: &Address) -> usize {
    edit.replace_with_pill(entry, address.to_string(), &label(address));
    edit.insert(" ");
    edit.focus
}

/// What a chip for `address` shows: the name, or the address without one; both for a name that reads
/// as another address, which would have the person write to someone they don't see.
pub(crate) fn label(address: &Address) -> String {
    let name = address.display_name();
    let misleads = name.contains('@') && !address.is(name);
    ore_core::single_line(&if misleads { address.to_string() } else { name.to_owned() })
}

#[cfg(test)]
mod tests;
