//! A message is handed to its server only once the disk has it on its way: cut off at any moment, Ore
//! knows as it opens again which may have gone.

use std::path::Path;

use ore_core::Earlier;

use super::super::TIME_TO_SEND;
use super::*;
use crate::app::outside::Outside;

#[test]
fn a_message_is_handed_to_its_server_once_the_disk_has_it_on_its_way() {
    let server = Server::default();
    let (mut rt, woken, _) = sending(&server, Duration::ZERO);
    let mut held = None;
    rt.update(|app, _| {
        held = Some(app.disk.hold_up());
        let draft = note(app, "While the disk is busy");
        app.send(draft);
    });
    rt.frame(1.0 / 60.0);
    assert!(matches!(only_queued(&rt.state).1, Phase::Preparing { tries: 1, .. }));
    assert!(rt.state.mailer.is_idle(), "cut off here, it would go again when Ore opens: it hasn't gone");

    rt.update(|app, _| app.disk.let_go(held.take().expect("held up")));
    settle(&mut rt, &woken);
    assert_eq!(server.taken().len(), 1);
    assert_eq!(rt.state.store.outbox().count(), 0);
}

#[test]
fn closing_puts_back_what_the_disk_doesnt_have_on_its_way() {
    let server = Server::default();
    let (mut rt, _woken, _) = sending(&server, Duration::from_secs(60));
    rt.update(|app, tx| {
        let draft = note(app, "As the disk hangs");
        app.send(draft);
        let _held = app.disk.hold_up();
        app.send_all();
        assert!(app.start_due(0.0) && app.disk.is_noting());
        app.finish_sending_by(rune::time::now() + Duration::from_millis(50), tx);
        assert!(app.mailer.is_idle());
    });
    assert!(server.taken().is_empty(), "it goes when Ore opens again, once");
    let (_, phase) = only_queued(&rt.state);
    let Phase::Retrying { tries: 1, earlier: Earlier::Unsent, error, .. } = phase else {
        panic!("not gone: {phase:?}")
    };
    assert_eq!(error, "Ore closed before it could go.", "not taken for one that may have");
}

#[test]
fn closing_waits_for_a_server_that_keeps_quiet_no_longer_than_it_can() {
    let server = Server::default();
    let (servers, let_go) = OneQuiet::until_let_go(&server);
    let (mut rt, woken, _) = sending_through(Box::new(servers), Duration::ZERO);
    rt.update(|app, _| {
        let work = note_from(app, fixture::WORK, "To a server that keeps quiet");
        app.send(work);
    });
    rt.frame(1.0 / 60.0);
    while rt.state.disk.is_noting() || !matches!(only_queued(&rt.state).1, Phase::Sending { .. }) {
        woken.recv_timeout(Duration::from_secs(10)).expect("each step wakes the window");
        rt.frame(1.0 / 60.0);
    }
    rt.update(|app, tx| {
        app.finish_sending_by(rune::time::now() + Duration::from_millis(50), tx);
        // Known on the disk before the wait: a quit cut short in it leaves nothing to go twice.
        assert!(app.store.take_changes().is_empty(), "the disk has it on its way");
    });

    // Left on its way, by its name there: when Ore opens again it asks what came of it.
    let name = Some(RemoteRef::new(PLACE));
    assert_eq!(only_queued(&rt.state).1, Phase::Sending { tries: 1, maybe_sent: false, name });
    assert!(server.taken().is_empty());
    let_go.send(()).unwrap();
}

#[test]
fn closing_starts_on_no_message_it_has_too_little_time_for() {
    let server = Server::default();
    let (mut rt, _woken, _) = sending(&server, Duration::from_secs(60));
    rt.update(|app, tx| {
        let draft = note(app, "As the computer shuts down");
        app.send(draft);
        app.finish_sending_by(rune::time::now() + TIME_TO_SEND / 2, tx);
    });
    assert!(server.taken().is_empty());
    let (id, phase) = only_queued(&rt.state);
    assert!(matches!(phase, Phase::Held { .. }), "whole, for Ore to send once it opens: {phase:?}");
    assert!(rt.state.store.is_going(id, format::now()));
}

/// A window on the mail file at `path`, with an account that sends through `server`, which keeps no
/// copy of what it sends.
pub(in crate::app) fn on_file(path: &Path, server: &Server) -> (Runtime<App>, Receiver<()>) {
    on_file_of(path, Box::new(server.clone()), Provider::Imap(fixture::servers()), &[MailboxRole::Drafts])
}

/// A window on the mail file at `path`, with an account of `provider`'s that sends through what `servers`
/// give it, and has `mailboxes`.
pub(in crate::app) fn on_file_of(
    path: &Path,
    servers: Box<dyn Servers>,
    provider: Provider,
    mailboxes: &[MailboxRole],
) -> (Runtime<App>, Receiver<()>) {
    let outside = Outside::memory(Arc::new(FakeWeb::default()), None);
    let mut app = App::on_file(path.to_owned(), outside).syncing_with(servers);
    app.choices.undo_send = Duration::ZERO;
    let (mut rt, woken) = window(app);
    settle(&mut rt, &woken);
    if rt.state.store.accounts().is_empty() {
        let account = Account::new(HOME, provider, "me@home.example", "Me");
        let named = |(id, &role)| Mailbox::new(MailboxId(id), HOME, role, format!("{role:?}"));
        let mailboxes = (1..).zip(mailboxes).map(named).collect();
        rt.update(|app, _| app.store.add_account(account, mailboxes).unwrap());
        settle(&mut rt, &woken);
    }
    (rt, woken)
}

pub(in crate::app) const HOME: AccountId = AccountId(1);

/// Has a mail file take no message on its way out, as a full disk doesn't.
pub(in crate::app) const FULL: &str =
    "CREATE TRIGGER full BEFORE INSERT ON outbox BEGIN SELECT RAISE(ABORT, 'disk full'); END";

/// Runs `statement` on the mail file at `path`, as nothing of Ore's would.
pub(in crate::app) fn meddle(path: &Path, statement: &str) {
    rusqlite::Connection::open(path).unwrap().execute_batch(statement).unwrap();
}

#[test]
fn a_message_a_full_disk_cant_keep_isnt_sent_until_it_can() {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("Mail.sqlite");
    let server = Server::default();
    let (mut rt, woken) = on_file(&path, &server);
    meddle(&path, FULL);
    rt.update(|app, _| {
        let draft = note_from(app, HOME, "Contract");
        app.send(draft);
    });
    settle(&mut rt, &woken);
    assert!(server.taken().is_empty(), "were Ore cut off now, it wouldn't know that it went");
    let told = said(&rt);
    let why = "“Contract” hasn’t been sent yet. Ore couldn’t save it on this computer first: disk full. ";
    assert!(told.iter().any(|said| said.starts_with(why)), "{told:?}");

    meddle(&path, "DROP TRIGGER full");
    rt.update(|app, _| app.store.hurry_outbox(HOME, format::now()));
    settle(&mut rt, &woken);
    assert_eq!(server.taken().len(), 1, "it goes once there is room");
    assert_eq!(rt.state.store.outbox().count(), 0);
    rt.update(|app, tx| app.close(tx));

    let (rt, _woken) = on_file(&path, &server);
    assert_eq!((rt.state.store.outbox().count(), server.taken().len()), (0, 1), "and once alone");
}

#[test]
fn the_outbox_shows_a_message_the_disk_turned_back_as_it_stands() {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("Mail.sqlite");
    let (mut rt, woken) = on_file(&path, &Server::default());
    meddle(&path, FULL);
    rt.update(|app, _| {
        let draft = note_from(app, HOME, "Contract");
        app.send(draft);
    });
    settle(&mut rt, &woken);
    click(&mut rt, &woken, "outbox-button");
    assert!(rt.find("outbox-1-send").is_some(), "Try Now");
    rt.update(|app, _| app.store.hurry_outbox(HOME, format::now()));
    settle(&mut rt, &woken);
    assert!(matches!(only_queued(&rt.state).1, Phase::Retrying { tries: 2, .. }));
    assert!(rt.find("outbox-1-send").is_some(), "tried again, and turned back again");
}

#[test]
fn a_message_held_as_ore_was_cut_off_is_told_of_as_it_goes() {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("Mail.sqlite");
    let server = Server::default();
    let (mut rt, woken) = on_file(&path, &server);
    rt.state.choices.undo_send = Duration::from_secs(60);
    rt.update(|app, _| {
        let draft = note_from(app, HOME, "Contract");
        app.send(draft);
    });
    settle(&mut rt, &woken);
    drop((rt, woken));

    let (mut rt, woken) = on_file(&path, &server);
    assert!(matches!(only_queued(&rt.state).1, Phase::Held { .. }) && server.taken().is_empty());
    assert_eq!(said(&rt), ["Sending “Contract”…"], "it goes in a moment, and not without a word");
    rt.update(|app, _| app.send_all());
    settle(&mut rt, &woken);
    assert_eq!(server.taken().len(), 1);
    assert!(said(&rt).iter().any(|said| said.starts_with("“Contract” was sent.")), "{:?}", said(&rt));
}

#[test]
fn a_message_the_disk_never_answers_for_isnt_sent() {
    let server = Server::default();
    let (mut rt, woken, _) = sending(&server, Duration::ZERO);
    rt.update(|app, _| {
        app.disk.trip();
        let draft = note(app, "As Ore trips");
        app.send(draft);
    });
    settle(&mut rt, &woken);
    assert!(server.taken().is_empty());
    assert!(!rt.state.disk.is_noting());
    assert!(matches!(only_queued(&rt.state).1, Phase::Retrying { earlier: Earlier::Unsent, .. }));
}
