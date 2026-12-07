//! The messages beside the one the reader opens, fetched ahead so that stepping through the list
//! opens each at once, and offline. Each time the message open changes, the disk is asked which
//! of the [`REACH`] rows either side of it have no body here; those its server has, and whose files
//! are small enough to fetch ahead, download after any the reader or a composer waits for.

use ore_core::MessageId;
use ore_feature_message_list as message_list;

use super::Wanted;
use super::downloads::fetches_ahead;
use crate::app::App;

/// How many rows either side of the message open are fetched ahead.
const REACH: usize = 2;

/// The message the rows beside it were last fetched around.
#[derive(Debug, Default)]
pub(crate) struct Nearby {
    around: Option<MessageId>,
}

impl Nearby {
    /// `open`, the message open now, once each time it changes: none while it stays the same, or
    /// no message is open.
    fn moved(&mut self, open: Option<MessageId>) -> Option<MessageId> {
        if self.around == open {
            return None;
        }
        self.around = open;
        open
    }
}

/// The rows either side of `open` in `rows`, out to [`REACH`], nearest first and the one after it
/// before the one before: +1, −1, +2, −2. None when `open` isn't a row.
fn beside(open: MessageId, rows: &[MessageId]) -> Vec<MessageId> {
    let Some(at) = rows.iter().position(|&row| row == open) else { return Vec::new() };
    (1..=REACH)
        .flat_map(|step| [at.checked_add(step), at.checked_sub(step)])
        .filter_map(|row| rows.get(row?).copied())
        .collect()
}

impl App {
    /// Asks the disk which rows beside the message open have no body here, once each time the
    /// message open changes; they come back to [`fetch_nearby`](Self::fetch_nearby).
    pub(crate) fn look_nearby(&mut self) {
        let Some(open) = self.nearby.moved(self.selection.open()) else { return };
        let near: Vec<MessageId> = beside(open, &message_list::rows(self))
            .into_iter()
            .filter(|&message| self.store.message(message).is_some_and(fetches_ahead))
            .collect();
        if !near.is_empty() {
            self.disk.without_bodies(near);
        }
    }

    /// `messages`, beside the message open, have no body here: downloads each its server has,
    /// after any the reader or a composer waits for. Quietly: no one waits for these.
    pub(crate) fn fetch_nearby(&mut self, messages: Vec<MessageId>) {
        for message in messages {
            self.syncs.download(&self.store, message, Wanted::Ahead);
        }
    }
}

#[cfg(test)]
mod tests;
