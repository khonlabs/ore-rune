//! What one event after another says alike, kept once: a calendar's years are in a zone or two, and
//! with the same few dozen people.

use std::sync::Arc;

use foldhash::HashSet;

use crate::event::Event;

/// Each name said, once: an event says it by the same `Arc` as every other that does.
#[derive(Clone, Debug, Default)]
pub(super) struct Names(HashSet<Arc<str>>);

impl Names {
    /// Has `event` say by what is kept here every name one before it said too, and keeps the rest for
    /// those after it.
    pub fn share(&mut self, event: &mut Event) {
        for name in event.shared_names() {
            match self.0.get(name) {
                Some(same) => name.clone_from(same),
                None => _ = self.0.insert(Arc::clone(name)),
            }
        }
    }

    /// Forgets the names no event says any more.
    pub fn forget_unsaid(&mut self) {
        self.0.retain(|name| Arc::strong_count(name) > 1);
    }
}

#[cfg(test)]
mod tests;
