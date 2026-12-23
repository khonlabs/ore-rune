//! An account's mail compared with its server's, a demo server standing in for it.

use ore_core::{Change, Flags, Refile, RemoteMailboxId, RemoteRef};
use ore_sync::demo::DemoServer;
use ore_ui::format;

use super::super::tests::{SYNCED, named, server, synced};
use super::*;
use crate::App;
use crate::testing::settle;

/// Marks the message `server` calls `remote` read there, which no sync will say.
fn read_unsaid(server: &DemoServer, remote: &str) {
    server.change_unsaid(&RemoteRef::new(remote), &Change { set: Flags::SEEN, clear: Flags::empty(), refile: None });
}

fn is_read(app: &App, remote: &str) -> bool {
    app.store.message(named(app, remote).unwrap()).unwrap().is_read()
}

#[test]
fn mail_that_stands_otherwise_on_its_server_is_put_right_though_no_sync_says_so() {
    let server = server();
    let (mut rt, woken) = synced(&server);
    assert!(rt.state.syncs.surveys.0.contains_key(&SYNCED), "asked once Ore had caught up");
    read_unsaid(&server, "m1");
    let archived =
        Refile::Labels { add: vec![RemoteMailboxId::new("Archive")], remove: vec![RemoteMailboxId::new("INBOX")] };
    server.change_unsaid(
        &RemoteRef::new("m2"),
        &Change { set: Flags::empty(), clear: Flags::empty(), refile: Some(archived) },
    );
    assert!(rt.update_if(|app, _| app.get_mail()));
    settle(&mut rt, &woken);
    assert!(!is_read(&rt.state, "m1"), "sync can't tell, and its server was asked a moment ago");

    // As when Ore opens again.
    rt.update(|app, _| {
        app.syncs.surveys = Surveys::default();
        app.get_mail();
    });
    settle(&mut rt, &woken);
    assert!(is_read(&rt.state, "m1"));
    let store = &rt.state.store;
    let moved = store.message(named(&rt.state, "m2").unwrap()).unwrap();
    let names: Vec<&str> = moved.mailboxes.iter().map(|id| store.mailbox(*id).unwrap().name.as_str()).collect();
    assert_eq!(names, ["Archive"]);
    assert_eq!(store.requests_due(SYNCED), None, "and nothing is in doubt any longer");
}

#[test]
fn a_server_is_asked_again_a_day_later_or_when_the_person_gets_mail() {
    let asked = |after| Surveying::Asked { since: format::now(), after };
    let mut surveys = Surveys(BTreeMap::from([(SYNCED, asked(EVERY))]));
    let now = format::now();
    assert!(!surveys.0[&SYNCED].is_due(now + SignedDuration::from_hours(23)));
    assert!(surveys.0[&SYNCED].is_due(now + SignedDuration::from_hours(25)));
    assert!(surveys.0[&SYNCED].is_due(now - SignedDuration::from_hours(48)), "the clock was set back since");

    surveys.hurry(now + SignedDuration::from_mins(1));
    assert!(surveys.0.contains_key(&SYNCED), "asked a moment ago");
    assert!(surveys.0[&SYNCED].is_due(now + SignedDuration::from_mins(11)), "but soon");
    surveys.hurry(now + SignedDuration::from_mins(11));
    assert!(surveys.0.is_empty(), "to be asked as if never");
}
