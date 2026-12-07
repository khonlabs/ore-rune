//! The demo's calendar service: each demo account's calendars in Ore's memory, kept as a calendar
//! service keeps them, so the whole calendar runs on them as on a Google account's. The account
//! has its own calendar, its team's and the holidays it follows, in the service's colours, with
//! the weeks around the day Ore opened on them ([`events`]). Two colleagues' calendars and a lunch
//! club's are shared with it, to add by their ids, and the colleagues' tell Find a Time when they
//! are busy. What changes on them is forgotten when Ore quits.

mod events;

use std::collections::BTreeMap;

use ore_calendar::event::{Conference, Reminder, ReminderMethod};
use ore_calendar::{AccessRole, Calendar, CalendarId, Palette, Swatch};
use ore_core::Account;
use ore_sync::demo::DemoCalendar;
use ore_ui::format;

/// The team calendar the demo account writes on, beside its own.
const TEAM: &str = "team@group.calendar.demo.example";

/// The holidays the demo account follows.
const HOLIDAYS: &str = "th.holiday@group.v.calendar.demo.example";

/// Ploy's own calendar, shared with the demo account: added by their address.
const PLOY_CALENDAR: &str = "ploy@ore.example";

/// Mika's own calendar, shared with the demo account the same way.
const MIKA_CALENDAR: &str = "mika@ore.example";

/// The lunch club's calendar, shared with the demo account: added by its ID.
const LUNCH_CLUB: &str = "lunch.club@group.calendar.demo.example";

/// The calendar service of `owner`, a demo account, read by its clock, with the weeks around now
/// on its calendars and on those shared with it.
pub(crate) fn calendar(owner: &Account) -> DemoCalendar {
    let service = DemoCalendar::new(calendars(owner), format::now).with_palette(palette()).with_shared(shared(owner));
    for (calendar, event) in events::around(owner, format::now(), &format::zone()) {
        service.put(&calendar, event);
    }
    service
}

/// `owner`'s calendars as its service lists them: its own, its team's, and the holidays.
fn calendars(owner: &Account) -> Vec<Calendar> {
    let zone = format::zone().iana_name().map(str::to_owned);
    let listed = |remote: &str, summary: &str, access, background: &str| Calendar {
        zone: zone.clone(),
        background: Some(background.to_owned()),
        foreground: Some("#000000".to_owned()),
        access,
        ..Calendar::new(CalendarId::default(), owner.id, remote, summary)
    };
    let own = Calendar {
        primary: true,
        default_reminders: vec![Reminder { method: ReminderMethod::Popup, minutes: 10 }],
        conference_types: vec![Conference::GOOGLE_MEET.to_owned()],
        ..listed(&owner.email, &owner.email, AccessRole::Owner, "#9a9cff")
    };
    let team = Calendar {
        conference_types: vec![Conference::GOOGLE_MEET.to_owned()],
        ..listed(TEAM, "Team", AccessRole::Writer, "#42d692")
    };
    let holidays = Calendar {
        zone: Some("Asia/Bangkok".to_owned()),
        details: Some("Holidays and observances in Thailand".to_owned()),
        ..listed(HOLIDAYS, "Holidays in Thailand", AccessRole::Reader, "#ac725e")
    };
    vec![own, team, holidays]
}

/// The calendars shared with `owner`, which it may add to its list: two colleagues', and the lunch
/// club's.
fn shared(owner: &Account) -> Vec<Calendar> {
    let shared = |remote: &str, summary: &str, background: &str| Calendar {
        zone: Some("Asia/Bangkok".to_owned()),
        background: Some(background.to_owned()),
        foreground: Some("#000000".to_owned()),
        access: AccessRole::Reader,
        ..Calendar::new(CalendarId::default(), owner.id, remote, summary)
    };
    let lunch = Calendar {
        details: Some("Where the lunch club eats each week".to_owned()),
        ..shared(LUNCH_CLUB, "Lunch Club", "#fad165")
    };
    vec![shared(PLOY_CALENDAR, PLOY_CALENDAR, "#f691b2"), shared(MIKA_CALENDAR, MIKA_CALENDAR, "#9fc6e7"), lunch]
}

/// The service's colours, as Google Calendar gives them.
fn palette() -> Palette {
    let swatches = |colours: &[(&str, &str)]| -> BTreeMap<String, Swatch> {
        let swatch = |background: &str| Swatch { background: background.to_owned(), foreground: "#1d1d1d".to_owned() };
        colours.iter().map(|(id, background)| ((*id).to_owned(), swatch(background))).collect()
    };
    Palette {
        events: swatches(&[
            ("1", "#a4bdfc"),
            ("2", "#7ae7bf"),
            ("3", "#dbadff"),
            ("4", "#ff887c"),
            ("5", "#fbd75b"),
            ("6", "#ffb878"),
            ("7", "#46d6db"),
            ("8", "#e1e1e1"),
            ("9", "#5484ed"),
            ("10", "#51b749"),
            ("11", "#dc2127"),
        ]),
        calendars: swatches(&[
            ("1", "#ac725e"),
            ("2", "#d06b64"),
            ("3", "#f83a22"),
            ("4", "#fa573c"),
            ("5", "#ff7537"),
            ("6", "#ffad46"),
            ("7", "#42d692"),
            ("8", "#16a765"),
            ("9", "#7bd148"),
            ("10", "#b3dc6c"),
            ("11", "#fbe983"),
            ("12", "#fad165"),
            ("13", "#92e1c0"),
            ("14", "#9fe1e7"),
            ("15", "#9fc6e7"),
            ("16", "#4986e7"),
            ("17", "#9a9cff"),
            ("18", "#b99aff"),
            ("19", "#c2c2c2"),
            ("20", "#cabdbf"),
            ("21", "#cca6ac"),
            ("22", "#f691b2"),
            ("23", "#cd74e6"),
            ("24", "#a47ae2"),
        ]),
    }
}

#[cfg(test)]
mod tests;
