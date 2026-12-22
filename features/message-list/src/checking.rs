//! Gmail's keys for checking rows without opening them: x checks the row the keyboard is on, j
//! and k move the keyboard among rows while several are checked, o opens the row it is on, and *
//! with a letter checks a kind of row ([`Pick`]).

use ore_core::MessageId;
use ore_core::selection::Event as Choice;
use ore_ui::format;

use crate::row::Gist;
use crate::{MessageListHost, as_chosen, choose, rows};

/// The rows * with a letter checks, of those the list shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Pick {
    /// Every row: * then a.
    All,
    /// None, the list's place kept: * then n.
    None,
    /// The read rows: * then r.
    Read,
    /// The unread rows: * then u.
    Unread,
    /// The flagged rows: * then s.
    Flagged,
    /// The rows not flagged: * then t.
    Unflagged,
}

impl Pick {
    /// Whether a row is of the kind, by what it shows.
    fn takes(self, shown: &Gist) -> bool {
        match self {
            Self::All => true,
            Self::None => false,
            Self::Read => !shown.unread,
            Self::Unread => shown.unread,
            Self::Flagged => shown.flagged,
            Self::Unflagged => !shown.flagged,
        }
    }
}

/// Checks the row the keyboard is on, or unchecks it: x. See [`Choice::Check`]. Returns whether
/// what is chosen changed; false with the keyboard on no row.
pub fn check<H: MessageListHost>(host: &mut H) -> bool {
    let selection = host.selection();
    let Some(row) = selection.focus().or(selection.closed()) else { return false };
    choose(host, Choice::Check(row))
}

/// Moves the keyboard `by` rows down (up, when negative), the checked rows kept checked, or opens
/// the row there while one or none is open: j and k. See [`Choice::Cursor`]. Returns whether
/// anything moved.
pub fn move_on<H: MessageListHost>(host: &mut H, by: isize) -> bool {
    let before = host.selection().focus();
    choose(host, Choice::Cursor(by)) || host.selection().focus() != before
}

/// Opens the row the keyboard is on, on its own: o, or Return. False when it is open already, or
/// the keyboard is on no row.
pub fn open<H: MessageListHost>(host: &mut H) -> bool {
    let selection = host.selection();
    let Some(row) = selection.focus().or(selection.closed()) else { return false };
    choose(host, Choice::Choose(row))
}

/// Checks the rows of kind `pick` the list shows, and no others: * with a letter. Returns whether
/// what is chosen changed.
pub fn pick<H: MessageListHost>(host: &mut H, pick: Pick) -> bool {
    let (store, now) = (host.store(), format::now());
    let of_kind =
        |row: &MessageId| store.message(*row).is_some_and(|message| pick.takes(&Gist::shown(host, message, now)));
    let picked = rows(host).iter().copied().filter(of_kind).map(|row| as_chosen(host, row)).collect();
    choose(host, Choice::Pick(picked))
}

#[cfg(test)]
mod tests;
