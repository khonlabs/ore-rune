//! Settings › Calendar: how the calendar lays out its weeks and days, the custom view's included, a second time zone beside
//! its hours, whether invitations the person declined stay on it, and whether past events fade. Settings shows it as one of
//! its pages; each choice takes effect as it is made ([`CalendarHost::make_calendar_choice`]).

use std::sync::LazyLock;

use ore_calendar::zones::{city, region, world_zones};
use ore_ui::settings::{section, setting};
use ore_ui::space;
use rune::{El, col, row, text};
use rune_kit::{Combobox, ComboboxOption, ComboboxState, Kit, Select, SelectOption, Switch};

use crate::when::hour;
use crate::{CalendarChoice, CalendarHost, CustomDays, WeekStart, WorkingHours};

/// The zone choice that is none.
const NO_ZONE: &str = "none";

/// What the page has open over it: one of its menus, or the search over the world's zones.
#[derive(Debug, Default)]
pub(crate) struct SettingsMenus {
    menu: Option<Menu>,
    zones: ComboboxState,
}

impl SettingsMenus {
    /// Closes what is open, as Settings closes under it.
    pub(crate) fn close(&mut self) {
        self.menu = None;
        self.zones.close();
    }
}

/// One of the page's menus.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Menu {
    WeekStart,
    CustomDays,
    DayStarts,
    DayEnds,
}

impl Menu {
    /// What it chooses.
    fn label(self) -> &'static str {
        match self {
            Self::WeekStart => "Week starts on",
            Self::CustomDays => "Custom view",
            Self::DayStarts => "Day starts at",
            Self::DayEnds => "Day ends at",
        }
    }

    /// The key of its control.
    fn key(self) -> &'static str {
        match self {
            Self::WeekStart => "calendar-week-start",
            Self::CustomDays => "calendar-custom-days",
            Self::DayStarts => "calendar-day-starts",
            Self::DayEnds => "calendar-day-ends",
        }
    }
}

/// The page, what it has open laid over it in `layer`.
pub fn settings_page<H: CalendarHost>(host: &H, k: &Kit, layer: &mut Vec<El>) -> El {
    let choices = host.calendar_choices();
    let layout = vec![
        week_start(host, k, layer),
        switch::<H>(
            k,
            ("Show weekends", "Saturday and Sunday in the week view."),
            choices.weekends,
            CalendarChoice::Weekends,
        ),
        custom_days(host, k, layer),
        switch::<H>(
            k,
            ("Show week numbers", "Each week’s number in the month view."),
            choices.week_numbers,
            CalendarChoice::WeekNumbers,
        ),
        switch::<H>(
            k,
            ("Shade busy days", "Each day of the year view shaded by how many events it has."),
            choices.busy_year,
            CalendarChoice::BusyYear,
        ),
        working_hours(host, k, layer),
    ];
    let declined = switch::<H>(
        k,
        ("Show declined events", "Invitations you said no to stay on the calendar, struck through."),
        choices.declined,
        CalendarChoice::Declined,
    );
    let dim_past = switch::<H>(
        k,
        ("Dim past events", "Events that have ended show faded."),
        choices.dim_past,
        CalendarChoice::DimPast,
    );
    col()
        .w_full()
        .gap(space::LG)
        .child(section(k, "Layout", layout))
        .child(section(k, "Time Zones", vec![second_zone(host, k, layer)]))
        .child(section(k, "Events", vec![declined, dim_past]))
}

fn week_start<H: CalendarHost>(host: &H, k: &Kit, layer: &mut Vec<El>) -> El {
    let options = WeekStart::ALL.map(|start| SelectOption::new(start.name(), start.title()));
    let chosen = host.calendar_choices().week_start.name();
    let control = menu(host, Menu::WeekStart, &options, chosen, k, layer, |host: &mut H, id| {
        if let Some(start) = WeekStart::named(id) {
            host.make_calendar_choice(CalendarChoice::WeekStart(start));
        }
    });
    setting(k, Menu::WeekStart.label(), "The first day of each week in the week, month and year views.", control)
}

/// How many days the custom view lays out.
fn custom_days<H: CalendarHost>(host: &H, k: &Kit, layer: &mut Vec<El>) -> El {
    let options = CustomDays::ALL.map(|days| SelectOption::new(days.name(), days.title()));
    let chosen = host.calendar_choices().custom_days.name();
    let control = menu(host, Menu::CustomDays, &options, chosen, k, layer, |host: &mut H, id| {
        if let Some(days) = CustomDays::named(id) {
            host.make_calendar_choice(CalendarChoice::CustomDays(days));
        }
    });
    setting(k, Menu::CustomDays.label(), "How many days the custom view shows, from the day you go to.", control)
}

/// The start and the end of the working day, each on the hour, the end after the start.
fn working_hours<H: CalendarHost>(host: &H, k: &Kit, layer: &mut Vec<El>) -> El {
    let hours = host.calendar_choices().working_hours;
    let starts: Vec<SelectOption> = (0..24).map(hour_option).collect();
    let ends: Vec<SelectOption> = (hours.start() + 1..=24).map(hour_option).collect();
    let start = hour_menu(host, Menu::DayStarts, &starts, hours.start(), WorkingHours::starting, k, layer);
    let end = hour_menu(host, Menu::DayEnds, &ends, hours.end(), WorkingHours::ending, k, layer);
    let control = row().gap(space::XS).center_y().child(start).child(text("–").color(k.c.text_muted)).child(end);
    setting(k, "Working hours", "The day and week views open at the start and shade the hours outside them.", control)
}

fn hour_option(at: u8) -> SelectOption {
    SelectOption::new(at.to_string(), hour(at))
}

/// Menu `which`, of the hours in `options`, `chosen` picked; a choice moves the working day as
/// `moved` says.
fn hour_menu<H: CalendarHost>(
    host: &H,
    which: Menu,
    options: &[SelectOption],
    chosen: u8,
    moved: fn(WorkingHours, u8) -> WorkingHours,
    k: &Kit,
    layer: &mut Vec<El>,
) -> El {
    menu(host, which, options, &chosen.to_string(), k, layer, move |host: &mut H, id| {
        if let Ok(at) = id.parse() {
            let hours = moved(host.calendar_choices().working_hours, at);
            host.make_calendar_choice(CalendarChoice::WorkingHours(hours));
        }
    })
}

/// Menu `which`, of `options`, the one named `chosen` picked, the list laid over the page in
/// `layer` while open; `choose` makes the choice the person picks, by its name.
fn menu<H: CalendarHost>(
    host: &H,
    which: Menu,
    options: &[SelectOption],
    chosen: &str,
    k: &Kit,
    layer: &mut Vec<El>,
    choose: impl Fn(&mut H, &str) + Clone + 'static,
) -> El {
    Select::options(which.key(), options)
        .current(Some(chosen))
        .label(which.label())
        .open(host.calendar_half().settings.menu == Some(which))
        .on_toggle(move |host: &mut H| {
            let open = &mut host.calendar_half_mut().settings.menu;
            *open = if *open == Some(which) { None } else { Some(which) };
        })
        .on_close(|host: &mut H| host.calendar_half_mut().settings.menu = None)
        .on_choose(move |host: &mut H, id: &str, _| {
            host.calendar_half_mut().settings.menu = None;
            choose(host, id);
        })
        .build(k, layer)
}

/// A setting turned on or off, `words` its name and what it does; `choice` makes the flipped
/// choice. Keyed by what it chooses.
fn switch<H: CalendarHost>(k: &Kit, words: (&str, &str), on: bool, choice: fn(bool) -> CalendarChoice) -> El {
    let (name, detail) = words;
    let key = format!("calendar-{}", name.to_lowercase().replace(' ', "-"));
    let control = Switch::new(on)
        .label(name)
        .hide_label()
        .on_toggle(move |host: &mut H| host.make_calendar_choice(choice(!on)))
        .build(k)
        .key(key);
    setting(k, name, detail, control)
}

/// The second zone: none, or a city's, found by searching the world's.
fn second_zone<H: CalendarHost>(host: &H, k: &Kit, layer: &mut Vec<El>) -> El {
    let label = "Second time zone";
    let chosen = host.calendar_choices().second_zone.as_deref();
    let shown = chosen.map_or_else(|| "None".to_owned(), city);
    // The same look as the page's menus; the search opens from it.
    let trigger = Select::new::<&str>("calendar-second-zone-value", &[]).current(Some(&shown)).label(label).trigger(k);
    let control = Combobox::new("calendar-second-zone", &host.calendar_half().settings.zones, &ZONES, zones::<H>)
        .label(label)
        .current(Some(chosen.unwrap_or(NO_ZONE)))
        .trigger(trigger)
        .search_placeholder("Search cities")
        .empty_message("No city by that name")
        .on_choose(|host: &mut H, id: &str, _| {
            let zone = (id != NO_ZONE).then(|| id.to_owned());
            host.make_calendar_choice(CalendarChoice::SecondZone(zone));
        })
        .build(k, layer);
    setting(k, label, "Its hours beside yours in the day and week views, for working across zones.", control)
}

/// The zones the search goes through: none, then each city's, its region beside it.
static ZONES: LazyLock<Vec<ComboboxOption>> = LazyLock::new(|| {
    let none = ComboboxOption::new(NO_ZONE, "None");
    let cities =
        world_zones().iter().map(|&name| ComboboxOption::new(name, city(name)).detail(region(name).join(" › ")));
    std::iter::once(none).chain(cities).collect()
});

fn zones<H: CalendarHost>(host: &mut H) -> &mut ComboboxState {
    &mut host.calendar_half_mut().settings.zones
}

#[cfg(test)]
mod tests;
