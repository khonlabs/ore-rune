//! The window's tabs and the panes side by side in each ([`Workspace`]), and the mail each tab is
//! about. The app holds where the person is in the mail of the tab that shows, its scope, its
//! search and what is chosen in it ([`Place`]); turning to another tab leaves that with the tab
//! left, and takes up where the person was in the other ([`App::arrive`]).
//!
//! A tab opens on the mail's list, and panes come as they are needed: the page beside it for as long
//! as a message is open, or several are chosen, and the list for a mailbox chosen. What each shows is
//! its feature's; what opening and closing one means for it is here.
//!
//! The person can work without tabs ([`App::has_tabs`]): the window then has the one tab, and what
//! would open another opens its panes there instead, or isn't offered.

use ore_core::selection::Event;
use ore_core::{MessageId, Scope, Selection};
use ore_feature_assistant as assistant;
use ore_feature_message_list as message_list;
use ore_feature_settings::Spot;
use ore_feature_workspace::{Place, Shows, TabId};
use rune::Tx;

use super::{App, Half, Mail};
use crate::shell::{self, room};

mod kept;

pub(crate) use kept::KeptWorkspace;

/// What the close key, ⌘W, closes as the window stands.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Closes {
    /// The tab that shows; the last one starts over on every Inbox, so that the window keeps it.
    Tab,
    /// Nothing: the last tab is on every Inbox already.
    Nothing,
    /// The window, which shows no tabs.
    Window,
}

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
        let fit = room::fit(self, self.window_width);
        tab.pane_showing(shows).is_some_and(|pane| fit.shown.contains(&pane))
    }

    /// Whether the person sees the mail that is chosen: in the list, or open in the page.
    pub(crate) fn shows_mail(&self) -> bool {
        [Shows::List, Shows::Page].into_iter().any(|shows| self.shows_pane(shows))
    }

    /// Whether the person has the page before them: Ore in front, the page showing, and nothing asked
    /// of them over it, nor Settings or a sheet.
    pub(crate) fn sees_page(&self) -> bool {
        self.focused && self.has_panes() && self.shows_pane(Shows::Page) && !shell::asking(self)
    }

    /// Goes to the mail, or to the calendar: where the tab that shows has it, else the first tab
    /// that does, else a new one; without tabs, beside what the one tab shows.
    pub(crate) fn show_half(&mut self, half: Half) {
        if self.half() == half {
            return;
        }
        let (wanted, opens): (&[Shows], Shows) = match half {
            Half::Mail => (&[Shows::Page, Shows::List], Shows::List),
            Half::Calendar => (&[Shows::Calendar], Shows::Calendar),
        };
        let here = wanted.iter().copied().find(|&shows| self.workspace.tab().pane_showing(shows).is_some());
        if let Some(shows) = here {
            self.workspace.open(shows);
            return;
        }
        if !self.has_tabs() {
            self.workspace.open(opens);
            return;
        }
        if let Some((tab, shows)) = wanted.iter().find_map(|&shows| Some((self.workspace.tab_showing(shows)?, shows))) {
            self.show_tab(tab);
            self.workspace.open(shows);
            return;
        }
        self.open_tab(&[opens], Place::default());
    }

    /// Whether the window works in tabs, as the person chose: a strip of them across its top. Off,
    /// it has the one, and nothing opens another.
    pub(crate) fn has_tabs(&self) -> bool {
        self.choices.window_tabs
    }

    /// Leaves the window the tab that shows alone where the person works without tabs: as Ore
    /// starts, and as they turn tabs off.
    pub(crate) fn keep_to_one_tab(&mut self) {
        if !self.has_tabs() {
            self.workspace.close_others();
        }
    }

    /// Opens Settings at the switch that turns the tabs off, for the person to turn them off there
    /// and know where to turn them back on: the tabs' menu sends them.
    pub(crate) fn show_tabs_setting(&mut self, tx: &mut Tx) {
        ore_feature_settings::open_at(self, Spot::WindowTabs, tx);
    }

    /// Where the person is in the mail of the tab that shows.
    pub(crate) fn place(&self) -> Place {
        Place {
            scope: self.scope,
            search: message_list::searched(self).to_owned(),
            selection: self.selection.clone(),
            conversation: self.reader.conversation().clone(),
        }
    }

    /// Takes up where the person was in a tab's mail: at `place`, as far as it is still there. The
    /// message open there shows in place rather than coming in again, its conversation as they left
    /// it: what came into it since is read as they see it ([`App::follow_conversation`]).
    pub(crate) fn arrive(&mut self, place: Place) {
        let Place { scope, search, selection, conversation } = place;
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
        self.reader.leave();
        if selection.messages().all(|message| self.store.message(message).is_some()) {
            self.selection = selection;
            self.reader.take_up(conversation);
        }
        self.workspace.follow(&self.selection);
    }

    /// Opens a tab of `panes`, the mail's list where that is none, on the mail at `place`, and shows
    /// it. False, and nothing opens, where the person works without tabs.
    fn open_tab(&mut self, panes: &[Shows], place: Place) -> bool {
        if !self.has_tabs() {
            return false;
        }
        let leaving = self.place();
        self.workspace.open_tab(panes, place.clone(), leaving);
        self.arrive(place);
        true
    }

    /// Opens another tab, on every Inbox. False where the person works without tabs.
    pub(crate) fn new_tab(&mut self) -> bool {
        self.open_tab(&[], Place::default())
    }

    /// Opens `message` in a tab of its own, from where the list shows it. Nothing once it is gone,
    /// nor where the person works without tabs.
    pub(crate) fn open_in_tab(&mut self, message: MessageId) {
        let Some(scope) = self.scope_showing(message) else { return };
        let place = Place { scope, selection: Selection::One(message), ..Place::default() };
        if self.open_tab(&[Shows::Page], place) {
            self.open_message(message);
        }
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

    /// Closes `tab`; the only one starts over on every Inbox instead, nothing chosen.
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

    /// Closes the pane of `shows` and what it holds. The page goes with the message open in it, as
    /// Escape closes that.
    pub(crate) fn close_pane(&mut self, shows: Shows) {
        match shows {
            Shows::Chat => assistant::close(self),
            Shows::Page => self.choose(Event::Close),
            Shows::List | Shows::Calendar => self.workspace.close(shows),
        }
    }

    /// What ⌘W closes now. With tabs it never closes the window: pressed once too often, it would
    /// take Ore with it.
    pub(crate) fn closes(&self) -> Closes {
        if !self.has_tabs() || !self.has_panes() {
            Closes::Window
        } else if self.workspace.tabs().len() == 1 && self.is_at_start() {
            Closes::Nothing
        } else {
            Closes::Tab
        }
    }

    /// Whether the tab that shows is as a new one opens: on the list of every Inbox alone, searched
    /// for nothing. A message chosen in it would have its page there too.
    fn is_at_start(&self) -> bool {
        self.workspace.tab().panes().map(|pane| pane.shows).eq([Shows::List])
            && self.scope == Scope::AllInboxes
            && message_list::searched(self).is_empty()
    }

    /// Closes what ⌘W does ([`App::closes`]). False when that is nothing.
    pub(crate) fn close_current(&mut self, tx: &mut Tx) -> bool {
        match self.closes() {
            Closes::Tab => self.close_tab(self.workspace.tab().id),
            Closes::Nothing => return false,
            Closes::Window => tx.close_window(),
        }
        true
    }
}

#[cfg(test)]
mod tests;
