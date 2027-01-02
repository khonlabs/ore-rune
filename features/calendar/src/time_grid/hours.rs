//! The scrolling part of the day and week grids: the ruler of hours, their lines, each day's timed
//! events, and a line at the time it is now. The hours open at the start of the working day, or an
//! hour before now on today, and where the person left them after that; centred on the event whose
//! details show, when a notification or a search opens them on one.
//!
//! An event the person may change moves by dragging it, across the week's days and down the hours,
//! or a copy of it with ⌥ held; its top edge, on the day it starts, makes it start earlier or
//! later, and its bottom edge, on the day it ends, makes it end so. A drag across empty hours draws
//! a new event, and a press there places one, in the quick editor hanging from it. While a drag
//! carries an event, it stays faint where it was and its ghost shows where letting go would land
//! it.

use jiff::civil::Date;
use jiff::tz::TimeZone;
use ore_calendar::event::EventId;
use ore_calendar::layout::{Slot, days_of, drawn_minutes, grid_items, grid_minutes, place_in_grid};
use ore_calendar::occurrence::Occurrence;
use ore_calendar::time::{EventTime, instant};
use ore_ui::{Scheme, space};
use rune::{Cursor, DragAutoScroll, El, ScrollPos, ScrollSource, ScrollSpec, Tx, col, el, memo, row, text};

use super::GUTTER;
use crate::chips::{self, GAP};
use crate::details::Hang;
use crate::dragging::{self, Edge, Grip, Spot};
use crate::drawn::Drawn;
use crate::pen::{Pen, presses};
use crate::place::Place;
use crate::{CalendarChoice, CalendarHalf, CalendarHost, HourHeight, Kind, WorkingHours, actions, keep, when};

/// The scroll viewport's key, which the hours are scrolled by.
const HOURS: &str = "hours";
/// The key of the line at the time it is now.
const NOW: &str = "now";
/// Above the first hour and below the last, so their lines' names show whole.
const INSET: f32 = space::SM;
/// Left free on the right of a day's column, to press the hours behind its events.
const TRAILING_ROOM: f32 = 8.0;
/// How tall a block is, at least, for its top edge to make it start otherwise: room for its first
/// line under the edge and its bottom edge under that.
const START_EDGE_FROM: f32 = 4.0 * space::SM;
/// The line at the time it is now, and the dot where it starts.
const NOW_LINE: f32 = 2.0;
const NOW_DOT: f32 = 10.0;
/// How strongly the half hours' lines show, against the hours'.
const HALF_HOUR_LINE: f32 = 0.4;
/// How strongly the hours outside the working day are shaded.
const AFTER_HOURS: f32 = 0.03;

/// The hours of the page's days, scrolling.
pub(super) fn view<H: CalendarHost>(host: &H, drawn: &Drawn, second: Option<&TimeZone>, scheme: &Scheme) -> El {
    let half = host.calendar_half();
    let hour = host.calendar_choices().hour_height.points();
    let seen = half.seen.clone();
    let second = second.map(|second| {
        let (day, zone) = (half.browsing().page().first(), half.zone());
        let drawn_by = (hour.to_bits(), scheme, day, zone.iana_name(), second.iana_name());
        memo("second-ruler", drawn_by, || ruler(hour, scheme, |h| there(h, day, zone, second)))
    });
    let ruler = memo("ruler", (hour.to_bits(), scheme), || ruler(hour, scheme, when::hour));
    let ruled = row().w_full().h(24.0 * hour).children(second).child(ruler).child(days(host, drawn, hour, scheme));
    let revealed = details_block(host, drawn);
    // What is carried to the hours' edge scrolls them on; a press there doesn't.
    let scrolls_on = DragAutoScroll::default().on_pointer_drag(half.dragging.is_carrying());
    col()
        .key(HOURS)
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .py(INSET)
        .scroll(ScrollSpec::default())
        .scroll_drag_auto_scroll(scrolls_on)
        .on_mount(move |host: &mut H, tx: &mut Tx| {
            match &revealed {
                Some(block) => tx.scroll_center_in_instant(HOURS, block.clone()),
                None => tx.scroll_to_y(HOURS, opening_hour(host) * hour),
            }
            tx.live_only();
        })
        .on_scroll_offset(move |at: ScrollPos| {
            seen.scrolled.set(Some([at.offset[1], at.viewport[1]]));
            // The person's own scrolling and the grid's opening, not a layout settling.
            if at.source != ScrollSource::None {
                seen.top_hour.set(Some(at.offset[1] / hour));
            }
        })
        .child(ruled)
}

/// Makes an hour `to` tall, the time in the middle of the hours that show staying where it is.
pub(crate) fn zoom<H: CalendarHost>(host: &mut H, to: HourHeight, tx: &mut Tx) {
    let hour = host.calendar_choices().hour_height;
    if let Some([offset, shown]) = host.calendar_half().seen.scrolled.get() {
        let middle = shown / 2.0 - INSET;
        tx.scroll_to_y(HOURS, (offset + middle) / hour.points() * to.points() - middle);
    }
    host.make_calendar_choice(CalendarChoice::HourHeight(to));
}

/// Brings the hours from minute `start` to `end` of a day to the middle of those that show, unless
/// they show already.
pub(crate) fn show_minutes<H: CalendarHost>(host: &H, [start, end]: [i32; 2], tx: &mut Tx) {
    let hour = host.calendar_choices().hour_height.points();
    let Some([offset, shown]) = host.calendar_half().seen.scrolled.get() else { return };
    let [from, to] = [start, end].map(|minute| INSET + minute as f32 / 60.0 * hour);
    if from < offset || to > offset + shown {
        tx.scroll_to(HOURS, 0.0, (from + to - shown) / 2.0);
    }
}

/// Brings the time it is now into sight, once today shows: where the hours show it already, they
/// stay as they are.
pub(crate) fn show_now(tx: &mut Tx) {
    tx.scroll_center_unless_visible_in(HOURS, NOW);
}

/// The hour the grid opens at, unless on the event whose details show: where the person left it;
/// else an hour before now, on today; else the start of the working day.
fn opening_hour<H: CalendarHost>(host: &H) -> f32 {
    let half = host.calendar_half();
    if let Some(top) = half.seen.top_hour.get() {
        return top;
    }
    let now = half.now().to_zoned(half.zone().clone());
    if half.browsing().page().contains(now.date()) {
        f32::from(now.hour().max(1) - 1)
    } else {
        f32::from(host.calendar_choices().working_hours.start())
    }
}

/// The key of the block of the event whose details show, on the first of the page's days the hours
/// draw it; None while no details show, or the hours don't draw their event: a bar across days.
fn details_block<H: CalendarHost>(host: &H, drawn: &Drawn) -> Option<String> {
    let half = host.calendar_half();
    let id = half.browsing().details()?;
    Some(when::event_key_on(id, first_day(half, &drawn.find(id)?.time)?))
}

/// The first of the page's days whose hours draw an event at `time`.
fn first_day(half: &CalendarHalf, time: &EventTime) -> Option<Date> {
    let days = half.browsing().page().days();
    days.iter().copied().find(|&day| grid_minutes(time, day, half.zone()).is_some())
}

/// Where the hours draw event `id`, at `time`, first. A day's block is about as wide as the page:
/// what hangs from it hangs under its first line.
pub(super) fn place(half: &CalendarHalf, id: &EventId, time: &EventTime) -> Option<Place> {
    let key = when::event_key_on(id, first_day(half, time)?);
    Some(match half.browsing().kind() {
        Kind::Day => Place::new(chips::title_key(&key), Hang::Under),
        _ => Place::new(key, Hang::Beside),
    })
}

/// Where the hours lift the ghost of an event at `time` first.
pub(super) fn ghost_place(half: &CalendarHalf, time: &EventTime) -> Option<Place> {
    let hang = if half.browsing().kind() == Kind::Day { Hang::Under } else { Hang::Beside };
    Some(Place::new(ghost_key(first_day(half, time)?), hang))
}

/// The key of the ghost lifted over `day`'s hours.
fn ghost_key(day: Date) -> String {
    format!("lifted-{day}")
}

/// An hour of the grid as the clock in `zone` reads it on `day`: on the hour there, or at the
/// minutes where its offset falls between hours.
fn there(hour: u8, day: Date, grid: &TimeZone, zone: &TimeZone) -> String {
    let at = instant(day.at(hour as i8, 0, 0, 0), grid);
    let local = at.to_zoned(zone.clone());
    if local.minute() == 0 { when::hour(local.hour() as u8) } else { when::time(at, zone) }
}

/// The hours down the side of the grid, each centred on the line it starts at, as `label` writes
/// them.
fn ruler(hour: f32, scheme: &Scheme, label: impl Fn(u8) -> String) -> El {
    let k = &scheme.kit;
    let style = k.ty.small;
    let mut side = el().w(GUTTER).h_full().a11y_hidden();
    for h in 1..24u8 {
        let top = f32::from(h) * hour - style.line_height / 2.0;
        let label = text(label(h)).font(style).color(k.c.text_muted);
        side = side.child(label.pin(None, Some(top), Some(space::SM), None));
    }
    side
}

/// How the page's hours are drawn: an hour's height and a day's width, in points; and the event a
/// drag would land, wherever it lands.
struct Grid<'a, H> {
    pen: Pen<'a, H>,
    hour: f32,
    day_width: f32,
    ghost: Option<Occurrence>,
}

/// The days side by side over the hours' lines, each with its timed events, and the line at the
/// time it is now across today.
fn days<H: CalendarHost>(host: &H, drawn: &Drawn, hour: f32, scheme: &Scheme) -> El {
    let half = host.calendar_half();
    let page = half.browsing().page();
    let seen = half.seen.clone();
    let day_width = super::day_width(half);
    let grid = Grid { pen: Pen::new(host, scheme), hour, day_width, ghost: half.ghost(drawn, host.calendars()) };
    let mut columns = row().key("day-columns").pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0)).on_layout_any(
        move |rect @ [_, _, width, _], tx: &mut Tx| {
            seen.hours.set(Some(rect));
            keep(&seen.days_width, width, tx);
        },
    );
    for (place, day) in page.days().iter().enumerate() {
        columns = columns.child(day_column(&grid, drawn, place, *day));
    }
    let working = host.calendar_choices().working_hours;
    let lines = memo("hour-lines", (hour.to_bits(), working, scheme), || lines(working, hour, scheme));
    let mut area = el().key("days").grow(1.0).min_w(0.0).h_full().child(lines).child(columns);
    if let Some(line) = now_line(host, hour, scheme) {
        area = area.child(line);
    }
    area
}

/// A line at every hour, fainter ones at the half hours, and the hours outside the working day
/// shaded.
fn lines(working: WorkingHours, hour: f32, scheme: &Scheme) -> El {
    let c = &scheme.kit.c;
    let half_hour = c.border_muted.alpha(c.border_muted.a * HALF_HOUR_LINE);
    let mut lines = col().pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0)).a11y_hidden();
    for h in 0..24u8 {
        let mut row = el()
            .w_full()
            .h(hour)
            .border_sides([0.5, 0.0, if h == 23 { 0.5 } else { 0.0 }, 0.0], c.border_muted)
            .child(el().pin(Some(0.0), Some(hour / 2.0), Some(0.0), None).h(0.5).fill(half_hour));
        if !working.holds(h) {
            row = row.fill(c.text_base.alpha(AFTER_HOURS));
        }
        lines = lines.child(row);
    }
    lines
}

/// The column of `day`, the one at `place` on the page: its timed events, and the event a drag would
/// land on it, or the quick editor's. A press on an empty hour lets go of the event picked and places
/// a new one there, and a drag draws one, while there is a calendar to put it on.
fn day_column<H: CalendarHost>(grid: &Grid<H>, drawn: &Drawn, place: usize, day: Date) -> El {
    let Grid { ref pen, hour, .. } = *grid;
    let c = &pen.scheme.kit.c;
    let last = place + 1 == pen.half.browsing().page().days().len();
    let mut column = el()
        .key(format!("hours-{day}"))
        .grow(1.0)
        .min_w(0.0)
        .h_full()
        .border_sides([0.0, if last { 0.5 } else { 0.0 }, 0.0, 0.5], c.border_muted);
    column = match pen.store.default_calendar() {
        Some(_) => dragging::draggable(column, move |_: &H, drag| {
            Grip::Empty(Spot::Hour { day, minute: (drag.y / hour * 60.0).floor() as i32 })
        }),
        None => column.on_press(|host: &mut H| host.calendar_half_mut().browsing_mut().pick(None)),
    };
    let slots = || place_in_grid(grid_items(drawn.of_day(place), day, pen.zone), least_minutes(hour));
    let drawn_by = (pen.draws(drawn.of_day(place)), day, hour.to_bits(), grid.day_width.to_bits());
    let events = memo(format!("day-{place}-events"), drawn_by, || {
        over_column().children(slots().into_iter().map(|(occurrence, slot)| grid.event(occurrence, slot, day)))
    });
    let ghost = grid.ghost.as_ref().and_then(|ghost| {
        let minutes = grid_minutes(&ghost.time, day, pen.zone)?;
        let held = pen.half.dragging.held();
        let held = held.and_then(|id| slots().into_iter().find(|(occurrence, _)| occurrence.is(id)));
        let slot = ghost_slot(drawn_minutes(minutes, least_minutes(hour)), held.map(|(_, slot)| slot));
        Some(over_column().child(grid.ghost(ghost, slot, ghost_key(day))))
    });
    column.child(events).children(ghost)
}

/// Over a day's column, but for what is left free to press the hours behind its events.
fn over_column() -> El {
    el().pin(Some(0.0), Some(0.0), Some(TRAILING_ROOM), Some(0.0))
}

impl<H: CalendarHost> Grid<'_, H> {
    /// `occurrence` in its `slot` of `day`, in the person's hands: one they may move by its edges too,
    /// where it starts and where it ends.
    fn event(&self, occurrence: &Occurrence, slot: Slot, day: Date) -> El {
        let (pen, id) = (&self.pen, occurrence.id());
        let look = pen.look(occurrence);
        let size @ [width, height] = block_size(&slot, self.hour, self.day_width);
        let key = when::event_key_on(&id, day);
        let mut block = pen.block(occurrence, &look, size, &key);
        if width < chips::NARROW {
            block = block.help(format!("{}\n{}", look.title, when::start_and_end(&occurrence.time, pen.zone)));
        }
        block = pen.drawn(block, occurrence, &look);
        if actions::moves(&look.may) {
            let (first, last) = days_of(&occurrence.time, pen.zone);
            block = block
                .children((first == day).then(|| edge::<H>(Edge::Start, height, &id, &key)).flatten())
                .children((last == day).then(|| edge::<H>(Edge::End, height, &id, &key)).flatten());
        }
        placed(block, slot, self.hour).key(key)
    }

    /// `ghost` lifted over its `slot` of a day, keyed `key`.
    fn ghost(&self, ghost: &Occurrence, slot: Slot, key: String) -> El {
        let size = block_size(&slot, self.hour, self.day_width);
        let block = self.pen.block(ghost, &self.pen.ghost_look(ghost), size, &key);
        placed(chips::lifted(block, &self.pen.scheme.kit), slot, self.hour).key(key)
    }
}

/// Where the ghost of what a drag carries goes in a day, over `minutes` of it: in the place of the
/// event held there while it starts where that does, as one made longer or shorter does; else
/// across the day, over what it would land on.
fn ghost_slot([start, end]: [i32; 2], held: Option<Slot>) -> Slot {
    match held {
        Some(held) if held.start == start => Slot { end, ..held },
        _ => Slot { start, end, column: 0, span: 1, columns: 1 },
    }
}

/// The `edge` of event `id`'s block, `height` points tall and keyed `key`, dragged to make it start or
/// end otherwise; None where the block is too short for it.
fn edge<H: CalendarHost>(edge: Edge, height: f32, id: &EventId, key: &str) -> Option<El> {
    let (name, top, bottom) = match edge {
        Edge::Start => ("start", Some(0.0), None),
        Edge::End => ("end", None, Some(0.0)),
    };
    let grip = el()
        .key(format!("{key}-{name}"))
        .pin(Some(0.0), top, Some(0.0), bottom)
        .h(edge_reach(edge, height)?)
        .cursor(Cursor::ResizeNs);
    // The pointer's alone: a screen reader has the event itself, and what may be done with it.
    let grip = presses::<H>(grip, id.clone()).a11y_hidden();
    let id = id.clone();
    Some(dragging::draggable(grip, move |_: &H, _| Grip::Edge(id.clone(), edge)))
}

/// How far into a block `height` points tall its `edge` reaches, to drag it: the bottom a third of
/// a short block at most, so its middle still moves it; the top a thin line, on a block tall enough
/// to keep its first line, where the person grabs it to move it, clear of it. None where a block is
/// too short for its top to be its own.
fn edge_reach(edge: Edge, height: f32) -> Option<f32> {
    match edge {
        Edge::End => Some((height / 3.0).min(space::SM)),
        Edge::Start => (height >= START_EDGE_FROM).then_some(space::XS),
    }
}

/// The size of a placed event's block in a day `day_width` points wide.
fn block_size(slot: &Slot, hour: f32, day_width: f32) -> [f32; 2] {
    let column = (day_width - TRAILING_ROOM).max(0.0) / slot.columns.max(1) as f32;
    [(column * slot.span as f32 - GAP).max(0.0), height([slot.start, slot.end], hour)]
}

/// The fewest minutes an event is drawn as tall as, an hour being `hour` points: as many as its
/// title takes, so that one of a quarter of an hour says what it is.
fn least_minutes(hour: f32) -> i32 {
    ((chips::ONE_LINE + GAP) / hour * 60.0).ceil() as i32
}

/// How tall the minutes of a day from `start` to `end` are drawn.
fn height([start, end]: [i32; 2], hour: f32) -> f32 {
    (end - start) as f32 / 60.0 * hour - GAP
}

/// How far down the hours an event from minute `start` of the day is drawn.
fn top(start: i32, hour: f32) -> f32 {
    start as f32 / 60.0 * hour + GAP / 2.0
}

/// `block` where `slot` places it in its day: by its minutes down the hours, and by its columns among
/// those it overlaps.
fn placed(block: El, slot: Slot, hour: f32) -> El {
    let columns = [slot.column, slot.span, slot.columns];
    chips::across(block, columns, top(slot.start, hour), GAP / 2.0).h(height([slot.start, slot.end], hour))
}

/// The time it is now across today's column, a dot where it starts, in the signal colour: the
/// calendar's "now". None while today is not on the page.
fn now_line<H: CalendarHost>(host: &H, hour: f32, scheme: &Scheme) -> Option<El> {
    let half = host.calendar_half();
    let page = half.browsing().page();
    let now = half.now().to_zoned(half.zone().clone());
    let column = page.days().iter().position(|day| *day == now.date())?;
    let days = page.days().len() as f32;
    let top = (f32::from(now.hour()) * 60.0 + f32::from(now.minute())) / 60.0 * hour - NOW_LINE / 2.0;
    let dot = el()
        .absolute(-NOW_DOT / 2.0, (NOW_LINE - NOW_DOT) / 2.0)
        .size(NOW_DOT, NOW_DOT)
        .radius(NOW_DOT / 2.0)
        .fill(scheme.signal);
    Some(
        row()
            .key(NOW)
            .pin(Some(0.0), Some(top), Some(0.0), None)
            .h(NOW_LINE)
            .a11y_hidden()
            .child(el().w_frac(column as f32 / days))
            .child(el().w_frac(1.0 / days).h_full().fill(scheme.signal).child(dot)),
    )
}

#[cfg(test)]
mod tests;
