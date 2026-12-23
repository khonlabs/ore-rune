//! The person coming to Ore, turning from it and closing it, with an account kept in step with a
//! demo server.

use std::path::Path;
use std::sync::mpsc::{Receiver, channel};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use jiff::SignedDuration;
use ore_core::sync::{Event, State};
use ore_core::{
    Account, AccountId, Action, Flags, MailIntent, MailStore, MailboxRole, MessageId, Provider, RemoteRef, Scope,
    ServerError, SyncState,
};
use ore_sync::demo::DemoServer;
use ore_sync::{Pace, Session};
use ore_ui::format;
use rune::Runtime;

use super::super::tests::{
    Errand, Hooked, SYNCED, account, keeping_drafts, named, opened, save_plans, save_plans_at, server, state, synced,
};
use crate::App;
use crate::app::fake_web::FakeWeb;
use crate::app::outside::Outside;
use crate::app::stamp;
use crate::testing::{arriving, click, inbox_server, kept_at, settle, type_text, window};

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

/// How many drafts called "Plans" `server` keeps.
fn plans_on(server: &DemoServer) -> usize {
    let mut session = server.session();
    let mailboxes = session.mailboxes().unwrap();
    let mut plans = 0;
    for scope in session.scopes(&mailboxes) {
        let read = session.sync(&scope, &SyncState::default()).unwrap();
        plans += read.upserts.iter().filter(|header| header.subject == "Plans").count();
    }
    plans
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

/// One server that says nothing, waited for first, keeps no other from being asked what comes up as
/// it answers: here, what changed while it was being read.
#[test]
fn closing_waits_for_all_servers_at_once() {
    const BESIDE: AccountId = AccountId(9);
    let (silent, beside) = (server(), inbox_server());
    beside.put(arriving("b1"));
    let (release, released) = channel::<()>();
    let released = Mutex::new(released);
    let before = move |errand| {
        if errand == Errand::Change {
            released.lock().unwrap().recv().ok();
        }
    };
    let (mut rt, woken) = opened(Hooked::new(&silent, before).beside(BESIDE, &beside));
    let account = Account::new(BESIDE, Provider::Demo, "me@beside.example", "Me");
    rt.update(|app, _| app.store.add_account(account, Vec::new()).unwrap());
    settle(&mut rt, &woken);

    let b1 = rt.state.store.message_named(BESIDE, &RemoteRef::new("b1")).unwrap();
    let m1 = named(&rt.state, "m1").unwrap();
    rt.update(|app, _| {
        app.perform(MailIntent::one(Action::MarkRead(true), m1));
        app.perform(MailIntent::one(Action::MarkRead(true), b1));
        let _ = app.syncs.tell(&mut app.store, BESIDE, Event::Refresh, format::now());
        app.syncs.finish_changes(&mut app.store, &mut app.calendars, rune::time::now() + Duration::from_secs(1));
        assert_eq!(app.store.unsent_changes(SYNCED), 1, "its server says nothing");
        assert_eq!(app.store.unsent_changes(BESIDE), 0, "this one's answer is kept");
    });
    assert!(is_read(&beside, "b1"));
    drop(release);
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
    let later = format::now() + SignedDuration::from_secs(10);
    rt.update(|app, _| assert_eq!(app.syncs.attend(&mut app.store, true, later), Vec::<String>::new()));
    settle(&mut rt, &woken);
    assert!(matches!(state(&rt.state), State::Resting { .. }), "{:?}", state(&rt.state));

    // One in reach is left to its turn: coming back doesn't check every account whole.
    let before = state(&rt.state).clone();
    rt.update(|app, tx| app.focus(true, tx));
    settle(&mut rt, &woken);
    assert_eq!(state(&rt.state), &before);
}

#[test]
fn closing_has_the_server_keep_a_draft_just_saved() {
    let server = keeping_drafts();
    let (mut rt, woken) = synced(&server);
    let draft = save_plans_at(&mut rt, format::now());
    settle(&mut rt, &woken);
    assert_eq!(plans_on(&server), 0, "held for the rest of what the person writes");

    rt.update(|app, tx| app.close(tx));
    assert_eq!(plans_on(&server), 1);
    assert_eq!(rt.state.store.upload(draft), None, "and its answer is kept");
}

#[test]
fn turning_from_ore_uploads_a_draft_just_saved() {
    let server = keeping_drafts();
    let (mut rt, woken) = synced(&server);
    save_plans_at(&mut rt, format::now());
    settle(&mut rt, &woken);
    assert_eq!(plans_on(&server), 0);

    rt.update(|app, tx| app.focus(false, tx));
    settle(&mut rt, &woken);
    assert_eq!(plans_on(&server), 1);
}

/// The server takes a moment over the draft, thrown away meanwhile: the copy it answers with is a
/// draft of no one's, which every other device would show.
#[test]
fn closing_deletes_the_copy_an_upload_on_its_way_leaves_of_a_draft_gone_since() {
    let server = keeping_drafts();
    let (started, uploading) = channel();
    let (mut rt, _woken) = opened(Hooked::new(&server, move |errand| {
        if errand == Errand::SaveDraft {
            started.send(()).unwrap();
            std::thread::sleep(Duration::from_millis(100));
        }
    }));
    let draft = save_plans(&mut rt);
    rt.frame(1.0 / 60.0);
    uploading.recv_timeout(Duration::from_secs(10)).expect("the draft is on its way");
    for action in [Action::Trash, Action::DeleteForever] {
        rt.state.store.apply(&MailIntent::one(action, draft), format::now()).unwrap();
    }

    rt.update(|app, tx| app.close(tx));
    // Long enough for the server to keep the copy, had closing not waited for it.
    std::thread::sleep(Duration::from_millis(200));
    assert_eq!(plans_on(&server), 0);
    assert_eq!(rt.state.store.unsent_changes(SYNCED), 0, "nothing of it is left to delete");
}

/// What the mail file at `path` keeps in the synced account's Drafts.
fn drafts_kept(path: &Path) -> (MailStore, Vec<MessageId>) {
    let store = kept_at(path);
    let drafts = store.mailbox_with_role(SYNCED, MailboxRole::Drafts).map(|drafts| drafts.id);
    let kept = drafts.map(|drafts| store.messages_in(Scope::Mailbox(drafts)).into_owned()).unwrap_or_default();
    (store, kept)
}

/// Whoever forces Ore to quit while it waits for the servers loses nothing they typed.
#[test]
fn what_was_typed_last_is_on_disk_before_closing_waits_for_any_server() {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("Mail.sqlite");
    let (found, waiting) = channel();
    let file = path.clone();
    let servers = Hooked::new(&keeping_drafts(), move |errand| {
        if errand == Errand::SaveDraft {
            // Closing waits for the server all the while: the draft is written by now, or won't be.
            let deadline = rune::time::now() + Duration::from_secs(2);
            let mut is_kept = false;
            while !is_kept && rune::time::now() < deadline {
                std::thread::sleep(Duration::from_millis(10));
                is_kept = !drafts_kept(&file).1.is_empty();
            }
            found.send(is_kept).unwrap();
        }
    });
    let outside = Outside::memory(Arc::new(FakeWeb::default()), None);
    let (mut rt, woken) = window(App::on_file(path.clone(), outside).syncing_with(Box::new(servers)));
    settle(&mut rt, &woken);
    rt.update(|app, _| app.store.add_account(account(), Vec::new()).unwrap());
    settle(&mut rt, &woken);
    click(&mut rt, &woken, "new-message");
    type_text(&mut rt, "ploy@ore.example");
    assert_eq!(drafts_kept(&path).1, [], "not while typing");

    rt.update(|app, tx| app.close(tx));
    assert!(waiting.recv_timeout(Duration::from_secs(10)).expect("the draft goes to its server"));
    let (store, drafts) = drafts_kept(&path);
    assert!(store.server_copy(drafts[0]).is_some(), "and what its server answered is kept too");
}
