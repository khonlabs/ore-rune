use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::mpsc::{Receiver, Sender};
use std::time::Duration;

use ore_core::{MessageId, ServerError, fixture};
use ore_sync::SendError;
use rune::dirs::AppDirs;
use rune::{QuitReason, QuitResponse, Runtime};
use tempfile::TempDir;

use super::*;
use crate::app::disk::HeldUp;
use crate::app::fake_web::FakeWeb;
use crate::app::outbox::{OneQuiet, Server, note_from};
use crate::app::{APP_ID, Folders};
use crate::testing::{said, settle, shows, told, window};

mod kept;

const SAYS: &str = "quit-waits-dialog";
const ASKS: &str = "quit-asks-dialog";

#[test]
fn quitting_with_nothing_under_way_goes_on() {
    let mut quitting = Quitting::No;
    assert_eq!(quitting.step(Event::Asked(Remains::Nothing, 5.0)), Effect::GoOn);
    assert_eq!(quitting, Quitting::No);
}

#[test]
fn quitting_waits_quietly_at_first_then_says_what_for() {
    let mut quitting = Quitting::No;
    assert_eq!(quitting.step(Event::Asked(Remains::Sending, 5.0)), Effect::None);
    assert_eq!(quitting.says_at(), Some(6.0));
    assert_eq!(quitting.step(Event::Looked(Remains::Sending, 5.9)), Effect::None);
    assert!(!quitting.has_dialog());
    assert_eq!(quitting.step(Event::Looked(Remains::Sending, 6.0)), Effect::None);
    assert_eq!(quitting, Quitting::Saying);
    assert_eq!(quitting.step(Event::Looked(Remains::Nothing, 60.0)), Effect::GoOn);
    assert!(!quitting.has_dialog());
    assert_eq!(quitting.step(Event::Asked(Remains::Nothing, 60.0)), Effect::GoOn);
    assert_eq!(quitting, Quitting::No);
}

#[test]
fn quitting_waits_for_the_disks_word_once_however_much_comes_meanwhile() {
    let mut quitting = Quitting::No;
    assert_eq!(quitting.step(Event::Asked(Remains::Writing, 5.0)), Effect::None);
    assert_eq!(quitting.step(Event::Looked(Remains::Writing, 6.0)), Effect::None);
    assert_eq!(quitting, Quitting::Saying);
    assert_eq!(quitting.step(Event::Looked(Remains::Nothing, 6.5)), Effect::GoOn);
    // A sync goes on all the while: closing waits for what it gave the disk last.
    assert_eq!(quitting.step(Event::Looked(Remains::Writing, 6.5)), Effect::None);
    assert_eq!(quitting.step(Event::Asked(Remains::Writing, 6.5)), Effect::GoOn);
}

#[test]
fn what_comes_before_the_quit_it_asked_for_is_waited_for_too() {
    let mut quitting = Quitting::Done;
    assert_eq!(quitting.step(Event::Looked(Remains::Sending, 7.0)), Effect::None);
    assert_eq!(quitting.step(Event::Asked(Remains::Sending, 7.0)), Effect::None);
    assert_eq!(quitting, Quitting::Waiting { says_at: 8.0 });
    let mut quitting = Quitting::Done;
    assert_eq!(quitting.step(Event::Asked(Remains::Stuck, 7.0)), Effect::None);
    assert_eq!(quitting, Quitting::Asking, "the disk couldn't write the last of it");
}

#[test]
fn quitting_again_while_ore_waits_says_what_for_at_once() {
    let mut quitting = Quitting::Waiting { says_at: 6.0 };
    assert_eq!(quitting.step(Event::Asked(Remains::Sending, 5.1)), Effect::None);
    assert_eq!(quitting, Quitting::Saying);
}

#[test]
fn what_goes_wrong_meanwhile_calls_quitting_off_once() {
    let mut quitting = Quitting::Saying;
    assert_eq!(quitting.step(Event::Told), Effect::None);
    assert!(!quitting.has_dialog(), "a notice says it, uncovered");
    // Nothing is left to wait for, for it failed: that isn't a reason to go.
    assert_eq!(quitting.step(Event::Looked(Remains::Nothing, 7.0)), Effect::CallOff);
    assert_eq!(quitting.step(Event::Looked(Remains::Nothing, 8.0)), Effect::None);
    assert_eq!(quitting.step(Event::Told), Effect::None);
    assert_eq!(quitting, Quitting::No, "nothing keeps the next quit");
}

#[test]
fn the_person_can_quit_without_waiting_or_stay() {
    let mut quitting = Quitting::Saying;
    assert_eq!(quitting.step(Event::QuitNow), Effect::GoOn);
    assert_eq!(quitting.step(Event::Asked(Remains::Sending, 9.0)), Effect::GoOn, "it isn't asked again");
    let mut quitting = Quitting::Saying;
    assert_eq!(quitting.step(Event::Stay), Effect::CallOff);
    assert_eq!(quitting, Quitting::No);
}

#[test]
fn quitting_without_waiting_is_for_that_once() {
    let mut quitting = Quitting::Now;
    assert_eq!(quitting.step(Event::Stay), Effect::CallOff, "a composer asks, or the update doesn't go in");
    assert_eq!(quitting.step(Event::Asked(Remains::Sending, 9.0)), Effect::None, "the next time, it waits again");
    assert_eq!(quitting, Quitting::Waiting { says_at: 10.0 });
}

#[test]
fn messages_that_cant_go_yet_are_asked_about() {
    let mut quitting = Quitting::Waiting { says_at: 6.0 };
    assert_eq!(quitting.step(Event::Looked(Remains::Stuck, 5.5)), Effect::None);
    assert_eq!(quitting, Quitting::Asking, "tried once more, and not gone");
    assert_eq!(quitting.step(Event::Looked(Remains::Sending, 21.0)), Effect::None);
    assert_eq!(quitting, Quitting::Asking, "a try made meanwhile doesn't take the question away");
    assert_eq!(quitting.step(Event::Looked(Remains::Finishing, 21.5)), Effect::None);
    assert_eq!(quitting, Quitting::Saying, "but its going does, though its copy for Sent is still to file");
    let mut quitting = Quitting::Asking;
    assert_eq!(quitting.step(Event::Looked(Remains::Nothing, 22.0)), Effect::GoOn, "with nothing left, Ore quits");

    let mut quitting = Quitting::No;
    assert_eq!(quitting.step(Event::Asked(Remains::Stuck, 5.0)), Effect::None);
    assert_eq!(quitting, Quitting::Asking);
    assert_eq!(quitting.step(Event::Asked(Remains::Sending, 9.0)), Effect::None);
    assert_eq!(quitting, Quitting::Saying, "quitting again tries them again");
    assert_eq!(quitting.step(Event::Looked(Remains::Stuck, 9.5)), Effect::None);
    assert_eq!(quitting.step(Event::QuitNow), Effect::GoOn);
    assert_eq!(quitting.step(Event::Asked(Remains::Stuck, 9.6)), Effect::GoOn);
}

#[test]
fn what_is_left_is_what_ore_waits_for_or_asks_about() {
    let names = |count: usize| vec!["Plans".to_owned(); count];
    let left = |sending, filing, waiting, keeps| {
        let waiting = vec![Waiting { subject: "Lunch".to_owned(), until: Until::Tried }; waiting];
        Unfinished { sending: names(sending), filing: names(filing), waiting, keeps, ..Unfinished::default() }.remains()
    };
    assert_eq!(left(0, 0, 0, Keeps::All), Remains::Nothing);
    assert_eq!(left(0, 0, 0, Keeps::Asked), Remains::Writing);
    assert_eq!(left(0, 1, 0, Keeps::Asked), Remains::Finishing);
    assert_eq!(left(0, 1, 1, Keeps::All), Remains::Sending, "a copy to file, and then a message to ask about");
    assert_eq!(left(1, 1, 1, Keeps::All), Remains::Sending);
    assert_eq!(left(0, 0, 1, Keeps::Asked), Remains::Stuck);
    assert_eq!(left(1, 1, 0, Keeps::Not), Remains::Stuck, "what is lost by quitting is asked about first");
}

/// Ore with a message just sent, to be taken back for a while yet, from an account whose server
/// keeps quiet until it is let go.
fn sending_to_a_quiet_server(server: &Server) -> (Runtime<App>, Receiver<()>, Sender<()>) {
    let (servers, let_go) = OneQuiet::until_let_go(server);
    let mut app = App::demo(Arc::new(FakeWeb::default()), None).syncing_with(Box::new(servers));
    app.choices.undo_send = Duration::from_secs(60);
    let (mut rt, woken) = window(app);
    rt.update(|app, _| {
        let draft = note_from(app, fixture::WORK, "Plans for Friday");
        app.send(draft);
    });
    settle(&mut rt, &woken);
    (rt, woken, let_go)
}

/// Runs frames, as work done wakes the window, until quitting stands as `is` says.
fn until(rt: &mut Runtime<App>, woken: &Receiver<()>, is: impl Fn(&Runtime<App>) -> bool) {
    rt.frame(1.0 / 60.0);
    while !is(rt) {
        woken.recv_timeout(Duration::from_secs(10)).expect("finished work wakes the window");
        rt.frame(1.0 / 60.0);
    }
}

/// Whether the window asked to go on quitting, rather than to call it off, and Ore lets it as Rune
/// asks once more.
fn quits(rt: &mut Runtime<App>) -> bool {
    rt.core_mut().take_quit_consent().is_some_and(|asked| format!("{asked:?}").starts_with("Request"))
        && rt.request_quit(QuitReason::User) == QuitResponse::Quit
}

#[test]
fn quitting_waits_for_a_message_on_its_way_and_then_quits() {
    let server = Server::default();
    let (mut rt, woken, let_go) = sending_to_a_quiet_server(&server);
    assert!(rt.state.quitting == Quitting::No && server.taken().is_empty(), "held");

    assert_eq!(rt.request_quit(QuitReason::User), QuitResponse::Defer);
    rt.frame(1.0 / 60.0);
    assert!(rt.find(SAYS).is_none(), "most are done in a moment: nothing flashes by");
    let [(notice, said)] = &told(&rt)[..] else { panic!("one notice: {:?}", told(&rt)) };
    assert_eq!(said, "Sending “Plans for Friday”…");
    assert!(rt.find(&format!("notice-{notice}-undo")).is_none(), "nothing offers to take it back any more");

    let_go.send(()).unwrap();
    until(&mut rt, &woken, |rt| rt.state.quitting == Quitting::Done);
    assert_eq!(server.taken().len(), 1);
    assert_eq!(rt.state.store.outbox().count(), 0);
    assert!(quits(&mut rt));
}

#[test]
fn ore_says_what_it_waits_for_and_the_person_quits_now() {
    let server = Server::default();
    let (mut rt, woken, _let_go) = sending_to_a_quiet_server(&server);
    rt.update(|app, _| app.settings.open());
    assert_eq!(rt.request_quit(QuitReason::User), QuitResponse::Defer);
    rt.frame(1.1);
    rt.frame(1.0 / 60.0);
    assert!(rt.find(SAYS).is_some());
    assert!(!rt.state.settings.is_open(), "nothing covers what it says");
    assert!(shows(&rt, "Sending your message before quitting…") && shows(&rt, "“Plans for Friday”"));

    rt.click("quit-now");
    rt.frame(1.0 / 60.0);
    assert!(quits(&mut rt));
    let before = rune::time::now();
    rt.update(|app, tx| app.close(tx));
    assert!(rune::time::now() - before < Duration::from_secs(5), "closing waits for nothing either");
    drop(woken);
}

#[test]
fn staying_lets_the_message_go_on_and_ore_with_it() {
    let server = Server::default();
    let (mut rt, woken, let_go) = sending_to_a_quiet_server(&server);
    for _ in 0..2 {
        assert_eq!(rt.request_quit(QuitReason::User), QuitResponse::Defer);
    }
    rt.frame(1.0 / 60.0);
    assert!(rt.find(SAYS).is_some(), "asked twice, it says why at once");
    rt.click("quit-stay");
    rt.frame(1.0 / 60.0);
    let_go.send(()).unwrap();
    settle(&mut rt, &woken);
    assert_eq!(server.taken().len(), 1);
    assert!(!quits(&mut rt));
    assert!(rt.find(SAYS).is_none());
}

fn no_connection() -> SendError {
    SendError::TurnedBack(ServerError::Unavailable("No connection.".to_owned()))
}

#[test]
fn ore_asks_before_it_quits_over_a_message_that_cant_go_yet() {
    let server = Server::default();
    server.refuse_next(no_connection());
    let (mut rt, woken, let_go) = sending_to_a_quiet_server(&server);
    assert_eq!(rt.request_quit(QuitReason::User), QuitResponse::Defer);
    rt.frame(1.0 / 60.0);
    let_go.send(()).unwrap();
    until(&mut rt, &woken, |rt| rt.state.quitting == Quitting::Asking);
    rt.frame(1.0 / 60.0);
    assert!(rt.find(ASKS).is_some() && shows(&rt, "Quit with a message in the Outbox?"));
    let late = "“Plans for Friday” hasn’t been sent yet. No connection. Ore keeps trying while it’s open.";
    assert_eq!(said(&rt), [late], "and why");
    rt.click("quit-stay");
    rt.frame(1.0 / 60.0);
    assert!(rt.find(ASKS).is_none() && !quits(&mut rt));

    server.refuse_next(no_connection());
    let_go.send(()).unwrap();
    assert_eq!(rt.request_quit(QuitReason::User), QuitResponse::Defer);
    until(&mut rt, &woken, |rt| rt.state.quitting == Quitting::Asking);
    rt.frame(1.0 / 60.0);
    rt.click("quit-now");
    rt.frame(1.0 / 60.0);
    assert!(quits(&mut rt), "the person goes when they like");
}

#[test]
fn quitting_tries_a_message_that_waits_for_another_try_once_more() {
    let server = Server::default();
    server.refuse_next(no_connection());
    let (mut rt, woken, let_go) = sending_to_a_quiet_server(&server);
    rt.update(|app, _| app.send_all());
    rt.frame(1.0 / 60.0);
    let_go.send(()).unwrap();
    settle(&mut rt, &woken);
    assert!(server.taken().is_empty() && rt.state.store.outbox().count() == 1, "it waits for a while");

    let_go.send(()).unwrap();
    assert_eq!(rt.request_quit(QuitReason::User), QuitResponse::Defer, "it can go now for all Ore knows");
    until(&mut rt, &woken, |rt| rt.state.quitting == Quitting::Done);
    assert_eq!(server.taken().len(), 1);
    assert!(quits(&mut rt));
}

#[test]
fn what_ore_asks_over_a_message_is_true_as_its_next_try_comes() {
    let server = Server::default();
    server.refuse_next(no_connection());
    let (mut rt, woken, let_go) = sending_to_a_quiet_server(&server);
    assert_eq!(rt.request_quit(QuitReason::User), QuitResponse::Defer);
    let_go.send(()).unwrap();
    until(&mut rt, &woken, |rt| rt.state.quitting == Quitting::Asking);
    rt.frame(1.0 / 60.0);
    assert!(shows(&rt, "“Plans for Friday” hasn’t been sent, and Ore can’t send it until you open Ore again."));

    rt.update(|app, _| app.store.hurry_outbox(fixture::WORK, format::now()));
    until(&mut rt, &woken, |rt| !rt.state.unfinished().sending.is_empty());
    rt.frame(1.0 / 60.0);
    assert!(shows(&rt, "“Plans for Friday” is on its way now, and may not go if you quit."));
    let_go.send(()).unwrap();
    until(&mut rt, &woken, |rt| rt.state.quitting == Quitting::Done);
    assert_eq!(server.taken().len(), 1);
    assert!(quits(&mut rt), "its going answers what Ore asked");
}

/// Ore as the person saves a file to `to`, which the disk doesn't come to yet.
fn saving(root: &Path, to: PathBuf) -> (Runtime<App>, Receiver<()>, HeldUp) {
    let folders = Folders::of(&AppDirs::rooted(root, APP_ID));
    let (mut rt, woken) = window(App::demo(Arc::new(FakeWeb::default()), Some(folders)));
    settle(&mut rt, &woken);
    let (message, part) = file_named(&rt.state, "sync-notes.pdf");
    let mut held = None;
    rt.update(|app, tx| {
        app.save_file(message, &part, tx);
        held = Some(app.disk.hold_up());
    });
    rt.frame(1.0 / 60.0);
    rt.resolve_file_dialog(Some(to)).unwrap();
    rt.frame(1.0 / 60.0);
    (rt, woken, held.expect("the disk is held up"))
}

/// The message in the demo that has the file `name`, and the file's part.
fn file_named(app: &App, name: &str) -> (MessageId, String) {
    let messages = app.store.messages_in(ore_core::Scope::Mailbox(fixture::RELEASE));
    let found = messages.into_iter().find_map(|id| {
        let file = app.store.message(id)?.attachments.listed().iter().find(|file| file.name == name)?;
        Some((id, file.part.clone()))
    });
    found.expect("the demo has the file")
}

#[test]
fn quitting_waits_for_a_file_being_saved() {
    let root = TempDir::new().unwrap();
    let to = root.path().join("notes.pdf");
    let (mut rt, woken, held) = saving(root.path(), to.clone());
    assert_eq!(rt.request_quit(QuitReason::User), QuitResponse::Defer);
    rt.frame(1.1);
    rt.frame(1.0 / 60.0);
    assert!(shows(&rt, "Saving your file before quitting…") && shows(&rt, "“sync-notes.pdf”"));

    rt.update(|app, _| app.disk.let_go(held));
    until(&mut rt, &woken, |rt| rt.state.quitting == Quitting::Done);
    assert!(fs::read(&to).unwrap().starts_with(b"%PDF-"), "where it was saved to, whole");
    assert!(quits(&mut rt));
}

#[test]
fn a_file_that_cant_be_saved_keeps_ore_open_and_says_so() {
    let root = TempDir::new().unwrap();
    let (mut rt, woken, held) = saving(root.path(), root.path().join("Gone/notes.pdf"));
    assert_eq!(rt.request_quit(QuitReason::User), QuitResponse::Defer);
    rt.update(|app, _| app.disk.let_go(held));
    settle(&mut rt, &woken);
    assert!(told(&rt)[0].1.starts_with("Couldn’t save “sync-notes.pdf”"), "{:?}", told(&rt));
    assert!(!quits(&mut rt));
}

#[test]
fn logging_out_doesnt_wait_but_closing_finishes_the_save() {
    let root = TempDir::new().unwrap();
    let to = root.path().join("notes.pdf");
    let (mut rt, _woken, held) = saving(root.path(), to.clone());
    assert_eq!(rt.request_quit(QuitReason::SessionEnd), QuitResponse::Quit, "the system would go on without it");
    rt.update(|app, tx| {
        app.disk.let_go(held);
        app.close(tx);
    });
    assert!(fs::read(&to).unwrap().starts_with(b"%PDF-"), "where it was saved to before Ore closed");
}
