//! What Ore takes with years of mail ([`fixture::plenty`]): to open its file, and to answer each thing
//! a person does with the window, a frame at a time and with nothing drawn on a screen. It prints what
//! it measured and checks nothing, so it runs only when asked for, at the speed of a release:
//!
//! `cargo test --profile release-quick -p ore-desktop scale -- --ignored --nocapture`
//!
//! `ORE_SCALE` says how many messages, [`MESSAGES`] unless it does.

use std::time::{Duration, Instant};

use ore_core::{Action, ChangeSet, Header, MailIntent, MailStore, RemoteMailboxId, Scope, SyncScope, fixture};
use ore_feature_message_list as message_list;
use ore_store::Database;
use rune::{Key, Mods, Runtime};

use super::App;
use super::outside::Outside;
use crate::testing::{arriving, press, settle, type_text, window};

/// How many messages, unless `ORE_SCALE` says.
const MESSAGES: usize = 50_000;

/// How many times each thing is done, for the middle one and the slowest to be told.
const TIMES: usize = 24;

#[test]
#[ignore = "it measures, and checks nothing"]
fn scale() {
    let count = rune::env::var("ORE_SCALE").and_then(|count| count.parse().ok()).unwrap_or(MESSAGES);
    println!("{count} messages");
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("Mail.sqlite");

    let mut mail = once("take in from servers", || fixture::plenty(count));
    let changes = mail.take_changes();
    once("save", || Database::open(&path).unwrap().save(&changes).unwrap());
    drop((mail, changes));

    let saved = once("load the file", || Database::open(&path).unwrap().load().unwrap());
    let before = resident();
    let store = once("restore the store", || MailStore::restore(saved).unwrap());
    println!("{:>28}  {:8.1} MiB", "the store in memory", resident().saturating_sub(before) as f64 / (1 << 20) as f64);
    drop(store);

    let started = now();
    let (mut rt, woken) =
        window(App::on_file(path, Outside::memory(std::sync::Arc::<super::fake_web::FakeWeb>::default(), None)));
    settle(&mut rt, &woken);
    tell("open the window on it", &[now() - started]);

    let rt = &mut rt;
    times(rt, "a frame at rest", |rt, _| _ = rt.frame(1.0 / 60.0));
    times(rt, "a poll", |rt, _| {
        rt.update(|app, tx| _ = app.poll(0.0, tx));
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
    let first = message_list::rows(&rt.state)[0];
    rt.update(|app, _| app.open_message(first));
    settle(rt, &woken);
    times(rt, "next message (down)", |rt, _| press(rt, Key::Down, Mods::default()));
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
    rt.update(|app, _| message_list::focus_search(app));
    rt.frame(1.0 / 60.0);
    let typed: Vec<char> = "budget review from:person is:unread".chars().collect();
    times(rt, "type in the search field", |rt, nth| type_text(rt, &typed[nth % typed.len()].to_string()));
    let started = now();
    settle(rt, &woken);
    tell("find it in every body", &[now() - started]);
}

/// Does `what` once, and tells how long it took.
fn once<T>(name: &str, what: impl FnOnce() -> T) -> T {
    let started = now();
    let made = what();
    tell(name, &[now() - started]);
    made
}

/// Does `what` in the window [`TIMES`] times, letting what it began come to rest after each, and tells how
/// long each took.
fn times(rt: &mut Runtime<App>, name: &str, mut what: impl FnMut(&mut Runtime<App>, usize)) {
    let took: Vec<Duration> = (0..TIMES)
        .map(|nth| {
            let started = now();
            what(rt, nth);
            let took = now() - started;
            for _ in 0..40 {
                rt.frame(1.0 / 60.0);
            }
            took
        })
        .collect();
    tell(name, &took);
}

fn tell(name: &str, took: &[Duration]) {
    let mut took: Vec<f64> = took.iter().map(|took| took.as_secs_f64() * 1000.0).collect();
    took.sort_by(f64::total_cmp);
    let (middle, slowest) = (took[took.len() / 2], took[took.len() - 1]);
    if took.len() == 1 {
        println!("{name:>28}  {middle:8.2} ms");
    } else {
        println!("{name:>28}  {middle:8.2} ms  slowest {slowest:8.2} ms");
    }
}

fn now() -> Instant {
    rune::time::now()
}

/// How much memory this process holds, in bytes; none where the system doesn't say so in `/proc`.
fn resident() -> usize {
    let status = std::fs::read_to_string("/proc/self/statm").unwrap_or_default();
    status.split(' ').nth(1).and_then(|pages| pages.parse::<usize>().ok()).unwrap_or(0) * 4096
}
