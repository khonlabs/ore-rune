use ore_core::fixture;
use ore_ui::{Contrast, Theme};
use rune::{Cx, Env, Key, KeyEvent, Mods, Runtime, col};

use super::*;

struct Host {
    theme: Theme,
    store: MailStore,
    notes: Notes,
    /// The note whose pane shows.
    shown: Option<NoteId>,
    written: Vec<String>,
}

impl NotesHost for Host {
    fn notes(&self) -> &Notes {
        &self.notes
    }

    fn notes_mut(&mut self) -> &mut Notes {
        &mut self.notes
    }

    fn store(&self) -> &MailStore {
        &self.store
    }

    fn turn_note(&mut self, _: NoteId, to: NoteId) {
        self.shown = Some(to);
    }

    fn note_deleted(&mut self, note: NoteId) {
        if self.shown == Some(note) {
            self.shown = None;
        }
    }

    fn write_message(&mut self, text: String) {
        self.written.push(text);
    }
}

fn host() -> Host {
    Host { theme: Theme::ore(), store: fixture::demo(), notes: Notes::default(), shown: None, written: Vec::new() }
}

fn draw(host: &Host, _: &mut Cx<Host>) -> El {
    let scheme = host.theme.scheme(true, Contrast::Standard);
    let mut layer = Vec::new();
    let mut pane = col().w_full().h_full();
    if let Some(note) = host.shown {
        pane = pane.child(tools(host, note, scheme, &mut layer)).children(view(host, note, scheme));
    }
    rune_kit::root(pane, layer)
}

/// A window on a note just begun.
fn window() -> (Runtime<Host>, NoteId) {
    let mut host = host();
    let note = begin(&mut host);
    host.shown = Some(note);
    let mut rt = Runtime::new(host, draw, (480.0, 640.0), Env { system_dark: true, scale: 1.0 });
    rest(&mut rt);
    (rt, note)
}

fn rest(rt: &mut Runtime<Host>) {
    rt.settle_all();
    rt.frame(1.0 / 60.0);
}

fn type_text(rt: &mut Runtime<Host>, text: &str) {
    rt.key(KeyEvent { key: Key::Text(text.to_owned()), mods: Mods::default() });
    rest(rt);
}

fn click(rt: &mut Runtime<Host>, key: &str) {
    rt.click(key);
    rest(rt);
}

/// What the disk is told as the window goes.
fn left(rt: &mut Runtime<Host>) -> Vec<NoteChange> {
    let mut changes = Vec::new();
    rt.update(|host, _| changes = take_all(host));
    changes
}

#[test]
fn what_is_typed_names_the_note_and_is_kept_once() {
    let (mut rt, note) = window();
    assert_eq!(rt.state.notes.title(note), "New Note");
    type_text(&mut rt, "# Trip to Japan");
    assert_eq!(rt.state.notes.title(note), "Trip to Japan");
    assert!(rt.state.notes.next_due().is_some());

    let kept = left(&mut rt);
    assert!(matches!(&kept[..], [NoteChange::Keep(kept)] if kept.id == note && kept.text == "# Trip to Japan"));
    assert!(left(&mut rt).is_empty(), "nothing changed since");
    assert_eq!(rt.state.notes.next_due(), None);
}

#[test]
fn a_note_waits_for_the_writing_to_pause_before_the_disk_hears_of_it() {
    let mut host = host();
    let note = begin(&mut host);
    write(&mut host, note, "Milk", 10.0);
    let due = host.notes.next_due().expect("it is to be kept");
    assert!(take_due(&mut host, due - 0.1).is_empty());
    assert_eq!(take_due(&mut host, due).len(), 1);
}

#[test]
fn a_blank_note_is_taken_up_again_rather_than_another_begun_and_goes_as_its_pane_closes() {
    let mut host = host();
    let note = begin(&mut host);
    assert_eq!(begin(&mut host), note);
    closed(&mut host, note);
    assert!(!host.notes.has(note));

    let note = begin(&mut host);
    write(&mut host, note, "Milk", 0.0);
    closed(&mut host, note);
    assert!(host.notes.has(note), "one with something in it stays");
    assert_ne!(begin(&mut host), note);
}

#[test]
fn emptied_a_note_is_forgotten_on_the_disk_though_its_page_is_open() {
    let mut host = host();
    restore(&mut host, vec![Note { text: "Milk".to_owned(), ..Note::new(NoteId(4), fixture::DAY0) }]);
    host.notes.writing_mut(NoteId(4)).unwrap().field.replace_text(String::new());
    typed(&mut host, NoteId(4), 0.0);
    assert_eq!(take_all(&mut host), [NoteChange::Forget(NoteId(4))]);
    assert!(host.notes.has(NoteId(4)));
}

#[test]
fn deleting_asks_first_and_then_takes_the_note_and_its_pane() {
    let (mut rt, note) = window();
    type_text(&mut rt, "Milk");
    left(&mut rt);
    let key = |part: &str| format!("note-{}-{part}", note.0);
    click(&mut rt, &key("delete"));
    assert!(rt.state.notes.has(note), "it asks first");
    click(&mut rt, &key("keep"));
    assert!(rt.find(&key("deleting")).is_none() && rt.state.notes.has(note));

    click(&mut rt, &key("delete"));
    click(&mut rt, &key("delete-confirm"));
    assert!(!rt.state.notes.has(note));
    assert_eq!(rt.state.shown, None);
    assert_eq!(left(&mut rt), [NoteChange::Forget(note)]);
}

#[test]
fn the_list_goes_to_another_note_and_begins_one() {
    let mut app = host();
    let note = |id, text: &str| Note { text: text.to_owned(), ..Note::new(NoteId(id), fixture::DAY0) };
    restore(&mut app, vec![note(1, "Milk"), note(2, "Japan")]);
    app.shown = Some(NoteId(1));
    let mut rt = Runtime::new(app, draw, (480.0, 640.0), Env { system_dark: true, scale: 1.0 });
    rest(&mut rt);

    click(&mut rt, "note-1-list");
    click(&mut rt, "note-1-list-2");
    assert_eq!(rt.state.shown, Some(NoteId(2)));

    click(&mut rt, "note-2-list");
    click(&mut rt, "note-2-new");
    let new = rt.state.shown.expect("a new one shows");
    assert_eq!(rt.state.notes.title(new), "New Note");
    assert!(rt.state.notes.has(NoteId(1)) && rt.state.notes.has(NoteId(2)), "the others are as they were");
}

#[test]
fn a_note_is_carried_into_a_message_and_a_blank_one_has_nothing_to_carry() {
    let (mut rt, note) = window();
    let key = |tool: &str| format!("note-{}-{tool}", note.0);
    let on = |rt: &Runtime<Host>, tool: &str| {
        rt.elements().into_iter().any(|element| element.key == Some(key(tool)) && !element.disabled)
    };
    for tool in ["copy", "write", "delete"] {
        assert!(!on(&rt, tool), "{tool} has nothing to act on");
    }
    type_text(&mut rt, "Hello all");
    click(&mut rt, &key("write"));
    assert_eq!(rt.state.written, ["Hello all"]);
}
