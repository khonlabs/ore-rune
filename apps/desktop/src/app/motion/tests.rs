//! The list moving on its own, a demo server bringing mail to an account beside the demo's.

use std::sync::mpsc::Receiver;
use std::time::Duration;

use ore_core::density::Density;
use ore_core::newer::Reveal;
use ore_core::{MessageId, RemoteRef};
use ore_feature_message_list as message_list;
use ore_feature_message_list::row_height;
use ore_feature_settings::Choice;
use ore_sync::demo::DemoServer;
use ore_ui::format::{self, Period};
use rune::{ElementInfo, Runtime};

use crate::app::App;
use crate::testing::{SERVED, arriving, demo, inbox_server, rows, served, settle, window, window_sized};

/// A window tall enough for all of the demo's inboxes and a message more: the rows of a list
/// that scrolls hold still, and what comes lands above the first of them.
const TALL: (f32, f32) = (crate::SIZE.0, 1000.0);

/// The demo, the account beside it kept in step with a server holding an Inbox, which brings what
/// changed on it when Get Mail asks: its first pass done, and the list resting.
fn opened() -> (Runtime<App>, Receiver<()>, DemoServer) {
    opened_in(TALL, Reveal::default())
}

/// [`opened`], in a window `size` points wide and tall, newer mail than the list's top brought as
/// `reveal` says.
fn opened_in(size: (f32, f32), reveal: Reveal) -> (Runtime<App>, Receiver<()>, DemoServer) {
    let server = inbox_server();
    let mut app = served(&server);
    app.make_choice(Choice::NewerMail(reveal));
    let (mut rt, woken) = window_sized(app, size);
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
    app.store.message_named(SERVED, &RemoteRef::new(remote))
}

/// Where the element keyed `key` is drawn, while it is.
fn drawn(rt: &Runtime<App>, key: &str) -> Option<ElementInfo> {
    rt.elements().into_iter().find(|element| element.key.as_deref() == Some(key))
}

/// The top of `message`'s row.
fn top(rt: &Runtime<App>, message: MessageId) -> f32 {
    let key = format!("message-{}", message.0);
    drawn(rt, &key).unwrap_or_else(|| panic!("{key} is drawn")).rect[1]
}

/// What else comes above the rows read with `came`, the mail that came over `first`, the row that
/// was the top: the header of its period, where that isn't `first`'s.
fn header_with(app: &App, came: MessageId, first: MessageId) -> f32 {
    let now = format::now();
    let period = |message| app.store.message(message).map(|message| Period::of(message.received, now));
    if period(came) == period(first) { 0.0 } else { message_list::HEADER_HEIGHT }
}

#[test]
fn mail_a_server_takes_away_fades_where_it_stood_and_the_rows_below_close_up() {
    let (mut rt, woken, server) = opened();
    let below = rows(&rt.state)[0];
    let was = top(&rt, below);
    server.put(arriving("m1"));
    get_mail(&mut rt, &woken, |app| named(app, "m1").is_some());
    let came = named(&rt.state, "m1").unwrap();
    // Rune holds still the rows of a list the person reads: what comes lands in place.
    assert_eq!(
        (top(&rt, came), top(&rt, below)),
        (was, was + row_height(Density::Full) + header_with(&rt.state, came, below)),
        "on top, the rest a row down, and its period's header where it is the first of it"
    );
    rest(&mut rt);

    server.delete(&RemoteRef::new("m1"));
    get_mail(&mut rt, &woken, |app| named(app, "m1").is_none());
    rt.frame(1.0 / 60.0);
    let leaving = drawn(&rt, &format!("message-{}", came.0)).expect("drawn while it leaves");
    assert!(leaving.exiting && leaving.opacity < 1.0, "it fades");
    assert_eq!(leaving.rect[1], was, "where it stood");
    rest(&mut rt);
    assert!(drawn(&rt, &format!("message-{}", came.0)).is_none(), "gone once it has faded");
    assert_eq!(top(&rt, below), was, "the rows below in its place");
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
    let mailbox = drawn(&rt, "message-scroll-all-inboxes").expect("the mailbox's list, leaving");
    let results = drawn(&rt, "message-scroll-search").expect("the results");
    assert!(mailbox.exiting && (0.0..1.0).contains(&mailbox.opacity), "the mailbox's list fades out");
    assert!(!results.exiting && (0.0..1.0).contains(&results.opacity), "as the results fade in");
    rest(&mut rt);
    assert!(drawn(&rt, "message-scroll-all-inboxes").is_none());
}

/// The list's scroll, of All Inboxes.
const INBOXES: &str = "message-scroll-all-inboxes";

/// The button that goes up to newer mail.
const NEWER: &str = "message-newer";

/// A window short enough for All Inboxes to run past it by more than a row.
const SHORT: (f32, f32) = (crate::SIZE.0, 560.0);

/// Where the list stands, from its top.
fn scrolled(rt: &Runtime<App>) -> f64 {
    rt.scroll_offset_f64(INBOXES).expect("the list scrolls").1
}

/// Reads to the end of the list, the first row out of view, which the list hears of the frame
/// after.
fn read_down(rt: &mut Runtime<App>) {
    let (x, y) = rt.find(INBOXES).expect("the list shows");
    rt.wheel(x, y, -2000.0);
    rest(rt);
    rt.frame(1.0 / 60.0);
    assert!(scrolled(rt) >= f64::from(row_height(Density::Full)), "the first row out of view: {}", scrolled(rt));
}

/// Plays a second of frames: long enough for a glide up to land.
fn glide(rt: &mut Runtime<App>) {
    for _ in 0..60 {
        rt.frame(1.0 / 60.0);
    }
}

#[test]
fn mail_that_comes_above_the_rows_read_brings_a_button_that_goes_up_to_it() {
    let (mut rt, woken, server) = opened_in(SHORT, Reveal::Button);
    read_down(&mut rt);
    let (was, chosen, first) = (scrolled(&rt), rt.state.selection.clone(), rows(&rt.state)[0]);
    server.put(arriving("m1"));
    get_mail(&mut rt, &woken, |app| named(app, "m1").is_some());
    rest(&mut rt);
    let above = row_height(Density::Full) + header_with(&rt.state, named(&rt.state, "m1").unwrap(), first);
    assert_eq!(scrolled(&rt), was + f64::from(above), "the rows read hold still");
    assert!(rt.find(NEWER).is_some(), "the button floats over the list");

    rt.click(NEWER);
    glide(&mut rt);
    assert_eq!(scrolled(&rt), 0.0, "up to the new mail");
    assert!(rt.find(NEWER).is_none());
    assert_eq!(rt.state.selection, chosen, "nothing opened or chosen");
}

#[test]
fn mail_that_comes_above_the_rows_read_takes_the_list_up_when_the_person_chose_so() {
    let (mut rt, woken, server) = opened_in(SHORT, Reveal::Scroll);
    read_down(&mut rt);
    let chosen = rt.state.selection.clone();
    server.put(arriving("m1"));
    get_mail(&mut rt, &woken, |app| named(app, "m1").is_some());
    glide(&mut rt);
    assert_eq!(scrolled(&rt), 0.0, "up to the new mail");
    assert!(rt.find(NEWER).is_none());
    assert_eq!(rt.state.selection, chosen, "nothing opened or chosen");
}

#[test]
fn mail_that_comes_while_the_list_is_at_its_top_shows_there() {
    let (mut rt, woken, server) = opened_in(SHORT, Reveal::Button);
    server.put(arriving("m1"));
    get_mail(&mut rt, &woken, |app| named(app, "m1").is_some());
    rest(&mut rt);
    assert_eq!(scrolled(&rt), 0.0, "still at the top");
    assert_eq!(rows(&rt.state)[0], named(&rt.state, "m1").unwrap());
    assert!(rt.find(NEWER).is_none());
}
