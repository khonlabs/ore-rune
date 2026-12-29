//! The pages the calendar shows: a day, a week, six weeks of a month, a year, or the schedule's run
//! of days. Date arithmetic on the Gregorian grid alone (`ore_calendar::grid`), so the views, the
//! header and the mini month agree on what is on screen.
//!
//! The month and the year go on without end as they are scrolled: their page is then what is in
//! sight, and is of the month, or the year, halfway down it ([`Page::scrolled_to`]).

use jiff::civil::{Date, Weekday};
use jiff::tz::TimeZone;
use ore_calendar::describe::month_name;
use ore_calendar::grid::{self, month_start};
use ore_calendar::time::{Window, add_days};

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
}

impl Kind {
    /// Every view, in the header's order.
    pub const ALL: [Self; 5] = [Self::Day, Self::Week, Self::Month, Self::Year, Self::Schedule];

    /// What the header, the View menu and Settings' list of keys call it.
    pub fn title(self) -> &'static str {
        match self {
            Self::Day => "Day",
            Self::Week => "Week",
            Self::Month => "Month",
            Self::Year => "Year",
            Self::Schedule => "Schedule",
        }
    }

    /// The name element keys and the preferences know it by. Never changed: a view an earlier Ore
    /// kept reads by it, and one this Ore no longer has ("days") reads as none.
    pub fn name(self) -> &'static str {
        match self {
            Self::Day => "day",
            Self::Week => "week",
            Self::Month => "month",
            Self::Year => "year",
            Self::Schedule => "schedule",
        }
    }

    /// The view kept as `name`, if it is one.
    pub fn named(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|kind| kind.name() == name)
    }

    /// Whether its pages lay out each event at its time: the day and the week, which the hours of
    /// the working day and the height of an hour shape.
    pub fn has_hours(self) -> bool {
        matches!(self, Self::Day | Self::Week)
    }
}

/// How pages are made: the day weeks start on and whether they keep Saturday and Sunday.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Weeks {
    pub first: Weekday,
    /// Only the week view leaves weekends out: a month and a year keep whole weeks.
    pub weekends: bool,
}

/// How many weeks of the month view are in sight at once: every month whole, however its first and
/// last weeks fall.
pub(crate) const WEEKS_IN_SIGHT: i32 = 6;

/// The days one page of a view lays out, made around the day the person went to.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Page {
    kind: Kind,
    anchor: Date,
    /// The day of the month the person went to, which a step by months keeps to where a month is
    /// long enough, as a caret keeps to its column past a shorter line: from 31 January, 28 February
    /// and then 31 March.
    day_of_month: i8,
    weeks: Weeks,
    /// The first day in sight, where the person scrolled the month or the year there; None as the
    /// page opens.
    scrolled: Option<Date>,
    /// First to last, in order. A week without its weekends leaves them out; a month holds the weeks
    /// in sight, the days of the months beside it among them.
    days: Vec<Date>,
}

impl Page {
    /// The page of `kind` that holds `anchor`, its weeks made as `weeks` says.
    pub fn new(kind: Kind, anchor: Date, weeks: Weeks) -> Self {
        let days = match kind {
            Kind::Day => vec![anchor],
            Kind::Week => grid::week(anchor, weeks.first, weeks.weekends),
            Kind::Month => days_from(grid::week_start(anchor.first_of_month(), weeks.first), WEEKS_IN_SIGHT),
            Kind::Year => run(anchor.first_of_year(), anchor.last_of_year()),
            Kind::Schedule => run(anchor, add_days(anchor, SCHEDULE_DAYS - 1)),
        };
        Self { kind, anchor, day_of_month: anchor.day(), weeks, scrolled: None, days }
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

    /// The page `steps` on (back, when negative), made the same way: a day, a week, a month or a
    /// year at a time, the schedule by its own length.
    pub fn stepped(&self, steps: i32) -> Self {
        let on = |anchor| Self::new(self.kind, anchor, self.weeks);
        let days_on = |days| on(add_days(self.anchor, steps.saturating_mul(days)));
        let months_on = |months| {
            let month = month_start(self.anchor, steps.saturating_mul(months));
            let day = self.day_of_month.min(month.days_in_month());
            Self { day_of_month: self.day_of_month, ..on(add_days(month, i32::from(day) - 1)) }
        };
        match self.kind {
            Kind::Day => days_on(1),
            Kind::Week => days_on(7),
            Kind::Schedule => days_on(SCHEDULE_DAYS),
            Kind::Month => months_on(1),
            Kind::Year => months_on(12),
        }
    }

    /// The month or the year with `top` the first day in sight and `middle` the one halfway down:
    /// the page is of `middle`'s month, or year, as if the person had stepped there. A page of
    /// another view stays as it is.
    pub fn scrolled_to(&self, top: Date, middle: Date) -> Self {
        let years = i32::from(middle.year()) - i32::from(self.anchor.year());
        let months = i32::from(middle.month()) - i32::from(self.anchor.month());
        let page = match self.kind {
            Kind::Month => Self { days: days_from(top, WEEKS_IN_SIGHT), ..self.stepped(12 * years + months) },
            Kind::Year => self.stepped(years),
            Kind::Day | Kind::Week | Kind::Schedule => return self.clone(),
        };
        Self { scrolled: Some(top), ..page }
    }

    /// The page with its weeks made as `weeks` says: scrolled to where it was, where the person had
    /// scrolled it.
    pub fn with_weeks(&self, weeks: Weeks) -> Self {
        let page = Self { day_of_month: self.day_of_month, ..Self::new(self.kind, self.anchor, weeks) };
        match (self.kind, self.scrolled) {
            (Kind::Month, Some(top)) => {
                let top = grid::week_start(top, weeks.first);
                Self { days: days_from(top, WEEKS_IN_SIGHT), scrolled: Some(top), ..page }
            }
            (_, scrolled) => Self { scrolled, ..page },
        }
    }

    /// The first day in sight, where the person scrolled the month or the year there; None while the
    /// page stands as it opens.
    pub fn scrolled(&self) -> Option<Date> {
        self.scrolled
    }

    /// From the first day's midnight to the midnight after the last, in `zone`.
    pub fn window(&self, zone: &TimeZone) -> Window {
        Window::days(self.first(), self.last(), zone)
    }

    /// What a view reads to draw the page: the page and the ones either side of it, so a step to
    /// the next finds its events read already. A month reads whole months beside those in sight, so
    /// scrolling it week by week asks for more a month at a time.
    pub fn reading_window(&self, zone: &TimeZone) -> Window {
        let (first, last) = match self.kind {
            Kind::Month => (
                grid::week_start(month_start(self.first(), -1), self.weeks.first),
                month_start(self.last(), 1).last_of_month(),
            ),
            Kind::Day | Kind::Week | Kind::Year | Kind::Schedule => (self.stepped(-1).first(), self.stepped(1).last()),
        };
        Window::days(first, last, zone)
    }

    /// What the header calls the page: "9 December 2026" for a day; for a week or a schedule,
    /// "December 2026" within a month, "Nov – Dec 2026" across two and "Dec 2026 – Jan 2027"
    /// across years; the month for a month; "2026" for a year.
    pub fn title(&self) -> String {
        match self.kind {
            Kind::Day => ore_calendar::describe::long_date(self.anchor),
            Kind::Week | Kind::Schedule => {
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
    /// number of a week; the day a schedule starts on. A month and a year need nothing more.
    pub fn subtitle(&self, today: Date) -> Option<String> {
        match self.kind {
            Kind::Day => {
                let weekday = ore_calendar::describe::weekday_name(self.anchor.weekday());
                Some(if self.anchor == today { format!("{weekday} · Today") } else { weekday.to_owned() })
            }
            Kind::Week => grid::week_number(&self.days).map(|number| format!("Week {number}")),
            Kind::Schedule => Some(format!("From {}", self.anchor.strftime("%a %-d %b"))),
            Kind::Month | Kind::Year => None,
        }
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

/// The days of `weeks` weeks of the month view, from `first`, the first day of one.
pub(crate) fn days_from(first: Date, weeks: i32) -> Vec<Date> {
    run(first, add_days(first, 7 * weeks - 1))
}

/// Every day from `first` through `last`.
fn run(first: Date, last: Date) -> Vec<Date> {
    first.series(jiff::Span::new().days(1)).take_while(|&day| day <= last).collect()
}

#[cfg(test)]
mod tests;
