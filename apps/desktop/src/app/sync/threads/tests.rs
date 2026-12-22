//! The rest of the conversations the reader opens, asked of their servers: a demo server stands in
//! for one, its first read leaving out a conversation's first message.

use std::collections::{BTreeSet, HashMap};
use std::sync::mpsc::Receiver;

use ore_core::{
    Account, AccountId, Address, Attachments, Flags, Header, MailStore, MailboxRole, MessageId, Provider,
    RemoteMailbox, RemoteMailboxId, RemoteRef, Scope, ServerError, ThreadId, Timestamp,
};
use ore_sync::demo::DemoServer;
use rune::Runtime;

use super::super::Providers;
use super::{Lookup, Threads};
use crate::App;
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

#[test]
fn what_a_stopped_or_removed_account_was_asking_about_is_asked_again() {
    let mut threads = Threads {
        asked: HashMap::from([
            (ThreadId(1), Lookup::Asking(ONE)),
            (ThreadId(2), Lookup::Asking(TWO)),
            (ThreadId(3), Lookup::Answered),
        ]),
        ..Threads::default()
    };
    threads.stopped(ONE);
    assert_eq!(asked(&threads), BTreeSet::from([ThreadId(2), ThreadId(3)]));

    threads.follow(|account| *account != TWO);
    assert_eq!(asked(&threads), BTreeSet::from([ThreadId(3)]), "answered stays answered");
}

#[test]
fn a_conversation_whose_server_failed_to_answer_is_asked_about_again() {
    let mut threads = Threads { asked: HashMap::from([(ThreadId(1), Lookup::Asking(ONE))]), ..Threads::default() };
    threads.take(&MailStore::new(), ThreadId(1), MessageId(1), None);
    assert!(threads.asked.is_empty());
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
    assert!(rt.state.syncs.threads.asked.is_empty());
    assert_eq!(server.calls(), before, "not one more sign-in for the server to turn down");
}

/// A server whose first read lists its newest [`FIRST_READ`] messages: an answer to notes, unread,
/// filed in its Archive before them, and enough other mail in its Inbox that the list doesn't come near
/// its end and ask for older mail.
fn server() -> DemoServer {
    let server = DemoServer::new(mailboxes()).window(FIRST_READ);
    server.put_whole(
        Header { flags: Flags::empty(), ..header("notes", NOTES, 0, ARCHIVE) },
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

/// Opens `message` in the synced account's mailbox of `role`, and lets what that asks for come.
fn open_in(rt: &mut Runtime<App>, woken: &Receiver<()>, role: MailboxRole, message: MessageId) {
    let mailbox = rt.state.store.mailbox_with_role(SYNCED, role).map(|mailbox| mailbox.id).unwrap();
    rt.update(|app, _| {
        app.open_scope(Scope::Mailbox(mailbox));
        app.open_message(message);
    });
    settle(rt, woken);
}

fn asked(threads: &Threads) -> BTreeSet<ThreadId> {
    threads.asked.keys().copied().collect()
}
