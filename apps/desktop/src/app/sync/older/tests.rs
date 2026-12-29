//! Older mail read back from a server, a batch at a time, as the end of the list comes near.

use std::sync::mpsc::Receiver;

use ore_core::{
    Account, AccountId, Address, Attachments, Flags, Header, MailboxRole, NewMessage, Provider, RemoteMailbox,
    RemoteMailboxId, RemoteRef, Scope, ServerError, SyncScope, Timestamp, fixture,
};
use ore_feature_message_list::OlderMail;
use ore_sync::Older;
use ore_sync::demo::DemoServer;
use rune::Runtime;

use crate::app::App;
use crate::app::sync::Providers;
use crate::testing::{click, demo, rows, settle, shows, window};

/// The account kept up to date, beside the demo's own.
const SYNCED: AccountId = AccountId(3);

/// How many messages its server holds in its Inbox.
const HELD: usize = 400;

/// How many messages a read gives at a time, the first included.
const BATCH: usize = 10;

const UNREACHABLE: &str = "The server can’t be reached.";

/// The message the server calls `m{n}`, unread in its Inbox, which came `n` minutes in.
fn header(n: usize) -> Header {
    let minutes = i64::try_from(n).unwrap();
    Header {
        reference: RemoteRef::new(format!("m{n}")),
        mailboxes: vec![RemoteMailboxId::new("INBOX")],
        from: Address::new("Ploy", "ploy@example.com"),
        to: vec![Address::new("Me", "me@demo.example")],
        cc: Vec::new(),
        bcc: Vec::new(),
        reply_to: Vec::new(),
        subject: format!("Note {n}"),
        preview: String::new(),
        received: Timestamp::from_second(1_796_428_800 + minutes * 60).unwrap(),
        flags: Flags::empty(),
        message_id: Some(format!("<m{n}@example.com>")),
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

/// A server holding [`HELD`] messages in its Inbox, whose first read lists only the newest
/// [`BATCH`] of them.
fn server() -> DemoServer {
    let folder = |name: &str, role| RemoteMailbox::new(RemoteMailboxId::new(name), role, name);
    let server = DemoServer::new(vec![folder("INBOX", MailboxRole::Inbox), folder("Archive", MailboxRole::Archive)])
        .window(BATCH)
        .batches_of(BATCH);
    for n in 0..HELD {
        server.put(header(n));
    }
    server
}

/// The demo with a third account kept up to date with `server`, its Inbox open once its first
/// pass is done.
fn inbox_open(server: &DemoServer) -> (Runtime<App>, Receiver<()>) {
    let mut app = demo().syncing_with(Box::new(Providers::default().serving(SYNCED, server)));
    app.store.add_account(Account::new(SYNCED, Provider::Demo, "me@demo.example", "Me"), Vec::new()).unwrap();
    let (mut rt, woken) = window(app);
    settle(&mut rt, &woken);
    open(&mut rt, &woken, MailboxRole::Inbox);
    (rt, woken)
}

/// Opens the synced account's mailbox with `role`.
fn open(rt: &mut Runtime<App>, woken: &Receiver<()>, role: MailboxRole) {
    let mailbox = rt.state.store.mailbox_with_role(SYNCED, role).map(|mailbox| mailbox.id).unwrap();
    rt.update(|app, _| app.open_scope(Scope::Mailbox(mailbox)));
    settle(rt, woken);
}

/// Scrolls the list to the row keyed `key`, and lets what that asks for come in.
fn scroll_to(rt: &mut Runtime<App>, woken: &Receiver<()>, key: &str) {
    rt.update(|_, tx| tx.scroll_into_view(key));
    settle(rt, woken);
}

/// Scrolls the list down to the end of the mail here.
fn scroll_to_end(rt: &mut Runtime<App>, woken: &Receiver<()>) {
    let last = rows(&rt.state).last().unwrap().0;
    scroll_to(rt, woken, &format!("message-{last}"));
}

/// How the synced account's ask for older mail stands: its server reads the account whole.
fn ask(app: &App) -> Option<&Older> {
    app.syncs.mail.get(SYNCED)?.older(&SyncScope::Account)
}

#[test]
fn older_mail_comes_well_ahead_of_the_person_down_to_the_first() {
    let server = server();
    let (mut rt, woken) = inbox_open(&server);
    let shown = rows(&rt.state).len();
    assert!(shown > 100, "far more than the window shows came, a batch after another: {shown}");
    assert!(shown < HELD / 2, "and no more than the person may come to soon: {shown}");
    assert_eq!(shown % BATCH, 0, "a batch at a time");
    assert_eq!(rt.state.older_mail(), OlderMail::Coming, "the rest waits");
    assert_eq!(ask(&rt.state), None, "every ask settled");

    // Down a window at a time, the person never comes to where the mail here ends.
    while rt.state.older_mail() != OlderMail::None {
        rt.wheel(500.0, 400.0, -600.0);
        rt.frame(1.0 / 60.0);
        assert!(!shows_places(&rt), "with {} rows here", rows(&rt.state).len());
        settle(&mut rt, &woken);
    }
    assert_eq!(rows(&rt.state).len(), HELD, "down to the first");
    let oldest = rt.state.store.message(*rows(&rt.state).last().unwrap()).unwrap();
    assert_eq!(oldest.subject, "Note 0");
    let last = format!("message-{}", rows(&rt.state).last().unwrap().0);
    scroll_to(&mut rt, &woken, &last);
    assert!(!shows_places(&rt), "and there the list ends");
}

/// Whether the places of rows yet to come are on screen.
fn shows_places(rt: &Runtime<App>) -> bool {
    rt.elements().iter().any(|element| element.key.as_deref() == Some("message-older"))
}

/// Two accounts in All Inboxes, the one's first read reaching back months and the other's an hour: what
/// the second lacks lies among the first's rows, far from the list's end.
#[test]
fn an_account_read_back_less_far_than_the_rest_is_read_on_before_the_person_comes_to_the_gap() {
    let server = server();
    let (mut rt, woken) = inbox_open(&server);
    rt.update(|app, _| {
        let inbox = app.store.mailbox_with_role(fixture::WORK, MailboxRole::Inbox).unwrap().id;
        for n in 0..1_000_i64 {
            let new = NewMessage {
                account: fixture::WORK,
                mailboxes: vec![inbox],
                subject: format!("Sparse {n}"),
                // Between the busy account's messages, and on for long after its first.
                received: Timestamp::from_second(1_796_428_800 + (HELD as i64 - n) * 60 + 30).unwrap(),
                ..NewMessage::default()
            };
            app.store.ingest(new).unwrap();
        }
        app.open_scope(Scope::AllInboxes);
    });
    settle(&mut rt, &woken);
    let subjects = |app: &App| -> Vec<String> {
        rows(app).iter().map(|row| app.store.message(*row).unwrap().subject.clone()).collect()
    };
    let near = subjects(&rt.state).into_iter().take(150).filter(|subject| subject.starts_with("Note")).count();
    assert!(near > 60, "the rows the person comes to next lack none of the busy account's: {near}");
    assert_eq!(rt.state.older_mail(), OlderMail::Coming);

    let far = rows(&rt.state)[600];
    scroll_to(&mut rt, &woken, &format!("message-{}", far.0));
    assert_eq!(rt.state.older_mail(), OlderMail::None, "all of it, six hundred rows down");
}

#[test]
fn older_mail_that_cant_be_read_says_why_until_the_person_asks_again() {
    let server = server();
    let (mut rt, woken) = inbox_open(&server);
    let shown = rows(&rt.state).len();

    server.fail_with(Some(ServerError::Unavailable(UNREACHABLE.to_owned())));
    scroll_to_end(&mut rt, &woken);
    assert_eq!(rt.state.older_mail(), OlderMail::Failed(ServerError::Unavailable(UNREACHABLE.to_owned())));
    scroll_to(&mut rt, &woken, "message-older-failed");
    assert!(shows(&rt, &format!("Couldn’t load older messages. {UNREACHABLE}")));
    let calls = server.calls();
    for _ in 0..3 {
        rt.frame(1.0 / 60.0);
    }
    assert_eq!(server.calls(), calls, "not asked again of its own accord");

    server.fail_with(None);
    click(&mut rt, &woken, "message-older-again");
    assert!(rows(&rt.state).len() > shown, "asked again, it came");
    assert!(!shows(&rt, "Couldn’t load older messages."));
}

#[test]
fn turning_to_other_mail_forgets_that_older_mail_couldnt_be_read() {
    let server = server();
    let (mut rt, woken) = inbox_open(&server);
    server.fail_with(Some(ServerError::Unavailable(UNREACHABLE.to_owned())));
    scroll_to_end(&mut rt, &woken);
    assert!(matches!(ask(&rt.state), Some(Older::Failed(_))));

    rt.update(|app, _| app.open_scope(Scope::Flagged));
    settle(&mut rt, &woken);
    assert_eq!(ask(&rt.state), None, "Flagged has no older mail to ask for again");
    open(&mut rt, &woken, MailboxRole::Inbox);
    assert_eq!(rt.state.older_mail(), OlderMail::Coming, "back at the top, it waits for the end to show");
}
