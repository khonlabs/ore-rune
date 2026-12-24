//! The history's number running ahead of the records it shows: nothing Ore reads then is taken to
//! say that nothing happened.

use super::*;

#[test]
fn mail_the_history_shows_late_is_listed_once_it_does() {
    let (gmail, ids) = filled(1);
    let api = api(&gmail);
    let mut held = Held::default();
    held.sync(&api);

    gmail.let_history_fall_behind();
    let late = gmail.put(&message("ploy@example.com", "Late", "late@example.com"), &["INBOX", "UNREAD"], at(100));
    assert_eq!(references(&held.sync(&api)[0]), [""; 0], "its number counts what it doesn't show yet");

    gmail.let_history_catch_up();
    let read = held.sync(&api);
    assert_eq!(references(&read[0]), [late.as_str()]);
    assert_eq!(read[0].came, Some(vec![RemoteRef::new(late.as_str())]));
    assert!(held.holds(&ids[0]));
}

#[test]
fn records_shown_after_the_first_of_a_burst_are_read_next() {
    let (gmail, ids) = filled(3);
    let api = api(&gmail);
    let mut held = Held::default();
    held.sync(&api);

    gmail.relabel(&ids[0], &["STARRED"], &[]);
    gmail.let_history_fall_behind();
    gmail.relabel(&ids[1], &["STARRED"], &[]);
    let read = held.sync(&api);
    assert_eq!(read[0].changed.len(), 1, "what it shows is read");

    gmail.let_history_catch_up();
    let read = held.sync(&api);
    let changed: Vec<&str> = read[0].changed.iter().map(|(message, _)| message.as_str()).collect();
    assert_eq!(changed, [ids[1].as_str()], "and only what it didn't, after");
}

#[test]
fn a_gap_listed_while_the_history_is_behind_leaves_what_it_hides_to_be_read() {
    let (gmail, ids) = filled(3);
    let api = api(&gmail);
    let mut held = Held::default();
    held.sync(&api);
    gmail.relabel(&ids[1], &["STARRED"], &[]);
    gmail.forget_history();
    gmail.let_history_fall_behind();
    // How everything stands is asked, and then the gap is listed, from which the history goes on.
    let mut labels = labels(&api);
    let caught_up = sync(&api, &mut labels, &held.state).unwrap();
    held.take(&caught_up);
    gmail.relabel(&ids[0], &["STARRED"], &[]);
    held.sync(&api);

    gmail.let_history_catch_up();
    let read = held.sync(&api);
    let changed: Vec<&str> = read[0].changed.iter().map(|(message, _)| message.as_str()).collect();
    assert_eq!(changed, [ids[0].as_str()]);
}
