//! The times of day a sentence names, and which half of the day a time without one means.

/// A time of day the words name.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Clock {
    hour: i8,
    minute: i8,
    half: Half,
}

/// Which half of the day a time is in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Half {
    Am,
    Pm,
    /// On the 24-hour clock already.
    Day,
    /// Not said: what the part of the day makes of it, else the afternoon from 1 to 7 and the
    /// morning from 8 to 11.
    Guess,
}

/// A part of the day the words name: "tomorrow morning", "in the evening", "tonight".
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Part {
    Morning,
    Afternoon,
    /// The evening and the night, which goes on past midnight.
    Evening,
}

/// What a word of the title tells of a time without a half: those of its hours that are in this one
/// ("dinner" at 8, but not at 10).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Hint {
    pub(super) half: Half,
    /// The last hour it tells the half of, from 5 on.
    pub(super) last: i8,
}

/// The minutes in a day.
pub(super) const DAY: i32 = 24 * 60;

/// When the night has become the next morning: "tonight at 2am" is before it.
const NIGHT_ENDS: i32 = 6 * 60;

impl Part {
    /// When something in it starts with no time given, in minutes into the day.
    pub(super) fn usual(self) -> i32 {
        match self {
            Self::Morning => 9 * 60,
            Self::Afternoon => 13 * 60,
            Self::Evening => 19 * 60,
        }
    }
}

impl Clock {
    /// `hour`:`minute` in `half`, when they make a time.
    pub(super) fn new(hour: u32, minute: u32, half: Half) -> Option<Self> {
        let hours = match half {
            Half::Am | Half::Pm => 1..=12,
            Half::Day => 0..=23,
            Half::Guess => 0..=12,
        };
        let valid = hours.contains(&hour) && minute < 60;
        valid.then_some(Self { hour: hour as i8, minute: minute as i8, half })
    }

    /// Whether its half of the day was said.
    pub(super) fn is_sure(self) -> bool {
        self.half != Half::Guess
    }

    /// The same, its half told by `hint` where it wasn't said.
    pub(super) fn told_by(self, hint: Hint) -> Self {
        let is_told = !self.is_sure() && (5..=hint.last).contains(&self.hour);
        if is_told { Self { half: hint.half, ..self } } else { self }
    }

    /// Minutes into the day it is said of, `part` of which it is in when that was said too: past
    /// its end for a time after midnight of that day's night.
    pub(super) fn minutes(self, part: Option<Part>) -> i32 {
        in_the_night(self.on_the_day(part), part)
    }

    /// Minutes into the day, a time after midnight at its start.
    fn on_the_day(self, part: Option<Part>) -> i32 {
        let hour = i32::from(self.hour);
        let hour = match (self.half, part) {
            (Half::Day, _) => hour,
            (Half::Am, _) | (Half::Guess, Some(Part::Morning)) => hour % 12,
            (Half::Pm, _) | (Half::Guess, Some(Part::Afternoon)) => hour % 12 + 12,
            // At night, 12 is midnight and 1 to 4 are after it.
            (Half::Guess, Some(Part::Evening)) if matches!(hour, 1..=4 | 12) => hour % 12,
            (Half::Guess, Some(Part::Evening)) => hour + 12,
            (Half::Guess, None) if matches!(hour, 1..=7) => hour + 12,
            (Half::Guess, None) => hour,
        };
        hour * 60 + i32::from(self.minute)
    }

    /// Minutes into the day on the 12-hour clock: what is left once its half is taken away.
    fn twelve(self) -> i32 {
        i32::from(self.hour % 12) * 60 + i32::from(self.minute)
    }

    /// The minutes into the day of `start` and of `end`, which comes after it, the next day when it
    /// must. A guessed start takes the end's half when it comes before it there ("3-4pm", and
    /// "11-1pm" from 11:00), and a guessed end the first half that comes after the start.
    pub(super) fn span(start: Self, end: Self, part: Option<Part>) -> (i32, i32) {
        let end_said = end.is_sure().then(|| end.on_the_day(None));
        let from = match end_said {
            Some(end) if !start.is_sure() => {
                let afternoon = if end >= DAY / 2 { DAY / 2 } else { 0 };
                let same = start.twelve() + afternoon;
                if same < end { same } else { start.twelve() + DAY / 2 - afternoon }
            }
            _ => start.on_the_day(part),
        };
        let to = end_said.unwrap_or_else(|| {
            let twelve = end.twelve();
            [twelve, twelve + DAY / 2].into_iter().find(|&end| end > from).unwrap_or(twelve + DAY)
        });
        let length = if to <= from { to + DAY - from } else { to - from };
        let from = in_the_night(from, part);
        (from, from + length)
    }
}

/// `minutes` into a day, or into the next when they are said of the day's evening and come before
/// morning.
fn in_the_night(minutes: i32, part: Option<Part>) -> i32 {
    if part == Some(Part::Evening) && minutes < NIGHT_ENDS { minutes + DAY } else { minutes }
}
