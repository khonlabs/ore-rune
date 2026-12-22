//! The person coming to Ore, turning from it and closing it, with an account kept in step with a
//! demo server.

use std::sync::mpsc::Receiver;

use ore_core::sync::State;
use ore_core::{Action, Flags, MailIntent, RemoteRef, ServerError};
use ore_sync::Pace;
use ore_sync::demo::DemoServer;
use ore_ui::format;
use rune::Runtime;

use super::super::tests::{SYNCED, keeping_drafts, named, save_plans, server, state, synced};
use crate::App;
use crate::app::stamp;
use crate::testing::settle;

fn offline() -> ServerError {
    ServerError::Unavailable("No connection.".to_owned())
}

/// Marks the message the server calls "m1" read, as the person does.
fn read_m1(rt: &mut Runtime<App>, woken: &Receiver<()>) {
    let message = named(&rt.state, "m1").unwrap();
    rt.update(|app, _| app.perform(MailIntent::one(Action::MarkRead(true), message)));
    settle(rt, woken);
}

fn is_read(server: &DemoServer, remote: &str) -> bool {
    server.message(&RemoteRef::new(remote)).unwrap().flags.contains(Flags::SEEN)
}

#[test]
fn closing_has_the_server_take_what_was_just_changed() {
    let server = server();
    let (mut rt, woken) = synced(&server);
    read_m1(&mut rt, &woken);
    assert!(!is_read(&server, "m1"), "held for the person to take back");

    rt.update(|app, tx| app.close(tx));
    assert!(is_read(&server, "m1"));
    assert_eq!(rt.state.store.unsent_changes(SYNCED), 0, "and its answer is kept");
}

#[test]
fn closing_has_the_server_take_the_draft_just_written() {
    let server = keeping_drafts();
    let (mut rt, woken) = synced(&server);
    let kept = save_plans(&mut rt);
    settle(&mut rt, &woken);
    let first = rt.state.store.server_copy(kept).expect("kept on the server").reference.clone();

    // Written on, and saved as the composer is left: the hold on that save has only begun.
    let mut draft = rt.state.store.draft(kept).unwrap().clone();
    draft.subject = "Plans for Friday".to_owned();
    rt.state.store.save_draft(draft, None, stamp(format::now())).unwrap();
    rt.update(|app, tx| app.close(tx));

    let copy = rt.state.store.server_copy(kept).unwrap().reference.clone();
    assert_eq!(server.message(&copy).unwrap().subject, "Plans for Friday", "for their other devices to go on with");
    assert_eq!(server.message(&first), None, "in place of the copy it had");
    assert_eq!(rt.state.store.upload(kept), None, "and its answer is kept");
}

#[test]
fn a_change_the_server_couldnt_take_before_closing_is_kept_for_when_ore_opens_again() {
    let server = server();
    let (mut rt, woken) = synced(&server);
    read_m1(&mut rt, &woken);
    server.fail_with(Some(offline()));

    rt.update(|app, tx| app.close(tx));
    assert!(!is_read(&server, "m1"));
    assert_eq!(rt.state.store.unsent_changes(SYNCED), 1);
}

#[test]
fn turning_from_ore_sends_what_was_just_changed() {
    let server = server();
    let (mut rt, woken) = synced(&server);
    rt.update(|app, tx| app.focus(true, tx));
    settle(&mut rt, &woken);
    read_m1(&mut rt, &woken);
    assert!(!is_read(&server, "m1"));
    assert_eq!(rt.state.syncs.pace, Pace::CLOSE, "a server that has to be asked is asked closely");

    rt.update(|app, tx| app.focus(false, tx));
    settle(&mut rt, &woken);
    assert!(is_read(&server, "m1"));
    assert_eq!(rt.state.syncs.pace, Pace::EASY);
}

#[test]
fn coming_back_to_ore_tries_a_server_that_was_out_of_reach() {
    let server = server();
    let (mut rt, woken) = synced(&server);
    server.fail_with(Some(offline()));
    assert!(rt.update_if(|app, _| app.get_mail()));
    settle(&mut rt, &woken);
    assert!(matches!(state(&rt.state), State::Paused { .. }), "{:?}", state(&rt.state));

    server.fail_with(None);
    rt.update(|app, tx| app.focus(true, tx));
    settle(&mut rt, &woken);
    assert!(matches!(state(&rt.state), State::Resting { .. }), "{:?}", state(&rt.state));

    // One in reach is left to its turn: coming back doesn't check every account whole.
    let before = state(&rt.state).clone();
    rt.update(|app, tx| app.focus(true, tx));
    settle(&mut rt, &woken);
    assert_eq!(state(&rt.state), &before);
}
