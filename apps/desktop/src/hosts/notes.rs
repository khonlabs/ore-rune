//! The person's notes, over the app's state: each in a pane, and what it says in a message.

use ore_core::{MailStore, NoteId};
use ore_feature_composer::{self as composer, Request};
use ore_feature_notes::{Notes, NotesHost};
use ore_feature_workspace::Shows;

use crate::App;

impl NotesHost for App {
    fn notes(&self) -> &Notes {
        &self.notes
    }

    fn notes_mut(&mut self) -> &mut Notes {
        &mut self.notes
    }

    fn store(&self) -> &MailStore {
        &self.store
    }

    fn turn_note(&mut self, from: NoteId, to: NoteId) {
        App::turn_note(self, from, to);
    }

    fn note_deleted(&mut self, note: NoteId) {
        self.workspace.close(Shows::Note(note));
    }

    fn write_message(&mut self, text: String) {
        let prefill = ore_core::Prefill { account: self.shown_account(), body: text, ..ore_core::Prefill::default() };
        composer::open(self, Request::New(Box::new(prefill)));
    }
}
