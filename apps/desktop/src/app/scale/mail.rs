//! What Ore takes with years of mail ([`fixture::plenty`]): to open its file, and to answer each thing
//! a person does with the window.
//!
//! `ORE_SCALE` says how many messages, [`MESSAGES`] unless it does.

use ore_core::selection::Event;
use ore_core::{Action, ChangeSet, Header, MailIntent, MessageId, RemoteMailboxId, Scope, SyncScope, fixture};
use ore_feature_message_list as message_list;
use ore_store::Database;
use rune::{Key, Mods};

use super::{now, once, rest, tell, times};
use crate::app::App;
use crate::app::outside::Outside;
use crate::shell;
use crate::testing::{arriving, press, settle, type_text, window};

/// How many messages, unless `ORE_SCALE` says.
const MESSAGES: usize = 50_000;

/// How many the person chooses at once.
const MANY: usize = 2_000;

#[test]
#[ignore = "it measures, and checks nothing"]
fn scale_of_mail() {
    let count = rune::env::var("ORE_SCALE").and_then(|count| count.parse().ok()).unwrap_or(MESSAGES);
    println!("{count} messages");
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("Mail.sqlite");

    let mut mail = once("take in from servers", || fixture::plenty(count));
    let changes = mail.take_changes();
    once("save", || Database::open(&path).unwrap().save(&changes).unwrap());
    drop((mail, changes));

    drop(once("load the file", || Database::open(&path).unwrap().load().unwrap()));

    let started = now();
    let (mut rt, woken) =
        window(App::on_file(path, Outside::memory(std::sync::Arc::<crate::app::fake_web::FakeWeb>::default(), None)));
    settle(&mut rt, &woken);
    tell("open the window on it", &[now() - started]);

    let rt = &mut rt;
    times(rt, "a frame at rest", |rt, _| _ = rt.frame(1.0 / 60.0));
    times(rt, "a poll", |rt, _| {
        rt.update(|app, tx| _ = app.poll(0.0, tx));
    });
    times(rt, "the menu bar", |rt, _| drop(shell::menu_bar(&rt.state)));
    times(rt, "what a pass starts from", |rt, _| {
        rt.update(|app, _| {
            for mailbox in app.store.mailboxes().iter().filter(|mailbox| mailbox.account == fixture::PERSONAL) {
                let scope = SyncScope::Mailbox(mailbox.remote.clone().unwrap());
                drop(app.store.sync_state(fixture::PERSONAL, &scope));
            }
            drop(app.store.sync_state(fixture::WORK, &SyncScope::Account));
        });
    });
    let [x, y, w, h] = rt
        .elements()
        .into_iter()
        .find(|e| e.key.as_deref() == Some("message-list"))
        .map_or([300.0, 100.0, 300.0, 600.0], |e| e.rect);
    times(rt, "scroll the list", |rt, _| {
        rt.wheel(x + w / 2.0, y + h / 2.0, -240.0);
        rt.frame(1.0 / 60.0);
    });
    times(rt, "scroll it half a second", |rt, _| {
        for _ in 0..30 {
            rt.wheel(x + w / 2.0, y + h / 2.0, -20.0);
            rt.frame(1.0 / 60.0);
        }
    });
    let first = message_list::rows(&rt.state)[0];
    rt.update(|app, _| app.open_message(first));
    settle(rt, &woken);
    times(rt, "next message (down)", |rt, _| press(rt, Key::Down, Mods::default()));
    times(rt, "the menu bar on it", |rt, _| drop(shell::menu_bar(&rt.state)));
    times(rt, "flag the open message", |rt, nth| {
        rt.update(|app, _| {
            let open = app.selection.open().unwrap();
            app.perform(MailIntent::one(Action::Flag(nth % 2 == 0), open));
        });
        rt.frame(1.0 / 60.0);
    });
    times(rt, "archive the open message", |rt, _| {
        rt.update(|app, _| {
            let open = app.selection.open().unwrap();
            app.perform(MailIntent::one(Action::Archive, open));
        });
        rt.frame(1.0 / 60.0);
    });
    let many: Vec<MessageId> = message_list::rows(&rt.state).iter().skip(500).take(MANY).copied().collect();
    for (name, action) in [
        ("mark many read", Action::MarkRead(true)),
        ("flag them", Action::Flag(true)),
        ("archive them", Action::Archive),
    ] {
        once(name, || {
            rt.update(|app, _| app.perform_on_rows(MailIntent::new(action, many.clone())));
            rt.frame(1.0 / 60.0);
        });
        rest(rt);
    }
    // Their servers have yet to say what else they have of each.
    times(rt, "a poll once archived", |rt, _| {
        rt.update(|app, tx| _ = app.poll(0.0, tx));
    });
    once("take it back", || {
        rt.update(|app, tx| _ = app.undo(tx.clock()));
        rt.frame(1.0 / 60.0);
    });
    // What came back is chosen again: what follows is without.
    rt.update(|app, _| app.choose(Event::Close));
    rest(rt);
    times(rt, "a new message comes", |rt, nth| {
        rt.update(|app, _| {
            let mailbox = RemoteMailboxId::new(fixture::WORK_INBOX.0.to_string());
            let header = Header { mailboxes: vec![mailbox], ..arriving(&format!("new-{nth}")) };
            let changes = ChangeSet { upserts: vec![header], ..ChangeSet::new(SyncScope::Account) };
            app.store.apply_changes(fixture::WORK, changes).unwrap();
        });
        rt.frame(1.0 / 60.0);
    });
    let scopes = [Scope::AllMail, Scope::Flagged, Scope::Mailbox(fixture::WORK_INBOX), Scope::AllInboxes];
    times(rt, "open another mailbox", |rt, nth| {
        rt.update(|app, _| app.open_scope(scopes[nth % scopes.len()]));
        rt.frame(1.0 / 60.0);
    });
    once("choose every message", || {
        rt.update(|app, _| app.choose(Event::All));
        rt.frame(1.0 / 60.0);
    });
    times(rt, "scroll with all chosen", |rt, _| {
        rt.wheel(x + w / 2.0, y + h / 2.0, -240.0);
        rt.frame(1.0 / 60.0);
    });
    times(rt, "a poll with all chosen", |rt, _| {
        rt.update(|app, tx| _ = app.poll(0.0, tx));
    });
    times(rt, "the menu bar then", |rt, _| drop(shell::menu_bar(&rt.state)));
    rt.update(|app, _| app.choose(Event::Close));
    rt.update(|app, _| message_list::focus_search(app));
    rt.frame(1.0 / 60.0);
    let typed: Vec<char> = "budget review from:person is:unread".chars().collect();
    times(rt, "type a letter and find it", |rt, nth| {
        type_text(rt, &typed[nth % typed.len()].to_string());
        settle(rt, &woken);
    });
}
