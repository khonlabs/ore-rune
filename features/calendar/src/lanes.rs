//! Events in lanes across a row of days: a week of the month, and the all-day lane over the hours of
//! the day and the week. Bars run across their days and a single day's events are lines in it; a
//! crowded day counts what it leaves out; and what a drag would land is lifted over them.

use jiff::civil::Date;
use ore_calendar::layout::{MonthRow, days_of, span_items};
use ore_calendar::occurrence::Occurrence;
use ore_ui::space;
use rune::{El, row, text};

use crate::chips::{BAR, GAP, LANE, across, lifted};
use crate::details::Hang;
use crate::look::Look;
use crate::pen::Pen;
use crate::{CalendarHost, when};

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
    /// `row` with the events of `layout` in its lanes, and over them `ghost`, what a drag would land,
    /// where it lands among its days.
    pub(crate) fn draw(&self, mut row: El, layout: &MonthRow, ghost: Option<&Occurrence>) -> El {
        for bar in &layout.bars {
            let look = self.pen.look(bar.occurrence);
            let chip = self.pen.bar(bar.occurrence, &look, bar.continues);
            row = row.child(self.event(chip, bar.occurrence, &look, [bar.first, bar.last], bar.row, Hang::Under));
        }
        for line in &layout.chips {
            let look = self.pen.look(line.occurrence);
            let chip = self.pen.line(line.occurrence, &look, self.line_width.unwrap_or_default());
            row = row.child(self.event(chip, line.occurrence, &look, [line.column; 2], line.row, Hang::Beside));
        }
        for (&column, &hidden) in &layout.hidden {
            row = row.child(self.at(self.more(self.days[column], hidden), [column; 2], layout.more_row));
        }
        row.children(ghost.and_then(|ghost| self.ghost(ghost, layout)))
    }

    /// `chip`, drawn for `occurrence`, in lane `lane` over its columns `on`, first and last.
    fn event(&self, chip: El, occurrence: &Occurrence, look: &Look, on: [usize; 2], lane: usize, hang: Hang) -> El {
        let key = when::event_key_on(&occurrence.id(), self.days[on[0]]);
        self.at(self.pen.drawn(chip, occurrence, look, &key, hang).key(key), on, lane)
    }

    /// `ghost` over the first lane free on its days, else over what counts those left out; None when
    /// it lands on none of them.
    fn ghost(&self, ghost: &Occurrence, layout: &MonthRow) -> Option<El> {
        let look = self.pen.ghost_look(ghost);
        let (shape, on, hang) = match span_items([ghost], self.days, self.pen.zone).pop() {
            Some(span) => (self.pen.bar(ghost, &look, span.continues), [span.first, span.last], Hang::Under),
            None => {
                let width = self.line_width?;
                let (starts, _) = days_of(&ghost.time, self.pen.zone);
                let column = self.days.iter().position(|&day| day == starts)?;
                (self.pen.line(ghost, &look, width), [column; 2], Hang::Beside)
            }
        };
        let lane = layout.free_row(on[0], on[1], self.count, &ghost.id()).unwrap_or(layout.more_row);
        let key = format!("lifted-{}", self.name);
        self.pen.half.drew_ghost(&key, hang);
        Some(self.at(lifted(shape, &self.pen.scheme.kit).key(key), on, lane))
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
