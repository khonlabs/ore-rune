//! The calendar in the window: the page it shows, drawn by the clock to the minute, and the
//! person's choices of how it looks, kept between launches.

use ore_calendar::request::RequestId;
use ore_calendar::{CalendarId, CalendarIntent, CalendarStore, IntentError, Notice as CalendarNotice, Window};
use ore_core::people::People;
use ore_core::{Account, Address, Timestamp};
use ore_feature_calendar::{CalendarChoice, CalendarChoices, CalendarHalf, Kind, Weeks};
use ore_feature_workspace::Shows;
use ore_ui::format;
use rune::{Tx, WakeKey};

use super::history::{Change, ChangeId};
use super::notices::Notice;
use super::prefs::Preference;
use super::{App, random_number};

/// The wake that moves the calendar on to the next minute while it shows.
const MINUTE_DUE: WakeKey = WakeKey::new(6);

/// How many of the newest messages say whom the person exchanges mail with.
const CORRESPONDENCE: usize = 2_000;

/// What the person is in: the mail or the calendar. Each keeps where they were in it while they
/// are in the other.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Half {
    Mail,
    Calendar,
}

impl Half {
    /// In the order the window's switch offers them.
    pub(crate) const ALL: [Self; 2] = [Self::Mail, Self::Calendar];

    pub(crate) fn title(self) -> &'static str {
        match self {
            Self::Mail => "Mail",
            Self::Calendar => "Calendar",
        }
    }
}

/// The calendar's side of the window's state.
pub(crate) struct Calendar {
    /// Where the person is in it, and the clock it is drawn by.
    pub(crate) half: CalendarHalf,
    /// How the person chose it look.
    pub(crate) choices: CalendarChoices,
    /// The system's languages, most preferred first: their region says which day weeks start on
    /// when the person leaves that to the system.
    languages: Vec<String>,
    /// What the person saw when the calendars were last read for it: they are again once it is
    /// something else, or the calendar shows again.
    seen: Option<Seen>,
    /// Whether it showed as the window last followed its panes.
    showing: bool,
}

/// What the person sees of the calendars, as far as their services are asked for it.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Seen {
    /// What the page reads.
    window: Window,
    /// The calendars whose events show, every account's.
    shown: Vec<CalendarId>,
    /// When an account's were last read whole: what couldn't be read before then may be now.
    synced: Option<Timestamp>,
}

impl Calendar {
    /// The calendar on today, in `view`, laid out as `choices` say.
    pub(crate) fn new(view: Kind, choices: CalendarChoices) -> Self {
        let languages = rune::system_languages();
        let weeks = weeks(&choices, &languages);
        let half = CalendarHalf::new(view, format::now(), format::zone(), weeks);
        Self { half, choices, languages, seen: None, showing: false }
    }

    fn weeks(&self) -> Weeks {
        weeks(&self.choices, &self.languages)
    }

    /// Follows the clock and the system's zone. True when the calendar is drawn differently.
    fn keep_time(&mut self) -> bool {
        self.half.keep_time(format::now(), format::zone())
    }
}

/// What a change to the calendars did, in the words of its notice.
fn said(calendars: &CalendarStore, notice: CalendarNotice) -> String {
    let what = match notice {
        CalendarNotice::Added => "Event added",
        CalendarNotice::Moved => "Event moved",
        CalendarNotice::Changed => "Event changed",
        CalendarNotice::EventsChanged => "Events changed",
        CalendarNotice::Deleted => "Event deleted",
        CalendarNotice::EventsDeleted => "Events deleted",
        CalendarNotice::MovedTo(to) => match calendars.calendar(to) {
            Some(calendar) => return format!("Event moved to {}", calendar.title()),
            None => "Event moved",
        },
        CalendarNotice::CalendarRemoved => "Calendar removed",
    };
    what.to_owned()
}

/// The weeks `choices` make, the day they start on read from `languages` when left to the system.
fn weeks(choices: &CalendarChoices, languages: &[String]) -> Weeks {
    Weeks { first: choices.week_start.weekday(languages), weekends: choices.weekends }
}

impl App {
    /// Up to `limit` people `typed` could mean: those the person's events are with first, then those
    /// they exchange mail with ([`CORRESPONDENCE`]); never the person, at any address they send
    /// from. Read from the stores in memory as each letter is typed.
    pub(crate) fn people_matching(&self, typed: &str, limit: usize) -> Vec<Address> {
        let mut people = People::default();
        self.calendars.meet_guests(&mut people);
        self.store.meet_correspondents(&mut people, CORRESPONDENCE);
        for sender in self.store.accounts().iter().flat_map(Account::senders) {
            people.forget(&sender.email);
        }
        people.matching(typed, limit)
    }

    /// Whether the window shows the calendar, whatever it shows beside it.
    pub(super) fn shows_calendar(&self) -> bool {
        self.shows_pane(Shows::Calendar)
    }

    /// Has the calendar take up where the clock, the machine's zone and its servers got to while
    /// it was out of sight, once it shows, and close what it laid over the window once it doesn't.
    pub(super) fn follow_calendar_pane(&mut self) {
        let shows = self.shows_calendar();
        if std::mem::replace(&mut self.calendar.showing, shows) == shows {
            return;
        }
        if shows {
            format::reread_zone();
            self.calendar.keep_time();
            self.look_at_calendars();
        } else {
            self.calendar.half.dismiss();
            // What couldn't be read of the past is asked for again when the calendar shows.
            self.calendar.seen = None;
        }
    }

    /// Moves the calendar on with the clock while it shows, waking for the next minute, and has the
    /// calendars read for what its page shows and isn't here yet; `now` is the window's clock. True
    /// when what it shows changed.
    pub(super) fn poll_calendar(&mut self, now: f64, tx: &mut Tx) -> bool {
        if !self.shows_calendar() {
            tx.cancel_wake(MINUTE_DUE);
            return false;
        }
        let changed = self.calendar.keep_time();
        self.read_what_is_seen();
        let wait = format::now().duration_until(self.calendar.half.next_minute());
        tx.wake_at_key(MINUTE_DUE, now + wait.as_secs_f64().max(0.0));
        changed
    }

    /// Has the calendars read for what the person sees of them, once it isn't what they saw, or
    /// may be read though it couldn't be.
    fn read_what_is_seen(&mut self) {
        let window = self.calendar.half.reading_window();
        let shown = self.calendars.calendars().into_iter().filter(|calendar| calendar.is_shown());
        let shown = shown.map(|calendar| calendar.id).collect();
        let seen = Seen { window, shown, synced: self.calendars_synced_at() };
        if self.calendar.seen.as_ref() != Some(&seen) {
            self.calendar.seen = Some(seen);
            self.see_in_calendars(window);
        }
    }

    /// Makes the change to the calendars the person asked for; the store hands it to their services
    /// in turn, and the calendar lets go of what went out of sight with it: an event deleted, a
    /// calendar's events hidden. A change that doesn't show for itself is kept to take back and
    /// said, with Undo: "Event deleted". Tells them when it can't be made, and is false then.
    pub(crate) fn change_calendars(&mut self, intent: CalendarIntent) -> bool {
        let change = match self.calendars.apply(intent, format::now(), random_number) {
            Ok(change) => change,
            Err(IntentError::Unchanged) => return true,
            Err(err) => {
                self.tell(format!("The calendar couldn’t be changed. {err}"));
                return false;
            }
        };
        ore_feature_calendar::follow_change(self, &change);
        if let Some(notice) = change.notice {
            let what = said(&self.calendars, notice);
            let change = self.history.record(Change::Calendar(change));
            self.notices.say(Notice::Changed { what, change });
        }
        true
    }

    /// Takes back `calendars`, the change to them that history keeps as `change`; `now` is the
    /// window's clock, for its notice to close. Tells the person when it is past taking back.
    pub(super) fn take_back_calendars(&mut self, change: ChangeId, calendars: &ore_calendar::Change, now: f64) {
        self.notices.withdraw(change, now);
        match self.calendars.undo(calendars, format::now()) {
            Ok(()) => ore_feature_calendar::follow_undo(self, calendars),
            Err(err) => self.tell(err.to_string()),
        }
    }

    /// Lets go of the change `request`, which its service refused, and of taking it back: what the
    /// service has shows again. `now` is the window's clock.
    pub(crate) fn discard_calendar_change(&mut self, request: RequestId, now: f64) {
        if self.calendars.discard(request) {
            ore_feature_calendar::follow(self);
            self.forget_saved(&[request], now);
        }
    }

    /// Lets go of the changes to calendars past taking back, their notices closing by the window's
    /// clock, `now`: those their services were asked for and nothing reverses, those of the requests
    /// `let_go`, already as they were, and the newest when it can't be, as one to an event deleted
    /// since for good.
    pub(super) fn forget_saved(&mut self, let_go: &[RequestId], now: f64) {
        let calendars = &self.calendars;
        let mut past = self.history.forget(|change| match change {
            Change::Calendar(change) => {
                calendars.is_past_undo(change) || change.requests().any(|request| let_go.contains(&request))
            }
            Change::Mail(_) | Change::Send(_) => false,
        });
        past.extend(self.history.forget_newest(|change| match change {
            Change::Calendar(change) => !calendars.can_undo(change),
            Change::Mail(_) | Change::Send(_) => false,
        }));
        for change in past {
            self.notices.withdraw(change, now);
        }
    }

    /// Makes `choice` of how the calendar looks, its pages laid out again by it, and keeps it. An
    /// event it hides is no longer picked.
    pub(crate) fn make_calendar_choice(&mut self, choice: CalendarChoice) {
        self.calendar.choices.apply(choice.clone());
        let weeks = self.calendar.weeks();
        self.calendar.half.browsing_mut().set_weeks(weeks);
        ore_feature_calendar::follow(self);
        self.preferences.keep(Preference::Calendar(choice));
    }

    /// Keeps `kind`, the view the person chose, for the calendar to open in next time.
    pub(crate) fn keep_calendar_view(&mut self, kind: Kind) {
        self.preferences.keep(Preference::CalendarView(kind));
    }
}

#[cfg(test)]
mod tests;
