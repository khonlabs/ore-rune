//! What quitting does about what the disk doesn't have: a disk that is full, that fills up as Ore quits, or
//! that takes its time. What is written then is written for good, or the person knows that it isn't.

use ore_core::{MailboxRole, Prefill, Provider, Scope};
use ore_feature_composer::Request;
use rune::{Key, Mods};

use super::*;
use crate::app::outbox::noted::{FULL, HOME, meddle, on_file, on_file_of};
use crate::app::stamp;
use crate::testing::{click, command, press, type_text};

/// Has a mail file take no change to a message, a draft say, as a full disk doesn't.
const TAKES_NO_DRAFT: &str = "CREATE TRIGGER full BEFORE INSERT ON message BEGIN SELECT RAISE(ABORT, 'disk full'); END";
const FREE: &str = "DROP TRIGGER full";

/// A folder with a mail file, and where that is.
fn mail_file() -> (TempDir, PathBuf) {
    let folder = TempDir::new().unwrap();
    let path = folder.path().join("Mail.sqlite");
    (folder, path)
}

/// Sends a message about `subject`.
fn send(rt: &mut Runtime<App>, subject: &str) {
    rt.update(|app, _| {
        let draft = note_from(app, HOME, subject);
        app.send(draft);
    });
}

/// Keeps a draft about `subject`.
fn draft(rt: &mut Runtime<App>, subject: &str) {
    rt.update(|app, _| {
        let draft = note_from(app, HOME, subject);
        app.store.save_draft(draft, None, stamp(format::now())).unwrap();
    });
}

/// What is in Drafts, by who it goes to and its subject.
fn drafts(rt: &Runtime<App>) -> Vec<(String, String)> {
    let drafts = rt.state.store.mailbox_with_role(HOME, MailboxRole::Drafts).unwrap().id;
    let kept = rt.state.store.messages_in(Scope::Mailbox(drafts));
    let kept = kept.into_iter().filter_map(|id| rt.state.store.message(id));
    kept.map(|message| (message.to.iter().map(|to| to.email.clone()).collect(), message.subject.clone())).collect()
}

#[test]
fn quitting_asks_over_what_a_full_disk_doesnt_have_until_there_is_room() {
    let (_folder, path) = mail_file();
    let server = Server::default();
    let (mut rt, woken) = on_file(&path, &server);
    meddle(&path, FULL);
    send(&mut rt, "Contract");
    settle(&mut rt, &woken);
    assert_eq!(rt.request_quit(QuitReason::User), QuitResponse::Defer);
    settle(&mut rt, &woken);
    assert!(shows(&rt, "Quit without saving?"));
    let lost = "Ore can’t save anything on this computer right now. If you quit, what you changed last is lost, and \
                “Contract” may be lost without being sent.";
    assert!(shows(&rt, lost));
    rt.click("quit-stay");
    rt.frame(1.0 / 60.0);

    // It is tried once more as they quit again.
    meddle(&path, FREE);
    assert_eq!(rt.request_quit(QuitReason::User), QuitResponse::Defer);
    settle(&mut rt, &woken);
    assert_eq!(server.taken().len(), 1);
    assert_eq!(rt.request_quit(QuitReason::User), QuitResponse::Quit);
}

#[test]
fn quitting_asks_over_changes_the_disk_doesnt_have_with_nothing_to_send() {
    let (_folder, path) = mail_file();
    let (mut rt, _woken) = on_file(&path, &Server::default());
    meddle(&path, TAKES_NO_DRAFT);
    draft(&mut rt, "Contract");
    assert_eq!(rt.request_quit(QuitReason::User), QuitResponse::Defer, "the first save that fails is this one");
    rt.frame(1.0 / 60.0);
    assert!(shows(&rt, "If you quit, what you changed last is lost."), "{:?}", rt.state.quitting);
    let why = "Couldn’t save your changes: disk full. Ore keeps them and tries again.";
    assert!(said(&rt).iter().any(|said| said == why), "{:?}", said(&rt));
    rt.click("quit-stay");
    rt.frame(1.0 / 60.0);
    meddle(&path, FREE);
    assert_eq!(rt.request_quit(QuitReason::User), QuitResponse::Quit, "saved after all");
}

#[test]
fn quitting_sees_what_is_being_typed_on_the_disk_first() {
    let (_folder, path) = mail_file();
    let server = Server::default();
    let (mut rt, woken) = on_file(&path, &server);
    meddle(&path, TAKES_NO_DRAFT);
    press(&mut rt, Key::Command('n'), command());
    settle(&mut rt, &woken);
    type_text(&mut rt, "ploy@ore.example");
    assert_eq!(rt.request_quit(QuitReason::User), QuitResponse::Defer, "typed a moment ago, and kept nowhere yet");
    rt.frame(1.0 / 60.0);
    assert!(rt.find(ASKS).is_some() && shows(&rt, "Quit without saving?"));
    rt.click("quit-stay");
    rt.frame(1.0 / 60.0);

    meddle(&path, FREE);
    assert_eq!(rt.request_quit(QuitReason::User), QuitResponse::Quit);
    drop(rt);
    let (rt, _woken) = on_file(&path, &server);
    assert_eq!(drafts(&rt), [("ploy@ore.example".to_owned(), String::new())], "were Ore cut off right then");
}

#[test]
fn logging_out_asks_too_over_what_would_be_lost_and_over_nothing_else() {
    let (_folder, path) = mail_file();
    let server = Server::default();
    let (mut rt, woken) = on_file(&path, &server);
    rt.state.choices.undo_send = Duration::from_secs(60);
    meddle(&path, FULL);
    send(&mut rt, "Contract");
    assert_eq!(rt.request_quit(QuitReason::SessionEnd), QuitResponse::Defer, "it is in memory alone");
    rt.frame(1.0 / 60.0);
    assert!(shows(&rt, "Quit without saving?"));

    // Its server has yet to take it: it is on the disk to go as Ore opens again.
    meddle(&path, FREE);
    server.refuse_next(no_connection());
    assert_eq!(rt.request_quit(QuitReason::SessionEnd), QuitResponse::Quit);
    drop((rt, woken));
    let (rt, _woken) = on_file(&path, &server);
    assert_eq!(rt.state.store.outbox().count() + server.taken().len(), 1);
}

#[test]
fn quitting_asks_at_once_as_the_disk_fills_up_with_a_message_on_its_way() {
    let (_folder, path) = mail_file();
    let server = Server::default();
    let (servers, let_go) = OneQuiet::of(HOME, &server);
    let mailboxes = [MailboxRole::Drafts, MailboxRole::Sent];
    let (mut rt, woken) = on_file_of(&path, Box::new(servers), Provider::Imap(fixture::servers()), &mailboxes);
    send(&mut rt, "Site photos");
    until(&mut rt, &woken, |rt| {
        rt.state.store.outbox().any(|queued| matches!(queued.phase, Phase::Sending { .. }))
            && !rt.state.disk.is_noting()
    });
    meddle(&path, TAKES_NO_DRAFT);
    draft(&mut rt, "Contract");
    assert_eq!(rt.request_quit(QuitReason::User), QuitResponse::Defer);
    rt.frame(1.0 / 60.0);
    assert!(rt.find(SAYS).is_none(), "its going isn't all that quitting would cut short");
    let lost = "Ore can’t save anything on this computer right now. If you quit, what you changed last is lost, and \
                “Site photos” may be lost without being sent.";
    assert!(shows(&rt, lost));

    let_go.send(()).unwrap();
    until(&mut rt, &woken, |rt| rt.state.store.outbox().count() == 0);
    rt.frame(1.0 / 60.0);
    assert_eq!(rt.state.quitting, Quitting::Asking, "the draft is lost all the same");
    assert!(shows(
        &rt,
        "Ore can’t save anything on this computer right now. If you quit, what you changed last is lost."
    ));
}

#[test]
fn quitting_waits_for_a_disk_that_takes_its_time() {
    let (_folder, path) = mail_file();
    let (mut rt, woken) = on_file(&path, &Server::default());
    let mut held = None;
    rt.update(|app, _| held = Some(app.disk.hold_up()));
    draft(&mut rt, "Contract");
    assert_eq!(rt.request_quit(QuitReason::User), QuitResponse::Defer);
    rt.frame(1.0 / 60.0);
    assert!(rt.find(SAYS).is_none());
    rt.frame(1.1);
    rt.frame(1.0 / 60.0);
    assert!(shows(&rt, "Saving your mail before quitting…") && shows(&rt, "What you changed last"));
    assert!(shows(&rt, "If you quit now, what you changed last may be lost."));

    rt.update(|app, _| app.disk.let_go(held.take().expect("held up")));
    until(&mut rt, &woken, |rt| rt.state.quitting == Quitting::Done);
    assert!(quits(&mut rt));
}

#[test]
fn what_a_composer_asks_as_ore_quits_lies_over_whatever_is_open() {
    let (_folder, path) = mail_file();
    // Its server lists no Drafts: what is written from it is kept nowhere.
    let imap = Provider::Imap(fixture::servers());
    let (mut rt, woken) = on_file_of(&path, Box::new(Server::default()), imap, &[MailboxRole::Inbox]);
    rt.update(|app, _| {
        let prefill = Prefill { account: Some(HOME), subject: "Contract".to_owned(), ..Prefill::default() };
        assert!(composer::open_drafted(app, Request::New(Box::new(prefill)), "See you there.".to_owned(), 0.0));
    });
    settle(&mut rt, &woken);
    click(&mut rt, &woken, "add-account-button");
    assert!(rt.find("account-sheet-dialog").is_some());

    assert_eq!(rt.request_quit(QuitReason::User), QuitResponse::Defer);
    settle(&mut rt, &woken);
    rt.settle_all();
    rt.frame(1.0 / 60.0);
    let asks = rt.elements().into_iter().find(|e| e.path.ends_with("composer-1-close-dialog")).expect("it asks");
    let [x, y, w, h] = asks.rect;
    for (x, y) in [(x + w / 2.0, y + 4.0), (x + w / 2.0, y + h - 4.0)] {
        let at = rt.element_at(x, y).expect("something is drawn there").path().to_string();
        assert!(at.contains("composer-1-close"), "{at} covers what it asks");
    }
    press(&mut rt, Key::Escape, Mods::default());
    settle(&mut rt, &woken);
    assert!(rt.find("composer-1-close-dialog").is_none(), "the keys are its own");
    assert!(rt.find("account-sheet-dialog").is_some(), "and what was open is as it was");
}
