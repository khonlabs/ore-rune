//! The sidebar's month: the days the day or the week shows on a band, today in a circle, a dot
//! under each day with events, and a press on a day to go to it. Its own arrows browse months
//! without moving the page; moving the page brings the month along.

use std::collections::BTreeSet;
use std::rc::Rc;

use jiff::civil::Date;
use ore_calendar::grid::month_weeks;
use ore_calendar::layout::days_of;
use ore_calendar::store::CalendarStore;
use ore_calendar::time::Window;
use ore_ui::{Scheme, icons, space};
use rune::{El, Icon, TextStyle, col, el, row, text};
use rune_kit::{ControlSize, IconButton, IconButtonVariant, Kit};

use crate::drawn::is_event;
use crate::header::move_page;
use crate::page::month_and_year;
use crate::{CalendarHalf, CalendarHost, when};

/// The side of a day's circle.
const DAY: f32 = 24.0;
/// The dot under a day with events, and how far it sits above the circle's foot.
const DOT: f32 = 3.0;
const DOT_RISE: f32 = 2.0;

pub(super) fn view<H: CalendarHost>(host: &H, scheme: &Scheme) -> El {
    let k = &scheme.kit;
    let half = host.calendar_half();
    let browsing = half.browsing();
    let month = browsing.month();
    let busy = half.busy_days(host.calendars(), host.calendar_choices().declined);
    // The day and the week are banded on the month; the month, the year and the schedule are
    // pages of their own.
    let banded = |day: Date| browsing.kind().has_hours() && browsing.page().contains(day);
    let weeks = month_weeks(month, browsing.weeks().first);
    let heading = row()
        .w_full()
        .gap(space::XS)
        .center_y()
        .child(
            text(month_and_year(month))
                .key("mini-month-title")
                .font(k.ty.ui_medium)
                .color(k.c.text_base)
                .truncate()
                .shrink(),
        )
        .child(el().grow(1.0))
        .child(browse::<H>(&icons::PREVIOUS, "Previous Month", -1, k))
        .child(browse::<H>(&icons::NEXT, "Next Month", 1, k));
    let initials = weeks.first().into_iter().flatten().map(|day| {
        el().grow(1.0).center().child(text(when::narrow_weekday(*day)).font(k.ty.small).color(k.c.text_muted))
    });
    let mut grid = col().w_full().gap(2.0).child(row().w_full().a11y_hidden().children(initials));
    for week in &weeks {
        let days = week.iter().map(|&day| {
            if day.month() == month.month() {
                day_cell::<H>(day, day == browsing.today(), banded(day), busy.contains(&day), scheme)
            } else {
                el().grow(1.0).h(DAY)
            }
        });
        grid = grid.child(row().w_full().children(days));
    }
    col().key("mini-month").w_full().gap(space::SM).child(heading).child(grid)
}

/// The arrow that browses the month `months` on.
fn browse<H: CalendarHost>(glyph: &'static Icon, label: &str, months: i32, k: &Kit) -> El {
    IconButton::new(glyph)
        .variant(IconButtonVariant::GhostMuted)
        .control_size(ControlSize::Small)
        .label(label)
        .help(label)
        .on_press(move |host: &mut H| host.calendar_half_mut().browsing_mut().browse_month(months))
        .build(k)
        .key(if months < 0 { "mini-month-previous" } else { "mini-month-next" })
}

/// A day of the month, which goes to it.
fn day_cell<H: CalendarHost>(day: Date, today: bool, banded: bool, busy: bool, scheme: &Scheme) -> El {
    let k = &scheme.kit;
    let style = if today { TextStyle { weight: 600.0, ..k.ty.small } } else { k.ty.small };
    let number = text(day.day().to_string()).font(style).color(if today { k.c.white } else { k.c.text_base });
    let mut circle = el().size(DAY, DAY).radius(DAY / 2.0).center().child(number);
    if today {
        circle = circle.fill(scheme.signal);
    } else if banded {
        circle = circle.fill(k.c.hover);
    }
    // Today's circle says enough: a dot on it would be lost.
    if busy && !today {
        let dot = el().pin(Some((DAY - DOT) / 2.0), None, None, Some(DOT_RISE)).size(DOT, DOT).radius(DOT / 2.0);
        circle = circle.child(dot.fill(k.c.text_muted));
    }
    let mut cell = el()
        .key(format!("mini-month-{day}"))
        .grow(1.0)
        .center()
        .role("button")
        .label(when::weekday_and_date(day))
        .child(circle)
        .on_press(move |host: &mut H| move_page(host, |browsing| browsing.go_to(day)));
    if busy {
        cell = cell.a11y_value("Has events");
    }
    cell
}

impl CalendarHalf {
    /// The days of the sidebar's month with events on them, as the store holds them now.
    fn busy_days(&self, store: &CalendarStore, declined: bool) -> Rc<BTreeSet<Date>> {
        let month = self.browsing.month();
        let last = month.last_of_month();
        let key = (store.revision(), month, self.zone.iana_name(), declined);
        self.busy.get_or_compute(key, || {
            let occurrences = store.occurrences(Window::days(month, last, &self.zone), &self.zone);
            let mut busy = BTreeSet::new();
            for occurrence in occurrences.iter().filter(|occurrence| is_event(occurrence, declined)) {
                let (first, end) = days_of(&occurrence.time, &self.zone);
                // The month's days alone: an event lasting a whole term would otherwise list every
                // day of it.
                let mut day = first.max(month);
                while day <= end.min(last) {
                    busy.insert(day);
                    let Some(next) = day.tomorrow().ok() else { break };
                    day = next;
                }
            }
            busy
        })
    }
}

#[cfg(test)]
mod tests;
