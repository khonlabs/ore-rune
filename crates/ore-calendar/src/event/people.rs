//! Who an event is with: its organizer, its guests and their answers, and what guests may do.

use std::sync::Arc;

/// Someone named on an event: its organizer or its creator.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub struct Person {
    pub email: Option<Arc<str>>,
    pub name: Option<Arc<str>>,
    /// The calendar this copy of the event is on.
    pub is_self: bool,
}

impl Person {
    /// Their name, or their address when they have none.
    pub fn display_name(&self) -> &str {
        self.name.as_deref().filter(|name| !name.is_empty()).or(self.email.as_deref()).unwrap_or_default()
    }
}

/// A guest's answer to an invitation.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Response {
    #[default]
    NeedsAction,
    Accepted,
    Tentative,
    Declined,
}

/// One guest of an event, a person or a room.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub struct Attendee {
    pub email: Arc<str>,
    pub name: Option<Arc<str>>,
    pub response: Response,
    pub optional: bool,
    /// A room or other resource rather than a person.
    pub resource: bool,
    /// The calendar this copy of the event is on.
    pub is_self: bool,
    pub organizer: bool,
    pub comment: Option<String>,
    /// People the guest brings along.
    pub additional_guests: u32,
}

impl Attendee {
    /// A required guest who hasn't answered.
    pub fn new(email: impl Into<Arc<str>>) -> Self {
        Self { email: email.into(), ..Self::default() }
    }

    /// Their name, or their address when they have none.
    pub fn display_name(&self) -> &str {
        self.name.as_deref().filter(|name| !name.is_empty()).unwrap_or(&self.email)
    }

    /// Whether this is the guest at `email`, addresses compared without case.
    pub fn is(&self, email: &str) -> bool {
        self.email.eq_ignore_ascii_case(email)
    }
}

/// What guests other than the organizer may do. Only the organizer's copy changes these.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct GuestPermissions {
    pub can_modify: bool,
    pub can_invite_others: bool,
    pub can_see_other_guests: bool,
}

impl Default for GuestPermissions {
    fn default() -> Self {
        Self { can_modify: false, can_invite_others: true, can_see_other_guests: true }
    }
}
