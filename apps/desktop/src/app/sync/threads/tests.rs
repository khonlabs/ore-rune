//! The rest of the conversations the reader opens, asked of their servers: a demo server stands in
//! for one, its first read leaving out a conversation's first message.

use std::collections::BTreeSet;
use std::sync::mpsc::Receiver;

use ore_core::{
    Account, AccountId, Action, Address, Attachments, Flags, Header, MailStore, MailboxRole, MessageId, NewMessage,
    Provider, RemoteMailbox, RemoteMailboxId, RemoteRef, Scope, Seen, ServerError, ThreadId, Timestamp, Undo,
};
use ore_feature_message_list::{MessageListHost, RowAct};
use ore_sync::demo::DemoServer;
use rune::Runtime;

use super::super::Providers;
use super::{Ask, Done, Event, Lookup, TRIES, Threads, Turn, opened, step};
use crate::App;
use crate::app::history::{Change, ChangeId, History};
use crate::testing::{demo, settle, shows, window};

const ONE: AccountId = AccountId(1);
const TWO: AccountId = AccountId(2);

/// The account kept up to date with a server, beside the demo's own.
const SYNCED: AccountId = AccountId(3);

/// How many of its newest messages the server's first read lists.
const FIRST_READ: usize = 48;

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

/// The conversation of `message`, of `account`, archived as `change`.
fn acted_on(message: u64, account: AccountId, change: ChangeId) -> Ask {
    Ask { account, message: MessageId(message), done: vec![did(1, Action::Archive, change)], failures: 0 }
}

/// `action`, done as `change`, the `turn`th of what the person did.
fn did(turn: u64, action: Action, change: ChangeId) -> Done {
    let seen = Seen { at: Timestamp::UNIX_EPOCH, newest: None, held: BTreeSet::new() };
    Done { turn, action, seen, change: Some(change) }
}

/// The conversation of `message`, opened with nothing done to it.
fn shown(message: u64, account: AccountId) -> Ask {
    Ask { account, message: MessageId(message), done: Vec::new(), failures: 0 }
}

/// Two changes of the person's.
fn changes() -> [ChangeId; 2] {
    let mut history = History::default();
    [(); 2].map(|()| history.record(Change::Mail(Undo::default())))
}

fn second(second: i64) -> Timestamp {
    Timestamp::from_second(second).unwrap()
}

/// `lookups` under way, conversation 1 the first of them.
fn looking_up<const N: usize>(lookups: [Lookup; N]) -> Threads {
    Threads { lookups: (1..).map(ThreadId).zip(lookups).collect(), ..Threads::default() }
}

#[test]
fn one_conversation_of_an_account_is_asked_about_at_a_time_the_one_opened_last_first_then_those_acted_on_in_turn() {
    let [change, _] = changes();
    let mut threads = looking_up([
        Lookup::Waiting(acted_on(1, ONE, change), Turn::ActedOn(1)),
        Lookup::Waiting(acted_on(2, ONE, change), Turn::ActedOn(2)),
        Lookup::Waiting(shown(3, ONE), opened(3)),
        Lookup::Waiting(shown(4, ONE), opened(4)),
        Lookup::Waiting(acted_on(5, TWO, change), Turn::ActedOn(5)),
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
    let [change, _] = changes();
    let mut threads = looking_up([
        Lookup::Waiting(acted_on(1, ONE, change), Turn::ActedOn(1)),
        Lookup::Waiting(acted_on(2, TWO, change), Turn::ActedOn(2)),
    ]);
    threads.paced.insert(ONE, 5.0);
    assert_eq!(threads.next(ONE, 4.0), None);
    assert_eq!(threads.due(ONE), Some(5.0), "asked for then");
    assert_eq!(threads.next(ONE, 5.0), Some((ThreadId(1), MessageId(1))));
    assert!(threads.next(TWO, 4.0).is_some() && threads.due(TWO).is_none(), "each account on its own");

    threads.step(ThreadId(3), Event::Wanted(shown(3, ONE), opened(3)));
    assert_eq!(threads.next(ONE, 4.0), Some((ThreadId(3), MessageId(3))), "the person waits to read it");
    assert_eq!(threads.due(ONE), None);
    threads.step(ThreadId(3), Event::Asked);
    assert_eq!((threads.next(ONE, 9.0), threads.due(ONE)), (None, None), "until its server answers");
}

#[test]
fn what_is_done_to_a_conversation_is_kept_in_turn_until_its_server_answers() {
    let [first, second] = changes();
    let mut lookup = Lookup::default();
    step(&mut lookup, Event::Wanted(acted_on(1, ONE, first), Turn::ActedOn(1)));
    step(&mut lookup, Event::Asked);
    step(&mut lookup, Event::Wanted(acted_on(1, ONE, second), Turn::ActedOn(2)));
    let done = &lookup.ask().unwrap().done;
    assert_eq!(done.iter().map(|done| done.change).collect::<Vec<_>>(), [Some(first), Some(second)]);
    step(&mut lookup, Event::Answered);
    assert_eq!(lookup, Lookup::Answered);
    step(&mut lookup, Event::Wanted(acted_on(1, ONE, second), Turn::ActedOn(3)));
    assert_eq!(lookup, Lookup::Answered, "it isn't asked about again");
}

#[test]
fn what_is_taken_back_is_forgotten_and_a_conversation_nothing_is_left_to_do_to_isnt_asked_about() {
    let [change, other] = changes();
    let archived = || acted_on(1, ONE, change);
    let left = |mut lookup: Lookup| {
        step(&mut lookup, Event::Undone(other));
        assert_ne!(lookup, Lookup::Unasked, "another change");
        step(&mut lookup, Event::Undone(change));
        lookup
    };
    assert_eq!(left(Lookup::Waiting(archived(), Turn::ActedOn(1))), Lookup::Unasked);
    assert_eq!(left(Lookup::Failed(archived(), second(1))), Lookup::Unasked);
    assert_eq!(left(Lookup::Asking(archived())), Lookup::Asking(shown(1, ONE)), "being asked, it is answered");
    let open = Lookup::Waiting(shown(1, ONE), opened(1));
    assert_eq!(left(Lookup::Waiting(archived(), opened(1))), open, "the reader still shows it whole");
}

#[test]
fn one_whose_server_couldnt_say_is_asked_again_once_sync_has_reached_it_since_and_not_for_ever() {
    let [change, _] = changes();
    let mut threads = looking_up([
        Lookup::Waiting(acted_on(1, ONE, change), Turn::ActedOn(1)),
        Lookup::Waiting(acted_on(2, ONE, change), Turn::ActedOn(2)),
    ]);
    for failures in 1..TRIES {
        let at = second(i64::from(failures) * 10);
        threads.step(ThreadId(1), Event::Asked);
        threads.step(ThreadId(1), Event::Failed(at));
        assert_eq!(threads.next(ONE, 0.0), None, "nor is another, its server out of reach");
        threads.reached(ONE, at);
        assert_eq!(threads.next(ONE, 0.0), None, "not reached since");
        threads.reached(ONE, second(at.as_second() + 1));
        assert!(matches!(threads.lookups[&ThreadId(1)], Lookup::Waiting(..)), "asked again in its turn");
    }
    threads.step(ThreadId(1), Event::Asked);
    threads.step(ThreadId(1), Event::Failed(second(100)));
    assert!(!threads.lookups.contains_key(&ThreadId(1)), "let go");
    assert_eq!(threads.next(ONE, 0.0).map(|(thread, _)| thread), Some(ThreadId(2)), "for the next");
}

#[test]
fn one_opened_is_asked_about_at_once_whatever_failed_before() {
    let [change, _] = changes();
    let mut threads = looking_up([
        Lookup::Failed(acted_on(1, ONE, change), second(1)),
        Lookup::Waiting(acted_on(2, ONE, change), Turn::ActedOn(2)),
    ]);
    assert_eq!(threads.next(ONE, 0.0), None);
    threads.step(ThreadId(1), Event::Wanted(shown(1, ONE), opened(3)));
    assert_eq!(threads.next(ONE, 0.0).map(|(thread, _)| thread), Some(ThreadId(1)));
}

#[test]
fn what_a_stopped_accounts_server_was_asked_is_asked_again_and_a_removed_accounts_is_forgotten() {
    let [change, _] = changes();
    let mut threads = looking_up([
        Lookup::Asking(shown(1, ONE)),
        Lookup::Asking(acted_on(2, TWO, change)),
        Lookup::Answered,
        Lookup::Waiting(acted_on(4, ONE, change), Turn::ActedOn(4)),
    ]);
    threads.stopped(ONE);
    assert_eq!(asked(&threads), [2, 3, 4], "the one shown is, when next opened");
    threads.stopped(TWO);
    assert!(matches!(threads.lookups[&ThreadId(2)], Lookup::Failed(..)), "what was done to it isn't lost");

    threads.follow(|account| *account != TWO);
    assert_eq!(asked(&threads), [3, 4], "answered stays answered");
}

#[test]
fn moved_back_to_the_inbox_a_conversation_is_as_if_it_had_never_been_filed() {
    let [change, _] = changes();
    let until = second(100);
    let standing = |done: Vec<Action>| -> Vec<Action> {
        let done = (1..).zip(done).map(|(turn, action)| did(turn, action, change)).collect();
        Done::standing(done, second(50)).map(|done| done.action).collect()
    };
    let read = Action::MarkRead(true);
    assert_eq!(standing(vec![read.clone(), Action::Trash]), [read.clone(), Action::Trash]);
    assert_eq!(standing(vec![read.clone(), Action::Snooze { until }, Action::MoveToInbox]), [read]);
    assert_eq!(standing(vec![Action::Trash, Action::MoveToInbox, Action::Archive]), [Action::Archive]);
    assert!(standing(vec![Action::Snooze { until: second(50) }]).is_empty(), "it is over");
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
            message_id: Some(message_id(id)),
            in_reply_to: None,
            references: answers.iter().copied().map(message_id).collect(),
            thread_hint: None,
            ..like.clone().into()
        };
        store.ingest(new).unwrap()
    };
    let (one, two) = (come(&mut store, "one", &[]), come(&mut store, "two", &[]));
    let thread = |store: &MailStore, id| store.message(id).unwrap().thread;
    assert_ne!(thread(&store, one), thread(&store, two));

    let [trashed, moved] = changes();
    let mut threads = Threads { turns: 2, ..Threads::default() };
    threads.follow_mail(&store);
    for (message, turn) in [(one, 1), (two, 2)] {
        let ask = Ask { account: ONE, message, done: vec![did(turn, Action::Trash, trashed)], failures: 0 };
        threads.lookups.insert(thread(&store, message), Lookup::Waiting(ask, Turn::ActedOn(turn)));
    }
    let both = come(&mut store, "both", &["one", "two"]);
    assert_eq!(thread(&store, one), thread(&store, two), "one conversation now");
    threads.want(&store, &[both], Turn::ActedOn, Some((&Action::MoveToInbox, second(9), Some(moved))));
    let brought = threads.brought.pop().expect("what joined them came after they were thrown away");
    assert_eq!(brought.done.iter().map(|done| &done.action).collect::<Vec<_>>(), [&Action::Trash, &Action::Trash]);

    let lacked = come(&mut store, "lacked", &["one"]);
    threads.follow_mail(&store);
    let brought = threads.brought.pop().unwrap();
    assert_eq!(brought.messages, [lacked]);
    let done: Vec<_> = brought.done.iter().map(|done| &done.action).collect();
    assert_eq!(done, [&Action::Trash, &Action::Trash, &Action::MoveToInbox], "each once, in the order done");

    let (asked, _) = threads.next(ONE, 0.0).unwrap();
    threads.step(asked, Event::Asked);
    threads.answered(&store, asked, one, true);
    assert!(threads.next(ONE, 0.0).is_some_and(|(other, _)| other != asked), "the other is asked about too");
}

/// Its message gone, a conversation is found by another of it, or by the name one went by where
/// moving it made it another to its server.
#[test]
fn a_conversation_whose_message_went_is_found_by_what_is_left_of_it() {
    let mut store = ore_core::fixture::demo();
    let inbox = store.mailbox_with_role(ONE, MailboxRole::Inbox).unwrap().id;
    let message = store.messages_in(Scope::Mailbox(inbox))[0];
    let whole = store.message(message).unwrap().clone();
    let mut threads = Threads::default();
    let [change, _] = changes();
    let done = Done { seen: store.seen_of(whole.thread, second(1)), ..did(1, Action::Archive, change) };
    let ask = Ask { account: ONE, message, done: vec![done], failures: 0 };
    threads.lookups.insert(whole.thread, Lookup::Waiting(ask, Turn::ActedOn(1)));
    assert_eq!(threads.found_by(&store, whole.thread), Some(message));

    let gone = store.thread_members(whole.thread).to_vec();
    for action in [Action::Trash, Action::DeleteForever] {
        store.apply(&ore_core::MailIntent::new(action, gone.iter().copied()), second(2)).unwrap();
    }
    assert_eq!(threads.found_by(&store, whole.thread), None);
    let anew = store.ingest(whole.clone().into()).unwrap();
    assert_eq!(threads.found_by(&store, whole.thread), Some(anew));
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
        app.look_up_threads(tx.clock(), tx);
        app.act(answer, RowAct::Archive, tx);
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
        app.look_up_threads(tx.clock(), tx);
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
        app.act(answer, RowAct::Archive, tx);
        app.look_up_threads(tx.clock(), tx);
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
    rt.frame(6.0);
    settle(&mut rt, &woken);
    assert!(titled(&rt.state, MailboxRole::Archive, NOTES).is_some(), "archived with the rest");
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
    rt.state.syncs.threads.paced.insert(SYNCED, f64::MAX);
    act(&mut rt, answer, RowAct::Archive);
    settle(&mut rt, &woken);
    assert_eq!(titled(&rt.state, MailboxRole::Archive, NOTES), None, "not here yet");

    rt.update(|app, _| app.load_older(false));
    settle(&mut rt, &woken);
    let notes = titled(&rt.state, MailboxRole::Archive, NOTES).expect("filed as it came");
    assert_eq!(titled(&rt.state, MailboxRole::Inbox, NOTES), None);

    rt.state.syncs.threads.paced.clear();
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
    rt.state.syncs.threads.paced.insert(SYNCED, f64::MAX);
    act(&mut rt, answer, RowAct::Archive);
    rt.update(|app, _| app.perform_on_rows(ore_core::MailIntent::one(Action::MoveToInbox, answer)));
    rt.update(|app, _| app.load_older(false));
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
/// filed in its Archive before them, and enough other mail in its Inbox that the list doesn't come near
/// its end and ask for older mail.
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
        in_reply_to: None,
        references: Vec::new(),
        thread_hint: None,
        size: None,
        attachments: Attachments::default(),
        draft_id: None,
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
    let messages = app.store.messages_in(Scope::Mailbox(mailbox)).into_owned();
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
    rt.update(|app, tx| app.act(message, act, tx));
}

/// The conversations asked about or to be, in order.
fn asked(threads: &Threads) -> Vec<u64> {
    let mut threads: Vec<u64> = threads.lookups.keys().map(|thread| thread.0).collect();
    threads.sort_unstable();
    threads
}
