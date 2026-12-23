//! The typefaces a page's text is drawn in: the reader's own, and those the page names that this
//! computer has.

use std::collections::BTreeSet;
use std::sync::{Mutex, PoisonError};

use ore_core::document::Document;
use ore_layout::Font;
use rune::{Family, TextStyle};
use rune_kit::Kit;

/// How many lists of typefaces are known before text in any other is in the reader's: many times
/// what a person's mail names, and little to keep for as long as Ore runs.
const MOST_LISTS: usize = 2048;

/// The typefaces of one page.
#[derive(Clone, Debug)]
pub(crate) struct Typefaces {
    /// The reader's own, for words and for code.
    words: TextStyle,
    code: TextStyle,
    /// Those the page names, by their place in its [`families`](Document::families): for words, and
    /// for code, which is in the reader's own typeface for that where this computer has none of them.
    named: Vec<[Option<Family>; 2]>,
}

impl Typefaces {
    pub fn of(document: &Document, k: &Kit) -> Self {
        let named = document.families().iter().map(|list| [false, true].map(|is_code| known(list, is_code))).collect();
        Self { words: k.ty.body, code: k.ty.mono, named }
    }

    /// How Rune draws text in `font`, `times` as large.
    pub fn style(&self, font: &Font, times: f32) -> TextStyle {
        let own = if font.code { self.code } else { self.words };
        let named = font.family.and_then(|id| self.named.get(usize::from(id.0))?[usize::from(font.code)]);
        let base = match named {
            Some(family) => TextStyle::new(own.size, own.weight).family(family),
            None => own,
        };
        TextStyle {
            size: font.size * times,
            weight: f32::from(font.weight.0),
            italic: font.italic,
            tracking: base.tracking + font.tracking * times,
            line_height: 0.0,
            ..base
        }
    }
}

/// What a page calls the typeface of the computer it is read on, or none in particular: the reader's
/// own is that.
const OWN: [&str; 7] =
    ["sans-serif", "system-ui", "ui-sans-serif", "-apple-system", "ui-monospace", "blinkmacsystemfont", CODE];

/// The kind of typeface code is in, which Rune draws in the reader's own for it.
const CODE: &str = "monospace";

/// The typefaces with serifs, for a page that asks for one without naming it: each computer has some.
const SERIFS: [&str; 6] = ["Times New Roman", "Times", "Liberation Serif", "Tinos", "Noto Serif", "DejaVu Serif"];

/// The kinds of typeface a page asks for without naming one, and those that are it.
const KINDS: [(&str, &[&str]); 4] =
    [("serif", &SERIFS), ("ui-serif", &SERIFS), ("cursive", &["Apple Chancery", "Comic Sans MS"]), ("fantasy", &[])];

/// The typefaces drawn as wide as one that pages name, for a computer without it: a page made to the
/// widths of the first keeps its lines in the others. A computer that has none of them draws it in
/// the next its page names.
const AS_WIDE: [(&str, &[&str]); 9] = [
    ("Arial", &["Liberation Sans", "Arimo"]),
    ("Helvetica", &["Arial", "Liberation Sans", "Arimo", "Nimbus Sans"]),
    ("Times New Roman", &["Liberation Serif", "Tinos"]),
    ("Times", &["Times New Roman", "Liberation Serif", "Tinos"]),
    ("Courier New", &["Liberation Mono", "Cousine"]),
    ("Courier", &["Courier New", "Liberation Mono", "Cousine", "Nimbus Mono PS"]),
    ("Calibri", &["Carlito"]),
    ("Cambria", &["Caladea"]),
    ("Georgia", &["Gelasio"]),
];

/// The typefaces a page's `list` of them names for words, or for code, as Rune knows them: it draws in the first of them
/// that is on this computer. `None` where the reader's own comes first, and past [`MOST_LISTS`].
fn known(list: &str, is_code: bool) -> Option<Family> {
    static KNOWN: Mutex<BTreeSet<&'static str>> = Mutex::new(BTreeSet::new());
    let list = as_rune_names(list, is_code)?;
    let mut known = KNOWN.lock().unwrap_or_else(PoisonError::into_inner);
    if let Some(list) = known.get(list.as_str()) {
        return Some(Family::Named(list));
    }
    if known.len() == MOST_LISTS {
        return None;
    }
    // Rune names a typeface for as long as the app runs.
    let list: &'static str = Box::leak(list.into());
    known.insert(list);
    Some(Family::Named(list))
}

/// `list` as far as the reader's own typeface, as Rune takes one: a bare name, or several as CSS
/// writes them, each followed by those as wide, and for code the reader's own for that at the end.
fn as_rune_names(list: &str, is_code: bool) -> Option<String> {
    let is = |name: &str, one_of: &[&str]| one_of.iter().any(|known| name.eq_ignore_ascii_case(known));
    let of = |table: &'static [(&str, &[&str])], name: &str| {
        table.iter().find(|(known, _)| name.eq_ignore_ascii_case(known)).map(|(_, others)| *others)
    };
    let mut names: Vec<&str> = Vec::new();
    for name in list.split(", ").take_while(|name| !is(name, &OWN)).filter(|name| !name.is_empty()) {
        let (own, others) = match of(&KINDS, name) {
            Some(others) => (None, others),
            None => (Some(name), of(&AS_WIDE, name).unwrap_or_default()),
        };
        for name in own.into_iter().chain(others.iter().copied()) {
            if !is(name, &names) {
                names.push(name);
            }
        }
    }
    match (names.as_slice(), is_code) {
        ([], _) => None,
        ([name], false) => Some((*name).to_owned()),
        (names, _) => {
            let quoted = names.iter().map(|name| format!("\"{name}\""));
            let own = is_code.then(|| CODE.to_owned());
            Some(quoted.chain(own).collect::<Vec<_>>().join(", "))
        }
    }
}

#[cfg(test)]
mod tests;
