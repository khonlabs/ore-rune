//! The person's notes in the window: each in a pane of its own, kept by the disk thread beside
//! the mail.

use ore_core::{Note, NoteId};
use ore_feature_notes as notes;
use ore_feature_workspace::Shows;
use rune::{Tx, WakeKey};

use super::App;

/// Wakes the window when a note left a while ago is due to be kept.
const NOTE_DUE: WakeKey = WakeKey::new(11);

impl App {
    /// Begins a note in a pane of its own.
    pub(crate) fn new_note(&mut self) {
        let note = notes::begin(self);
        self.show_note(note);
    }

    /// Shows `note`: where it is open already, in its own tab, else beside what the tab has.
    pub(crate) fn show_note(&mut self, note: NoteId) {
        let shows = Shows::Note(note);
        if let Some(tab) = self.workspace.tab_showing(shows) {
            self.show_tab(tab);
        }
        self.workspace.open(shows);
        notes::focus(self, note);
    }

    /// Has the pane that shows `from` show `to` instead: where that is open already, the person
    /// goes there.
    pub(crate) fn turn_note(&mut self, from: NoteId, to: NoteId) {
        let elsewhere = self.workspace.tab_showing(Shows::Note(to)).is_some();
        let pane = self.workspace.tab().pane_showing(Shows::Note(from));
        match pane.filter(|_| !elsewhere) {
            Some(pane) => {
                self.workspace.turn(pane, Shows::Note(to));
            }
            None => self.show_note(to),
        }
    }

    /// Takes in the notes the disk keeps, and closes the panes kept for notes that are gone.
    pub(super) fn take_notes(&mut self, kept: Vec<Note>) {
        notes::restore(self, kept);
        let panes = self.workspace.tabs().iter().flat_map(|tab| tab.panes());
        let open: Vec<NoteId> = panes
            .filter_map(|pane| match pane.shows {
                Shows::Note(note) => Some(note),
                _ => None,
            })
            .collect();
        for note in open.into_iter().filter(|&note| !self.notes.has(note)).collect::<Vec<_>>() {
            self.workspace.close(Shows::Note(note));
        }
    }

    /// Has the disk keep the notes whose writing paused, at `now` on the window's clock, and wakes
    /// the window for the next.
    pub(super) fn poll_notes(&mut self, now: f64, tx: &mut Tx) {
        let changes = notes::take_due(self, now);
        self.disk.keep_notes(changes);
        match self.notes.next_due() {
            Some(due) => tx.wake_at_key(NOTE_DUE, due),
            None => tx.cancel_wake(NOTE_DUE),
        }
    }

    /// Has the disk keep every note as it now reads: the window is going.
    pub(super) fn keep_notes(&mut self) {
        let changes = notes::take_all(self);
        self.disk.keep_notes(changes);
    }
}

#[cfg(test)]
mod tests;
