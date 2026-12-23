use ore_core::document::{Color, ColorScheme, SourceId};
use ore_mime::document::Original;

use super::*;

/// A web view in these tests: its name.
type View = &'static str;

const LIGHT: Look = Look { scheme: ColorScheme::Light, paper: Color::WHITE, ink: Color::BLACK, text_size: 14.0 };

fn reading(scheme: ColorScheme, remote: bool) -> Reading {
    Reading { look: Look { scheme, ..LIGHT }, remote }
}

/// A pane 800 points wide at the window's left, read at actual size.
const WIDE: Room = Room { frame: [200.0, 100.0, 800.0, 600.0], scale: 1.0 };

fn page() -> Page {
    Page::new(&Original { styles: String::new(), body: "<body>Hi</body>".to_owned(), sources: Vec::new() }, &LIGHT)
}

fn sources() -> Vec<ImageSource> {
    vec![ImageSource::Attached("logo".to_owned())]
}

/// A page read light without the web, ready to open.
fn ready() -> State<View> {
    let light = reading(ColorScheme::Light, false);
    let (mut state, _) = State::new(light);
    step(&mut state, WIDE, Event::Prepared { reading: light, page: page(), sources: sources() });
    state
}

/// A page opened as the first web view, loading.
fn loading() -> State<View> {
    let mut state = ready();
    step(&mut state, WIDE, Event::Opened { number: 1, view: Ok("first") });
    state
}

fn said(number: u64, event: PageEvent) -> Event<View> {
    Event::Said { number, event }
}

fn measured(needed_width: f32, height: f32) -> PageEvent {
    PageEvent::Measured { needed_width, height }
}

/// The person asking for a menu 10 across and 20 down the page, on `picture`.
fn over(picture: Option<SourceId>) -> PageEvent {
    PageEvent::Menu { x: 10.0, y: 20.0, link: None, picture, selection: String::new() }
}

#[test]
fn a_page_is_made_safe_then_waits_for_its_host_then_opens() {
    let light = reading(ColorScheme::Light, false);
    let (mut state, effects) = State::<View>::new(light);
    assert_eq!(effects, [Effect::Prepare(light)]);
    assert_eq!(state.shows(), Shows::Drawing, "drawn while it is made safe");
    assert!(state.page_to_open().is_none());

    let effects = step(&mut state, WIDE, Event::Prepared { reading: light, page: page(), sources: sources() });
    assert_eq!(effects, [Effect::Redraw], "the reader places its host");
    assert_eq!(state.shows(), Shows::Loading);
    assert_eq!(state.page_to_open(), Some(&page()));

    let effects = step(&mut state, WIDE, Event::Opened { number: 1, view: Ok("first") });
    assert_eq!(effects, [Effect::Zoom(1.0)], "at the person's scale until measured");
    assert_eq!(state.shows(), Shows::Loading, "drawn over its host while it loads");
    assert!(state.page_to_open().is_none(), "opened once");
    let opened = state.opened().expect("opened");
    assert_eq!((opened.view, opened.number, opened.sources.as_slice()), ("first", 1, sources().as_slice()));
}

#[test]
fn a_page_made_safe_for_how_it_was_read_before_is_not_taken() {
    let (light, dark) = (reading(ColorScheme::Light, false), reading(ColorScheme::Dark, false));
    let (mut state, _) = State::<View>::new(light);
    assert_eq!(step(&mut state, WIDE, Event::Wanted(dark)), [Effect::Prepare(dark)]);
    let stale = Event::Prepared { reading: light, page: page(), sources: sources() };
    assert!(step(&mut state, WIDE, stale).is_empty());
    assert_eq!(state.shows(), Shows::Drawing);
    assert!(step(&mut state, WIDE, Event::Wanted(dark)).is_empty(), "already on its way");
}

#[test]
fn a_page_shows_once_measured_and_fits_its_pane() {
    let mut state = loading();
    assert_eq!(step(&mut state, WIDE, said(1, measured(600.0, 2000.0))), [Effect::Redraw]);
    assert_eq!(state.shows(), Shows::Page { height: 2000.0 });

    // A narrow pane shrinks the page as far as it can be read, its height with it.
    let narrow = Room { frame: [200.0, 100.0, 450.0, 600.0], ..WIDE };
    assert_eq!(step(&mut state, narrow, Event::Moved), [Effect::Zoom(0.75), Effect::Redraw]);
    assert_eq!(state.shows(), Shows::Page { height: 1500.0 });
    assert!(step(&mut state, narrow, Event::Moved).is_empty(), "nothing changed");

    // Laid out again at that zoom, the page measures taller.
    assert_eq!(step(&mut state, narrow, said(1, measured(600.0, 2400.0))), [Effect::Redraw]);
    assert_eq!(state.shows(), Shows::Page { height: 1800.0 });
    assert!(step(&mut state, narrow, said(1, measured(600.0, 2400.0))).is_empty());

    // Read larger, in the wide pane again.
    let larger = Room { scale: 1.25, ..WIDE };
    assert_eq!(step(&mut state, larger, Event::Moved), [Effect::Zoom(1.25), Effect::Redraw]);
    assert_eq!(state.shows(), Shows::Page { height: 3000.0 });
}

#[test]
fn a_page_measured_wider_than_its_pane_is_shrunk_as_it_shows() {
    let mut state = loading();
    let narrow = Room { frame: [0.0, 0.0, 540.0, 600.0], ..WIDE };
    assert_eq!(step(&mut state, narrow, said(1, measured(600.0, 1000.0))), [Effect::Zoom(0.9), Effect::Redraw]);
    assert_eq!(state.shows(), Shows::Page { height: 900.0 });
}

#[test]
fn a_page_moved_while_it_loads_keeps_the_persons_scale() {
    let mut state = loading();
    let larger = Room { scale: 1.5, ..WIDE };
    assert_eq!(step(&mut state, larger, Event::Moved), [Effect::Zoom(1.5)], "still drawn: nothing to redraw");
    assert_eq!(state.shows(), Shows::Loading);
}

#[test]
fn links_and_menus_come_from_the_page_open_alone() {
    let mut state = loading();
    step(&mut state, WIDE, said(1, measured(600.0, 1000.0)));
    let href = Href::parse("https://shop.example/order").expect("a link");
    assert_eq!(
        step(&mut state, WIDE, said(1, PageEvent::Link(href.clone()))),
        [Effect::Follow { href: href.clone(), window: ColorScheme::Light }]
    );
    let menu = over(None);
    assert_eq!(step(&mut state, WIDE, said(1, menu.clone())), [Effect::Menu { x: 210.0, y: 120.0, picture: None }]);
    // Shrunk, a point of the page is nearer the pane's corner.
    let narrow = Room { frame: [200.0, 100.0, 450.0, 600.0], ..WIDE };
    step(&mut state, narrow, Event::Moved);
    assert_eq!(step(&mut state, narrow, said(1, menu.clone())), [Effect::Menu { x: 207.5, y: 115.0, picture: None }]);
    // A web view let go of says nothing that counts.
    for event in [PageEvent::Link(href), menu, measured(10.0, 10.0), PageEvent::Gone] {
        assert!(step(&mut state, narrow, said(7, event)).is_empty());
    }
    assert_eq!(state.shows(), Shows::Page { height: 750.0 });
}

#[test]
fn a_menu_over_a_picture_says_which_of_its_pages_it_is() {
    let mut state = loading();
    step(&mut state, WIDE, said(1, measured(600.0, 1000.0)));
    for (id, picture) in [(SourceId(0), Some(ImageSource::Attached("logo".to_owned()))), (SourceId(9), None)] {
        let effects = step(&mut state, WIDE, said(1, over(Some(id))));
        assert_eq!(effects, [Effect::Menu { x: 210.0, y: 120.0, picture }], "{id:?}");
    }
}

#[test]
fn a_page_read_otherwise_is_made_again_and_drawn_meanwhile() {
    let mut state = loading();
    step(&mut state, WIDE, said(1, measured(600.0, 1000.0)));
    let remote = reading(ColorScheme::Light, true);
    assert_eq!(step(&mut state, WIDE, Event::Wanted(remote)), [Effect::Prepare(remote), Effect::Redraw]);
    assert_eq!(state.shows(), Shows::Drawing);
    assert!(state.opened().is_none(), "the web view let go of");
    assert!(step(&mut state, WIDE, said(1, measured(600.0, 1000.0))).is_empty());
    assert!(step(&mut state, WIDE, Event::Wanted(remote)).is_empty());
}

#[test]
fn a_page_that_cant_open_or_whose_process_ends_is_drawn_for_good() {
    let mut state = ready();
    let failed = Error::Failed("no WebView2 runtime".to_owned());
    let effects = step(&mut state, WIDE, Event::Opened { number: 1, view: Err(failed.clone()) });
    assert_eq!(effects, [Effect::Failed(failed), Effect::Redraw]);
    assert_eq!(state.shows(), Shows::Drawing);
    assert!(step(&mut state, WIDE, Event::Wanted(reading(ColorScheme::Dark, false))).is_empty(), "not tried again");

    let mut state = loading();
    step(&mut state, WIDE, said(1, measured(600.0, 1000.0)));
    assert_eq!(step(&mut state, WIDE, said(1, PageEvent::Gone)), [Effect::Redraw]);
    assert_eq!(state.shows(), Shows::Drawing);
    assert!(state.opened().is_none());
    assert!(step(&mut state, WIDE, Event::Moved).is_empty());
}

#[test]
fn only_a_page_ready_opens() {
    let light = reading(ColorScheme::Light, false);
    let (mut state, _) = State::<View>::new(light);
    assert!(step(&mut state, WIDE, Event::Opened { number: 1, view: Ok("early") }).is_empty());
    assert_eq!(state.shows(), Shows::Drawing);
    let mut state = loading();
    assert!(step(&mut state, WIDE, Event::Opened { number: 2, view: Ok("twice") }).is_empty());
    assert_eq!(state.opened().map(|opened| opened.view), Some("first"));
}
