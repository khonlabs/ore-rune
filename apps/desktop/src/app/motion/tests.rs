//! The board moving on its own, a demo server bringing mail to an account beside the demo's.

use std::sync::mpsc::Receiver;
use std::time::Duration;

use jiff::SignedDuration;
use ore_core::{
    Account, AccountId, Address, Attachments, Flags, Header, MailboxRole, MessageId, Provider, RemoteMailbox,
    RemoteMailboxId, RemoteRef,
};
use ore_feature_message_list as message_list;
use ore_sync::demo::DemoServer;
use ore_ui::format;
use rune::{ElementInfo, Runtime};

use crate::app::App;
use crate::app::sync::Providers;
use crate::testing::{demo, rows, settle, window, window_sized};

/// The account the mail comes to.
const SYNCED: AccountId = AccountId(3);

/// A message the server calls `remote`, in its Inbox, the newest there is: it came a minute ago.
fn header(remote: &str) -> Header {
    Header {
        reference: RemoteRef::new(remote),
        mailboxes: vec![RemoteMailboxId::new("INBOX")],
        from: Address::new("Ploy", "ploy@example.com"),
        to: vec![Address::new("Me", "me@demo.example")],
        cc: Vec::new(),
        bcc: Vec::new(),
        reply_to: Vec::new(),
        subject: format!("About {remote}"),
        preview: format!("What {remote} says"),
        received: format::now() - SignedDuration::from_mins(1),
        flags: Flags::empty(),
        message_id: Some(format!("<{remote}@example.com>")),
        in_reply_to: None,
        references: Vec::new(),
        thread_hint: None,
        attachments: Attachments::default(),
        draft_id: None,
    }
}

/// A window tall enough for the first of the board's cards to show whole under what heads it.
const TALL: (f32, f32) = (crate::SIZE.0, 1000.0);

/// The demo, the account beside it kept in step with a server holding an Inbox, which brings what
/// changed on it when Get Mail asks: its first pass done, and the board resting.
fn opened() -> (Runtime<App>, Receiver<()>, DemoServer) {
    let server =
        DemoServer::new(vec![RemoteMailbox::new(RemoteMailboxId::new("INBOX"), MailboxRole::Inbox, "INBOX")]).silent();
    let mut app = demo().syncing_with(Box::new(Providers::default().serving(SYNCED, &server)));
    app.store.add_account(Account::new(SYNCED, Provider::Demo, "me@demo.example", "Me"), Vec::new()).unwrap();
    let (mut rt, woken) = window_sized(app, TALL);
    settle(&mut rt, &woken);
    rest(&mut rt);
    (rt, woken, server)
}

/// Lands what moves, and has a frame take that in: `settle_all` lands it in the next commit, which
/// would otherwise be the next change's.
fn rest(rt: &mut Runtime<App>) {
    rt.settle_all();
    rt.frame(1.0 / 60.0);
}

/// Gets mail, frame by frame until the window has taken in what `done` waits for.
fn get_mail(rt: &mut Runtime<App>, woken: &Receiver<()>, done: impl Fn(&App) -> bool) {
    rt.update(|app, _| assert!(app.get_mail()));
    loop {
        rt.frame(1.0 / 60.0);
        if done(&rt.state) {
            return;
        }
        woken.recv_timeout(Duration::from_secs(10)).expect("what the server brings wakes the window");
    }
}

fn named(app: &App, remote: &str) -> Option<MessageId> {
    app.store.message_named(SYNCED, &RemoteRef::new(remote))
}

/// Where the element keyed `key` is drawn, while it is.
fn drawn(rt: &Runtime<App>, key: &str) -> Option<ElementInfo> {
    rt.elements().into_iter().find(|element| element.key.as_deref() == Some(key))
}

/// Where `message`'s card stands on the board: its left and its top.
fn place(rt: &Runtime<App>, message: MessageId) -> (f32, f32) {
    let key = format!("message-{}", message.0);
    let [x, y, ..] = drawn(rt, &key).unwrap_or_else(|| panic!("{key} is drawn")).rect;
    (x, y)
}

#[test]
fn mail_a_server_takes_away_fades_where_it_stood_and_the_cards_after_it_close_up() {
    let (mut rt, woken, server) = opened();
    let first = rows(&rt.state)[0];
    let was = place(&rt, first);
    server.put(header("m1"));
    get_mail(&mut rt, &woken, |app| named(app, "m1").is_some());
    let came = named(&rt.state, "m1").unwrap();
    // What comes takes the board's first place, in sight, and the rest stand one along.
    assert_eq!(place(&rt, came), was, "first on the board");
    let along = place(&rt, first);
    assert!(along.0 > was.0 && along.1 == was.1, "the card it took the place of beside it: {along:?}");
    rest(&mut rt);

    server.delete(&RemoteRef::new("m1"));
    get_mail(&mut rt, &woken, |app| named(app, "m1").is_none());
    rt.frame(1.0 / 60.0);
    let leaving = drawn(&rt, &format!("message-{}", came.0)).expect("drawn while it leaves");
    assert!(leaving.exiting && leaving.opacity < 1.0, "it fades");
    assert_eq!((leaving.rect[0], leaving.rect[1]), was, "where it stood");
    rest(&mut rt);
    assert!(drawn(&rt, &format!("message-{}", came.0)).is_none(), "gone once it has faded");
    assert_eq!(place(&rt, first), was, "the cards after it in its place");
}

#[test]
fn a_searchs_results_crossfade_in_once_they_are_found() {
    let (mut rt, woken) = window(demo());
    settle(&mut rt, &woken);
    rest(&mut rt);
    // As Return in the field asks, so that the results come on their own: what comes in a
    // keystroke's own frame lands with it, as typing does.
    rt.update(|app, _| message_list::search_for(app, "providers"));
    while message_list::title(&rt.state) != "Search" {
        woken.recv_timeout(Duration::from_secs(10)).expect("what the disk finds wakes the window");
        rt.frame(1.0 / 60.0);
    }
    rt.frame(0.1);
    let mailbox = drawn(&rt, "message-board-all-inboxes").expect("the mailbox's board, leaving");
    let results = drawn(&rt, "message-board-search").expect("the results");
    assert!(mailbox.exiting && (0.0..1.0).contains(&mailbox.opacity), "the mailbox's board fades out");
    assert!(!results.exiting && (0.0..1.0).contains(&results.opacity), "as the results fade in");
    rest(&mut rt);
    assert!(drawn(&rt, "message-board-all-inboxes").is_none());
}
