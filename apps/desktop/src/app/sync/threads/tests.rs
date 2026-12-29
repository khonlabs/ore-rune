//! The rest of the conversations the reader opens, asked of their servers: a demo server stands in
//! for one, its first read leaving out a conversation's first message.

use std::collections::BTreeSet;
use std::sync::Arc;
use std::sync::mpsc::Receiver;

use jiff::SignedDuration;
use ore_core::{
    Account, AccountId, Action, Address, Attachments, DeedId, Flags, Header, MailStore, MailboxRole, MessageId,
    NewMessage, Provider, RemoteMailbox, RemoteMailboxId, RemoteRef, Scope, ServerError, ThreadId, Timestamp, Undo,
    retry,
};
use ore_feature_message_list::{MessageListHost, RowAct};
use ore_sync::demo::DemoServer;
use ore_ui::format;
use rune::Runtime;

use super::super::Providers;
use super::{Ask, Event, Lookup, Threads, Turn, opened, step};
use crate::App;
use crate::app::fake_web::FakeWeb;
use crate::app::history::{Change, History};
use crate::app::outside::Outside;
use crate::testing::{demo, settle, shows, window};

const ONE: AccountId = AccountId(1);
const TWO: AccountId = AccountId(2);

/// The account kept up to date with a server, beside the demo's own.
const SYNCED: AccountId = AccountId(3);

/// How many of its newest messages the server's first read lists: so many that the list, at its top,
/// has all it wants ahead of it from the newer half.
const FIRST_READ: usize = 400;

const INBOX: &str = "INBOX";
const ARCHIVE: &str = "Archive";

/// The conversation: notes in the Archive, older than the first read, and the answer to them.
const NOTES: &str = "Notes from Monday";
const ANSWER: &str = "Re: Notes from Monday";

#[test]
fn a_conversation_is_looked_up_each_time_another_message_opens() {
    let mut threads = Threads::default();
    let (first, second) = (MessageId(1), MessageId(2));
    assert_eq!(threads.moved(Some(first)), Some(first));
    assert_eq!(threads.moved(Some(first)), None, "still open");
    assert_eq!(threads.moved(None), None, "nothing open");
    assert_eq!(threads.moved(Some(first)), Some(first), "opened again");
    assert_eq!(threads.moved(Some(second)), Some(second));
}

/// The conversation of `message`, of `account`, to which `deed` was done.
fn acted_on(message: u64, account: AccountId, deed: DeedId) -> Ask {
    Ask { deeds: vec![deed], ..shown(message, account) }
}

/// The conversation of `message`, opened with nothing done to it.
fn shown(message: u64, account: AccountId) -> Ask {
    Ask { account, message: MessageId(message), deeds: Vec::new(), failures: 0 }
}

const DEED: DeedId = DeedId(1);
const OTHER: DeedId = DeedId(2);

fn second(second: i64) -> Timestamp {
    Timestamp::from_second(second).unwrap()
}

/// `lookups` under way, conversation 1 the first of them.
fn looking_up<const N: usize>(lookups: [Lookup; N]) -> Threads {
    let mut threads = Threads::default();
    for (thread, lookup) in (1..).map(ThreadId).zip(lookups) {
        put(&mut threads, thread, lookup);
    }
    threads
}

/// Has asking about conversation `thread` stand as `lookup` says, whatever it did.
fn put(threads: &mut Threads, thread: ThreadId, lookup: Lookup) {
    if let Some(before) = threads.lookups.remove(&thread) {
        before.ask().into_iter().for_each(|ask| threads.queue(ask.account).remove(thread, &before));
    }
    lookup.ask().into_iter().for_each(|ask| threads.queue(ask.account).insert(thread, &lookup));
    threads.lookups.insert(thread, lookup);
}

/// When the conversation of `account` first in turn may be asked about, where not at once.
fn due(threads: &Threads, account: AccountId) -> Option<f64> {
    threads.queues.get(&account)?.due()
}

#[test]
fn one_conversation_of_an_account_is_asked_about_at_a_time_the_one_opened_last_first_then_those_acted_on_in_turn() {
    let mut threads = looking_up([
        Lookup::Waiting(acted_on(1, ONE, DEED), Turn::ActedOn(1)),
        Lookup::Waiting(acted_on(2, ONE, DEED), Turn::ActedOn(2)),
        Lookup::Waiting(shown(3, ONE), opened(3)),
        Lookup::Waiting(shown(4, ONE), opened(4)),
        Lookup::Waiting(acted_on(5, TWO, DEED), Turn::ActedOn(5)),
    ]);
    let mut asked = Vec::new();
    while let Some((thread, _)) = threads.next(ONE, 0.0) {
        threads.step(thread, Event::Asked);
        assert_eq!(threads.next(ONE, 0.0), None, "one at a time");
        assert_eq!(threads.next(TWO, 0.0), Some((ThreadId(5), MessageId(5))), "each account's on its own");
        threads.step(thread, Event::Answered);
        asked.push(thread.0);
    }
    assert_eq!(asked, [4, 3, 1, 2]);
}

#[test]
fn those_acted_on_are_asked_about_a_while_apart_and_one_opened_at_once() {
    let mut threads = looking_up([
        Lookup::Waiting(acted_on(1, ONE, DEED), Turn::ActedOn(1)),
        Lookup::Waiting(acted_on(2, TWO, DEED), Turn::ActedOn(2)),
    ]);
    threads.queue(ONE).paced = Some(5.0);
    assert_eq!(threads.next(ONE, 4.0), None);
    assert_eq!(due(&threads, ONE), Some(5.0), "asked for then");
    assert_eq!(threads.next(ONE, 5.0), Some((ThreadId(1), MessageId(1))));
    assert!(threads.next(TWO, 4.0).is_some() && due(&threads, TWO).is_none(), "each account on its own");

    threads.step(ThreadId(3), Event::Wanted(shown(3, ONE), opened(3)));
    assert_eq!(threads.next(ONE, 4.0), Some((ThreadId(3), MessageId(3))), "the person waits to read it");
    assert_eq!(due(&threads, ONE), None);
    threads.step(ThreadId(3), Event::Asked);
    assert_eq!((threads.next(ONE, 9.0), due(&threads, ONE)), (None, None), "until its server answers");
}

#[test]
fn what_is_done_to_a_conversation_is_kept_in_turn_until_its_server_answers() {
    let mut lookup = Lookup::default();
    step(&mut lookup, Event::Wanted(acted_on(1, ONE, DEED), Turn::ActedOn(1)));
    step(&mut lookup, Event::Asked);
    step(&mut lookup, Event::Wanted(acted_on(1, ONE, OTHER), Turn::ActedOn(2)));
    assert_eq!(lookup.deeds(), [DEED, OTHER]);
    step(&mut lookup, Event::Answered);
    assert_eq!(lookup, Lookup::Answered);
    step(&mut lookup, Event::Wanted(acted_on(1, ONE, OTHER), Turn::ActedOn(3)));
    assert_eq!(lookup, Lookup::Answered, "it isn't asked about again");
}

#[test]
fn what_is_taken_back_is_forgotten_and_a_conversation_nothing_is_left_to_do_to_isnt_asked_about() {
    let archived = || acted_on(1, ONE, DEED);
    let left = |mut lookup: Lookup| {
        step(&mut lookup, Event::Forgotten(OTHER));
        assert_ne!(lookup, Lookup::Unasked, "another thing done to it");
        step(&mut lookup, Event::Forgotten(DEED));
        lookup
    };
    assert_eq!(left(Lookup::Waiting(archived(), Turn::ActedOn(1))), Lookup::Unasked);
    assert_eq!(left(Lookup::Failed(archived(), second(1))), Lookup::Unasked);
    assert_eq!(left(Lookup::Asking(archived())), Lookup::Asking(shown(1, ONE)), "being asked, it is answered");
    let open = Lookup::Waiting(shown(1, ONE), opened(1));
    assert_eq!(left(Lookup::Waiting(archived(), opened(1))), open, "the reader still shows it whole");
}

#[test]
fn one_whose_server_couldnt_say_is_asked_again_once_sync_has_reached_it_since_each_time_later() {
    let mut threads = looking_up([
        Lookup::Waiting(acted_on(1, ONE, DEED), Turn::ActedOn(1)),
        Lookup::Waiting(acted_on(2, ONE, OTHER), Turn::ActedOn(2)),
    ]);
    for failures in 1..12 {
        put(&mut threads, ThreadId(2), Lookup::Waiting(acted_on(2, ONE, OTHER), Turn::ActedOn(u64::MAX)));
        threads.step(ThreadId(1), Event::Asked);
        let at = format::now();
        threads.failed(ThreadId(1));
        assert_eq!(threads.next(ONE, 0.0), None, "nor is another, its server out of reach");
        threads.reached(ONE, second(1), second(i64::MAX / 1_000_000_000));
        assert_eq!(threads.next(ONE, 0.0), None, "not reached since");

        let since = at + SignedDuration::from_secs(5);
        threads.reached(ONE, since, since);
        assert_eq!(threads.next(ONE, 0.0).map(|(thread, _)| thread), Some(ThreadId(2)), "another is, in its turn");
        assert!(matches!(threads.lookups[&ThreadId(1)], Lookup::Failed(..)), "asked a moment ago");
        let waited = since + retry::wait_after(failures);
        threads.reached(ONE, waited, waited);
        assert!(matches!(threads.lookups[&ThreadId(1)], Lookup::Waiting(..)), "however many times it failed");
    }
    assert_eq!(threads.take_over(), [].into(), "what was done to it is never let go");
}

#[test]
fn one_whose_server_couldnt_say_is_asked_again_though_the_clock_was_set_back_since() {
    let mut threads = looking_up([Lookup::Asking(acted_on(1, ONE, DEED))]);
    threads.failed(ThreadId(1));
    threads.reached(ONE, second(1), second(2));
    assert_eq!(threads.next(ONE, 0.0).map(|(thread, _)| thread), Some(ThreadId(1)));
}

#[test]
fn one_opened_is_asked_about_at_once_whatever_failed_before() {
    let mut threads = looking_up([
        Lookup::Failed(acted_on(1, ONE, DEED), second(1)),
        Lookup::Waiting(acted_on(2, ONE, OTHER), Turn::ActedOn(2)),
    ]);
    threads.queue(ONE).unreached = Some(second(1));
    assert_eq!(threads.next(ONE, 0.0), None);
    threads.step(ThreadId(1), Event::Wanted(shown(1, ONE), opened(3)));
    assert_eq!(threads.next(ONE, 0.0).map(|(thread, _)| thread), Some(ThreadId(1)));
}

#[test]
fn what_a_stopped_accounts_server_was_asked_is_asked_again_and_a_removed_accounts_is_forgotten() {
    let mut threads = looking_up([
        Lookup::Asking(shown(1, ONE)),
        Lookup::Asking(acted_on(2, TWO, DEED)),
        Lookup::Answered,
        Lookup::Waiting(acted_on(4, ONE, DEED), Turn::ActedOn(4)),
    ]);
    threads.stopped(ONE);
    assert_eq!(asked(&threads), [2, 3, 4], "the one shown is, when next opened");
    threads.stopped(TWO);
    assert!(matches!(threads.lookups[&ThreadId(2)], Lookup::Failed(..)), "what was done to it isn't lost");

    threads.follow(|account| *account != TWO);
    assert_eq!(asked(&threads), [3, 4], "answered stays answered");
}

/// Mail that answers messages of two conversations makes them one: what is done to it from then on is
/// done to what comes of either, and each is still asked about.
#[test]
fn what_is_done_to_conversations_joined_since_is_done_to_what_comes_of_each() {
    let mut store = ore_core::fixture::demo();
    let inbox = store.mailbox_with_role(ONE, MailboxRole::Inbox).unwrap().id;
    let like = store.message(store.messages_in(Scope::Mailbox(inbox))[0]).unwrap().clone();
    let come = |store: &mut MailStore, id: &str, answers: &[&str]| {
        let new = NewMessage {
            subject: "Plans".to_owned(),
            message_id: Some(message_id(id).into()),
            in_reply_to: None,
            references: answers.iter().map(|id| message_id(id).into()).collect(),
            thread_hint: None,
            ..like.clone().into()
        };
        store.ingest(new).unwrap()
    };
    let (one, two) = (come(&mut store, "one", &[]), come(&mut store, "two", &[]));
    let thread = |store: &MailStore, id| store.message(id).unwrap().thread;
    assert_ne!(thread(&store, one), thread(&store, two));

    let mut threads = Threads::default();
    threads.follow_mail(&mut store);
    let deeds: Vec<DeedId> =
        [one, two].iter().map(|&id| store.note_deed(id, Action::Trash, second(1)).unwrap()).collect();
    for (&message, &deed) in [one, two].iter().zip(&deeds) {
        let ask = Ask { account: ONE, message, deeds: vec![deed], failures: 0 };
        put(&mut threads, thread(&store, message), Lookup::Waiting(ask, Turn::ActedOn(deed.0)));
    }
    let both = come(&mut store, "both", &["one", "two"]);
    assert_eq!(thread(&store, one), thread(&store, two), "one conversation now");
    let mut history = History::default();
    let moved = history.record(Change::Mail(Undo::default()));
    threads.want(&mut store, &[both], Turn::ActedOn, Some((&Action::MoveToInbox, second(9), Some(moved))));
    let held =
        |threads: &Threads| -> BTreeSet<DeedId> { threads.lookups.values().flat_map(Lookup::deeds).copied().collect() };
    let last = *held(&threads).last().unwrap();
    assert!(threads.lookups.values().all(|lookup| lookup.deeds().last() == Some(&last)), "done to each");

    let (asked, _) = threads.next(ONE, 0.0).unwrap();
    threads.step(asked, Event::Asked);
    threads.answered(&mut store, asked, one, true);
    assert!(threads.next(ONE, 0.0).is_some_and(|(other, _)| other != asked), "the other is asked about too");
    let over = threads.take_over();
    assert!(!over.contains(&last) && over.len() == 1, "until then, what was done to both isn't over");
    let (asked, _) = threads.next(ONE, 0.0).unwrap();
    threads.step(asked, Event::Answered);
    assert_eq!(&over | &threads.take_over(), [deeds[0], deeds[1], last].into());
    assert!(threads.changes.is_empty());
}

/// Opened again and again with its server out of reach, a conversation is to be read once: what is
/// kept of it doesn't grow. What Undo takes back is kept for it each time.
#[test]
fn what_is_done_to_a_conversation_again_takes_the_place_of_what_it_repeats() {
    let mut store = ore_core::fixture::demo();
    let inbox = store.mailbox_with_role(ONE, MailboxRole::Inbox).unwrap().id;
    let message = store.messages_in(Scope::Mailbox(inbox))[0];
    let thread = store.message(message).unwrap().thread;
    let mut threads = Threads::default();
    put(&mut threads, thread, Lookup::Failed(shown(message.0, ONE), second(1)));
    let mut history = History::default();
    let change = history.record(Change::Mail(Undo::default()));
    let read = Action::MarkRead(true);
    for change in [None, Some(change), None, None] {
        threads.want(&mut store, &[message], Turn::ActedOn, Some((&read, second(9), change)));
    }
    assert_eq!(threads.lookups[&thread].deeds(), [DeedId(2), DeedId(4)]);
    assert_eq!(threads.take_over(), [DeedId(1), DeedId(3)].into());
}

/// Opening an answer brings the notes it answers from their server, older than sync has read;
/// the conversation isn't asked about again.
#[test]
fn opening_a_conversation_brings_the_rest_of_it_from_its_server_once() {
    let server = server();
    let (mut rt, woken) = synced(&server);
    assert_eq!(titled(&rt.state, MailboxRole::Archive, NOTES), None, "older than the first read");

    let answer = titled(&rt.state, MailboxRole::Inbox, ANSWER).unwrap();
    open_in(&mut rt, &woken, MailboxRole::Inbox, answer);
    let notes = titled(&rt.state, MailboxRole::Archive, NOTES).expect("brought from the server");
    let thread = |message| rt.state.store.message(message).map(|message| message.thread);
    assert_eq!(thread(notes), thread(answer), "in the conversation the reader shows");
    assert!(shows(&rt, "2 messages"), "the reader shows both");
    assert!(rt.state.store.message(notes).unwrap().is_read(), "read with the rest of what opening it shows");

    let other = titled(&rt.state, MailboxRole::Inbox, "About 1").unwrap();
    open_in(&mut rt, &woken, MailboxRole::Inbox, other);
    let before = server.calls();
    open_in(&mut rt, &woken, MailboxRole::Inbox, answer);
    assert_eq!(server.calls(), before, "asked about once");
}

/// A conversation its server failed to answer for is asked about again when next opened, the
/// reader showing meanwhile what Ore holds of it.
#[test]
fn a_conversation_is_asked_about_again_once_its_server_failed_to_answer() {
    let server = server();
    let (mut rt, woken) = synced(&server);
    let answer = titled(&rt.state, MailboxRole::Inbox, ANSWER).unwrap();
    server.fail_with(Some(ServerError::Unavailable("No connection.".to_owned())));
    open_in(&mut rt, &woken, MailboxRole::Inbox, answer);
    assert_eq!(titled(&rt.state, MailboxRole::Archive, NOTES), None);

    server.fail_with(None);
    let other = titled(&rt.state, MailboxRole::Inbox, "About 1").unwrap();
    open_in(&mut rt, &woken, MailboxRole::Inbox, other);
    open_in(&mut rt, &woken, MailboxRole::Inbox, answer);
    assert!(titled(&rt.state, MailboxRole::Archive, NOTES).is_some(), "asked again");
}

/// An account waiting for the person to sign in again isn't asked: its server would turn Ore
/// down again.
#[test]
fn an_account_waiting_for_sign_in_is_not_asked() {
    let server = server();
    let (mut rt, woken) = synced(&server);
    server.fail_with(Some(ServerError::SignInRefused("The server turned down the password.".to_owned())));
    assert!(rt.update_if(|app, _| app.get_mail()));
    settle(&mut rt, &woken);
    let before = server.calls();

    let answer = titled(&rt.state, MailboxRole::Inbox, ANSWER).unwrap();
    open_in(&mut rt, &woken, MailboxRole::Inbox, answer);
    assert_eq!(server.calls(), before, "not one more sign-in for the server to turn down");
}

/// Archiving a conversation from its row, never opened, archives what Ore lacks of it too, and
/// Undo takes both back.
#[test]
fn archiving_a_row_takes_what_ore_lacks_of_its_conversation_out_of_the_inbox_and_undo_puts_it_back() {
    let server = server_with_notes_in(INBOX);
    let (mut rt, woken) = synced(&server);
    let answer = titled(&rt.state, MailboxRole::Inbox, ANSWER).unwrap();
    list(&mut rt, &woken, MailboxRole::Inbox);
    act(&mut rt, answer, RowAct::Archive);
    settle(&mut rt, &woken);
    assert!(titled(&rt.state, MailboxRole::Archive, ANSWER).is_some());
    let notes = titled(&rt.state, MailboxRole::Archive, NOTES).expect("archived with the rest");
    assert!(!rt.state.store.message(notes).unwrap().is_read(), "archived, not read");

    rt.update(|app, _| assert!(app.undo(0.0)));
    settle(&mut rt, &woken);
    let inbox = [ANSWER, NOTES].map(|subject| titled(&rt.state, MailboxRole::Inbox, subject));
    assert_eq!(inbox, [Some(answer), Some(notes)]);
}

/// What the person does to a conversation before its server has answered is done to what the
/// answer brings.
#[test]
fn what_is_done_to_a_conversation_while_it_is_asked_about_is_done_to_what_comes() {
    let server = server_with_notes_in(INBOX);
    let (mut rt, woken) = synced(&server);
    list(&mut rt, &woken, MailboxRole::Inbox);
    let answer = titled(&rt.state, MailboxRole::Inbox, ANSWER).unwrap();
    rt.update(|app, tx| {
        app.open_message(answer);
        app.look_up_threads(tx.clock());
        app.act(answer, RowAct::Archive);
        assert_ne!(app.selection.open(), Some(answer), "the next conversation opened");
    });
    settle(&mut rt, &woken);
    let notes = titled(&rt.state, MailboxRole::Archive, NOTES).expect("archived with the rest");
    assert!(rt.state.store.message(notes).unwrap().is_read(), "and read, as opening the conversation reads it");
}

/// Read, then left for the next with `j`, a conversation is read whole all the same.
#[test]
fn a_conversation_left_before_its_server_answers_is_read_whole() {
    let server = server_with_notes_in(INBOX);
    let (mut rt, woken) = synced(&server);
    list(&mut rt, &woken, MailboxRole::Inbox);
    let answer = titled(&rt.state, MailboxRole::Inbox, ANSWER).unwrap();
    rt.update(|app, tx| {
        app.open_message(answer);
        app.look_up_threads(tx.clock());
        ore_feature_message_list::step(app, 1);
        assert_ne!(app.selection.open(), Some(answer));
    });
    settle(&mut rt, &woken);
    let notes = titled(&rt.state, MailboxRole::Inbox, NOTES).expect("brought from the server");
    assert!(rt.state.store.message(notes).unwrap().is_read());
}

/// Undone before the answer comes, what was done to a conversation is done to nothing of it.
#[test]
fn what_is_undone_before_the_server_answers_isnt_done_to_what_comes() {
    let server = server_with_notes_in(INBOX);
    let (mut rt, woken) = synced(&server);
    list(&mut rt, &woken, MailboxRole::Inbox);
    let answer = titled(&rt.state, MailboxRole::Inbox, ANSWER).unwrap();
    rt.update(|app, tx| {
        app.act(answer, RowAct::Archive);
        app.look_up_threads(tx.clock());
        assert!(app.undo(0.0));
    });
    settle(&mut rt, &woken);
    let inbox = [ANSWER, NOTES].map(|subject| titled(&rt.state, MailboxRole::Inbox, subject).is_some());
    assert_eq!(inbox, [true, true], "brought, and left where it was");
}

/// A conversation filed with no connection waits for one: once sync reaches the server again, what
/// Ore lacks of it is filed too.
#[test]
fn a_conversation_filed_while_its_server_is_out_of_reach_is_filed_whole_once_it_is_back() {
    let server = server_with_notes_in(INBOX);
    let (mut rt, woken) = synced(&server);
    list(&mut rt, &woken, MailboxRole::Inbox);
    let answer = titled(&rt.state, MailboxRole::Inbox, ANSWER).unwrap();
    server.fail_with(Some(ServerError::Unavailable("No connection.".to_owned())));
    act(&mut rt, answer, RowAct::Archive);
    settle(&mut rt, &woken);
    assert_eq!(titled(&rt.state, MailboxRole::Archive, NOTES), None);

    server.fail_with(None);
    assert!(rt.update_if(|app, _| app.get_mail()));
    settle(&mut rt, &woken);
    assert_eq!(titled(&rt.state, MailboxRole::Archive, NOTES), None, "asked about a moment ago");
    let later = format::now() + retry::wait_after(1);
    rt.update(|app, _| app.syncs.threads.reached(SYNCED, later, later));
    rt.frame(6.0);
    settle(&mut rt, &woken);
    assert!(titled(&rt.state, MailboxRole::Archive, NOTES).is_some(), "archived with the rest");
}

/// What failed may be asked about again only once sync says the server is reached, which a full pass
/// under way doesn't: woken for it meanwhile, the window would find it due still, and wake at once.
#[test]
fn a_conversation_due_again_wakes_no_one_while_a_full_pass_is_under_way() {
    let server = server();
    let (mut rt, _woken) = synced(&server);
    let ask = acted_on(1, SYNCED, DEED);
    rt.update(|app, _| {
        let syncs = &mut app.syncs;
        put(&mut syncs.threads, ThreadId(u64::MAX), Lookup::Failed(ask, format::now()));
        assert_eq!(syncs.next_lookup(5.0), Some(5.0), "due, and the server reached");
        syncs.mail.tell_all(&mut app.store, &ore_core::sync::Event::Refresh, format::now());
        assert_eq!(syncs.next_lookup(5.0), None);
    });
}

/// Closed before its server could be asked for the rest of it, a conversation archived is archived whole
/// once Ore opens again: nothing says so but what Ore kept of it, and left out of the Inbox here alone
/// it would come back to it on every other device.
#[test]
fn a_conversation_filed_just_before_ore_closed_is_filed_whole_once_it_opens_again() {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("Mail.sqlite");
    let server = server_with_notes_in(INBOX);
    let opened = |server: &DemoServer| {
        let outside = Outside::memory(Arc::new(FakeWeb::default()), None);
        let servers = Box::new(Providers::default().serving(SYNCED, server));
        let (mut rt, woken) = window(App::on_file(path.clone(), outside).syncing_with(servers));
        settle(&mut rt, &woken);
        (rt, woken)
    };
    let (mut rt, woken) = opened(&server);
    let account = Account::new(SYNCED, Provider::Demo, "me@demo.example", "Me");
    rt.update(|app, _| app.store.add_account(account, Vec::new()).unwrap());
    settle(&mut rt, &woken);
    list(&mut rt, &woken, MailboxRole::Inbox);
    let answer = titled(&rt.state, MailboxRole::Inbox, ANSWER).unwrap();
    server.fail_with(Some(ServerError::Unavailable("No connection.".to_owned())));
    act(&mut rt, answer, RowAct::Archive);
    rt.update(|app, tx| app.close(tx));
    drop(rt);

    server.fail_with(None);
    let (rt, _) = opened(&server);
    assert!(titled(&rt.state, MailboxRole::Archive, NOTES).is_some(), "archived with the rest");
    assert_eq!(titled(&rt.state, MailboxRole::Inbox, NOTES), None);
    assert_eq!(rt.state.store.deeds().count(), 0, "and it is over");
}

/// Filing many rows empties the list, which has older mail read back: what that brings of a
/// conversation filed goes where the rest of it went, without waiting for its turn to be asked about,
/// and Undo takes it back too.
#[test]
fn what_sync_brings_of_a_conversation_filed_is_filed_before_its_server_is_asked_about_it() {
    let server = server_with_notes_in(INBOX);
    let (mut rt, woken) = synced(&server);
    let answer = titled(&rt.state, MailboxRole::Inbox, ANSWER).unwrap();
    list(&mut rt, &woken, MailboxRole::Inbox);
    rt.state.syncs.threads.queue(SYNCED).paced = Some(f64::MAX);
    act(&mut rt, answer, RowAct::Archive);
    settle(&mut rt, &woken);
    assert_eq!(titled(&rt.state, MailboxRole::Archive, NOTES), None, "not here yet");

    rt.update(|app, _| _ = app.load_older(None));
    settle(&mut rt, &woken);
    let notes = titled(&rt.state, MailboxRole::Archive, NOTES).expect("filed as it came");
    assert_eq!(titled(&rt.state, MailboxRole::Inbox, NOTES), None);

    rt.state.syncs.threads.queue(SYNCED).paced = None;
    rt.frame(6.0);
    settle(&mut rt, &woken);
    assert_eq!(titled(&rt.state, MailboxRole::Archive, NOTES), Some(notes), "and stays there");
    rt.update(|app, _| assert!(app.undo(0.0)));
    settle(&mut rt, &woken);
    let inbox = [ANSWER, NOTES].map(|subject| titled(&rt.state, MailboxRole::Inbox, subject));
    assert_eq!(inbox, [Some(answer), Some(notes)]);
}

/// An answer the server had when a conversation was filed, and Ore had yet to hear of, is still news
/// to the person: it comes to the Inbox, unread.
#[test]
fn an_answer_on_its_way_when_a_conversation_was_filed_comes_to_the_inbox() {
    const NEWS: &str = "Re: Re: Notes from Monday";
    let server = server_with_notes_in(INBOX);
    let (mut rt, woken) = synced(&server);
    list(&mut rt, &woken, MailboxRole::Inbox);
    let answer = titled(&rt.state, MailboxRole::Inbox, ANSWER).unwrap();
    server.put(Header {
        flags: Flags::empty(),
        in_reply_to: Some(message_id("answer")),
        references: vec![message_id("notes"), message_id("answer")],
        ..header("news", NEWS, 1_001, INBOX)
    });
    rt.update(|app, _| app.open_message(answer));
    act(&mut rt, answer, RowAct::Archive);
    assert!(rt.update_if(|app, _| app.get_mail()));
    settle(&mut rt, &woken);
    rt.frame(6.0);
    settle(&mut rt, &woken);
    assert!(titled(&rt.state, MailboxRole::Archive, ANSWER).is_some());
    let news = titled(&rt.state, MailboxRole::Inbox, NEWS).expect("in the Inbox");
    assert!(!rt.state.store.message(news).unwrap().is_read());
}

/// Archived, then moved back to the Inbox, a conversation is there whole: what Ore lacked of it was
/// never archived on its server, and isn't as it comes.
#[test]
fn what_comes_of_a_conversation_moved_back_to_the_inbox_stays_there() {
    let server = server_with_notes_in(INBOX);
    let (mut rt, woken) = synced(&server);
    let answer = titled(&rt.state, MailboxRole::Inbox, ANSWER).unwrap();
    list(&mut rt, &woken, MailboxRole::Inbox);
    rt.state.syncs.threads.queue(SYNCED).paced = Some(f64::MAX);
    act(&mut rt, answer, RowAct::Archive);
    rt.update(|app, _| app.perform_on_rows(ore_core::MailIntent::one(Action::MoveToInbox, answer)));
    rt.update(|app, _| _ = app.load_older(None));
    settle(&mut rt, &woken);
    let inbox = [ANSWER, NOTES].map(|subject| titled(&rt.state, MailboxRole::Inbox, subject).is_some());
    assert_eq!(inbox, [true, true]);
}

/// Marking a conversation unread, or flagging it, takes one message of it, which Ore has: its
/// server isn't asked for the rest. Nor is that of an account read back to its oldest message.
#[test]
fn a_server_is_asked_only_where_something_would_go_on_mail_ore_lacks() {
    let read_to_its_end = DemoServer::new(mailboxes());
    read_to_its_end.put(header("answer", ANSWER, 1_000, INBOX));
    for (server, acts) in [
        (server_with_notes_in(INBOX), vec![RowAct::MarkRead(false), RowAct::ToggleFlag]),
        (read_to_its_end, vec![RowAct::Archive]),
    ] {
        let (mut rt, woken) = synced(&server);
        list(&mut rt, &woken, MailboxRole::Inbox);
        let answer = titled(&rt.state, MailboxRole::Inbox, ANSWER).unwrap();
        for done in acts {
            act(&mut rt, answer, done);
        }
        assert!(rt.state.syncs.threads.lookups.is_empty());
    }
}

/// A server whose first read lists its newest [`FIRST_READ`] messages: an answer to notes, unread,
/// filed in its Archive before them, and enough other mail in its Inbox that the list doesn't ask for
/// older mail.
fn server() -> DemoServer {
    server_with_notes_in(ARCHIVE)
}

/// [`server`], the notes filed in `mailbox`.
fn server_with_notes_in(mailbox: &str) -> DemoServer {
    let server = DemoServer::new(mailboxes()).window(FIRST_READ);
    server.put_whole(
        Header { flags: Flags::empty(), ..header("notes", NOTES, 0, mailbox) },
        whole(NOTES, "notes", None, "We ship the reader first, then search."),
    );
    for n in 1..FIRST_READ {
        let minutes = i64::try_from(n).unwrap();
        server.put(header(&n.to_string(), &format!("About {n}"), minutes, INBOX));
    }
    let answer = Header {
        in_reply_to: Some(message_id("notes")),
        references: vec![message_id("notes")],
        ..header("answer", ANSWER, 1_000, INBOX)
    };
    server.put_whole(answer, whole(ANSWER, "answer", Some("notes"), "Thanks, looks right."));
    server
}

/// The demo with a third account, kept up to date with `server`, its first read in.
fn synced(server: &DemoServer) -> (Runtime<App>, Receiver<()>) {
    let mut app = demo().syncing_with(Box::new(Providers::default().serving(SYNCED, server)));
    let account = Account::new(SYNCED, Provider::Demo, "me@demo.example", "Me");
    app.store.add_account(account, Vec::new()).unwrap();
    let (mut rt, woken) = window(app);
    settle(&mut rt, &woken);
    (rt, woken)
}

fn mailboxes() -> Vec<RemoteMailbox> {
    vec![
        RemoteMailbox::new(RemoteMailboxId::new(INBOX), MailboxRole::Inbox, INBOX),
        RemoteMailbox::new(RemoteMailboxId::new(ARCHIVE), MailboxRole::Archive, ARCHIVE),
        RemoteMailbox::new(RemoteMailboxId::new("Trash"), MailboxRole::Trash, "Trash"),
    ]
}

/// A message the server calls `remote`, about `subject`, read in its mailbox `filed`, which came
/// `minutes` in.
fn header(remote: &str, subject: &str, minutes: i64, filed: &str) -> Header {
    Header {
        reference: RemoteRef::new(remote),
        mailboxes: vec![RemoteMailboxId::new(filed)],
        from: Address::new("Ploy", "ploy@example.com"),
        to: vec![Address::new("Me", "me@demo.example")],
        cc: Vec::new(),
        bcc: Vec::new(),
        reply_to: Vec::new(),
        subject: subject.to_owned(),
        preview: String::new(),
        received: Timestamp::from_second(1_796_428_800 + minutes * 60).unwrap(),
        flags: Flags::SEEN,
        message_id: Some(message_id(remote)),
        original_message_id: None,
        in_reply_to: None,
        references: Vec::new(),
        thread_hint: None,
        size: None,
        attachments: Attachments::default(),
        draft_id: None,
        version: None,
        revised: false,
        list_id: None,
        category: ore_core::Category::Primary,
    }
}

fn message_id(remote: &str) -> String {
    format!("<{remote}@example.com>")
}

/// The whole of message `remote` about `subject`, answering `answers`, that `says` it.
fn whole(subject: &str, remote: &str, answers: Option<&str>, says: &str) -> Vec<u8> {
    let answering = answers.map(message_id).map(|id| format!("In-Reply-To: {id}\r\nReferences: {id}\r\n"));
    format!(
        "From: Ploy <ploy@example.com>\r\nTo: Me <me@demo.example>\r\nSubject: {subject}\r\n\
         Message-ID: {}\r\n{}Content-Type: text/plain; charset=utf-8\r\n\r\n{says}\r\n",
        message_id(remote),
        answering.unwrap_or_default(),
    )
    .into_bytes()
}

/// The synced account's message titled `subject` in its mailbox of `role`, if Ore holds it.
fn titled(app: &App, role: MailboxRole, subject: &str) -> Option<MessageId> {
    let mailbox = app.store.mailbox_with_role(SYNCED, role)?.id;
    let messages = app.store.messages_in(Scope::Mailbox(mailbox));
    messages.into_iter().find(|id| app.store.message(*id).is_some_and(|message| message.subject == subject))
}

/// Lists the synced account's mailbox of `role`.
fn list(rt: &mut Runtime<App>, woken: &Receiver<()>, role: MailboxRole) {
    let mailbox = rt.state.store.mailbox_with_role(SYNCED, role).map(|mailbox| mailbox.id).unwrap();
    rt.update(|app, _| app.open_scope(Scope::Mailbox(mailbox)));
    settle(rt, woken);
}

/// Opens `message` in the synced account's mailbox of `role`, and lets what that asks for come.
fn open_in(rt: &mut Runtime<App>, woken: &Receiver<()>, role: MailboxRole, message: MessageId) {
    list(rt, woken, role);
    rt.update(|app, _| app.open_message(message));
    settle(rt, woken);
}

/// Does `act` to the row of `message`, from a button of its own.
fn act(rt: &mut Runtime<App>, message: MessageId, act: RowAct) {
    rt.update(|app, _| app.act(message, act));
}

/// The conversations asked about or to be, in order.
fn asked(threads: &Threads) -> Vec<u64> {
    let mut threads: Vec<u64> = threads.lookups.keys().map(|thread| thread.0).collect();
    threads.sort_unstable();
    threads
}
