//! The calendar: the half of the window beside the mail. Its pages ([`Page`]) are a day, a week, a
//! month, a year or a schedule of the days ahead ([`Kind`]); the person browses them ([`Browsing`])
//! and lays them out as they like ([`CalendarChoices`]).

#![forbid(unsafe_code)]

mod browsing;
mod choices;
mod page;

pub use browsing::{Aside, Browsing};
pub use choices::{CalendarChoice, CalendarChoices, HourHeight, WeekStart, WorkingHours};
pub use page::{Kind, Page, Weeks, month_and_year, stepped};
