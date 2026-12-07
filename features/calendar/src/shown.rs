//! Where the page put each event when it was last drawn: the first place it drew it, for the page
//! it drew. The details of the event whose details show hang from there, and the keyboard goes
//! through these events alone, as the person sees them: a month folds a crowded day's away, and
//! the year draws none but those of the day listed beside it.

use std::collections::HashMap;

use ore_calendar::event::EventId;

use crate::details::Hang;
use crate::{CalendarHalf, Page};

/// Where the page drew an event first: as the element keyed `key`, its details hanging `hang`
/// from there.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Place {
    pub(crate) key: String,
    pub(crate) hang: Hang,
}

/// What the page drew when it was last drawn.
#[derive(Debug, Default)]
pub(crate) struct Shown {
    /// The page drawn; None while what a search finds shows in its place.
    page: Option<Page>,
    places: HashMap<EventId, Place>,
}

impl Shown {
    /// Forgets what was drawn, as `page` is about to be drawn; None as what a search finds is.
    pub(crate) fn redraw(&mut self, page: Option<&Page>) {
        self.places.clear();
        if self.page.as_ref() != page {
            self.page = page.cloned();
        }
    }

    /// Notes that the page drew `id` as the element keyed `key`; only the first place counts.
    fn note(&mut self, id: &EventId, key: &str, hang: Hang) {
        if !self.places.contains_key(id) {
            self.places.insert(id.clone(), Place { key: key.to_owned(), hang });
        }
    }

    /// Where `page` drew `id` first, when it was last drawn: None when it drew none of it, or
    /// `page` isn't the page last drawn.
    pub(crate) fn place(&self, page: &Page, id: &EventId) -> Option<&Place> {
        self.places.get(id).filter(|_| self.page.as_ref() == Some(page))
    }
}

impl CalendarHalf {
    /// Notes that the page drew event `id` as the element keyed `key`: its details hang from the
    /// first place the page draws it, `hang` from there, and the keyboard may pick it.
    pub(crate) fn drew(&self, id: &EventId, key: &str, hang: Hang) {
        self.shown.borrow_mut().note(id, key, hang);
    }
}

#[cfg(test)]
mod tests;
