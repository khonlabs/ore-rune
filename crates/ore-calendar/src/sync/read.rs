//! Which of a calendar's events a read asks for, and where reading the calendar stands once it
//! ends.

use jiff::Timestamp;
use ore_core::ServerError;

use super::{GLIMPSE, HORIZON, Progress};
use crate::store::Listing;
use crate::time::Window;

/// Which of a calendar's events a read asks for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum EventRead {
    /// Those that touch the window: a first look at the weeks the person sees, before the rest.
    Between(Window),
    /// Every one that ends after the moment, ending with a token for what changes next.
    Since(Timestamp),
    /// What changed since the token was given.
    Changes(String),
    /// Those that touch the window, a stretch before the [`HORIZON`] the person went to. It leaves
    /// how far the calendar is read as it was.
    Past(Window),
    /// Those the service's search finds for the words, whenever they are: older ones than the
    /// [`HORIZON`] among them. It leaves how far the calendar is read as it was.
    Matching(String),
}

impl EventRead {
    /// The read a calendar's `listing` calls for at `now`: a first look at the weeks around now,
    /// then every event from [`HORIZON`] back on, then what changed since its token. A calendar
    /// being read again whole is read from where that began.
    pub fn of(listing: &Listing, now: Timestamp) -> Self {
        match listing {
            Listing::Unread => Self::Between(Window::new(now - GLIMPSE.0, now + GLIMPSE.1)),
            Listing::Glimpsed => Self::Since(now - HORIZON),
            Listing::Read { token } => Self::Changes(token.clone()),
            Listing::Rereading { since } => Self::Since(*since),
        }
    }

    /// How far the calendar is read once this read ends with `token`, None when the read leaves it
    /// as it was. A read that has to end with a token and didn't is the service's failure.
    pub fn listing_after(&self, token: Option<String>) -> Result<Option<Listing>, ServerError> {
        match (self, token) {
            (Self::Between(_), _) => Ok(Some(Listing::Glimpsed)),
            (Self::Since(_) | Self::Changes(_), Some(token)) => Ok(Some(Listing::Read { token })),
            (Self::Since(_) | Self::Changes(_), None) => Err(ServerError::Garbled(
                "The calendar’s service didn’t say where to read its changes from next.".to_owned(),
            )),
            (Self::Past(_) | Self::Matching(_), _) => Ok(None),
        }
    }

    /// Where reading the calendar stands once this read ends: a first look leaves the rest for
    /// later in the pass.
    pub fn ended(&self) -> Progress {
        match self {
            Self::Between(_) => Progress::Later,
            Self::Since(_) | Self::Changes(_) | Self::Past(_) | Self::Matching(_) => Progress::Done,
        }
    }
}

/// A page of a calendar's events to read: one of `read`'s, the one its service's `token` names,
/// or its first when none. The pages of one read are asked by the same read.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Page {
    pub read: EventRead,
    pub token: Option<String>,
}
