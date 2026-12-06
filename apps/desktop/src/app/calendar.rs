//! The calendar half of the window: the page it shows, drawn by the clock to the minute, and the
//! person's choices of how it looks, kept between launches.

use ore_calendar::{CalendarIntent, IntentError};
use ore_feature_calendar::{CalendarChoice, CalendarChoices, CalendarHalf, Kind, Weeks};
use ore_ui::format;
use rune::{Tx, WakeKey};

use super::prefs::Preference;
use super::{App, random_bytes};

/// The wake that moves the calendar on to the next minute while it shows.
const MINUTE_DUE: WakeKey = WakeKey::new(6);

/// The half of the window that shows. Each keeps where the person was in it while the other shows.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum Half {
    #[default]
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

    /// How the preferences keep it.
    pub(crate) fn name(self) -> &'static str {
        match self {
            Self::Mail => "mail",
            Self::Calendar => "calendar",
        }
    }

    /// The half kept as `name`, if it is one.
    pub(crate) fn named(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|half| half.name() == name)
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
}

impl Calendar {
    /// The calendar on today, in `view`, laid out as `choices` say.
    pub(crate) fn new(view: Kind, choices: CalendarChoices) -> Self {
        let languages = rune::system_languages();
        let weeks = weeks(&choices, &languages);
        Self { half: CalendarHalf::new(view, format::now(), format::zone(), weeks), choices, languages }
    }

    fn weeks(&self) -> Weeks {
        weeks(&self.choices, &self.languages)
    }

    /// Follows the clock and the system's zone. True when the calendar is drawn differently.
    fn keep_time(&mut self) -> bool {
        self.half.keep_time(format::now(), format::zone())
    }
}

/// The weeks `choices` make, the day they start on read from `languages` when left to the system.
fn weeks(choices: &CalendarChoices, languages: &[String]) -> Weeks {
    Weeks { first: choices.week_start.weekday(languages), weekends: choices.weekends }
}

impl App {
    /// Shows `half` of the window, which it opens on next time too.
    pub(crate) fn show_half(&mut self, half: Half) {
        if self.half == half {
            return;
        }
        self.half = half;
        match half {
            // The clock moved on while the mail showed.
            Half::Calendar => _ = self.calendar.keep_time(),
            Half::Mail => self.calendar.half.dismiss(),
        }
        self.preferences.keep(Preference::Half(half));
    }

    /// Moves the calendar on with the clock while it shows, waking for the next minute; `now` is
    /// the window's clock. True when what it shows changed.
    pub(super) fn poll_calendar(&mut self, now: f64, tx: &mut Tx) -> bool {
        if self.half != Half::Calendar {
            tx.cancel_wake(MINUTE_DUE);
            return false;
        }
        let changed = self.calendar.keep_time();
        let wait = format::now().duration_until(self.calendar.half.next_minute());
        tx.wake_at_key(MINUTE_DUE, now + wait.as_secs_f64().max(0.0));
        changed
    }

    /// Makes the change to the calendars the person asked for; the store hands it to their services
    /// in turn. Tells them when it can't be made. A calendar shown otherwise, the only change asked
    /// for yet, shows for itself and is not kept to take back.
    pub(crate) fn change_calendars(&mut self, intent: CalendarIntent) {
        match self.calendars.apply(intent, format::now(), || u128::from_le_bytes(random_bytes())) {
            Ok(_) | Err(IntentError::Unchanged) => {}
            Err(err) => self.tell(format!("The calendar couldn’t be changed. {err}")),
        }
    }

    /// Makes `choice` of how the calendar looks, its pages laid out again by it, and keeps it.
    pub(crate) fn make_calendar_choice(&mut self, choice: CalendarChoice) {
        self.calendar.choices.apply(choice.clone());
        let weeks = self.calendar.weeks();
        self.calendar.half.browsing_mut().set_weeks(weeks);
        self.preferences.keep(Preference::Calendar(choice));
    }

    /// Keeps `kind`, the view the person chose, for the calendar to open in next time.
    pub(crate) fn keep_calendar_view(&mut self, kind: Kind) {
        self.preferences.keep(Preference::CalendarView(kind));
    }
}

#[cfg(test)]
mod tests;
