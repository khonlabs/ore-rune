//! Search, as typed in the search field with Gmail's operators. Each place that searches compiles
//! the parsed query for itself: the store in memory, the local full-text index, a server.
//!
//! Supports free text, `"exact phrases"`, `-excluded` terms, `OR` between terms, `from:` `to:`
//! `cc:` `bcc:` `subject:` `filename:` `list:`, `has:attachment`, `larger:`/`smaller:`/`size:` (`5M`, `200K`, bytes),
//! `is:unread|read|flagged|starred|unflagged|important|muted`, `category:primary|promotions|social|updates|forums`,
//! `in:<role>|snoozed|anywhere|<label>`, `label:<role>|<label>`, `after:`/`before:` (`2026/01/31`, `2026-01-31`, or a
//! Buddhist Era year such as `2569/01/31`) and `newer_than:`/`older_than:` (`3d`, `2m`, `1y`).

mod bodies;
mod excerpt;
mod index;
mod matcher;
mod parse;
mod text;

#[cfg(test)]
mod tests;

use jiff::civil::Date;
use jiff::tz::TimeZone;
use jiff::{Span, Timestamp};

pub use bodies::{BodyHits, BodyIndex, BodyTexts};
pub use excerpt::excerpt;
pub use index::{IndexText, Lookup};
pub use matcher::{Matcher, Searchable};
pub use text::{Folded, Needle, Reach, fold, word_ranges};
pub(crate) use text::{is_thai, is_word_char, words};

use crate::{Categories, Mailbox, MailboxRole};

#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub struct SearchQuery {
    /// Every group must match, and a group matches when any of its terms does: `a b OR c` is
    /// `[[a], [b, c]]`. An excluded term always stands in a group of its own.
    pub clauses: Vec<Vec<Term>>,
    /// Mail on or after this, inclusive.
    pub after: Option<DateBound>,
    /// Mail before this, exclusive.
    pub before: Option<DateBound>,
    /// `in:`, overriding the scope the search started from.
    pub location: Option<Location>,
    /// `-in:` and `-label:`: mail in none of these.
    pub outside: Vec<Location>,
    /// `is:unread` (true) or `is:read` (false).
    pub unread: Option<bool>,
    /// `is:flagged` (true) or `is:unflagged` (false).
    pub flagged: Option<bool>,
    /// `is:important` (true) or `-is:important` (false).
    pub important: Option<bool>,
    /// `is:muted` (true) or `-is:muted` (false).
    pub muted: Option<bool>,
    /// `category:`: mail the Inbox's tabs sort into one of these.
    pub categories: Option<Categories>,
    /// `has:attachment` (true) or `-has:attachment` (false).
    pub attachment: Option<bool>,
    /// `larger:` (or `size:`): mail of more bytes than this.
    pub larger: Option<u64>,
    /// `smaller:`: mail of fewer bytes than this.
    pub smaller: Option<u64>,
}

/// One word, address or phrase the person is looking for, or leaving out.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Term {
    pub field: Field,
    pub value: String,
    /// Typed in quotes: its words must stand together, in order.
    pub phrase: bool,
    /// Typed with a leading `-`: mail containing it is left out.
    pub negated: bool,
}

impl Term {
    pub fn new(value: impl Into<String>, field: Field) -> Self {
        Self { field, value: value.into(), phrase: false, negated: false }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Field {
    /// Anywhere: subject, people, body, the names of files.
    Any,
    From,
    To,
    Cc,
    /// Known for mail sent from here only, as Gmail's `bcc:` is.
    Bcc,
    Subject,
    Filename,
    /// The mailing list mail came through, by its name or its address ([`list_id`]).
    List,
}

/// A mailing list's address, as typed after `list:`, the way its `List-Id` header writes it: a dot
/// in place of the `@` (`users@lists.example` is `users.lists.example`).
pub fn list_id(typed: &str) -> String {
    typed.replace('@', ".")
}

/// Where `in:` or `label:` looks.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Location {
    /// Every account's mailbox with this role.
    Role(MailboxRole),
    /// Every account's snoozed mail.
    Snoozed,
    /// Everywhere, Trash and Junk included.
    Anywhere,
    /// Every account's label or folder of this name, as Gmail's `label:` reads it ([`names`]).
    Label(String),
}

impl Location {
    /// Whether what it looks for is what is filed in `mailbox`: never for a place that is no one
    /// mailbox's.
    pub fn is(&self, mailbox: &Mailbox) -> bool {
        match self {
            Self::Role(role) => mailbox.role == *role,
            Self::Label(label) => names(label, mailbox),
            Self::Snoozed | Self::Anywhere => false,
        }
    }
}

/// Whether `mailbox` is a label or folder of the person's that `label`, as typed after `label:`,
/// names: its name or its whole path, letters in any case, and a space, a slash or an underscore
/// typed as a hyphen, as Gmail writes them (`label:my-projects` for "My Projects").
pub fn names(label: &str, mailbox: &Mailbox) -> bool {
    let folded = |text: &str| -> String {
        text.trim()
            .chars()
            .map(|c| if matches!(c, ' ' | '/' | '_') { '-' } else { c })
            .collect::<String>()
            .to_lowercase()
    };
    let wanted = folded(label);
    mailbox.role == MailboxRole::Custom
        && !wanted.is_empty()
        && (folded(&mailbox.name) == wanted || (!mailbox.path.is_empty() && folded(&mailbox.path.join("/")) == wanted))
}

/// A date bound as typed: a calendar day, or a span back from whenever the search runs, so the
/// same text always parses to an equal query.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum DateBound {
    Day(Date),
    Ago(i32, Unit),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Unit {
    Day,
    Month,
    Year,
}

impl DateBound {
    /// The moment the bound stands for: the start of the day in `tz`, or `now` less the span. None for one
    /// before any time there is, which bounds nothing.
    pub fn resolve(self, now: Timestamp, tz: &TimeZone) -> Option<Timestamp> {
        match self {
            Self::Day(date) => date.to_zoned(tz.clone()).ok().map(|z| z.timestamp()),
            Self::Ago(count, unit) => {
                let span = match unit {
                    Unit::Day => Span::new().try_days(count),
                    Unit::Month => Span::new().try_months(count),
                    Unit::Year => Span::new().try_years(count),
                };
                now.to_zoned(tz.clone()).checked_sub(span.ok()?).ok().map(|z| z.timestamp())
            }
        }
    }
}

impl SearchQuery {
    /// Parses what was typed. Never fails: text that isn't an operator is searched for as words.
    pub fn parse(input: &str) -> Self {
        parse::parse(input)
    }

    /// What was typed as searches of its own, one for each word, phrase and operator.
    pub fn parse_each(input: &str) -> Vec<Self> {
        parse::parse_each(input)
    }

    /// The query with each of `own`, the person's addresses, in place of `me` as whom mail is from or
    /// to (`from:me`), as Gmail reads it: a word like any other elsewhere, and in quotes.
    pub fn read_by(mut self, own: &[&str]) -> Self {
        let is_me = |term: &Term| {
            let is_who = matches!(term.field, Field::From | Field::To | Field::Cc | Field::Bcc);
            is_who && !term.phrase && term.value.eq_ignore_ascii_case("me")
        };
        if own.is_empty() || !self.terms().any(is_me) {
            return self;
        }
        let each = |term: Term| -> Vec<Term> {
            if !is_me(&term) {
                return vec![term];
            }
            own.iter().map(|own| Term { value: (*own).to_owned(), phrase: true, ..term.clone() }).collect()
        };
        for clause in std::mem::take(&mut self.clauses) {
            let terms: Vec<Term> = clause.into_iter().flat_map(each).collect();
            // From none of them is not from one, and not from another.
            if terms.iter().any(|term| term.negated) {
                self.clauses.extend(terms.into_iter().map(|term| vec![term]));
            } else {
                self.clauses.push(terms);
            }
        }
        self
    }

    pub fn is_empty(&self) -> bool {
        self.clauses.is_empty() && !self.has_filters()
    }

    /// Anything besides text narrows the search.
    pub fn has_filters(&self) -> bool {
        self.after.is_some()
            || self.before.is_some()
            || self.location.is_some()
            || !self.outside.is_empty()
            || self.unread.is_some()
            || self.flagged.is_some()
            || self.important.is_some()
            || self.muted.is_some()
            || self.categories.is_some()
            || self.attachment.is_some()
            || self.larger.is_some()
            || self.smaller.is_some()
    }

    /// Every term, group by group.
    pub fn terms(&self) -> impl Iterator<Item = &Term> {
        self.clauses.iter().flatten()
    }

    /// The query made ready to check messages against, its relative dates counted back from
    /// `now` and its days starting at midnight in `tz`.
    pub fn matcher(&self, now: Timestamp, tz: &TimeZone) -> Matcher {
        Matcher::new(self, now, tz)
    }

    /// Whether the query finds only mail that `earlier` finds, asked from the same place at or after it
    /// of the same mail, as one typed on from it does: a search among what that found finds it all. False
    /// where that takes more than reading the two to tell.
    pub fn narrows(&self, earlier: &Self) -> bool {
        matcher::narrows(self, earlier)
    }

    /// The words and phrases the query looks for in bodies, each once: for an index to find
    /// ahead of a search, as [`BodyHits`] holds them.
    pub fn body_needles(&self) -> Vec<Needle> {
        matcher::body_needles(self)
    }

    /// Whether the query says enough to send to a server while the person is still typing: a
    /// term of three characters or more, or only filters. A shorter one waits for Return.
    pub fn is_specific_enough_for_server(&self) -> bool {
        self.terms().any(|t| !t.negated && t.value.chars().count() >= 3)
            || (self.clauses.is_empty() && self.has_filters())
    }

    /// The words and phrases a result marks as found in `field` (`Any` for the body): what the
    /// query looks for there, free text in every field. One character would mark most of a line,
    /// so it marks nothing.
    pub fn shown_words(&self, field: Field) -> Vec<Needle> {
        matcher::shown_words(self, field)
    }
}
