use ore_core::{Change, ChangeSet, Flags, Progress, Reading, SyncScope, SyncState};

use super::super::DemoServer;
use super::super::tests::{header, listing, reference};
use crate::Session;
use crate::session::{known, learn};

/// What a scope held here takes in from `changes`, as the store would.
fn take(state: &mut SyncState, changes: &ChangeSet) {
    if changes.reset {
        *state = SyncState::default();
    }
    learn(&mut state.known, changes.upserts.iter().map(|header| header.reference.clone()));
    for gone in &changes.vanished {
        state.known.remove(gone);
    }
    if let Some(cursor) = &changes.cursor {
        state.progress.cursor = Some(cursor.clone());
    }
    state.progress.reached_end |= changes.reached_end;
}

fn names(changes: &ChangeSet) -> Vec<&str> {
    changes.upserts.iter().map(|header| header.reference.as_str()).collect()
}

/// A server holding m1 to m5 in INBOX, one a second, whose first read lists the newest two and
/// whose reads back give two at a time.
fn windowed() -> DemoServer {
    let server = DemoServer::new(listing()).batches_of(2).window(2);
    for n in 1..=5 {
        server.put(header(&format!("m{n}"), "INBOX", n));
    }
    server
}

#[test]
fn a_window_lists_the_newest_mail_at_first_and_the_rest_as_it_is_read_back() {
    let server = windowed();
    let mut session = server.session();
    let mut state = SyncState::default();

    let first = session.sync(&SyncScope::Account, &state).unwrap();
    assert_eq!(names(&first), ["m5", "m4"]);
    assert!(!first.more() && !first.reached_end, "older mail waits on the server");
    take(&mut state, &first);

    let mut read_back = Vec::new();
    loop {
        let back = session.older(&SyncScope::Account, &state).unwrap();
        assert_eq!(back.reading, Reading::Back);
        take(&mut state, &back);
        read_back.push(names(&back).join(" "));
        if back.reached_end {
            break;
        }
    }
    assert_eq!(read_back, ["m3 m2", "m1"]);

    let nothing = session.older(&SyncScope::Account, &state).unwrap();
    assert!(nothing.upserts.is_empty() && nothing.cursor.is_none() && nothing.reached_end);
}

#[test]
fn mail_older_than_what_was_read_back_waits_to_be_read_back() {
    let server = windowed();
    let mut session = server.session();
    let mut state = SyncState::default();
    let first = session.sync(&SyncScope::Account, &state).unwrap();
    take(&mut state, &first);

    server.put(header("old", "INBOX", 0));
    server.put(header("new", "INBOX", 9));
    let read = Change { set: Flags::SEEN, clear: Flags::empty(), refile: None };
    server.change(&reference("m1"), &read);
    server.change(&reference("m4"), &read);
    let on = session.sync(&SyncScope::Account, &state).unwrap();
    assert_eq!(names(&on), ["new"], "a batch of two changes");
    take(&mut state, &on);
    let on = session.sync(&SyncScope::Account, &state).unwrap();
    assert_eq!(names(&on), ["m4"], "m1 and the old one wait to be read back");
    assert!(!on.reached_end);
    take(&mut state, &on);

    let back = session.older(&SyncScope::Account, &state).unwrap();
    take(&mut state, &back);
    let back = session.older(&SyncScope::Account, &state).unwrap();
    assert_eq!(names(&back), ["m1", "old"]);
    assert!(back.upserts[0].flags.contains(Flags::SEEN), "as the server has it now");
    assert!(back.reached_end);
}

#[test]
fn a_place_the_server_never_gave_reads_the_window_anew_and_nothing_back() {
    let server = windowed();
    let stale = SyncState {
        progress: Progress { cursor: Some(ore_core::SyncCursor::new("99")), ..Progress::default() },
        known: known([reference("gone")]),
        ..SyncState::default()
    };
    let first = server.session().sync(&SyncScope::Account, &stale).unwrap();
    assert!(first.reset);
    assert_eq!(names(&first), ["m5", "m4"]);
    assert!(first.vanished.is_empty(), "the reset forgets what was held");

    let back = server.session().older(&SyncScope::Account, &stale).unwrap();
    assert!(back.upserts.is_empty() && back.cursor.is_none() && !back.reached_end);
}

#[test]
fn without_a_window_a_first_read_reads_everything_and_nothing_is_left_to_read_back() {
    let server = DemoServer::new(listing());
    server.put(header("m1", "INBOX", 1));
    let mut state = SyncState::default();
    let first = server.session().sync(&SyncScope::Account, &state).unwrap();
    assert!(first.reached_end);
    take(&mut state, &first);
    let back = server.session().older(&SyncScope::Account, &state).unwrap();
    assert!(back.upserts.is_empty() && back.reached_end);
}
