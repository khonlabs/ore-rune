use ore_calendar::event::EntryKind;
use ore_calendar::notes;
use ore_calendar::time::zone_named;

use super::*;
use crate::tests::at;

fn bangkok() -> TimeZone {
    zone_named("Asia/Bangkok").unwrap()
}

#[test]
fn an_event_names_its_own_zone_only_when_its_clock_reads_differently() {
    let start = at("2026-12-08T02:00:00Z");
    let in_tokyo = EventTime::timed(start, at("2026-12-08T03:00:00Z"), Some("Asia/Tokyo"));
    assert_eq!(own_zone(&in_tokyo, start, &bangkok()).as_deref(), Some("Tokyo"));

    let in_jakarta = EventTime::timed(start, at("2026-12-08T03:00:00Z"), Some("Asia/Jakarta"));
    assert_eq!(own_zone(&in_jakarta, start, &bangkok()), None, "Jakarta keeps Bangkok's clock");

    let floating = EventTime::timed(start, at("2026-12-08T03:00:00Z"), None);
    assert_eq!(own_zone(&floating, start, &bangkok()), None);
}

#[test]
fn a_call_is_joined_by_its_service_name_and_shown_as_an_address_bar_shows_it() {
    assert_eq!(join(&Conference::new_google_meet("r")), "Join with Google Meet");
    assert_eq!(join(&Conference { solution_name: Some("  ".to_owned()), ..Conference::default() }), "Join Video Call");

    let link = Href::parse("https://meet.google.com/abc-defg-hij/").unwrap();
    assert_eq!(call_address(&link), "meet.google.com/abc-defg-hij");
}

#[test]
fn a_place_written_as_a_link_reads_as_its_address() {
    assert_eq!(address("tel:+66 2 123 4567"), "+66 2 123 4567");
    assert_eq!(address("mailto:desk@ore.example?subject=Planning"), "desk@ore.example");
}

#[test]
fn a_phone_way_in_says_its_number_and_pin() {
    let entry = |label: Option<&str>, code: Option<&str>| EntryPoint {
        kind: EntryKind::Phone,
        uri: "tel:+66-2-123-4567".to_owned(),
        label: label.map(str::to_owned),
        code: code.map(str::to_owned),
    };
    assert_eq!(phone(&entry(Some("+66 2 123 4567"), Some("123456"))), "+66 2 123 4567, PIN 123456");
    assert_eq!(phone(&entry(None, None)), "+66-2-123-4567", "the number from its address");
    assert_eq!(phone(&entry(Some(" "), Some(""))), "+66-2-123-4567");
    assert_eq!(phone_number(&entry(Some("+66 2 123 4567"), Some("123456"))), "+66 2 123 4567");
    assert_eq!(pin(&entry(None, Some(" 123 456# "))).as_deref(), Some("PIN 123 456#"));
    assert_eq!(pin(&entry(None, None)), None);
}

#[test]
fn guests_are_counted_with_whom_they_bring_and_their_answers_summed_up() {
    let guest = |response: Response, bringing: u32| Attendee {
        response,
        additional_guests: bringing,
        ..Attendee::new("someone@example.com")
    };
    let people = [
        guest(Response::Accepted, 0),
        guest(Response::Accepted, 2),
        guest(Response::Tentative, 0),
        guest(Response::NeedsAction, 0),
    ];
    let people: Vec<&Attendee> = people.iter().collect();
    assert_eq!(guests(&people), "6 guests · 2 yes · 1 maybe · 1 awaiting");
    assert_eq!(guests(&people[..1]), "1 guest · 1 yes");
    assert_eq!(answer(Response::Declined), "Not going");
}

#[test]
fn a_reminder_says_how_long_before_in_the_largest_whole_units() {
    assert_eq!(reminder(0, false), "At the start");
    assert_eq!(reminder(1, false), "1 minute before");
    assert_eq!(reminder(10, false), "10 minutes before");
    assert_eq!(reminder(60, false), "1 hour before");
    assert_eq!(reminder(90, false), "1 hour 30 minutes before");
    assert_eq!(reminder(24 * 60, false), "1 day before");
    assert_eq!(reminder(3 * 24 * 60, false), "3 days before");
    assert_eq!(reminder(14 * 24 * 60, false), "2 weeks before");
    assert_eq!(reminder(25 * 60, false), "25 hours before");
}

#[test]
fn an_all_day_reminder_says_its_day_and_time() {
    assert_eq!(reminder(0, true), "On the day at 00:00");
    assert_eq!(reminder(15 * 60, true), "1 day before at 09:00");
    assert_eq!(reminder(6 * 24 * 60 + 15 * 60, true), "1 week before at 09:00");
    assert_eq!(reminder(2 * 24 * 60, true), "2 days before at 00:00");
}

#[test]
fn a_place_maps_to_a_search_with_its_words_escaped() {
    let map = map_of("Siam Paragon, Bangkok & more").unwrap();
    assert!(map.as_str().ends_with("Siam%20Paragon%2C%20Bangkok%20%26%20more"), "{}", map.as_str());
    let thai = map_of("สยาม").unwrap();
    assert!(thai.as_str().ends_with("%E0%B8%AA%E0%B8%A2%E0%B8%B2%E0%B8%A1"), "{}", thai.as_str());
}

#[test]
fn a_place_is_looked_for_by_its_words_not_by_the_addresses_among_them() {
    let looked_for = |place: &str| to_look_for(&notes::linked(place));
    assert_eq!(looked_for("Johnson & Johnson, Bangkok"), "Johnson & Johnson, Bangkok");
    assert_eq!(looked_for("Room 5 – https://x.example/j/1"), "Room 5");
    assert_eq!(looked_for("https://x.example/j/1 (ชั้น 25 อาคารสยามทาวเวอร์)"), "(ชั้น 25 อาคารสยามทาวเวอร์)");
    assert_eq!(looked_for("https://x.example/j/1, https://x.example/j/2"), "");
    assert_eq!(map_of(""), None, "nowhere to show");
}
