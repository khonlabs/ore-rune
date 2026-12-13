//! To, Cc and Bcc as Gmail shows them: each person a chip with their name (or their address, when
//! there is no name), the entry still being typed as words after them. A chip is a Rune pill whose
//! id is the entry as it goes (`Ploy Srisuk <ploy@example.com>`), so the caret steps over it and
//! Backspace takes it whole, and copying it copies the address. The draft keeps the field as text
//! ([`field`]); an entry becomes a chip once finished: at a comma or semicolon, past a `>`, typed
//! in full with a space after, chosen among the people suggested, or when the field is left.
//! What names no address stays words, for the person to put right.

use ore_core::{Typed, finished_entries, parse_typed};
use rune::{Block, MarkRange, TextEdit};

/// An address field's editor for `field` as the draft keeps it, every entry that names an address
/// a chip: as it opens, and as it is left.
pub(crate) fn edit(field: &str) -> TextEdit {
    build(field, "")
}

/// The field as the draft keeps it: the chips' entries, and the words typed among them, apart by
/// commas.
pub(crate) fn field(edit: &TextEdit) -> String {
    let mut entries = chipped(edit);
    entries.extend(words(typing(edit)));
    entries.join(", ")
}

/// The entries up to what is being typed after the last chip: each chip's, and the words between.
fn chipped(edit: &TextEdit) -> Vec<&str> {
    let text = edit.text.as_str();
    let mut pills: Vec<_> = edit.pills().collect();
    pills.sort_by_key(|(range, _)| range.start);
    let mut entries = Vec::new();
    let mut at = 0;
    for (range, id) in pills {
        entries.extend(text.get(at..range.start).and_then(words));
        entries.push(id);
        at = range.end;
    }
    entries
}

/// The words `typed`, without the space and the separator around them: none when there are none.
fn words(typed: &str) -> Option<&str> {
    let typed = typed.trim().trim_end_matches([',', ';']).trim_end();
    (!typed.is_empty()).then_some(typed)
}

/// What is being typed after the chips: the words the person suggests people for.
pub(crate) fn typing(edit: &TextEdit) -> &str {
    let after = edit.pills().map(|(range, _)| range.end).max().unwrap_or(0);
    edit.text.get(after..).unwrap_or_default().trim_start()
}

/// Turns the entries finished in `edit` into chips, or, when `left`, every entry that names an
/// address: the person moved on from the field. True when that changed it.
pub(crate) fn chip(edit: &mut TextEdit, left: bool) -> bool {
    // What is being typed stays as typed, so its comma or the space after it is seen.
    let mut entries = chipped(edit);
    entries.push(typing(edit));
    let field = entries.join(", ");
    let (finished, typing) = if left { (field.as_str(), "") } else { finished_entries(&field) };
    let chips = parse_typed(finished).into_iter().filter(|entry| matches!(entry, Typed::Address(_))).count();
    if chips <= edit.pills().count() {
        return false;
    }
    rebuild(edit, finished, typing);
    true
}

/// Puts `entry`, a person chosen among those suggested, in place of what is being typed in `edit`.
pub(crate) fn choose(edit: &mut TextEdit, entry: &str) {
    let field = field(edit);
    let (finished, _) = finished_entries(&field);
    let finished = finished.trim().trim_end_matches([',', ';']);
    let chosen = if finished.is_empty() { entry.to_owned() } else { format!("{finished}, {entry}") };
    rebuild(edit, &chosen, "");
}

/// Puts `entries` after those of `edit`, each that names an address a chip.
pub(crate) fn add(edit: &mut TextEdit, entries: &str) {
    let field = ore_core::with_entries(&field(edit), entries);
    rebuild(edit, &field, "");
}

/// A new editor for `finished`, with the caret at its end.
fn build(finished: &str, typing: &str) -> TextEdit {
    let (text, marks) = parts(finished, typing);
    let end = text.len();
    let mut edit = TextEdit::from_parts(text, marks, vec![Block::Paragraph]).allow_marks([]);
    edit.set_caret(end);
    edit
}

/// Puts `finished` and `typing` in place of what `edit` holds as one step the person can undo,
/// keeping what they did before it to undo too, with the caret at the end.
fn rebuild(edit: &mut TextEdit, finished: &str, typing: &str) {
    let (text, marks) = parts(finished, typing);
    let end = text.len();
    edit.replace_text_recorded(text);
    edit.set_marks(marks);
    edit.set_caret(end);
}

/// The text for `finished`, each entry that names an address a chip and each that doesn't words
/// with a comma after, then `typing`; and the chips' marks.
fn parts(finished: &str, typing: &str) -> (String, Vec<MarkRange>) {
    let mut text = String::new();
    let mut marks = Vec::new();
    for entry in parse_typed(finished) {
        match entry {
            Typed::Address(address) => {
                let label = if address.name.trim().is_empty() { address.email.clone() } else { address.name.clone() };
                let label = ore_core::single_line(&label);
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
    text.push_str(typing.trim_start());
    (text, marks)
}

#[cfg(test)]
mod tests;
