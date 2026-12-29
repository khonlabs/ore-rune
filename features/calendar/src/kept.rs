//! What a page works out part by part, a week or a year at a time: each part kept until what all of
//! them are worked out from changes, so scrolling on works out only what comes into sight.

use std::cell::RefCell;
use std::collections::BTreeMap;
use std::rc::Rc;

use jiff::tz::TimeZone;
use ore_calendar::store::CalendarStore;

/// What events are worked out from: the calendars as they are, the zone they are read in, and
/// whether declined invitations show.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Source {
    revision: u64,
    zone: TimeZone,
    declined: bool,
}

impl Source {
    pub(crate) fn new(store: &CalendarStore, zone: &TimeZone, declined: bool) -> Self {
        Self { revision: store.revision(), zone: zone.clone(), declined }
    }
}

/// The parts worked out, by what tells them apart.
#[derive(Debug)]
pub(crate) struct Kept<K, T> {
    from: RefCell<Option<Source>>,
    parts: RefCell<BTreeMap<K, Rc<T>>>,
}

impl<K, T> Default for Kept<K, T> {
    fn default() -> Self {
        Self { from: RefCell::default(), parts: RefCell::default() }
    }
}

impl<K: Ord, T> Kept<K, T> {
    /// The part `key`, worked out from `source` by `work_out` unless it is kept already. Another
    /// source than the last lets go of every part.
    pub(crate) fn part(&self, source: Source, key: K, work_out: impl FnOnce() -> T) -> Rc<T> {
        if self.from.borrow().as_ref() != Some(&source) {
            self.parts.borrow_mut().clear();
            *self.from.borrow_mut() = Some(source);
        }
        if let Some(part) = self.parts.borrow().get(&key) {
            return Rc::clone(part);
        }
        let part = Rc::new(work_out());
        self.parts.borrow_mut().insert(key, Rc::clone(&part));
        part
    }

    /// Lets go of the parts `near` says are far from what shows.
    pub(crate) fn keep(&self, near: impl Fn(&K) -> bool) {
        self.parts.borrow_mut().retain(|key, _| near(key));
    }
}

#[cfg(test)]
mod tests;
