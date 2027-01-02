//! Events in lanes across a row of days: a week of the month, and the all-day lane over the hours of
//! the day and the week. Bars run across their days and a single day's events are lines in it; a
//! crowded day counts what it leaves out; and what a drag would land is lifted over them.

use jiff::civil::Date;
use jiff::tz::TimeZone;
use ore_calendar::event::EventId;
use ore_calendar::layout::{MonthRow, days_of, is_spanning, span_items};
use ore_calendar::occurrence::Occurrence;
use ore_calendar::time::EventTime;
use ore_ui::space;
use rune::{El, el, row, text};

use crate::chips::{BAR, GAP, LANE, across, lifted};
use crate::details::Hang;
use crate::look::Look;
use crate::pen::Pen;
use crate::place::Place;
use crate::{CalendarHost, when};

/// Where `layout`, over the row of `days`, draws each of its events, those it draws in pieces once for
/// each.
pub(crate) fn places<'a>(layout: &'a MonthRow, days: &'a [Date]) -> impl Iterator<Item = (EventId, Place)> + 'a {
    let place = |occurrence: &Occurrence, column: usize, hang| {
        let id = occurrence.id();
        let key = when::event_key_on(&id, days[column]);
        (id, Place::new(key, hang))
    };
    let bars = layout.bars.iter().map(move |bar| place(bar.occurrence, bar.first, Hang::Under));
    bars.chain(layout.chips.iter().map(move |line| place(line.occurrence, line.column, Hang::Beside)))
}

/// Where the row of `days` named `name` lifts the ghost of an event at `time`, a bar across them or a
/// line in the day it starts on: None when it lands on none of them.
pub(crate) fn ghost_place(name: &str, days: &[Date], time: &EventTime, zone: &TimeZone) -> Option<Place> {
    let (first, last) = days_of(time, zone);
    let (lands, hang) = match is_spanning(time, zone) {
        true => (days.iter().any(|day| (first..=last).contains(day)), Hang::Under),
        false => (days.contains(&first), Hang::Beside),
    };
    lands.then(|| Place::new(ghost_key(name), hang))
}

/// The key of the ghost lifted over the row named `name`.
fn ghost_key(name: &str) -> String {
    format!("lifted-{name}")
}

/// A row of days with events in lanes across it.
pub(crate) struct Lanes<'a, H> {
    pub pen: &'a Pen<'a, H>,
    /// What the key of the ghost lifted over the row says of it.
    pub name: String,
    pub days: &'a [Date],
    /// How far down the row the first lane is, in points.
    pub top: f32,
    /// How many lanes the row has room for.
    pub count: usize,
    /// How wide a day is, where a single day's events are lines in it; None where bars are all there
    /// is.
    pub line_width: Option<f32>,
    /// What says that a day leaves so many events out, and what a press on it does.
    pub more: fn(usize) -> String,
    pub show_more: fn(&mut H, Date),
}

impl<H: CalendarHost> Lanes<'_, H> {
    /// The events of `layout` in their lanes, over the whole of the row.
    pub(crate) fn events(&self, layout: &MonthRow) -> El {
        let mut row = el().pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0));
        for bar in &layout.bars {
            let look = self.pen.look(bar.occurrence);
            let chip = self.pen.bar(bar.occurrence, &look, bar.continues);
            row = row.child(self.event(chip, bar.occurrence, &look, [bar.first, bar.last], bar.row));
        }
        for line in &layout.chips {
            let look = self.pen.look(line.occurrence);
            let chip = self.pen.line(line.occurrence, &look, self.line_width.unwrap_or_default());
            row = row.child(self.event(chip, line.occurrence, &look, [line.column; 2], line.row));
        }
        for (&column, &hidden) in &layout.hidden {
            row = row.child(self.at(self.more(self.days[column], hidden), [column; 2], layout.more_row));
        }
        row
    }

    /// `chip`, drawn for `occurrence`, in lane `lane` over its columns `on`, first and last.
    fn event(&self, chip: El, occurrence: &Occurrence, look: &Look, on: [usize; 2], lane: usize) -> El {
        let key = when::event_key_on(&occurrence.id(), self.days[on[0]]);
        self.at(self.pen.drawn(chip, occurrence, look).key(key), on, lane)
    }

    /// `ghost`, what a drag would land, over the first lane free on its days in the `layout` of the
    /// row's events, else over what counts those left out; None when it lands on none of them.
    pub(crate) fn ghost<'l>(&self, ghost: &Occurrence, layout: impl FnOnce() -> MonthRow<'l>) -> Option<El> {
        let look = self.pen.ghost_look(ghost);
        let (shape, on) = match span_items([ghost], self.days, self.pen.zone).pop() {
            Some(span) => (self.pen.bar(ghost, &look, span.continues), [span.first, span.last]),
            None => {
                let width = self.line_width?;
                let (starts, _) = days_of(&ghost.time, self.pen.zone);
                let column = self.days.iter().position(|&day| day == starts)?;
                (self.pen.line(ghost, &look, width), [column; 2])
            }
        };
        let layout = layout();
        let lane = layout.free_row(on[0], on[1], self.count, &ghost.id()).unwrap_or(layout.more_row);
        Some(self.at(lifted(shape, &self.pen.scheme.kit).key(ghost_key(&self.name)), on, lane))
    }

    /// The `hidden` events that `day` has no room for, counted.
    fn more(&self, day: Date, hidden: usize) -> El {
        let k = &self.pen.scheme.kit;
        let show = self.show_more;
        let count = row()
            .h(BAR)
            .px(space::XS)
            .center_y()
            .role("button")
            .label(format!("{hidden} more on {}", when::weekday_and_date(day)))
            .child(text((self.more)(hidden)).font(k.ty.small_medium).color(k.c.text_muted));
        k.interactive(count)
            .key(format!("more-{day}"))
            .radius(k.radius.sm)
            .on_press(move |host: &mut H| show(host, day))
    }

    /// `el` in lane `lane` over the columns from `first` to `last`.
    fn at(&self, el: El, [first, last]: [usize; 2], lane: usize) -> El {
        let columns = [first, last + 1 - first, self.days.len()];
        across(el, columns, self.top + lane as f32 * LANE, GAP)
    }
}
