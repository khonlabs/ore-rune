//! An old message among the newest of a list, where Gmail now and then has one: it says nothing of
//! how far back the list has come.

use super::*;

#[test]
fn an_old_message_listed_among_the_new_doesnt_end_a_first_read_early() {
    let (gmail, ids) = filled(260);
    gmail.list_first(&ids[3]);
    let api = api(&gmail);
    let mut held = Held::default();
    held.sync(&api);
    assert!(held.holds(&ids[3]));
    assert!(ids[61..].iter().all(|id| held.holds(id)), "the newest there are, but for the one");
}

#[test]
fn mail_is_read_back_whole_past_an_old_message_listed_among_the_new() {
    let (gmail, ids) = filled(330);
    let api = api(&gmail);
    let mut held = Held::default();
    held.sync(&api);
    gmail.list_first(&ids[2]);
    while !held.state.progress.reached_end {
        let back = older(&api, &mut labels(&api), &held.state).unwrap();
        held.take(&back);
    }
    let missed: Vec<&String> = ids.iter().filter(|id| !held.holds(id)).collect();
    assert_eq!(missed, [""; 0]);
}

#[test]
fn a_gap_is_listed_whole_past_an_old_message_listed_among_the_new() {
    let (gmail, ids) = filled(1);
    let api = api(&gmail);
    let mut held = Held::default();
    held.sync(&api);
    let missed: Vec<String> = (0..130)
        .map(|n| {
            let source = message("ploy@example.com", &format!("Missed {n}"), &format!("missed-{n}@example.com"));
            gmail.put(&source, &["INBOX"], at(1000 + n))
        })
        .collect();
    gmail.forget_history();
    gmail.list_first(&missed[1]);
    gmail.relabel(&ids[0], &["STARRED"], &[]);
    held.sync(&api);
    assert!(missed.iter().all(|id| held.holds(id)));
}
