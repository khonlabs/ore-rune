//! Accounts kept up to date with their servers in a window, a demo server standing in for each.

use std::collections::BTreeSet;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc::Receiver;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use jiff::SignedDuration;
use ore_core::request::HOLD;
use ore_core::sync::mail::State;
use ore_core::{
    Account, AccountId, Action, Address, Attachments, Body, ChangeSet, Directory, Draft, DraftId, DraftSave, Flags,
    Header, MailIntent, MailboxId, MailboxRole, MessageId, Prefill, Provider, RemoteMailbox, RemoteMailboxId,
    RemoteRef, SavedCopy, Scope, Secret, ServerError, SyncCursor, SyncScope, SyncState, Timestamp, fixture,
};
use ore_feature_composer as composer;
use ore_feature_settings::Removal;
use ore_feature_sidebar::status_key;
use ore_keychain::{Keychain, MemoryKeychain};
use ore_mime::builder::Built;
use ore_net::{FetchError, Http, Request, Response};
use ore_oauth::Client;
use ore_sync::demo::DemoServer;
use ore_sync::{Answered, CalendarSession, Kept, Session, Transport, Watch};
use ore_ui::format;
use rune::dirs::AppDirs;
use rune::{Key, Runtime};

use super::watching::Watcher;
use super::{Providers, Revoker, Servers, demo, reached_since};
use crate::app::files::{Files, Folders};
use crate::app::outside::Clients;
use crate::app::{App, stamp};
use crate::testing::{click, command, demo, press, rows, settle, shift_command, shows, told, type_text, window};

/// The account the tests keep up to date, beside the demo's own.
pub(super) const SYNCED: AccountId = AccountId(3);

/// A server for the account kept up to date, whose every job panics as a bug in a session would.
struct Broken;

impl Servers for Broken {
    fn session(&mut self, account: &Account) -> Option<Box<dyn Session>> {
        (account.id == SYNCED).then(|| Box::new(Panics) as Box<dyn Session>)
    }

    fn transport(&mut self, _: &Account) -> Option<Box<dyn Transport>> {
        None
    }

    fn watch(&mut self, _: &Account) -> Option<Box<dyn Watch>> {
        None
    }

    fn calendar(&mut self, _: &Account) -> Option<Box<dyn CalendarSession>> {
        None
    }

    fn revoker(&self, _: &Account) -> Option<Revoker> {
        None
    }
}

struct Panics;

impl Session for Panics {
    fn mailboxes(&mut self) -> Result<Vec<RemoteMailbox>, ServerError> {
        panic!("a bug in the session")
    }

    fn scopes(&self, _: &[RemoteMailbox]) -> Vec<SyncScope> {
        vec![SyncScope::Account]
    }

    fn sync(&mut self, _: &SyncScope, _: &SyncState) -> Result<ChangeSet, ServerError> {
        panic!("a bug in the session")
    }

    fn older(&mut self, _: &SyncScope, _: &SyncState) -> Result<ChangeSet, ServerError> {
        panic!("a bug in the session")
    }

    fn perform(&mut self, _: &ore_core::Call) -> Answered {
        panic!("a bug in the session")
    }

    fn save_draft(&mut self, _: &ore_core::DraftSave, _: &Built) -> Result<SavedCopy, ServerError> {
        panic!("a bug in the session")
    }

    fn refetch(&mut self, _: &[RemoteRef]) -> Result<Vec<ore_core::ChangeSet>, ServerError> {
        panic!("a bug in the session")
    }

    fn source(&mut self, _: &RemoteRef) -> Result<Vec<u8>, ServerError> {
        panic!("a bug in the session")
    }

    fn search(
        &mut self,
        _: &ore_core::ServerSearch,
        _: &mut dyn FnMut(ore_core::SearchHits),
    ) -> Result<ore_core::SearchPage, ServerError> {
        panic!("a bug in the session")
    }

    fn search_thread(&mut self, _: &ore_core::ThreadSearch) -> Result<Vec<ChangeSet>, ServerError> {
        panic!("a bug in the session")
    }
}

fn name(remote: &str) -> RemoteMailboxId {
    RemoteMailboxId::new(remote)
}

/// A message the server calls `remote`, unread in its Inbox, which came `minutes` in.
fn header(remote: &str, minutes: i64) -> Header {
    Header {
        reference: RemoteRef::new(remote),
        mailboxes: vec![name("INBOX")],
        from: Address::new("Ploy", "ploy@example.com"),
        to: vec![Address::new("Me", "me@demo.example")],
        cc: Vec::new(),
        bcc: Vec::new(),
        reply_to: Vec::new(),
        subject: format!("About {remote}"),
        preview: String::new(),
        received: Timestamp::from_second(1_796_428_800 + minutes * 60).unwrap(),
        flags: Flags::empty(),
        message_id: Some(format!("<{remote}@example.com>")),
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

/// An Inbox, Archive and Trash.
fn folders() -> Vec<RemoteMailbox> {
    vec![
        RemoteMailbox::new(name("INBOX"), MailboxRole::Inbox, "INBOX"),
        RemoteMailbox::new(name("Archive"), MailboxRole::Archive, "Archive"),
        RemoteMailbox::new(name("Trash"), MailboxRole::Trash, "Trash"),
    ]
}

/// A server with [`folders`], m1 and m2 in its Inbox.
pub(super) fn server() -> DemoServer {
    let server = DemoServer::new(folders());
    server.put(header("m1", 0));
    server.put(header("m2", 1));
    server
}

/// [`server`], keeping drafts in a Drafts of its own.
pub(super) fn keeping_drafts() -> DemoServer {
    let server = server();
    let drafts = RemoteMailbox::new(name("Drafts"), MailboxRole::Drafts, "Drafts");
    server.list(folders().into_iter().chain([drafts]).collect());
    server
}

/// The synced account's draft "Plans", saved a hold ago so that its upload is due now.
pub(super) fn save_plans(rt: &mut Runtime<App>) -> MessageId {
    save_plans_at(rt, format::now() - HOLD)
}

/// The synced account's draft "Plans", saved `at` then.
pub(super) fn save_plans_at(rt: &mut Runtime<App>, at: Timestamp) -> MessageId {
    let store = &mut rt.state.store;
    let mut draft = Draft::start(DraftId::new("D-1"), &Prefill::default(), store.account(SYNCED).unwrap());
    draft.subject = "Plans".to_owned();
    store.save_draft(draft, None, stamp(at)).unwrap()
}

/// A message the server calls `remote`, in its Trash: mail no one fetches ahead.
pub(super) fn trashed(remote: &str) -> Header {
    Header { mailboxes: vec![name("Trash")], ..header(remote, 2) }
}

/// The whole of a message that `says` it.
pub(super) fn saying(says: &str) -> Vec<u8> {
    format!("Subject: Hello\r\nContent-Type: text/plain; charset=utf-8\r\n\r\n{says}\r\n").into_bytes()
}

/// Opens the message the server calls `remote`, in the mailbox of the synced account's with `role`.
pub(super) fn open(rt: &mut Runtime<App>, woken: &Receiver<()>, role: MailboxRole, remote: &str) -> MessageId {
    let message = named(&rt.state, remote).unwrap();
    open_in(rt, woken, (SYNCED, role), message);
    message
}

/// Opens `message` in the mailbox `account` has with `role`.
fn open_in(rt: &mut Runtime<App>, woken: &Receiver<()>, (account, role): (AccountId, MailboxRole), message: MessageId) {
    let mailbox = rt.state.store.mailbox_with_role(account, role).map(|mailbox| mailbox.id).unwrap();
    rt.update(|app, _| {
        app.open_scope(Scope::Mailbox(mailbox));
        app.open_message(message);
    });
    settle(rt, woken);
}

/// The account the tests keep up to date.
pub(super) fn account() -> Account {
    Account::new(SYNCED, Provider::Demo, "me@demo.example", "Me")
}

/// The demo with a third account, which Ore reaches through `servers`, in a window.
pub(super) fn opened(servers: impl Servers + 'static) -> (Runtime<App>, Receiver<()>) {
    let mut app = demo().syncing_with(Box::new(servers));
    app.store.add_account(account(), Vec::new()).unwrap();
    let (mut rt, woken) = window(app);
    settle(&mut rt, &woken);
    (rt, woken)
}

/// The demo with a third account kept up to date with `server`, its first pass done.
pub(super) fn synced(server: &DemoServer) -> (Runtime<App>, Receiver<()>) {
    opened(Providers::default().serving(SYNCED, server))
}

/// The demo account's message about `subject`.
fn titled(app: &App, subject: &str) -> MessageId {
    let mailboxes: Vec<MailboxId> = app.store.mailboxes_of(demo::ACCOUNT).map(|mailbox| mailbox.id).collect();
    let messages = mailboxes.into_iter().flat_map(|mailbox| app.store.messages_in(Scope::Mailbox(mailbox)));
    messages.into_iter().find(|id| app.store.message(*id).is_some_and(|message| message.subject == subject)).unwrap()
}

pub(super) fn named(app: &App, remote: &str) -> Option<MessageId> {
    app.store.message_named(SYNCED, &RemoteRef::new(remote))
}

pub(super) fn state(app: &App) -> &State {
    app.syncs.mail.get(SYNCED).expect("kept up to date").state()
}

/// Whether the synced account's server is watched.
pub(super) fn watcher(app: &App) -> &Watcher {
    app.syncs.watchers.of(SYNCED)
}

/// Lets the window take in what its servers tell it unasked, until `done` holds of it.
pub(super) fn until(rt: &mut Runtime<App>, woken: &Receiver<()>, done: impl Fn(&App) -> bool) {
    settle(rt, woken);
    while !done(&rt.state) {
        woken.recv_timeout(Duration::from_secs(10)).expect("what a server tells wakes the window");
        settle(rt, woken);
    }
}

/// What the mark beside the synced account's name says, when it shows.
fn marked(rt: &Runtime<App>) -> Option<String> {
    let key = status_key(SYNCED);
    let mark = rt.elements().into_iter().find(|element| !element.exiting && element.key.as_deref() == Some(&key))?;
    Some(mark.help.unwrap_or_default())
}

pub(super) fn told_texts(rt: &Runtime<App>) -> Vec<String> {
    told(rt).into_iter().map(|(_, text)| text).collect()
}

#[test]
fn an_account_ore_reaches_brings_its_mailboxes_and_mail_on_opening() {
    let server = server();
    let (mut rt, _woken) = synced(&server);
    let inbox = rt.state.store.mailbox_with_role(SYNCED, MailboxRole::Inbox).map(|inbox| inbox.id);
    let inbox = inbox.expect("the server's mailboxes are listed");
    rt.update(|app, _| app.open_scope(Scope::Mailbox(inbox)));

    let arrived = [named(&rt.state, "m2"), named(&rt.state, "m1")];
    assert_eq!(rows(&rt.state).into_iter().map(Some).collect::<Vec<_>>(), arrived, "newest first");
    let State::Resting { next, .. } = state(&rt.state) else { panic!("{:?}", state(&rt.state)) };
    assert!(*next > format::now(), "the next pass is a while off");
    assert!(told(&rt).is_empty());
    assert_eq!(marked(&rt), None, "in step");
}

#[test]
fn an_answer_that_comes_as_the_person_reads_its_conversation_is_read_on_its_server_too() {
    let server = server();
    let (mut rt, woken) = synced(&server);
    open(&mut rt, &woken, MailboxRole::Inbox, "m2");
    rt.update(|app, tx| app.focus(true, tx));
    let answers = Some("<m2@example.com>".to_owned());
    server.put(Header { subject: "Re: About m2".to_owned(), in_reply_to: answers, ..header("m3", 2) });
    assert!(rt.update_if(|app, _| app.get_mail()));
    settle(&mut rt, &woken);
    assert!(rt.state.store.message(named(&rt.state, "m3").unwrap()).unwrap().is_read());

    rt.update(|app, tx| app.focus(false, tx));
    settle(&mut rt, &woken);
    assert!(server.message(&RemoteRef::new("m3")).unwrap().flags.contains(Flags::SEEN));
}

#[test]
fn accounts_ore_cant_reach_are_kept_here_alone() {
    let (rt, _woken) = synced(&server());
    let syncs = &rt.state.syncs;
    assert_eq!(syncs.mail.accounts(), vec![SYNCED]);
    assert_eq!(syncs.mail.unreached(), &BTreeSet::from([fixture::PERSONAL, fixture::WORK]));
}

/// Google's and Microsoft's APIs as tests see them: an access token for every refresh token, a grant
/// ended whenever asked, and the APIs out of service.
#[derive(Default)]
struct Services {
    /// Every address asked, in order.
    asked: Mutex<Vec<String>>,
    /// How many times the connections kept to them were let go of.
    let_go: AtomicUsize,
}

impl Services {
    fn asked(&self) -> Vec<String> {
        self.asked.lock().unwrap_or_else(PoisonError::into_inner).clone()
    }

    /// How many times a refresh token was traded at `client`'s service.
    fn trades(&self, client: &Client) -> usize {
        self.asked().into_iter().filter(|url| *url == client.token).count()
    }
}

impl Http for Services {
    fn send(&self, request: &Request) -> Result<Response, FetchError> {
        self.asked.lock().unwrap_or_else(PoisonError::into_inner).push(request.url.clone());
        let (status, body) = if request.url == google().token || request.url == microsoft().token {
            (200, r#"{"access_token":"access","expires_in":3600,"token_type":"Bearer"}"#)
        } else if Some(&request.url) == google().revoke.as_ref() {
            (200, "")
        } else {
            (503, r#"{"error":{"code":"ServiceUnavailable","message":"Back soon."}}"#)
        };
        Ok(Response {
            status,
            content_type: Some("application/json".to_owned()),
            retry_after: None,
            body: body.as_bytes().to_vec(),
        })
    }

    fn let_go(&self) {
        self.let_go.fetch_add(1, Ordering::SeqCst);
    }
}

fn google() -> Client {
    ore_sync::google::client("ore".to_owned(), None)
}

fn microsoft() -> Client {
    ore_sync::graph::client("ore".to_owned())
}

/// Providers reaching the accounts signed in with what `keychain` keeps, Google and Microsoft
/// through `services`.
fn reaching(keychain: Arc<dyn Keychain>, services: &Arc<Services>) -> Providers {
    let clients = Clients { google: Some(google()), microsoft: Some(microsoft()) };
    Providers::reaching(keychain, clients, services.clone())
}

#[test]
fn an_icloud_account_with_no_password_kept_waits_for_the_person_to_sign_in_and_reaches_no_server() {
    let (mut rt, woken) =
        opened(Providers::reaching(Arc::new(MemoryKeychain::new()), Clients::default(), Arc::new(Services::default())));
    settle(&mut rt, &woken);

    let syncs = &rt.state.syncs;
    assert_eq!(
        syncs.mail.unreached(),
        &BTreeSet::from([fixture::WORK]),
        "a copy that isn't Google's client reaches no Gmail"
    );
    // Its server out of reach would have paused it instead: no password, no connection.
    assert_eq!(syncs.mail.get(fixture::PERSONAL).unwrap().state(), &State::SignedOut);
    let personal = rt.state.store.account(fixture::PERSONAL).unwrap().clone();
    let transport = rt.state.syncs.transport(&personal).map(|_| ());
    assert_eq!(transport, Err(ServerError::NoCredentials), "nothing is sent until the person signs in");
    let key = status_key(fixture::PERSONAL);
    let mark = rt.elements().into_iter().find(|element| element.key.as_deref() == Some(&key)).map(|mark| mark.help);
    assert_eq!(mark, Some(Some(ServerError::NoCredentials.to_string())));
}

#[test]
fn a_gmail_account_with_no_refresh_token_kept_waits_for_the_person_to_sign_in_and_asks_google_nothing() {
    let services = Arc::new(Services::default());
    let (mut rt, woken) = opened(reaching(Arc::new(MemoryKeychain::new()), &services));
    settle(&mut rt, &woken);

    assert!(rt.state.syncs.mail.unreached().is_empty());
    assert_eq!(rt.state.syncs.mail.get(fixture::WORK).unwrap().state(), &State::SignedOut);
    let work = rt.state.store.account(fixture::WORK).unwrap().clone();
    let transport = rt.state.syncs.transport(&work).map(|_| ());
    assert_eq!(transport, Err(ServerError::NoCredentials), "nothing is sent until the person signs in");
    assert!(services.asked().is_empty(), "{:?}", services.asked());
}

#[test]
fn a_gmail_or_outlook_accounts_sessions_transport_and_watch_carry_one_access_token() {
    let services = Arc::new(Services::default());
    let keychain = Arc::new(MemoryKeychain::new());
    let work = fixture::demo().account(fixture::WORK).unwrap().clone();
    let outlook = Account::new(
        AccountId(9),
        Provider::Microsoft(Directory::Personal),
        "nok@outlook.com".to_owned(),
        "Nok".to_owned(),
    );
    for account in [&work, &outlook] {
        keychain.write(account.id, &Secret::new("refresh")).unwrap();
    }
    let mut providers = reaching(keychain, &services);

    for (account, client) in [(&work, google()), (&outlook, microsoft())] {
        for _ in 0..2 {
            let mut session = providers.session(account).expect("its service is reached");
            assert!(matches!(session.mailboxes(), Err(ServerError::Unavailable(_))));
        }
        assert!(providers.transport(account).is_some());
        assert!(providers.watch(account).is_some());
        assert_eq!(services.trades(&client), 1, "one token for every request: {:?}", services.asked());
    }
}

#[test]
fn connections_kept_to_the_services_are_let_go_as_ore_reaches_them_anew() {
    let google = Arc::new(Services::default());
    let clients = Clients { google: Some(self::google()), microsoft: None };
    let (mut rt, woken) = opened(Providers::reaching(Arc::new(MemoryKeychain::new()), clients, google.clone()));
    rt.update(|app, _| app.reconnect(format::now()));
    settle(&mut rt, &woken);
    assert_eq!(google.let_go.load(Ordering::SeqCst), 1);
}

#[test]
fn an_outlook_account_is_reached_only_by_a_copy_that_is_microsofts_client() {
    let outlook = Account::new(
        AccountId(9),
        Provider::Microsoft(Directory::Personal),
        "nok@outlook.com".to_owned(),
        "Nok".to_owned(),
    );
    let keychain: Arc<dyn Keychain> = Arc::new(MemoryKeychain::new());
    let google_only = Clients { google: Some(google()), microsoft: None };
    let mut providers = Providers::reaching(keychain, google_only, Arc::new(Services::default()));

    assert!(providers.session(&outlook).is_none());
    assert!(providers.transport(&outlook).is_none());
    assert!(providers.watch(&outlook).is_none());
}

#[test]
fn ore_ends_only_a_gmail_accounts_access_itself_at_google() {
    let services = Arc::new(Services::default());
    let keychain: Arc<dyn Keychain> = Arc::new(MemoryKeychain::new());
    let providers = reaching(keychain.clone(), &services);
    let store = fixture::demo();
    let gmail = store.account(fixture::WORK).unwrap();

    let revoke = providers.revoker(gmail).expect("Google ends a grant when asked");
    assert!(services.asked().is_empty(), "making it asks nothing");
    assert_eq!(revoke(&Secret::new("1//refresh")), Ok(()));
    assert_eq!(services.asked(), [google().revoke.unwrap()]);

    let outlook = Account::new(AccountId(9), Provider::Microsoft(Directory::Organization), "nok@ore.example", "Nok");
    for kept in [store.account(fixture::PERSONAL).unwrap(), &outlook, &demo::account()] {
        assert!(providers.revoker(kept).is_none(), "{}: the person ends it, or there's none", kept.provider.name());
    }
    let microsoft_only = Clients { google: None, microsoft: Some(microsoft()) };
    let providers = Providers::reaching(keychain, microsoft_only, services);
    assert!(providers.revoker(gmail).is_none(), "no client at Google to ask as");
}

#[test]
fn get_mail_brings_what_changed_on_the_server_since() {
    let server = server().silent();
    let (mut rt, woken) = synced(&server);
    until(&mut rt, &woken, |app| matches!(watcher(app), Watcher::Never));
    server.put(header("m3", 2));
    rt.frame(1.0 / 60.0);
    assert_eq!(named(&rt.state, "m3"), None, "a server that never says is read a pass at a time");

    press(&mut rt, Key::Text("r".to_owned()), command());
    settle(&mut rt, &woken);
    assert!(named(&rt.state, "m3").is_some(), "⌘R gets new mail");
    let progress = rt.state.store.sync_state(SYNCED, &SyncScope::Account).progress;
    assert_eq!(progress.cursor, Some(SyncCursor::new("3")), "read to the server's latest");

    // From the search field too, and with Apple Mail's chord.
    server.put(header("m4", 3));
    press(&mut rt, Key::Text("f".to_owned()), command());
    settle(&mut rt, &woken);
    press(&mut rt, Key::Text("r".to_owned()), command());
    settle(&mut rt, &woken);
    assert!(named(&rt.state, "m4").is_some(), "while the keyboard is in a field");
    server.put(header("m5", 4));
    press(&mut rt, Key::Text("n".to_owned()), shift_command());
    settle(&mut rt, &woken);
    assert!(named(&rt.state, "m5").is_some(), "⇧⌘N gets new mail as well");
}

#[test]
fn mail_arriving_on_a_server_that_says_so_comes_at_once_and_the_next_full_pass_stays_due() {
    let server = server();
    let (mut rt, woken) = synced(&server);
    assert!(matches!(watcher(&rt.state), Watcher::On(_)), "watched once the first pass reached it");
    let rested = state(&rt.state).clone();

    server.put(header("m3", 2));
    until(&mut rt, &woken, |app| named(app, "m3").is_some());
    assert_eq!(state(&rt.state), &rested, "it rests as before");
    server.delete(&RemoteRef::new("m1"));
    until(&mut rt, &woken, |app| named(app, "m1").is_none());
    assert_eq!(marked(&rt), None, "in step");
}

#[test]
fn a_watch_that_fails_is_tried_again_once_the_next_full_pass_reaches_the_server() {
    let server = server();
    let (mut rt, woken) = synced(&server);
    server.fail_with(Some(ServerError::Unavailable("The connection broke.".to_owned())));
    until(&mut rt, &woken, |app| matches!(watcher(app), Watcher::Off { .. }));
    server.fail_with(None);
    assert!(matches!(state(&rt.state), State::Resting { .. }), "the account's syncing goes on as it was");
    assert!(told(&rt).is_empty(), "nothing for the person to do");

    server.put(header("m3", 2));
    rt.frame(1.0 / 60.0);
    assert_eq!(named(&rt.state, "m3"), None, "unwatched, it waits for the next pass");
    assert!(rt.update_if(|app, _| app.get_mail()));
    settle(&mut rt, &woken);
    assert!(named(&rt.state, "m3").is_some());
    assert!(matches!(watcher(&rt.state), Watcher::On(_)), "watched again");

    server.put(header("m4", 3));
    until(&mut rt, &woken, |app| named(app, "m4").is_some());
}

#[test]
fn a_change_made_here_reaches_the_server_once_its_hold_is_over() {
    let server = server();
    let (mut rt, woken) = synced(&server);
    let m1 = named(&rt.state, "m1").unwrap();
    // Made a hold ago, it's due now.
    let read = MailIntent::one(Action::MarkRead(true), m1);
    rt.state.store.apply(&read, format::now() - HOLD).unwrap();
    settle(&mut rt, &woken);

    let on_server = server.message(&RemoteRef::new("m1")).unwrap();
    assert!(on_server.flags.contains(Flags::SEEN));
    assert_eq!(rt.state.store.request(m1), None, "answered");
    assert!(rt.state.store.message(m1).unwrap().is_read());
}

#[test]
fn a_change_the_server_refuses_is_undone_and_told() {
    let server = server();
    let (mut rt, woken) = synced(&server);
    let m1 = named(&rt.state, "m1").unwrap();
    server.protect(RemoteRef::new("m1"));
    let read = MailIntent::one(Action::MarkRead(true), m1);
    rt.state.store.apply(&read, format::now() - HOLD).unwrap();
    settle(&mut rt, &woken);

    assert!(!rt.state.store.message(m1).unwrap().is_read(), "undone");
    let refused =
        "me@demo.example refused your change to a message, so it’s undone. The server won’t change that message.";
    assert_eq!(told_texts(&rt), vec![refused]);
}

#[test]
fn a_draft_saved_here_is_kept_in_its_servers_drafts() {
    let server = keeping_drafts();
    let (mut rt, woken) = synced(&server);
    let draft = save_plans(&mut rt);
    settle(&mut rt, &woken);

    let copy = rt.state.store.server_copy(draft).expect("kept on the server").reference.clone().unwrap();
    let on_server = server.message(&copy).unwrap();
    assert_eq!((on_server.subject.as_str(), on_server.mailboxes), ("Plans", vec![name("Drafts")]));
    assert_eq!(rt.state.store.upload(draft), None, "answered");
    assert!(told(&rt).is_empty());
}

#[test]
fn a_draft_the_server_wont_keep_stays_here_and_is_told() {
    let server = keeping_drafts();
    let (mut rt, woken) = synced(&server);
    server.list(folders());
    let draft = save_plans(&mut rt);
    settle(&mut rt, &woken);

    assert_eq!(rt.state.store.server_copy(draft), None);
    assert!(rt.state.store.draft(draft).is_some(), "still here as saved");
    let refused = "me@demo.example refused to keep your draft “Plans”, so it waits in the Outbox. The server has no mailbox “Drafts”.";
    assert_eq!(told_texts(&rt), vec![refused]);
}

/// Sent from the person's phone while Ore has it open: Ore asks whether to go on with it, rather
/// than put it back in Drafts at the next word typed, or send it a second time.
#[test]
fn a_draft_open_here_that_its_server_let_go_is_asked_about_and_put_back_only_if_gone_on_with() {
    for (answer, kept) in [("composer-1-left-confirm", false), ("composer-1-left-cancel", true)] {
        let server = keeping_drafts();
        let (mut rt, woken) = synced(&server);
        let draft = save_plans(&mut rt);
        settle(&mut rt, &woken);
        rt.update(|app, _| assert!(composer::open(app, composer::Request::Edit(draft))));
        settle(&mut rt, &woken);

        let sent = rt.state.store.server_copy(draft).expect("on the server").reference.clone().unwrap();
        server.delete(&sent);
        assert!(rt.update_if(|app, _| app.get_mail()));
        settle(&mut rt, &woken);
        assert!(shows(&rt, "This draft is no longer in Drafts"));
        rt.frame(60.0);
        let in_drafts = |app: &App| app.store.draft_message(&DraftId::new("D-1")).is_some();
        assert!(!in_drafts(&rt.state), "no clock puts it back");

        click(&mut rt, &woken, answer);
        assert_eq!((in_drafts(&rt.state), rt.find("composer-1-page").is_some()), (kept, kept));
    }
}

#[test]
fn a_server_out_of_reach_pauses_quietly_and_is_tried_again_when_the_machine_wakes() {
    let server = server();
    let (mut rt, woken) = synced(&server);
    server.fail_with(Some(offline()));
    assert!(rt.update_if(|app, _| app.get_mail()));
    settle(&mut rt, &woken);
    let State::Paused { until, failures: 1, .. } = state(&rt.state) else { panic!("{:?}", state(&rt.state)) };
    assert!(told(&rt).is_empty(), "nothing for the person to do");
    let tried_again = format!("No connection. Ore tries again at {}.", format::time_of_day(*until));
    assert_eq!(marked(&rt), Some(tried_again), "the account's name says so");
    assert!(matches!(watcher(&rt.state), Watcher::Off { .. }), "nor is it watched");

    server.fail_with(None);
    server.put(header("m3", 2));
    rt.update(|app, _| app.reconnect(format::now() + SignedDuration::from_secs(10)));
    settle(&mut rt, &woken);
    assert!(matches!(state(&rt.state), State::Resting { .. }), "{:?}", state(&rt.state));
    assert!(named(&rt.state, "m3").is_some());
    assert_eq!(marked(&rt), None, "in step again");
    assert!(matches!(watcher(&rt.state), Watcher::On(_)), "and watched again");
}

#[test]
fn an_account_removed_is_no_longer_kept_up_to_date() {
    let server = server();
    let (mut rt, woken) = synced(&server);
    let calls = server.calls();
    rt.update(|app, tx| app.remove_account(SYNCED, Removal::Here, tx.clock()));
    settle(&mut rt, &woken);
    assert!(rt.state.syncs.mail.accounts().is_empty());

    assert!(!rt.update_if(|app, _| app.get_mail()), "no server is left to ask");
    settle(&mut rt, &woken);
    assert_eq!(server.calls(), calls, "its server is asked nothing more");
}

#[test]
fn a_message_kept_nowhere_goes_to_an_account_added_once_its_drafts_is_listed() {
    let server = keeping_drafts();
    let (mut rt, woken) = window(demo().syncing_with(Box::new(Providers::default().serving(SYNCED, &server))));
    rt.update(|app, _| assert!(composer::open(app, composer::Request::New(Box::default()))));
    settle(&mut rt, &woken);
    type_text(&mut rt, "ploy@ore.example");
    let accounts: Vec<AccountId> = rt.state.store.accounts().iter().map(|account| account.id).collect();
    for account in accounts {
        rt.update(|app, tx| app.remove_account(account, Removal::Here, tx.clock()));
    }
    settle(&mut rt, &woken);
    assert!(shows(&rt, "there’s no other to send it from or keep it in"), "what was written stays open");
    click(&mut rt, &woken, "composer-1-alert-ok");

    let added = Account::new(SYNCED, Provider::Demo, "me@demo.example", "Me");
    rt.update(|app, _| app.store.add_account(added, Vec::new()).unwrap());
    let drafts = |app: &App| app.store.mailbox_with_role(SYNCED, MailboxRole::Drafts).map(|drafts| drafts.id);
    let kept = |app: &App| drafts(app).map(|drafts| app.store.messages_in(Scope::Mailbox(drafts)));
    until(&mut rt, &woken, |app| kept(app).is_some_and(|kept| !kept.is_empty()));
    let [draft] = kept(&rt.state).unwrap()[..] else { panic!("one draft kept") };
    let draft = rt.state.store.message(draft).unwrap();
    assert_eq!(
        (draft.from.email.as_str(), &draft.to[..]),
        ("me@demo.example", &Draft::addresses("ploy@ore.example")[..])
    );
}

#[test]
fn a_worker_that_stops_is_told_and_get_mail_starts_another() {
    let (mut rt, woken) = opened(Broken);
    let stopped = "Ore stopped keeping me@demo.example up to date after a problem of its own. Get Mail tries again.";
    assert_eq!(told_texts(&rt), vec![stopped]);
    assert!(rt.state.syncs.mail.is_stopped(SYNCED));
    assert!(rt.state.is_settled(), "nothing left waiting on it");
    let why = "Ore stopped keeping this account up to date after a problem of its own. Get Mail tries again.";
    assert_eq!(marked(&rt).as_deref(), Some(why), "until then, its name says so");

    assert!(rt.update_if(|app, _| app.get_mail()), "Get Mail has a server to ask");
    assert!(rt.state.syncs.mail.get(SYNCED).is_some(), "started again");
    settle(&mut rt, &woken);
    assert!(rt.state.syncs.mail.is_stopped(SYNCED), "it stopped again");
}

#[test]
fn signing_in_to_an_account_again_starts_another_worker_for_one_that_stopped() {
    let (mut rt, _woken) = opened(Broken);
    assert!(rt.state.syncs.mail.is_stopped(SYNCED));
    rt.update(|app, _| {
        app.account_signed_in(SYNCED);
        assert!(app.syncs.mail.get(SYNCED).is_some());
    });
}

/// The demo servers, `before` running in an account's worker as it is about to ask something of its
/// server.
pub(super) struct Hooked {
    servers: Providers,
    before: Before,
}

type Before = Arc<dyn Fn(Errand) + Send + Sync>;

/// What a worker is about to ask of its server.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Errand {
    /// The next of what changed there.
    Read,
    Download,
    Change,
    SaveDraft,
}

impl Hooked {
    /// `server` as the synced account's.
    pub(super) fn new(server: &DemoServer, before: impl Fn(Errand) + Send + Sync + 'static) -> Self {
        Self { servers: Providers::default().serving(SYNCED, server), before: Arc::new(before) }
    }

    /// These, with `server` as `account`'s, beside the synced one.
    pub(super) fn beside(self, account: AccountId, server: &DemoServer) -> Self {
        Self { servers: self.servers.serving(account, server), ..self }
    }

    /// `server` as the synced account's, the first `falls` changes asked of it meeting a bug that
    /// takes the worker down.
    fn stumbling(server: &DemoServer, falls: usize) -> Self {
        let left = AtomicUsize::new(falls);
        Self::new(server, move |errand| {
            let falls = |left: usize| left.checked_sub(1).filter(|_| errand == Errand::Change);
            let fell = left.try_update(Ordering::SeqCst, Ordering::SeqCst, falls).is_ok();
            assert!(!fell, "a bug in the session");
        })
    }

    /// `server` as the synced account's, which goes out of reach as `errand` is asked of it once
    /// `more` more were, a count that starts over whenever the test sets it.
    fn dropping(server: &DemoServer, errand: Errand, more: &Arc<AtomicUsize>) -> Self {
        let (dropped, more) = (server.clone(), more.clone());
        Self::new(server, move |asked| {
            if asked == errand && more.fetch_sub(1, Ordering::SeqCst) == 0 {
                dropped.fail_with(Some(offline()));
            }
        })
    }
}

pub(super) fn offline() -> ServerError {
    ServerError::Unavailable("No connection.".to_owned())
}

impl Servers for Hooked {
    fn session(&mut self, account: &Account) -> Option<Box<dyn Session>> {
        let session = self.servers.session(account)?;
        if account.id != SYNCED {
            return Some(session);
        }
        Some(Box::new(HookedSession { session, before: self.before.clone() }))
    }

    fn transport(&mut self, account: &Account) -> Option<Box<dyn Transport>> {
        self.servers.transport(account)
    }

    fn watch(&mut self, account: &Account) -> Option<Box<dyn Watch>> {
        self.servers.watch(account)
    }

    fn calendar(&mut self, _: &Account) -> Option<Box<dyn CalendarSession>> {
        None
    }

    fn revoker(&self, _: &Account) -> Option<Revoker> {
        None
    }
}

struct HookedSession {
    session: Box<dyn Session>,
    before: Before,
}

impl Session for HookedSession {
    fn mailboxes(&mut self) -> Result<Vec<RemoteMailbox>, ServerError> {
        self.session.mailboxes()
    }

    fn scopes(&self, mailboxes: &[RemoteMailbox]) -> Vec<SyncScope> {
        self.session.scopes(mailboxes)
    }

    fn sync(&mut self, scope: &SyncScope, state: &SyncState) -> Result<ChangeSet, ServerError> {
        (self.before)(Errand::Read);
        self.session.sync(scope, state)
    }

    fn older(&mut self, scope: &SyncScope, state: &SyncState) -> Result<ChangeSet, ServerError> {
        self.session.older(scope, state)
    }

    fn perform(&mut self, call: &ore_core::Call) -> Answered {
        (self.before)(Errand::Change);
        self.session.perform(call)
    }

    fn save_draft(&mut self, save: &DraftSave, message: &Built) -> Result<SavedCopy, ServerError> {
        (self.before)(Errand::SaveDraft);
        self.session.save_draft(save, message)
    }

    fn refetch(&mut self, references: &[RemoteRef]) -> Result<Vec<ChangeSet>, ServerError> {
        self.session.refetch(references)
    }

    fn source(&mut self, reference: &RemoteRef) -> Result<Vec<u8>, ServerError> {
        (self.before)(Errand::Download);
        self.session.source(reference)
    }

    fn search(
        &mut self,
        search: &ore_core::ServerSearch,
        found: &mut dyn FnMut(ore_core::SearchHits),
    ) -> Result<ore_core::SearchPage, ServerError> {
        self.session.search(search, found)
    }

    fn search_thread(&mut self, thread: &ore_core::ThreadSearch) -> Result<Vec<ChangeSet>, ServerError> {
        self.session.search_thread(thread)
    }
}

#[test]
fn a_change_whose_worker_stopped_before_its_answer_came_is_asked_again_with_get_mail() {
    let server = keeping_drafts();
    let (mut rt, woken) = opened(Hooked::stumbling(&server, 1));
    let m1 = named(&rt.state, "m1").unwrap();
    rt.state.store.apply(&MailIntent::one(Action::MarkRead(true), m1), format::now() - HOLD).unwrap();
    let draft = save_plans(&mut rt);
    settle(&mut rt, &woken);
    assert!(rt.state.syncs.mail.is_stopped(SYNCED), "its worker went, and the answers with it");

    assert!(rt.update_if(|app, _| app.get_mail()));
    settle(&mut rt, &woken);
    assert!(server.message(&RemoteRef::new("m1")).unwrap().flags.contains(Flags::SEEN));
    assert_eq!(rt.state.store.unsent_changes(SYNCED), 0);
    assert!(rt.state.store.server_copy(draft).is_some(), "and so is the draft on its way with it");
}

#[test]
fn a_change_that_stops_its_worker_each_time_keeps_no_new_mail_away() {
    let server = server();
    let (mut rt, woken) = opened(Hooked::stumbling(&server, usize::MAX));
    let m1 = named(&rt.state, "m1").unwrap();
    rt.state.store.apply(&MailIntent::one(Action::MarkRead(true), m1), format::now() - HOLD).unwrap();
    settle(&mut rt, &woken);
    assert!(rt.state.syncs.mail.is_stopped(SYNCED));

    server.put(header("m3", 30));
    assert!(rt.update_if(|app, _| app.get_mail()));
    settle(&mut rt, &woken);
    assert!(rt.state.syncs.mail.is_stopped(SYNCED), "asked again, it stopped the worker again");
    assert!(named(&rt.state, "m3").is_some(), "once the mail was read");
}

#[test]
fn a_message_opened_without_its_body_here_downloads_it_from_its_server_once() {
    let server = server();
    server.put_whole(trashed("m3"), saying("Hello from the server."));
    let (mut rt, woken) = synced(&server);
    let before = server.calls();

    let m3 = open(&mut rt, &woken, MailboxRole::Trash, "m3");
    assert!(shows(&rt, "Hello from the server."));
    assert_eq!(server.calls(), before + 1, "downloaded");

    // Read afresh, it comes from the disk.
    rt.update(|app, _| app.bodies.forget(m3));
    settle(&mut rt, &woken);
    assert!(shows(&rt, "Hello from the server."));
    assert_eq!(server.calls(), before + 1, "kept");
}

/// An earlier Ore kept this message as it read it, without the invoice sent among its versions: it
/// shows at once, and then as its server has it.
#[test]
fn a_message_an_earlier_ore_read_is_read_again_from_its_server_once_opened() {
    const WHOLE: &str = "Subject: Hello\r\nContent-Type: multipart/alternative; boundary=b\r\n\r\n\
        --b\r\nContent-Type: text/plain; charset=utf-8\r\n\r\nYour invoice is attached.\r\n\
        --b\r\nContent-Type: application/pdf; name=\"invoice.pdf\"\r\n\
        Content-Disposition: attachment; filename=\"invoice.pdf\"\r\n\r\n%PDF-\r\n--b--\r\n";
    let server = server();
    server.put_whole(trashed("m3"), WHOLE.as_bytes());
    let (mut rt, woken) = synced(&server);
    let m3 = named(&rt.state, "m3").unwrap();
    rt.update(|app, _| app.store.set_body(m3, Body::text("Your invoice is")).unwrap());
    settle(&mut rt, &woken);
    let before = server.calls();

    open(&mut rt, &woken, MailboxRole::Trash, "m3");
    assert!(shows(&rt, "Your invoice is attached."));
    assert!(shows(&rt, "invoice.pdf"));
    assert_eq!(server.calls(), before + 1);

    rt.update(|app, _| app.bodies.forget(m3));
    settle(&mut rt, &woken);
    assert!(shows(&rt, "Your invoice is attached."));
    assert_eq!(server.calls(), before + 1, "once");
}

#[test]
fn a_message_an_earlier_ore_read_shows_as_it_was_kept_while_its_server_cant_give_it() {
    let server = server();
    server.put_whole(trashed("m3"), saying("Hello from the server."));
    let (mut rt, woken) = synced(&server);
    let m3 = named(&rt.state, "m3").unwrap();
    rt.update(|app, _| app.store.set_body(m3, Body::text("Hello, as it was kept.")).unwrap());
    settle(&mut rt, &woken);
    server.fail_with(Some(ServerError::Unavailable("No connection.".to_owned())));

    open(&mut rt, &woken, MailboxRole::Trash, "m3");
    assert!(shows(&rt, "Hello, as it was kept."));
    assert!(!shows(&rt, "Couldn’t download this message."));
}

#[test]
fn the_messages_beside_the_one_opened_download_ahead_so_that_stepping_to_them_needs_no_server() {
    let server = DemoServer::new(folders());
    for (remote, minutes) in [("m3", 3), ("m4", 4), ("m5", 5)] {
        let trashed = Header { mailboxes: vec![name("Trash")], ..header(remote, minutes) };
        server.put_whole(trashed, saying(&format!("This is {remote}.")));
    }
    let (mut rt, woken) = synced(&server);
    let before = server.calls();

    open(&mut rt, &woken, MailboxRole::Trash, "m4");
    assert!(shows(&rt, "This is m4."));
    assert_eq!(server.calls(), before + 3, "the one opened, then the one after it and the one before");

    open(&mut rt, &woken, MailboxRole::Trash, "m3");
    assert!(shows(&rt, "This is m3."));
    open(&mut rt, &woken, MailboxRole::Trash, "m5");
    assert!(shows(&rt, "This is m5."));
    assert_eq!(server.calls(), before + 3, "each came from the disk");
}

#[test]
fn new_mail_is_downloaded_ahead_so_that_it_opens_without_its_server() {
    let server = DemoServer::new(vec![
        RemoteMailbox::new(name("INBOX"), MailboxRole::Inbox, "INBOX"),
        RemoteMailbox::new(name("Trash"), MailboxRole::Trash, "Trash"),
    ]);
    server.put_whole(header("m1", 0), saying("Lunch at noon?"));
    let (mut rt, woken) = synced(&server);
    let after_the_pass = server.calls();

    open(&mut rt, &woken, MailboxRole::Inbox, "m1");
    assert!(shows(&rt, "Lunch at noon?"));
    assert_eq!(server.calls(), after_the_pass, "downloaded with the pass that brought it");
}

#[test]
fn the_message_open_stays_open_as_its_server_says_it_anew_and_what_was_done_to_it_can_be_taken_back() {
    let server = server();
    let (mut rt, woken) = synced(&server);
    let before = open(&mut rt, &woken, MailboxRole::Inbox, "m1");
    server.put_whole(Header { subject: "Said anew".to_owned(), ..header("m1", 1) }, saying("In other words."));
    rt.update(|app, _| assert!(app.get_mail()));
    settle(&mut rt, &woken);

    let m1 = named(&rt.state, "m1").unwrap();
    assert_ne!(m1, before);
    assert_eq!(rt.state.selection.open(), Some(m1));
    assert!(shows(&rt, "In other words."), "in place of what it said");

    rt.update(|app, _| app.perform(MailIntent::one(Action::Archive, m1)));
    server.put_whole(Header { subject: "Said once more".to_owned(), ..header("m1", 1) }, saying("At last."));
    rt.update(|app, _| assert!(app.get_mail()));
    settle(&mut rt, &woken);
    let last = named(&rt.state, "m1").unwrap();
    assert_ne!(last, m1);
    rt.update(|app, _| assert!(app.undo(0.0)));
    settle(&mut rt, &woken);
    let inbox = rt.state.store.mailbox_with_role(SYNCED, MailboxRole::Inbox).unwrap().id;
    assert_eq!(*rt.state.store.message(last).unwrap().mailboxes, [inbox]);
    assert_eq!(rt.state.selection.open(), Some(last), "back, and open where it was");
}

#[test]
fn a_message_open_in_another_tab_is_open_there_still_once_its_server_says_it_anew() {
    let server = server();
    let (mut rt, woken) = synced(&server);
    let before = open(&mut rt, &woken, MailboxRole::Inbox, "m1");
    let left = rt.state.workspace.tab().id;
    rt.update(|app, _| assert!(app.new_tab()));
    server.put_whole(Header { subject: "Said anew".to_owned(), ..header("m1", 1) }, saying("In other words."));
    rt.update(|app, _| assert!(app.get_mail()));
    settle(&mut rt, &woken);

    let m1 = named(&rt.state, "m1").unwrap();
    assert_ne!(m1, before);
    rt.update(|app, _| app.show_tab(left));
    assert_eq!(rt.state.selection.open(), Some(m1));
}

/// Stamps from before the clock was set back are later than any now: taken at their word, what failed
/// would wait for the clock to pass them, or be asked for again at once each time it fails.
#[test]
fn a_server_is_reached_since_it_failed_as_far_as_the_clock_tells() {
    let at = |minute: i64| Timestamp::from_second(1_796_428_800 + minute * 60).unwrap();
    let now = at(10);
    assert!(!reached_since(at(5), None, now));
    assert!(!reached_since(at(5), Some(at(4)), now) && !reached_since(at(5), Some(at(5)), now));
    assert!(reached_since(at(5), Some(at(6)), now));
    assert!(reached_since(at(90), Some(at(4)), now) && reached_since(at(90), None, now), "it failed long ago");
    assert!(!reached_since(at(5), Some(at(90)), now), "it was reached before it failed, for all that tells");
}

#[test]
fn new_mail_the_connection_dropped_on_is_downloaded_ahead_once_its_server_is_reached_again() {
    // Dropping as the pass that listed it goes on, then as it downloads.
    for (errand, more) in [(Errand::Read, 1), (Errand::Download, 0)] {
        let server = server().batches_of(1);
        let left = Arc::new(AtomicUsize::new(usize::MAX));
        let (mut rt, woken) = opened(Hooked::dropping(&server, errand, &left));
        server.put_whole(header("m3", 30), saying("Lunch at noon?"));
        server.put_whole(header("m4", 31), saying("Or at one?"));
        left.store(more, Ordering::SeqCst);
        assert!(rt.update_if(|app, _| app.get_mail()));
        settle(&mut rt, &woken);
        assert!(named(&rt.state, "m3").is_some(), "{errand:?}: listed before the connection dropped");

        server.fail_with(None);
        assert!(rt.update_if(|app, _| app.get_mail()));
        settle(&mut rt, &woken);
        server.fail_with(Some(offline()));
        open(&mut rt, &woken, MailboxRole::Inbox, "m3");
        assert!(shows(&rt, "Lunch at noon?"), "{errand:?}");
        open(&mut rt, &woken, MailboxRole::Inbox, "m4");
        assert!(shows(&rt, "Or at one?"), "{errand:?}");
    }
}

#[test]
fn a_body_that_couldnt_be_had_for_want_of_a_connection_comes_once_its_server_is_reached_again() {
    let server = server();
    server.put_whole(trashed("m3"), saying("Hello from the server."));
    let (mut rt, woken) = synced(&server);
    server.fail_with(Some(offline()));
    open(&mut rt, &woken, MailboxRole::Trash, "m3");
    assert!(rt.update_if(|app, _| app.get_mail()));
    settle(&mut rt, &woken);
    assert!(shows(&rt, "Couldn’t download this message. No connection."), "the server is still out of reach");
    let before = server.calls();
    settle(&mut rt, &woken);
    assert_eq!(server.calls(), before, "nor asked over and over");

    server.fail_with(None);
    assert!(rt.update_if(|app, _| app.get_mail()));
    settle(&mut rt, &woken);
    assert!(shows(&rt, "Hello from the server."));
}

#[test]
fn a_body_its_server_cant_give_says_why_and_try_again_downloads_it() {
    let server = server();
    server.put_whole(trashed("m3"), saying("Hello from the server."));
    let (mut rt, woken) = synced(&server);
    server.fail_with(Some(offline()));

    let m3 = open(&mut rt, &woken, MailboxRole::Trash, "m3");
    assert!(shows(&rt, "Couldn’t download this message. No connection."));
    assert!(rt.state.is_settled(), "nothing left on its way");

    server.fail_with(None);
    click(&mut rt, &woken, &format!("reader-download-again-{}", m3.0));
    assert!(shows(&rt, "Hello from the server."));
    assert!(!shows(&rt, "Couldn’t download this message."));
}

#[test]
fn nothing_is_downloaded_while_the_account_waits_for_the_person_to_sign_in_again() {
    let server = server();
    server.put_whole(trashed("m3"), saying("Hello from the server."));
    let (mut rt, woken) = synced(&server);
    server.fail_with(Some(ServerError::SignInRefused("The server turned down the password.".to_owned())));
    assert!(rt.update_if(|app, _| app.get_mail()));
    settle(&mut rt, &woken);
    let before = server.calls();

    let m3 = open(&mut rt, &woken, MailboxRole::Trash, "m3");
    assert!(shows(&rt, "Couldn’t download this message. The server turned down the password."));
    assert_eq!(server.calls(), before, "not one more sign-in for the server to turn down");
    assert!(rt.find(&format!("reader-reconnect-{}", m3.0)).is_none(), "nothing Ore keeps signs it in again");
}

/// The demo account `--demo` opens: its mailboxes and sample mail come from its server in memory,
/// new mail downloaded ahead with the pass; older mail downloads once it is opened.
#[test]
fn the_demo_account_brings_its_sample_mail_and_downloads_older_mail_once_opened() {
    let server = demo::server(&demo::account());
    let servers = Providers::default().serving(demo::ACCOUNT, &server);
    let mut app = demo().syncing_with(Box::new(servers));
    app.add_demo_account();
    let (mut rt, woken) = window(app);
    settle(&mut rt, &woken);
    let after_the_pass = server.calls();

    let welcome = titled(&rt.state, "Welcome to your demo account");
    open_in(&mut rt, &woken, (demo::ACCOUNT, MailboxRole::Inbox), welcome);
    assert!(shows(&rt, "Get Mail asks the server what changed, right away."));
    assert_eq!(server.calls(), after_the_pass, "new mail came whole with the pass");

    let older = titled(&rt.state, "Welcome aboard!");
    open_in(&mut rt, &woken, (demo::ACCOUNT, MailboxRole::Archive), older);
    assert!(shows(&rt, "Your desk is the one by the window"));
    let archived = rows(&rt.state);
    let at = archived.iter().position(|&row| row == older).unwrap();
    let beside = archived.len().min(at + 3) - at.saturating_sub(2) - 1;
    assert!(beside > 0, "the Archive has older mail beside it");
    assert_eq!(server.calls(), after_the_pass + 1 + beside, "downloaded once opened, the rows beside it ahead");
}

/// The demo account in a window, its sample mail synced: the window, its wakes, the server, and
/// the welcome message in its Inbox.
fn welcomed() -> (Runtime<App>, Receiver<()>, DemoServer, MessageId) {
    let server = demo::server(&demo::account());
    let servers = Providers::default().serving(demo::ACCOUNT, &server);
    let mut app = demo().syncing_with(Box::new(servers));
    app.add_demo_account();
    let (mut rt, woken) = window(app);
    settle(&mut rt, &woken);
    let welcome = titled(&rt.state, "Welcome to your demo account");
    open_in(&mut rt, &woken, (demo::ACCOUNT, MailboxRole::Inbox), welcome);
    (rt, woken, server, welcome)
}

#[test]
fn download_message_saves_its_source_from_its_server_where_the_person_chooses() {
    let (mut rt, woken, server, welcome) = welcomed();
    let root = tempfile::TempDir::new().unwrap();
    let folders = Folders::of(&AppDirs::rooted(root.path(), "ore"));
    rt.update(|app, tx| {
        app.files = Files::new(Some(folders), app.wake.clone());
        app.download_message(welcome, tx);
    });
    let (_, options) = rt.file_dialog().expect("the Save dialog");
    assert_eq!(options.file_name.as_deref(), Some("Welcome to your demo account.eml"));
    let to = root.path().join("welcome.eml");
    let before = server.calls();
    rt.resolve_file_dialog(Some(to.clone())).unwrap();
    settle(&mut rt, &woken);
    assert_eq!(server.calls(), before + 1, "its source, from its server");
    let saved = std::fs::read_to_string(&to).unwrap();
    assert!(saved.contains("Subject: Welcome to your demo account"), "the message as its server keeps it: {saved}");
    assert!(told(&rt).is_empty(), "{:?}", told(&rt));
    assert!(rt.state.is_settled());
}

#[test]
fn forward_as_attachment_starts_a_message_carrying_the_message_as_a_file_or_says_why_it_cant() {
    let (mut rt, woken, server, welcome) = welcomed();
    rt.update(|app, tx| app.forward_as_attachment(vec![welcome], tx));
    settle(&mut rt, &woken);
    assert!(rt.find("composer-1-page").is_some(), "a composer");
    assert!(rt.find("composer-1-file-0").is_some(), "the message its file");
    assert!(shows(&rt, "Welcome to your demo account.eml"));
    assert!(shows(&rt, "Fwd: Welcome to your demo account"), "under the message's subject");

    server.fail_with(Some(offline()));
    rt.update(|app, tx| app.forward_as_attachment(vec![welcome], tx));
    settle(&mut rt, &woken);
    assert!(rt.find("composer-2-page").is_none(), "nothing to forward");
    let said: Vec<String> = told(&rt).into_iter().map(|(_, said)| said).collect();
    assert!(
        said.iter().any(|said| said == "Couldn’t forward “Welcome to your demo account.eml”. No connection."),
        "{said:?}"
    );
}
