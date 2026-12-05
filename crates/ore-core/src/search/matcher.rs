//! A parsed query checked against messages in memory: what the store's own search runs, and what
//! decides which words a result marks.

use std::borrow::Cow;
use std::cell::OnceCell;

use jiff::Timestamp;
use jiff::tz::TimeZone;

use super::text::{Folded, Needle, Reach, words};
use super::{Field, SearchQuery, Term};
use crate::{Address, Body, Message};

/// A query made ready to check messages against: its words folded and its dates placed, once for
/// every message it is checked against.
#[derive(Clone, Debug)]
pub struct Matcher {
    /// Every group must match; a group matches when any of its terms does.
    groups: Vec<Vec<Compiled>>,
    after: Option<Timestamp>,
    before: Option<Timestamp>,
    unread: Option<bool>,
    flagged: Option<bool>,
    attachment: Option<bool>,
}

/// A term as the words that must all be found in its field.
#[derive(Clone, Debug)]
struct Compiled {
    field: Field,
    needles: Vec<Needle>,
    negated: bool,
}

impl Matcher {
    pub(super) fn new(query: &SearchQuery, now: Timestamp, tz: &TimeZone) -> Self {
        // A one-character word beside longer ones is most likely the next word being typed, and
        // would match almost anything; a query of nothing else looks for them as whole words.
        let short_words_count = !query
            .terms()
            .filter(|t| !t.negated && t.field != Field::Filename)
            .any(|t| words(&t.value).any(|w| w.chars().count() >= 2));
        let groups = query
            .clauses
            .iter()
            .map(|group| group.iter().filter_map(|t| compile(t, short_words_count)).collect::<Vec<_>>())
            .filter(|group| !group.is_empty())
            .collect();
        Self {
            groups,
            after: query.after.and_then(|b| b.resolve(now, tz)),
            before: query.before.and_then(|b| b.resolve(now, tz)),
            unread: query.unread,
            flagged: query.flagged,
            attachment: query.attachment,
        }
    }

    /// Whether `message` is mail the query looks for, reading `body` when it has been fetched and
    /// the preview when not. Where it is filed is the caller's to decide.
    pub fn matches(&self, message: &Message, body: Option<&Body>) -> bool {
        if self.unread.is_some_and(|unread| unread == message.is_read())
            || self.flagged.is_some_and(|flagged| flagged != message.is_flagged())
            || self.attachment.is_some_and(|attachment| attachment != message.has_files())
            || self.after.is_some_and(|after| message.received < after)
            || self.before.is_some_and(|before| message.received >= before)
        {
            return false;
        }
        let document = Document::new(message, body);
        self.groups.iter().all(|group| group.iter().any(|term| document.has(term) != term.negated))
    }
}

/// `term` as needles, or `None` when it holds nothing to look for.
fn compile(term: &Term, short_words_count: bool) -> Option<Compiled> {
    let needles: Vec<Needle> = if term.field == Field::Filename {
        Needle::new(&term.value, Reach::Inside).into_iter().collect()
    } else if term.phrase || term.negated {
        // A phrase, and a word left out, stand for themselves: "plan" leaves out "plans".
        Needle::new(&term.value, Reach::Whole).into_iter().collect()
    } else {
        words(&term.value)
            .filter_map(|w| match w.chars().count() {
                1 if short_words_count => Needle::new(w, Reach::Whole),
                1 => None,
                _ => Needle::new(w, Reach::Prefix),
            })
            .collect()
    };
    (!needles.is_empty()).then_some(Compiled { field: term.field, needles, negated: term.negated })
}

/// The parts of a message a term can be looked for in.
#[derive(Clone, Copy, Debug)]
enum Part {
    Subject,
    Sender,
    /// To, Cc and Bcc.
    Recipients,
    Copied,
    Body,
    Files,
}

const PARTS: usize = 6;

impl Part {
    fn of(field: Field) -> &'static [Part] {
        match field {
            Field::Any => &[Part::Subject, Part::Sender, Part::Recipients, Part::Body],
            Field::From => &[Part::Sender],
            Field::To => &[Part::Recipients],
            Field::Cc => &[Part::Copied],
            Field::Subject => &[Part::Subject],
            Field::Filename => &[Part::Files],
        }
    }
}

/// One message, each part folded the first time a term looks in it.
struct Document<'a> {
    message: &'a Message,
    body: Option<&'a Body>,
    folded: [OnceCell<Folded>; PARTS],
}

impl<'a> Document<'a> {
    fn new(message: &'a Message, body: Option<&'a Body>) -> Self {
        Self { message, body, folded: Default::default() }
    }

    /// Whether every word of `term` is somewhere in its field.
    fn has(&self, term: &Compiled) -> bool {
        let parts = Part::of(term.field);
        term.needles.iter().all(|needle| parts.iter().any(|part| self.part(*part).contains(needle)))
    }

    fn part(&self, part: Part) -> &Folded {
        self.folded[part as usize].get_or_init(|| Folded::new(&self.text(part)))
    }

    fn text(&self, part: Part) -> Cow<'a, str> {
        let m = self.message;
        match part {
            Part::Subject => Cow::Borrowed(&m.subject),
            Part::Sender => people(std::slice::from_ref(&m.from)),
            Part::Recipients => people(&[m.to.as_slice(), &m.cc, &m.bcc].concat()),
            Part::Copied => people(&m.cc),
            Part::Body => Cow::Borrowed(self.body.map_or(m.preview.as_str(), |b| b.plain.as_str())),
            Part::Files => Cow::Owned(m.files().map(|f| f.name.as_str()).collect::<Vec<_>>().join("\n")),
        }
    }
}

/// Names and addresses, each its own word run.
fn people(addresses: &[Address]) -> Cow<'static, str> {
    Cow::Owned(addresses.iter().map(|a| format!("{} <{}>", a.name, a.email)).collect::<Vec<_>>().join(", "))
}
