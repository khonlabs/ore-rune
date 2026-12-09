//! The sheet that builds a repeat of the person's own, opened by the Repeat menu's Custom…: every
//! so many days, weeks, months or years; on which weekdays, or which of its first day's days in
//! the month; and when it stops. It reads the repeat back in words as it is built. Done gives it
//! to the event; Cancel and Escape leave the event as it was.
//!
//! The repeat being built is what the editor lays over the window ([`Over::CustomRepeat`]); every
//! rule about it lives in the domain's [`CustomRepeat`].

use jiff::civil::{Date, Weekday};
use ore_calendar::describe::weekday_name;
use ore_calendar::repeat::{CustomRepeat, MonthlyOn, Stop};
use ore_calendar::rule::Frequency;
use ore_ui::{space, widgets};
use rune::{El, Tx, col, row, text};
use rune_kit::{
    Button, ButtonVariant, DateField, DateFieldState, Dialog, Kit, NumberField, NumberFieldState, RadioGroup,
    RadioItem, SegmentedControl,
};

use super::sections::{labelled, labelled_choices};
use super::{Editor, KEY, Over, edit};
use crate::CalendarHost;
use crate::values::{date, date_value, weekday};

/// How wide the sheet is: room for a label, and four ways it repeats named in full beside it.
const WIDTH: f32 = 54.0 * space::GRID;
/// A weekday's toggle, square.
const DAY: f32 = 3.5 * space::GRID;
/// How wide a number's field is: three digits and its stepper.
const NUMBER_WIDTH: f32 = 12.0 * space::GRID;
/// The ways it repeats, and stops, in the order the sheet offers them.
const FREQUENCIES: [Frequency; 4] = [Frequency::Daily, Frequency::Weekly, Frequency::Monthly, Frequency::Yearly];
const STOPS: [Stop; 3] = [Stop::Never, Stop::OnDate, Stop::AfterTimes];

/// The sheet's key, `calendar-editor-custom`; its parts are keyed under it
/// (`calendar-editor-custom-every`).
pub(super) fn key(part: &str) -> String {
    match part {
        "" => format!("{KEY}-custom"),
        part => format!("{KEY}-custom-{part}"),
    }
}

/// The fields the sheet is typed in.
#[derive(Debug, Default)]
pub(super) struct Fields {
    every: NumberFieldState,
    times: NumberFieldState,
    until: DateFieldState,
}

impl Fields {
    /// The fields showing `custom`.
    fn of(custom: &CustomRepeat) -> Self {
        let mut until = DateFieldState::default();
        until.set_value(date_value(custom.until()));
        Self {
            every: NumberFieldState::new(Some(f64::from(custom.every()))),
            times: NumberFieldState::new(Some(f64::from(custom.times()))),
            until,
        }
    }
}

/// Opens the sheet on the event's repeat: the series' own rule, else weekly on its first day. False
/// when the editor isn't open on an event whose repeat the person may change: one event of a
/// series repeats as its series does.
pub(crate) fn open<H: CalendarHost>(host: &mut H) -> bool {
    let mut opened = false;
    edit(host, |editor, host| {
        let zone = host.calendar_half().zone();
        let may = editor.draft.permissions(host.calendars()).edit_details;
        if !may || editor.draft.repeating(zone).is_none() {
            return;
        }
        let custom = editor.draft.custom_repeat(host.calendar_half().browsing().weeks().first, zone);
        editor.fields.repeat = Fields::of(&custom);
        editor.over = Over::CustomRepeat(custom);
        opened = true;
    });
    opened
}

/// Changes the repeat being built by `change`.
fn change<H: CalendarHost>(host: &mut H, change: impl FnOnce(&mut CustomRepeat)) {
    edit(host, |editor, _| {
        if let Over::CustomRepeat(custom) = &mut editor.over {
            change(custom);
        }
    });
}

/// Gives the event the repeat built, and closes the sheet.
fn done<H: CalendarHost>(host: &mut H) {
    edit(host, |editor, host| {
        let Over::CustomRepeat(custom) = std::mem::take(&mut editor.over) else { return };
        let zone = host.calendar_half().zone().clone();
        editor.change(&zone, |draft| draft.set_custom_repeat(&custom, &zone));
    });
}

/// Closes the sheet, the event as it was.
fn cancel<H: CalendarHost>(host: &mut H) {
    edit(host, |editor, _| {
        if matches!(editor.over, Over::CustomRepeat(_)) {
            editor.over = Over::Nothing;
        }
    });
}

/// The sheet over the window in `layer`, while `editor` has it open; its date picker goes over it.
pub(super) fn view<H: CalendarHost>(host: &H, editor: &Editor, k: &Kit, layer: &mut Vec<El>) {
    let Over::CustomRepeat(custom) = &editor.over else { return };
    let half = host.calendar_half();
    let start = editor.draft.first_day(half.zone());
    let fields = &editor.fields.repeat;
    // What the sheet lays over itself goes over it once it is laid.
    let mut over = Vec::new();
    let mut rows =
        vec![labelled(k, "Repeats", frequency::<H>(custom, k)), labelled(k, "Every", every::<H>(custom, fields, k))];
    match custom.frequency {
        Frequency::Weekly => rows.push(labelled(k, "On", weekdays::<H>(custom, half.browsing().weeks().first, k))),
        Frequency::Monthly => rows.push(labelled_choices(k, "On", monthly::<H>(custom, start, k))),
        Frequency::Daily | Frequency::Yearly => {}
    }
    rows.push(labelled(k, "Ends", stops::<H>(custom, k)));
    match custom.stop {
        Stop::Never => {}
        Stop::OnDate => {
            rows.push(labelled(k, "", until::<H>(fields, start, half.browsing().weeks().first, k, &mut over)))
        }
        Stop::AfterTimes => rows.push(labelled(k, "", times::<H>(custom, fields, k))),
    }
    let words = text(custom.words(start)).font(k.ty.ui).color(k.c.text_muted).wrap().w_full().key(key("words"));
    let body = col().w_full().gap(space::MD).child(col().w_full().gap(space::SM).children(rows)).child(words);
    Dialog::new(key(""), "Custom Repeat")
        .width(WIDTH)
        .child(widgets::dialog_body(k, body))
        .footer(footer::<H>(k))
        .fit()
        .open(true)
        .on_close(cancel::<H>)
        .build(k, layer);
    layer.extend(over);
}

/// Daily, weekly, monthly or yearly.
fn frequency<H: CalendarHost>(custom: &CustomRepeat, k: &Kit) -> El {
    let names = FREQUENCIES.map(|frequency| match frequency {
        Frequency::Daily => "Daily",
        Frequency::Weekly => "Weekly",
        Frequency::Monthly => "Monthly",
        Frequency::Yearly => "Yearly",
    });
    let chosen = FREQUENCIES.iter().position(|&frequency| frequency == custom.frequency);
    SegmentedControl::new(&names, chosen)
        .label("Repeats")
        .width(None)
        .on_pick(|host: &mut H, picked, _: &mut Tx| {
            if let Some(&frequency) = FREQUENCIES.get(picked) {
                change(host, |custom| custom.frequency = frequency);
            }
        })
        .build(k)
        .key(key("frequency"))
}

/// Every how many days, weeks, months or years, and which of them.
fn every<H: CalendarHost>(custom: &CustomRepeat, fields: &Fields, k: &Kit) -> El {
    let field = NumberField::new(&fields.every)
        .integer()
        .range(1.0..=f64::from(CustomRepeat::MOST_EVERY))
        .allow_empty(false)
        .stepper(true)
        .label("Every")
        .width(Some(NUMBER_WIDTH))
        .on_edit(|host: &mut H| &mut host.calendar_half_mut().editor.fields_mut().repeat.every)
        .on_change(|host: &mut H, every| {
            if let Some(every) = every {
                change(host, |custom| custom.set_every(count(every)));
            }
        })
        .build(k)
        .key(key("every"));
    let unit = match (custom.frequency, custom.every() == 1) {
        (Frequency::Daily, true) => "day",
        (Frequency::Daily, false) => "days",
        (Frequency::Weekly, true) => "week",
        (Frequency::Weekly, false) => "weeks",
        (Frequency::Monthly, true) => "month",
        (Frequency::Monthly, false) => "months",
        (Frequency::Yearly, true) => "year",
        (Frequency::Yearly, false) => "years",
    };
    beside(k, field, unit)
}

/// The weekdays a weekly repeat falls on, from the day the person's weeks start on; one stays on.
fn weekdays<H: CalendarHost>(custom: &CustomRepeat, first: Weekday, k: &Kit) -> El {
    let days = (0..7).map(|offset| first.wrapping_add(offset)).map(|day| {
        let on = custom.falls_on(day);
        let name = weekday_name(day);
        let initial: String = name.chars().take(1).collect();
        Button::new(name)
            .label_with(move |font, ink| text(initial).font(font).color(ink))
            .variant(if on { ButtonVariant::Submit } else { ButtonVariant::Outline })
            .pressed(on)
            .on_press(move |host: &mut H| change(host, |custom| custom.toggle(day)))
            .build(k)
            .key(key(&name.to_lowercase()))
            .w(DAY)
    });
    row().role("group").label("On").gap(space::XS).children(days)
}

/// Whether a monthly repeat keeps its first day's date or its weekday's place in the month.
fn monthly<H: CalendarHost>(custom: &CustomRepeat, start: Date, k: &Kit) -> El {
    let item = |on: MonthlyOn| {
        RadioItem::new(on.label(start), custom.monthly_on == on)
            .on_select(move |host: &mut H| change(host, |custom| custom.monthly_on = on))
    };
    // Named as the row is; the group's own label would show it again above its choices.
    RadioGroup::new()
        .item(item(MonthlyOn::Date))
        .item(item(MonthlyOn::Weekday))
        .build(k)
        .label("On")
        .key(key("monthly"))
}

/// Never, on a day, or after a number of times.
fn stops<H: CalendarHost>(custom: &CustomRepeat, k: &Kit) -> El {
    let names = STOPS.map(|stop| match stop {
        Stop::Never => "Never",
        Stop::OnDate => "On Date",
        Stop::AfterTimes => "After",
    });
    let chosen = STOPS.iter().position(|&stop| stop == custom.stop);
    SegmentedControl::new(&names, chosen)
        .label("Ends")
        .width(None)
        .on_pick(|host: &mut H, picked, _: &mut Tx| {
            if let Some(&stop) = STOPS.get(picked) {
                change(host, |custom| custom.stop = stop);
            }
        })
        .build(k)
        .key(key("ends"))
}

/// The last day it may happen on, never before its first; the picker goes in `over`.
fn until<H: CalendarHost>(fields: &Fields, start: Date, first: Weekday, k: &Kit, over: &mut Vec<El>) -> El {
    let mut field = DateField::new(&fields.until)
        .key(key("until"))
        .label("End date")
        .allow_empty(false)
        .width(None)
        .first_day_of_week(weekday(first))
        .on_edit(|host: &mut H| &mut host.calendar_half_mut().editor.fields_mut().repeat.until)
        .on_change(|host: &mut H, until| {
            if let Some(until) = until.and_then(date) {
                change(host, |custom| custom.set_until(until));
            }
        });
    if let Some(first) = date_value(start) {
        field = field.min(first);
    }
    field.build(k, over)
}

/// How many times it happens.
fn times<H: CalendarHost>(custom: &CustomRepeat, fields: &Fields, k: &Kit) -> El {
    let field = NumberField::new(&fields.times)
        .integer()
        .range(1.0..=f64::from(CustomRepeat::MOST_TIMES))
        .allow_empty(false)
        .stepper(true)
        .label("Times")
        .width(Some(NUMBER_WIDTH))
        .on_edit(|host: &mut H| &mut host.calendar_half_mut().editor.fields_mut().repeat.times)
        .on_change(|host: &mut H, times| {
            if let Some(times) = times {
                change(host, |custom| custom.set_times(count(times)));
            }
        })
        .build(k)
        .key(key("times"));
    beside(k, field, if custom.times() == 1 { "time" } else { "times" })
}

/// Cancel, and Done, the default.
fn footer<H: CalendarHost>(k: &Kit) -> El {
    let cancel =
        Button::new("Cancel").variant(ButtonVariant::Neutral).on_press(cancel::<H>).build(k).key(key("cancel"));
    let done = Button::new("Done")
        .variant(ButtonVariant::Submit)
        .on_press(done::<H>)
        .build(k)
        .key(key("done"))
        .default_button();
    row().gap(space::SM).child(cancel).child(done)
}

/// `field`, then the word for what it counts.
fn beside(k: &Kit, field: El, unit: &str) -> El {
    row().gap(space::SM).center_y().child(field).child(text(unit).font(k.ty.ui).color(k.c.text_base))
}

/// A number typed, as a count: a float's cast saturates, and the repeat holds it to its range.
fn count(value: f64) -> u32 {
    value.round() as u32
}
