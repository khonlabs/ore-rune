//! The kinds a new event can be besides an ordinary one, as Google Calendar makes them on a
//! person's own calendar: time out of the office, time to focus, and where they work that day.
//! Choosing one gives the event that kind's usual title and settings.

use jiff::tz::TimeZone;

use super::Draft;
use crate::event::{AutoDecline, Availability, ChatStatus, Kind, KindDetails, Visibility, WorkPlace};
use crate::store::CalendarStore;

/// A kind an editor offers for a new event.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum KindChoice {
    Event,
    OutOfOffice,
    FocusTime,
    WorkingLocation,
}

impl KindChoice {
    /// The kinds besides an ordinary event, in the order an editor lists them.
    pub const SPECIAL: [KindChoice; 3] = [Self::OutOfOffice, Self::FocusTime, Self::WorkingLocation];

    /// Its name in an editor, and the title an event of it gets.
    pub fn title(self) -> &'static str {
        match self {
            Self::Event => "Event",
            Self::OutOfOffice => "Out of Office",
            Self::FocusTime => "Focus Time",
            Self::WorkingLocation => "Working Location",
        }
    }

    /// The choice `kind` is; None for a kind an editor doesn't make.
    pub fn of(kind: &Kind) -> Option<Self> {
        match kind {
            Kind::Standard => Some(Self::Event),
            Kind::OutOfOffice(_) => Some(Self::OutOfOffice),
            Kind::FocusTime(_) => Some(Self::FocusTime),
            Kind::WorkingLocation(_) => Some(Self::WorkingLocation),
            Kind::Birthday | Kind::FromMail | Kind::Other(_) => None,
        }
    }

    /// The kind with what it usually carries, as Google Calendar sets it up.
    fn usual(self) -> Kind {
        match self {
            Self::Event => Kind::Standard,
            Self::OutOfOffice => Kind::OutOfOffice(KindDetails {
                auto_decline: AutoDecline::All,
                decline_message: Some("Declined because I am out of office".to_owned()),
                chat_status: None,
            }),
            Self::FocusTime => Kind::FocusTime(KindDetails {
                auto_decline: AutoDecline::NewOnly,
                decline_message: Some("Declined because I am in focus time".to_owned()),
                chat_status: Some(ChatStatus::DoNotDisturb),
            }),
            Self::WorkingLocation => Kind::WorkingLocation(WorkPlace::Home),
        }
    }
}

/// The title of a working-location event at `place`: the place's own name, or what it is.
pub fn work_place_title(place: &WorkPlace) -> String {
    let (label, fallback) = match place {
        WorkPlace::Home => (None, "Home"),
        WorkPlace::Office { label } => (label.as_deref(), "Office"),
        WorkPlace::Elsewhere { label } => (label.as_deref(), "Elsewhere"),
    };
    label.map(str::trim).filter(|label| !label.is_empty()).unwrap_or(fallback).to_owned()
}

impl Draft {
    /// The kinds the event may be: for a new event on an account's primary calendar, an ordinary
    /// event and the kinds its service makes; none to choose from otherwise.
    pub fn kinds(&self, store: &CalendarStore) -> Vec<KindChoice> {
        let Some(calendar) = self.calendar(store).filter(|calendar| self.is_new() && calendar.primary) else {
            return Vec::new();
        };
        let unsupported = store.account(calendar.account).map(|account| &account.unsupported);
        let special: Vec<KindChoice> = KindChoice::SPECIAL
            .into_iter()
            .filter(|choice| !unsupported.is_some_and(|names| names.contains(choice.usual().name())))
            .collect();
        match special.is_empty() {
            true => Vec::new(),
            false => std::iter::once(KindChoice::Event).chain(special).collect(),
        }
    }

    /// Makes the event of kind `choice`, with that kind's usual title, settings and time (focus
    /// time at a time of day, a working location all day, both read on the clocks of `zone`). A
    /// kind other than an ordinary event has no guests or call.
    pub fn set_kind(&mut self, choice: KindChoice, zone: &TimeZone) {
        self.take_kind(choice);
        match choice {
            KindChoice::FocusTime => self.set_all_day(false, zone),
            KindChoice::WorkingLocation => self.set_all_day(true, zone),
            KindChoice::Event | KindChoice::OutOfOffice => {}
        }
    }

    /// Makes the event of kind `choice` at the time it is, with what else that kind usually has.
    pub(super) fn take_kind(&mut self, choice: KindChoice) {
        let usual_title = match &self.event.kind {
            Kind::WorkingLocation(place) => Some(work_place_title(place)),
            kind => KindChoice::of(kind).map(|previous| previous.title().to_owned()),
        };
        if self.event.title.is_empty() || usual_title.is_some_and(|title| self.event.title == title) {
            self.event.title = match choice {
                KindChoice::Event => String::new(),
                _ => choice.title().to_owned(),
            };
        }
        if choice == KindChoice::WorkingLocation {
            self.event.title = work_place_title(&WorkPlace::Home);
        }
        self.event.kind = choice.usual();
        self.event.availability = match choice {
            KindChoice::WorkingLocation => Availability::Free,
            KindChoice::Event | KindChoice::OutOfOffice | KindChoice::FocusTime => Availability::Busy,
        };
        self.event.visibility = match choice {
            KindChoice::WorkingLocation => Visibility::Public,
            KindChoice::Event | KindChoice::OutOfOffice | KindChoice::FocusTime => Visibility::Default,
        };
        if choice != KindChoice::Event {
            self.event.attendees.clear();
            self.event.conference = None;
        }
    }

    /// Which invitations out-of-office or focus time declines.
    pub fn set_auto_decline(&mut self, auto_decline: AutoDecline) {
        if let Some(details) = self.kind_details() {
            details.auto_decline = auto_decline;
        }
    }

    /// What declined invitations are answered with; none when empty.
    pub fn set_decline_message(&mut self, message: String) {
        if let Some(details) = self.kind_details() {
            details.decline_message = (!message.trim().is_empty()).then_some(message);
        }
    }

    /// Whether focus time shows the person as not to be disturbed in chat.
    pub fn set_do_not_disturb(&mut self, on: bool) {
        if let Some(details) = self.kind_details() {
            details.chat_status = Some(if on { ChatStatus::DoNotDisturb } else { ChatStatus::Available });
        }
    }

    /// Where a working-location event says the person works, its title following.
    pub fn set_work_place(&mut self, place: WorkPlace) {
        if let Kind::WorkingLocation(kept) = &mut self.event.kind {
            self.event.title = work_place_title(&place);
            *kept = place;
        }
    }

    /// Names the office, or other place, a working-location event says the person works at, its
    /// title following; blank names none. Home has no name.
    pub fn set_place_name(&mut self, name: String) {
        let Kind::WorkingLocation(place) = &self.event.kind else { return };
        let label = (!name.trim().is_empty()).then_some(name);
        let named = match place {
            WorkPlace::Home => return,
            WorkPlace::Office { .. } => WorkPlace::Office { label },
            WorkPlace::Elsewhere { .. } => WorkPlace::Elsewhere { label },
        };
        self.set_work_place(named);
    }

    /// What an out-of-office or focus-time event does besides taking the time.
    fn kind_details(&mut self) -> Option<&mut KindDetails> {
        match &mut self.event.kind {
            Kind::OutOfOffice(details) | Kind::FocusTime(details) => Some(details),
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests;
