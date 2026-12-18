//! How the list moves from what it showed to what it shows next, whatever changed it. What the
//! person does moves as they do it; what comes on its own, from the servers or the disk, moves
//! the same way when the window asks ([`Shown::moves_to`]): rows that leave fade and the rest
//! glide into place, rows in a new order slide, and another list (another scope, another tab of
//! the Inbox) crossfades in. An edited search
//! swaps its rows at once, and rows that only look different (read, flagged) stay still. Rows that
//! come land in place: Rune holds still the rows of a list the person reads, and what comes above
//! them is brought to the person as they chose ([`crate::came`]).

use std::rc::Rc;

use ore_core::{Gathering, SearchQuery, Timestamp};

use crate::{List, MessageListHost, list, newer, rows};

/// What the list shows: which list, the search it shows, and its rows, newest first, the first
/// dated `top`.
#[derive(Clone, Debug)]
pub struct Shown {
    pub(crate) list: List,
    query: Option<Rc<SearchQuery>>,
    pub(crate) rows: Rc<Gathering>,
    /// When the first row was last added to: rows dated after it are newer than the top.
    pub(crate) top: Option<Timestamp>,
}

/// How the list went from one [`Shown`] to the next.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Change {
    /// Another list: it crossfades in.
    Replace,
    /// The search edited: its rows swap at once.
    Refine,
    /// Rows came, went or changed order: they glide into place.
    Rearrange,
    /// The same rows, whatever changed in how they look: nothing moves.
    Refresh,
}

impl Change {
    fn between(before: &Shown, after: &Shown) -> Self {
        if before.list != after.list {
            Self::Replace
        } else if before.query != after.query {
            Self::Refine
        } else if before.rows.rows() != after.rows.rows() {
            Self::Rearrange
        } else {
            Self::Refresh
        }
    }
}

impl Shown {
    /// Whether the list moves on its way to `next`: its rows glide, or `next` crossfades in.
    pub fn moves_to(&self, next: &Self) -> bool {
        matches!(Change::between(self, next), Change::Replace | Change::Rearrange)
    }
}

/// What the list shows now.
pub fn shown<H: MessageListHost>(host: &H) -> Shown {
    let rows = rows(host);
    Shown {
        list: list(host),
        query: host.message_list().search.shown().map(|found| Rc::clone(&found.query)),
        top: rows.first().and_then(|row| newer::dated(host.store(), *row)),
        rows,
    }
}

#[cfg(test)]
mod tests;
