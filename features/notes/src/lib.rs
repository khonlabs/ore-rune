//! Notes: a page to jot on beside the mail, as many as the person likes, kept on this computer
//! alone. A note is plain text named by its first line; nothing is asked before one begins, and
//! one left blank goes as its pane closes. From its bar the person goes to another, copies it, or
//! carries it into a message.
//!
//! What is written is handed to the host to keep a moment after the typing stops
//! ([`take_due`]), and at once as a note is left ([`take_all`]).

#![forbid(unsafe_code)]

mod keeping;
mod page;

use ore_core::{MailStore, Note, NoteChange, NoteId};
use ore_ui::{Scheme, format};
use rune::{El, TextEdit};

use keeping::{Event, Keeping};

/// What notes need from the app that embeds it.
pub trait NotesHost: 'static {
    fn notes(&self) -> &Notes;
    fn notes_mut(&mut self) -> &mut Notes;
    fn store(&self) -> &MailStore;
    /// Shows `to` in the pane that shows `from`.
    fn turn_note(&mut self, from: NoteId, to: NoteId);
    /// `note` is gone: its pane goes with it.
    fn note_deleted(&mut self, note: NoteId);
    /// Begins a message that says `text`.
    fn write_message(&mut self, text: String);
}

/// The person's notes, and what is being done with them.
#[derive(Debug, Default)]
pub struct Notes {
    /// The notes, in no order of their own.
    notes: Vec<Writing>,
    /// The notes forgotten that the disk hasn't been told of.
    forgotten: Vec<NoteId>,
    open: Open,
}

/// One note, and where the person is in it.
#[derive(Debug)]
struct Writing {
    note: Note,
    /// What the page shows: the note's text, as it is being written.
    field: TextEdit,
    keeping: Keeping,
}

/// What is open over a note.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Open {
    #[default]
    Nothing,
    /// The list of notes to go to, from this one.
    List(NoteId),
    /// The question whether to delete this one.
    Deleting(NoteId),
}

impl Notes {
    fn writing(&self, note: NoteId) -> Option<&Writing> {
        self.notes.iter().find(|writing| writing.note.id == note)
    }

    fn writing_mut(&mut self, note: NoteId) -> Option<&mut Writing> {
        self.notes.iter_mut().find(|writing| writing.note.id == note)
    }

    /// Whether there is such a note.
    pub fn has(&self, note: NoteId) -> bool {
        self.writing(note).is_some()
    }

    /// What `note` is called: by its first line, once it has one.
    pub fn title(&self, note: NoteId) -> String {
        let title = self.writing(note).and_then(|writing| writing.note.title());
        title.unwrap_or_else(|| "New Note".to_owned())
    }

    /// The notes with anything in them, the one written in last first.
    fn written(&self) -> Vec<&Note> {
        let mut written: Vec<&Note> =
            self.notes.iter().map(|writing| &writing.note).filter(|note| !note.is_blank()).collect();
        written.sort_by_key(|note| std::cmp::Reverse((note.changed, note.id)));
        written
    }

    /// When the first note left to keep is due, on the window's clock.
    pub fn next_due(&self) -> Option<f64> {
        self.notes.iter().filter_map(|writing| writing.keeping.due()).min_by(f64::total_cmp)
    }

    /// Takes `note` out, for the disk to forget it.
    fn forget(&mut self, note: NoteId) {
        self.notes.retain(|writing| writing.note.id != note);
        self.forgotten.push(note);
    }

    /// What the disk is to do of what changed, those `ready` says are ready alone.
    fn take(&mut self, event: Event) -> Vec<NoteChange> {
        let forgotten = std::mem::take(&mut self.forgotten).into_iter().map(NoteChange::Forget);
        let mut changes: Vec<NoteChange> = forgotten.collect();
        for writing in &mut self.notes {
            if keeping::step(&mut writing.keeping, event) {
                let Note { id, .. } = writing.note;
                // One emptied is no note any more, though its page is open still.
                let kept = if writing.note.is_blank() {
                    NoteChange::Forget(id)
                } else {
                    NoteChange::Keep(writing.note.clone())
                };
                changes.push(kept);
            }
        }
        changes
    }
}

/// Takes in the notes the disk keeps, as Ore opens.
pub fn restore<H: NotesHost>(host: &mut H, kept: Vec<Note>) {
    let notes = host.notes_mut();
    *notes = Notes::default();
    notes.notes = kept
        .into_iter()
        .map(|note| Writing { field: TextEdit::new(note.text.clone()), note, keeping: Keeping::default() })
        .collect();
}

/// Begins a note, blank, the keyboard in it: one blank already is taken up again.
pub fn begin<H: NotesHost>(host: &mut H) -> NoteId {
    let notes = host.notes_mut();
    if let Some(blank) = notes.notes.iter_mut().find(|writing| writing.note.is_blank()) {
        blank.field.focused = true;
        return blank.note.id;
    }
    let last = notes.notes.iter().map(|writing| writing.note.id.0).max().unwrap_or_default();
    let id = NoteId(last + 1);
    let mut field = TextEdit::default();
    field.focused = true;
    notes.notes.push(Writing { note: Note::new(id, format::now()), field, keeping: Keeping::default() });
    id
}

/// Puts the keyboard in `note`.
pub fn focus<H: NotesHost>(host: &mut H, note: NoteId) {
    if let Some(writing) = host.notes_mut().writing_mut(note) {
        writing.field.focused = true;
    }
}

/// Writes `text` in `note`, as the person would, at `now` on the window's clock.
pub fn write<H: NotesHost>(host: &mut H, note: NoteId, text: &str, now: f64) {
    if let Some(writing) = host.notes_mut().writing_mut(note) {
        writing.field.insert(text);
        typed(host, note, now);
    }
}

/// `note`'s pane closed: one with nothing in it goes.
pub fn closed<H: NotesHost>(host: &mut H, note: NoteId) {
    let notes = host.notes_mut();
    if notes.writing(note).is_some_and(|writing| writing.note.is_blank()) {
        notes.forget(note);
    }
    notes.open = Open::Nothing;
}

/// What the disk is to do of the notes whose writing stopped a while ago, at `now` on the window's
/// clock.
pub fn take_due<H: NotesHost>(host: &mut H, now: f64) -> Vec<NoteChange> {
    host.notes_mut().take(Event::Looked { now })
}

/// What the disk is to do of every note that changed, however lately: the window is going.
pub fn take_all<H: NotesHost>(host: &mut H) -> Vec<NoteChange> {
    host.notes_mut().take(Event::Left)
}

/// What the page of `note` now says is what the note says.
fn typed<H: NotesHost>(host: &mut H, note: NoteId, now: f64) {
    let Some(writing) = host.notes_mut().writing_mut(note) else { return };
    if writing.note.text != writing.field.text {
        writing.note.text.clone_from(&writing.field.text);
        writing.note.changed = format::now();
        keeping::step(&mut writing.keeping, Event::Written { now });
    }
}

/// `note`'s page, filling its pane.
pub fn view<H: NotesHost>(host: &H, note: NoteId, scheme: &Scheme) -> Option<El> {
    page::view(host, note, scheme)
}

/// What `note`'s pane has in its bar, its menus in `layer`.
pub fn tools<H: NotesHost>(host: &H, note: NoteId, scheme: &Scheme, layer: &mut Vec<El>) -> El {
    page::tools(host, note, &scheme.kit, layer)
}

#[cfg(test)]
mod tests;
