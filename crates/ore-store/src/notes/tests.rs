use jiff::Timestamp;
use ore_core::{Note, NoteChange, NoteId};

use crate::Database;
use crate::tests::as_left_by;

fn note(id: u64, text: &str, second: i64) -> Note {
    Note { id: NoteId(id), text: text.to_owned(), changed: Timestamp::from_second(1_797_000_000 + second).unwrap() }
}

#[test]
fn notes_read_back_as_they_were_kept() {
    let mut db = Database::in_memory().unwrap();
    assert_eq!(db.notes().unwrap(), [], "none kept yet");
    let (trip, call) = (note(2, "ทริปญี่ปุ่น\n- [ ] ตั๋ว", 5), note(1, "Call Mika", 0));
    db.save_notes(&[NoteChange::Keep(trip.clone()), NoteChange::Keep(call.clone())]).unwrap();
    assert_eq!(db.notes().unwrap(), [call.clone(), trip.clone()], "in the order of their numbers");

    let later = note(1, "Call Mika on Friday", 60);
    db.save_notes(&[NoteChange::Keep(later.clone()), NoteChange::Forget(trip.id)]).unwrap();
    assert_eq!(db.notes().unwrap(), [later], "one written over, one forgotten");
}

#[test]
fn a_file_from_before_notes_were_kept_takes_them_once_opened() {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("Mail.sqlite");
    drop(Database::open(&path).unwrap());
    as_left_by(&path, 26);

    let mut db = Database::open(&path).unwrap();
    let milk = note(1, "Milk", 0);
    db.save_notes(&[NoteChange::Keep(milk.clone())]).unwrap();
    assert_eq!(db.notes().unwrap(), [milk]);
}
