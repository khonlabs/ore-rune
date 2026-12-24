//! Ore's headless calendar domain. No UI, no I/O: when events happen, how they repeat, which of
//! their occurrences fall in a period, and where each sits on a day, week or month.

#![forbid(unsafe_code)]

pub mod alert;
pub mod busy;
pub mod calendar;
pub mod change;
pub mod describe;
pub mod draft;
pub mod event;
pub mod grid;
pub mod ical;
pub mod intent;
pub mod invitation;
pub mod layout;
pub mod moving;
pub mod notes;
pub mod occurrence;
pub mod permissions;
pub mod recurrence;
pub mod repeat;
pub mod request;
pub mod rule;
pub mod search;
pub mod sentence;
pub mod store;
pub mod sync;
pub mod time;
pub mod timeline;
pub mod words;
pub mod zones;

pub use calendar::{AccessRole, Calendar, CalendarId, Palette, PaletteColor, Settings, Swatch};
pub use draft::{Draft, Save};
pub use event::{Attendee, Event, EventId, Person, Response, Series, Status};
pub use intent::{CalendarIntent, Change, IntentError, Notice, Scope, UndoError};
pub use invitation::{Invitation, Method};
pub use occurrence::Occurrence;
pub use recurrence::Recurrence;
pub use request::{Outcome, Setback};
pub use rule::{BadRule, Ends, Frequency, NthWeekday, Rule, Until};
pub use store::{CalendarStore, Call};
pub use time::{EventTime, InstanceStart, Window};
