use ore_core::document::{Color, ColorScheme, SourceId};
use ore_mime::document::original;

use super::*;

const LIGHT: Look = Look { scheme: ColorScheme::Light, paper: Color::WHITE, ink: Color::BLACK };
const DARK: Look = Look { scheme: ColorScheme::Dark, paper: Color::BLACK, ink: Color::WHITE };

/// A page made safe for `look`, naming one picture.
fn prepared(look: Look) -> Event<&'static str> {
    let made = original(r#"<img src="cid:logo">"#, look.scheme, &[], ore_webview::picture_address);
    Event::Prepared { look, page: Page::new(&made, &look), sources: made.sources }
}

fn opened(number: u64) -> Event<&'static str> {
    Event::Opened { number, view: "a view", scale: 1.0 }
}

fn said(number: u64, event: PageEvent) -> Event<&'static str> {
    Event::Said { number, event }
}

fn laid(height: f32) -> Event<&'static str> {
    said(1, PageEvent::Laid { height, spills: false })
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
fn a_page_is_made_opened_and_shown_once_laid_out() {
    let (mut state, effects) = State::new(LIGHT);
    assert_eq!((effects, state.shows()), (vec![Effect::Prepare(LIGHT)], Shows::Drawing));
    assert_eq!(step(&mut state, prepared(LIGHT)), [Effect::Redraw]);
    assert_eq!(state.shows(), Shows::Loading);
    assert!(state.page_to_open().is_some());
    assert_eq!(step(&mut state, opened(1)), [Effect::Scale(1.0)]);
    assert_eq!(state.shows(), Shows::Loading, "Ore's until it is laid out");
    assert!(state.page_to_open().is_none(), "opened once");
    assert_eq!(step(&mut state, laid(900.0)), [Effect::PassWheel(true), Effect::Redraw]);
    assert_eq!(state.shows(), Shows::Page { height: 900.0 });
    assert_eq!(step(&mut state, laid(900.0)), [Effect::PassWheel(true)], "nothing to draw again");
}

#[test]
fn a_page_wider_than_its_pane_keeps_the_wheel_to_scroll_across() {
    let mut state = after([prepared(LIGHT), opened(1)]);
    let spilling = said(1, PageEvent::Laid { height: 900.0, spills: true });
    assert_eq!(step(&mut state, spilling), [Effect::PassWheel(false), Effect::Redraw]);
}

#[test]
fn a_page_read_in_another_look_is_made_again() {
    let mut state = after([prepared(LIGHT), opened(1), laid(900.0)]);
    assert_eq!(step(&mut state, Event::Wanted(LIGHT)), []);
    assert_eq!(step(&mut state, Event::Wanted(DARK)), [Effect::Prepare(DARK), Effect::Redraw]);
    assert_eq!(step(&mut state, prepared(LIGHT)), [], "made for the look before");
    assert_eq!(step(&mut state, laid(700.0)), [], "said by the view let go");
    assert_eq!(state.shows(), Shows::Drawing);
    assert_eq!(step(&mut state, prepared(DARK)), [Effect::Redraw]);
}

#[test]
fn a_page_is_as_large_as_the_person_reads() {
    let mut state = after([prepared(LIGHT), opened(1), laid(900.0)]);
    assert_eq!(step(&mut state, Event::Scaled(1.0)), []);
    assert_eq!(step(&mut state, Event::Scaled(1.5)), [Effect::Scale(1.5), Effect::Redraw]);
    assert_eq!(state.shows(), Shows::Page { height: 1350.0 });
    let wheel = said(1, PageEvent::Wheel { by: 10.0, notched: true });
    assert_eq!(step(&mut state, wheel), [Effect::Do(Act::Wheel { by: 15.0, notched: true })], "in points");
}

#[test]
fn pictures_allowed_from_the_web_load_the_page_open_again() {
    let mut state = after([prepared(LIGHT)]);
    assert_eq!(step(&mut state, Event::WebLoads), [], "it asks for them as it opens");
    let mut state = after([prepared(LIGHT), opened(1), laid(900.0)]);
    assert_eq!(step(&mut state, Event::WebLoads), [Effect::Reload]);
    assert_eq!(state.shows(), Shows::Page { height: 900.0 }, "shown meanwhile");
}

#[test]
fn what_the_person_does_over_a_page_is_ores_to_answer() {
    let mut state = after([prepared(LIGHT), opened(1), laid(900.0), Event::Scaled(2.0)]);
    let logo = ImageSource::Attached("logo".to_owned());
    for (picture, on) in [(Some(SourceId(0)), Some(logo)), (Some(SourceId(7)), None), (None, None)] {
        let menu = said(1, PageEvent::Menu { x: 40.0, y: 10.0, picture });
        assert_eq!(step(&mut state, menu), [Effect::Do(Act::Menu { x: 80.0, y: 20.0, picture: on })]);
    }
    assert_eq!(step(&mut state, said(1, PageEvent::Released)), [Effect::Do(Act::Release)]);
    assert_eq!(step(&mut state, said(2, PageEvent::Released)), [], "another view's");
}

#[test]
fn ore_draws_a_page_no_web_view_can_show() {
    let gone = || said(1, PageEvent::Gone);
    for last in [laid(TALLEST + 1.0), gone(), Event::Failed] {
        let mut state = after([prepared(LIGHT), opened(1), laid(900.0)]);
        assert_eq!(step(&mut state, last), [Effect::Redraw]);
        assert_eq!(state.shows(), Shows::Drawing);
        assert_eq!(step(&mut state, Event::Wanted(DARK)), [], "from then on");
    }
}
