use jiff::Timestamp;
use ore_core::AccountId;

use super::Permissions;
use crate::calendar::{AccessRole, Calendar, CalendarId};
use crate::event::{Attendee, Event, GuestPermissions, Kind, Person};
use crate::time::EventTime;

fn calendar(access: AccessRole) -> Calendar {
    Calendar { access, ..Calendar::new(CalendarId(1), AccountId(1), "work", "Work") }
}

fn own_event() -> Event {
    let start: Timestamp = "2026-12-07T09:00:00Z".parse().unwrap();
    Event::new(CalendarId(1), "e", EventTime::timed(start, start, None))
}

fn invitation(guests: GuestPermissions) -> Event {
    Event {
        organizer: Some(Person { email: Some("ploy@example.com".to_owned()), ..Person::default() }),
        attendees: vec![Attendee { is_self: true, ..Attendee::new("me@example.com") }],
        guest_permissions: guests,
        ..own_event()
    }
}

#[test]
fn the_organizer_on_a_calendar_it_writes_may_do_everything() {
    let all = Permissions::of(&own_event(), &calendar(AccessRole::Owner));
    assert_eq!(
        all,
        Permissions {
            edit_details: true,
            invite_guests: true,
            manage_guests: true,
            change_guest_permissions: true,
            delete: true,
            respond: false,
            change_own_settings: true,
            move_to_another_calendar: true,
            see_details: true,
        }
    );
}

#[test]
fn a_guest_answers_and_does_what_the_organizer_allows() {
    let guest = Permissions::of(&invitation(GuestPermissions::default()), &calendar(AccessRole::Owner));
    assert!(guest.respond && guest.invite_guests && guest.delete && guest.change_own_settings);
    assert!(!guest.edit_details && !guest.manage_guests && !guest.change_guest_permissions);
    assert!(!guest.move_to_another_calendar);
    let trusted = GuestPermissions { can_modify: true, ..GuestPermissions::default() };
    assert!(Permissions::of(&invitation(trusted), &calendar(AccessRole::Writer)).edit_details);
    let closed = GuestPermissions { can_invite_others: false, ..GuestPermissions::default() };
    assert!(!Permissions::of(&invitation(closed), &calendar(AccessRole::Writer)).invite_guests);
}

#[test]
fn a_calendar_read_only_a_partial_guest_list_or_a_special_kind_limits_what_may_change() {
    let reader = Permissions::of(&own_event(), &calendar(AccessRole::Reader));
    assert_eq!(reader, Permissions { see_details: true, ..Permissions::default() });
    let busy_only = Permissions::of(&own_event(), &calendar(AccessRole::FreeBusyReader));
    assert_eq!(busy_only, Permissions::default());
    let partial = Event { attendees_omitted: true, ..own_event() };
    let partial = Permissions::of(&partial, &calendar(AccessRole::Owner));
    assert!(partial.edit_details && !partial.invite_guests && !partial.manage_guests);
    let birthday = Permissions::of(&Event { kind: Kind::Birthday, ..own_event() }, &calendar(AccessRole::Owner));
    assert!(!birthday.delete && !birthday.edit_details && birthday.change_own_settings);
    let locked = Permissions::of(&Event { locked: true, ..own_event() }, &calendar(AccessRole::Owner));
    assert!(!locked.edit_details && !locked.move_to_another_calendar && locked.delete);
    let private = Permissions::of(&Event { private_copy: true, ..own_event() }, &calendar(AccessRole::Owner));
    assert!(private.edit_details && !private.move_to_another_calendar);
}
