//! Changing events by dragging them: an event moved to another time or day, a copy of it carried
//! there with ⌥ held, either edge dragged to make it start or end otherwise, or a new one drawn
//! across a day's empty hours or across whole days. The drag is a state machine ([`Dragging`],
//! [`step`]): a press is only a press until the pointer carries it half a quarter hour, or half a
//! day, from where it went down; from then on the event is lifted, its new place shown under the
//! pointer, and letting go there makes the change. Escape puts it back.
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
//! The views measure the pointer's travel in the time it stands for ([`Travel`]); everything else,
//! the snapping to quarter hours and days included, happens here.

use std::sync::Arc;

use jiff::civil::Date;
use jiff::tz::TimeZone;
use ore_calendar::event::{Event as CalendarEvent, EventId};
use ore_calendar::layout::days_of;
use ore_calendar::moving::{self, QUARTER_HOUR};
use ore_calendar::occurrence::Occurrence;
use ore_calendar::store::CalendarStore;
use ore_calendar::time::{EventTime, add_days};
use rune::{Cursor, Drag, El, Phase, Tx};

use crate::drawn::Drawn;
use crate::{CalendarHost, Kind, actions, editor};

/// How faint an event being dragged stays where it was, under the pointer's ghost of it.
const HELD: f32 = 0.35;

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

/// How far the pointer went from where it was pressed, in what the view it crossed stands for:
/// days across, weeks down a month, and minutes down the hours; and where it crossed into the other
/// of the day and the week's two lanes, the hours and the whole days, if it did.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct Travel {
    pub days: f32,
    pub weeks: f32,
    pub minutes: f32,
    pub crossing: Option<Crossing>,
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

/// Where the day and the week's two lanes were last laid out, in window points: the all-day lane,
/// and the hours, a day's 24 of them top to bottom, scrolled as they show.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Lanes {
    pub all_day: [f32; 4],
    pub hours: [f32; 4],
}

/// Which of the two lanes a point is in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Lane {
    AllDay,
    Hours,
}

impl Lanes {
    /// Where carrying the pointer from `from` to `to` crosses into the other lane, over the page's
    /// `days`: None while it stays in its lane, or either end is in neither.
    pub(crate) fn crossing(&self, from: [f32; 2], to: [f32; 2], days: &[Date]) -> Option<Crossing> {
        let [x, y, width, height] = self.hours;
        let column = ((to[0] - x) / (width / days.len().max(1) as f32)).floor().max(0.0) as usize;
        let day = *days.get(column.min(days.len().checked_sub(1)?))?;
        match (self.lane(from)?, self.lane(to)?) {
            (Lane::Hours, Lane::AllDay) => Some(Crossing::Days(day)),
            (Lane::AllDay, Lane::Hours) => {
                let minute = ((to[1] - y) / height * 24.0 * 60.0).floor() as i32;
                Some(Crossing::Hours { day, minute })
            }
            _ => None,
        }
    }

    /// The lane `point` is in: the hours scrolled under the all-day lane are hidden by it.
    fn lane(&self, [px, py]: [f32; 2]) -> Option<Lane> {
        let inside = |[x, y, width, height]: [f32; 4]| px >= x && px < x + width && py >= y && py < y + height;
        let [_, top, _, lane_height] = self.all_day;
        if inside(self.all_day) {
            Some(Lane::AllDay)
        } else {
            (inside(self.hours) && py >= top + lane_height).then_some(Lane::Hours)
        }
    }
}

/// What is being dragged.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) enum Dragging {
    /// Nothing.
    #[default]
    Still,
    /// `grip` is pressed but not carried far enough to change anything: so far, a press. `closed`
    /// when pressing it closed what was open over the page.
    Pressed { grip: Grip, closed: bool },
    /// Event `id`, or a copy of it, carried `days` days and `minutes` minutes on from its time, or
    /// across into the other lane.
    Moving { id: EventId, copy: bool, days: i32, minutes: i32, crossing: Option<Crossing> },
    /// Event `id`'s `edge`, carried `minutes` on.
    Resizing { id: EventId, edge: Edge, minutes: i32 },
    /// A new event, drawn across `day`'s hours from minute `from` to minute `to` of the day.
    Drawing { day: Date, from: i32, to: i32 },
    /// A new event of whole days, drawn from `from` across `days` days on (back, when negative).
    DrawingDays { from: Date, days: i32 },
}

/// What the pointer did.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Event {
    /// Pressed `grip`; `closed` when the press closed what was open over the page.
    Press {
        grip: Grip,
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
    /// A press on `grip` that closed nothing.
    pub(crate) fn press(grip: Grip) -> Self {
        Self::Press { grip, closed: false }
    }
}

/// What the host does about it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Effect {
    /// The drag lifted what it holds: what is open about the page (an event's details, its menu)
    /// makes way.
    Lifted,
    /// Let go where it changes something.
    Drop(Drop),
    /// A press on an empty spot, carried nowhere: a new event there.
    Place(Spot),
}

/// A change a drag ends in.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Drop {
    Move {
        id: EventId,
        days: i32,
        minutes: i32,
        crossing: Option<Crossing>,
    },
    /// A copy of event `id`, `days` days and `minutes` minutes on from it, or across into the
    /// other lane.
    Copy {
        id: EventId,
        days: i32,
        minutes: i32,
        crossing: Option<Crossing>,
    },
    Resize {
        id: EventId,
        edge: Edge,
        minutes: i32,
    },
    Draw {
        day: Date,
        from: i32,
        to: i32,
    },
    DrawDays {
        from: Date,
        to: Date,
    },
}

impl Drop {
    /// The time it gives, in `zone`: the event's, as `time_of` reads it now, moved or resized; or
    /// the one drawn. None when the event is gone.
    fn time(&self, time_of: impl FnOnce(&EventId) -> Option<EventTime>, zone: &TimeZone) -> Option<EventTime> {
        Some(match self {
            Self::Move { id, crossing: Some(crossing), .. } | Self::Copy { id, crossing: Some(crossing), .. } => {
                crossing.time(&time_of(id)?, zone)
            }
            Self::Move { id, days, minutes, crossing: None } | Self::Copy { id, days, minutes, crossing: None } => {
                moving::moved(&time_of(id)?, *days, *minutes, zone)
            }
            Self::Resize { id, edge: Edge::Start, minutes } => moving::started(&time_of(id)?, *minutes, zone),
            Self::Resize { id, edge: Edge::End, minutes } => moving::lengthened(&time_of(id)?, *minutes, zone),
            Self::Draw { day, from, to } => moving::drawn(*day, *from, *to, zone),
            Self::DrawDays { from, to } => moving::drawn_days(*from, *to),
        })
    }
}

impl Dragging {
    /// What letting go here would change: nothing while it is only pressed, nor once an event is
    /// carried back to where it started.
    fn drop(&self) -> Option<Drop> {
        match self {
            Self::Still | Self::Pressed { .. } => None,
            Self::Moving { id, copy, days, minutes, crossing } => {
                let (id, days, minutes, crossing) = (id.clone(), *days, *minutes, *crossing);
                let drop = match copy {
                    true => Drop::Copy { id, days, minutes, crossing },
                    false => Drop::Move { id, days, minutes, crossing },
                };
                (days != 0 || minutes != 0 || crossing.is_some()).then_some(drop)
            }
            Self::Resizing { id, edge, minutes } => {
                (*minutes != 0).then(|| Drop::Resize { id: id.clone(), edge: *edge, minutes: *minutes })
            }
            Self::Drawing { day, from, to } => Some(Drop::Draw { day: *day, from: *from, to: *to }),
            Self::DrawingDays { from, days } => Some(Drop::DrawDays { from: *from, to: add_days(*from, *days) }),
        }
    }

    /// The event `id`, while it is the one being dragged: not when a copy of it is.
    pub(crate) fn holds(&self, id: &EventId) -> bool {
        match self {
            Self::Moving { id: held, copy: false, .. } | Self::Resizing { id: held, .. } => held == id,
            Self::Still
            | Self::Pressed { .. }
            | Self::Moving { copy: true, .. }
            | Self::Drawing { .. }
            | Self::DrawingDays { .. } => false,
        }
    }

    /// What is carried, where it would land if let go now, to show it there: the event dragged or
    /// its copy, at its new time; or the new one drawn, untitled, on the calendar new events go
    /// on. None while nothing is carried, or what is is gone.
    pub(crate) fn ghost(&self, drawn: &Drawn, store: &CalendarStore, zone: &TimeZone) -> Option<Occurrence> {
        let time_of = |id: &EventId| drawn.find(id).map(|occurrence| occurrence.time.clone());
        match self {
            Self::Still | Self::Pressed { .. } => None,
            Self::Moving { id, .. } | Self::Resizing { id, .. } => {
                let held = drawn.find(id)?;
                // Carried back to where it was: shown where it is.
                let time = match self.drop() {
                    Some(drop) => drop.time(time_of, zone)?,
                    None => held.time.clone(),
                };
                Some(Occurrence { time, ..held.clone() })
            }
            Self::Drawing { .. } | Self::DrawingDays { .. } => {
                let calendar = store.default_calendar()?;
                let time = self.drop()?.time(time_of, zone)?;
                Some(Occurrence::new(Arc::new(CalendarEvent::new(calendar.id, "", time.clone())), time, None))
            }
        }
    }
}

/// Steps `dragging` by what the pointer did.
pub(crate) fn step(dragging: &mut Dragging, event: Event) -> Option<Effect> {
    match event {
        Event::Press { grip, closed } => {
            *dragging = Dragging::Pressed { grip, closed };
            None
        }
        Event::Travel(travel) => {
            let carried = carry(dragging, travel)?;
            let lifted = matches!(dragging, Dragging::Pressed { .. });
            *dragging = carried;
            lifted.then_some(Effect::Lifted)
        }
        Event::Release { clicks } => match std::mem::take(dragging) {
            Dragging::Pressed { grip: Grip::Empty(spot), closed } if !closed || clicks > 1 => Some(Effect::Place(spot)),
            released => released.drop().map(Effect::Drop),
        },
        Event::Cancel => {
            *dragging = Dragging::Still;
            None
        }
    }
}

/// What `dragging` becomes carried `travel` from where it was pressed: None while that is still a
/// press, or nothing is held. An event and its copy move across days and down the hours, an edge
/// and a new event in the hours follow the pointer down the hours of their day, and new whole days
/// follow it across the days.
fn carry(dragging: &Dragging, travel: Travel) -> Option<Dragging> {
    let days = whole(travel.days) + 7 * whole(travel.weeks);
    let minutes = whole(travel.minutes / QUARTER_HOUR as f32) * QUARTER_HOUR;
    let grip = match dragging {
        Dragging::Still => return None,
        Dragging::Pressed { grip, .. } => grip.clone(),
        Dragging::Moving { id, copy: false, .. } => Grip::Event(id.clone()),
        Dragging::Moving { id, copy: true, .. } => Grip::Copy(id.clone()),
        Dragging::Resizing { id, edge, .. } => Grip::Edge(id.clone(), *edge),
        Dragging::Drawing { day, from, .. } => Grip::Empty(Spot::Hour { day: *day, minute: *from }),
        Dragging::DrawingDays { from, .. } => Grip::Empty(Spot::Day(*from)),
    };
    let carried = match grip {
        Grip::Event(_) | Grip::Copy(_) => days != 0 || minutes != 0 || travel.crossing.is_some(),
        Grip::Edge(..) | Grip::Empty(Spot::Hour { .. }) => minutes != 0,
        Grip::Empty(Spot::Day(_)) => days != 0,
    };
    if matches!(dragging, Dragging::Pressed { .. }) && !carried {
        return None;
    }
    Some(match grip {
        Grip::Event(id) => Dragging::Moving { id, copy: false, days, minutes, crossing: travel.crossing },
        Grip::Copy(id) => Dragging::Moving { id, copy: true, days, minutes, crossing: travel.crossing },
        Grip::Edge(id, edge) => Dragging::Resizing { id, edge, minutes },
        // A new event follows the pointer itself, every quarter hour it touches.
        Grip::Empty(Spot::Hour { day, minute }) => {
            Dragging::Drawing { day, from: minute, to: minute + travel.minutes as i32 }
        }
        Grip::Empty(Spot::Day(from)) => Dragging::DrawingDays { from, days },
    })
}

/// How a view measures the pointer's travel, in points: the width of a day, and the height of a
/// week's row in a month or of an hour in the day and week grids; nothing where it doesn't measure
/// that way.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct Scale {
    pub day: f32,
    pub week: f32,
    pub hour: f32,
}

impl Scale {
    /// What `[dx, dy]` points of travel stand for.
    fn travel(self, [dx, dy]: [f32; 2]) -> Travel {
        let per = |distance: f32, size: f32| if size > 0.0 { distance / size } else { 0.0 };
        Travel {
            days: per(dx, self.day),
            weeks: per(dy, self.week),
            minutes: per(dy, self.hour) * 60.0,
            crossing: None,
        }
    }
}

/// `el`, dragged across a view `scale` measures by what `grip` makes of where the pointer went
/// down on it.
pub(crate) fn draggable<H: CalendarHost>(el: El, scale: Scale, grip: impl Fn(&Drag) -> Grip + 'static) -> El {
    el.on_drag(move |host: &mut H, drag: &mut Drag, _: &mut Tx| follow(host, drag, scale, &grip))
}

/// `chip` of event `id`, moved by dragging it across a view `scale` measures; with ⌥ held as it
/// is pressed, a copy of it is carried instead, where `copies`.
pub(crate) fn movable<H: CalendarHost>(chip: El, scale: Scale, id: EventId, copies: bool) -> El {
    draggable::<H>(chip, scale, move |drag| match copies && drag.press_mods().alt {
        true => Grip::Copy(id.clone()),
        false => Grip::Event(id.clone()),
    })
}

/// `chip`, of the event being dragged: faint where it was, under the closed hand while the pointer
/// carries it.
pub(crate) fn held(chip: El) -> El {
    chip.opacity(HELD).cursor(Cursor::Grabbing)
}

/// Follows the pointer's `drag` of what `grip` makes of where it went down, across a view `scale`
/// measures.
fn follow<H: CalendarHost>(host: &mut H, drag: &Drag, scale: Scale, grip: impl Fn(&Drag) -> Grip) {
    let event = match drag.phase {
        Phase::Down => Event::press(grip(drag)),
        // From where it went down in what was pressed, so the hours scrolling under a held pointer
        // carry it too.
        Phase::Move => {
            let travel = scale.travel([drag.x - drag.start_x, drag.y - drag.start_y]);
            Event::Travel(Travel { crossing: crossing(host, drag), ..travel })
        }
        Phase::Up if drag.cancelled() => Event::Cancel,
        Phase::Up => Event::Release { clicks: drag.clicks },
    };
    act(host, event);
}

/// Where the pointer's `drag` crossed into the other of the day and the week's two lanes, if it
/// did.
fn crossing<H: CalendarHost>(host: &H, drag: &Drag) -> Option<Crossing> {
    let half = host.calendar_half();
    let browsing = half.browsing();
    if !matches!(browsing.kind(), Kind::Day | Kind::Week) {
        return None;
    }
    let lanes = half.seen.lanes()?;
    let [x, y] = drag.window_point();
    lanes.crossing([x - drag.dx, y - drag.dy], [x, y], browsing.page().days())
}

/// Steps what the person drags by `event`, and does what that says. Nothing is pressed while the
/// editor is open beside the page: what it edits stays as it shows it. A press closes the quick
/// editor; one on an empty spot first closes whatever else is open over the page too, and lets go
/// of the event picked. An event carried past
/// the page's edge holds at the last place the page shows ([`stays_on_page`]).
pub(crate) fn act<H: CalendarHost>(host: &mut H, event: Event) {
    let event = match event {
        Event::Press { .. } if host.calendar_half().editor.is_beside() => return,
        Event::Press { grip: Grip::Empty(spot), closed } => {
            let closed = close_over_page(host) || closed;
            let half = host.calendar_half_mut();
            half.browsing_mut().pick(None);
            half.clipboard.pressed(spot);
            Event::Press { grip: Grip::Empty(spot), closed }
        }
        Event::Press { grip, closed } => {
            let quick = host.calendar_half().editor.is_quick();
            editor::close(host);
            Event::Press { grip, closed: closed || quick }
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
        Some(Effect::Drop(drop)) => land(host, &drop),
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
fn close_over_page<H: CalendarHost>(host: &mut H) -> bool {
    let half = host.calendar_half_mut();
    let open = half.browsing().details().is_some() || half.event_menu.is_some();
    half.browsing_mut().close_details();
    half.event_menu = None;
    let quick = half.editor.is_quick();
    editor::close(host);
    open || quick
}

/// Whether carrying what is held `travel` from where it was pressed leaves it on the page: an
/// event or its copy moved wholly off it would land where nothing shows it, its ghost nowhere to be
/// seen.
fn stays_on_page<H: CalendarHost>(host: &H, travel: Travel) -> bool {
    let half = host.calendar_half();
    let drop = match carry(&half.dragging, travel).and_then(|carried| carried.drop()) {
        Some(drop @ (Drop::Move { .. } | Drop::Copy { .. })) => drop,
        _ => return true,
    };
    let store = host.calendars();
    let Some(time) = drop.time(|id| store.occurrence(id).map(|held| held.time), half.zone()) else { return true };
    let (first, last) = days_of(&time, half.zone());
    half.browsing().page().days().iter().any(|day| (first..=last).contains(day))
}

/// Makes the change `drop` lands: its event moved or resized, or a copy of it added, once the
/// person has said which of a series' events that reaches and whether its guests hear of it; or
/// the event drawn, opened in the quick editor to be named and added.
fn land<H: CalendarHost>(host: &mut H, drop: &Drop) {
    let zone = host.calendar_half().zone().clone();
    let store = host.calendars();
    let Some(time) = drop.time(|id| store.occurrence(id).map(|occurrence| occurrence.time), &zone) else { return };
    match drop {
        Drop::Move { id, .. } | Drop::Resize { id, .. } => {
            host.calendar_half_mut().browsing_mut().pick(Some(id.clone()));
            actions::reschedule(host, id, time);
        }
        Drop::Copy { id, .. } => {
            actions::copy_to(host, id, time);
        }
        Drop::Draw { .. } | Drop::DrawDays { .. } => {
            actions::quick_event_at(host, time);
        }
    }
}

/// How many whole steps `steps` comes to once it is past half of one: a pointer carried half a
/// quarter hour or less is still where it was.
fn whole(steps: f32) -> i32 {
    ((steps.abs() - 0.5).ceil().max(0.0) * steps.signum()) as i32
}

#[cfg(test)]
mod tests;
