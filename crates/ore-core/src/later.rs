//! Times the person picks from a short list rather than types: when a message they schedule goes,
//! and when mail they snooze comes back. Each is a time of day on a day counted on the calendar
//! where the person is, so "tomorrow morning" is eight o'clock wherever they are, daylight saving
//! or not.

use jiff::civil::{Date, Weekday};
use jiff::tz::TimeZone;
use jiff::{SignedDuration, Timestamp, Zoned};

/// The hour a morning starts at.
const MORNING: i8 = 8;
/// The hour an afternoon starts at.
const AFTERNOON: i8 = 13;
/// The hour an evening starts at.
const EVENING: i8 = 18;
/// The soonest snoozed mail comes back: sooner, it was hardly away.
const SOONEST: SignedDuration = SignedDuration::from_hours(1);

/// When to send a message later, as the Send button's menu offers.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum SendLater {
    /// Eight o'clock tomorrow.
    TomorrowMorning,
    /// One o'clock tomorrow.
    TomorrowAfternoon,
    /// Eight o'clock on the coming Monday.
    MondayMorning,
}

impl SendLater {
    pub const ALL: [Self; 3] = [Self::TomorrowMorning, Self::TomorrowAfternoon, Self::MondayMorning];

    /// What the menu calls it.
    pub const fn title(self) -> &'static str {
        match self {
            Self::TomorrowMorning => "Tomorrow morning",
            Self::TomorrowAfternoon => "Tomorrow afternoon",
            Self::MondayMorning => "Monday morning",
        }
    }

    /// When it is, from `now` where the person is in `zone`.
    pub fn at(self, now: Timestamp, zone: &TimeZone) -> Timestamp {
        let today = now.to_zoned(zone.clone()).date();
        let (day, hour) = match self {
            Self::TomorrowMorning => (today.tomorrow(), MORNING),
            Self::TomorrowAfternoon => (today.tomorrow(), AFTERNOON),
            Self::MondayMorning => (today.nth_weekday(1, Weekday::Monday), MORNING),
        };
        // Only at the far end of the calendar is there no next day.
        day.ok().and_then(|day| at_hour(day, hour, zone)).unwrap_or(now)
    }

    /// The times to offer from `now`, each with when it is, soonest first: Monday morning only
    /// when tomorrow isn't Monday.
    pub fn offered(now: Timestamp, zone: &TimeZone) -> Vec<(Self, Timestamp)> {
        let mut offered: Vec<(Self, Timestamp)> = Vec::new();
        for later in Self::ALL {
            let at = later.at(now, zone);
            if !offered.iter().any(|&(_, taken)| taken == at) {
                offered.push((later, at));
            }
        }
        offered
    }
}

/// When snoozed mail comes back, as the Snooze menu offers.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Snooze {
    /// Six o'clock this evening.
    LaterToday,
    /// Eight o'clock tomorrow.
    Tomorrow,
    /// Eight o'clock on the coming Saturday.
    ThisWeekend,
    /// Eight o'clock on the coming Monday.
    NextWeek,
}

impl Snooze {
    pub const ALL: [Self; 4] = [Self::LaterToday, Self::Tomorrow, Self::ThisWeekend, Self::NextWeek];

    /// What the menu calls it.
    pub const fn title(self) -> &'static str {
        match self {
            Self::LaterToday => "Later today",
            Self::Tomorrow => "Tomorrow",
            Self::ThisWeekend => "This weekend",
            Self::NextWeek => "Next week",
        }
    }

    /// When it is, from `now` where the person is in `zone`. None where it is no time to put mail
    /// off to any more: later today once that is less than an hour off, this weekend once it is
    /// here.
    pub fn at(self, now: Timestamp, zone: &TimeZone) -> Option<Timestamp> {
        let here = now.to_zoned(zone.clone());
        let (today, weekend) = (here.date(), matches!(here.weekday(), Weekday::Saturday | Weekday::Sunday));
        let (day, hour) = match self {
            Self::LaterToday => (Ok(today), EVENING),
            Self::Tomorrow => (today.tomorrow(), MORNING),
            Self::ThisWeekend if weekend => return None,
            Self::ThisWeekend => (today.nth_weekday(1, Weekday::Saturday), MORNING),
            Self::NextWeek => (today.nth_weekday(1, Weekday::Monday), MORNING),
        };
        let at = at_hour(day.ok()?, hour, zone)?;
        (at.duration_since(now) >= SOONEST).then_some(at)
    }

    /// The times to offer from `now`, each with when it is, soonest first, none twice.
    pub fn offered(now: Timestamp, zone: &TimeZone) -> Vec<(Self, Timestamp)> {
        let mut offered: Vec<(Self, Timestamp)> = Vec::new();
        for (snooze, at) in Self::ALL.into_iter().filter_map(|snooze| Some((snooze, snooze.at(now, zone)?))) {
            if !offered.iter().any(|&(_, taken)| taken == at) {
                offered.push((snooze, at));
            }
        }
        offered
    }
}

/// `hour` o'clock on `day` in `zone`: on a day the clocks skip that hour, the moment after the gap.
fn at_hour(day: Date, hour: i8, zone: &TimeZone) -> Option<Timestamp> {
    let local = day.at(hour, 0, 0, 0);
    local.to_zoned(zone.clone()).ok().map(|zoned: Zoned| zoned.timestamp())
}

#[cfg(test)]
mod tests;
