//! Keeping an account's calendars in step with its calendar service, by passes as its mail is kept
//! ([`ore_core::sync`]) and apart from that: what a pass does of its own, and what may be asked
//! meanwhile.
//!
//! A full pass reads the calendar list, then each calendar's events, a page a job, in the order the
//! list gives. A calendar not read before is first read for the weeks around today, and the rest of
//! it once every such calendar of the pass has been: a new account's calendars all show soon
//! ([`EventRead`]).
//!
//! No calendar service tells Ore what changes, so while the person looks at their calendars it is
//! asked every few moments ([`Ask::Look`]): the list and each calendar as in a full pass, but in a
//! pass between two of those, which nobody is shown while it goes well.
//!
//! A calendar not shown that was never read waits until the person shows it ([`Ask::Shown`]).
//! Events are kept in step from [`HORIZON`] back on. When the person goes further back, the
//! calendars they see are read for that stretch ([`Ask::LookBack`]): between passes, or after
//! the jobs of the pass under way. What of it they were read for, a month at a time, is kept
//! until Ore quits ([`Past`]). The person can also have the calendars they see searched by their
//! service, whenever the events are ([`Ask::Search`]), read the same way; how that went is
//! followed by a [`Search`]. A calendar the person adds to the account's list by its service's id
//! ([`Ask::Subscribe`]) is added before the rest of the pass under way, or in a pass of its own,
//! then read first; how that went is followed by an [`Adding`]. When the people an event invites
//! are busy ([`Ask::FindBusy`]) is asked next in the pass under way, in place of an earlier
//! question it had yet to ask, or in a pass of its own; how that went is followed by a
//! [`Finding`].

use jiff::{SignedDuration, Timestamp};
use ore_core::sync::{self, Job, Last, Pass, Task};

use crate::busy::BusyQuery;
use crate::calendar::CalendarId;
use crate::time::Window;

mod asked;
mod past;
mod read;
mod search;

pub use asked::{Adding, Asked, Finding};
pub use past::Past;
pub use read::{EventRead, Page};
pub use search::{Search, Searched};

/// How long after a full pass that failed the person looking at their calendars starts another
/// ([`Ask::Look`]).
pub const LOOKED_AFTER: SignedDuration = SignedDuration::from_mins(1);

/// How far back from now a calendar's events are kept in step: older ones are read when the
/// person goes to them ([`EventRead::Past`]).
pub const HORIZON: SignedDuration = SignedDuration::from_hours(365 * 24);

/// A calendar's first look: the weeks before and after now, read before the rest of it.
pub const GLIMPSE: (SignedDuration, SignedDuration) =
    (SignedDuration::from_hours(6 * 7 * 24), SignedDuration::from_hours(10 * 7 * 24));

/// Where keeping one account's calendars in step with its calendar service stands.
pub type State = sync::State<CalendarTask>;

/// What happens to an account's calendar syncing.
pub type Event = sync::Event<CalendarTask>;

/// What a step asks of whoever keeps the account's calendar syncing.
pub type Effect = sync::Effect<CalendarTask>;

/// What may be asked of an account's calendar syncing.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Ask {
    /// The person looks at their calendars: what changed is read now, in a pass between full ones,
    /// unless one that lists the calendars is under way. When the last full pass failed, it is
    /// another of those that is wanted, once that is [`LOOKED_AFTER`] ago.
    Look,
    /// Mail brought an invitation the account's calendars don't show yet: a full pass now, as
    /// when the person asks, but a paused account waits out its pause and a signed-out one asks
    /// nothing, as the person didn't ask.
    Invited,
    /// The person shows these calendars, never read while nobody saw them: each that the pass under
    /// way doesn't read is read after the job under way, or in a pass of its own between full
    /// passes. Paused or signed out, the full pass after reads them.
    Shown(Vec<CalendarId>),
    /// The person went back past the horizon: each calendar is read for its stretch before it
    /// ([`Past::wanted`]), between passes or after the jobs of the pass under way.
    LookBack(Vec<(CalendarId, Window)>),
    /// The person asked for the events the service's search finds for words, on calendars they
    /// see: each calendar is searched for its words, between passes or after the jobs of the pass
    /// under way, in place of what an earlier search had yet to start.
    Search(Vec<(CalendarId, String)>),
    /// The person asked for the calendar its service knows by this id on the account's list: it is
    /// added after the job under way, or in a pass of its own between full passes. Paused, the
    /// account tries again with it first; signed out, it isn't asked.
    Subscribe(String),
    /// The person asked when people are busy: it is asked after the job under way, in place of what
    /// was yet to be asked of it, or in a pass of its own between full passes.
    FindBusy(BusyQuery),
}

/// What a pass over an account's calendars does of its own, and its worker for it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CalendarTask {
    /// Reading a page of `calendar`'s events: the one `page` names, or the first of the read its
    /// listing calls for ([`EventRead::of`]).
    Read { calendar: CalendarId, page: Option<Page> },
    /// Adding the calendar its service knows by `remote` to the account's list.
    Subscribe { remote: String },
    /// Asking the service when the people of `query` are busy.
    FindBusy { query: BusyQuery },
}

/// How a task of a pass went.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Answer {
    /// A page of the calendar being read was applied.
    Read(Progress),
    /// The calendar asked for is on the account's list, and the store took it: it is read next
    /// when some, the weeks around today first.
    Subscribed(Option<CalendarId>),
    /// The service said when the people asked about are busy.
    FoundBusy,
}

/// Where reading a calendar stands after a page of it was applied.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Progress {
    /// More of it is read next: from `page`, or from the start of the read its listing calls for
    /// when none.
    More { page: Option<Page> },
    /// The weeks around today are read: the rest is read once the pass's other calendars have
    /// been looked at.
    Later,
    /// It is read up to the present.
    Done,
}

/// The stretches before the horizon being read in `state`, or to be in the pass under way, each with
/// its calendar.
pub fn looking_back(state: &State) -> impl Iterator<Item = (CalendarId, Window)> {
    state.tasks().filter_map(CalendarTask::aside).filter_map(|(calendar, read)| match read {
        EventRead::Past(window) => Some((calendar, *window)),
        _ => None,
    })
}

/// The words the service's search is asked for in `state`, or to be in the pass under way, each with
/// the calendar it searches.
pub fn searching(state: &State) -> impl Iterator<Item = (CalendarId, &str)> {
    state.tasks().filter_map(CalendarTask::aside).filter_map(|(calendar, read)| match read {
        EventRead::Matching(words) => Some((calendar, words.as_str())),
        _ => None,
    })
}

impl CalendarTask {
    /// Reading `calendar` for a stretch before the horizon, or for what a search finds on it.
    fn read_aside(calendar: CalendarId, read: EventRead) -> Job<Self> {
        Job::Task(Self::Read { calendar, page: Some(Page { read, token: None }) })
    }

    /// The read it makes apart from keeping the calendar in step, with its calendar, when it makes
    /// one: a stretch before the horizon, or a search.
    fn aside(&self) -> Option<(CalendarId, &EventRead)> {
        match self {
            Self::Read {
                calendar,
                page: Some(Page { read: read @ (EventRead::Past(_) | EventRead::Matching(_)), .. }),
            } => Some((*calendar, read)),
            Self::Read { .. } | Self::Subscribe { .. } | Self::FindBusy { .. } => None,
        }
    }

    /// Whether it is a search's read.
    fn searches(&self) -> bool {
        matches!(self.aside(), Some((_, EventRead::Matching(_))))
    }
}

impl Task for CalendarTask {
    type Scope = CalendarId;
    type Ask = Ask;
    type Call = Self;
    type Answer = Answer;

    fn read(calendar: CalendarId) -> Self {
        Self::Read { calendar, page: None }
    }

    /// A stretch before the horizon is asked again for as long as the person sees it, a search when
    /// they ask again: a calendar is no less in step for either, nor for one that couldn't be added.
    fn scope(&self) -> Option<&CalendarId> {
        match self {
            Self::Read { calendar, .. } if self.aside().is_none() => Some(calendar),
            Self::Read { .. } | Self::Subscribe { .. } | Self::FindBusy { .. } => None,
        }
    }

    fn effect(&self) -> Effect {
        Effect::Do(self.clone())
    }

    fn plan(ask: Ask, pass: &mut Pass<Self>, under_way: Option<&Job<Self>>, now: Timestamp) {
        match ask {
            Ask::Look => match pass.last() {
                Some(Last::Synced { .. }) => {
                    let mut jobs = under_way.into_iter().chain(&pass.plan);
                    if !jobs.any(|job| matches!(job, Job::List { .. })) {
                        pass.plan.push_back(Job::List { hurry: false });
                    }
                }
                Some(last) if last.is_older_than(LOOKED_AFTER, now) => pass.check_all(under_way),
                Some(_) | None => {}
            },
            Ask::Invited => pass.check_all(under_way),
            Ask::Shown(calendars) => {
                for calendar in calendars.into_iter().rev() {
                    let mut jobs = under_way.into_iter().chain(&pass.plan);
                    if !jobs.any(|job| job.scope() == Some(&calendar)) {
                        pass.plan.push_front(Job::Task(Self::read(calendar)));
                    }
                }
            }
            Ask::LookBack(stretches) => pass.plan.extend(
                stretches.into_iter().map(|(calendar, stretch)| Self::read_aside(calendar, EventRead::Past(stretch))),
            ),
            Ask::Search(searches) => {
                pass.plan.retain(|job| !job.task().is_some_and(Self::searches));
                pass.plan.extend(
                    searches
                        .into_iter()
                        .map(|(calendar, words)| Self::read_aside(calendar, EventRead::Matching(words))),
                );
            }
            Ask::Subscribe(remote) => {
                let subscribes = |job: &&Job<Self>| matches!(job.task(), Some(Self::Subscribe { .. }));
                let before = pass.plan.iter().take_while(subscribes).count();
                pass.plan.insert(before, Job::Task(Self::Subscribe { remote }));
            }
            Ask::FindBusy(query) => {
                pass.plan.retain(|job| !matches!(job.task(), Some(Self::FindBusy { .. })));
                pass.plan.push_front(Job::Task(Self::FindBusy { query }));
            }
        }
    }

    fn took(&self, result: Event, pass: &mut Pass<Self>) -> bool {
        match (self, result) {
            (Self::Read { calendar, .. }, Event::Did(Answer::Read(progress))) => match progress {
                Progress::More { page } => {
                    pass.plan.push_front(Job::Task(Self::Read { calendar: *calendar, page }));
                }
                Progress::Later => pass.plan.push_back(Job::Task(Self::read(*calendar))),
                Progress::Done => {
                    if let Some(calendar) = self.scope() {
                        pass.has_read(calendar);
                    }
                }
            },
            (Self::Subscribe { .. }, Event::Did(Answer::Subscribed(calendar))) => {
                if let Some(calendar) = calendar {
                    pass.plan.push_front(Job::Task(Self::read(calendar)));
                }
            }
            (Self::FindBusy { .. }, Event::Did(Answer::FoundBusy)) => {}
            _ => return false,
        }
        true
    }

    fn ends_pause(ask: &Ask) -> bool {
        matches!(ask, Ask::Subscribe(_))
    }
}

#[cfg(test)]
mod tests;
