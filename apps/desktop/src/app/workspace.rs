//! The window's tabs and the panes side by side in each ([`Workspace`]), and the mail each tab is
//! about. The app holds where the person is in the mail of the tab that shows, its scope, its
//! search and what is chosen in it ([`Place`]); turning to another tab leaves that with the tab
//! left, and takes up where the person was in the other ([`App::arrive`]).
//!
//! A tab opens on the mail, its list beside the page, and panes come as they are needed: a message
//! opened shows in the page, a mailbox chosen in the list. What each shows is its feature's; what
//! opening and closing one means for it is here.

use ore_core::selection::Event;
use ore_core::{MessageId, Scope, Selection};
use ore_feature_assistant as assistant;
use ore_feature_message_list as message_list;
use ore_feature_workspace::{Fit, Place, Shows, TabId};
use rune::Tx;

use super::{App, Half, Mail};
use crate::shell::room;

mod kept;

pub(crate) use kept::KeptWorkspace;

impl App {
    /// What the window's keys, its menus and the sidebar are about: the calendar while the person
    /// is in it, or it is all there is beside what goes with either, and the mail otherwise.
    pub(crate) fn half(&self) -> Half {
        let tab = self.workspace.tab();
        let in_calendar = tab.focused().is_some_and(|pane| pane.shows == Shows::Calendar);
        if in_calendar || (tab.has_open(Shows::Calendar) && !self.has_mail()) { Half::Calendar } else { Half::Mail }
    }

    /// Whether the tab that shows has mail among its panes, whichever of them the person is in.
    pub(crate) fn has_mail(&self) -> bool {
        [Shows::List, Shows::Page].into_iter().any(|shows| self.workspace.tab().has_open(shows))
    }

    /// Whether the window has its panes to show: not while no mail is open, nor where it welcomes
    /// the person instead.
    pub(crate) fn has_panes(&self) -> bool {
        self.mail == Mail::Open && !self.welcomes()
    }

    /// Whether the window shows `shows`: in a pane of the tab that shows, neither put away nor
    /// waiting for room.
    pub(crate) fn shows_pane(&self, shows: Shows) -> bool {
        let tab = self.workspace.tab();
        let fit = Fit::of(tab, room::for_panes(self, self.window_width));
        tab.pane_showing(shows).is_some_and(|pane| fit.shown.contains(&pane))
    }

    /// Whether the person sees the mail that is chosen: in the list, or open in the page.
    pub(crate) fn shows_mail(&self) -> bool {
        [Shows::List, Shows::Page].into_iter().any(|shows| self.shows_pane(shows))
    }

    /// Goes to the mail, or to the calendar: where the tab that shows has it, else the first tab
    /// that does, else a new one.
    pub(crate) fn show_half(&mut self, half: Half) {
        if self.half() == half {
            return;
        }
        let (wanted, opens): (&[Shows], &[Shows]) = match half {
            Half::Mail => (&[Shows::Page, Shows::List], &[]),
            Half::Calendar => (&[Shows::Calendar], &[Shows::Calendar]),
        };
        let here = wanted.iter().copied().find(|&shows| self.workspace.tab().pane_showing(shows).is_some());
        if let Some(shows) = here {
            self.workspace.open(shows);
            return;
        }
        if let Some((tab, shows)) = wanted.iter().find_map(|&shows| Some((self.workspace.tab_showing(shows)?, shows))) {
            self.show_tab(tab);
            self.workspace.open(shows);
            return;
        }
        self.open_tab(opens, Place::default());
    }

    /// Where the person is in the mail of the tab that shows.
    pub(crate) fn place(&self) -> Place {
        Place { scope: self.scope, search: message_list::searched(self).to_owned(), selection: self.selection.clone() }
    }

    /// Takes up where the person was in a tab's mail: at `place`, as far as it is still there. The
    /// message open there shows in place rather than coming in again.
    pub(crate) fn arrive(&mut self, place: Place) {
        let Place { scope, search, selection } = place;
        self.selection = Selection::None;
        self.scope = match scope {
            Scope::Mailbox(id) if self.store.mailbox(id).is_none() => Scope::AllInboxes,
            scope => scope,
        };
        self.forget_failed_older();
        if search.is_empty() {
            message_list::end_search(self);
        } else {
            message_list::search_for(self, &search);
        }
        if selection.messages().all(|message| self.store.message(message).is_some()) {
            self.selection = selection;
        }
        self.reader.leave();
    }

    /// Opens a tab of `panes`, the list beside the page where that is none, on the mail at `place`,
    /// and shows it.
    fn open_tab(&mut self, panes: &[Shows], place: Place) {
        let leaving = self.place();
        self.workspace.open_tab(panes, place.clone(), leaving);
        self.arrive(place);
    }

    /// Opens another tab, on every Inbox.
    pub(crate) fn new_tab(&mut self) {
        self.open_tab(&[], Place::default());
    }

    /// Opens `message` in a tab of its own, from where the list shows it. Nothing once it is gone.
    pub(crate) fn open_in_tab(&mut self, message: MessageId) {
        let Some(scope) = self.scope_showing(message) else { return };
        self.open_tab(&[Shows::Page], Place { scope, ..Place::default() });
        self.open_message(message);
    }

    pub(crate) fn show_tab(&mut self, tab: TabId) {
        let leaving = self.place();
        if let Some(place) = self.workspace.show_tab(tab, leaving) {
            self.arrive(place);
        }
    }

    /// Shows the tab `by` places along the strip. False when there is no other.
    pub(crate) fn step_tab(&mut self, by: isize) -> bool {
        let next = self.workspace.neighbour(by);
        let other = next != self.workspace.tab().id;
        self.show_tab(next);
        other
    }

    /// Closes `tab`, unless it is the only one.
    pub(crate) fn close_tab(&mut self, tab: TabId) {
        if let Some(place) = self.workspace.close_tab(tab) {
            self.arrive(place);
        }
    }

    /// Opens a pane of `shows` in the tab that shows, beside its others.
    pub(crate) fn open_pane(&mut self, shows: Shows) {
        match shows {
            Shows::Chat => {
                assistant::open(self);
            }
            Shows::List | Shows::Page | Shows::Calendar => {
                self.workspace.open(shows);
            }
        }
    }

    /// Closes the pane of `shows` and what it holds: the page's message closes with it.
    pub(crate) fn close_pane(&mut self, shows: Shows) {
        match shows {
            Shows::Chat => assistant::close(self),
            Shows::Page => {
                self.choose(Event::Clear);
                self.workspace.close(shows);
            }
            Shows::List | Shows::Calendar => self.workspace.close(shows),
        }
    }

    /// Closes the tab that shows, as ⌘W does in a browser, and the window with the last one.
    pub(crate) fn close_current(&mut self, tx: &mut Tx) {
        if self.has_panes() && self.workspace.tabs().len() > 1 {
            self.close_tab(self.workspace.tab().id);
        } else {
            tx.close_window();
        }
    }
}

#[cfg(test)]
mod tests;
