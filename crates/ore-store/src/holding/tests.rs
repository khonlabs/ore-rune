use std::sync::mpsc::channel;

use super::*;
use crate::Database;

const NO_WAIT: Duration = Duration::ZERO;

#[test]
fn one_ore_at_a_time_has_the_file_open() {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("Mail.sqlite");
    let first = Database::open_within(&path, NO_WAIT).unwrap();
    assert!(matches!(Database::open_within(&path, NO_WAIT), Err(Error::InUse)));
    Database::open_within(&folder.path().join("Other.sqlite"), NO_WAIT).expect("each file on its own");

    std::fs::write(folder.path().join("Mail.sqlite.lock"), "").unwrap();
    assert!(matches!(Database::set_aside(&path, "2026-12-05 19.30.07"), Err(Error::InUse)), "nor moves from under it");
    drop(first);
    Database::open_within(&path, NO_WAIT).expect("once the first closed it");
}

#[test]
fn an_ore_opening_the_file_waits_for_one_closing_it() {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("Mail.sqlite");
    let closing = Database::open(&path).unwrap();
    let (tell, opened) = channel();
    let opening = thread::spawn(move || {
        tell.send(()).unwrap();
        Database::open(&path).map(drop)
    });
    opened.recv().unwrap();
    thread::sleep(LOOK_AGAIN * 2);
    drop(closing);
    opening.join().unwrap().expect("it opens as the other lets go");
}
