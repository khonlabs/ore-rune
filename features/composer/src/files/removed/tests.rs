use ore_core::{OutgoingAttachment, OutgoingMessage};
use rune::{Key, Runtime};

use super::{Removed, Says, Taken};
use crate::tests::{Host, attached, click, command, file, only, says, settle, texts, type_text, writing_new};
use crate::writing::Field;

fn reading(body: &str) -> Says {
    let mut says = Says::default();
    says.fields[4] = body.to_owned();
    says
}

fn taken(name: &str, body: &str) -> Taken {
    Taken { file: file(name, "application/pdf"), index: 0, says: reading(body) }
}

fn name(taken: Option<Taken>) -> Option<String> {
    taken.map(|taken| taken.file.name)
}

#[test]
fn files_come_back_last_first_while_the_message_reads_as_it_did() {
    let mut removed = Removed::default();
    removed.add(taken("a.pdf", "Hi"));
    removed.add(taken("b.pdf", "Hi there"));
    assert_eq!(removed.undo(&reading("Hi there, Nok")), None, "the words since are taken back first");
    assert_eq!(name(removed.undo(&reading("Hi there"))).as_deref(), Some("b.pdf"));
    assert_eq!(removed.undo(&reading("Hi there")), None);
    assert_eq!(name(removed.redo(&reading("Hi there"))).as_deref(), Some("b.pdf"));
    assert_eq!(removed.redo(&reading("Hi there")), None);
}

#[test]
fn taking_another_off_leaves_nothing_to_do_again() {
    let mut removed = Removed::default();
    removed.add(taken("a.pdf", ""));
    removed.undo(&reading(""));
    removed.add(taken("b.pdf", ""));
    assert_eq!(removed.redo(&reading("")), None);
}

#[test]
fn what_is_kept_to_give_back_is_no_more_than_a_message_carries() {
    let mut removed = Removed::default();
    let half = OutgoingMessage::MOST_FILES as usize / 2;
    for name in ["a.mov", "b.mov", "c.mov"] {
        let film = OutgoingAttachment { data: vec![0; half].into(), ..file(name, "video/quicktime") };
        removed.add(Taken { file: film, ..taken(name, "") });
    }
    assert_eq!(name(removed.undo(&reading(""))).as_deref(), Some("c.mov"));
    assert_eq!(name(removed.undo(&reading(""))).as_deref(), Some("b.mov"));
    assert_eq!(removed.undo(&reading("")), None, "the first is let go");
}

/// The names of the files attached, in their order.
fn names(rt: &Runtime<Host>) -> Vec<&str> {
    only(rt).draft.files.iter().map(|file| file.name.as_str()).collect()
}

/// A new message with three files, the keyboard in its text after "Hi".
fn with_three_files() -> Runtime<Host> {
    let mut rt = writing_new();
    attached(&mut rt, ["a.pdf", "b.pdf", "c.pdf"].map(|name| file(name, "application/pdf")).to_vec());
    let id = rt.state.dock.composers()[0].id;
    rt.update(|host, _| host.dock.writing_mut(id).unwrap().focus(Field::Body));
    settle(&mut rt);
    type_text(&mut rt, "Hi");
    rt
}

#[test]
fn a_file_taken_off_by_mistake_comes_back_where_it_was() {
    let mut rt = with_three_files();
    click(&mut rt, "composer-1-file-1-remove");
    assert_eq!(names(&rt), ["a.pdf", "c.pdf"]);
    command(&mut rt, Key::Command('z'), false, false);
    assert_eq!(names(&rt), ["a.pdf", "b.pdf", "c.pdf"]);
    assert_eq!(only(&rt).draft.text, "Hi", "and what was typed before stays");
    command(&mut rt, Key::Command('z'), true, false);
    assert_eq!(names(&rt), ["a.pdf", "c.pdf"], "⇧⌘Z takes it off again");
}

#[test]
fn what_was_done_last_is_taken_back_first() {
    let mut rt = with_three_files();
    click(&mut rt, "composer-1-file-0-remove");
    type_text(&mut rt, " Nok");
    command(&mut rt, Key::Command('z'), false, false);
    assert_eq!((only(&rt).draft.text.as_str(), names(&rt).len()), ("Hi", 2), "the words since");
    command(&mut rt, Key::Command('z'), false, false);
    assert_eq!((only(&rt).draft.text.as_str(), names(&rt).len()), ("Hi", 3), "then the file");
    command(&mut rt, Key::Command('z'), false, false);
    assert_eq!((only(&rt).draft.text.as_str(), names(&rt).len()), ("", 3), "then the words before");
}

#[test]
fn a_file_there_is_no_room_for_any_more_says_so_and_waits() {
    let mut rt = with_three_files();
    click(&mut rt, "composer-1-file-0-remove");
    let film = OutgoingAttachment {
        data: vec![0; OutgoingMessage::MOST_FILES as usize - 10].into(),
        ..file("film.mov", "video/quicktime")
    };
    attached(&mut rt, vec![film]);
    command(&mut rt, Key::Command('z'), false, false);
    assert_eq!(names(&rt), ["b.pdf", "c.pdf", "film.mov"]);
    assert!(texts(&rt).iter().any(|text| text.starts_with("“a.pdf” would take the message past 150 MB")));
    click(&mut rt, "composer-1-alert-ok");
    click(&mut rt, "composer-1-file-2-remove");
    command(&mut rt, Key::Command('z'), false, false);
    assert!(says(&rt, "film.mov"), "the last one taken off comes first");
}

#[test]
fn a_second_press_where_a_file_was_takes_off_no_other() {
    let mut rt = with_three_files();
    let at = rt.find("composer-1-file-0-remove").unwrap();
    for _ in 0..2 {
        rt.pointer_move(at.0, at.1);
        rt.pointer_down(at.0, at.1);
        rt.pointer_up(at.0, at.1);
        rt.frame(0.1);
    }
    settle(&mut rt);
    assert_eq!(names(&rt), ["b.pdf", "c.pdf"]);
}
