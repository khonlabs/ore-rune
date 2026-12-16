use ore_core::fixture;
use ore_feature_workspace::Stand;

use super::*;
use crate::testing::{click, demo, scene, settle, window_sized};

fn note(id: u64, text: &str) -> Note {
    Note { text: text.to_owned(), ..Note::new(NoteId(id), fixture::DAY0) }
}

/// The notes the tab that shows has open.
fn open(app: &App) -> Vec<NoteId> {
    let panes = app.workspace.tab().panes().iter().filter(|pane| pane.stand == Stand::Open);
    panes
        .filter_map(|pane| match pane.shows {
            Shows::Note(note) => Some(note),
            _ => None,
        })
        .collect()
}

#[test]
fn a_note_open_in_another_tab_is_gone_to_there() {
    let mut app = demo();
    app.take_notes(vec![note(1, "Milk"), note(2, "Japan")]);
    app.show_note(NoteId(1));
    let first = app.workspace.tab().id;
    app.new_tab();
    app.show_note(NoteId(2));

    app.turn_note(NoteId(2), NoteId(1));
    assert_eq!(app.workspace.tab().id, first, "its own tab shows rather than a second page of it");
    assert_eq!(open(&app), [NoteId(1)]);
}

#[test]
fn a_notes_pane_turns_to_another_in_place() {
    let mut app = demo();
    app.take_notes(vec![note(1, "Milk"), note(2, "Japan")]);
    app.show_note(NoteId(1));
    let pane = app.workspace.tab().pane_showing(Shows::Note(NoteId(1)));
    app.turn_note(NoteId(1), NoteId(2));
    assert_eq!(app.workspace.tab().pane_showing(Shows::Note(NoteId(2))), pane);
    assert_eq!(open(&app), [NoteId(2)]);
}

#[test]
fn a_pane_kept_for_a_note_that_is_gone_closes_as_the_notes_come_in() {
    let mut app = demo();
    app.workspace.open(Shows::Note(NoteId(1)));
    app.workspace.open(Shows::Note(NoteId(2)));
    app.take_notes(vec![note(2, "Japan")]);
    assert_eq!(open(&app), [NoteId(2)]);
}

#[test]
fn a_blank_note_goes_with_its_pane_and_a_written_one_stays() {
    let mut app = demo();
    app.new_note();
    let [blank] = open(&app)[..] else { panic!("one is open") };
    app.close_pane(Shows::Note(blank));
    assert!(!app.notes.has(blank));

    let mut app = scene("note");
    let [written] = open(&app)[..] else { panic!("one is open") };
    app.close_pane(Shows::Note(written));
    assert!(open(&app).is_empty() && app.notes.has(written), "to open again from another note's list");
}

/// A window wide enough for both, with "Milk" open beside another note.
fn beside(other: &str) -> (rune::Runtime<App>, std::sync::mpsc::Receiver<()>) {
    let mut app = demo();
    let kept = if other.is_empty() { vec![note(1, "Milk")] } else { vec![note(1, "Milk"), note(2, other)] };
    app.take_notes(kept);
    app.show_note(NoteId(1));
    if other.is_empty() {
        app.new_note()
    } else {
        app.show_note(NoteId(2))
    }
    app.workspace.close(Shows::List);
    let (mut rt, woken) = window_sized(app, (1600.0, 900.0));
    settle(&mut rt, &woken);
    rt.settle_all();
    (rt, woken)
}

#[test]
fn a_notes_list_opens_under_its_own_button() {
    let (mut rt, woken) = beside("Eggs");
    click(&mut rt, &woken, "note-2-list");
    rt.settle_all();
    let at = |key: &str| {
        let found = rt.elements().into_iter().find(|element| element.key.as_deref() == Some(key));
        found.unwrap_or_else(|| panic!("no {key}")).rect
    };
    let (button, item) = (at("note-2-list"), at("note-2-list-1"));
    assert!(item[0] <= button[0] + button[2] && item[0] + item[2] >= button[0], "{item:?} under {button:?}");
}

#[test]
fn a_blank_note_goes_with_its_pane_when_the_person_goes_from_it_to_one_open_beside_it() {
    let (mut rt, woken) = beside("");
    click(&mut rt, &woken, "note-2-list");
    click(&mut rt, &woken, "note-2-list-1");
    assert!(!rt.state.notes.has(NoteId(2)));
    let tab = rt.state.workspace.tab();
    assert_eq!(tab.pane_showing(Shows::Note(NoteId(2))), None);
    assert_eq!(tab.focused().map(|pane| pane.shows), Some(Shows::Note(NoteId(1))));
}
