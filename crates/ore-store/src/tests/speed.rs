//! What the disk takes with much mail ([`fixture::plenty`]): to write it all, as a large account's first
//! sync does, to write what a person or a sync changed of a little of it, and to read it back. It prints
//! what it measured and checks nothing, so it runs only when asked for, at the speed of a release:
//!
//! `cargo test --profile release-quick -p ore-store speed -- --ignored --nocapture`

use jiff::Timestamp;
use ore_core::{Action, Body, MailIntent, fixture};

use crate::Database;

const MESSAGES: usize = 20_000;
/// How many messages change at once: as many as a page of a sync brings.
const A_PAGE: usize = 200;

#[test]
#[ignore = "it measures, and checks nothing"]
fn speed() {
    let folder = tempfile::tempdir().unwrap();
    let mut database = Database::open(&folder.path().join("Mail.sqlite")).unwrap();
    let mut store = fixture::plenty(MESSAGES);

    let all = store.take_changes();
    let page: Vec<_> = all.messages().map(|message| message.id).step_by(MESSAGES / A_PAGE).collect();
    timed("save it all", || database.save(&all).unwrap());

    for (what, action) in [("flag a page", Action::Flag(true)), ("archive a page", Action::Archive)] {
        store.apply(&MailIntent::new(action, page.clone()), Timestamp::UNIX_EPOCH).unwrap();
        let changes = store.take_changes();
        timed(what, || database.save(&changes).unwrap());
    }

    let plain = "The budget review is on Thursday, ประชุมที่ห้องเดิม, and the notes are in the folder. ".repeat(40);
    for &message in &page {
        store.set_body(message, Body { plain: plain.clone(), ..Body::default() }).unwrap();
    }
    let changes = store.take_changes();
    timed("save a page's bodies", || database.save(&changes).unwrap());

    timed("load it all", || database.load().unwrap());
}

/// Does `what`, and prints how long it took.
#[expect(clippy::disallowed_methods, reason = "it measures the machine, which Rune's clock isn't here for")]
fn timed<T>(name: &str, what: impl FnOnce() -> T) {
    let started = std::time::Instant::now();
    what();
    println!("{name:>22}  {:8.1} ms", started.elapsed().as_secs_f64() * 1000.0);
}
