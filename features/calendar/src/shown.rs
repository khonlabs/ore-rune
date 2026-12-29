//! Where the page put each event when it was last drawn: the first place it drew it, for the page
//! it drew. The details of the event whose details show hang from there, and the keyboard goes
//! through these events alone, as the person sees them: a month folds a crowded day's away, and
//! the year draws none but those of the day listed beside it. And where it drew the ghost of what
//! is carried or placed, from which the quick editor hangs. The month and the schedule draw as they
//! are scrolled, and say themselves where ([`month::place`], [`schedule::place`]).

use std::collections::HashMap;

use ore_calendar::event::EventId;
use ore_calendar::time::EventTime;
use rune::Tx;

use crate::details::Hang;
use crate::drawn::Drawn;
use crate::{CalendarHalf, Kind, Page, month, schedule};

/// Where the page drew an event first: as the element keyed `key`, its details hanging `hang`
/// from there.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Place {
    pub(crate) key: String,
    pub(crate) hang: Hang,
    /// The line of a list the event is in, by its key: the list builds only those near what shows, so
    /// far from there the event is reached by way of its line. None on a page drawn whole.
    pub(crate) line: Option<String>,
}

impl Place {
    /// The element keyed `key`, on a page drawn whole.
    pub(crate) fn new(key: &str, hang: Hang) -> Self {
        Self { key: key.to_owned(), hang, line: None }
    }

    /// Scrolls the page until the event shows, building it first where it isn't yet.
    pub(crate) fn scroll_into_view(&self, tx: &mut Tx) {
        tx.scroll_into_view(match &self.line {
            Some(line) => format!("{line}/{}", self.key),
            None => self.key.clone(),
        });
    }
}

/// What the page drew when it was last drawn.
#[derive(Debug, Default)]
pub(crate) struct Shown {
    /// The page drawn; None while what a search finds shows in its place.
    page: Option<Page>,
    places: HashMap<EventId, Place>,
    /// Where it first drew the ghost of what a drag carries, or of the event the quick editor is
    /// open on.
    ghost: Option<Place>,
}

impl Shown {
    /// Forgets what was drawn, as `page` is about to be drawn; None as what a search finds is.
    pub(crate) fn redraw(&mut self, page: Option<&Page>) {
        self.places.clear();
        self.ghost = None;
        if self.page.as_ref() != page {
            self.page = page.cloned();
        }
    }

    /// Notes that the page drew `id` as the element keyed `key`; only the first place counts.
    fn note(&mut self, id: &EventId, key: &str, hang: Hang) {
        if !self.places.contains_key(id) {
            self.places.insert(id.clone(), Place::new(key, hang));
        }
    }

    /// Notes that the page drew the ghost as the element keyed `key`; only the first place counts.
    fn note_ghost(&mut self, key: &str, hang: Hang) {
        self.ghost.get_or_insert_with(|| Place::new(key, hang));
    }

    /// Where `page` drew the ghost first, when it was last drawn.
    pub(crate) fn ghost(&self, page: &Page) -> Option<&Place> {
        self.ghost.as_ref().filter(|_| self.page.as_ref() == Some(page))
    }

    /// Where `page` drew `id` first, when it was last drawn: None when it drew none of it, or
    /// `page` isn't the page last drawn.
    fn place(&self, page: &Page, id: &EventId) -> Option<&Place> {
        self.places.get(id).filter(|_| self.page.as_ref() == Some(page))
    }
}

impl CalendarHalf {
    /// Where the page draws event `id` of `drawn` first: None where it draws none of it, as a month
    /// that folds a crowded day away, or while what a search finds shows in its place. The month and
    /// the schedule build what they draw as it comes near what shows, after the page is drawn, so they
    /// say where they will.
    pub(crate) fn place(&self, drawn: &Drawn, id: &EventId) -> Option<Place> {
        let page = self.browsing.page();
        match page.kind() {
            _ if self.is_searching() => None,
            Kind::Schedule => schedule::place(page, drawn, id),
            Kind::Month => month::place(self, drawn, id).or_else(|| self.shown.borrow().place(page, id).cloned()),
            Kind::Day | Kind::Week | Kind::Year => self.shown.borrow().place(page, id).cloned(),
        }
    }

    /// Where the page draws the ghost of an event at `time` first, what a drag carries or the quick
    /// editor is open on: None where it draws none of it.
    pub(crate) fn ghost_place(&self, time: &EventTime) -> Option<Place> {
        let page = self.browsing.page();
        match page.kind() {
            _ if self.is_searching() => None,
            Kind::Month => month::ghost_place(self, time),
            Kind::Day | Kind::Week | Kind::Year | Kind::Schedule => self.shown.borrow().ghost(page).cloned(),
        }
    }

    /// Notes that the page drew event `id` as the element keyed `key`: its details hang from the
    /// first place the page draws it, `hang` from there, and the keyboard may pick it.
    pub(crate) fn drew(&self, id: &EventId, key: &str, hang: Hang) {
        self.shown.borrow_mut().note(id, key, hang);
    }

    /// Notes that the page drew the ghost as the element keyed `key`: the quick editor hangs from
    /// the first place the page draws it, `hang` from there.
    pub(crate) fn drew_ghost(&self, key: &str, hang: Hang) {
        self.shown.borrow_mut().note_ghost(key, hang);
    }
}

#[cfg(test)]
mod tests;
