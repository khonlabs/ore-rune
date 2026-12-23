use jiff::civil::date;
use ore_calendar::calendar::{AccessRole, Calendar, CalendarId};
use ore_calendar::event::{
    Attachment, Attendee, Conference, EntryKind, EntryPoint, Event, EventId, Person, Reminder, ReminderMethod,
    Reminders, Response,
};
use ore_calendar::store::{CalendarList, EventPage};
use ore_core::Address;
use rune::{Key, KeyEvent, Mods, Runtime};

use super::*;
use crate::tests::{HOLIDAYS, Host, OWN, TEAM, click, element, host, meeting, settle, shown, shows, texts, window};
use crate::{Kind, chips, when};

/// Planning, on the account's own calendar on Wednesday from 11:00: a Google Meet call with a
/// number to dial, a place, guests who answered in each way and a room, notes with an honest link
/// and one that reads as another site's, a file, reminders and its page on Google Calendar. Ploy
/// organizes it.
fn planning() -> Event {
    let guest = |email: &str, name: &str, response: Response| Attendee {
        name: Some(name.to_owned()),
        response,
        ..Attendee::new(email)
    };
    let conference = Conference {
        entry_points: vec![
            EntryPoint {
                kind: EntryKind::Video,
                uri: "https://meet.google.com/abc-defg-hij".to_owned(),
                label: None,
                code: None,
            },
            EntryPoint {
                kind: EntryKind::Phone,
                uri: "tel:+66-2-123-4567".to_owned(),
                label: Some("+66 2 123 4567".to_owned()),
                code: Some("123456".to_owned()),
            },
        ],
        ..Conference::new_google_meet("planning")
    };
    Event {
        location: "Siam Paragon, Bangkok".to_owned(),
        organizer: Some(Person {
            email: Some("ploy@ore.example".to_owned()),
            name: Some("Ploy".to_owned()),
            is_self: false,
        }),
        attendees: vec![
            Attendee { organizer: true, ..guest("ploy@ore.example", "Ploy", Response::Accepted) },
            Attendee { is_self: true, ..guest("nok@ore.example", "Nok", Response::NeedsAction) },
            Attendee { optional: true, ..guest("mika@ore.example", "Mika", Response::Tentative) },
            Attendee { resource: true, ..guest("room@ore.example", "Room 5", Response::Accepted) },
        ],
        conference: Some(conference),
        details: concat!(
            "<p>Agenda in <a href=\"https://docs.example.com/plan\">the plan</a>.</p>",
            "<p>Sign in at <a href=\"https://evil.example/login\">docs.example.com/login</a></p>"
        )
        .to_owned(),
        attachments: vec![Attachment {
            title: "Plan.pdf".to_owned(),
            link: "https://drive.example.com/plan".to_owned(),
            mime_type: None,
            icon: None,
        }],
        reminders: Reminders::Own(vec![
            Reminder::popup(10),
            Reminder { method: ReminderMethod::Email, minutes: 10 },
            Reminder::popup(60),
        ]),
        link: Some("https://calendar.google.com/event?eid=planning".to_owned()),
        ..meeting(OWN, "Planning", "2026-12-09T11:00:00Z", "2026-12-09T12:00:00Z")
    }
}

fn id(calendar: CalendarId, remote: &str) -> EventId {
    EventId { calendar, event: remote.to_owned(), instance: None }
}

/// The calendar in `kind`, Planning among its events.
fn with_planning(kind: Kind) -> Runtime<Host> {
    let mut host = host(kind);
    host.store.apply_events(EventPage { calendar: OWN, events: vec![planning()], removed: Vec::new(), listing: None });
    window(host)
}

/// The key Planning's block has in the week and the day.
fn planning_block() -> String {
    when::event_key_on(&id(OWN, "Planning"), date(2026, 12, 9))
}

fn press_key(rt: &mut Runtime<Host>, key: Key) {
    rt.key(KeyEvent { key, mods: Mods::default() });
    settle(rt);
}

/// Presses the button keyed `key` as the keyboard does, wherever its list is scrolled.
fn press_button(rt: &mut Runtime<Host>, key: &str) {
    let key = key.to_owned();
    rt.update(|_, tx| tx.focus(key.as_str(), true));
    settle(rt);
    press_key(rt, Key::Text(" ".to_owned()));
}

#[test]
fn a_press_on_an_event_hangs_its_details_beside_it() {
    let mut rt = with_planning(Kind::Week);
    assert!(!shown(&rt, KEY));
    click(&mut rt, &planning_block());
    assert_eq!(rt.state.half.browsing().details(), Some(&id(OWN, "Planning")));
    let (block, details) = (element(&rt, &planning_block()).rect, element(&rt, KEY).rect);
    assert!(details[0] >= block[0] + block[2], "on its right: {block:?} {details:?}");
    let window_height = 800.0;
    assert!(details[1] <= block[1] + 0.5, "level with its top, or above it: {block:?} {details:?}");
    assert!(details[1] + details[3] <= window_height, "moved up no further than it takes to fit the window");
    for words in ["Planning", "Wednesday 9 December · 11:00 – 12:00", "Join with Google Meet"] {
        assert!(shows(&rt, words), "{words}: {:?}", texts(&rt));
    }
}

#[test]
fn the_details_say_how_to_join_where_it_is_who_comes_and_when_reminders_come() {
    let mut rt = with_planning(Kind::Week);
    click(&mut rt, &planning_block());
    for words in [
        "meet.google.com/abc-defg-hij",
        "+66 2 123 4567",
        ", PIN 123456",
        "Siam Paragon, Bangkok",
        "3 guests · 1 yes · 1 maybe · 1 awaiting",
        "Ploy",
        "Organizer",
        "Optional",
        "Plan.pdf",
        "nok@ore.example",
        "Organized by Ploy",
        "10 minutes before",
        "1 hour before",
    ] {
        assert!(shows(&rt, words), "{words}: {:?}", texts(&rt));
    }
    assert!(!shows(&rt, "Room 5"), "rooms aren't guests");
    let reminders = texts(&rt).iter().filter(|shown| shown.as_str() == "10 minutes before").count();
    assert_eq!(reminders, 1, "an email and an alert at the same time read the same");
    let notes = element(&rt, &format!("{KEY}-notes"));
    assert_eq!(notes.text.as_deref(), Some("Agenda in the plan.\n\nSign in at docs.example.com/login"));
}

#[test]
fn a_long_guest_list_unfolds_to_everyone_and_folds_again() {
    let mut host = host(Kind::Week);
    let guests =
        (1..=12).map(|n| Attendee { name: Some(format!("Guest {n}")), ..Attendee::new(format!("g{n}@x.example")) });
    let event = Event { attendees: guests.collect(), ..planning() };
    host.store.apply_events(EventPage { calendar: OWN, events: vec![event], removed: Vec::new(), listing: None });
    let mut rt = window(host);
    click(&mut rt, &planning_block());
    assert!(shows(&rt, "Guest 8") && !shows(&rt, "Guest 9"));
    let guest = rt.elements().into_iter().find(|shown| shown.label.as_deref() == Some("Guest 1, Awaiting"));
    assert_eq!(guest.and_then(|guest| guest.help).as_deref(), Some("Guest 1\ng1@x.example"));

    let fold = format!("{KEY}-guests-fold");
    assert!(shows(&rt, "Show 4 More"));
    press_button(&mut rt, &fold);
    assert!(shows(&rt, "Guest 12"), "{:?}", texts(&rt));
    press_button(&mut rt, &fold);
    assert!(!shows(&rt, "Guest 9") && shows(&rt, "Show 4 More"));
}

#[test]
fn escape_closes_the_details_and_the_event_stays_picked() {
    let mut rt = with_planning(Kind::Week);
    click(&mut rt, &planning_block());
    press_key(&mut rt, Key::Escape);
    assert!(!shown(&rt, KEY));
    let browsing = rt.state.half.browsing();
    assert_eq!((browsing.picked(), browsing.details()), (Some(&id(OWN, "Planning")), None));
}

#[test]
fn a_press_on_another_event_shows_its_details_and_one_on_an_empty_hour_lets_go() {
    let mut rt = with_planning(Kind::Week);
    click(&mut rt, &planning_block());
    click(&mut rt, &when::event_key_on(&id(TEAM, "Offsite"), date(2026, 12, 10)));
    assert_eq!(rt.state.half.browsing().details(), Some(&id(TEAM, "Offsite")));
    assert!(shows(&rt, "Offsite") && !shows(&rt, "Join with Google Meet"));
    let (bar, details) =
        (element(&rt, &when::event_key_on(&id(TEAM, "Offsite"), date(2026, 12, 10))).rect, element(&rt, KEY).rect);
    assert!(details[1] >= bar[1] + bar[3], "under a bar across days: {bar:?} {details:?}");

    click(&mut rt, "hours-2026-12-13");
    assert!(!shown(&rt, KEY));
    assert_eq!(rt.state.half.browsing().picked(), None);
}

#[test]
fn a_days_block_hangs_its_details_under_its_first_line() {
    let mut rt = with_planning(Kind::Day);
    rt.update(|host, _| host.half.browsing_mut().go_to(date(2026, 12, 9)));
    settle(&mut rt);
    click(&mut rt, &planning_block());
    let (line, details) = (element(&rt, &chips::title_key(&planning_block())).rect, element(&rt, KEY).rect);
    assert!(details[1] >= line[1] + line[3], "under its title: {line:?} {details:?}");
    assert!((details[0] - line[0]).abs() < 1.0, "from its start");
}

#[test]
fn joining_opens_the_call_and_the_map_shows_the_place() {
    let mut rt = with_planning(Kind::Week);
    click(&mut rt, &planning_block());
    click(&mut rt, &format!("{KEY}-join"));
    click(&mut rt, &format!("{KEY}-map"));
    let opened: Vec<&str> = rt.state.opened.iter().map(Href::as_str).collect();
    assert_eq!(opened[0], "https://meet.google.com/abc-defg-hij");
    assert!(opened[1].ends_with("Siam%20Paragon%2C%20Bangkok"), "{opened:?}");
}

#[test]
fn the_number_to_dial_in_and_a_place_written_as_a_number_call_them() {
    let mut host = host(Kind::Week);
    let planning = Event { location: "tel:+66 2 765 4321".to_owned(), ..planning() };
    host.store.apply_events(EventPage { calendar: OWN, events: vec![planning], removed: Vec::new(), listing: None });
    let mut rt = window(host);
    click(&mut rt, &planning_block());
    press_link(&mut rt, "+66 2 123 4567");
    press_link(&mut rt, "+66 2 765 4321");
    assert_eq!(rt.state.opened.iter().map(Href::as_str).collect::<Vec<_>>(), ["tel:+66-2-123-4567", "tel:+6627654321"]);
}

#[test]
fn a_place_written_as_a_mail_address_writes_to_it() {
    let mut host = host(Kind::Week);
    let planning = Event { location: "mailto:desk@ore.example?subject=Planning".to_owned(), ..planning() };
    host.store.apply_events(EventPage { calendar: OWN, events: vec![planning], removed: Vec::new(), listing: None });
    let mut rt = window(host);
    click(&mut rt, &planning_block());
    press_link(&mut rt, "desk@ore.example");
    assert_eq!(
        rt.state.opened.iter().map(Href::as_str).collect::<Vec<_>>(),
        ["mailto:desk@ore.example?subject=Planning"]
    );
}

#[test]
fn a_place_that_gives_an_address_and_more_shows_both_and_its_address_is_a_link() {
    let mut host = host(Kind::Week);
    let location = "https://zoom.example/j/123 (Room 5, 25th floor)".to_owned();
    let planning = Event { location: location.clone(), ..planning() };
    host.store.apply_events(EventPage { calendar: OWN, events: vec![planning], removed: Vec::new(), listing: None });
    let mut rt = window(host);
    click(&mut rt, &planning_block());
    assert!(shows(&rt, &location), "{:?}", texts(&rt));
    press_link(&mut rt, "https://zoom.example/j/123");
    click(&mut rt, &format!("{KEY}-map"));
    let opened: Vec<&str> = rt.state.opened.iter().map(Href::as_str).collect();
    assert_eq!(opened[0], "https://zoom.example/j/123");
    assert!(opened[1].ends_with("%28Room%205%2C%2025th%20floor%29"), "{opened:?}");
}

#[test]
fn an_address_longer_than_a_line_goes_on_under_itself_wherever_the_details_write_one() {
    let address = format!("https://docs.example.com/{}", "document".repeat(20));
    // The organizer of an event of a shared calendar is the calendar itself.
    let calendar = Person { email: Some(format!("{}@group.example", "c0de".repeat(32))), name: None, is_self: false };
    let planning =
        Event { location: format!("Room 5 {address}"), details: address, organizer: Some(calendar), ..planning() };
    let mut host = host(Kind::Week);
    host.store.apply_events(EventPage { calendar: OWN, events: vec![planning], removed: Vec::new(), listing: None });
    let mut rt = window(host);
    click(&mut rt, &planning_block());
    for part in ["place", "notes", "calendar"] {
        let height = element(&rt, &format!("{KEY}-{part}")).rect[3];
        assert!(height > 80.0, "the {part} on lines enough to show it whole: {height}");
    }
}

/// Presses the link that reads `words`.
fn press_link(rt: &mut Runtime<Host>, words: &str) {
    let link = rt.elements().into_iter().find(|e| e.role == "link" && e.label.as_deref() == Some(words));
    let [x, y, w, h] = link.unwrap_or_else(|| panic!("a link reading {words}")).rect;
    let (x, y) = (x + w / 2.0, y + h / 2.0);
    rt.pointer_move(x, y);
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    settle(rt);
}

#[test]
fn a_link_in_the_notes_that_reads_as_another_site_waits_for_the_persons_word() {
    let mut rt = with_planning(Kind::Week);
    click(&mut rt, &planning_block());
    rt.update(|host, tx| {
        let href = Href::parse("https://evil.example/login").unwrap();
        press(host, &href, ["docs.example.com/login"], tx);
    });
    settle(&mut rt);
    assert!(rt.state.opened.is_empty());
    assert!(shown(&rt, "calendar-link-check-dialog"));
    assert!(rt.state.half.is_asking(), "nothing behind it moves");
    click(&mut rt, "calendar-link-open");
    assert_eq!(rt.state.opened.iter().map(Href::as_str).collect::<Vec<_>>(), ["https://evil.example/login"]);
    assert!(!shown(&rt, "calendar-link-check-dialog"));

    rt.update(|host, tx| {
        let href = Href::parse("https://docs.example.com/plan").unwrap();
        press(host, &href, ["the plan"], tx);
    });
    assert_eq!(rt.state.opened.len(), 2, "an honest link opens at once");
}

#[test]
fn email_guests_writes_to_them_from_the_calendars_account_and_closes_the_details() {
    let mut rt = with_planning(Kind::Week);
    click(&mut rt, &planning_block());
    click(&mut rt, &format!("{KEY}-email"));
    let [written] = rt.state.written.as_slice() else { panic!("one message: {:?}", rt.state.written) };
    let to: Vec<&str> = written.to.iter().map(|address| address.email.as_str()).collect();
    assert_eq!(to, ["ploy@ore.example", "mika@ore.example"], "the guests but the account itself and the room");
    assert_eq!(written.to[0], Address::new("Ploy", "ploy@ore.example"));
    assert_eq!((written.subject.as_str(), written.account), ("Planning", Some(crate::tests::ACCOUNT)));
    assert_eq!(rt.state.half.browsing().details(), None);
}

#[test]
fn going_answers_the_invitation() {
    let mut rt = with_planning(Kind::Week);
    click(&mut rt, &planning_block());
    assert!(shows(&rt, "Going?"));
    pick(&mut rt, "Yes");
    let planning = rt.state.store.event(&id(OWN, "Planning")).unwrap().clone();
    assert_eq!(planning.my_response(), Some(Response::Accepted));
    assert!(shown(&rt, KEY), "the details stay");
}

#[test]
fn an_event_of_ones_own_has_no_answer_to_give_and_one_on_a_calendar_that_can_only_be_read_cant_go() {
    let mut rt = with_planning(Kind::Week);
    rt.update(|host, _| host.half.browsing_mut().open(id(OWN, "Standup")));
    settle(&mut rt);
    assert!(shown(&rt, &format!("{KEY}-delete")));
    assert!(!shown(&rt, &format!("{KEY}-going")), "the person organizes it");

    rt.update(|host, _| host.half.browsing_mut().go_to(date(2027, 1, 1)));
    rt.update(|host, _| host.half.browsing_mut().open(id(HOLIDAYS, "New Year’s Day")));
    settle(&mut rt);
    assert!(shown(&rt, KEY));
    assert!(!shown(&rt, &format!("{KEY}-delete")));
}

/// Presses the segment named `name`.
fn pick(rt: &mut Runtime<Host>, name: &str) {
    let segment = rt.elements().into_iter().find(|e| e.role == "radio" && e.label.as_deref() == Some(name));
    let [x, y, w, h] = segment.unwrap_or_else(|| panic!("a segment named {name}")).rect;
    let (x, y) = (x + w / 2.0, y + h / 2.0);
    rt.pointer_move(x, y);
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    settle(rt);
}

#[test]
fn the_event_opens_on_its_calendars_own_pages() {
    let mut rt = with_planning(Kind::Week);
    click(&mut rt, &planning_block());
    click(&mut rt, &format!("{KEY}-open"));
    assert_eq!(
        rt.state.opened.iter().map(Href::as_str).collect::<Vec<_>>(),
        ["https://calendar.google.com/event?eid=planning"]
    );
}

#[test]
fn an_event_on_a_calendar_showing_only_free_and_busy_times_says_no_more() {
    let mut host = host(Kind::Week);
    let mut busy = planning();
    busy.calendar = HOLIDAYS;
    busy.remote = "Busy".to_owned();
    let calendars = host.store.calendars().into_iter().cloned();
    let calendars = calendars
        .map(|calendar| match calendar.id {
            HOLIDAYS => Calendar { access: AccessRole::FreeBusyReader, ..calendar },
            _ => calendar,
        })
        .collect();
    let list = CalendarList { calendars, removed: Vec::new(), complete: true, token: None };
    host.store.apply_calendar_list(crate::tests::ACCOUNT, list);
    host.store.apply_events(EventPage { calendar: HOLIDAYS, events: vec![busy], removed: Vec::new(), listing: None });
    let mut rt = window(host);
    rt.update(|host, _| host.half.browsing_mut().open(id(HOLIDAYS, "Busy")));
    settle(&mut rt);
    assert!(shown(&rt, KEY));
    assert!(shows(&rt, "Busy"));
    for hidden in ["Planning", "Join with Google Meet", "Siam Paragon, Bangkok", "Plan.pdf"] {
        assert!(!shows(&rt, hidden), "{hidden}");
    }
    for part in ["going", "email", "delete"] {
        assert!(!shown(&rt, &format!("{KEY}-{part}")), "{part}: a calendar of free and busy times alone");
    }
}

#[test]
fn details_of_an_event_the_page_doesnt_draw_dont_show() {
    let mut rt = with_planning(Kind::Week);
    rt.update(|host, _| host.half.browsing_mut().open(id(HOLIDAYS, "New Year’s Day")));
    settle(&mut rt);
    assert!(!shown(&rt, KEY), "New Year's Day is in another week");
}

#[test]
fn leaving_for_the_mail_closes_the_details() {
    let mut rt = with_planning(Kind::Week);
    click(&mut rt, &planning_block());
    rt.update(|host, _| host.half.dismiss());
    settle(&mut rt);
    assert!(!shown(&rt, KEY));
    assert_eq!(rt.state.half.browsing().picked(), Some(&id(OWN, "Planning")));
}

#[test]
fn edit_and_duplicate_open_the_editor_in_place_of_the_details() {
    let mut rt = with_planning(Kind::Week);
    click(&mut rt, &planning_block());
    click(&mut rt, &format!("{KEY}-edit"));
    assert!(!shown(&rt, KEY), "the details close for the editor");
    assert!(rt.state.half.editor.edits(&id(OWN, "Planning")));
    assert!(shown(&rt, "calendar-editor"));

    click(&mut rt, "calendar-editor-cancel");
    click(&mut rt, &planning_block());
    click(&mut rt, &format!("{KEY}-duplicate"));
    let copy = rt.state.half.editor.editor().expect("the copy opens in the editor");
    assert!(copy.draft().is_new());
    assert_eq!(copy.draft().event().title, "Planning");
}

/// Whether the element keyed `key` lies wholly within the hours the grid shows.
fn in_the_hours(rt: &Runtime<Host>, key: &str) -> bool {
    let (hours, block) = (element(rt, "hours").rect, element(rt, key).rect);
    block[1] >= hours[1] - 0.5 && block[1] + block[3] <= hours[1] + hours[3] + 0.5
}

#[test]
fn details_opened_from_elsewhere_bring_their_event_into_view() {
    let mut rt = with_planning(Kind::Week);
    let late = id(OWN, "Late call");
    let block = when::event_key_on(&late, date(2026, 12, 11));
    assert!(!in_the_hours(&rt, &block), "the morning shows, the late call far below it");

    rt.update(|host, _| crate::reveal_event(host, late.clone()));
    settle(&mut rt);
    assert_eq!(rt.state.half.browsing().details(), Some(&late));
    assert!(in_the_hours(&rt, &block), "scrolled down to it, its details beside it");
    assert!(shown(&rt, KEY));
}

#[test]
fn a_press_among_what_a_search_finds_brings_the_event_into_view_on_the_page() {
    let mut rt = with_planning(Kind::Week);
    rt.update(|host, _| host.half.search_for("late"));
    settle(&mut rt);
    let late = id(OWN, "Late call");
    click(&mut rt, &format!("calendar-found-{}", when::event_key(&late)));
    assert!(!rt.state.half.is_searching());
    assert!(in_the_hours(&rt, &when::event_key_on(&late, date(2026, 12, 11))), "the page scrolled to it");
}

#[test]
fn each_events_details_start_at_their_top() {
    let mut rt = with_planning(Kind::Week);
    click(&mut rt, &planning_block());
    let body = format!("{KEY}-body-{}", when::event_key(&id(OWN, "Planning")));
    assert!(shown(&rt, &body), "keyed by their event");
    let standup = id(OWN, "Standup");
    click(&mut rt, &when::event_key_on(&standup, date(2026, 12, 8)));
    assert!(!shown(&rt, &body));
    assert!(shown(&rt, &format!("{KEY}-body-{}", when::event_key(&standup))), "afresh for the next event");
}
