//! Who the event is with, as the editor changes it: guests typed in, taken off, made optional.

use std::fmt;

use ore_core::{Address, Typed, is_envelope_path, parse_typed};

use super::{Draft, add_organizer};
use crate::event::{Attendee, Conference, new_event_id};
use crate::store::CalendarStore;

/// Why guests typed in can't be invited.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum GuestError {
    /// Something typed isn't an email address, as written.
    NotAnAddress(String),
}

impl fmt::Display for GuestError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NotAnAddress(typed) => write!(f, "“{typed}” isn’t an email address."),
        }
    }
}

impl std::error::Error for GuestError {}

/// The guests `typed` names: addresses separated by commas, semicolons or spaces, each bare or with
/// a name (`Ploy Srisuk <ploy@example.com>`). Every one must be an address, or none is taken.
pub fn read_guests(typed: &str) -> Result<Vec<Address>, GuestError> {
    let mut guests = Vec::new();
    for entry in parse_typed(typed) {
        match entry {
            // A name names one address, whatever space it has.
            Typed::Address(address) if !address.name.is_empty() => guests.push(checked(address)?),
            // Bare addresses, maybe several a space apart, or words that are none.
            Typed::Address(Address { email: text, .. }) | Typed::Unreadable(text) => {
                for word in text.split_whitespace() {
                    guests.push(checked(Address::email(word))?);
                }
            }
        }
    }
    Ok(guests)
}

/// `address`, when it is one a calendar can invite: a local part, one `@` and a domain with a dot
/// inside it, and nothing that would break the line it is written on.
fn checked(address: Address) -> Result<Address, GuestError> {
    let readable = address.email.split_once('@').is_some_and(|(local, domain)| {
        !local.is_empty()
            && !domain.contains('@')
            && domain.contains('.')
            && !domain.starts_with('.')
            && !domain.ends_with('.')
    });
    match readable && is_envelope_path(&address.email) {
        true => Ok(address),
        false => Err(GuestError::NotAnAddress(address.email)),
    }
}

impl Draft {
    /// The guests listed, rooms among them; the person themselves left out.
    pub fn guests(&self) -> impl Iterator<Item = &Attendee> {
        self.event.attendees.iter().filter(|attendee| !attendee.is_self)
    }

    /// Whether guests can be typed in: on an ordinary event whose guests the person may add to.
    pub fn takes_guests(&self, store: &CalendarStore) -> bool {
        self.event.kind == crate::event::Kind::Standard && self.permissions(store).invite_guests
    }

    /// Invites the guests `typed` names ([`read_guests`]), each once, never the organizer. The
    /// person joins the list with the first guest; a new event gets the call its account adds to
    /// events made with guests. `random` draws the id that call is asked for under.
    pub fn invite(
        &mut self,
        typed: &str,
        store: &CalendarStore,
        random: &mut impl FnMut() -> u128,
    ) -> Result<(), GuestError> {
        let typed = read_guests(typed)?;
        let Some(calendar) = self.calendar(store) else { return Ok(()) };
        let organizer = self.event.organizer.as_ref().and_then(|organizer| organizer.email.clone());
        let had_guests = self.guests().next().is_some();
        for address in typed {
            let listed = self.event.attendees.iter().any(|attendee| attendee.is(&address.email));
            if listed || organizer.as_deref().is_some_and(|email| address.is(email)) {
                continue;
            }
            let name = (!address.name.is_empty()).then_some(address.name);
            self.event.attendees.push(Attendee { name, ..Attendee::new(address.email) });
        }
        add_organizer(&mut self.event.attendees, calendar);
        let adds_call = store.settings(calendar.account).adds_calls && calendar.can_add_google_meet();
        if self.is_new()
            && !had_guests
            && self.guests().next().is_some()
            && adds_call
            && self.event.conference.is_none()
        {
            self.event.conference = Some(Conference::new_google_meet(new_event_id(random())));
        }
        Ok(())
    }

    /// Takes the guest at `email` off the list. An event left with no guest lists no one, the
    /// person included.
    pub fn remove_guest(&mut self, email: &str) {
        self.event.attendees.retain(|attendee| !attendee.is(email));
        if self.event.attendees.iter().all(|attendee| attendee.is_self) {
            self.event.attendees.clear();
        }
    }

    /// Makes the guest at `email` optional or required.
    pub fn set_optional(&mut self, email: &str, optional: bool) {
        if let Some(guest) = self.event.attendees.iter_mut().find(|attendee| attendee.is(email)) {
            guest.optional = optional;
        }
    }
}

#[cfg(test)]
mod tests;
