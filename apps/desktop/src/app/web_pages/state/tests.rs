use ore_core::document::{Color, ColorScheme, SourceId};
use ore_mime::document::original;

use super::*;

const LIGHT: Look = Look { scheme: ColorScheme::Light, paper: Color::WHITE, ink: Color::BLACK };
const DARK: Look = Look { scheme: ColorScheme::Dark, paper: Color::BLACK, ink: Color::WHITE };

const PAGE: PageId = PageId(7);

/// The page [`PAGE`] made safe for `look`, naming one picture.
fn prepared(look: Look) -> Event<&'static str> {
    let made =
        original(r#"<img src="cid:logo">"#, look.scheme, &[], |picture| ore_webview::picture_address(PAGE, picture));
    Event::Prepared { look, page: Page::new(PAGE, &made, &look), sources: made.sources }
}

fn opened() -> Event<&'static str> {
    Event::Opened { view: "a view", scale: 1.0 }
}

fn laid(height: f32) -> Event<&'static str> {
    Event::Said(PageEvent::Laid { height, spills: false })
}

fn drawn() -> Event<&'static str> {
    Event::Said(PageEvent::Drawn)
}

/// What brings a page to show 900 CSS pixels tall.
fn to_shown() -> [Event<&'static str>; 4] {
    [prepared(LIGHT), opened(), laid(900.0), drawn()]
}

/// A page read in the light, moved on by `events`.
fn after(events: impl IntoIterator<Item = Event<&'static str>>) -> State<&'static str> {
    let (mut state, _) = State::new(LIGHT);
    for event in events {
        step(&mut state, event);
    }
    state
}

#[test]
fn a_page_is_made_opened_laid_out_and_shown_once_drawn() {
    let (mut state, effects) = State::new(LIGHT);
    assert_eq!((effects, state.shows()), (vec![Effect::Prepare(LIGHT)], Shows::Drawing));
    assert!(state.page_to_open().is_none());
    assert_eq!(step(&mut state, prepared(LIGHT)), []);
    assert_eq!(state.shows(), Shows::Drawing, "Ore's until it is drawn");
    assert!(state.page_to_open().is_some_and(|page| page.id() == PAGE));
    assert_eq!(step(&mut state, opened()), [Effect::Scale(1.0), Effect::Redraw]);
    assert_eq!(state.shows(), Shows::Loading { height: None });
    assert!(state.page_to_open().is_none(), "opened once");
    assert!(state.opened().is_some_and(|opened| opened.page == PAGE));
    assert_eq!(step(&mut state, laid(700.0)), [Effect::PassWheel(true), Effect::Redraw]);
    assert_eq!(state.shows(), Shows::Loading { height: Some(700.0) }, "its view made as tall, unseen");
    step(&mut state, laid(900.0));
    assert_eq!(step(&mut state, drawn()), [Effect::Redraw]);
    assert_eq!(state.shows(), Shows::Page { height: 900.0 });
    assert_eq!(step(&mut state, laid(900.0)), [Effect::PassWheel(true)], "nothing to draw again");
    assert_eq!(step(&mut state, laid(950.0)), [Effect::PassWheel(true), Effect::Redraw], "a picture came");
    assert_eq!(state.shows(), Shows::Page { height: 950.0 });
}

#[test]
fn a_page_said_drawn_before_it_is_laid_out_waits() {
    let mut state = after([prepared(LIGHT), opened()]);
    assert_eq!(step(&mut state, drawn()), []);
    assert_eq!(state.shows(), Shows::Loading { height: None });
}

#[test]
fn a_page_wider_than_its_pane_keeps_the_wheel_to_scroll_across() {
    let mut state = after(to_shown());
    let spilling = Event::Said(PageEvent::Laid { height: 900.0, spills: true });
    assert_eq!(step(&mut state, spilling), [Effect::PassWheel(false)]);
}

#[test]
fn a_page_read_in_another_look_is_made_again() {
    let mut state = after(to_shown());
    assert_eq!(step(&mut state, Event::Wanted(LIGHT)), []);
    assert_eq!(step(&mut state, Event::Wanted(DARK)), [Effect::Prepare(DARK), Effect::Redraw]);
    assert_eq!(state.shows(), Shows::Drawing);
    assert!(state.opened().is_none(), "its web view let go of");
    assert_eq!(step(&mut state, prepared(LIGHT)), []);
    assert!(state.page_to_open().is_none(), "made for the look before");
    assert_eq!(step(&mut state, prepared(DARK)), []);
    assert!(state.page_to_open().is_some());
}

#[test]
fn a_page_is_as_large_as_the_person_reads() {
    let mut state = after([prepared(LIGHT), opened(), laid(900.0)]);
    assert_eq!(step(&mut state, Event::Scaled(1.0)), []);
    assert_eq!(step(&mut state, Event::Scaled(1.5)), [Effect::Scale(1.5), Effect::Redraw]);
    assert_eq!(state.shows(), Shows::Loading { height: Some(1350.0) });
    step(&mut state, drawn());
    assert_eq!(state.shows(), Shows::Page { height: 1350.0 });
    let wheel = Event::Said(PageEvent::Wheel { by: 10.0, notched: true });
    assert_eq!(step(&mut state, wheel), [Effect::Do(Act::Wheel { by: 15.0, notched: true })], "in points");
}

#[test]
fn pictures_allowed_from_the_web_or_no_longer_have_the_page_open_made_again() {
    let mut state = after([prepared(LIGHT)]);
    assert_eq!(step(&mut state, Event::WebTurned), [], "it asks for them as it opens");
    let mut state = after(to_shown());
    assert_eq!(step(&mut state, Event::WebTurned), [Effect::Prepare(LIGHT), Effect::Redraw]);
    assert_eq!(state.shows(), Shows::Drawing, "Ore draws them as they come meanwhile");
}

#[test]
fn what_the_person_does_over_a_page_is_ores_to_answer() {
    let mut state = after(to_shown().into_iter().chain([Event::Scaled(2.0)]));
    let logo = ImageSource::Attached("logo".to_owned());
    for (picture, on) in [(Some(SourceId(0)), Some(logo)), (Some(SourceId(7)), None), (None, None)] {
        let menu = Event::Said(PageEvent::Menu { x: 40.0, y: 10.0, picture });
        assert_eq!(step(&mut state, menu), [Effect::Do(Act::Menu { x: 80.0, y: 20.0, picture: on })]);
    }
    assert_eq!(step(&mut state, Event::Said(PageEvent::Released)), [Effect::Do(Act::Release)]);
    let mut state = after([prepared(LIGHT)]);
    assert_eq!(step(&mut state, Event::Said(PageEvent::Released)), [], "of one not open");
}

#[test]
fn ore_draws_a_page_no_web_view_can_show() {
    for last in [laid(TALLEST + 1.0), Event::Failed] {
        let mut state = after(to_shown());
        assert_eq!(step(&mut state, last), [Effect::Redraw]);
        assert_eq!(state.shows(), Shows::Drawing);
        assert!(!state.needs_view() && state.opened().is_none());
        assert_eq!(step(&mut state, Event::Wanted(DARK)), [], "from then on");
    }
}
