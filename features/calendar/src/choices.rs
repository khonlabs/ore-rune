//! How the person likes their calendar laid out, in Settings › Calendar and the View menu: the
//! day weeks start on, whether the week view keeps its weekends, how many days the custom view
//! lays out, whether the month view numbers
//! its weeks, the hours of the working day, a second time zone beside the hours, whether declined
//! invitations stay on the calendar, and how tall an hour is. The host keeps them between
//! launches, in the plain terms each names itself by, and hands them back as Ore starts.

use jiff::civil::Weekday;

/// The person's calendar choices, each at its default until they change it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CalendarChoices {
    pub week_start: WeekStart,
    /// Saturday and Sunday in the week view.
    pub weekends: bool,
    pub custom_days: CustomDays,
    /// Each week's number beside it in the month view.
    pub week_numbers: bool,
    /// Each day of the year view shaded by how busy it is, as Apple Calendar can; plain, as a wall
    /// calendar is, until the person turns it on.
    pub busy_year: bool,
    pub working_hours: WorkingHours,
    /// The IANA name of a zone whose hours run beside the person's own in the day and week views.
    pub second_zone: Option<String>,
    /// Invitations the person said no to stay on the calendar, struck through.
    pub declined: bool,
    /// Events that have ended show faded, as Google Calendar's "Reduce the brightness of past
    /// events" has them.
    pub dim_past: bool,
    pub hour_height: HourHeight,
}

impl CalendarChoices {
    /// The defaults: weeks as the person's region starts them, with weekends and without numbers;
    /// a custom view of four days; a plain year; a working day of 08:00 to 18:00; no second zone; declined invitations shown; past events
    /// faded; an hour at its actual size.
    pub const DEFAULT: Self = Self {
        week_start: WeekStart::System,
        weekends: true,
        custom_days: CustomDays::Four,
        week_numbers: false,
        busy_year: false,
        working_hours: WorkingHours::DEFAULT,
        second_zone: None,
        declined: true,
        dim_past: true,
        hour_height: HourHeight::ACTUAL_SIZE,
    };

    pub fn apply(&mut self, choice: CalendarChoice) {
        match choice {
            CalendarChoice::WeekStart(start) => self.week_start = start,
            CalendarChoice::Weekends(on) => self.weekends = on,
            CalendarChoice::CustomDays(days) => self.custom_days = days,
            CalendarChoice::WeekNumbers(on) => self.week_numbers = on,
            CalendarChoice::BusyYear(on) => self.busy_year = on,
            CalendarChoice::WorkingHours(hours) => self.working_hours = hours,
            CalendarChoice::SecondZone(zone) => self.second_zone = zone,
            CalendarChoice::Declined(on) => self.declined = on,
            CalendarChoice::DimPast(on) => self.dim_past = on,
            CalendarChoice::HourHeight(height) => self.hour_height = height,
        }
    }
}

impl Default for CalendarChoices {
    fn default() -> Self {
        Self::DEFAULT
    }
}

/// One calendar choice the person made, which [`CalendarChoices::apply`] takes in.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CalendarChoice {
    WeekStart(WeekStart),
    Weekends(bool),
    CustomDays(CustomDays),
    WeekNumbers(bool),
    BusyYear(bool),
    WorkingHours(WorkingHours),
    SecondZone(Option<String>),
    Declined(bool),
    DimPast(bool),
    HourHeight(HourHeight),
}

/// The day the person's weeks start on.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum WeekStart {
    /// The one the region of the system's language starts weeks on: Sunday in Thailand and the
    /// United States, Monday in most of Europe.
    #[default]
    System,
    Sunday,
    Monday,
    Saturday,
}

impl WeekStart {
    /// Every choice, in the order Settings offers them.
    pub const ALL: [Self; 4] = [Self::System, Self::Sunday, Self::Monday, Self::Saturday];

    /// What Settings calls it.
    pub fn title(self) -> &'static str {
        match self {
            Self::System => "System Setting",
            Self::Sunday => "Sunday",
            Self::Monday => "Monday",
            Self::Saturday => "Saturday",
        }
    }

    /// The name it is kept under. Never changed: a choice an earlier Ore kept reads by it.
    pub fn name(self) -> &'static str {
        match self {
            Self::System => "system",
            Self::Sunday => "sunday",
            Self::Monday => "monday",
            Self::Saturday => "saturday",
        }
    }

    /// The choice kept as `name`, if it is one.
    pub fn named(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|start| start.name() == name)
    }

    /// The weekday weeks start on; `languages` are the system's, most preferred first, as BCP 47
    /// tags (`en-US`), whose first region decides [`WeekStart::System`].
    pub fn weekday(self, languages: &[String]) -> Weekday {
        match self {
            Self::System => languages
                .iter()
                .find_map(|tag| region(tag))
                .map_or(Weekday::Monday, |region| region_week_start(&region)),
            Self::Sunday => Weekday::Sunday,
            Self::Monday => Weekday::Monday,
            Self::Saturday => Weekday::Saturday,
        }
    }
}

/// The region a BCP 47 tag names, upper case: `US` in `en-US`, `TW` in `zh-Hant-TW`, `419` in
/// `es-419`; none in a tag of a language alone.
fn region(tag: &str) -> Option<String> {
    let mut subtags = tag.split(['-', '_']).skip(1);
    let mut next = subtags.next()?;
    // A script (`Hant`) may come between the language and the region.
    if next.len() == 4 && next.bytes().all(|byte| byte.is_ascii_alphabetic()) {
        next = subtags.next()?;
    }
    let is_region = (next.len() == 2 && next.bytes().all(|byte| byte.is_ascii_alphabetic()))
        || (next.len() == 3 && next.bytes().all(|byte| byte.is_ascii_digit()));
    is_region.then(|| next.to_ascii_uppercase())
}

/// The day weeks start on in `region`, from the Unicode CLDR's week data: Monday wherever it lists
/// no other day.
fn region_week_start(region: &str) -> Weekday {
    const SUNDAY: &[&str] = &[
        "AG", "AS", "BD", "BR", "BS", "BT", "BW", "BZ", "CA", "CO", "DM", "DO", "ET", "GT", "GU", "HK", "HN", "ID",
        "IL", "IN", "JM", "JP", "KE", "KH", "KR", "LA", "MH", "MM", "MO", "MT", "MX", "MZ", "NI", "NP", "PA", "PE",
        "PH", "PK", "PR", "PT", "PY", "SA", "SG", "SV", "TH", "TT", "TW", "UM", "US", "VE", "VI", "WS", "YE", "ZA",
        "ZW",
    ];
    const SATURDAY: &[&str] =
        &["AE", "AF", "BH", "DJ", "DZ", "EG", "IQ", "IR", "JO", "KW", "LY", "OM", "QA", "SD", "SY"];
    if SUNDAY.contains(&region) {
        Weekday::Sunday
    } else if SATURDAY.contains(&region) {
        Weekday::Saturday
    } else if region == "MV" {
        Weekday::Friday
    } else {
        Weekday::Monday
    }
}

/// How many days the custom view lays out side by side, from the day the person went to, as
/// Google Calendar's custom view does: two to seven, four until they pick another.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum CustomDays {
    Two,
    Three,
    #[default]
    Four,
    Five,
    Six,
    Seven,
}

impl CustomDays {
    /// Every choice, fewest first, in the order Settings offers them.
    pub const ALL: [Self; 6] = [Self::Two, Self::Three, Self::Four, Self::Five, Self::Six, Self::Seven];

    /// How many days.
    pub fn count(self) -> i32 {
        match self {
            Self::Two => 2,
            Self::Three => 3,
            Self::Four => 4,
            Self::Five => 5,
            Self::Six => 6,
            Self::Seven => 7,
        }
    }

    /// What the header, the View menu and Settings call the view: "4 Days".
    pub fn title(self) -> &'static str {
        match self {
            Self::Two => "2 Days",
            Self::Three => "3 Days",
            Self::Four => "4 Days",
            Self::Five => "5 Days",
            Self::Six => "6 Days",
            Self::Seven => "7 Days",
        }
    }

    /// The name it is kept under: its count. Never changed: a choice an earlier Ore kept reads by
    /// it.
    pub fn name(self) -> &'static str {
        match self {
            Self::Two => "2",
            Self::Three => "3",
            Self::Four => "4",
            Self::Five => "5",
            Self::Six => "6",
            Self::Seven => "7",
        }
    }

    /// The choice kept as `name`, if it is one.
    pub fn named(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|days| days.name() == name)
    }
}

/// The hours of the working day, which the day and week views open at and leave unshaded: from
/// the start of one hour, 00:00 to 23:00, up to the start of a later one, 01:00 to 24:00.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct WorkingHours {
    start: u8,
    end: u8,
}

impl WorkingHours {
    /// 08:00 to 18:00.
    pub const DEFAULT: Self = Self { start: 8, end: 18 };

    /// From `start` to `end`, each brought within the day and the end after the start.
    pub fn new(start: u8, end: u8) -> Self {
        let start = start.min(23);
        Self { start, end: end.clamp(start + 1, 24) }
    }

    pub fn start(self) -> u8 {
        self.start
    }

    pub fn end(self) -> u8 {
        self.end
    }

    /// Starting at `start`, the end moved after it when it no longer is.
    pub fn starting(self, start: u8) -> Self {
        Self::new(start, self.end)
    }

    /// Ending at `end`, as long as it comes after the start.
    pub fn ending(self, end: u8) -> Self {
        Self::new(self.start, end)
    }

    /// Whether `hour` of the day, 0 to 23, is a working one.
    pub fn holds(self, hour: u8) -> bool {
        (self.start..self.end).contains(&hour)
    }
}

impl Default for WorkingHours {
    fn default() -> Self {
        Self::DEFAULT
    }
}

/// How tall an hour is in the day and week views, in points: View › Zoom In and Zoom Out step
/// through [`HourHeight::STEPS`]. One for the whole app, like the size of a message's text.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct HourHeight(u8);

impl HourHeight {
    /// Every height, shortest first. All on the 8-point grid, so a quarter hour is a whole number
    /// of points.
    pub const STEPS: [u8; 7] = [32, 40, 48, 56, 64, 80, 96];

    /// Half an hour reads as a line of text and a time, and a working day fits a laptop's screen.
    pub const ACTUAL_SIZE: Self = Self(48);

    /// The step closest to `points`, the shorter of two as close.
    pub fn nearest(points: u32) -> Self {
        let distance = |step: u8| u32::from(step).abs_diff(points);
        let step = Self::STEPS.into_iter().min_by_key(|&step| (distance(step), step)).unwrap_or(Self::ACTUAL_SIZE.0);
        Self(step)
    }

    pub fn points(self) -> f32 {
        f32::from(self.0)
    }

    /// The whole points it is kept as.
    pub fn whole(self) -> u32 {
        u32::from(self.0)
    }

    /// The next step taller, if there is one.
    pub fn taller(self) -> Option<Self> {
        Self::STEPS.into_iter().find(|&step| step > self.0).map(Self)
    }

    /// The next step shorter, if there is one.
    pub fn shorter(self) -> Option<Self> {
        Self::STEPS.into_iter().rev().find(|&step| step < self.0).map(Self)
    }

    pub fn is_actual_size(self) -> bool {
        self == Self::ACTUAL_SIZE
    }
}

impl Default for HourHeight {
    fn default() -> Self {
        Self::ACTUAL_SIZE
    }
}

#[cfg(test)]
mod tests;
