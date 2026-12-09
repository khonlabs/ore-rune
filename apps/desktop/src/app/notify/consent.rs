//! Whether the system lets Ore notify, as far as Ore knows: read when Ore opens, each time it
//! comes back to the front, and before a no it last said turns away something Ore has to show (the
//! person may have changed it in the system's settings meanwhile, Ore at the front or not); and
//! asked of the person only once Ore has mail to tell of: notifications on, and an account kept up
//! to date with its server. The person is asked at most once a run, whatever the system answers.

use rune_notify::Permission;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Consent {
    /// Being read from the system for the first time, without asking the person.
    Reading,
    /// What the system last said; the person wasn't asked this run.
    Known(Permission),
    /// The person is being asked.
    Asking,
    /// What the system last said, the person having been asked: they aren't again.
    Answered(Permission),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Event {
    /// The system said, read or asked.
    Heard(Permission),
    /// Ore has mail to tell of: the moment to ask, if the person never was.
    Wanted,
    /// Ore came back to the front.
    Returned,
    /// Ore has something to show, as the system last said it may not.
    Refused,
}

/// What the system is to be asked.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Effect {
    None,
    /// Read the permission, asking no one.
    Read,
    /// Ask the person.
    Ask,
}

impl Consent {
    /// What the system last said: None until it first says, and while the person is being asked.
    pub(crate) fn permission(self) -> Option<Permission> {
        match self {
            Consent::Known(permission) | Consent::Answered(permission) => Some(permission),
            Consent::Reading | Consent::Asking => None,
        }
    }

    /// Whether the system lets Ore notify, as last heard.
    pub(crate) fn allows(self) -> bool {
        self.permission().is_some_and(Permission::is_allowed)
    }
}

pub(crate) fn step(consent: &mut Consent, event: Event) -> Effect {
    let (next, effect) = match (*consent, event) {
        (Consent::Reading | Consent::Known(_), Event::Heard(permission)) => (Consent::Known(permission), Effect::None),
        (Consent::Asking | Consent::Answered(_), Event::Heard(permission)) => {
            (Consent::Answered(permission), Effect::None)
        }
        (Consent::Known(Permission::NotDetermined), Event::Wanted) => (Consent::Asking, Effect::Ask),
        // What it last said holds until it says again.
        (known @ (Consent::Known(_) | Consent::Answered(_)), Event::Returned) => (known, Effect::Read),
        // A no is read again before it turns anything away: the person may have said yes since.
        (refused @ (Consent::Known(Permission::Denied) | Consent::Answered(Permission::Denied)), Event::Refused) => {
            (refused, Effect::Read)
        }
        (unmoved, Event::Wanted | Event::Returned | Event::Refused) => (unmoved, Effect::None),
    };
    *consent = next;
    effect
}

#[cfg(test)]
mod tests;
