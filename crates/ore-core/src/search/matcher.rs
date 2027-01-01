//! A parsed query checked against messages in memory: what the store's own search runs, and what
//! decides which words a result marks.

use std::borrow::Cow;
use std::cell::OnceCell;

use jiff::Timestamp;
use jiff::tz::TimeZone;

use super::text::{Folded, Needle, Reach, words};
use super::{BodyIndex, DateBound, Field, SearchQuery, Term, list_id};
use crate::{Address, Message};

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
    /// More bytes than this.
    larger: Option<u64>,
    /// Fewer bytes than this.
    smaller: Option<u64>,
}

/// A term as the words that must all be found in its field.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Compiled {
    field: Field,
    needles: Vec<Needle>,
    negated: bool,
}

impl Compiled {
    /// Whether all mail this term is met by meets `other` too.
    fn implies(&self, other: &Self) -> bool {
        let looks_for_more = || {
            let looked_for = |word: &Needle| self.needles.iter().any(|needle| needle.implies(word));
            self.field == other.field && !self.negated && !other.negated && other.needles.iter().all(looked_for)
        };
        self == other || looks_for_more()
    }
}

/// Whether `query` finds only mail `earlier` finds, as [`SearchQuery::narrows`] says.
pub(super) fn narrows(query: &SearchQuery, earlier: &SearchQuery) -> bool {
    /// Whether a filter asks what it did, or for something where nothing was asked.
    fn keeps<T: PartialEq>(filter: &Option<T>, earlier: &Option<T>) -> bool {
        earlier.is_none() || filter == earlier
    }
    let asked = groups(query);
    let is_still_asked = |earlier: &Vec<Compiled>| {
        let implies = |group: &Vec<Compiled>| group.iter().all(|term| earlier.iter().any(|other| term.implies(other)));
        asked.iter().any(implies)
    };
    query.location == earlier.location
        && earlier.outside.iter().all(|place| query.outside.contains(place))
        // Mail grows old enough to be before a span back from now as time goes by.
        && !matches!(earlier.before, Some(DateBound::Ago(..)))
        && keeps(&query.before, &earlier.before)
        && keeps(&query.after, &earlier.after)
        && keeps(&query.unread, &earlier.unread)
        && keeps(&query.flagged, &earlier.flagged)
        && keeps(&query.important, &earlier.important)
        && keeps(&query.muted, &earlier.muted)
        && keeps(&query.categories, &earlier.categories)
        && keeps(&query.attachment, &earlier.attachment)
        && keeps(&query.larger, &earlier.larger)
        && keeps(&query.smaller, &earlier.smaller)
        && groups(earlier).iter().all(is_still_asked)
}

impl Matcher {
    pub(super) fn new(query: &SearchQuery, now: Timestamp, tz: &TimeZone) -> Self {
        Self {
            groups: groups(query),
            after: query.after.and_then(|b| b.resolve(now, tz)),
            before: query.before.and_then(|b| b.resolve(now, tz)),
            unread: query.unread,
            flagged: query.flagged,
            attachment: query.attachment,
            larger: query.larger,
            smaller: query.smaller,
        }
    }

    /// Whether `message` is mail the query looks for, asking `bodies` for the words of its body.
    /// Where it is filed, and how the store keeps it ([`MailStore::stands`]), is the caller's to
    /// decide.
    ///
    /// [`MailStore::stands`]: crate::MailStore::stands
    pub fn matches(&self, message: &Message, bodies: &dyn BodyIndex) -> bool {
        self.admits(message) && self.weighs_enough(message) && self.finds(&Document::new(message, bodies))
    }

    /// Whether `message` is known to be of the size asked for. One of no known size, as a draft's
    /// and what a server doesn't say, is at least as large as the files it carries.
    fn weighs_enough(&self, message: &Message) -> bool {
        let files = || message.attachments.listed().iter().map(|file| file.size).sum();
        let (least, most) = (message.size.unwrap_or_else(files), message.size);
        self.larger.is_none_or(|larger| least > larger)
            && self.smaller.is_none_or(|smaller| most.is_some_and(|most| most < smaller))
    }

    /// Whether the query's words are in `document`, whatever it is: every group has a term whose
    /// words are all in its field, or, for a word left out, one whose words aren't. A query of no
    /// words finds everything.
    pub fn finds(&self, document: &impl Searchable) -> bool {
        self.groups.iter().all(|group| {
            group.iter().any(|term| term.needles.iter().all(|needle| document.has(term.field, needle)) != term.negated)
        })
    }

    /// Whether the query looks for some word, rather than only leaving words out or only filtering.
    pub fn looks_for_words(&self) -> bool {
        self.groups.iter().flatten().any(|term| !term.negated)
    }

    /// Whether `message` meets all the query asks but its words: whether it is unread or flagged,
    /// has files, came within its dates, and is of the size asked for where its size is known (a
    /// server that found it weighed it). What a server found by its words, the store can still
    /// judge this much of.
    pub fn admits(&self, message: &Message) -> bool {
        let size = |within: &dyn Fn(u64) -> bool| message.size.is_none_or(within);
        self.unread.is_none_or(|unread| unread != message.is_read())
            && self.flagged.is_none_or(|flagged| flagged == message.is_flagged())
            && self.attachment.is_none_or(|attachment| attachment == message.has_files())
            && self.after.is_none_or(|after| message.received >= after)
            && self.before.is_none_or(|before| message.received < before)
            && size(&|size| self.larger.is_none_or(|larger| size > larger))
            && size(&|size| self.smaller.is_none_or(|smaller| size < smaller))
    }
}

/// `query`'s terms as needles, group by group, leaving out what holds nothing to look for.
fn groups(query: &SearchQuery) -> Vec<Vec<Compiled>> {
    // A one-character word beside longer ones is most likely the next word being typed, and
    // would match almost anything; a query of nothing else looks for them as whole words.
    let short_words_count = !query
        .terms()
        .filter(|t| !t.negated && t.field != Field::Filename)
        .any(|t| words(&t.value).any(|w| w.chars().count() >= 2));
    query
        .clauses
        .iter()
        .map(|group| group.iter().filter_map(|t| compile(t, short_words_count)).collect::<Vec<_>>())
        .filter(|group| !group.is_empty())
        .collect()
}

/// The words and phrases of `query` a result marks in `field`, as they are looked for there.
pub(super) fn shown_words(query: &SearchQuery, field: Field) -> Vec<Needle> {
    query
        .terms()
        .filter(|term| !term.negated && (term.field == Field::Any || term.field == field))
        .filter_map(|term| compile(term, false))
        .flat_map(|term| term.needles)
        .filter(|needle| needle.text().chars().count() > 1)
        .collect()
}

/// The words and phrases `query` looks for in bodies, each once.
pub(super) fn body_needles(query: &SearchQuery) -> Vec<Needle> {
    let mut needles: Vec<Needle> = Vec::new();
    for term in groups(query).into_iter().flatten() {
        if Part::of(term.field).iter().any(|part| matches!(part, Part::Body)) {
            for needle in term.needles {
                if !needles.contains(&needle) {
                    needles.push(needle);
                }
            }
        }
    }
    needles
}

/// `term` as needles, or `None` when it holds nothing to look for.
fn compile(term: &Term, short_words_count: bool) -> Option<Compiled> {
    let value = if term.field == Field::List { Cow::Owned(list_id(&term.value)) } else { Cow::Borrowed(&term.value) };
    let needles: Vec<Needle> = if term.field == Field::Filename {
        Needle::new(&value, Reach::Inside).into_iter().collect()
    } else if term.phrase || term.negated {
        // A phrase, and a word left out, stand for themselves: "plan" leaves out "plans".
        Needle::new(&value, Reach::Whole).into_iter().collect()
    } else {
        words(&value)
            .filter_map(|w| match w.chars().count() {
                1 if short_words_count => Needle::new(w, Reach::Whole),
                1 => None,
                _ => Needle::new(w, Reach::Prefix),
            })
            .collect()
    };
    (!needles.is_empty()).then_some(Compiled { field: term.field, needles, negated: term.negated })
}

/// What a query's words can be looked for in: anything that can say whether one of its fields holds
/// a word. Folding each field once, with [`Folded`], spares folding it for every word.
pub trait Searchable {
    /// Whether `field` holds `needle`; [`Field::Any`] is everywhere a word can be.
    fn has(&self, field: Field, needle: &Needle) -> bool;
}

/// The parts of a message a term can be looked for in.
#[derive(Clone, Copy, Debug)]
enum Part {
    Held(Held),
    /// Kept apart from the message: its [`BodyIndex`] answers for it.
    Body,
}

/// The parts the message itself holds.
#[derive(Clone, Copy, Debug)]
enum Held {
    Subject,
    Sender,
    /// To, Cc and Bcc.
    Recipients,
    Copied,
    Blind,
    Files,
    List,
}

const HELD: usize = 7;

impl Part {
    fn of(field: Field) -> &'static [Part] {
        use Held::*;
        match field {
            Field::Any => {
                // Its index has looked in the body already: asked first, it spares folding the rest.
                &[Part::Body, Part::Held(Subject), Part::Held(Sender), Part::Held(Recipients), Part::Held(Files)]
            }
            Field::From => &[Part::Held(Sender)],
            Field::To => &[Part::Held(Recipients)],
            Field::Cc => &[Part::Held(Copied)],
            Field::Bcc => &[Part::Held(Blind)],
            Field::Subject => &[Part::Held(Subject)],
            Field::Filename => &[Part::Held(Files)],
            Field::List => &[Part::Held(List)],
        }
    }
}

/// One message, each part it holds folded the first time a term looks in it.
struct Document<'a> {
    message: &'a Message,
    bodies: &'a dyn BodyIndex,
    folded: [OnceCell<Folded>; HELD],
}

impl<'a> Document<'a> {
    fn new(message: &'a Message, bodies: &'a dyn BodyIndex) -> Self {
        Self { message, bodies, folded: Default::default() }
    }

    fn part_has(&self, part: Part, needle: &Needle) -> bool {
        match part {
            Part::Held(held) => self.folded[held as usize].get_or_init(|| self.fold(held)).contains(needle),
            Part::Body => self.bodies.has(self.message.id, needle),
        }
    }

    fn fold(&self, part: Held) -> Folded {
        let m = self.message;
        match part {
            Held::Subject => Folded::new(&m.subject),
            Held::Sender => people([&*m.from]),
            Held::Recipients => people(m.to.iter().chain(m.cc.iter()).chain(m.bcc.iter())),
            Held::Copied => people(m.cc.iter()),
            Held::Blind => people(m.bcc.iter()),
            Held::Files => Folded::of(m.files().flat_map(|file| [file.name.as_str(), "\n"])),
            Held::List => Folded::new(m.list_id.as_deref().unwrap_or_default()),
        }
    }
}

impl Searchable for Document<'_> {
    fn has(&self, field: Field, needle: &Needle) -> bool {
        Part::of(field).iter().any(|part| self.part_has(*part, needle))
    }
}

/// Names and addresses, each its own word run.
fn people<'a>(addresses: impl IntoIterator<Item = &'a Address, IntoIter: Clone>) -> Folded {
    Folded::of(addresses.into_iter().flat_map(|address| [address.name.as_str(), " <", &address.email, ">, "]))
}
