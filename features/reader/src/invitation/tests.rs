use std::sync::Arc;

use jiff::tz::TimeZone;
use jiff::{SignedDuration, Timestamp};
use ore_calendar::invitation::{OnCalendar, Standing};
use ore_calendar::{
    Attendee, CalendarId, Event, EventId, EventTime, Invitation, Method, Occurrence, Person, Recurrence,
};
use ore_core::document::{Block, Text};
use ore_core::{Document, MessageId, Scope, fixture};
use rune::Runtime;

use super::*;
use crate::tests::{Host, reading, settle, texts};

const CARD: &str = "reader-invitation";

/// 10:00 – 11:00 in Bangkok on Tuesday 8 December 2026.
fn tuesday() -> EventTime {
    let start: Timestamp = "2026-12-08T03:00:00Z".parse().unwrap();
    EventTime::timed(start, start + SignedDuration::from_hours(1), Some("Asia/Bangkok"))
}

/// Mika's invitation to the offsite, asking the person to come.
fn offsite() -> Invitation {
    Invitation {
        method: Method::Request,
        uid: "offsite@ore.example".to_owned(),
        instance: None,
        sequence: 0,
        title: "Offsite".to_owned(),
        location: "Riverside Hall".to_owned(),
        details: String::new(),
        time: tuesday(),
        organizer: Some(Person {
            email: Some("mika@ore.example".to_owned()),
            name: Some("Mika Lindqvist".to_owned()),
            is_self: false,
        }),
        attendees: vec![Attendee::new("ploy@ore.example")],
        recurrence: None,
        cancelled: false,
        zone: TimeZone::get("Asia/Bangkok").unwrap(),
        others: 0,
    }
}

/// The offsite on the person's own calendar.
fn on_calendar() -> EventId {
    EventId { calendar: CalendarId(1), event: "offsite".to_owned(), instance: None }
}

fn standing(event: OnCalendar) -> Standing {
    Standing { event, moved: None, clashes: Vec::new() }
}

/// An event of the person's own called `title`, at the offsite's time.
fn clash(title: &str) -> Occurrence {
    let event = Event { title: title.to_owned(), ..Event::new(CalendarId(1), title, tuesday()) };
    Occurrence::new(Arc::new(event), tuesday(), None)
}

/// The newest inbox message open in the reader, read, carrying `invitation` standing as `standing`.
fn carrying(invitation: Invitation, standing: Standing) -> (Runtime<Host>, MessageId) {
    let store = fixture::demo();
    let open = store.messages_in(Scope::AllInboxes)[0];
    let body = Document::new(vec![Block::Paragraph(Text::plain("See you there."))], Vec::new());
    let mut rt = reading(store, Scope::AllInboxes, open, body);
    rt.update(|host, _| {
        host.invitations.insert(open, (invitation, standing));
    });
    settle(&mut rt);
    (rt, open)
}

fn card_key(message: MessageId, part: &str) -> String {
    if part.is_empty() { format!("{CARD}-{}", message.0) } else { format!("{CARD}-{}-{part}", message.0) }
}

fn text_of(rt: &Runtime<Host>, key: &str) -> Option<String> {
    let element = rt.elements().into_iter().find(|element| !element.exiting && element.key.as_deref() == Some(key))?;
    element.text.or_else(|| {
        // A marked line: its words are the text beside the mark.
        rt.elements()
            .into_iter()
            .filter(|inner| !inner.exiting && inner.path.starts_with(&element.path) && inner.path != element.path)
            .find_map(|inner| inner.text)
    })
}

fn shown(rt: &Runtime<Host>, key: &str) -> bool {
    rt.find(key).is_some()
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
fn an_invitation_shows_above_the_message_what_when_where_and_who_organizes_it() {
    let mut invitation = offsite();
    invitation.recurrence = Some(Recurrence { lines: vec!["RRULE:FREQ=WEEKLY;COUNT=4".to_owned()] });
    let (rt, open) = carrying(invitation, standing(OnCalendar::Missing));
    assert_eq!(text_of(&rt, &card_key(open, "headline")).as_deref(), Some("Offsite"));
    let when = text_of(&rt, &card_key(open, "when")).unwrap();
    assert!(when.starts_with("Tuesday 8 December"), "{when}");
    assert!(when.ends_with("10:00 – 11:00 · Weekly on Tuesday, 4 times"), "in the person's zone: {when}");
    assert_eq!(text_of(&rt, &card_key(open, "location")).as_deref(), Some("Riverside Hall"));
    assert_eq!(text_of(&rt, &card_key(open, "organizer")).as_deref(), Some("Organized by Mika Lindqvist"));
    assert!(!shown(&rt, &card_key(open, "clashes")), "it clashes with nothing");

    let top = |key: &str| rt.find(key).unwrap_or_else(|| panic!("{key} is shown")).1;
    assert!(top(&card_key(open, "")) < top(&format!("reader-body-{}", open.0)), "above what the message says");
}

#[test]
fn an_event_moved_since_the_mail_says_when_the_calendar_has_it() {
    let answerable = OnCalendar::Answerable { answer: Response::Accepted, target: on_calendar() };
    let start: Timestamp = "2026-12-09T07:00:00Z".parse().unwrap();
    let wednesday = EventTime::timed(start, start + SignedDuration::from_hours(1), Some("Asia/Bangkok"));
    let moved = Standing { moved: Some(wednesday), ..standing(answerable.clone()) };
    let (rt, open) = carrying(offsite(), moved);
    let when = text_of(&rt, &card_key(open, "when")).unwrap();
    assert!(when.ends_with("10:00 – 11:00"), "what the mail says: {when}");
    let now = text_of(&rt, &card_key(open, "moved")).unwrap();
    assert!(now.starts_with("On your calendar: Wednesday 9 December") && now.ends_with("14:00 – 15:00"), "{now}");

    let (rt, open) = carrying(offsite(), standing(answerable));
    assert!(!shown(&rt, &card_key(open, "moved")));
}

#[test]
fn a_file_of_more_events_says_how_many_more() {
    let (rt, open) = carrying(offsite(), standing(OnCalendar::Missing));
    assert!(!shown(&rt, &card_key(open, "others")));
    let (rt, open) = carrying(Invitation { others: 1, ..offsite() }, standing(OnCalendar::Missing));
    assert_eq!(text_of(&rt, &card_key(open, "others")).as_deref(), Some("1 more event in this file"));
}

#[test]
fn words_longer_than_a_line_go_on_under_themselves() {
    let long = format!("https://meet.ore.example/j/{}", "2468013579".repeat(20));
    let invitation = Invitation { title: long.clone(), location: long, ..offsite() };
    let (rt, open) = carrying(invitation, standing(OnCalendar::Missing));
    let place = |key: &str| rt.elements().into_iter().find(|e| e.key.as_deref() == Some(key)).unwrap();
    let [x, _, width, _] = place(&card_key(open, "")).rect;
    for part in ["headline", "location"] {
        let line = place(&card_key(open, part));
        let words = rt.elements().into_iter().filter(|element| element.path.starts_with(&line.path));
        for inner in words {
            assert!(inner.rect[0] >= x && inner.rect[0] + inner.rect[2] <= x + width, "{part}: {:?}", inner.rect);
        }
        assert!(line.rect[3] >= 32.0, "{part} is on several lines: {:?}", line.rect);
    }
}

#[test]
fn a_message_without_an_invitation_shows_no_card() {
    let (mut rt, open) = carrying(offsite(), standing(OnCalendar::Missing));
    rt.update(|host, _| {
        host.invitations.clear();
    });
    settle(&mut rt);
    assert!(!shown(&rt, &card_key(open, "")));
}

#[test]
fn going_answers_the_invitation_on_the_persons_calendar() {
    let answerable = OnCalendar::Answerable { answer: Response::NeedsAction, target: on_calendar() };
    let (mut rt, open) = carrying(offsite(), standing(answerable));
    assert!(shown(&rt, &card_key(open, "going")));
    assert!(texts(&rt).iter().any(|text| text == "Going?"));
    assert!(!shown(&rt, &card_key(open, "missing")));

    pick(&mut rt, "Maybe");
    assert_eq!(rt.state.answered, [(on_calendar(), Response::Tentative)]);
    pick(&mut rt, "No");
    assert_eq!(rt.state.answered.last(), Some(&(on_calendar(), Response::Declined)));
}

#[test]
fn an_invitation_not_on_the_calendar_says_so_and_one_the_person_may_not_answer_offers_nothing() {
    let (mut rt, open) = carrying(offsite(), standing(OnCalendar::Missing));
    assert_eq!(text_of(&rt, &card_key(open, "missing")).as_deref(), Some("Not on your calendar"));
    assert!(!shown(&rt, &card_key(open, "going")));

    rt.update(|host, _| {
        host.invitations.get_mut(&open).unwrap().1 = standing(OnCalendar::Held(on_calendar()));
    });
    settle(&mut rt);
    assert!(shown(&rt, &card_key(open, "")));
    assert!(!shown(&rt, &card_key(open, "missing")));
    assert!(!shown(&rt, &card_key(open, "going")));
}

#[test]
fn a_cancelled_invitation_says_so_and_asks_nothing() {
    let mut invitation = offsite();
    invitation.method = Method::Cancel;
    invitation.cancelled = true;
    let answerable = OnCalendar::Answerable { answer: Response::Accepted, target: on_calendar() };
    let (rt, open) = carrying(invitation, standing(answerable));
    assert_eq!(text_of(&rt, &card_key(open, "headline")).as_deref(), Some("Cancelled: Offsite"));
    assert!(!shown(&rt, &card_key(open, "going")), "there is nothing to go to");
    assert!(!shown(&rt, &card_key(open, "missing")));
}

#[test]
fn a_guests_answer_names_them_and_tells_no_organizer_or_clashes() {
    let mut invitation = offsite();
    invitation.method = Method::Reply;
    let mut nok = Attendee::new("nok@ore.example");
    nok.name = Some("Nok Chaiyo".to_owned());
    nok.response = Response::Declined;
    invitation.attendees = vec![nok];
    let mut held = standing(OnCalendar::Held(on_calendar()));
    held.clashes = vec![clash("Standup")];
    let (rt, open) = carrying(invitation, held);
    assert_eq!(text_of(&rt, &card_key(open, "headline")).as_deref(), Some("Nok Chaiyo declined: Offsite"));
    assert!(!shown(&rt, &card_key(open, "organizer")), "the organizer is the one reading it");
    assert!(!shown(&rt, &card_key(open, "clashes")));
    assert!(!shown(&rt, &card_key(open, "going")));
}

#[test]
fn clashes_name_the_persons_events_and_count_those_past_the_first_few() {
    let mut few = standing(OnCalendar::Missing);
    few.clashes = vec![clash("Standup"), clash("")];
    let (rt, open) = carrying(offsite(), few);
    assert_eq!(text_of(&rt, &card_key(open, "clashes")).as_deref(), Some("Clashes with Standup and (No title)"));

    let mut many = standing(OnCalendar::Missing);
    many.clashes = ["Standup", "Lunch", "1:1", "Review", "Demo"].map(clash).to_vec();
    let (rt, open) = carrying(offsite(), many);
    assert_eq!(text_of(&rt, &card_key(open, "clashes")).as_deref(), Some("Clashes with Standup, Lunch and 3 more"));
}

#[test]
fn headlines_say_what_the_invitation_tells_of_its_event() {
    let mut invitation = offsite();
    assert_eq!(headline_words(&invitation), "Offsite");
    invitation.title = "  ".to_owned();
    assert_eq!(headline_words(&invitation), "(No title)");
    invitation.title = "Offsite".to_owned();
    invitation.cancelled = true;
    assert_eq!(headline_words(&invitation), "Cancelled: Offsite", "an event that says it's cancelled");
    invitation.cancelled = false;
    invitation.method = Method::Reply;
    invitation.attendees[0].response = Response::Accepted;
    assert_eq!(headline_words(&invitation), "ploy@ore.example accepted: Offsite", "a guest without a name");
    invitation.attendees[0].response = Response::Tentative;
    assert_eq!(headline_words(&invitation), "ploy@ore.example might come: Offsite");
    invitation.attendees[0].response = Response::NeedsAction;
    assert_eq!(headline_words(&invitation), "Offsite");
    invitation.method = Method::Counter;
    assert_eq!(headline_words(&invitation), "ploy@ore.example proposes another time: Offsite");
    let mika = Attendee { organizer: true, ..Attendee::new("mika@ore.example") };
    invitation.attendees.insert(0, mika);
    assert_eq!(headline_words(&invitation), "ploy@ore.example proposes another time: Offsite", "not who it goes to");
    invitation.method = Method::DeclineCounter;
    assert_eq!(headline_words(&invitation), "New time declined: Offsite");
}
