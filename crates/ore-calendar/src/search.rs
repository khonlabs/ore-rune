//! Finding events by what they say, typed as the mail's search field types it: words matched from
//! where they start, `"phrases"`, `-words` left out, `OR`, `subject:` for titles, `from:` for who
//! organized the event, `to:` and `cc:` for its guests, `filename:` for its files, and `after:` and
//! `before:` for the days it happens on (a series by its first time within them). What the mail's
//! syntax says of mailboxes and flags means nothing for events, and is passed over.
//!
//! Each event is listed once: a single event or an instance changed on its own by its own time, a
//! series by its next time, else by its last. An [`Index`] of the events keeps what it folds of
//! them for search from one search to the next, as the person types on.
//!
//! Ore keeps a calendar's events from a year back on. Older ones are found by asking its service,
//! whose own search looks for plain words alone ([`service_searches`]): what it finds is kept with
//! the rest, and searched here as they are.

use std::borrow::Cow;
use std::cell::OnceCell;
use std::cmp::Ordering;
use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use jiff::civil::Date;
use jiff::tz::TimeZone;
use jiff::{SignedDuration, Timestamp};
use ore_core::search::{DateBound, Field, Folded, Needle, SearchQuery, Searchable, Term};

use crate::calendar::CalendarId;
use crate::event::{Event, Response, Series, Status};
use crate::layout::days_of;
use crate::notes;
use crate::occurrence::{self, Occurrence};
use crate::time::{InstanceStart, Window};

mod criteria;
#[cfg(test)]
mod tests;

pub use criteria::Criteria;

/// What a search found, coming and past apart.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Found {
    /// Happening now or ahead, the soonest first.
    pub coming: Vec<Occurrence>,
    /// Over, the latest day first, each day's in the order they happened.
    pub past: Vec<Occurrence>,
}

impl Found {
    pub fn is_empty(&self) -> bool {
        self.coming.is_empty() && self.past.is_empty()
    }
}

/// The most events each of [`Found`]'s lists holds.
pub const MOST: usize = 100;

/// How far ahead of now a series is looked through for its next time, and behind now for its last:
/// two years, as far as the calendar is read either way and a little more. Within the days a search
/// names, which may never end, it is looked through this far at first.
const REACH: SignedDuration = SignedDuration::from_hours(2 * 366 * 24);

/// The shown calendars' events made ready to search: each part of an event folded for search the
/// first time a search looks in it, and kept for the searches after, as the person types on. Made
/// again whenever the events change.
pub struct Index {
    /// Single events, series and their changed instances, each with what of it is folded so far.
    events: Vec<Indexed>,
    /// The instances of each series with a row of their own, by calendar and series: the series
    /// passes over them.
    own_rows: HashMap<CalendarId, HashMap<String, HashSet<InstanceStart>>>,
    /// Each calendar's zone, which a timed series without one of its own counts in.
    zones: HashMap<CalendarId, TimeZone>,
    /// Each calendar's place: which of an event's copies stands for the others.
    order: HashMap<CalendarId, usize>,
}

impl Index {
    /// `events` as the store holds them: single events, series and their changed instances, those
    /// cancelled on their own among them.
    pub fn new(events: &[Arc<Event>], zones: HashMap<CalendarId, TimeZone>, order: HashMap<CalendarId, usize>) -> Self {
        let mut own_rows: HashMap<CalendarId, HashMap<String, HashSet<InstanceStart>>> = HashMap::new();
        for event in events {
            if let Series::Instance { series, start } = &event.series {
                own_rows.entry(event.calendar).or_default().entry(series.clone()).or_default().insert(*start);
            }
        }
        let events = events
            .iter()
            .filter(|event| event.status != Status::Cancelled)
            .map(|event| Indexed { event: Arc::clone(event), folded: Default::default() })
            .collect();
        Self { events, own_rows, zones, order }
    }

    /// The events `query` finds, as of `now`, their days read in `display`, the person's zone;
    /// invitations the person declined only where `declined`, as they show those. Copies of one
    /// event on several calendars are listed once. Dates alone find nothing: they narrow words.
    pub fn search(&self, query: &SearchQuery, now: Timestamp, display: &TimeZone, declined: bool) -> Found {
        let matcher = query.matcher(now, display);
        if !matcher.looks_for_words() {
            return Found::default();
        }
        let bound = |bound: Option<DateBound>| bound.and_then(|bound| bound.resolve(now, display));
        let within = match (bound(query.after), bound(query.before)) {
            (None, None) => None,
            (after, before) => Some(Window::new(after.unwrap_or(Timestamp::MIN), before.unwrap_or(Timestamp::MAX))),
        };
        if within.is_some_and(|within| within.start >= within.end) {
            return Found::default();
        }
        let found: Vec<Occurrence> = self
            .events
            .iter()
            .filter(|indexed| declined || indexed.event.my_response() != Some(Response::Declined))
            .filter(|indexed| matcher.finds(*indexed))
            .filter_map(|indexed| self.listed_by(&indexed.event, now, display, within))
            .collect();
        let ahead = Window::new(now, Timestamp::MAX);
        let (mut coming, mut past): (Vec<Listed>, Vec<Listed>) = occurrence::merging_copies(found, &self.order)
            .into_iter()
            .map(|occurrence| Listed::new(occurrence, display))
            .partition(|listed| ahead.touches(listed.window.start, listed.window.end));
        coming.sort_by(|a, b| a.in_time(b));
        coming.truncate(MOST);
        // The latest kept, then the latest day first, yet each day's events in the order they
        // happened, as a day reads.
        past.sort_by(|a, b| b.in_time(a));
        past.truncate(MOST);
        past.sort_by(|a, b| b.day.cmp(&a.day).then_with(|| a.in_time(b)));
        let listed = |found: Vec<Listed>| found.into_iter().map(|listed| listed.occurrence).collect();
        Found { coming: listed(coming), past: listed(past) }
    }

    /// The time `event` is listed by: its own, or a series' next within [`REACH`], else its last.
    /// Within the days a search names, its first time in them, and nothing when it has none.
    fn listed_by(
        &self,
        event: &Arc<Event>,
        now: Timestamp,
        display: &TimeZone,
        within: Option<Window>,
    ) -> Option<Occurrence> {
        let zone = |event: &Event| self.zones.get(&event.calendar).cloned();
        let own_rows = self.own_rows.get(&event.calendar).and_then(|series| series.get(event.remote.as_str()));
        let own_row = |start| own_rows.is_some_and(|starts| starts.contains(&start));
        let first_in = |window| occurrence::first_in(event, window, false, display, zone, own_row);
        match (within, &event.series) {
            (Some(within), Series::Recurring(_)) => {
                // Further each time, so that a series is placed little past where it is found.
                let mut from = within.start.max(event.time.window(display).start);
                let mut reach = REACH;
                while from < within.end {
                    let to = from.saturating_add(reach).map_or(within.end, |to| to.min(within.end));
                    let first = first_in(Window::new(from, to));
                    if first.is_some() {
                        return first;
                    }
                    (from, reach) = (to, reach.saturating_mul(2));
                }
                return None;
            }
            (Some(within), _) => return first_in(within),
            (None, Series::Recurring(_)) => {}
            (None, _) => {
                return Some(Occurrence::new(Arc::clone(event), event.time.clone(), event.series.instance_start()));
            }
        }
        let next = Window::new(now, now.saturating_add(REACH).unwrap_or(Timestamp::MAX));
        let last = Window::new(now.saturating_sub(REACH).unwrap_or(Timestamp::MIN), now);
        first_in(next).or_else(|| occurrence::first_in(event, last, true, display, zone, own_row))
    }
}

/// What to ask a calendar service's search for, so that what it finds holds every event `query`
/// finds: each a run of words for a search that looks for them in an event's title, place,
/// details and people, as Google Calendar's does. The words every event found holds are in each;
/// the first set of alternatives (`OR`) is asked once for each. Words left out, file names, which
/// such a search doesn't look in, and further alternatives aren't asked for, so it may find more
/// than `query` does: what it finds is searched here as the rest. Nothing when `query` names
/// nothing such a search can look for, or what no event has ([`Part::of`]).
pub fn service_searches(query: &SearchQuery) -> Vec<String> {
    let asked = |term: &Term| !term.negated && term.field != Field::Filename;
    let on_no_event = |term: &Term| !term.negated && Part::of(term.field).is_empty();
    if query.clauses.iter().any(|group| group.iter().all(on_no_event)) {
        return Vec::new();
    }
    let mut always: Vec<&str> = Vec::new();
    let mut either: Option<&[Term]> = None;
    for group in &query.clauses {
        match group.as_slice() {
            [term] => {
                if asked(term) {
                    always.push(&term.value);
                }
            }
            alternatives => {
                if either.is_none() && alternatives.iter().all(asked) {
                    either = Some(alternatives);
                }
            }
        }
    }
    let with = |alternative: Option<&str>| always.iter().copied().chain(alternative).collect::<Vec<_>>().join(" ");
    let mut searches: Vec<String> = match either {
        Some(alternatives) => alternatives.iter().map(|term| with(Some(&term.value))).collect(),
        None if always.is_empty() => Vec::new(),
        None => vec![with(None)],
    };
    let mut seen = HashSet::new();
    searches.retain(|search| seen.insert(search.clone()));
    searches
}

/// An occurrence found, with its place in time worked out once for sorting.
struct Listed {
    occurrence: Occurrence,
    window: Window,
    /// The day it starts on, in the person's zone.
    day: Date,
    title: String,
}

impl Listed {
    fn new(occurrence: Occurrence, display: &TimeZone) -> Self {
        let window = occurrence.time.window(display);
        let (day, _) = days_of(&occurrence.time, display);
        let title = occurrence.event.title.to_lowercase();
        Self { occurrence, window, day, title }
    }

    /// The earlier first; at the same time, by title without case, then by which event it is.
    fn in_time(&self, other: &Self) -> Ordering {
        self.window
            .start
            .cmp(&other.window.start)
            .then_with(|| self.title.cmp(&other.title))
            .then_with(|| self.occurrence.id().cmp(&other.occurrence.id()))
    }
}

/// The parts of an event a word can be looked for in.
#[derive(Clone, Copy, Debug)]
enum Part {
    Title,
    Place,
    Details,
    Organizer,
    Guests,
    Files,
}

const PARTS: usize = 6;

impl Part {
    fn of(field: Field) -> &'static [Part] {
        use Part::*;
        match field {
            Field::Any => &[Title, Place, Details, Organizer, Guests],
            Field::Subject => &[Title],
            Field::From => &[Organizer],
            Field::To | Field::Cc => &[Guests],
            // An invitation names no one blind, and comes through no mailing list.
            Field::Bcc | Field::List => &[],
            Field::Filename => &[Files],
        }
    }
}

/// One event, each part folded the first time a word is looked for in it.
struct Indexed {
    event: Arc<Event>,
    folded: [OnceCell<Folded>; PARTS],
}

impl Indexed {
    fn text(&self, part: Part) -> Cow<'_, str> {
        let event = &self.event;
        match part {
            Part::Title => Cow::Borrowed(&event.title),
            Part::Place => Cow::Borrowed(&event.location),
            Part::Details => Cow::Owned(notes::words(&event.details)),
            Part::Organizer => Cow::Owned(event.organizer.as_ref().map_or_else(String::new, |organizer| {
                person(organizer.name.as_deref(), organizer.email.as_deref().unwrap_or_default())
            })),
            Part::Guests => Cow::Owned(
                event
                    .attendees
                    .iter()
                    .map(|guest| person(guest.name.as_deref(), &guest.email))
                    .collect::<Vec<_>>()
                    .join(", "),
            ),
            Part::Files => {
                Cow::Owned(event.attachments.iter().map(|file| file.title.as_str()).collect::<Vec<_>>().join("\n"))
            }
        }
    }
}

impl Searchable for Indexed {
    fn has(&self, field: Field, needle: &Needle) -> bool {
        Part::of(field)
            .iter()
            .any(|&part| self.folded[part as usize].get_or_init(|| Folded::new(&self.text(part))).contains(needle))
    }
}

/// A name and an address, each its own run of words.
fn person(name: Option<&str>, email: &str) -> String {
    format!("{} <{email}>", name.unwrap_or_default())
}
