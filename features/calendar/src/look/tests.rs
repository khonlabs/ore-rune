use jiff::civil::date;
use ore_calendar::calendar::{AccessRole, CalendarId};
use ore_calendar::event::KindDetails;
use ore_calendar::store::{CalendarList, EventPage};
use ore_calendar::time::Window;
use ore_ui::{Contrast, Theme};

use super::*;
use crate::tests::{ACCOUNT, OWN, invited, meeting, now, store};

/// The event titled `title` in December 2026 and January 2027.
fn occurrence(store: &CalendarStore, title: &str) -> Occurrence {
    let window = Window::days(date(2026, 12, 1), date(2027, 1, 31), &TimeZone::UTC);
    let occurrences = store.occurrences(window, &TimeZone::UTC);
    occurrences.into_iter().find(|occurrence| occurrence.event.title == title).expect("the store has it")
}

fn look(store: &CalendarStore, title: &str, picked: bool) -> Look {
    look_at(store, title, picked, Contrast::Standard)
}

/// The event titled `title` as it looks on a dark window drawn at `contrast`.
fn look_at(store: &CalendarStore, title: &str, picked: bool, contrast: Contrast) -> Look {
    Look::new(
        &occurrence(store, title),
        store,
        &TimeZone::UTC,
        Some(now()),
        picked,
        Theme::ore().scheme(true, contrast),
    )
}

/// `store` with `event` on the calendar it names.
fn with(mut store: CalendarStore, event: Event) -> CalendarStore {
    let calendar = event.calendar;
    store.apply_events(EventPage { calendar, events: vec![event], removed: Vec::new(), listing: None });
    store
}

/// A colour's sRGB channels, as a person sees them.
fn encoded(color: Color) -> [f32; 3] {
    [srgb_encode(color.r), srgb_encode(color.g), srgb_encode(color.b)]
}

fn assert_near(color: Color, expected: Color) {
    let (shown, wanted) = (encoded(color), encoded(expected));
    assert!(shown.iter().zip(wanted).all(|(a, b)| (a - b).abs() < 0.003), "{shown:?} ≠ {wanted:?}");
}

#[test]
fn the_answer_shows_as_the_person_gave_it() {
    let event = |response| invited(meeting(OWN, "Lunch", "2026-12-10T12:00:00Z", "2026-12-10T13:00:00Z"), response);
    assert_eq!(Answer::of(&event(Response::Accepted)), Answer::Confirmed);
    assert_eq!(Answer::of(&event(Response::NeedsAction)), Answer::Awaiting);
    assert_eq!(Answer::of(&event(Response::Tentative)), Answer::Maybe);
    assert_eq!(Answer::of(&event(Response::Declined)), Answer::Declined);

    let own = meeting(OWN, "Focus", "2026-12-10T12:00:00Z", "2026-12-10T13:00:00Z");
    assert_eq!(Answer::of(&own), Answer::Confirmed, "the person's own event");
    let tentative = Event { status: Status::Tentative, ..own };
    assert_eq!(Answer::of(&tentative), Answer::Maybe, "marked tentative by its organizer");
}

#[test]
fn an_event_without_a_title_says_so_and_one_whose_details_are_hidden_is_busy() {
    let store = with(
        store(),
        Event { title: "  ".to_owned(), ..meeting(OWN, "blank", "2026-12-10T08:00:00Z", "2026-12-10T09:00:00Z") },
    );
    assert_eq!(look(&store, "  ", false).title, "(No title)");

    let mut store = store;
    let busy = Calendar { access: AccessRole::FreeBusyReader, ..Calendar::new(CalendarId(0), ACCOUNT, "ploy", "Ploy") };
    store.apply_calendar_list(
        ACCOUNT,
        CalendarList { calendars: vec![busy], removed: Vec::new(), complete: false, token: None },
    );
    let ploy = store.calendar_named(ACCOUNT, "ploy").unwrap().id;
    let store = with(store, meeting(ploy, "Doctor", "2026-12-10T10:00:00Z", "2026-12-10T11:00:00Z"));
    assert_eq!(look(&store, "Doctor", false).title, "Busy");
}

#[test]
fn past_and_declined_events_step_back_unless_picked() {
    let store = store();
    let standup = look(&store, "Standup", false);
    assert!(standup.past, "Tuesday's");
    assert_eq!(standup.opacity(), 0.6);
    assert_eq!(look(&store, "Standup", true).opacity(), 1.0);

    let late = look(&store, "Late call", false);
    assert!(!late.past);
    assert_eq!(late.opacity(), 1.0);

    let bright = Look::new(
        &occurrence(&store, "Standup"),
        &store,
        &TimeZone::UTC,
        None,
        false,
        Theme::ore().scheme(true, Contrast::Standard),
    );
    assert!(!bright.past, "past events kept bright, as the person chose");
    assert_eq!(bright.opacity(), 1.0);

    let declined = look(&store, "Design review", false);
    assert_eq!(declined.answer, Answer::Declined);
    assert_eq!(declined.opacity(), 0.5);
    assert_eq!(look(&store, "Design review", true).opacity(), 1.0);
}

#[test]
fn where_the_system_asks_for_more_contrast_nothing_steps_back() {
    let store = store();
    for title in ["Standup", "Design review"] {
        assert_eq!(look_at(&store, title, false, Contrast::Increased).opacity(), 1.0, "{title}");
    }
}

#[test]
fn an_event_has_an_edge_once_it_is_on_the_calendar_and_unanswered_ones_are_written_in_their_tint() {
    let theme = Theme::ore();
    let kit = &theme.scheme(false, Contrast::Standard).kit;
    let answered = |answer| Look { answer, ..look(&store(), "Late call", false) };
    for (answer, edge) in
        [(Answer::Confirmed, true), (Answer::Maybe, true), (Answer::Awaiting, false), (Answer::Declined, false)]
    {
        assert_eq!(answered(answer).has_edge(), edge, "{answer:?}");
    }
    let awaiting = answered(Answer::Awaiting);
    assert_eq!(awaiting.ink(kit), awaiting.tint);
    assert_eq!(answered(Answer::Confirmed).ink(kit), kit.c.text_base);
}

#[test]
fn an_event_takes_its_own_colour_else_its_calendars() {
    let store = with(
        store(),
        Event { color: Some("11".to_owned()), ..meeting(OWN, "Red", "2026-12-10T08:00:00Z", "2026-12-10T09:00:00Z") },
    );
    assert_near(look(&store, "Red", false).tint, srgb(0xDC2127));
    assert_near(look(&store, "Late call", false).tint, srgb(0x9FE1E7));
    assert_near(look(&store, "Offsite", false).tint, srgb(0x7BD148));

    let unknown =
        Event { color: Some("99".to_owned()), ..meeting(OWN, "Odd", "2026-12-10T08:00:00Z", "2026-12-10T09:00:00Z") };
    // A colour the palette lacks is its calendar's.
    assert_near(tint(&unknown, &store, true), srgb(0x9FE1E7));
}

#[test]
fn a_calendar_without_a_colour_is_googles_blue() {
    let plain = Calendar::new(CalendarId(9), ACCOUNT, "plain", "Plain");
    assert_near(calendar_tint(&plain, true), srgb(DEFAULT_BLUE));
}

#[test]
fn pastels_are_deepened_on_a_light_window_and_kept_on_a_dark_one() {
    let pastel = srgb(0x9FE1E7);
    assert_eq!(shown(pastel, true), pastel);
    let (hue, saturation, brightness) = hsb(encoded(shown(pastel, false)));
    let (pastel_hue, _, _) = hsb(encoded(pastel));
    assert!((hue - pastel_hue).abs() < 0.01, "the same hue");
    assert!(saturation >= 0.55 - 0.01 && brightness <= 0.78 + 0.01, "{saturation} {brightness}");

    let deep = srgb(0x1B5E20);
    assert_near(shown(deep, false), deep);
}

#[test]
fn hue_saturation_and_brightness_turn_back_into_the_colour() {
    for color in [[0.62, 0.88, 0.91], [0.86, 0.13, 0.15], [0.2, 0.2, 0.2], [0.0, 0.0, 0.0], [1.0, 1.0, 1.0]] {
        let (hue, saturation, brightness) = hsb(color);
        let back = rgb(hue, saturation, brightness);
        assert!(back.iter().zip(color).all(|(a, b)| (a - b).abs() < 1e-5), "{color:?} → {back:?}");
    }
}

#[test]
fn a_tint_over_the_page_is_one_opaque_colour_between_them() {
    let page = srgb(0xFFFFFF);
    let tint = srgb(0x9FE1E7);
    assert_near(over(page, tint, 0.0), page);
    assert_near(over(page, tint, 1.0), tint);
    let between = encoded(over(page, tint, 0.5));
    assert!((between[0] - (1.0 + 0x9F as f32 / 255.0) / 2.0).abs() < 0.003, "blended as a person sees colours");
    assert_eq!(over(page, tint.alpha(0.3), FILL).a, 1.0);
}

#[test]
fn kinds_with_marks_of_their_own_carry_them() {
    assert!(std::ptr::eq(symbol(&Kind::OutOfOffice(KindDetails::default())).unwrap(), &icons::AWAY));
    assert!(std::ptr::eq(symbol(&Kind::FocusTime(KindDetails::default())).unwrap(), &icons::FOCUS));
    assert!(std::ptr::eq(symbol(&Kind::Birthday).unwrap(), &icons::BIRTHDAY));
    assert!(symbol(&Kind::Standard).is_none());
    assert!(symbol(&Kind::FromMail).is_none());
}

#[test]
fn the_stripes_cover_half_the_tile_and_run_on_into_the_next() {
    let side = 16;
    let alpha = |x: u32, y: u32| u32::from(stripe_alpha(x % side, y % side, side));
    let covered: u32 = (0..side).flat_map(|y| (0..side).map(move |x| alpha(x, y))).sum();
    let half = 255 * side * side / 2;
    assert!(covered.abs_diff(half) <= 255 * side / 4, "{covered} of {}", 2 * half);
    for y in 0..side {
        for x in 0..side {
            assert_eq!(alpha(x, y), alpha(x + 1, y + side - 1), "a band goes on diagonally across ({x}, {y})");
        }
    }
}
