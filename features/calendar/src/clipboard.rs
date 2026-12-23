//! Copy, Cut and Paste of events (⌘C, ⌘X, ⌘V, and the Event menu), as Apple Calendar has them. Copy
//! keeps the event picked; Cut keeps it and deletes it, asking what deleting asks. Paste adds a
//! copy of what was kept, at the same time of day: on the day of the event picked, else at the
//! spot of the page the person last pressed (its quarter hour in the hours, or its day), else on
//! the day the page is made around. The pasted event is picked, so pasting again pastes beside it.
//! While text is typed or selected, the keys are the text's.

use jiff::tz::TimeZone;
use ore_calendar::draft::Draft;
use ore_calendar::layout::days_of;
use ore_calendar::moving;
use ore_calendar::occurrence::Occurrence;
use ore_calendar::time::{EventTime, InstanceStart};

use crate::actions::{self, Actions};
use crate::dragging::Spot;
use crate::{Browsing, CalendarHost, asking};

/// What Copy or Cut kept, and where the person last pressed on the page.
#[derive(Clone, Debug, Default)]
pub(crate) struct Clipboard {
    /// The event kept, as it was: a cut one is gone from the calendar.
    kept: Option<Occurrence>,
    /// The empty spot of the page the person last pressed.
    spot: Option<Spot>,
}

impl Clipboard {
    /// Whether there is an event to paste.
    pub(crate) fn holds(&self) -> bool {
        self.kept.is_some()
    }

    /// Notes that the person pressed `spot`, where Paste puts the event when none is picked.
    pub(crate) fn pressed(&mut self, spot: Spot) {
        self.spot = Some(spot);
    }
}

/// Keeps event `id` to paste. False when no copy of it can be made.
pub(crate) fn copy<H: CalendarHost>(host: &mut H, id: &ore_calendar::event::EventId) -> bool {
    let store = host.calendars();
    let may = Actions::of(store, id).is_some_and(|actions| actions.may_duplicate);
    let Some(occurrence) = store.occurrence(id).filter(|_| may) else { return false };
    host.calendar_half_mut().clipboard.kept = Some(occurrence);
    true
}

/// Keeps event `id` to paste and deletes it, once the person has said which of a series' events
/// go and whether its guests hear of it. False when no copy of it can be made, or it may not be
/// deleted.
pub(crate) fn cut<H: CalendarHost>(host: &mut H, id: &ore_calendar::event::EventId) -> bool {
    let may_delete = Actions::of(host.calendars(), id).is_some_and(|actions| actions.may_delete);
    may_delete && copy(host, id) && actions::delete(host, id)
}

/// Adds a copy of the event kept where [`Clipboard`] says, picked once it is there, as every event
/// added is ([`asking::act`]): one with guests asks first whether they hear of it. False when
/// nothing is kept, or there is no calendar to put it on.
pub(crate) fn paste<H: CalendarHost>(host: &mut H) -> bool {
    let half = host.calendar_half();
    let Some(kept) = half.clipboard.kept.clone() else { return false };
    let store = host.calendars();
    let picked = half.browsing().picked().and_then(|id| store.occurrence(id));
    let time = pasted(&kept.time, picked.as_ref(), half.clipboard.spot, half.browsing(), half.zone());
    let moved = Occurrence { time, ..kept };
    let Some(draft) = Draft::duplicate(&moved, store, &mut || host.random()) else { return false };
    asking::act(host, asking::Event::saving(draft));
    true
}

/// When `time` is pasted, in `zone`: at the same time of day on the first day of the event
/// `picked`; else at `spot` while the page shows it; else on the day the page is made around.
fn pasted(
    time: &EventTime,
    picked: Option<&Occurrence>,
    spot: Option<Spot>,
    browsing: &Browsing,
    zone: &TimeZone,
) -> EventTime {
    let on = |day| time.moved_to(InstanceStart::Day(day), zone);
    if let Some(picked) = picked {
        return on(days_of(&picked.time, zone).0);
    }
    let shown = |day| browsing.page().contains(day);
    match spot {
        Some(Spot::Hour { day, minute }) if shown(day) && !time.is_all_day() => {
            moving::into_hours(time, day, minute, zone)
        }
        Some(Spot::Hour { day, .. } | Spot::Day(day)) if shown(day) => on(day),
        _ => on(browsing.anchor()),
    }
}

#[cfg(test)]
mod tests;
