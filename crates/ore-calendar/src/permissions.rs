//! What the person may do with an event on a calendar, by Google Calendar's rules: the calendar's
//! access, whether this copy is the organizer's, what the organizer lets guests do, and what the
//! event's kind allows.

use crate::calendar::{AccessRole, Calendar};
use crate::event::{Event, Kind};

/// What may be done with one event.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct Permissions {
    /// Its title, place, notes, time, repeat and guests.
    pub edit_details: bool,
    /// Guests may be added, when the whole guest list is known.
    pub invite_guests: bool,
    /// Guests may be removed and made optional.
    pub manage_guests: bool,
    /// Who may change the event, invite others and see the guest list.
    pub change_guest_permissions: bool,
    pub delete: bool,
    /// The calendar was invited and may answer.
    pub respond: bool,
    /// Its reminders and colour, which are this copy's own.
    pub change_own_settings: bool,
    /// It may go to another of the account's calendars.
    pub move_to_another_calendar: bool,
    /// More than its busy time can be read.
    pub see_details: bool,
}

impl Permissions {
    pub fn of(event: &Event, calendar: &Calendar) -> Self {
        let writable = calendar.is_writable();
        let organizer = event.is_organizer();
        // Kinds a calendar makes for its own features change only in its own ways.
        let ordinary = event.kind == Kind::Standard;
        let editable = writable && !event.locked && ordinary && (organizer || event.guest_permissions.can_modify);
        // Changing the guests sends the whole list back, which a list sent only in part can't be.
        let whole_guest_list = !event.attendees_omitted;
        let guest_may_invite = writable && !organizer && ordinary && event.guest_permissions.can_invite_others;
        Self {
            edit_details: editable,
            invite_guests: whole_guest_list && (editable || guest_may_invite),
            manage_guests: whole_guest_list && editable,
            change_guest_permissions: writable && organizer && ordinary && !event.locked,
            delete: writable && event.kind != Kind::Birthday,
            respond: writable && !organizer && event.self_attendee().is_some(),
            change_own_settings: writable,
            move_to_another_calendar: writable && organizer && ordinary && !event.private_copy && !event.locked,
            see_details: calendar.access >= AccessRole::Reader,
        }
    }
}

#[cfg(test)]
mod tests;
