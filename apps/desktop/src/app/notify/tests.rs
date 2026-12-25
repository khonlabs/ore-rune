//! New mail told of in the system's notifications, notifications in memory standing in for the
//! system's, and a demo server for the account the mail comes to.

use std::path::Path;
use std::sync::Arc;
use std::sync::mpsc::Receiver;
use std::time::Duration;

use jiff::SignedDuration;
use ore_core::new_mail::Notify;
use ore_core::{
    Account, AccountId, Action, Address, Attachments, Category, Flags, Header, MailIntent, Mailbox, MailboxId,
    MailboxRole, MessageId, NewMessage, OutboxId, Platform, Provider, RemoteMailbox, RemoteMailboxId, RemoteRef, Scope,
    Selection, ServerError, Tabs, fixture,
};
use ore_feature_settings::{Choice, NotificationAccess};
use ore_sync::SendError;
use ore_sync::demo::DemoServer;
use ore_ui::format;
use rune::Runtime;
use rune_notify::{Notification, Permission};

use super::notifier::MemoryNotifier;
use super::{Asked, access, settings_page};
use crate::app::fake_web::FakeWeb;
use crate::app::outbox::{Server, note_from};
use crate::app::outside::Outside;
use crate::app::sync::Providers;
use crate::app::{App, Half};
use crate::testing::{demo, rows, settle, shows, window};

/// The account new mail comes to, beside the demo's own.
const SYNCED: AccountId = AccountId(3);

fn name(remote: &str) -> RemoteMailboxId {
    RemoteMailboxId::new(remote)
}

/// A message the server calls `remote`, about it, unread in its Inbox: it came a minute ago.
fn header(remote: &str) -> Header {
    Header {
        reference: RemoteRef::new(remote),
        mailboxes: vec![name("INBOX")],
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
        category: Category::Primary,
    }
}

/// A server with an Inbox, an Archive and a Trash, m1 in its Inbox, that never says when mail
/// comes: Get Mail brings it, a pass at a time.
fn server() -> DemoServer {
    let server = DemoServer::new(vec![
        RemoteMailbox::new(name("INBOX"), MailboxRole::Inbox, "INBOX"),
        RemoteMailbox::new(name("Archive"), MailboxRole::Archive, "Archive"),
        RemoteMailbox::new(name("Trash"), MailboxRole::Trash, "Trash"),
    ])
    .silent();
    server.put(header("m1"));
    server
}

/// The demo with a third account kept up to date with `server`, telling of new mail through
/// `notifier`, its first pass done.
fn opened(server: &DemoServer, notifier: &MemoryNotifier) -> (Runtime<App>, Receiver<()>) {
    let mut app = demo()
        .syncing_with(Box::new(Providers::default().serving(SYNCED, server)))
        .notifying_with(Arc::new(notifier.clone()));
    app.store.add_account(Account::new(SYNCED, Provider::Demo, "me@demo.example", "Me"), Vec::new()).unwrap();
    let (mut rt, woken) = window(app);
    settle(&mut rt, &woken);
    (rt, woken)
}

/// [`opened`] on notifications the person lets Ore post, having been asked, and nothing posted.
fn allowed(server: &DemoServer) -> (Runtime<App>, Receiver<()>, MemoryNotifier) {
    let notifier = MemoryNotifier::new();
    let (rt, woken) = opened(server, &notifier);
    assert_eq!(notifier.take_asked(), [Asked::Read, Asked::Ask], "read as Ore opens; asked once the account synced");
    (rt, woken, notifier)
}

/// Puts each of `remotes` on `server`, and gets mail.
fn arrive(rt: &mut Runtime<App>, woken: &Receiver<()>, server: &DemoServer, remotes: &[&str]) {
    for remote in remotes {
        server.put(header(remote));
    }
    rt.update(|app, _| assert!(app.get_mail()));
    settle(rt, woken);
    for remote in remotes {
        assert!(named(&rt.state, remote).is_some(), "{remote} came");
    }
}

fn named(app: &App, remote: &str) -> Option<MessageId> {
    app.store.message_named(SYNCED, &RemoteRef::new(remote))
}

/// The notifications posted among `asked`.
fn posted(asked: &[Asked]) -> Vec<&Notification> {
    asked.iter().filter_map(|asked| if let Asked::Post(posted) = asked { Some(&**posted) } else { None }).collect()
}

fn any_post(asked: &[Asked]) -> bool {
    !posted(asked).is_empty()
}

/// What a message's notification says, and offers.
fn telling_of(message: MessageId, remote: &str) -> Notification {
    Notification::new(format!("mail.{}", message.0), "Ploy")
        .body(format!("About {remote}\nWhat {remote} says"))
        .sound(true)
        .action("read", "Mark as Read")
        .action("archive", "Archive")
        .action("trash", "Move to Trash")
        .action("reply", "Reply")
}

/// Has the person click the notification `name`, or its button `action`, and lets the window do
/// what that asks.
fn click(rt: &mut Runtime<App>, woken: &Receiver<()>, notifier: &MemoryNotifier, name: &str, action: Option<&str>) {
    notifier.click(name, action);
    settle(rt, woken);
}

/// Waits until the worker has done whatever Ore asked of it so far, and forgets it: a read asked
/// last comes back to the window last.
fn quiet(rt: &mut Runtime<App>, woken: &Receiver<()>, notifier: &MemoryNotifier) -> Vec<Asked> {
    rt.update(|app, tx| app.focus(true, tx));
    let asked = notifier.take_asked_once(|asked| asked.last() == Some(&Asked::Read));
    rt.update(|app, tx| app.focus(false, tx));
    settle(rt, woken);
    asked[..asked.len() - 1].to_vec()
}

#[test]
fn the_person_is_asked_to_let_ore_notify_only_once_an_account_has_synced() {
    let notifier = MemoryNotifier::new();
    let (mut rt, woken) = window(demo().notifying_with(Arc::new(notifier.clone())));
    settle(&mut rt, &woken);
    assert_eq!(notifier.take_asked(), [Asked::Read]);
    rt.update(|app, tx| app.focus(true, tx));
    assert_eq!(notifier.take_asked_once(|asked| !asked.is_empty()), [Asked::Read], "no account to tell of: none asked");

    let (_rt, _woken, notifier) = allowed(&server());
    assert!(notifier.take_asked().is_empty(), "asked once");
}

#[test]
fn new_mail_is_posted_once_with_what_can_be_done_to_it_and_quiet_while_ore_is_at_the_front() {
    let server = server();
    let (mut rt, woken, notifier) = allowed(&server);
    assert!(named(&rt.state, "m1").is_some(), "the first pass told of nothing: it was there before");

    arrive(&mut rt, &woken, &server, &["m2"]);
    let m2 = named(&rt.state, "m2").unwrap();
    let asked = notifier.take_asked_once(any_post);
    assert_eq!(posted(&asked), [&telling_of(m2, "m2")]);

    rt.update(|app, _| assert!(app.get_mail()));
    settle(&mut rt, &woken);
    assert!(!any_post(&quiet(&mut rt, &woken, &notifier)), "told of once");

    rt.update(|app, tx| app.focus(true, tx));
    assert_eq!(notifier.take_asked_once(|asked| !asked.is_empty()), [Asked::Read], "back, it reads again");
    arrive(&mut rt, &woken, &server, &["m3"]);
    rt.update(|app, tx| app.focus(false, tx));
    assert!(!any_post(&quiet(&mut rt, &woken, &notifier)), "the list shows it");
    rt.update(|app, _| assert!(app.get_mail()));
    settle(&mut rt, &woken);
    assert!(!any_post(&quiet(&mut rt, &woken, &notifier)), "and it is never told of later");
}

#[test]
fn mail_in_the_inboxs_other_tabs_is_told_of_only_once_the_person_asks_for_all_of_it() {
    let server = server();
    let (mut rt, woken, notifier) = allowed(&server);
    let offer = |remote: &str| Header { category: Category::Promotions, ..header(remote) };
    let get = |rt: &mut Runtime<App>| {
        rt.update(|app, _| assert!(app.get_mail()));
        settle(rt, &woken);
    };

    server.put(offer("offer1"));
    get(&mut rt);
    assert!(named(&rt.state, "offer1").is_some(), "it came");
    assert!(!any_post(&quiet(&mut rt, &woken, &notifier)), "Promotions has a tab");

    rt.update(|app, _| app.make_choice(Choice::NotifyNewMail(Notify::All)));
    server.put(offer("offer2"));
    get(&mut rt);
    let offer2 = named(&rt.state, "offer2").unwrap();
    assert_eq!(posted(&notifier.take_asked_once(any_post)), [&telling_of(offer2, "offer2")], "and not the first");

    rt.update(|app, _| {
        app.make_choice(Choice::NotifyNewMail(Notify::Primary));
        app.make_choice(Choice::InboxTabs(Tabs::NONE));
    });
    server.put(offer("offer3"));
    get(&mut rt);
    let offer3 = named(&rt.state, "offer3").unwrap();
    assert_eq!(posted(&notifier.take_asked_once(any_post)), [&telling_of(offer3, "offer3")], "no tabs: all Primary");
}

#[test]
fn a_burst_of_new_mail_is_posted_as_one_summary_of_its_account() {
    let server = server();
    let (mut rt, woken, notifier) = allowed(&server);
    arrive(&mut rt, &woken, &server, &["m2", "m3", "m4", "m5", "m6", "m7"]);
    let asked = notifier.take_asked_once(any_post);
    let summary =
        Notification::new(format!("summary.{}", SYNCED.0), "6 New Messages").body("me@demo.example\nPloy").sound(true);
    assert_eq!(posted(&asked), [&summary]);

    rt.update(|app, _| app.open_scope(Scope::Flagged));
    click(&mut rt, &woken, &notifier, &format!("summary.{}", SYNCED.0), None);
    let inbox = rt.state.store.mailbox_with_role(SYNCED, MailboxRole::Inbox).unwrap().id;
    assert_eq!(rt.state.scope, Scope::Mailbox(inbox), "its account's Inbox");
    assert_eq!(notifier.take_asked_once(|asked| asked.contains(&Asked::BringToFront)), [Asked::BringToFront]);
}

#[test]
fn clicking_a_notification_opens_its_message_and_takes_the_notification_back_once_read() {
    let server = server();
    let (mut rt, woken, notifier) = allowed(&server);
    arrive(&mut rt, &woken, &server, &["m2"]);
    let m2 = named(&rt.state, "m2").unwrap();
    notifier.take_asked_once(any_post);
    rt.update(|app, _| {
        app.open_scope(Scope::Flagged);
        app.show_half(Half::Calendar);
    });

    click(&mut rt, &woken, &notifier, &format!("mail.{}", m2.0), None);
    assert_eq!(rt.state.half(), Half::Mail, "not behind the calendar");
    assert_eq!(rt.state.scope, Scope::AllInboxes, "where it waits");
    assert_eq!(rt.state.selection, Selection::One(m2));
    assert!(rows(&rt.state).contains(&m2));
    let asked = notifier.take_asked_once(|asked| asked.contains(&Asked::Remove(vec![format!("mail.{}", m2.0)])));
    assert!(asked.contains(&Asked::BringToFront), "{asked:?}");
}

#[test]
fn the_buttons_of_a_notification_do_what_they_say_where_ore_is() {
    let server = server();
    let (mut rt, woken, notifier) = allowed(&server);
    arrive(&mut rt, &woken, &server, &["m2", "m3", "m4"]);
    let [m2, m3, m4] = ["m2", "m3", "m4"].map(|remote| named(&rt.state, remote).unwrap());
    assert_eq!(posted(&notifier.take_asked_once(|asked| posted(asked).len() == 3)).len(), 3);
    let name = |message: MessageId| format!("mail.{}", message.0);

    click(&mut rt, &woken, &notifier, &name(m2), Some("read"));
    assert!(rt.state.store.message(m2).unwrap().is_read());
    rt.update(|app, _| assert!(app.undo(0.0), "a change of the person's, as the window makes it"));
    assert!(!rt.state.store.message(m2).unwrap().is_read());
    click(&mut rt, &woken, &notifier, &name(m3), Some("archive"));
    let archive = rt.state.store.mailbox_with_role(SYNCED, MailboxRole::Archive).unwrap().id;
    assert!(rt.state.store.message(m3).unwrap().is_filed_in(archive));
    let asked = quiet(&mut rt, &woken, &notifier);
    assert_eq!(asked, [Asked::Remove(vec![name(m2)]), Asked::Remove(vec![name(m3)])], "nothing comes forward");

    click(&mut rt, &woken, &notifier, &name(m4), Some("reply"));
    assert!(rt.find("composer-1-inline").is_some(), "a reply under the message it answers");
    assert_eq!(rt.state.selection, Selection::One(m4), "beside the message it answers");
    assert!(notifier.take_asked_once(|asked| asked.contains(&Asked::BringToFront)).contains(&Asked::BringToFront));

    server.delete(&RemoteRef::new("m4"));
    rt.update(|app, _| assert!(app.get_mail()));
    settle(&mut rt, &woken);
    assert!(rt.state.store.message(m4).is_none(), "deleted on another device");
    click(&mut rt, &woken, &notifier, &name(m4), Some("trash"));
    assert!(rt.state.store.message(m4).is_none() && rt.find("composer-2-panel").is_none(), "nothing is left to do");
}

/// A notification names one message, and its buttons act on the conversation, as the window's do:
/// Gmail keeps one in the Inbox, and unread, while any message of it is.
#[test]
fn the_buttons_of_a_notification_act_on_the_whole_conversation() {
    for (button, role) in [("read", None), ("archive", Some(MailboxRole::Archive)), ("trash", Some(MailboxRole::Trash))]
    {
        let server = server();
        let (mut rt, woken, notifier) = allowed(&server);
        server.put(Header {
            subject: "Re: About m1".to_owned(),
            in_reply_to: header("m1").message_id,
            references: header("m1").message_id.into_iter().collect(),
            ..header("m2")
        });
        rt.update(|app, _| assert!(app.get_mail()));
        settle(&mut rt, &woken);
        let both = ["m1", "m2"].map(|remote| named(&rt.state, remote).unwrap());
        let of = |rt: &Runtime<App>| both.map(|id| rt.state.store.message(id).unwrap().clone());
        assert_eq!(of(&rt)[0].thread, of(&rt)[1].thread, "one conversation");
        notifier.take_asked_once(any_post);

        click(&mut rt, &woken, &notifier, &format!("mail.{}", both[1].0), Some(button));
        match role.map(|role| rt.state.store.mailbox_with_role(SYNCED, role).unwrap().id) {
            Some(mailbox) => assert!(of(&rt).iter().all(|m| m.is_filed_in(mailbox)), "{button}"),
            None => assert!(of(&rt).iter().all(|m| m.is_read()), "{button}"),
        }
    }
}

#[test]
fn the_buttons_of_a_notification_open_nothing_in_place_of_what_they_file() {
    let server = server();
    let (mut rt, woken, notifier) = allowed(&server);
    arrive(&mut rt, &woken, &server, &["m2"]);
    let [open, next] = ["m2", "m1"].map(|remote| named(&rt.state, remote).unwrap());
    rt.update(|app, _| {
        let inbox = app.store.mailbox_with_role(SYNCED, MailboxRole::Inbox).unwrap().id;
        app.open_scope(Scope::Mailbox(inbox));
        app.open_message(open);
    });
    settle(&mut rt, &woken);
    assert_eq!(rows(&rt.state), [open, next]);

    click(&mut rt, &woken, &notifier, &format!("mail.{}", open.0), Some("archive"));
    assert_eq!(rt.state.selection, Selection::Closed(next), "the list keeps its place");
    assert!(!rt.state.store.message(next).unwrap().is_read(), "no one is there to read it");
}

#[test]
fn mail_that_comes_while_notifications_are_off_is_never_told_of() {
    let server = server();
    let notifier = MemoryNotifier::new();
    let (mut rt, woken) = window(
        demo()
            .syncing_with(Box::new(Providers::default().serving(SYNCED, &server)))
            .notifying_with(Arc::new(notifier.clone())),
    );
    rt.update(|app, _| {
        app.make_choice(Choice::NotifyNewMail(Notify::Off));
        // Alerts before events would want them too.
        app.make_choice(Choice::EventAlerts(false));
        let me = Account::new(SYNCED, Provider::Demo, "me@demo.example", "Me");
        app.store.add_account(me, Vec::new()).unwrap();
    });
    settle(&mut rt, &woken);
    assert_eq!(notifier.take_asked(), [Asked::Read]);
    arrive(&mut rt, &woken, &server, &["m2"]);
    assert_eq!(quiet(&mut rt, &woken, &notifier), [], "off, the person isn't asked either");

    rt.update(|app, _| app.make_choice(Choice::NotifyNewMail(Notify::All)));
    settle(&mut rt, &woken);
    assert_eq!(notifier.take_asked_once(|asked| !asked.is_empty()), [Asked::Ask], "on, they are");
    rt.update(|app, _| assert!(app.get_mail()));
    settle(&mut rt, &woken);
    assert!(!any_post(&quiet(&mut rt, &woken, &notifier)), "m2 came while they were off");
}

#[test]
fn nothing_is_posted_where_the_system_wont_let_ore() {
    let server = server();
    let notifier = MemoryNotifier::allowing(Permission::Denied);
    let (mut rt, woken) = opened(&server, &notifier);
    assert_eq!(notifier.take_asked(), [Asked::Read]);
    arrive(&mut rt, &woken, &server, &["m2"]);
    assert_eq!(notifier.take_asked_once(|asked| !asked.is_empty()), [Asked::Read], "its no read again first");
    assert_eq!(quiet(&mut rt, &woken, &notifier), [], "never asked, nothing posted");
}

/// Lets the window take in what the system says until Settings says `access`.
fn hear(rt: &mut Runtime<App>, woken: &Receiver<()>, access: NotificationAccess) {
    while rt.state.notifications.access() != Some(access) {
        woken.recv_timeout(Duration::from_secs(10)).expect("the system's answer wakes the window");
        settle(rt, woken);
    }
}

#[test]
fn notifications_turned_back_on_while_ore_is_elsewhere_show_what_comes_next() {
    let server = server();
    let notifier = MemoryNotifier::allowing(Permission::Denied);
    let (mut rt, woken) = opened(&server, &notifier);
    assert_eq!(notifier.take_asked(), [Asked::Read]);

    notifier.set_permission(Permission::Allowed);
    let alert = Notification::new("alert.standup", "Standup").body("Starts in 5 minutes");
    rt.update(|app, _| app.notifications.alert(alert.clone()));
    hear(&mut rt, &woken, NotificationAccess::Allowed);
    assert_eq!(
        notifier.take_asked_once(any_post),
        [Asked::Read, Asked::Post(Box::new(alert))],
        "the no read again first"
    );

    notifier.set_permission(Permission::Denied);
    rt.update(|app, tx| app.focus(true, tx));
    hear(&mut rt, &woken, NotificationAccess::Denied);
    rt.update(|app, tx| app.focus(false, tx));
    notifier.set_permission(Permission::Allowed);
    assert_eq!(notifier.take_asked(), [Asked::Read]);
    arrive(&mut rt, &woken, &server, &["m2"]);
    let m2 = named(&rt.state, "m2").unwrap();
    hear(&mut rt, &woken, NotificationAccess::Allowed);
    let asked = notifier.take_asked_once(any_post);
    assert_eq!(asked, [Asked::Read, Asked::Post(Box::new(telling_of(m2, "m2")))], "Ore never came back to the front");

    rt.update(|app, _| app.perform(MailIntent::one(Action::MarkRead(true), m2)));
    settle(&mut rt, &woken);
    let removed = notifier.take_asked_once(|asked| !asked.is_empty());
    assert_eq!(removed, [Asked::Remove(vec![format!("mail.{}", m2.0)])], "taken back once read, as any");
}

#[test]
fn settings_says_whether_the_system_shows_ores_notifications() {
    let shows_them = [Permission::Allowed, Permission::Provisional, Permission::NotDetermined];
    for permission in shows_them {
        assert_eq!(access(permission), NotificationAccess::Allowed, "{permission:?}");
    }
    assert_eq!(access(Permission::Denied), NotificationAccess::Denied);
    assert_eq!(access(Permission::Unavailable), NotificationAccess::Unavailable);

    let mac = "x-apple.systempreferences:com.apple.Notifications-Settings.extension?id=com.khonlabs.ore";
    assert_eq!(settings_page(Platform::Mac).as_deref(), Some(mac));
    assert_eq!(settings_page(Platform::Windows).as_deref(), Some("ms-settings:notifications"));
    assert_eq!(settings_page(Platform::Linux), None);
}

#[test]
fn notifications_turned_back_on_in_the_systems_settings_show_once_ore_is_back_at_the_front() {
    let notifier = MemoryNotifier::allowing(Permission::Denied);
    let (mut rt, woken) = window(demo().notifying_with(Arc::new(notifier.clone())));
    rt.update(|app, _| app.settings.open());
    settle(&mut rt, &woken);
    assert!(shows(&rt, "Notifications are off for Ore"));

    notifier.set_permission(Permission::Allowed);
    rt.update(|app, tx| app.focus(false, tx));
    settle(&mut rt, &woken);
    assert!(shows(&rt, "Notifications are off for Ore"), "Ore reads it again only once back");
    rt.update(|app, tx| app.focus(true, tx));
    while rt.state.notifications.access() != Some(NotificationAccess::Allowed) {
        woken.recv_timeout(Duration::from_secs(10)).expect("the system's answer wakes the window");
        settle(&mut rt, &woken);
    }
    assert!(!shows(&rt, "Notifications are off for Ore"));
}

/// Ore on the mail file at `path`, its notifications through `notifier`.
fn on_file(path: &Path, notifier: &MemoryNotifier) -> (Runtime<App>, Receiver<()>) {
    let app = App::on_file(path.to_owned(), Outside::memory(Arc::new(FakeWeb::default()), None));
    let (mut rt, woken) = window(app.notifying_with(Arc::new(notifier.clone())));
    settle(&mut rt, &woken);
    (rt, woken)
}

/// The names Ore next takes back, the window taking in what the system says meanwhile.
fn taken_back(rt: &mut Runtime<App>, woken: &Receiver<()>, notifier: &MemoryNotifier) -> Vec<String> {
    for _ in 0..500 {
        settle(rt, woken);
        let names = |asked| if let Asked::Remove(names) = asked { Some(names) } else { None };
        if let Some(names) = notifier.take_asked().into_iter().find_map(names) {
            return names;
        }
        // Woken or not: Ore takes them back on a worker, which says nothing of it.
        woken.recv_timeout(Duration::from_millis(20)).ok();
    }
    panic!("nothing was taken back");
}

#[test]
fn what_an_earlier_run_left_showing_is_taken_back_once_its_mail_is_dealt_with() {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("Mail.sqlite");
    let notifier = MemoryNotifier::allowing(Permission::Allowed);
    let (mut rt, _woken) = on_file(&path, &notifier);
    let (home, inbox) = (AccountId(1), MailboxId(1));
    let mailboxes = vec![Mailbox::new(inbox, home, MailboxRole::Inbox, "INBOX")];
    let store = &mut rt.state.store;
    let account = Account::new(home, Provider::Imap(fixture::servers()), "me@home.example", "Me");
    store.add_account(account, mailboxes).unwrap();
    let [read, left] = ["Lunch", "Dinner"].map(|subject| {
        let mail =
            NewMessage { account: home, mailboxes: vec![inbox], subject: subject.to_owned(), ..Default::default() };
        store.ingest(mail).unwrap()
    });
    store.apply(&MailIntent::one(Action::MarkRead(true), read), format::now()).unwrap();
    rt.update(|app, tx| app.close(tx));
    let mail = |message: MessageId| format!("mail.{}", message.0);
    let gone = mail(MessageId(99));
    let summary = "summary.1".to_owned();
    notifier.leave_showing(vec![mail(read), mail(left), gone.clone(), summary.clone(), "calendar’s".to_owned()]);
    notifier.take_asked();

    let (mut rt, woken) = on_file(&path, &notifier);
    assert_eq!(taken_back(&mut rt, &woken, &notifier), [mail(read), gone]);
    rt.update(|app, _| app.perform(MailIntent::one(Action::MarkRead(true), left)));
    assert_eq!(taken_back(&mut rt, &woken, &notifier), [mail(left), summary]);
}

#[test]
fn a_message_that_cant_be_sent_is_told_of_while_ore_is_elsewhere_until_it_is_dealt_with() {
    let notifier = MemoryNotifier::allowing(Permission::Allowed);
    let server = Server::default();
    let mut app = demo().syncing_with(Box::new(server.clone())).notifying_with(Arc::new(notifier.clone()));
    app.choices.undo_send = Duration::ZERO;
    let (mut rt, woken) = window(app);
    settle(&mut rt, &woken);
    let send = |rt: &mut Runtime<App>, focused: bool| {
        server.refuse_next(SendError::TurnedBack(ServerError::Refused("Recipient unknown.".to_owned())));
        rt.update(|app, tx| {
            app.focus(focused, tx);
            let lunch = note_from(app, fixture::WORK, "Lunch");
            app.send(lunch);
        });
        settle(rt, &woken);
        let unsent: Vec<OutboxId> = rt.state.store.outbox().map(|queued| queued.id).collect();
        let [unsent] = unsent[..] else { panic!("one message: {unsent:?}") };
        unsent
    };
    let here = send(&mut rt, true);
    assert!(!any_post(&quiet(&mut rt, &woken, &notifier)), "the window says so");
    rt.update(|app, _| app.discard_unsent(here));

    let away = send(&mut rt, false);
    let asked = quiet(&mut rt, &woken, &notifier);
    let telling = Notification::new("unsent", "Mail Not Sent").sound(true);
    assert_eq!(posted(&asked), [&telling.body("Couldn’t send “Lunch”. Recipient unknown.")]);

    click(&mut rt, &woken, &notifier, "unsent", None);
    assert!(rt.state.outbox.is_open(), "where it waits");
    rt.update(|app, _| app.discard_unsent(away));
    settle(&mut rt, &woken);
    let asked = quiet(&mut rt, &woken, &notifier);
    assert!(asked.contains(&Asked::Remove(vec!["unsent".to_owned()])), "{asked:?}");
}

#[test]
fn the_message_ore_asks_to_notify_for_is_told_of_once_the_person_lets_it() {
    let notifier = MemoryNotifier::new();
    let server = Server::default();
    server.refuse_next(SendError::TurnedBack(ServerError::Refused("Recipient unknown.".to_owned())));
    let mut app = demo().syncing_with(Box::new(server)).notifying_with(Arc::new(notifier.clone()));
    app.choices.undo_send = Duration::ZERO;
    let (mut rt, woken) = window(app);
    settle(&mut rt, &woken);
    assert_eq!(notifier.take_asked(), [Asked::Read]);
    rt.update(|app, _| {
        let lunch = note_from(app, fixture::WORK, "Lunch");
        app.send(lunch);
    });
    settle(&mut rt, &woken);
    let asked = notifier.take_asked_once(any_post);
    assert!(asked.contains(&Asked::Ask), "{asked:?}");
    let telling = Notification::new("unsent", "Mail Not Sent").sound(true);
    assert_eq!(posted(&asked), [&telling.body("Couldn’t send “Lunch”. Recipient unknown.")]);
}
