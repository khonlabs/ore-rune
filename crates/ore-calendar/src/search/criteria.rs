//! What a search asks for, field by field, as Google Calendar's search options lay it out: the
//! words, who organized the event or comes to it, words it doesn't have, and the days it happens on
//! from and to. Written into the search field as the operators it reads ([`Criteria::typed`]), and
//! read back from what the field holds ([`Criteria::read`]), so the form and the field never say
//! different things.

use jiff::civil::Date;
use ore_core::search::{DateBound, Field, SearchQuery, Term, Unit};

/// A search, field by field. Empty strings and no days ask for nothing.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Criteria {
    /// Words looked for anywhere in the event, and whatever else the field held that the other
    /// fields can't say (`subject:`, `filename:`, choices with `OR`, `newer_than:`), as it was
    /// typed.
    pub words: String,
    /// Someone who organized the event or is among its guests: a name or an address.
    pub who: String,
    /// Words and `"phrases"` the event mustn't have.
    pub without: String,
    /// The first day it may happen on.
    pub from: Option<Date>,
    /// The last day it may happen on.
    pub to: Option<Date>,
}

impl Criteria {
    /// What the search field holds to search for this: `words`, `from:who OR to:who`, `-word` for
    /// each word or phrase left out, `after:` the first day and `before:` the day after the last.
    pub fn typed(&self) -> String {
        let mut parts: Vec<String> = Vec::new();
        parts.extend(Some(closed(&self.words)).filter(|words| !words.is_empty()));
        // A quote is no part of a name.
        let who = self.who.replace('"', " ");
        let who = who.split_whitespace().collect::<Vec<_>>().join(" ");
        if !who.is_empty() {
            let who = value(&who);
            parts.push(format!("from:{who} OR to:{who}"));
        }
        let without = SearchQuery::parse(&self.without).clauses;
        parts.extend(without.iter().flatten().map(|term| format!("-{}", said(term))));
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
        // The last person asked for, as they are typed after the words.
        let who = query.clauses.iter().rposition(|group| matches!(group.as_slice(), [from, to] if is_who(from, to)));
        for (place, group) in query.clauses.iter().enumerate() {
            match group.as_slice() {
                [term] if term.negated => without.push(said(term)),
                [from, _] if who == Some(place) => criteria.who = from.value.clone(),
                terms => words.push(terms.iter().map(said).collect::<Vec<_>>().join(" OR ")),
            }
        }
        let day_or_span = |bound: Option<DateBound>, operator: &str| match bound {
            Some(DateBound::Day(day)) => (Some(day), None),
            Some(DateBound::Ago(count, unit)) => {
                let unit = match unit {
                    Unit::Day => 'd',
                    Unit::Month => 'm',
                    Unit::Year => 'y',
                };
                (None, Some(format!("{operator}:{count}{unit}")))
            }
            None => (None, None),
        };
        let (after, newer) = day_or_span(query.after, "newer_than");
        let (before, older) = day_or_span(query.before, "older_than");
        words.extend(newer.into_iter().chain(older));
        criteria.words = words.join(" ");
        criteria.without = without.join(" ");
        criteria.from = after;
        criteria.to = before.and_then(|day| day.yesterday().ok());
        criteria
    }
}

/// `words` as they stand before others: a quote left open closed, which would take the rest in,
/// and without an `OR` at the end, which would make the next a choice.
fn closed(words: &str) -> String {
    let mut words = words.trim();
    let is_open = words.matches('"').count() % 2 == 1;
    if is_open {
        return format!("{words}\"");
    }
    while let Some(before) =
        words.strip_suffix("OR").filter(|before| before.is_empty() || before.ends_with(char::is_whitespace))
    {
        words = before.trim_end();
    }
    words.to_owned()
}

/// Whether `from` and `to` are one person asked for as organizer or guest, as [`Criteria::typed`]
/// writes them.
fn is_who(from: &Term, to: &Term) -> bool {
    let as_typed = |term: &Term| !term.negated && term.phrase == term.value.contains(char::is_whitespace);
    from.field == Field::From && to.field == Field::To && from.value == to.value && as_typed(from) && as_typed(to)
}

/// What `term` looks for as it is typed, whether it is left out aside: in quotes where the word alone
/// would say something else, as `OR` does.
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
    let is_the_word = || {
        let read = SearchQuery::parse(&term.value).clauses;
        read == [[Term::new(term.value.as_str(), Field::Any)]]
    };
    let quoted = term.phrase || term.value.contains(char::is_whitespace) || (field.is_empty() && !is_the_word());
    if quoted { format!("{field}\"{}\"", term.value) } else { format!("{field}{}", term.value) }
}

/// `text` as one value: in quotes when it holds a space.
fn value(text: &str) -> String {
    if text.contains(char::is_whitespace) { format!("\"{text}\"") } else { text.to_owned() }
}

#[cfg(test)]
mod tests;
