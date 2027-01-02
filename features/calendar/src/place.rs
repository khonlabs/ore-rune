//! Where the page draws an event: the first place it draws it. The details of the event whose
//! details show hang from there, and the keyboard goes through the events drawn somewhere alone, as
//! the person sees them: a month folds a crowded day's away, and the year draws none but those of
//! the day listed beside it. And where the page lifts the ghost of what is carried or placed, from
//! which the quick editor hangs. Each view says where from the layout it draws by, whether it has
//! drawn it yet or not.

use ore_calendar::event::EventId;
use ore_calendar::time::EventTime;
use rune::Tx;

use crate::details::Hang;
use crate::drawn::Drawn;
use crate::{CalendarHalf, Kind, aside, month, schedule, time_grid};

/// Where the page draws an event first: as the element keyed `key`, its details hanging `hang`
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
    pub(crate) fn new(key: String, hang: Hang) -> Self {
        Self { key, hang, line: None }
    }

    /// Scrolls the page until the event shows, building it first where it isn't yet.
    pub(crate) fn scroll_into_view(&self, tx: &mut Tx) {
        tx.scroll_into_view(match &self.line {
            Some(line) => format!("{line}/{}", self.key),
            None => self.key.clone(),
        });
    }
}

impl CalendarHalf {
    /// Where the page draws event `id` of `drawn` first: None where it draws none of it, as a month
    /// that folds a crowded day away, or while what a search finds shows in its place.
    pub(crate) fn place(&self, drawn: &Drawn, id: &EventId) -> Option<Place> {
        let page = self.browsing.page();
        match page.kind() {
            _ if self.is_searching() => None,
            Kind::Day | Kind::Week => time_grid::place(self, drawn, id),
            Kind::Month => month::place(self, drawn, id).or_else(|| aside::place(self, drawn, id)),
            Kind::Year => aside::place(self, drawn, id),
            Kind::Schedule => schedule::place(page, drawn, id),
        }
    }

    /// Where the page lifts the ghost of an event at `time` first, what a drag carries or the quick
    /// editor is open on: None where it lifts none of it.
    pub(crate) fn ghost_place(&self, time: &EventTime) -> Option<Place> {
        match self.browsing.kind() {
            _ if self.is_searching() => None,
            Kind::Day | Kind::Week => time_grid::ghost_place(self, time),
            Kind::Month => month::ghost_place(self, time),
            Kind::Year | Kind::Schedule => None,
        }
    }
}

#[cfg(test)]
mod tests;
