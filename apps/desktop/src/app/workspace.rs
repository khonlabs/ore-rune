//! The window's tabs and the panes side by side in each ([`Workspace`]), and the mail each tab is
//! about. The app holds where the person is in the mail of the tab that shows, its scope, its
//! search and what is chosen in it ([`Place`]); turning to another tab leaves that with the tab
//! left, and takes up where the person was in the other ([`App::arrive`]).
//!
//! Panes come as they are needed: a message opened shows in the page, a mailbox chosen in the
//! list, a message written in a pane of its own. What each shows is its feature's; what opening
//! and closing one means for it is here.

use ore_core::selection::Event;
use ore_core::{MessageId, Scope, Selection};
use ore_feature_assistant as assistant;
use ore_feature_composer as composer;
use ore_feature_home as home;
use ore_feature_message_list as message_list;
use ore_feature_notes as notes;
use ore_feature_sidebar as sidebar;
use ore_feature_workspace::{Adds, Fit, Place, Shows, Stand, TabId, Visit, Way};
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
        let has_mail = [Shows::List, Shows::Page, Shows::Glance].into_iter().any(|shows| tab.has_open(shows));
        if in_calendar || (tab.has_open(Shows::Calendar) && !has_mail) { Half::Calendar } else { Half::Mail }
    }

    /// Whether the window has its panes to show: not before there is an account, nor while no mail
    /// is open.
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
        let wanted: &[Shows] = match half {
            Half::Mail => &[Shows::Page, Shows::List],
            Half::Calendar => &[Shows::Calendar],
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
        let place = Place::default();
        let panes: &[Shows] = match half {
            Half::Mail => &[Shows::List, Shows::Page],
            Half::Calendar => &[Shows::Calendar],
        };
        self.open_tab(panes, place);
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

    /// Opens a tab of `panes` on the mail at `place`, and shows it.
    fn open_tab(&mut self, panes: &[Shows], place: Place) {
        let leaving = self.place();
        self.workspace.open_tab(panes, place.clone(), leaving);
        self.arrive(place);
    }

    /// Opens another tab, home, the keyboard in its field.
    pub(crate) fn new_tab(&mut self) {
        self.open_tab(&[], Place::default());
        home::focus(self);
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

    /// Closes `tab`: the messages being written in it are kept in Drafts. One that can be kept
    /// nowhere asks first, and keeps the tab open meanwhile.
    pub(crate) fn close_tab(&mut self, tab: TabId) {
        let Some(closing) = self.workspace.tabs().iter().find(|each| each.id == tab) else { return };
        let drafts: Vec<u64> = closing.panes().iter().filter_map(|pane| draft_in(pane.shows)).collect();
        for draft in drafts {
            if let Some(composer) = self.dock.numbered(draft) {
                composer::close(self, composer);
            }
            if self.dock.numbered(draft).is_some() {
                return;
            }
        }
        let Some((closed, place)) = self.workspace.close_tab(tab) else { return };
        self.homes.closed(closed.id);
        for pane in closed.panes() {
            if let Shows::Note(note) = pane.shows {
                notes::closed(self, note);
            }
        }
        if let Some(place) = place {
            self.arrive(place);
        }
    }

    /// Closes the pane of `shows` and what it holds. The page's message closes with it.
    pub(crate) fn close_pane(&mut self, shows: Shows) {
        match shows {
            Shows::Draft(number) => match self.dock.numbered(number) {
                Some(composer) => composer::close(self, composer),
                None => self.workspace.close(shows),
            },
            Shows::Chat => assistant::close(self),
            Shows::Note(note) => {
                self.workspace.close(shows);
                notes::closed(self, note);
            }
            Shows::Page => {
                self.choose(Event::Clear);
                self.workspace.close(shows);
            }
            _ => self.workspace.close(shows),
        }
    }

    /// Closes what the person is in, as ⌘W does: the pane they used last where several stand side
    /// by side, else the tab. Once only home is left, or before there are panes, the window.
    pub(crate) fn close_current(&mut self, tx: &mut Tx) {
        if !self.has_panes() {
            return tx.close_window();
        }
        let tab = self.workspace.tab();
        let Some(used) = tab.focused().map(|pane| pane.shows) else { return };
        let open = tab.panes().iter().filter(|pane| pane.stand == Stand::Open).count();
        if open > 1 {
            self.close_pane(used);
        } else if self.workspace.tabs().len() > 1 {
            self.close_tab(self.workspace.tab().id);
        } else if tab.panes().len() > 1 || used != Shows::Page || !self.selection.is_empty() {
            self.close_pane(used);
        } else {
            tx.close_window();
        }
    }

    /// Goes one place `way` along where the tab that shows has been, past the messages gone since.
    /// False when there is nowhere to go.
    pub(crate) fn go(&mut self, way: Way) -> bool {
        while let Some(visit) = self.workspace.go(way) {
            let mail_gone = visit.open.is_some_and(|message| self.store.message(message).is_none());
            let mailbox_gone = matches!(visit.scope, Scope::Mailbox(id) if self.store.mailbox(id).is_none());
            if mail_gone || mailbox_gone {
                continue;
            }
            self.open_scope(visit.scope);
            match visit.open {
                Some(message) => self.open_message(message),
                None => self.choose(Event::Clear),
            }
            return true;
        }
        false
    }

    /// Adds `what` to the tab that shows, beside what it has.
    pub(crate) fn add(&mut self, what: Adds) {
        match what {
            Adds::Message => {
                self.new_message();
            }
            Adds::Calendar | Adds::Pane(Shows::Calendar) => self.show_half(Half::Calendar),
            Adds::Pane(Shows::Chat) => {
                assistant::open(self);
            }
            Adds::Note => self.new_note(),
            Adds::Pane(Shows::Autopilot) => self.open_autopilot(Vec::new()),
            Adds::Pane(Shows::Page) => {
                self.workspace.open(Shows::Page);
                home::focus(self);
            }
            Adds::Pane(shows) => {
                self.workspace.open(shows);
            }
        }
    }

    /// Has the rest of the window follow its panes, once what the person did has been done: the
    /// sidebar turns to what the list shows, where they are in the mail joins the way back, the
    /// composer in front is the one they used last of those that show, and the calendar keeps time
    /// while it does. True when that changed what the window shows.
    pub(super) fn follow_panes(&mut self, tx: &mut Tx) -> bool {
        let turned = sidebar::follow(self, tx);
        if let Some(visit) = Visit::of(self.scope, &self.selection) {
            self.workspace.follow(visit);
        }
        self.recents.follow(&self.store, self.selection.open());
        let pane = self.workspace.tab().focused();
        let used = pane.and_then(|pane| draft_in(pane.shows)).and_then(|number| self.dock.numbered(number));
        let has_keyboard = pane.is_some_and(|pane| tx.focus_within(&pane.id.key("pane")));
        match (self.dock.front(), used) {
            (front, Some(used)) if front != Some(used) && has_keyboard => self.dock.came_into(used),
            (front, Some(used)) if front != Some(used) => self.dock.bring_forward(used),
            (Some(front), None) if !self.shows_pane(Shows::Draft(front.number())) => self.dock.put_away(front),
            _ => {}
        }
        self.follow_calendar_pane();
        turned
    }
}

/// The number of the composer a pane of `shows` is for, where it is for one.
fn draft_in(shows: Shows) -> Option<u64> {
    match shows {
        Shows::Draft(number) => Some(number),
        _ => None,
    }
}

#[cfg(test)]
mod tests;
