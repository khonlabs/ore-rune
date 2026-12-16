//! What a search asks for, field by field, as Google Calendar's search options lay it out: the
//! words, who organized the event or comes to it, words it doesn't have, and the days it happens on
//! from and to. Written into the search field as the operators it reads ([`Criteria::typed`]), and
//! read back from what the field holds ([`Criteria::read`]), so the form and the field never say
//! different things.

use jiff::civil::Date;
use ore_core::search::{DateBound, Field, SearchQuery, Term};

/// A search, field by field. Empty strings and no days ask for nothing.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Criteria {
    /// Words looked for anywhere in the event, and whatever else the field held that the other
    /// fields can't say (`subject:`, `filename:`, choices with `OR`), as it was typed.
    pub words: String,
    /// Someone who organized the event or is among its guests: a name or an address.
    pub who: String,
    /// Words the event mustn't have, anywhere.
    pub without: String,
    /// The first day it may happen on.
    pub from: Option<Date>,
    /// The last day it may happen on.
    pub to: Option<Date>,
}

impl Criteria {
    /// What the search field holds to search for this: `words`, `from:who OR to:who`, `-word` for
    /// each word left out, `after:` the first day and `before:` the day after the last.
    pub fn typed(&self) -> String {
        let mut parts: Vec<String> = Vec::new();
        let words = self.words.trim();
        if !words.is_empty() {
            parts.push(words.to_owned());
        }
        let who = self.who.trim();
        if !who.is_empty() {
            let who = value(who);
            parts.push(format!("from:{who} OR to:{who}"));
        }
        parts.extend(self.without.split_whitespace().map(|word| format!("-{}", word.trim_start_matches('-'))));
        parts.extend(self.from.map(|day| format!("after:{day}")));
        parts.extend(self.to.and_then(|day| day.tomorrow().ok()).map(|day| format!("before:{day}")));
        parts.join(" ")
    }

    /// The criteria `typed` in the search field asks for.
    pub fn read(typed: &str) -> Self {
        let query = SearchQuery::parse(typed);
        let mut criteria = Self::default();
        let mut words: Vec<String> = Vec::new();
        let mut without: Vec<String> = Vec::new();
        for group in &query.clauses {
            match group.as_slice() {
                [term] if term.negated && term.field == Field::Any && !term.phrase => without.push(term.value.clone()),
                [from, to] if criteria.who.is_empty() && is_who(from, to) => criteria.who = from.value.clone(),
                terms => words.push(terms.iter().map(said).collect::<Vec<_>>().join(" OR ")),
            }
        }
        criteria.words = words.join(" ");
        criteria.without = without.join(" ");
        criteria.from = match query.after {
            Some(DateBound::Day(day)) => Some(day),
            _ => None,
        };
        criteria.to = match query.before {
            Some(DateBound::Day(day)) => day.yesterday().ok(),
            _ => None,
        };
        criteria
    }
}

/// Whether `from` and `to` are one person asked for as organizer or guest, as [`Criteria::typed`]
/// writes them.
fn is_who(from: &Term, to: &Term) -> bool {
    from.field == Field::From && to.field == Field::To && from.value == to.value && !from.negated && !to.negated
}

/// `term` as it is typed.
fn said(term: &Term) -> String {
    let field = match term.field {
        Field::Any => "",
        Field::From => "from:",
        Field::To => "to:",
        Field::Cc => "cc:",
        Field::Bcc => "bcc:",
        Field::Subject => "subject:",
        Field::Filename => "filename:",
        Field::List => "list:",
    };
    let sign = if term.negated { "-" } else { "" };
    let value = if term.phrase { format!("\"{}\"", term.value) } else { value(&term.value) };
    format!("{sign}{field}{value}")
}

/// `text` as one value: in quotes when it holds a space.
fn value(text: &str) -> String {
    if text.contains(char::is_whitespace) { format!("\"{text}\"") } else { text.to_owned() }
}

#[cfg(test)]
mod tests;
