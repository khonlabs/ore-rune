//! Searching an account's server from the list, a demo server standing in for it.

use std::sync::mpsc::Receiver;

use ore_core::{
    Account, AccountId, Address, Attachments, Flags, Header, MailboxRole, Provider, RemoteMailbox, RemoteMailboxId,
    RemoteRef, Scope, ServerError, Timestamp,
};
use ore_feature_message_list as message_list;
use ore_sync::demo::DemoServer;
use rune::Runtime;

use crate::app::App;
use crate::app::sync::Providers;
use crate::testing::{click, demo, rows, settle, shows, type_text, window};

/// The account kept up to date, beside the demo's own.
const SYNCED: AccountId = AccountId(3);

/// How many messages its server holds in its Inbox, of which its first read lists the newest
/// [`WINDOW`].
const HELD: usize = 100;
const WINDOW: usize = 10;

/// The old messages about the ledger, which only the server holds at first.
const LEDGERS: [usize; 3] = [5, 15, 25];

/// The message the server calls `m{n}`, which came `n` minutes in: about the ledger, or a note.
fn header(n: usize) -> Header {
    let minutes = i64::try_from(n).unwrap();
    let subject = if LEDGERS.contains(&n) { format!("Ledger {n}") } else { format!("Note {n}") };
    Header {
        reference: RemoteRef::new(format!("m{n}")),
        mailboxes: vec![RemoteMailboxId::new("INBOX")],
        from: Address::new("Ploy", "ploy@example.com"),
        to: vec![Address::new("Me", "me@demo.example")],
        cc: Vec::new(),
        bcc: Vec::new(),
        reply_to: Vec::new(),
        subject,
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

fn server() -> DemoServer {
    let folder = |name: &str, role| RemoteMailbox::new(RemoteMailboxId::new(name), role, name);
    let server = DemoServer::new(vec![folder("INBOX", MailboxRole::Inbox), folder("Trash", MailboxRole::Trash)])
        .window(WINDOW)
        .batches_of(WINDOW);
    for n in 0..HELD {
        server.put(header(n));
    }
    server
}

/// The demo with a third account kept up to date with `server`, once its first pass is done.
fn synced(server: &DemoServer) -> (Runtime<App>, Receiver<()>) {
    let mut app = demo().syncing_with(Box::new(Providers::default().serving(SYNCED, server)));
    let mut account = Account::new(SYNCED, Provider::Demo, "me@demo.example", "Me");
    account.nickname = "Ledgers".to_owned();
    app.store.add_account(account, Vec::new()).unwrap();
    let (mut rt, woken) = window(app);
    settle(&mut rt, &woken);
    (rt, woken)
}

/// The subjects of the rows the list shows.
fn subjects(app: &App) -> Vec<String> {
    rows(app).iter().map(|&id| app.store.message(id).unwrap().subject.clone()).collect()
}

fn ledgers() -> Vec<String> {
    LEDGERS.iter().rev().map(|n| format!("Ledger {n}")).collect()
}

#[test]
fn a_search_finds_mail_only_the_server_holds_and_keeps_it() {
    let server = server();
    let (mut rt, woken) = synced(&server);
    let held = |app: &App| {
        app.store
            .messages_in(Scope::AllMail)
            .iter()
            .any(|&id| ledgers().contains(&app.store.message(id).unwrap().subject))
    };
    assert!(!held(&rt.state), "its first read listed only the newest");
    rt.update(|app, _| message_list::search_for(app, "ledger"));
    settle(&mut rt, &woken);

    assert!(held(&rt.state));
    assert_eq!(subjects(&rt.state), ledgers(), "newest first, as the store shows its own");
    let search = rt.state.server_search().expect("the servers were asked");
    assert_eq!(search.hits().len(), LEDGERS.len());
    assert!(!search.has_more() && search.reading().next().is_none());
    assert!(!shows(&rt, "Searching"), "every hit given");

    rt.update(|app, _| message_list::end_search(app));
    settle(&mut rt, &woken);
    assert!(rt.state.server_search().is_none(), "no search, no search of the servers");
    server.fail_with(Some(ServerError::Unavailable("The server can’t be reached.".to_owned())));
    rt.update(|app, _| message_list::search_for(app, "ledger"));
    settle(&mut rt, &woken);
    assert_eq!(subjects(&rt.state), ledgers(), "kept here, found again while the server can’t be reached");
}

#[test]
fn typing_asks_the_server_once_it_pauses() {
    let server = server();
    let (mut rt, woken) = synced(&server);
    rt.update(|app, _| message_list::focus_search(app));
    type_text(&mut rt, "ledger");
    settle(&mut rt, &woken);
    assert!(rt.state.server_search().is_none(), "not while typing");
    assert!(shows(&rt, "Searching…"), "nothing here yet, but the server will be asked");

    let due = message_list::next_due(&rt.state).expect("asked once typing pauses");
    rt.frame(due);
    settle(&mut rt, &woken);
    assert_eq!(subjects(&rt.state), ledgers());
}

#[test]
fn a_server_that_cant_be_searched_says_why_until_the_person_asks_again() {
    let server = server();
    let (mut rt, woken) = synced(&server);
    server.fail_with(Some(ServerError::Unavailable("The server can’t be reached.".to_owned())));
    rt.update(|app, _| message_list::search_for(app, "ledger"));
    settle(&mut rt, &woken);
    assert!(shows(&rt, "No Results"));
    assert!(shows(&rt, "Couldn’t reach Ledgers. Showing mail on this computer."));

    server.fail_with(None);
    click(&mut rt, &woken, "message-search-again");
    assert_eq!(subjects(&rt.state), ledgers(), "asked again, it came");
}

#[test]
fn a_search_looks_only_where_the_server_has_mailboxes_for_it() {
    let server = server();
    let (mut rt, woken) = synced(&server);
    let calls = server.calls();
    rt.update(|app, _| message_list::search_for(app, "ledger in:sent"));
    settle(&mut rt, &woken);
    let search = rt.state.server_search().expect("the servers were asked");
    assert!(search.reaches_none(), "its server has no Sent mailbox");
    assert!(shows(&rt, "No account’s server can search for this."));
    assert_eq!(server.calls(), calls, "and it was asked nothing");
}
