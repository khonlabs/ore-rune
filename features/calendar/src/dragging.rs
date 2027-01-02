//! Changing events by dragging them: an event moved to another time or day, a copy of it carried
//! there with ⌥ held, either edge dragged to make it start or end otherwise, or a new one drawn
//! across a day's empty hours or across whole days. The drag is a state machine ([`Dragging`],
//! [`step`]): a press is only a press until the pointer carries it half a quarter hour from where
//! it went down, or onto another day; from then on the event is lifted, its new place shown under
//! the pointer, and letting go there makes the change. Escape puts it back.
//!
//! An event moves by the days between the one it was pressed on and the one under the pointer, so
//! what was grabbed stays under the pointer: a trip grabbed by its second day keeps that day there.
//!
//! In the day and the week, an event carried from the hours into the all-day lane becomes one of
//! that whole day, and one carried from the lane into the hours takes a time there: as long as it
//! was, or an hour when it had whole days, from the quarter hour under the pointer ([`Crossing`]).
//!
//! A press on an empty spot that carries nothing places a new event there, in the quick editor:
//! at the quarter hour pressed in the hours, or over the day pressed among whole days. A press that
//! closes what was open over the page (an event's details, its menu, the quick editor) does only
//! that, unless it is the second of a double click.
//!
//! Where the page's days and hours lie comes from their last layout ([`DayCells`], [`Lanes`]): the
//! pointer's travel is read there in the time it stands for ([`Travel`]).

use std::sync::Arc;

use jiff::civil::Date;
use jiff::tz::TimeZone;
use ore_calendar::event::{Event as CalendarEvent, EventId};
use ore_calendar::layout::{MINUTES_PER_DAY, days_of};
use ore_calendar::moving::{self, QUARTER_HOUR};
use ore_calendar::occurrence::Occurrence;
use ore_calendar::store::CalendarStore;
use ore_calendar::time::{EventTime, add_days};
use ore_ui::space;
use rune::{Cursor, Drag, El, Phase, Tx};

use crate::drawn::Drawn;
use crate::{CalendarHalf, CalendarHost, actions};

/// How faint an event being dragged stays where it was, under the pointer's ghost of it.
const HELD: f32 = 0.35;
/// How far the pointer goes, in points, before a press may become a drag: as far as one press of a
/// double click may land from the other.
const SLOP: f32 = space::XS;

/// What the person presses to drag.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Grip {
    /// Event `id`, to move it.
    Event(EventId),
    /// Event `id` with ⌥ held, to carry a copy of it elsewhere.
    Copy(EventId),
    /// An edge of event `id`, to make it start or end otherwise.
    Edge(EventId, Edge),
    /// An empty spot of the page, to draw a new event from.
    Empty(Spot),
}

impl Grip {
    /// Whether carrying it `travel` takes it anywhere: an event and its copy go across the days,
    /// down the hours and into the other lane, an edge and a new event in the hours down the hours
    /// of their day, and new whole days across the days.
    fn goes(&self, travel: Travel) -> bool {
        match self {
            Self::Event(_) | Self::Copy(_) => travel.days != 0 || travel.quarters() != 0 || travel.crossing.is_some(),
            Self::Edge(..) | Self::Empty(Spot::Hour { .. }) => travel.quarters() != 0,
            Self::Empty(Spot::Day(_)) => travel.days != 0,
        }
    }

    /// The time letting it go `travel` from where it was pressed gives, in `zone`: the event's, as
    /// `time_of` reads it now, moved, or made longer or shorter; or the one drawn. None when the
    /// event is gone.
    fn time(
        &self,
        travel: Travel,
        time_of: impl FnOnce(&EventId) -> Option<EventTime>,
        zone: &TimeZone,
    ) -> Option<EventTime> {
        let quarters = travel.quarters();
        Some(match self {
            // Carried back to where it was.
            Self::Event(id) | Self::Copy(id) | Self::Edge(id, _) if !self.goes(travel) => time_of(id)?,
            Self::Event(id) | Self::Copy(id) => match travel.crossing {
                Some(crossing) => crossing.time(&time_of(id)?, zone),
                None => moving::moved(&time_of(id)?, travel.days, quarters, zone),
            },
            Self::Edge(id, Edge::Start) => moving::started(&time_of(id)?, quarters, zone),
            Self::Edge(id, Edge::End) => moving::lengthened(&time_of(id)?, quarters, zone),
            // A new event follows the pointer itself, every quarter hour it touches.
            Self::Empty(Spot::Hour { day, minute }) => {
                moving::drawn(*day, *minute, minute + travel.minutes as i32, zone)
            }
            Self::Empty(Spot::Day(from)) => moving::drawn_days(*from, add_days(*from, travel.days)),
        })
    }
}

/// The top or the bottom edge of an event in the hours: its start or its end.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Edge {
    Start,
    End,
}

/// An empty spot of the page.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Spot {
    /// Minute `minute` of `day`'s hours.
    Hour { day: Date, minute: i32 },
    /// The whole of `day`: a day of the month, or of the all-day lane.
    Day(Date),
}

/// How far the pointer went from where it was pressed, in what the page stands for there: from the
/// day it was pressed on to the one it is over, and minutes down the hours; and where it crossed
/// into the other of the day and the week's two lanes, the hours and the whole days, if it did.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct Travel {
    pub days: i32,
    pub minutes: f32,
    pub crossing: Option<Crossing>,
}

impl Travel {
    /// The minutes it goes down the hours, to the nearest whole quarter hour: a pointer carried half
    /// of one or less is still where it was.
    fn quarters(self) -> i32 {
        let quarters = self.minutes / QUARTER_HOUR as f32;
        ((quarters.abs() - 0.5).ceil().max(0.0) * quarters.signum()) as i32 * QUARTER_HOUR
    }
}

/// Where the pointer is, carried out of the lane it was pressed in into the other.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Crossing {
    /// From the hours into the all-day lane, over `day`.
    Days(Date),
    /// From the all-day lane into the hours, over minute `minute` of `day`.
    Hours { day: Date, minute: i32 },
}

impl Crossing {
    /// `time` carried there, in `zone`: that day alone, or a time in its hours.
    fn time(self, time: &EventTime, zone: &TimeZone) -> EventTime {
        match self {
            Self::Days(day) => EventTime::day(day),
            Self::Hours { day, minute } => moving::into_hours(time, day, minute, zone),
        }
    }
}

/// Where the page's days lie: side by side in rows alike, a page of hours in one row, a month's
/// weeks one under the other.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct DayCells {
    /// The first row, in window points.
    pub row: [f32; 4],
    /// How many days it holds.
    pub across: usize,
}

impl DayCells {
    /// The one of the page's `days` at `point`, the nearest to it when it is beside them; None on a
    /// page of none.
    fn day_at(&self, [px, py]: [f32; 2], days: &[Date]) -> Option<Date> {
        let [x, y, width, height] = self.row;
        let across = self.across.max(1);
        let place = |distance: f32, size: f32, count: usize| {
            ((distance / size).floor().max(0.0) as usize).min(count.saturating_sub(1))
        };
        let column = place(px - x, width / across as f32, across);
        let row = place(py - y, height, days.len().div_ceil(across));
        days.get(row * across + column).or(days.last()).copied()
    }
}

/// Where the day and the week's two lanes were last laid out, in window points: the all-day lane,
/// where the page has one, and the hours, a day's 24 of them top to bottom, scrolled as they show.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Lanes {
    pub all_day: Option<[f32; 4]>,
    pub hours: [f32; 4],
}

/// Which of the two lanes a point is in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Lane {
    AllDay,
    Hours,
}

impl Lanes {
    /// Where carrying the pointer from `from` to `to`, over `day`, crosses into the other lane:
    /// None while it stays in its lane, or either end is in neither.
    fn crossing(&self, from: [f32; 2], to: [f32; 2], day: Date) -> Option<Crossing> {
        match (self.lane(from)?, self.lane(to)?) {
            (Lane::Hours, Lane::AllDay) => Some(Crossing::Days(day)),
            (Lane::AllDay, Lane::Hours) => {
                let [_, y, _, height] = self.hours;
                Some(Crossing::Hours { day, minute: ((to[1] - y) / height * MINUTES_PER_DAY as f32).floor() as i32 })
            }
            _ => None,
        }
    }

    /// The lane `point` is in: the hours scrolled under the all-day lane are hidden by it.
    fn lane(&self, point @ [_, py]: [f32; 2]) -> Option<Lane> {
        let inside = |[x, y, width, height]: [f32; 4]| {
            let [px, py] = point;
            px >= x && px < x + width && py >= y && py < y + height
        };
        match self.all_day {
            Some(lane) if inside(lane) => Some(Lane::AllDay),
            Some([_, top, _, height]) if py < top + height => None,
            _ => inside(self.hours).then_some(Lane::Hours),
        }
    }
}

/// What is being dragged.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) enum Dragging {
    /// Nothing.
    #[default]
    Still,
    /// `grip` is pressed but not carried far enough to change anything: so far, a press. `closed`
    /// when pressing it closed what was open over the page. `day` is the one the page had there.
    Pressed { grip: Grip, day: Option<Date>, closed: bool },
    /// `grip` was lifted, and is carried `travel` from where it was pressed, on `day`.
    Carrying { grip: Grip, day: Option<Date>, travel: Travel },
}

/// What the pointer did.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Event {
    /// Pressed `grip` on `day`; `closed` when the press closed what was open over the page.
    Press {
        grip: Grip,
        day: Option<Date>,
        closed: bool,
    },
    Travel(Travel),
    /// Let go, ending the press that was the `clicks`th of a run of them on the same spot: 2 for
    /// the second of a double click.
    Release {
        clicks: u32,
    },
    /// The drag was taken away: Escape, or the window losing the pointer.
    Cancel,
}

impl Event {
    /// A press on `grip`, on `day` where the page has one there, that closed nothing.
    pub(crate) fn press(grip: Grip, day: Option<Date>) -> Self {
        Self::Press { grip, day, closed: false }
    }
}

/// What the host does about it.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Effect {
    /// The drag lifted what it holds: what is open about the page (an event's details, its menu)
    /// makes way.
    Lifted,
    /// `grip` was let go `travel` from where it was pressed, where that changes something.
    Drop { grip: Grip, travel: Travel },
    /// A press on an empty spot, carried nowhere: a new event there.
    Place(Spot),
}

impl Dragging {
    /// The event being dragged: none when a copy of it is.
    pub(crate) fn held(&self) -> Option<&EventId> {
        match self {
            Self::Carrying { grip: Grip::Event(id) | Grip::Edge(id, _), .. } => Some(id),
            _ => None,
        }
    }

    /// Whether something was lifted: carried, or drawn, rather than only pressed.
    pub(crate) fn is_carrying(&self) -> bool {
        matches!(self, Self::Carrying { .. })
    }

    /// The day the page had where what is held was pressed.
    fn pressed_on(&self) -> Option<Date> {
        match self {
            Self::Still => None,
            Self::Pressed { day, .. } | Self::Carrying { day, .. } => *day,
        }
    }

    /// The page scrolled `days` on under the pointer: what it carries goes along, to the day that is
    /// under it now.
    pub(crate) fn scrolled(&mut self, days: i32) {
        if let Self::Carrying { travel, .. } = self {
            travel.days += days;
        }
    }

    /// What is carried, where it would land if let go now, to show it there: the event dragged or
    /// its copy, at its new time; or the new one drawn, untitled, on the calendar new events go
    /// on. None while nothing is carried, or what is is gone.
    pub(crate) fn ghost(&self, drawn: &Drawn, store: &CalendarStore, zone: &TimeZone) -> Option<Occurrence> {
        let Self::Carrying { grip, travel, .. } = self else { return None };
        // The month may be scrolled on from where it was pressed: the page then draws it no longer.
        let held = |id: &EventId| drawn.find(id).cloned().or_else(|| store.occurrence(id));
        let time = grip.time(*travel, |id| held(id).map(|held| held.time), zone)?;
        Some(match grip {
            Grip::Event(id) | Grip::Copy(id) | Grip::Edge(id, _) => Occurrence { time, ..held(id)? },
            Grip::Empty(_) => {
                let calendar = store.default_calendar()?;
                Occurrence::new(Arc::new(CalendarEvent::new(calendar.id, "", time.clone())), time, None)
            }
        })
    }
}

/// Steps `dragging` by what the pointer did.
pub(crate) fn step(dragging: &mut Dragging, event: Event) -> Option<Effect> {
    let (next, effect) = match (std::mem::take(dragging), event) {
        (_, Event::Press { grip, day, closed }) => (Dragging::Pressed { grip, day, closed }, None),
        (Dragging::Pressed { grip, day, .. }, Event::Travel(travel)) if grip.goes(travel) => {
            (Dragging::Carrying { grip, day, travel }, Some(Effect::Lifted))
        }
        (Dragging::Carrying { grip, day, .. }, Event::Travel(travel)) => {
            (Dragging::Carrying { grip, day, travel }, None)
        }
        (still, Event::Travel(_)) => (still, None),
        (Dragging::Pressed { grip: Grip::Empty(spot), closed, .. }, Event::Release { clicks })
            if !closed || clicks > 1 =>
        {
            (Dragging::Still, Some(Effect::Place(spot)))
        }
        // An event carried back to where it was stays as it is; a new one is there once drawn.
        (Dragging::Carrying { grip, travel, .. }, Event::Release { .. })
            if matches!(grip, Grip::Empty(_)) || grip.goes(travel) =>
        {
            (Dragging::Still, Some(Effect::Drop { grip, travel }))
        }
        (_, Event::Release { .. } | Event::Cancel) => (Dragging::Still, None),
    };
    *dragging = next;
    effect
}

/// `el`, dragged across the page by what `grip` makes of where the pointer went down on it.
pub(crate) fn draggable<H: CalendarHost>(el: El, grip: impl Fn(&H, &Drag) -> Grip + 'static) -> El {
    el.on_drag(move |host: &mut H, drag: &mut Drag, _: &mut Tx| follow(host, drag, &grip))
}

/// `chip` of event `id`, moved by dragging it across the page; with ⌥ held as it is pressed, a copy
/// of it is carried instead, where the person may make one.
pub(crate) fn movable<H: CalendarHost>(chip: El, id: EventId) -> El {
    draggable(chip, move |host: &H, drag| match drag.press_mods().alt && actions::may_copy(&id, host.calendars()) {
        true => Grip::Copy(id.clone()),
        false => Grip::Event(id.clone()),
    })
}

/// `chip`, of the event being dragged: faint where it was, under the closed hand while the pointer
/// carries it.
pub(crate) fn held(chip: El) -> El {
    chip.opacity(HELD).cursor(Cursor::Grabbing)
}

/// Follows the pointer's `drag` of what `grip` makes of where it went down. A press trembling by
/// less than [`SLOP`] is still a press, however near the edge of its day.
fn follow<H: CalendarHost>(host: &mut H, drag: &Drag, grip: impl Fn(&H, &Drag) -> Grip) {
    let event = match drag.phase {
        Phase::Down => Event::press(grip(host, drag), day_under(host, drag)),
        Phase::Move => {
            let pressed = matches!(host.calendar_half().dragging, Dragging::Pressed { .. });
            if pressed && drag.dx.hypot(drag.dy) < SLOP {
                return;
            }
            Event::Travel(travel(host, drag))
        }
        Phase::Up if drag.cancelled() => Event::Cancel,
        Phase::Up => Event::Release { clicks: drag.clicks },
    };
    act(host, event);
}

/// The day of the page under the pointer of `drag`, or the nearest, as it was last laid out.
fn day_under<H: CalendarHost>(host: &H, drag: &Drag) -> Option<Date> {
    let half = host.calendar_half();
    let page = half.browsing().page();
    half.seen.day_cells(page)?.day_at(drag.window_point(), page.days())
}

/// How far `drag` went across the page as it was last laid out, from the day it was pressed on: the
/// page may have been scrolled away from that one since.
fn travel<H: CalendarHost>(host: &H, drag: &Drag) -> Travel {
    let half = host.calendar_half();
    let (Some(pressed), Some(over)) = (half.dragging.pressed_on(), day_under(host, drag)) else {
        return Travel::default();
    };
    let days = pressed.until(over).map_or(0, |span| span.get_days());
    let Some(lanes) = half.seen.lanes(half.browsing().page()) else { return Travel { days, ..Travel::default() } };
    let to = drag.window_point();
    let from = [to[0] - drag.dx, to[1] - drag.dy];
    let minutes = match lanes.lane(from) {
        // From where it went down in what was pressed, so the hours scrolling under a held pointer
        // carry it too.
        Some(Lane::Hours) => (drag.y - drag.start_y) / lanes.hours[3] * MINUTES_PER_DAY as f32,
        Some(Lane::AllDay) | None => 0.0,
    };
    Travel { days, minutes, crossing: lanes.crossing(from, to, over) }
}

/// Steps what the person drags by `event`, and does what that says. A press closes the quick
/// editor; one on an empty spot first closes whatever else is open over the page too, and lets go
/// of the event picked. It holds nothing while the editor is open beside the page: what that edits
/// stays as it shows it. An event carried past the page's edge holds at the last place the page
/// shows ([`stays_on_page`]).
pub(crate) fn act<H: CalendarHost>(host: &mut H, event: Event) {
    let event = match event {
        Event::Press { grip, day, closed } => {
            let half = host.calendar_half_mut();
            let closed = match &grip {
                Grip::Empty(spot) => {
                    let open = close_over_page(half);
                    half.browsing_mut().pick(None);
                    half.clipboard.pressed(*spot);
                    open || closed
                }
                Grip::Event(_) | Grip::Copy(_) | Grip::Edge(..) => half.editor.close_quick() || closed,
            };
            if half.editor.is_beside() {
                return;
            }
            Event::Press { grip, day, closed }
        }
        Event::Travel(travel) if !stays_on_page(host, travel) => return,
        event => event,
    };
    let half = host.calendar_half_mut();
    match step(&mut half.dragging, event) {
        None => {}
        Some(Effect::Lifted) => {
            half.browsing_mut().close_details();
            half.event_menu = None;
        }
        Some(Effect::Drop { grip, travel }) => land(host, &grip, travel),
        Some(Effect::Place(Spot::Hour { day, minute })) => {
            let start = moving::quarter_start(day, minute, host.calendar_half().zone());
            actions::quick_event_from(host, start);
        }
        Some(Effect::Place(Spot::Day(day))) => {
            actions::quick_event_at(host, EventTime::day(day));
        }
    }
}

/// Closes what is open over the page: an event's details, its menu, the quick editor. False when
/// nothing was.
fn close_over_page(half: &mut CalendarHalf) -> bool {
    let details = half.browsing_mut().close_details();
    let menu = half.event_menu.take().is_some();
    let quick = half.editor.close_quick();
    details || menu || quick
}

/// Whether carrying what is held `travel` from where it was pressed leaves it on the page: an
/// event or its copy moved wholly off it would land where nothing shows it, its ghost nowhere to be
/// seen.
fn stays_on_page<H: CalendarHost>(host: &H, travel: Travel) -> bool {
    let half = host.calendar_half();
    let (Dragging::Pressed { grip, .. } | Dragging::Carrying { grip, .. }) = &half.dragging else { return true };
    if !matches!(grip, Grip::Event(_) | Grip::Copy(_)) || !grip.goes(travel) {
        return true;
    }
    let store = host.calendars();
    let time_of = |id: &EventId| store.occurrence(id).map(|held| held.time);
    let Some(time) = grip.time(travel, time_of, half.zone()) else { return true };
    let (first, last) = days_of(&time, half.zone());
    half.browsing().page().days().iter().any(|day| (first..=last).contains(day))
}

/// Makes the change letting `grip` go `travel` from where it was pressed makes: its event moved or
/// resized, or a copy of it added, once the person has said which of a series' events that reaches
/// and whether its guests hear of it; or the event drawn, opened in the quick editor to be named
/// and added.
fn land<H: CalendarHost>(host: &mut H, grip: &Grip, travel: Travel) {
    let zone = host.calendar_half().zone().clone();
    let store = host.calendars();
    let Some(time) = grip.time(travel, |id| store.occurrence(id).map(|held| held.time), &zone) else { return };
    match grip {
        Grip::Event(id) | Grip::Edge(id, _) => {
            host.calendar_half_mut().browsing_mut().pick(Some(id.clone()));
            actions::reschedule(host, id, time);
        }
        Grip::Copy(id) => {
            actions::copy_to(host, id, time);
        }
        Grip::Empty(_) => {
            actions::quick_event_at(host, time);
        }
    }
}

#[cfg(test)]
mod tests;
