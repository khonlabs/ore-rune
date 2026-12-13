//! The pages the calendar shows: a day, a week, a month's whole weeks, a year, the schedule's
//! run of days, or the custom view's two to seven days. Date arithmetic on the Gregorian grid alone (`ore_calendar::grid`), so the views,
//! the header and the mini month agree on what is on screen.

use jiff::civil::{Date, Weekday};
use jiff::tz::TimeZone;
use ore_calendar::describe::month_name;
use ore_calendar::grid;
use ore_calendar::time::{Window, add_days};

use crate::CustomDays;

/// How many days the schedule lists at a time: four weeks, so a step on or back lands right
/// beside the page it leaves, whatever the months' lengths.
const SCHEDULE_DAYS: i32 = 28;

/// The calendar's views, in the order the header offers them.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Kind {
    Day,
    /// The view the calendar opens in until the person picks another.
    #[default]
    Week,
    Month,
    Year,
    Schedule,
    /// The custom view: the days the person chose in Settings, from the day they went to.
    Days,
}

impl Kind {
    /// Every view, in the header's order.
    pub const ALL: [Self; 6] = [Self::Day, Self::Week, Self::Month, Self::Year, Self::Schedule, Self::Days];

    /// What it is called where its days aren't counted, as in Settings' list of keys.
    pub fn title(self) -> &'static str {
        match self {
            Self::Day => "Day",
            Self::Week => "Week",
            Self::Month => "Month",
            Self::Year => "Year",
            Self::Schedule => "Schedule",
            Self::Days => "Custom Days",
        }
    }

    /// What the header and the View menu call it, the custom view by its `days`: "4 Days".
    pub fn label(self, days: CustomDays) -> &'static str {
        match self {
            Self::Days => days.title(),
            kind => kind.title(),
        }
    }

    /// The name element keys and the preferences know it by. Never changed: a view an earlier Ore
    /// kept reads by it.
    pub fn name(self) -> &'static str {
        match self {
            Self::Day => "day",
            Self::Week => "week",
            Self::Month => "month",
            Self::Year => "year",
            Self::Schedule => "schedule",
            Self::Days => "days",
        }
    }

    /// The view kept as `name`, if it is one.
    pub fn named(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|kind| kind.name() == name)
    }

    /// Whether its pages lay out each event at its time: the day, the week and the custom view,
    /// which the hours of the working day and the height of an hour shape.
    pub fn has_hours(self) -> bool {
        matches!(self, Self::Day | Self::Week | Self::Days)
    }
}

/// How pages are made: the day weeks start on, whether they keep Saturday and Sunday, and how
/// many days the custom view lays out.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Weeks {
    pub first: Weekday,
    /// Only the week view leaves weekends out: a month and a year keep whole weeks.
    pub weekends: bool,
    pub days: CustomDays,
}

/// The days one page of a view lays out, made around the day the person went to.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Page {
    kind: Kind,
    anchor: Date,
    weeks: Weeks,
    /// First to last, in order. A week without its weekends leaves them out; a month holds the
    /// days of its first and last weeks that fall in the months beside it.
    days: Vec<Date>,
}

impl Page {
    /// The page of `kind` that holds `anchor`, its weeks made as `weeks` says.
    pub fn new(kind: Kind, anchor: Date, weeks: Weeks) -> Self {
        let days = match kind {
            Kind::Day => vec![anchor],
            Kind::Week => grid::week(anchor, weeks.first, weeks.weekends),
            Kind::Month => grid::month_weeks(anchor, weeks.first).into_iter().flatten().collect(),
            Kind::Year => run(anchor.first_of_year(), anchor.last_of_year()),
            Kind::Schedule => run(anchor, add_days(anchor, SCHEDULE_DAYS - 1)),
            Kind::Days => run(anchor, add_days(anchor, weeks.days.count() - 1)),
        };
        Self { kind, anchor, weeks, days }
    }

    pub fn kind(&self) -> Kind {
        self.kind
    }

    /// The day the page was made around: the one the person went to.
    pub fn anchor(&self) -> Date {
        self.anchor
    }

    pub fn weeks(&self) -> Weeks {
        self.weeks
    }

    pub fn days(&self) -> &[Date] {
        &self.days
    }

    pub fn first(&self) -> Date {
        self.days.first().copied().unwrap_or(self.anchor)
    }

    pub fn last(&self) -> Date {
        self.days.last().copied().unwrap_or(self.anchor)
    }

    /// Whether the page lays `day` out: a weekend left out of a week is not on it.
    pub fn contains(&self, day: Date) -> bool {
        self.days.binary_search(&day).is_ok()
    }

    /// The page `steps` on (back, when negative), made the same way.
    pub fn stepped(&self, steps: i32) -> Self {
        Self::new(self.kind, stepped(self.anchor, steps, self.kind, self.weeks.days), self.weeks)
    }

    /// From the first day's midnight to the midnight after the last, in `zone`.
    pub fn window(&self, zone: &TimeZone) -> Window {
        Window::days(self.first(), self.last(), zone)
    }

    /// What a view reads to draw the page: the page and the ones either side of it, so a step to
    /// the next finds its events read already.
    pub fn reading_window(&self, zone: &TimeZone) -> Window {
        Window::days(self.stepped(-1).first(), self.stepped(1).last(), zone)
    }

    /// What the header calls the page: "9 December 2026" for a day; for a week, a schedule or the
    /// custom view's days,
    /// "December 2026" within a month, "Nov – Dec 2026" across two and "Dec 2026 – Jan 2027"
    /// across years; the month for a month; "2026" for a year.
    pub fn title(&self) -> String {
        match self.kind {
            Kind::Day => ore_calendar::describe::long_date(self.anchor),
            Kind::Week | Kind::Schedule | Kind::Days => {
                let (first, last) = (self.first(), self.last());
                if (first.year(), first.month()) == (last.year(), last.month()) {
                    month_and_year(first)
                } else if first.year() == last.year() {
                    format!("{} – {} {}", short_month(first), short_month(last), last.year())
                } else {
                    format!("{} {} – {} {}", short_month(first), first.year(), short_month(last), last.year())
                }
            }
            Kind::Month => month_and_year(self.anchor),
            Kind::Year => self.anchor.year().to_string(),
        }
    }

    /// What the header says under the title: the weekday of a day, and that it is `today`; the
    /// number of a week; the day a schedule starts on. A month, a year and the custom view's days
    /// need nothing more.
    pub fn subtitle(&self, today: Date) -> Option<String> {
        match self.kind {
            Kind::Day => {
                let weekday = ore_calendar::describe::weekday_name(self.anchor.weekday());
                Some(if self.anchor == today { format!("{weekday} · Today") } else { weekday.to_owned() })
            }
            Kind::Week => grid::week_number(&self.days).map(|number| format!("Week {number}")),
            Kind::Schedule => Some(format!("From {}", self.anchor.strftime("%a %-d %b"))),
            Kind::Month | Kind::Year | Kind::Days => None,
        }
    }
}

/// The day `steps` pages on from `day` in `kind`: a day, a week, a month or a year at a time, the
/// schedule by its own length and the custom view by its `days`. A month on from the 31st is the
/// last day of a shorter month.
pub fn stepped(day: Date, steps: i32, kind: Kind, days: CustomDays) -> Date {
    match kind {
        Kind::Day => add_days(day, steps),
        Kind::Week => add_days(day, steps.saturating_mul(7)),
        Kind::Month => months_on(day, steps),
        Kind::Year => months_on(day, steps.saturating_mul(12)),
        Kind::Schedule => add_days(day, steps.saturating_mul(SCHEDULE_DAYS)),
        Kind::Days => add_days(day, steps.saturating_mul(days.count())),
    }
}

/// "December 2026".
pub fn month_and_year(day: Date) -> String {
    format!("{} {}", month_name(day.month()), day.year())
}

/// "Dec".
fn short_month(day: Date) -> &'static str {
    month_name(day.month()).get(..3).unwrap_or_default()
}

/// `day`, `months` months on, kept within the month it lands in.
fn months_on(day: Date, months: i32) -> Date {
    day.checked_add(jiff::Span::new().months(months)).unwrap_or(if months < 0 { Date::MIN } else { Date::MAX })
}

/// Every day from `first` through `last`.
fn run(first: Date, last: Date) -> Vec<Date> {
    first.series(jiff::Span::new().days(1)).take_while(|&day| day <= last).collect()
}

#[cfg(test)]
mod tests;
