//! Go to Date…: a month under the page's title to pick a day from. The title opens it, as do the
//! key (g, ⇧⌘T) and the Calendar menu; it opens on the day the page is made around, which takes
//! the keyboard, so the arrows move from it and Return picks. Picking a day shows it in the view the
//! calendar is in.

use jiff::civil::{Date, Weekday};
use ore_ui::Scheme;
use rune::{El, Tx};
use rune_kit::{DatePicker, DatePickerState, DateValue, Placement, Popover};

use crate::header::move_page;
use crate::{CalendarHalf, CalendarHost};

/// The popover's key; the title it hangs from is its trigger.
pub(crate) const KEY: &str = "calendar-go-to-date";
/// The month's, which keys each day `{PICKER}-day-YYYY-MM-DD`.
pub(crate) const PICKER: &str = "calendar-go-to-date-picker";

/// Whether the month shows, and where it is: the month it shows and the day the keyboard is on. It
/// keeps the picker's state while closed, for a day it hears from as it closes (losing focus) to
/// find it and leave it closed.
#[derive(Debug, Default)]
pub(crate) struct GoToDate {
    open: bool,
    picker: DatePickerState,
}

impl GoToDate {
    pub(crate) fn is_open(&self) -> bool {
        self.open
    }

    pub(crate) fn close(&mut self) {
        self.open = false;
    }
}

/// Opens the month on the day the page is made around, that day taking the keyboard. False when it
/// is open already.
pub(crate) fn open<H: CalendarHost>(host: &mut H, tx: &mut Tx) -> bool {
    let Some(day) = open_on_anchor(host.calendar_half_mut()) else { return false };
    tx.focus_when_shown(day_key(day), true);
    true
}

/// Opens `half`'s month on the day the page is made around, and gives that day: none when it is
/// open already.
pub(crate) fn open_on_anchor(half: &mut CalendarHalf) -> Option<DateValue> {
    let day = date_value(half.browsing().anchor())?;
    if half.go_to.open {
        return None;
    }
    half.go_to = GoToDate { open: true, picker: DatePickerState::with_focus(Some(day), day) };
    Some(day)
}

/// `trigger`, the page's title, with the month hanging under it while it is open.
pub(crate) fn popover<H: CalendarHost>(host: &H, trigger: El, scheme: &Scheme, layer: &mut Vec<El>) -> El {
    let half = host.calendar_half();
    let browsing = half.browsing();
    let mut popover = Popover::new(KEY)
        .trigger(trigger)
        .label("Go to Date")
        .open(half.go_to.open)
        .placement(Placement::BottomStart)
        .on_close(|host: &mut H| host.calendar_half_mut().go_to.close());
    if half.go_to.open {
        let mut picker = DatePicker::new(&half.go_to.picker)
            .key(PICKER)
            .label("Go to Date")
            .first_day_of_week(weekday(browsing.weeks().first))
            .on_edit(|host: &mut H| &mut host.calendar_half_mut().go_to.picker)
            .on_select(|host: &mut H, day: DateValue| pick(host, day))
            .on_escape(|host: &mut H, _: &mut Tx| host.calendar_half_mut().go_to.close());
        if let Some(today) = date_value(browsing.today()) {
            picker = picker.today(today);
        }
        popover = popover.child(picker.build(&scheme.kit));
    }
    popover.build(&scheme.kit, layer)
}

/// Shows `day` in the view the calendar is in, and closes the month.
fn pick<H: CalendarHost>(host: &mut H, day: DateValue) {
    host.calendar_half_mut().go_to.close();
    if let Some(day) = date(day) {
        move_page(host, |browsing| browsing.go_to(day));
    }
}

/// The key of the month's cell for `day`.
fn day_key(day: DateValue) -> String {
    format!("{PICKER}-day-{:04}-{:02}-{:02}", day.year(), day.month(), day.day())
}

/// `date` as the picker reads it; none before year 1 or after 9999, which it can't show.
fn date_value(date: Date) -> Option<DateValue> {
    let (month, day) = (u8::try_from(date.month()).ok()?, u8::try_from(date.day()).ok()?);
    DateValue::new(i32::from(date.year()), month, day)
}

/// The day `value` is; the picker's years all are.
fn date(value: DateValue) -> Option<Date> {
    let year = i16::try_from(value.year()).ok()?;
    let (month, day) = (i8::try_from(value.month()).ok()?, i8::try_from(value.day()).ok()?);
    Date::new(year, month, day).ok()
}

fn weekday(day: Weekday) -> rune_kit::Weekday {
    rune_kit::Weekday::from_sunday_index(day.to_sunday_zero_offset().unsigned_abs())
}

#[cfg(test)]
mod tests;
