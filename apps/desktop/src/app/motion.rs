//! What moves when no input in the window moved it. Rune lands such a change at once; the list is
//! where the person expects otherwise, and it moves as it does for their own changes
//! ([`message_list::Shown::moves_to`]): a row the servers take away fades where it stood and the
//! rows below glide up into its place, and a search's results crossfade in once they are all
//! found. Mail that comes lands in place: Rune holds still the rows of a list the person reads,
//! and the list brings them what came above those rows as they chose ([`message_list::came`]).
//! And Rune closes a leaving row's space at once when another change no input caused lands before
//! it has, a body from the disk or a server's news: the rows below then step up.

use ore_feature_message_list::{self as message_list, Shown};
use ore_feature_workspace::Shows;
use rune::Tx;

use super::{App, Mail};

impl App {
    /// What the list shows, while the window shows it.
    pub(super) fn list_on_screen(&self) -> Option<Shown> {
        let shown = self.shows_pane(Shows::List) && self.mail == Mail::Open && !self.store.accounts().is_empty();
        shown.then(|| message_list::shown(self))
    }

    /// Moves this change of the window's if it moved the list on screen, from `before`, what the
    /// list showed as the change began, and has the list take in the newer mail it brought.
    pub(super) fn move_list(&mut self, before: Option<Shown>, tx: &mut Tx) {
        let (Some(before), Some(after)) = (before, self.list_on_screen()) else { return };
        if before.moves_to(&after) {
            tx.animated();
        }
        message_list::came(self, &before, &after, tx);
    }
}

#[cfg(test)]
mod tests;
