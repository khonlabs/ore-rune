use ore_core::density::Density;
use ore_core::newer::Reveal;
use ore_core::{Address, NewMessage, Scope, Selection, Timestamp, fixture};
use ore_ui::format;
use rune::Runtime;

use super::*;
use crate::tests::{Host, has, rect, texts, window};
use crate::{row, row_height, scope_key};

const INBOXES: List = List::Scope(Scope::AllInboxes, None);

fn at(second: i64) -> Timestamp {
    Timestamp::from_second(second).unwrap()
}

fn came(since: i64, mail: bool, reveal: Reveal) -> Event {
    Event::Came { list: INBOXES, since: at(since), mail, reveal }
}

// How the place moves on.

#[test]
fn at_the_top_the_list_stays_at_its_top_for_whatever_comes() {
    for reveal in Reveal::ALL {
        for mail in [true, false] {
            let mut place = Place::Top;
            assert_eq!(step(&mut place, came(10, mail, reveal)), Effect::StayAtTop);
            assert_eq!(place, Place::Top);
        }
    }
}

#[test]
fn further_down_new_mail_brings_a_button_counting_from_what_the_top_showed_first() {
    let mut place = Place::Top;
    assert_eq!(step(&mut place, Event::AtTop(false)), Effect::None);
    assert_eq!(place, Place::Down);
    assert_eq!(step(&mut place, came(10, true, Reveal::Button)), Effect::None);
    assert_eq!(place, Place::Behind { list: INBOXES, since: at(10) });
    assert_eq!(step(&mut place, came(20, true, Reveal::Button)), Effect::None);
    assert_eq!(place, Place::Behind { list: INBOXES, since: at(10) }, "counted from the first that came");

    let flagged = List::Scope(Scope::Flagged, None);
    let event = Event::Came { list: flagged, since: at(30), mail: true, reveal: Reveal::Button };
    assert_eq!(step(&mut place, event), Effect::None);
    assert_eq!(place, Place::Behind { list: flagged, since: at(30) }, "another list counts on its own");
}

#[test]
fn further_down_the_persons_own_mail_brings_nothing() {
    for reveal in Reveal::ALL {
        let mut place = Place::Down;
        assert_eq!(step(&mut place, came(10, false, reveal)), Effect::None);
        assert_eq!(place, Place::Down);
    }
}

#[test]
fn further_down_new_mail_takes_the_list_up_on_its_own_when_the_person_chose_so() {
    let mut place = Place::Down;
    assert_eq!(step(&mut place, came(10, true, Reveal::Scroll)), Effect::GoUp);
    assert_eq!(place, Place::Down, "at the top once the list says it is");

    let mut place = Place::Behind { list: INBOXES, since: at(10) };
    assert_eq!(step(&mut place, came(20, true, Reveal::Scroll)), Effect::GoUp, "chosen since the button came");
    assert_eq!(place, Place::Down);
}

#[test]
fn the_button_goes_up_and_is_gone_and_only_while_it_shows() {
    let mut place = Place::Behind { list: INBOXES, since: at(10) };
    assert_eq!(step(&mut place, Event::Pressed), Effect::GoUp);
    assert_eq!(place, Place::Down);
    assert_eq!(step(&mut place, Event::Pressed), Effect::None);
    assert_eq!(step(&mut place, Event::AtTop(true)), Effect::None);
    assert_eq!(place, Place::Top);
}

#[test]
fn scrolling_up_to_the_top_by_hand_lets_go_of_the_button() {
    let mut place = Place::Behind { list: INBOXES, since: at(10) };
    assert_eq!(step(&mut place, Event::AtTop(false)), Effect::None);
    assert_eq!(place, Place::Behind { list: INBOXES, since: at(10) });
    assert_eq!(step(&mut place, Event::AtTop(true)), Effect::None);
    assert_eq!(place, Place::Top);
}

// In a window.

/// The inboxes' scroll.
fn scroll() -> String {
    format!("message-scroll-{}", scope_key(Scope::AllInboxes))
}

fn offset(rt: &Runtime<Host>) -> f64 {
    rt.scroll_offset_f64(&scroll()).expect("the list scrolls").1
}

/// All Inboxes in a window, with enough older mail under the demo's to scroll, choosing `reveal`.
fn opened(reveal: Reveal) -> Runtime<Host> {
    let mut rt = window(Scope::AllInboxes);
    rt.update(|host, _| {
        host.newer_mail = reveal;
        for n in 0..30 {
            let older = NewMessage {
                account: fixture::WORK,
                mailboxes: vec![fixture::WORK_INBOX],
                subject: format!("Older {n}"),
                received: at(n),
                ..NewMessage::default()
            };
            host.store.ingest(older).unwrap();
        }
    });
    rest(&mut rt);
    rt
}

fn rest(rt: &mut Runtime<Host>) {
    rt.settle_all();
    rt.frame(1.0 / 60.0);
}

/// Plays a second of frames: long enough for a glide up to land.
fn glide(rt: &mut Runtime<Host>) {
    for _ in 0..60 {
        rt.frame(1.0 / 60.0);
    }
}

/// Reads further down: the first row out of view, which the list hears of the frame after.
fn read_down(rt: &mut Runtime<Host>) {
    rt.wheel(210.0, 400.0, -600.0);
    rest(rt);
    rt.frame(1.0 / 60.0);
    assert!(offset(rt) > 0.0, "further down: {}", offset(rt));
    assert_eq!(rt.state.list.place, Place::Down);
}

/// A message newer than any comes on its own, `from` someone, as a pass of the app's window
/// brings it, and the frame after takes it in.
fn arrives(rt: &mut Runtime<Host>, subject: &str, from: Address) -> MessageId {
    let mut came_in = None;
    rt.update(|host, tx| {
        let before = crate::shown(host);
        let new = NewMessage {
            account: fixture::WORK,
            mailboxes: vec![fixture::WORK_INBOX],
            from: from.into(),
            subject: subject.to_owned(),
            received: format::now(),
            ..NewMessage::default()
        };
        came_in = Some(host.store.ingest(new).unwrap());
        let after = crate::shown(host);
        super::came(host, &before, &after, tx);
    });
    rt.frame(1.0 / 60.0);
    came_in.expect("it came")
}

fn someone() -> Address {
    Address::new("Ploy", "ploy@example.com")
}

/// A row the person reads, well under the top of the list, and how far down the window it is.
fn reading(rt: &Runtime<Host>) -> (String, f32) {
    let on_screen = rows(&rt.state).iter().map(|id| row::key(*id)).filter(|key| has(rt, key)).collect::<Vec<_>>();
    let key = on_screen.get(on_screen.len() / 2).cloned().expect("rows on screen");
    let top = rect(rt, &key)[1];
    (key, top)
}

#[test]
fn at_the_top_new_mail_shows_at_the_top() {
    let mut rt = opened(Reveal::Button);
    let new = arrives(&mut rt, "Fresh", someone());
    rest(&mut rt);
    assert_eq!(offset(&rt), 0.0, "still at the top");
    assert_eq!(rows(&rt.state)[0], new);
    assert!(rt.find(&row::key(new)).is_some(), "on screen");
    assert!(rt.find(BUTTON).is_none());
}

#[test]
fn further_down_new_mail_brings_a_button_that_goes_up_to_it_and_opens_nothing() {
    let mut rt = opened(Reveal::Button);
    read_down(&mut rt);
    let (was, (read, top)) = (offset(&rt), reading(&rt));
    arrives(&mut rt, "Fresh", someone());
    rest(&mut rt);
    assert!(offset(&rt) >= was + f64::from(row_height(Density::Full)), "it came above");
    assert_eq!(rect(&rt, &read)[1], top, "the rows read hold still");
    assert!(texts(&rt).iter().any(|text| text == "1 New Message"), "{:?}", texts(&rt));

    arrives(&mut rt, "Fresher", someone());
    rest(&mut rt);
    assert!(texts(&rt).iter().any(|text| text == "2 New Messages"));

    rt.click(BUTTON);
    rt.frame(1.0 / 60.0);
    assert!(offset(&rt) > 0.0, "it glides");
    glide(&mut rt);
    assert_eq!(offset(&rt), 0.0, "at the top");
    assert!(rt.find(BUTTON).is_none(), "gone with what it brought up");
    assert_eq!(rt.state.selection, Selection::None, "nothing opened or chosen");
}

#[test]
fn further_down_new_mail_takes_the_list_up_when_the_person_chose_so() {
    let mut rt = opened(Reveal::Scroll);
    read_down(&mut rt);
    let new = arrives(&mut rt, "Fresh", someone());
    assert!(rt.find(BUTTON).is_none());
    glide(&mut rt);
    assert_eq!(offset(&rt), 0.0, "at the top");
    assert!(rt.find(&row::key(new)).is_some(), "on screen");
    assert_eq!(rt.state.selection, Selection::None, "nothing opened or chosen");
}

#[test]
fn the_persons_own_mail_brings_no_button() {
    let mut rt = opened(Reveal::Button);
    read_down(&mut rt);
    let (was, (read, top)) = (offset(&rt), reading(&rt));
    let me = rt.state.store.account(fixture::WORK).unwrap().email.clone();
    arrives(&mut rt, "Sent from my phone", Address::new("Me", me));
    rest(&mut rt);
    assert!(rt.find(BUTTON).is_none());
    assert!(offset(&rt) >= was + f64::from(row_height(Density::Full)), "it came above");
    assert_eq!(rect(&rt, &read)[1], top, "the rows read hold still");
}

#[test]
fn scrolling_up_to_the_new_mail_by_hand_takes_the_button_away() {
    let mut rt = opened(Reveal::Button);
    read_down(&mut rt);
    arrives(&mut rt, "Fresh", someone());
    rest(&mut rt);
    assert!(rt.find(BUTTON).is_some());
    rt.wheel(210.0, 400.0, 5000.0);
    glide(&mut rt);
    assert_eq!(offset(&rt), 0.0);
    assert!(rt.find(BUTTON).is_none());
}

#[test]
fn a_search_brings_no_button_for_what_its_servers_find() {
    let mut rt = opened(Reveal::Button);
    rt.update(|host, _| crate::search_for(host, "older"));
    rt.update(|host, _| host.answer_finds());
    rest(&mut rt);
    rt.wheel(210.0, 400.0, -600.0);
    rest(&mut rt);
    arrives(&mut rt, "Older still", someone());
    rt.update(|host, _| host.answer_finds());
    rest(&mut rt);
    assert!(!matches!(rt.state.list.place, Place::Behind { .. }), "a search's rows aren't the newest first");
    assert!(rt.find(BUTTON).is_none());
}
