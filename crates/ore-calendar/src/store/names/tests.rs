use jiff::Timestamp;

use super::*;
use crate::calendar::CalendarId;
use crate::event::{Attendee, Person};
use crate::time::EventTime;

/// An hour in Bangkok organized by Nok, with Kris.
fn meeting(remote: &str) -> Event {
    let time = EventTime::timed(Timestamp::UNIX_EPOCH, Timestamp::UNIX_EPOCH, Some("Asia/Bangkok"));
    let nok = Person { email: Some("nok@ore.example".into()), name: Some("Nok".into()), is_self: true };
    let guests = vec![Attendee { name: Some("Kris".into()), ..Attendee::new("kris@ore.example") }];
    Event { organizer: Some(nok), attendees: guests, ..Event::new(CalendarId(1), remote, time) }
}

fn zone(event: &Event) -> &Arc<str> {
    let EventTime::Timed { zone: Some(zone), .. } = &event.time else { panic!("no zone") };
    zone
}

#[test]
fn what_two_events_say_alike_is_kept_once() {
    let (mut names, mut first, mut second) = (Names::default(), meeting("first"), meeting("second"));
    let said = second.clone();
    names.share(&mut first);
    names.share(&mut second);
    assert_eq!(second, said, "it says what it said");
    assert!(Arc::ptr_eq(zone(&first), zone(&second)));
    assert!(Arc::ptr_eq(&first.attendees[0].email, &second.attendees[0].email));
    let organizer = |event: &Event| event.organizer.as_ref().and_then(|organizer| organizer.name.clone());
    assert!(Arc::ptr_eq(&organizer(&first).unwrap(), &organizer(&second).unwrap()));
}

#[test]
fn a_name_no_event_says_any_more_is_forgotten() {
    let (mut names, mut kept, mut gone) = (Names::default(), meeting("kept"), meeting("gone"));
    gone.attendees[0].email = "ploy@ore.example".into();
    names.share(&mut kept);
    names.share(&mut gone);
    drop(gone);
    names.forget_unsaid();
    assert!(!names.0.contains("ploy@ore.example"));
    assert!(names.0.contains("kris@ore.example"));
}
