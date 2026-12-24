//! When the event happens, as the editor shows it: all day or at a time, its start and end on the
//! person's clock, and how it repeats; that one event of a series repeats as its series does, and
//! the zone its time was written in when that reads otherwise than the person's.

use ore_calendar::draft::Repeating;
use ore_calendar::repeat::Repeat;
use ore_calendar::zones::city;
use ore_ui::{icons, space};
use rune::{El, col, row};
use rune_kit::{DateField, SelectOption, Switch, TimeField};

use super::sections::{Sections, labelled, note, section as titled};
use super::{Bound, Editor, KEY, Menu, change, custom_repeat, edit};
use crate::CalendarHost;
use crate::values::{date_value, weekday};

/// The repeat choice that is none; the one that is the series' own when it is none of the presets;
/// and the one that opens the sheet to build one's own.
const NEVER: &str = "never";
const OWN: &str = "own";
const CUSTOM: &str = "custom";
/// How wide a time field is: its hour and minute, never squeezed by the date beside it.
const TIME_WIDTH: f32 = 9.0 * space::GRID;

/// The section, its menu and the date pickers laid over the window in `layer`.
pub(super) fn section<H: CalendarHost>(sections: &Sections<H>, layer: &mut Vec<El>) -> El {
    let k = sections.kit();
    let host = sections.host;
    let draft = &sections.editor.draft;
    let zone = host.calendar_half().zone();
    let may = sections.permissions().edit_details;
    let all_day = draft.event().time.is_all_day();
    let switch = Switch::new(all_day)
        .label("All day")
        .hide_label()
        .disabled(!may)
        .on_toggle(move |host: &mut H| {
            change(host, |draft, host| draft.set_all_day(!all_day, host.calendar_half().zone()));
        })
        .build(k)
        .key(format!("{KEY}-all-day"));
    let mut parts = vec![
        labelled(k, "All day", switch),
        labelled(k, "Starts", bound(sections, Bound::Start, may, layer)),
        labelled(k, "Ends", bound(sections, Bound::End, may, layer)),
    ];
    match draft.repeating(zone) {
        Some(repeating) => parts.push(labelled(k, "Repeat", repeat(sections, &repeating, may, layer))),
        None => parts.push(note(k, &icons::REPEAT, "Part of a repeating event").key(format!("{KEY}-instance"))),
    }
    if let Some(name) = draft.other_zone(zone) {
        let words = format!("Written in {} time", city(name));
        parts.push(note(k, &icons::GLOBE, &words).key(format!("{KEY}-zone")));
    }
    titled(k, "When", "when", parts)
}

/// The day the event starts or ends, and its time but for an all-day event's; the end can't be
/// set before the start.
fn bound<H: CalendarHost>(sections: &Sections<H>, which: Bound, may: bool, layer: &mut Vec<El>) -> El {
    let k = sections.kit();
    let editor = sections.editor;
    let browsing = sections.host.calendar_half().browsing();
    let fields = editor.fields.bound(which);
    let (name, words) = match which {
        Bound::Start => ("starts", "Start"),
        Bound::End => ("ends", "End"),
    };
    let mut day = DateField::new(&fields.day)
        .key(format!("{KEY}-{name}-day"))
        .label(format!("{words} date"))
        .allow_empty(false)
        .width(None)
        .first_day_of_week(weekday(browsing.weeks().first))
        .disabled(!may)
        .on_edit(move |host: &mut H| &mut host.calendar_half_mut().editor.fields_mut().bound_mut(which).day)
        .on_commit(move |host: &mut H, _| take(host, which));
    if let Some(today) = date_value(browsing.today()) {
        day = day.today(today);
    }
    if let (Bound::End, Some(first)) = (which, editor.fields.bound(Bound::Start).day.value()) {
        day = day.min(first);
    }
    // The date takes what the time leaves, so both fit the panel.
    let mut parts = vec![col().grow(1.0).min_w(0.0).child(day.build(k, layer))];
    if !editor.draft.event().time.is_all_day() {
        let time = TimeField::new(&fields.time)
            .key(format!("{KEY}-{name}-time"))
            .label(format!("{words} time"))
            .allow_empty(false)
            .leading_icon(false)
            .width(Some(TIME_WIDTH))
            .disabled(!may)
            .on_edit(move |host: &mut H| &mut host.calendar_half_mut().editor.fields_mut().bound_mut(which).time)
            .on_commit(move |host: &mut H, _| take(host, which))
            .build(k);
        parts.push(time);
    }
    row().w_full().gap(space::XS).center_y().children(parts)
}

/// Hands the draft the start or end the person set.
fn take<H: CalendarHost>(host: &mut H, which: Bound) {
    edit(host, |editor: &mut Editor, host| editor.take_time(which, host.calendar_half().zone()));
}

/// How the event repeats: never, one of the presets, read from its first day, or the series' own
/// way when it is none of them, which stays unless another is chosen; Custom… builds one.
fn repeat<H: CalendarHost>(sections: &Sections<H>, repeating: &Repeating, may: bool, layer: &mut Vec<El>) -> El {
    let draft = &sections.editor.draft;
    let first = draft.first_day(sections.host.calendar_half().zone());
    let mut options = vec![SelectOption::new(NEVER, "Never")];
    options.extend(Repeat::ALL.map(|repeat| SelectOption::new(repeat_name(repeat), repeat.label(first))));
    let chosen = match repeating {
        Repeating::Never => NEVER,
        Repeating::Preset(repeat) => repeat_name(*repeat),
        Repeating::Custom(words) => {
            options.push(SelectOption::new(OWN, words.clone()));
            OWN
        }
    };
    options.push(SelectOption::new(CUSTOM, "Custom…"));
    let menu = sections.menu(Menu::Repeat, &options, chosen, |host: &mut H, id| {
        let repeat = match id {
            NEVER => None,
            OWN => return,
            CUSTOM => {
                custom_repeat::open(host);
                return;
            }
            id => match Repeat::ALL.into_iter().find(|&repeat| repeat_name(repeat) == id) {
                Some(repeat) => Some(repeat),
                None => return,
            },
        };
        change(host, |draft, host| draft.set_repeat(repeat, host.calendar_half().zone()));
    });
    menu.disabled(!may).build(sections.kit(), layer)
}

/// The name a repeat is chosen by in the menu.
fn repeat_name(repeat: Repeat) -> &'static str {
    match repeat {
        Repeat::Daily => "daily",
        Repeat::Weekdays => "weekdays",
        Repeat::Weekly => "weekly",
        Repeat::MonthlyOnDate => "monthly-on-date",
        Repeat::MonthlyOnWeekday => "monthly-on-weekday",
        Repeat::Annually => "annually",
    }
}

#[cfg(test)]
mod tests;
